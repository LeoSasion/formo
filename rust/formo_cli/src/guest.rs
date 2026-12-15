// SPDX-License-Identifier: GPL-3.0-or-later
//! Explicitly loaded, import-free WASM recipe providers. Every invocation
//! starts with a fresh store. No filesystem, networking or scene callbacks.
use formo_api::{Action, Failure, Request, MAX_REQUEST_BYTES, VERSION};
use formo_plugin_api::{Call, Capability, CommandSpec, Entry, Manifest, Response, ABI_VERSION};
use serde::Deserialize;
use serde_json::{json, Value};
use std::io::Read;
use std::path::Path;
use wasmi::{Config, Engine, Linker, Module, Store, StoreLimitsBuilder};

const MAX_WASM: u64 = 8 * 1024 * 1024;

pub struct Guest {
    module: Module,
    manifest: Manifest,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Invocation {
    pub action: Action,
    #[serde(default)]
    pub base: Option<String>,
    pub arguments: Value,
}

fn invalid() -> Failure {
    Failure::new(
        "plugin",
        "The plugin could not complete a valid ABI v1 call.",
    )
}

fn invoke(module: &Module, call: Call) -> Result<Response, Failure> {
    let data = serde_json::to_vec(&call).map_err(|_| invalid())?;
    if data.len() > MAX_REQUEST_BYTES {
        return Err(invalid());
    }
    let limits = StoreLimitsBuilder::new()
        .memory_size(16 * 1024 * 1024)
        .table_elements(16_384)
        .memories(1)
        .tables(1)
        .instances(1)
        .build();
    let mut store = Store::new(module.engine(), limits);
    store.limiter(|limits| limits);
    store.set_fuel(20_000_000).map_err(|_| invalid())?;
    let instance = Linker::new(module.engine())
        .instantiate_and_start(&mut store, module)
        .map_err(|_| invalid())?;
    let memory = instance.get_memory(&store, "memory").ok_or_else(invalid)?;
    let input = instance
        .get_typed_func::<u32, u32>(&store, "formo_input_v1")
        .map_err(|_| invalid())?;
    let run = instance
        .get_typed_func::<(), u64>(&store, "formo_call_v1")
        .map_err(|_| invalid())?;
    let address = input
        .call(&mut store, data.len() as u32)
        .map_err(|_| invalid())?;
    memory
        .write(&mut store, address as usize, &data)
        .map_err(|_| invalid())?;
    let output = run.call(&mut store, ()).map_err(|_| invalid())?;
    let len = output as u32 as usize;
    if len > MAX_REQUEST_BYTES {
        return Err(invalid());
    }
    let mut bytes = vec![0; len];
    memory
        .read(&store, (output >> 32) as usize, &mut bytes)
        .map_err(|_| invalid())?;
    serde_json::from_slice(&bytes).map_err(|_| invalid())
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 48
        && name.split('.').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        })
}

impl Guest {
    pub fn load(path: &Path) -> Result<Self, Failure> {
        let mut wasm = Vec::new();
        std::fs::File::open(path)
            .map_err(|_| invalid())?
            .take(MAX_WASM + 1)
            .read_to_end(&mut wasm)
            .map_err(|_| invalid())?;
        if wasm.len() as u64 > MAX_WASM {
            return Err(invalid());
        }
        let mut config = Config::default();
        config.consume_fuel(true);
        let engine = Engine::new(&config);
        let module = Module::new(&engine, &wasm[..]).map_err(|_| invalid())?;
        if module.imports().next().is_some() {
            return Err(invalid());
        }
        let Response::Manifest { manifest } = invoke(&module, Call::Describe)? else {
            return Err(invalid());
        };
        let mut names = std::collections::HashSet::new();
        if manifest.version != ABI_VERSION
            || !valid_name(&manifest.id)
            || manifest.commands.is_empty()
            || manifest.commands.len() > 32
            || manifest.commands.iter().any(|c| {
                !valid_name(&c.name)
                    || !names.insert(&c.name)
                    || c.description.len() > 512
                    || c.input_schema["type"] != "object"
            })
        {
            return Err(invalid());
        }
        Ok(Self { module, manifest })
    }

    pub fn commands(&self, entry: Entry) -> impl Iterator<Item = (String, &CommandSpec)> {
        self.manifest
            .commands
            .iter()
            .filter(move |c| c.entries.contains(&entry))
            .map(|c| (format!("{}.{}", self.manifest.id, c.name), c))
    }

    pub fn plan(&self, entry: Entry, name: &str, value: Value) -> Result<Request, Failure> {
        let (_, spec) = self
            .commands(entry)
            .find(|(n, _)| n == name)
            .ok_or_else(|| {
                Failure::new(
                    "plugin_command",
                    "This command was not registered for this entry.",
                )
            })?;
        let call: Invocation = serde_json::from_value(value).map_err(|_| {
            Failure::new(
                "plugin_arguments",
                "Use action, optional base and arguments.",
            )
        })?;
        if matches!(call.action, Action::Undo | Action::Redo) {
            return Err(Failure::new(
                "permission",
                "Plugin recipes cannot issue history commands.",
            ));
        }
        let result = invoke(
            &self.module,
            Call::Plan {
                command: spec.name.clone(),
                arguments: call.arguments,
            },
        )?;
        let recipe = match result {
            Response::Recipe { recipe } => recipe,
            Response::Error { error } => return Err(error),
            _ => return Err(invalid()),
        };
        if !spec.permits(entry, &recipe) {
            return Err(Failure::new(
                "permission",
                "This recipe exceeds its declared capabilities.",
            ));
        }
        Ok(Request {
            version: VERSION,
            action: call.action,
            base: call.base,
            unit: recipe.unit,
            steps: recipe.steps,
        })
    }

    pub fn tools(&self, entry: Entry, writable: bool) -> impl Iterator<Item = Value> + '_ {
        self.commands(entry).map(move |(name, spec)| {
            let mut actions = vec!["query", "validate", "preview"];
            if writable && spec.permissions.contains(&Capability::ModelWrite) {
                actions.push("apply");
            }
            let mut args = spec.input_schema.clone();
            let defs = args.as_object_mut().and_then(|o| o.remove("$defs"));
            let mut schema = json!({
                "type": "object", "additionalProperties": false,
                "required": ["action", "arguments"],
                "properties": {
                    "action": {"enum":actions},
                    "base": {"type":"string"}, "arguments":args
                }
            });
            if let Some(defs) = defs {
                schema["$defs"] = defs;
            }
            json!({"name":name, "description":spec.description, "inputSchema":schema,
                   "_meta":{"formo/permissions":spec.permissions}})
        })
    }
}
