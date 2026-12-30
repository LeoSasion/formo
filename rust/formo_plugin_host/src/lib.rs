// SPDX-License-Identifier: GPL-3.0-or-later
//! Explicitly loaded, import-free WASM recipe providers. Every invocation
//! starts with a fresh store. Each tool or view subscription keeps one until
//! completion or invalidation. No filesystem, networking or scene callbacks.
mod extension;
mod fuel;
pub mod lifecycle;
mod live;
mod observer;
pub mod presentation;
pub mod stream;
pub mod view;
pub use observer::{Cancellation, EventQuery, Notice, Subscription};
#[cfg(test)]
mod manifest_cost;
mod provider;
mod schema;
mod tool;
pub use formo_plugin_api::provider::{Feature, Suggestion};
pub use formo_plugin_api::tool::{
    Feedback, Handle, InferenceKind, InputPoint, Modifiers, Pick, PickKind, Pointer, PointerPhase,
    ToolContext, ToolEvent,
};
pub use provider::{ProviderBinding, MAX_PROVIDERS};
pub use tool::{ToolSession, ToolStep};
#[cfg(test)]
mod transfer;
pub use extension::{Execution, Plan, MAX_READS};
use formo_api::{Action, Failure, Request, MAX_REQUEST_BYTES, VERSION};
pub use formo_plugin_api::Entry;
use formo_plugin_api::{
    Call, Capability, CommandSpec, ExecutionKind, Manifest, Response, ABI_VERSION,
};
use schema::Contract;
use serde::Deserialize;
use serde_json::{json, Value};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{RwLock, RwLockReadGuard};
use wasmi::{
    Config, Engine, Linker, Memory, Module, Store, StoreLimits, StoreLimitsBuilder, TypedFunc,
};

const MAX_WASM: u64 = 8 * 1024 * 1024;

struct Guest {
    module: RwLock<Option<Module>>,
    manifest: Manifest,
    contracts: Vec<Contract>,
    provider_options: Vec<jsonschema::Validator>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Invocation {
    pub action: Action,
    #[serde(default)]
    pub base: Option<String>,
    /// The caller, never the guest, supplies the host's retry key.
    #[serde(default, deserialize_with = "formo_api::deserialize_operation_id")]
    pub operation_id: Option<String>,
    pub arguments: Value,
}

fn invalid() -> Failure {
    Failure::new(
        "plugin",
        "The plugin could not complete a valid ABI v3 call.",
    )
}

fn call_failed(error: wasmi::Error) -> Failure {
    if matches!(error.as_trap_code(), Some(wasmi::TrapCode::OutOfFuel)) {
        exhausted()
    } else {
        invalid()
    }
}

fn exhausted() -> Failure {
    Failure::new(
        "plugin_budget",
        "The plugin exhausted its execution budget. Reduce the input or use a compact recipe.",
    )
}

const CALL_FUEL: u64 = 20_000_000;

struct Packet(Vec<u8>);

impl std::io::Write for Packet {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if bytes.len() > MAX_REQUEST_BYTES - self.0.len() {
            return Err(std::io::ErrorKind::FileTooLarge.into());
        }
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn encode_call(call: Call) -> Result<Vec<u8>, Failure> {
    let mut packet = Packet(Vec::with_capacity(256));
    formo_plugin_api::write_call(call, &mut packet).map_err(|_| {
        Failure::new(
            "limit",
            "Plugin input exceeds 1 MiB. Reduce the selected data.",
        )
    })?;
    Ok(packet.0)
}

fn invoke(module: &Module, call: Call) -> Result<Response, Failure> {
    Ok(exchange(module, &encode_call(call)?, CALL_FUEL)?.response)
}

struct Exchange {
    response: Response,
    fuel: u64,
    #[cfg(test)]
    memory: usize,
    #[cfg(test)]
    raw: Vec<u8>,
}

/// A store and its typed exports always belong to one activation. Instantiation
/// and the start function consume the same first-call budget as guest code.
struct GuestInstance {
    store: Store<StoreLimits>,
    memory: Memory,
    input: TypedFunc<u32, u32>,
    run: TypedFunc<(), u64>,
    startup: u64,
}

impl GuestInstance {
    fn new(module: &Module, fuel: u64) -> Result<Self, Failure> {
        let limits = StoreLimitsBuilder::new()
            .memory_size(16 * 1024 * 1024)
            .table_elements(16_384)
            .memories(1)
            .tables(1)
            .instances(1)
            .build();
        let mut store = Store::new(module.engine(), limits);
        store.limiter(|limits| limits);
        store.set_fuel(fuel).map_err(|_| invalid())?;
        let instance = Linker::new(module.engine())
            .instantiate_and_start(&mut store, module)
            .map_err(call_failed)?;
        let memory = instance.get_memory(&store, "memory").ok_or_else(invalid)?;
        let input = instance
            .get_typed_func::<u32, u32>(&store, "formo_input_v3")
            .map_err(|_| incompatible())?;
        let run = instance
            .get_typed_func::<(), u64>(&store, "formo_call_v3")
            .map_err(|_| incompatible())?;
        let startup = fuel - store.get_fuel().map_err(|_| invalid())?;
        Ok(Self {
            store,
            memory,
            input,
            run,
            startup,
        })
    }

    fn exchange(&mut self, data: &[u8], fuel: u64) -> Result<Exchange, Failure> {
        self.exchange_checked(data, fuel, &|| Ok(()))
    }

    fn exchange_checked(
        &mut self,
        data: &[u8],
        fuel: u64,
        check: &dyn Fn() -> Result<(), Failure>,
    ) -> Result<Exchange, Failure> {
        let available = fuel
            .checked_sub(std::mem::take(&mut self.startup))
            .ok_or_else(invalid)?;
        self.store.set_fuel(available).map_err(|_| invalid())?;
        let address = fuel::call(&self.input, &mut self.store, data.len() as u32, check)?;
        self.memory
            .write(&mut self.store, address as usize, data)
            .map_err(|_| invalid())?;
        let output = fuel::call(&self.run, &mut self.store, (), check)?;
        let len = output as u32 as usize;
        if len > MAX_REQUEST_BYTES {
            return Err(invalid());
        }
        let mut bytes = vec![0; len];
        self.memory
            .read(&self.store, (output >> 32) as usize, &mut bytes)
            .map_err(|_| invalid())?;
        Ok(Exchange {
            response: serde_json::from_slice(&bytes).map_err(|_| invalid())?,
            fuel: fuel - self.store.get_fuel().map_err(|_| invalid())?,
            #[cfg(test)]
            memory: self.memory.data_size(&self.store),
            #[cfg(test)]
            raw: bytes,
        })
    }
}

fn exchange(module: &Module, data: &[u8], fuel: u64) -> Result<Exchange, Failure> {
    GuestInstance::new(module, fuel)?.exchange(data, fuel)
}

fn unloaded() -> Failure {
    Failure::new(
        "plugin_unloaded",
        "The plugin is no longer active in this host.",
    )
}

/// Order dispatch with unload. Acquire only after the native document
/// is ready and hold through publication. For service transport, drop
/// after handoff, before waiting for a reply. Never run a guest under it.
#[must_use]
pub struct DispatchPermit<'a> {
    command: &'a CommandSpec,
    _loaded: RwLockReadGuard<'a, Option<Module>>,
    _inputs: Vec<RwLockReadGuard<'a, Option<Module>>>,
}

impl DispatchPermit<'_> {
    /// Intersect these declarations with the current host grant. The guest
    /// cannot select another command or borrow a pointer provider's grants.
    pub fn model_write(&self) -> bool {
        self.command.permissions.contains(&Capability::ModelWrite)
    }

    pub fn resource_write(&self) -> bool {
        self.command
            .permissions
            .contains(&Capability::ResourceWrite)
    }
}

impl Guest {
    fn exchange_checked(
        &self,
        bytes: &[u8],
        fuel: u64,
        check: &dyn Fn() -> Result<(), Failure>,
    ) -> Result<Exchange, Failure> {
        check()?;
        let mut instance = GuestInstance::new(&self.module()?, fuel)?;
        instance.exchange_checked(bytes, fuel, &|| {
            check()?;
            drop(self.require_loaded()?);
            Ok(())
        })
    }

    fn require_loaded(&self) -> Result<RwLockReadGuard<'_, Option<Module>>, Failure> {
        let module = self.module.read().map_err(|_| unloaded())?;
        if module.is_none() {
            return Err(unloaded());
        }
        Ok(module)
    }

    fn module(&self) -> Result<Module, Failure> {
        // Wasmi modules share compiled code. Never hold a guard while a
        // guest runs, or while invoking an external model executor.
        self.require_loaded()?
            .as_ref()
            .cloned()
            .ok_or_else(unloaded)
    }

    fn load(path: &Path, engine: &Engine, remaining: &mut u64) -> Result<Self, Failure> {
        if !path.is_file() {
            return Err(invalid());
        }
        let limit = MAX_WASM.min(*remaining);
        let mut wasm = Vec::new();
        std::fs::File::open(path)
            .map_err(|_| invalid())?
            .take(limit + 1)
            .read_to_end(&mut wasm)
            .map_err(|_| invalid())?;
        if wasm.len() as u64 > limit {
            return Err(Failure::new(
                "limit",
                "Plugin exceeds 8 MiB or all modules exceed 32 MiB.",
            ));
        }
        *remaining -= wasm.len() as u64;
        let module = Module::new(engine, &wasm[..]).map_err(|_| invalid())?;
        if module.imports().next().is_some() {
            return Err(invalid());
        }
        let Response::Manifest { manifest } = invoke(&module, Call::Describe)? else {
            return Err(invalid());
        };
        Ok(Self {
            module: RwLock::new(Some(module)),
            manifest,
            contracts: Vec::new(),
            provider_options: Vec::new(),
        })
    }
}

/// Only the native host reads plugin paths. Registry construction is atomic:
/// no command is visible until every selected module has been checked.
#[derive(Default)]
pub struct Registry {
    guests: Vec<Guest>,
    names: std::collections::BTreeMap<String, (usize, usize)>,
    providers: std::collections::BTreeMap<String, (usize, usize)>,
}

pub const MAX_PLUGINS: usize = 16;
const MAX_MODULES_BYTES: u64 = 32 * 1024 * 1024;

fn conflict() -> Failure {
    Failure::new(
        "plugin_conflict",
        "Duplicate plugin ID or fully qualified command name.",
    )
}

fn incompatible() -> Failure {
    Failure::new(
        "plugin_version",
        "Rebuild the plugin for ABI v3 and model protocol v1.",
    )
}

fn duplicate<T: Eq>(values: &[T]) -> bool {
    values
        .iter()
        .enumerate()
        .any(|(i, value)| values[..i].contains(value))
}

fn register(
    names: &mut std::collections::BTreeMap<String, (usize, usize)>,
    index: usize,
    manifest: &Manifest,
) -> Result<(), Failure> {
    if manifest.abi_version != ABI_VERSION || manifest.model_version != VERSION {
        return Err(incompatible());
    }
    if !formo_api::valid_plugin_name(&manifest.id)
        || !(1..=32).contains(&(manifest.commands.len() + manifest.providers.len()))
    {
        return Err(invalid());
    }
    for spec in &manifest.providers {
        provider::validate(spec)?;
    }
    for (number, spec) in manifest.commands.iter().enumerate() {
        if spec
            .tool
            .as_ref()
            .is_some_and(|t| t.session_version != formo_plugin_api::tool::SESSION_VERSION)
        {
            return Err(Failure::new(
                "plugin_version",
                "Unsupported tool session version.",
            ));
        }
        if !formo_api::valid_plugin_name(&spec.name)
            || spec.description.trim().is_empty()
            || spec.description.len() > 512
            || duplicate(&spec.permissions)
            || duplicate(&spec.entries)
            || matches!(
                spec.execution,
                ExecutionKind::Extension
                    | ExecutionKind::Observer
                    | ExecutionKind::ViewObserver
                    | ExecutionKind::DocumentObserver
            ) != spec.output_schema.is_some()
            || (spec.execution == ExecutionKind::Observer
                && (spec.permissions != [Capability::ModelRead]
                    || (spec.input_schema != EventQuery::schema()
                        && spec.input_schema != EventQuery::schema_with_reparentings())))
            || (spec.execution == ExecutionKind::Extension
                && spec.multiple_parent_changes().is_none())
            || (spec.execution == ExecutionKind::Tool) != spec.tool.is_some()
            || spec.input_schema["type"] != "object"
            || spec
                .output_schema
                .as_ref()
                .is_some_and(|schema| schema["type"] != "object")
            || spec.tool.as_ref().is_some_and(|tool| {
                tool.options["type"] != "object" || !spec.entries.contains(&Entry::Workbench)
            })
            || spec.entries.is_empty()
            || match spec.execution {
                ExecutionKind::ViewObserver => {
                    spec.permissions != [Capability::ViewRead]
                        || spec.entries != [Entry::Workbench]
                        || spec.input_schema != view::ViewFilter::schema()
                }
                ExecutionKind::DocumentObserver => {
                    spec.permissions != [Capability::DocumentLifecycle]
                        || spec.entries != [Entry::Workbench]
                        || spec.input_schema != lifecycle::DocumentFilter::schema()
                }
                _ => {
                    !spec.permissions.contains(&Capability::ModelRead)
                        || spec.permissions.contains(&Capability::DocumentLifecycle)
                        || spec.permissions.contains(&Capability::ViewRead)
                }
            }
            || spec.permissions.contains(&Capability::ResourceWrite)
                && !spec.permissions.contains(&Capability::ModelWrite)
        {
            return Err(invalid());
        }
        // Dots are valid in both parts, so "a.b" + "c" can collide
        // with "a" + "b.c" even though the two plugin IDs differ.
        let name = format!("{}.{}", manifest.id, spec.name);
        if names.insert(name, (index, number)).is_some() {
            return Err(conflict());
        }
    }
    Ok(())
}

impl Registry {
    pub fn load(paths: &[PathBuf]) -> Result<Self, Failure> {
        if paths.len() > MAX_PLUGINS {
            return Err(Failure::new("limit", "Load up to 16 plugins per session."));
        }
        let mut registry = Self::default();
        if paths.is_empty() {
            return Ok(registry);
        }
        let mut config = Config::default();
        config.consume_fuel(true);
        let engine = Engine::new(&config);
        let mut remaining = MAX_MODULES_BYTES;
        let mut schema_bytes = 0;
        for path in paths {
            let mut guest = Guest::load(path, &engine, &mut remaining)?;
            if registry
                .guests
                .iter()
                .any(|g| g.manifest.id == guest.manifest.id)
            {
                return Err(conflict());
            }
            schema_bytes += formo_api::json_byte_len(&guest.manifest).map_err(|_| invalid())?;
            if schema_bytes > MAX_REQUEST_BYTES {
                return Err(Failure::new(
                    "limit",
                    "Combined plugin manifests exceed 1 MiB.",
                ));
            }
            register(&mut registry.names, registry.guests.len(), &guest.manifest)?;
            registry.register_providers(&mut guest)?;
            guest.contracts = guest
                .manifest
                .commands
                .iter()
                .map(Contract::compile)
                .collect::<Result<_, _>>()?;
            registry.guests.push(guest);
        }
        Ok(registry)
    }

    /// Drop this provider in memory for the lifetime of this registry.
    /// Never change its files, saved document data or other providers.
    pub fn unload(&self, id: &str) -> Result<(), Failure> {
        let guest = self
            .guests
            .iter()
            .find(|g| g.manifest.id == id)
            .ok_or_else(|| Failure::new("plugin_command", "Unknown plugin ID."))?;
        let module = guest
            .module
            .write()
            .map_err(|_| unloaded())?
            .take()
            .ok_or_else(unloaded)?;
        drop(module);
        Ok(())
    }

    /// Final check for queued requests. An accepted transaction already
    /// handed to the model must still run to completion or roll back.
    pub fn permit(&self, entry: Entry, name: &str) -> Result<DispatchPermit<'_>, Failure> {
        self.permit_with_providers(entry, name, &[])
    }

    fn commands(&self, entry: Entry) -> impl Iterator<Item = (&str, &CommandSpec)> {
        self.names.iter().filter_map(move |(name, &(i, j))| {
            let guest = &self.guests[i];
            drop(guest.require_loaded().ok()?);
            let spec = &guest.manifest.commands[j];
            spec.entries
                .contains(&entry)
                .then_some((name.as_str(), spec))
        })
    }

    /// Obtain a static recipe. Call prepare for commands that inspect the model.
    pub fn plan(
        &self,
        entry: Entry,
        writable: bool,
        name: &str,
        value: Value,
    ) -> Result<Request, Failure> {
        match self.prepare(entry, writable, name, value)? {
            Plan::Model(req) => Ok(req),
            Plan::Extension(_) => Err(Failure::new(
                "plugin_query",
                "Run this command in a document session.",
            )),
        }
    }

    pub fn prepare(
        &self,
        entry: Entry,
        writable: bool,
        name: &str,
        value: Value,
    ) -> Result<Plan<'_>, Failure> {
        self.prepare_checked(entry, writable, name, value, &|_| Ok(()))
    }

    /// The host owns this check. It must only inspect current authorization
    /// and cancellation state, without executing guest or model code.
    pub fn prepare_checked(
        &self,
        entry: Entry,
        writable: bool,
        name: &str,
        value: Value,
        check: &dyn Fn(Action) -> Result<(), Failure>,
    ) -> Result<Plan<'_>, Failure> {
        let unavailable = || {
            Failure::new(
                "plugin_command",
                "This command was not registered for this entry.",
            )
        };
        let &(i, j) = self.names.get(name).ok_or_else(unavailable)?;
        let guest = &self.guests[i];
        let spec = &guest.manifest.commands[j];
        if !spec.entries.contains(&entry) || spec.execution.is_desktop_observer() {
            return Err(unavailable());
        }
        drop(guest.require_loaded()?);
        let call: Invocation = serde_json::from_value(value).map_err(|_| {
            Failure::new(
                "plugin_arguments",
                "Use action, arguments and optional base or operation_id.",
            )
        })?;
        check(call.action)?;
        if spec.execution == ExecutionKind::Observer && call.action != Action::Query {
            return Err(Failure::new("permission", "Observers accept query only."));
        }
        if matches!(call.action, Action::Undo | Action::Redo) {
            return Err(Failure::new(
                "permission",
                "Plugin recipes cannot issue history commands.",
            ));
        }
        if call.action == Action::Apply
            && (!writable || !spec.permissions.contains(&Capability::ModelWrite))
        {
            return Err(Failure::new(
                "permission",
                "This plugin invocation is read-only.",
            ));
        }
        if let Some(id) = &call.operation_id {
            if call.action != Action::Apply {
                return Err(Failure::new(
                    "invalid_operation_id",
                    "Use operation_id on a plugin apply call only.",
                ));
            }
            formo_api::check_operation_id(id)?;
        }
        let contract = &guest.contracts[j];
        contract
            .input
            .validate(&call.arguments)
            .map_err(|error| match error.kind().keyword() {
                "minItems" | "maxItems" => Failure::new(
                    "limit",
                    "Use the number of items declared by the command schema.",
                ),
                _ => Failure::new("plugin_arguments", "Check the command input schema."),
            })?;
        if matches!(
            spec.execution,
            ExecutionKind::Extension | ExecutionKind::Observer
        ) {
            return Ok(Plan::Extension(Execution {
                guest,
                output: contract.output.as_ref().ok_or_else(invalid)?,
                spec,
                entry,
                invocation: call,
            }));
        }
        let result = guest
            .exchange_checked(
                &encode_call(Call::Plan {
                    command: spec.name.clone(),
                    arguments: call.arguments,
                })?,
                CALL_FUEL,
                &|| check(call.action),
            )?
            .response;
        let recipe = match result {
            Response::Recipe { recipe } => recipe,
            Response::Error { error } => return Err(error),
            _ => return Err(invalid()),
        };
        if !spec.permits_for(&guest.manifest.id, entry, &recipe) {
            return Err(Failure::new(
                "permission",
                "This recipe exceeds its declared capabilities.",
            ));
        }
        drop(guest.require_loaded()?);
        Ok(Plan::Model(Request {
            version: VERSION,
            action: call.action,
            base: call.base,
            operation_id: call.operation_id,
            unit: recipe.unit,
            steps: recipe.steps,
        }))
    }

    pub fn tools(&self, entry: Entry, writable: bool) -> impl Iterator<Item = Value> + '_ {
        self.tool_schemas(entry, writable, false)
    }

    /// Use the entry-filtered registry for both listings and exact lookups.
    pub fn tool(&self, entry: Entry, writable: bool, name: &str) -> Option<Value> {
        self.commands(entry)
            .find(|(id, spec)| *id == name && !spec.execution.is_desktop_observer())
            .map(|(_, spec)| Self::definition(name, spec, writable, false))
    }

    pub fn tool_schemas(
        &self,
        entry: Entry,
        writable: bool,
        compact: bool,
    ) -> impl Iterator<Item = Value> + '_ {
        self.commands(entry)
            .filter(|(_, spec)| !spec.execution.is_desktop_observer())
            .map(move |(name, spec)| Self::definition(name, spec, writable, compact))
    }

    fn definition(name: &str, spec: &CommandSpec, writable: bool, compact: bool) -> Value {
        let mut actions = if spec.execution == ExecutionKind::Observer {
            vec!["query"]
        } else {
            vec!["query", "validate", "preview"]
        };
        if writable && spec.permissions.contains(&Capability::ModelWrite) {
            actions.push("apply");
        }
        let mut args = if compact {
            json!({"type":"object", "description":"Call formo_describe with this command name for the argument schema."})
        } else {
            spec.input_schema.clone()
        };
        let defs = args.as_object_mut().and_then(|o| o.remove("$defs"));
        let mut schema = json!({
            "type": "object", "additionalProperties": false,
            "required": ["action", "arguments"],
            "properties": {
                "action": {"enum":actions},
                "base": {"type":"string"}
            }
        });
        if actions.contains(&"apply") {
            schema["properties"]["operation_id"] = json!({
                "type":"string", "pattern":formo_api::OPERATION_ID_PATTERN, "minLength":32, "maxLength":32,
                "description":"Optional retry ID for apply. Reuse the same ID and base after a lost reply."
            });
        }
        schema["properties"]["arguments"] = args;
        if let Some(defs) = defs {
            schema["$defs"] = defs;
        }
        let mut tool = json!({"name":name, "description":spec.description,
                   "_meta":{"formo/permissions":spec.permissions,"formo/entries":spec.entries,"formo/abi":ABI_VERSION,
                       "formo/model":VERSION, "formo/execution":spec.execution}});
        tool["inputSchema"] = schema;
        if let Some(contract) = &spec.tool {
            tool["_meta"]["formo/tool"] = if compact {
                json!(true)
            } else {
                json!(contract)
            };
        }
        if !compact {
            // Publish the common model envelope once per discovered command.
            // Extension-specific definitions resolve from this root.
            let mut result = json!({
                "type":"object",
                "required":["version","ok","document_id","revision","unit","results","events"],
                "properties":{
                    "version":{"const":VERSION}, "ok":{"type":"boolean"},
                    "document_id":{"type":"string"}, "revision":{"type":"string"},
                    "operation_revision":{"type":"string"},
                    "unit":{"const":"m"}, "results":{"type":"array"}, "events":{"type":"array"},
                    "error":{"type":"object"}
                }
            });
            if let Some(mut data) = spec.output_schema.clone() {
                if let Some(defs) = data.as_object_mut().and_then(|o| o.remove("$defs")) {
                    result["$defs"] = defs;
                }
                result["properties"]["plugin"] = json!({
                    "type":"object", "required":["command","source_revision","data"],
                    "properties":{"command":{"const":name},"source_revision":{"type":"string"},"data":data}
                });
            }
            tool["outputSchema"] = result;
        }
        tool
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires both compiled WASM examples"]
    fn registered_plans_respect_grants_at_each_entry() {
        let paths = ["FORMO_WALL_WASM", "FORMO_INSPECTOR_WASM"]
            .map(|key| PathBuf::from(std::env::var_os(key).expect("guest path")));
        let mut registry = Registry::load(&paths).unwrap();
        // Prove that a real guest running out of fuel is reported separately
        // from a host rejecting an array length before it enters the guest.
        let packet = encode_call(Call::Describe).unwrap();
        let limited = exchange(&registry.guests[0].module().unwrap(), &packet, 1);
        assert!(matches!(limited, Err(error) if error.code == "plugin_budget"));
        let build = json!({"action":"apply","base":"r-7","arguments":{
            "length_mm":4000,"height_mm":3000,"thickness_mm":200}});
        let inspect = json!({"action":"query","arguments":{"ids":["a","b"]}});
        for entry in [Entry::Cli, Entry::Mcp, Entry::Workbench] {
            assert_eq!(registry.tools(entry, true).count(), 33);
            let name = "formo.example.scale";
            let scale = json!({"action":"apply","base":"r-7","arguments":{
                "target":{"id":"panel"},"factors":[1.25,1.5,2.],"anchor":[1.,0.,0.5]}});
            assert!(matches!(
                registry.plan(entry, false, name, scale.clone()),
                Err(e) if e.code == "permission"
            ));
            let plan = registry.plan(entry, true, name, scale).unwrap();
            assert!(matches!(
                &plan.steps[..],
                [formo_api::Step::Scale { factors, anchor, .. }]
                if factors == &[1.25, 1.5, 2.] && anchor == &[1., 0., 0.5]
            ));
            let name = "formo.example.gable_wall";
            let gable = json!({"action":"apply","base":"r-7","arguments":{
                "length_mm":8000,"thickness_mm":200,"eaves_mm":3000,"ridge_mm":4600}});
            assert!(matches!(
                registry.plan(entry, false, name, gable.clone()),
                Err(e) if e.code == "permission"
            ));
            let plan = registry.plan(entry, true, name, gable).unwrap();
            assert!(matches!(
                &plan.steps[1],
                formo_api::Step::EditTopology {
                    edit: formo_api::TopologyEdit::ClosePath { eye: None },
                    ..
                }
            ));
            let name = "formo.example.perimeter_walls";
            let room = json!({"action":"apply","base":"r-7","arguments":{
                "vertices_mm":[[0,0],[8000,0],[8000,6000],[0,6000]],
                "offset_mm":-200,"height_mm":3000}});
            assert!(matches!(
                registry.plan(entry, false, name, room.clone()),
                Err(e) if e.code == "permission"
            ));
            let writable = registry.plan(entry, true, name, room).unwrap();
            assert!(matches!(
                &writable.steps[2],
                formo_api::Step::EditTopology {
                    edit: formo_api::TopologyEdit::PullFace { face: 1, .. },
                    ..
                }
            ));
            let features =
                json!({"action":"query","arguments":{"targets":[{"id":"a"}],"with_handles":true}});
            let name = "formo.inspect.features";
            let read = registry.plan(entry, false, name, features.clone()).unwrap();
            assert!(matches!(
                read.steps.as_slice(),
                [formo_api::Step::FeatureReports {
                    with_handles: true,
                    ..
                }]
            ));
            let mut write = features;
            write["action"] = json!("apply");
            write["base"] = json!("r-7");
            assert!(matches!(registry.plan(entry, true, name, write),
                Err(error) if error.code == "permission"));
            let part=registry.plan(entry,false,"formo.inspect.solids",
                json!({"action":"query","arguments":{"ids":[{"root_id":"block","path":["floor","column"]}],"include_bounds":true}})).unwrap();
            assert!(matches!(part.steps.as_slice(),[
                formo_api::Step::Measure{target:formo_api::Target::Member{root_id,path}},
                formo_api::Step::Inspect{..}
            ] if root_id=="block" && path==&["floor","column"]));
            let branch = registry.plan(entry,false,"formo.inspect.children",
                json!({"action":"query","arguments":{"id":"tower","path":["floor"],"offset":2,"limit":4}})).unwrap();
            assert!(matches!(branch.steps.as_slice(),
                [formo_api::Step::ListChildren { path, offset:2, limit:4, .. }] if path == &["floor"]));
            let body = json!({"action":"apply","base":"r-7","arguments":{
                "targets":{"filter":{"hidden":true},"expected":1},"operation":"show"}});
            let op = "formo.example.object_state";
            assert!(registry.plan(entry, false, op, body.clone()).is_err());
            let state = registry.plan(entry, true, op, body).unwrap();
            assert!(matches!(
                state.steps.as_slice(),
                [formo_api::Step::EditObjects {
                    edit: formo_api::ObjectEdit::SetHidden { hidden: false },
                    ..
                }]
            ));
            let resize = json!({"action":"apply","base":"r-7","arguments":{
                "source_id":"one","expected":3,"height_mm":2750}});
            let tool = "formo.example.set_component_height";
            assert!(registry.plan(entry, false, tool, resize.clone()).is_err());
            let change = registry.plan(entry, true, tool, resize).unwrap();
            assert_eq!(change.unit, formo_api::Unit::Mm);
            assert!(matches!(
                change.steps.as_slice(),
                [formo_api::Step::SetComponentHeight {
                    expected: 3,
                    height: 2750.,
                    ..
                }]
            ));
            let totals = registry.plan(entry, false, "formo.inspect.totals",
                json!({"action":"query","arguments":{"targets":{"filter":{"layer":"Layer 0"},"expected":5000}}})).unwrap();
            assert_eq!(totals.unit, formo_api::Unit::Mm);
            assert!(matches!(
                totals.steps.as_slice(),
                [formo_api::Step::SummarizeObjects {
                    targets: formo_api::EditTargets::Matching { expected: 5000, .. }
                }]
            ));
            let tree = registry.plan(entry, false, "formo.inspect.totals",
                json!({"action":"query","arguments":{"assembly":{"root_id":"block","path":["floor"]}}})).unwrap();
            assert!(
                matches!(tree.steps.as_slice(), [formo_api::Step::SummarizeAssembly {
                target: formo_api::Target::Member { root_id, path }
            }] if root_id == "block" && path == &["floor"])
            );
            let snaps = registry
                .plan(
                    entry,
                    false,
                    "formo.inspect.snap",
                    json!({"action":"query","arguments":{
                        "targets":[{"id":"one"}],"points":[[0,1,0]],"tolerance":1,"feature":"vertex"
                    }}),
                )
                .unwrap();
            assert!(matches!(
                snaps.steps.as_slice(),
                [formo_api::Step::SnapPoints {
                    feature: Some(formo_api::SnapFeature::Vertex),
                    include_hidden: false,
                    ..
                }]
            ));
            assert_eq!(snaps.unit, formo_api::Unit::Mm);
            let pick = json!({"action":"query","arguments":{
                "targets":[{"id":"one"}],"rays":[{"origin":[0,0,10],"direction":[0,0,-1]}]
            }});
            let rays = registry
                .plan(entry, false, "formo.inspect.rays", pick)
                .unwrap();
            assert!(matches!(
                rays.steps.as_slice(),
                [formo_api::Step::CastRays { .. }]
            ));
            assert_eq!(rays.unit, formo_api::Unit::Mm);
            let bundle = registry
                .plan(
                    entry,
                    false,
                    "formo.inspect.bundle",
                    json!({"action":"query","arguments":{"data_base64":"AA=="}}),
                )
                .unwrap();
            assert!(matches!(
                bundle.steps.as_slice(),
                [formo_api::Step::InspectResourceBundle { .. }]
            ));
            let edges = registry
                .plan(
                    entry,
                    false,
                    "formo.inspect.edges",
                    json!({"action":"query","arguments":{"id":"g","offset":17,"limit":12}}),
                )
                .unwrap();
            assert!(matches!(
                edges.steps.as_slice(),
                [formo_api::Step::ListEdges {
                    offset: 17,
                    limit: 12,
                    ..
                }]
            ));
            let check = registry
                .plan(entry, false, "formo.inspect.clearances",
                      json!({"action":"query","arguments":{"targets":{"filter":{"layer":"Layer 0"},"expected":2},"max_gap":250}}))
                .unwrap();
            assert!(matches!(
                check.steps.as_slice(),
                [formo_api::Step::CheckClearances {
                    offset: 0,
                    limit: 50,
                    ..
                }]
            ));
            assert_eq!(check.unit, formo_api::Unit::Mm);
            let image = registry
                .plan(
                    entry,
                    false,
                    "formo.inspect.preview",
                    json!({
                        "action":"query","arguments":{"targets":[{"id":"a"}],"view":"back"}
                    }),
                )
                .unwrap();
            assert!(matches!(
                image.steps.as_slice(),
                [formo_api::Step::RenderSelection {
                    size: 256,
                    view: formo_api::PreviewView::Back,
                    ..
                }]
            ));
            let subtree = registry.plan(
                entry, false, "formo.inspect.preview",
                json!({"action":"query","arguments":{"assembly":{"root_id":"root","path":["east"]},"view":"iso","size":128}}),
            ).unwrap();
            assert!(matches!(subtree.steps.as_slice(),
                [formo_api::Step::RenderAssembly {
                    target: formo_api::Target::Member { root_id, path }, view: formo_api::PreviewView::Iso, size: 128
                }] if root_id == "root" && path == &["east"]));
            let palette = json!({"action":"apply","base":"7","arguments":{
                "colors":[{"name":"墙","rgb":[231,207,143]}]}});
            assert_eq!(
                registry
                    .plan(entry, false, "formo.example.recolor", palette.clone())
                    .unwrap_err()
                    .code,
                "permission"
            );
            let recolor = registry
                .plan(entry, true, "formo.example.recolor", palette)
                .unwrap();
            assert_eq!(
                json!(recolor.steps),
                json!([{"op":"set_material_color","name":"墙","rgb":[231,207,143]}])
            );
            let turn = "formo.example.rotate_instances";
            let mut rotate = json!({"action":"preview","arguments":{
                "targets":[{"id":"a"}],"axis":"y","degrees":-90,"pivot_mm":[100,200,300]}});
            for degrees in [json!(-90), json!(37.125)] {
                rotate["arguments"]["degrees"] = degrees.clone();
                let tilted = registry.plan(entry, false, turn, rotate.clone()).unwrap();
                assert_eq!(
                    json!(tilted.steps),
                    json!([{"op":"edit_objects",
                    "targets":[{"id":"a"}],"edit":{"op":"rotate","axis":"y",
                    "degrees":degrees.as_f64().unwrap(),"pivot":[100.,200.,300.]}}])
                );
            }
            rotate["action"] = json!("apply");
            assert_eq!(
                registry.plan(entry, false, turn, rotate).unwrap_err().code,
                "permission"
            );
            let mirror = "formo.example.mirror_instances";
            let selection = json!({"action":"preview","arguments":{
                "targets":[{"id":"a"},{"id":"b"}],"axis":"x","at_mm":250}});
            let mirrored = registry
                .plan(entry, false, mirror, selection.clone())
                .unwrap();
            assert!(matches!(
                mirrored.steps.as_slice(),
                [formo_api::Step::EditObjects {
                    edit: formo_api::ObjectEdit::Mirror {
                        axis: formo_api::MirrorAxis::X,
                        at: Some(250.)
                    },
                    ..
                }]
            ));
            let mut apply = selection;
            apply["action"] = json!("apply");
            assert_eq!(
                registry.plan(entry, false, mirror, apply).unwrap_err().code,
                "permission"
            );
            let shift = "formo.example.shift_instances";
            let request = json!({"action":"apply","base":"r-7","arguments":{
                "source_id":"c","min_mm":[0,0,3000],"max_mm":[1000,1000,3000],
                "delta_mm":[0,50,0],"expected":2}});
            assert_eq!(
                registry
                    .plan(entry, false, shift, request.clone())
                    .unwrap_err()
                    .code,
                "permission"
            );
            let shifted = registry.plan(entry, true, shift, request).unwrap();
            assert!(matches!(
                shifted.steps.as_slice(),
                [formo_api::Step::EditObjects {
                    targets: formo_api::EditTargets::Matching { expected: 2, .. },
                    edit: formo_api::ObjectEdit::Translate { .. }
                }]
            ));
            let page = registry
                .plan(
                    entry,
                    false,
                    "formo.inspect.changes",
                    json!({"action":"query","arguments":{"since":"doc-3"}}),
                )
                .unwrap();
            assert!(
                matches!(page.steps.as_slice(), [formo_api::Step::ChangesSince{since, limit:16, filter:None}] if since=="doc-3")
            );
            let extrude = "formo.example.extrude_profiles";
            let profiles = json!({"action":"apply","base":"r-7","arguments":{"ids":["x","y"],"height_mm":250}});
            assert_eq!(
                registry
                    .plan(entry, false, extrude, profiles.clone())
                    .unwrap_err()
                    .code,
                "permission"
            );
            let height = "formo.example.set_heights";
            assert_eq!(
                registry
                    .plan(entry, false, height, profiles.clone())
                    .unwrap_err()
                    .code,
                "permission"
            );
            let edit = registry
                .plan(entry, true, height, profiles.clone())
                .unwrap();
            assert_eq!(edit.base.as_deref(), Some("r-7"));
            assert_eq!(edit.steps.len(), 6);
            assert_eq!(
                json!(edit.steps[3]),
                json!({"op":"set_height","target":{"id":"y"},"height":250.0})
            );
            let raised = registry.plan(entry, true, extrude, profiles).unwrap();
            assert_eq!(raised.steps.len(), 6);
            assert_eq!(raised.base.as_deref(), Some("r-7"));
            let name = "formo.example.wall";
            assert_eq!(
                registry
                    .plan(entry, false, name, build.clone())
                    .unwrap_err()
                    .code,
                "permission"
            );
            let answer = registry.plan(entry, true, name, build.clone()).unwrap();
            assert_eq!(answer.steps.len(), 3);
            assert_eq!(answer.base.as_deref(), Some("r-7"));
            let read = registry
                .plan(entry, false, "formo.inspect.solids", inspect.clone())
                .unwrap();
            assert_eq!(read.steps.len(), 2);
        }
        // A restricted registration is invisible and cannot be invoked by name.
        let (m, n) = registry.names["formo.example.wall"];
        registry.guests[m].manifest.commands[n].entries = vec![Entry::Cli];
        let shown: Vec<_> = registry.tools(Entry::Workbench, true).collect();
        assert_eq!(shown.len() + 1, registry.tools(Entry::Cli, true).count());
        assert!(!shown
            .iter()
            .any(|tool| tool["name"] == "formo.example.wall"));
        assert!(shown
            .iter()
            .any(|tool| tool["name"] == "formo.example.extrude_profiles"));
        assert_eq!(
            registry
                .plan(Entry::Mcp, true, "formo.example.wall", build)
                .unwrap_err()
                .code,
            "plugin_command"
        );
    }

    #[test]
    #[ignore = "requires the compiled levels WASM guest"]
    fn registered_plans_cannot_impersonate_another_data_owner() {
        let file = PathBuf::from(std::env::var_os("FORMO_LEVELS_WASM").expect("guest path"));
        let mut registry = Registry::load(&[file]).unwrap();
        let args = json!({"action":"apply","base":"rev","arguments":{
            "source_id":"slab", "levels":[{"name":"L2","elevation_mm":3200}] }});
        let place = "formo.levels.place";
        let read = "formo.levels.read";
        for entry in [Entry::Cli, Entry::Mcp, Entry::Workbench] {
            let input = json!({"action":"apply","base":"rev","arguments":{"data_base64":"AA=="}});
            let load = "formo.levels.import_bundle";
            assert_eq!(
                registry
                    .plan(entry, false, load, input.clone())
                    .unwrap_err()
                    .code,
                "permission"
            );
            let import = registry.plan(entry, true, load, input.clone()).unwrap();
            assert!(import.steps[0].writes_resources());
            assert_eq!(import.steps[0].data_owner(), Some("formo.levels"));
            let key = "formo.levels.assembly";
            let assembly = json!({"action":"apply","base":"rev","arguments":{"source_id":"slab",
                "name":"B","levels":args["arguments"]["levels"],"grid":{"spacing":[1000,0,0],"counts":[4,1,1]}}});
            assert_eq!(
                registry
                    .plan(entry, false, key, assembly.clone())
                    .unwrap_err()
                    .code,
                "permission"
            );
            let building = registry.plan(entry, true, key, assembly).unwrap();
            assert_eq!(building.steps.len(), 3);
            assert!(matches!(
                &building.steps[0],
                formo_api::Step::PlaceAssembly { .. }
            ));
            assert!(!building.steps[0].writes_resources());
            assert!(building.steps[1..].iter().all(|s| !s.writes()));
            let lock = json!({"action":"apply","base":"rev","arguments":{"names":["L2","L3"]}});
            let key = "formo.levels.lock_layers";
            assert_eq!(
                registry
                    .plan(entry, false, key, lock.clone())
                    .unwrap_err()
                    .code,
                "permission"
            );
            let layers = registry.plan(entry, true, key, lock).unwrap();
            assert_eq!(layers.steps.len(), 3);
            assert!(layers.steps[..2]
                .iter()
                .all(|s| s.writes_resources() && s.data_owner().is_none()));
            assert!(!layers.steps[2].writes());
            let query = json!({"action":"query","arguments":{}});
            let r = registry.plan(entry, false, read, query.clone()).unwrap();
            assert_eq!(r.steps[0].data_owner(), Some("formo.levels"));
            assert_eq!(
                registry
                    .plan(entry, false, place, args.clone())
                    .unwrap_err()
                    .code,
                "permission"
            );
            // Placing levels now reads the prior record before returning
            // the combined write. Check the namespace on both exchanges.
            let run = |registry: &Registry, permitted: bool| {
                let Plan::Extension(plan) =
                    registry.prepare(entry, true, place, args.clone()).unwrap()
                else {
                    panic!("Expected a document query before placement");
                };
                let mut calls = 0;
                let result = plan.run(None, |req| {
                    assert!(permitted, "Wrong namespace reached the document");
                    assert_eq!(req.base.as_deref(), Some("rev"));
                    calls += 1;
                    assert_eq!(req.steps[0].data_owner(), Some("formo.levels"));
                    let mut reply = formo_api::Reply::empty("doc", "rev");
                    if calls == 1 {
                        assert_eq!(req.action, Action::Query);
                        assert!(matches!(
                            req.steps.as_slice(),
                            [formo_api::Step::GetDocumentData { .. }]
                        ));
                        reply.results.push(formo_api::Outcome::DocumentData {
                            plugin: "formo.levels".into(),
                            value: None,
                            schema: None,
                        });
                    } else {
                        assert_eq!(req.action, Action::Apply);
                        assert!(req.steps[0].writes_resources());
                        assert!(matches!(
                            req.steps.as_slice(),
                            [
                                formo_api::Step::SetDocumentData {
                                    schema: Some(_),
                                    ..
                                },
                                formo_api::Step::PlaceInstances { .. }
                            ]
                        ));
                    }
                    Ok(reply)
                });
                if permitted {
                    assert!(result.unwrap().plugin.is_some());
                    assert_eq!(calls, 2);
                } else {
                    assert_eq!(result.unwrap_err().code, "permission");
                    assert_eq!(calls, 0);
                }
            };
            run(&registry, true);
            // Even when the loaded module returns a well-formed recipe, the
            // host must check its target against the currently mounted ID.
            registry.guests[0].manifest.id = "formo.levels.other".into();
            assert_eq!(
                registry.plan(entry, true, load, input).unwrap_err().code,
                "permission"
            );
            run(&registry, false);
            assert_eq!(
                registry.plan(entry, false, read, query).unwrap_err().code,
                "permission"
            );
            registry.guests[0].manifest.id = "formo.levels".into();
        }
    }

    fn manifest(id: &str, name: &str) -> Manifest {
        Manifest {
            id: id.into(),
            abi_version: ABI_VERSION,
            model_version: VERSION,
            providers: Vec::new(),
            commands: vec![CommandSpec {
                name: name.into(),
                execution: ExecutionKind::Recipe,
                description: "Inspect".into(),
                entries: vec![Entry::Workbench],
                permissions: vec![Capability::ModelRead],
                input_schema: json!({"type":"object"}),
                output_schema: None,
                tool: None,
            }],
        }
    }

    #[test]
    fn route_collisions_are_global_including_dotted_names() {
        let mut names = Default::default();
        register(&mut names, 0, &manifest("a.b", "c")).unwrap();
        assert_eq!(
            register(&mut names, 1, &manifest("a", "b.c"))
                .unwrap_err()
                .code,
            "plugin_conflict"
        );
        let mut same = manifest("a", "b");
        same.commands.push(same.commands[0].clone());
        assert_eq!(
            register(&mut names, 1, &same).unwrap_err().code,
            "plugin_conflict"
        );
        let many = vec![PathBuf::new(); MAX_PLUGINS + 1];
        assert!(matches!(Registry::load(&many), Err(e) if e.code=="limit"));
    }

    #[test]
    fn version_capability_and_execution_claims_fail_closed() {
        let make = || manifest("test.contract", "probe");
        let check = |m: &Manifest| register(&mut Default::default(), 0, m);
        for (abi, model) in [
            (ABI_VERSION - 1, VERSION),
            (ABI_VERSION + 1, VERSION),
            (ABI_VERSION, VERSION + 1),
        ] {
            let mut m = make();
            m.abi_version = abi;
            m.model_version = model;
            assert_eq!(check(&m).unwrap_err().code, "plugin_version");
        }
        let mut m = make();
        m.commands[0].permissions.push(Capability::ModelRead);
        assert!(check(&m).is_err());
        m = make();
        m.commands[0].entries.push(Entry::Workbench);
        assert!(check(&m).is_err());
        m = make();
        m.commands[0].output_schema = Some(json!({"type":"object"}));
        assert!(check(&m).is_err());
        m.commands[0].execution = ExecutionKind::Extension;
        assert!(check(&m).is_ok());
        let mut extension = m.clone();
        extension.commands[0].input_schema["properties"] =
            json!({"x-formo-event-page":{"type":"string"}});
        assert!(check(&extension).is_ok());
        assert_eq!(extension.commands[0].multiple_parent_changes(), Some(false));
        extension.commands[0].input_schema["x-formo-event-page"] = json!(2);
        assert!(check(&extension).is_ok());
        m.commands[0].execution = ExecutionKind::Observer;
        assert!(check(&m).is_err()); // cannot substitute a custom read
        m.commands[0].input_schema = EventQuery::schema();
        assert!(check(&m).is_ok());
        assert_eq!(m.commands[0].multiple_parent_changes(), Some(false));
        let mut multi = m.clone();
        let schema = EventQuery::schema_with_reparentings();
        let mut expected = EventQuery::schema();
        assert!(expected.get("x-formo-event-page").is_none());
        expected["x-formo-event-page"] = json!(2);
        assert_eq!(schema, expected);
        multi.commands[0].input_schema = schema.clone();
        assert!(check(&multi).is_ok());
        assert_eq!(multi.commands[0].multiple_parent_changes(), Some(true));
        assert!(schema::compile(&schema)
            .unwrap()
            .is_valid(&json!({"since":"r0"})));
        for value in [
            json!(1),
            json!("2"),
            json!(null),
            json!(3),
            json!(2.0),
            json!(false),
            json!([2]),
            json!({"version":2}),
        ] {
            extension.commands[0].input_schema["x-formo-event-page"] = value.clone();
            assert!(check(&extension).is_err());
            multi.commands[0].input_schema["x-formo-event-page"] = value;
            assert!(check(&multi).is_err());
        }
        for input in [EventQuery::schema(), schema] {
            multi.commands[0].input_schema = input;
            multi.commands[0].input_schema["extra"] = json!(true);
            assert!(check(&multi).is_err());
        }
        for capability in [Capability::DocumentData, Capability::ModelWrite] {
            m.commands[0].permissions.push(capability);
            assert!(check(&m).is_err());
            m.commands[0].permissions.pop();
        }
        let mut v = m.clone();
        v.commands[0].execution = ExecutionKind::ViewObserver;
        v.commands[0].entries = vec![Entry::Workbench];
        v.commands[0].permissions = vec![Capability::ViewRead];
        assert!(check(&v).is_err());
        v.commands[0].input_schema = view::ViewFilter::schema();
        assert!(check(&v).is_ok());
        for cap in [
            Capability::ModelRead,
            Capability::ModelWrite,
            Capability::ResourceWrite,
            Capability::DocumentData,
        ] {
            v.commands[0].permissions.push(cap);
            assert!(check(&v).is_err());
            v.commands[0].permissions.pop();
        }
        v.commands[0].entries.push(Entry::Cli);
        assert!(check(&v).is_err());
        v.commands[0].entries.pop();
        v.commands[0].output_schema = None;
        assert!(check(&v).is_err());
        let mut d = m.clone();
        let spec = &mut d.commands[0];
        spec.execution = ExecutionKind::DocumentObserver;
        spec.entries = vec![Entry::Workbench];
        spec.permissions = vec![Capability::DocumentLifecycle];
        spec.input_schema = lifecycle::DocumentFilter::schema();
        assert!(check(&d).is_ok());
        for cap in [
            Capability::ViewRead,
            Capability::ModelRead,
            Capability::ModelWrite,
            Capability::ResourceWrite,
            Capability::DocumentData,
        ] {
            d.commands[0].permissions.push(cap);
            assert!(check(&d).is_err());
            d.commands[0].permissions.pop();
        }
        d.commands[0].entries.push(Entry::Mcp);
        assert!(check(&d).is_err());
        d.commands[0].entries.pop();
        d.commands[0].input_schema = view::ViewFilter::schema();
        assert!(check(&d).is_err());
        for cap in [Capability::DocumentLifecycle, Capability::ViewRead] {
            let mut wrong = make();
            wrong.commands[0].permissions.push(cap);
            assert!(check(&wrong).is_err());
        }
        m.commands[0].execution = ExecutionKind::Tool;
        m.commands[0].tool = Some(formo_plugin_api::tool::ToolContract {
            session_version: formo_plugin_api::tool::SESSION_VERSION,
            options: json!({"type":"object"}),
            coalesce_moves: false,
        });
        assert!(check(&m).is_err());
        m.commands[0].output_schema = None;
        assert!(check(&m).is_ok());
        let tool = m.commands[0].tool.as_ref().unwrap();
        let old = serde_json::to_value(tool).unwrap();
        assert!(old.get("coalesce_moves").is_none());
        assert!(
            !serde_json::from_value::<formo_plugin_api::tool::ToolContract>(old)
                .unwrap()
                .coalesce_moves
        );
        m.commands[0].tool.as_mut().unwrap().session_version = 1;
        assert_eq!(check(&m).unwrap_err().code, "plugin_version");
        m.commands[0].tool = None;
        assert!(check(&m).is_err());
        for (key, bad) in [
            ("permissions", json!(["model_read", "unknown"])),
            ("entries", json!(["automatic"])),
            ("execution", json!("implicit")),
            ("execution", Value::Null),
        ] {
            let mut value = serde_json::to_value(make()).unwrap();
            value["commands"][0][key] = bad;
            assert!(serde_json::from_value::<Manifest>(value).is_err());
        }
        for key in ["execution", "permissions", "entries", "input_schema"] {
            let mut value = serde_json::to_value(make()).unwrap();
            value["commands"][0].as_object_mut().unwrap().remove(key);
            assert!(serde_json::from_value::<Manifest>(value).is_err());
        }
    }

    #[test]
    fn registration_requires_usable_entry_schema_and_permissions() {
        for mut m in [manifest("a", "b"), manifest("a", "a.b")] {
            let mut names = Default::default();
            m.commands[0].permissions.clear();
            assert!(register(&mut names, 0, &m).is_err());
            m.commands[0].permissions = vec![Capability::ModelRead, Capability::ResourceWrite];
            assert!(register(&mut names, 0, &m).is_err());
            m.commands[0].permissions.push(Capability::ModelWrite);
            m.commands[0].entries.clear();
            assert!(register(&mut names, 0, &m).is_err());
            m.commands[0].entries.push(Entry::Mcp);
            m.commands[0].input_schema = json!({"type":"array"});
            assert!(register(&mut names, 0, &m).is_err());
            m.commands[0].input_schema = json!({"type":"object"});
            m.id = "a..b".into();
            assert!(register(&mut names, 0, &m).is_err());
        }
    }
}
