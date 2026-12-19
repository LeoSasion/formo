// SPDX-License-Identifier: GPL-3.0-or-later
//! Desktop-only command providers. Never take module paths or grants from
//! document data, web requests or pasted recipes.
use crate::api;
use formo_api::{Failure, MAX_REQUEST_BYTES, Reply};
use formo_plugin_host::{Entry, Registry};
use serde_json::{Value, json};
use std::sync::{OnceLock, RwLock, RwLockReadGuard};

struct Providers {
    registry: Registry,
    writable: RwLock<bool>,
}

enum Plan<'a> {
    Local(Value),
    Model(Vec<u8>, bool),
    Extension(formo_plugin_host::Execution<'a>),
}

impl Providers {
    fn configured() -> Result<Self, Failure> {
        let paths = std::env::var_os("FORMO_WASM_PLUGINS")
            .filter(|s| !s.is_empty())
            .map(|s| std::env::split_paths(&s).collect::<Vec<_>>())
            .unwrap_or_default();
        if paths.iter().any(|p| !p.is_absolute()) {
            return Err(Failure::new("plugin", "Use absolute desktop plugin paths."));
        }
        let registry = Registry::load(&paths)?;
        let writable = std::env::var("FORMO_WASM_ALLOW_MODELING").as_deref() == Ok("1");
        Ok(Self {
            registry,
            writable: RwLock::new(writable),
        })
    }

    fn writable(&self) -> bool {
        self.writable.read().is_ok_and(|grant| *grant)
    }

    fn permit(&self, name: &str, write: bool) -> Result<Permit<'_>, Failure> {
        self.permit_tool(name, write, &[])
    }

    fn permit_tool(
        &self,
        name: &str,
        write: bool,
        providers: &[String],
    ) -> Result<Permit<'_>, Failure> {
        let module = self
            .registry
            .permit_with_providers(Entry::Workbench, name, providers)?;
        let revoked = || Failure::new("permission", "Desktop plugin modeling access was revoked.");
        let grant = self.writable.read().map_err(|_| revoked())?;
        if write && !*grant {
            return Err(revoked());
        }
        Ok((module, grant))
    }

    fn plan(&self, mut value: Value) -> Result<Plan<'_>, Failure> {
        let bad = || Failure::new("plugin_arguments", "Supply a registered plugin command.");
        let object = value.as_object_mut().ok_or_else(bad)?;
        let Some(Value::String(name)) = object.remove("plugin") else {
            return Err(bad());
        };
        // Local administrative commands can only reduce existing access.
        // Never interpret a path, grant or model command in this branch.
        if name == "unload" {
            let Some(Value::String(id)) = object.remove("id") else {
                return Err(bad());
            };
            if object.keys().any(|k| k != "base") {
                return Err(bad());
            }
            self.registry.unload(&id)?;
            return Ok(Plan::Local(json!({"unloaded":id})));
        }
        if name == "revoke_modeling" {
            if object.keys().any(|k| k != "base") {
                return Err(bad());
            }
            *self.writable.write().map_err(|_| bad())? = false;
            return Ok(Plan::Local(json!({"modeling":false})));
        }
        if name == "list" {
            if object.keys().any(|k| k != "base") {
                return Err(bad());
            }
            let tools: Vec<_> = self
                .registry
                .tools(Entry::Workbench, self.writable())
                .collect();
            let providers: Vec<_> = self.registry.pointer_providers(Entry::Workbench).collect();
            let views: Vec<_> = self.registry.view_observers(Entry::Workbench).collect();
            let documents = self
                .registry
                .document_observers(Entry::Workbench)
                .collect::<Vec<_>>();
            return Ok(Plan::Local(
                json!({"tools":tools, "providers":providers, "view_observers":views,"document_observers":documents}),
            ));
        }
        let req = match self
            .registry
            .prepare(Entry::Workbench, self.writable(), &name, value)?
        {
            formo_plugin_host::Plan::Model(req) => req,
            formo_plugin_host::Plan::Extension(cmd) => return Ok(Plan::Extension(cmd)),
        };
        let body = serde_json::to_vec(&req).map_err(|_| bad())?;
        if body.len() > MAX_REQUEST_BYTES {
            return Err(Failure::new("limit", "Plugin recipe exceeds 1 MiB."));
        }
        Ok(Plan::Model(body, req.action == formo_api::Action::Apply))
    }
}

/// This function runs on the plugin worker. Use the same desktop transport
/// for every read and the one final commit. No guest sees the session URL.
pub(super) fn execute(
    url: &str,
    name: &str,
    request: formo_api::Request,
) -> Result<Reply, Failure> {
    let disconnected = || Failure::new("workbench", "Cannot read the workbench response.");
    let bytes = serde_json::to_vec(&request).map_err(|_| disconnected())?;
    if bytes.len() > MAX_REQUEST_BYTES {
        return Err(Failure::new("limit", "Plugin request exceeds 1 MiB."));
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let access = permit(name, request.action == formo_api::Action::Apply)?;
    api::fetch(
        api::Request::with_bytes(url.to_owned(), "application/json", bytes),
        move |reply| {
            let _ = tx.send(reply);
        },
    );
    drop(access);
    let data = rx
        .recv()
        .map_err(|_| disconnected())?
        .map_err(|_| disconnected())?;
    serde_json::from_slice(&data).map_err(|_| disconnected())
}

static CONFIG: OnceLock<Result<Providers, Failure>> = OnceLock::new();

type Permit<'a> = (
    formo_plugin_host::DispatchPermit<'a>,
    RwLockReadGuard<'a, bool>,
);

pub(super) fn permit(name: &str, write: bool) -> Result<Permit<'static>, Failure> {
    settings()?.permit(name, write)
}

pub(super) fn permit_tool(
    name: &str,
    write: bool,
    providers: &[String],
) -> Result<Permit<'static>, Failure> {
    settings()?.permit_tool(name, write, providers)
}

// Avoid compiling modules on the UI thread. A worker reports loading
// errors and performs all schema checks before sending its first frame.
pub(super) fn available(name: &str, write: bool, providers: &[String]) -> bool {
    CONFIG
        .get()
        .and_then(|v| v.as_ref().ok())
        .is_none_or(|p| p.permit_tool(name, write, providers).is_ok())
}

fn settings() -> Result<&'static Providers, Failure> {
    CONFIG
        .get_or_init(Providers::configured)
        .as_ref()
        .map_err(Clone::clone)
}

pub(super) fn registry() -> Result<(&'static Registry, bool), Failure> {
    let providers = settings()?;
    Ok((&providers.registry, providers.writable()))
}

/// Run guest compilation and recipe generation off the UI thread. Capture
/// the session URL and displayed base before queuing to prevent retargeting.
pub(super) fn dispatch(
    url: String,
    input: Value,
    finish: impl FnOnce(Result<Vec<u8>, String>) + Send + 'static,
) {
    // Ordinary recipes and history share the same transport, without
    // loading a registry or requesting plugin privileges.
    if input.get("plugin").is_none() {
        return api::fetch(api::json_request(url, input), finish);
    }
    std::thread::spawn(move || {
        let name = input["plugin"].as_str().unwrap_or_default().to_owned();
        let plan = settings().and_then(|providers| providers.plan(input));
        let local = match plan {
            Ok(Plan::Model(body, write)) => match permit(&name, write) {
                Ok(_access) => {
                    return api::fetch(
                        api::Request::with_bytes(url, "application/json", body),
                        finish,
                    );
                }
                Err(error) => json!(Reply::empty("", "").failed(error)),
            },
            Ok(Plan::Extension(cmd)) => {
                let answer = cmd
                    .run(None, |request| execute(&url, &name, request))
                    .unwrap_or_else(|error| Reply::empty("", "").failed(error));
                return finish(serde_json::to_vec(&answer).map_err(|e| e.to_string()));
            }
            Ok(Plan::Local(info)) => info,
            Err(error) => json!(Reply::empty("", "").failed(error)),
        };
        finish(serde_json::to_vec(&local).map_err(|e| e.to_string()));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_implicit_plugins_or_path_arguments() {
        let providers = Providers {
            registry: Registry::default(),
            writable: RwLock::new(true),
        };
        let list = json!({"plugin":"list","base":"displayed"});
        assert!(matches!(providers.plan(list), Ok(Plan::Local(v)) if v["tools"]==json!([])));
        for input in [
            json!({"plugin":"list","action":"apply"}),
            json!({"plugin":"unload","id":"invalid","path":"x.wasm"}),
            json!({"plugin":"unload","id":"invalid","action":"apply"}),
            json!({"plugin":"revoke_modeling","modeling":true}),
            json!({"plugin":"x.wasm","path":"x.wasm"}),
            json!({"plugin":true}),
        ] {
            assert!(providers.plan(input).is_err());
        }
    }

    #[test]
    #[ignore = "requires both compiled WASM examples"]
    fn desktop_grants_and_base_match_real_guest_recipes() {
        let paths = ["FORMO_WALL_WASM", "FORMO_INSPECTOR_WASM"]
            .map(|key| std::path::PathBuf::from(std::env::var_os(key).expect("guest path")));
        let mut providers = Providers {
            registry: Registry::load(&paths).unwrap(),
            writable: RwLock::new(false),
        };
        let Ok(Plan::Local(list)) = providers.plan(json!({"plugin":"list"})) else {
            panic!()
        };
        let tools = list["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 28);
        assert!(tools.iter().any(|t| t["name"] == "formo.inspect.children"));
        assert!(
            tools
                .iter()
                .any(|t| t["name"] == "formo.example.object_state")
        );
        assert!(
            tools
                .iter()
                .any(|t| t["name"] == "formo.example.set_component_height")
        );
        assert!(tools.iter().any(|t| t["name"] == "formo.inspect.totals"));
        assert!(tools.iter().any(|t| t["name"] == "formo.inspect.snap"));
        assert!(
            tools
                .iter()
                .any(|t| t["name"] == "formo.example.rotate_instances")
        );
        for command in [
            "formo.inspect.rays",
            "formo.inspect.trace",
            "formo.inspect.nearest",
            "formo.inspect.sections",
            "formo.inspect.adjacency",
            "formo.inspect.classify",
            "formo.inspect.intersections",
        ] {
            assert!(tools.iter().any(|t| t["name"] == command));
        }
        assert!(tools.iter().any(|t| t["name"] == "formo.inspect.bundle"));
        assert!(tools.iter().any(|t| t["name"] == "formo.inspect.edges"));
        assert!(
            tools
                .iter()
                .any(|t| t["name"] == "formo.inspect.clearances")
        );
        assert!(tools.iter().any(|t| t["name"] == "formo.inspect.preview"));
        assert!(tools.iter().any(|t| t["name"] == "formo.example.recolor"));
        let source = r#"{"plugin":"formo.example.wall","action":"apply","arguments":{"length_mm":4000,"height_mm":3000,"thickness_mm":200}}"#;
        let input = super::super::model_input(source, Some("doc-7")).unwrap();
        assert!(matches!(providers.plan(input.clone()),Err(e) if e.code=="permission"));
        *providers.writable.get_mut().unwrap() = true;
        let Ok(Plan::Model(req, true)) = providers.plan(input) else {
            panic!()
        };
        let req: Value = serde_json::from_slice(&req).unwrap();
        assert_eq!(req["base"], "doc-7");
        assert_eq!(req["action"], "apply");
        assert_eq!(req["steps"].as_array().unwrap().len(), 3);
        assert!(req.get("plugin").is_none());
        let check = json!({"plugin":"formo.inspect.solids","action":"query","base":"doc-8",
            "arguments":{"ids":["柱-1","柱-2"],"include_bounds":true}});
        let Ok(Plan::Model(reply, false)) = providers.plan(check.clone()) else {
            panic!()
        };
        let reply: Value = serde_json::from_slice(&reply).unwrap();
        assert_eq!(reply["base"], "doc-8");
        assert_eq!(reply["steps"][0]["op"], "measure");
        assert_eq!(
            reply["steps"][3],
            json!({"op":"inspect","target":{"id":"柱-2"}})
        );
        let mut denied = check;
        denied["action"] = json!("apply");
        assert!(matches!(providers.plan(denied),Err(e) if e.code=="permission"));
        assert!(providers.permit("formo.example.wall", true).is_ok());
        providers.plan(json!({"plugin":"revoke_modeling"})).unwrap();
        assert!(
            matches!(providers.permit("formo.example.wall",true),Err(e) if e.code=="permission")
        );
        assert!(providers.plan(json!({"plugin":"formo.inspect.solids","action":"query","arguments":{"ids":["柱-1"]}})).is_ok());
        providers
            .plan(json!({"plugin":"unload","id":"formo.example","base":"doc-7"}))
            .unwrap();
        assert!(
            matches!(providers.permit("formo.example.wall",false),Err(e) if e.code=="plugin_unloaded")
        );
        assert!(providers.permit("formo.inspect.solids", false).is_ok());
    }
}

#[cfg(test)]
pub(super) mod live_tests {
    use super::*;

    // The Python fixture starts an isolated local service and owns teardown.
    // This runs the actual background dispatcher and desktop HTTP transport.
    pub(in crate::app::python_console) fn desktop_url() -> String {
        let port: u16 = std::env::var("FORMO_TEST_LOOPBACK_PORT")
            .unwrap()
            .parse()
            .unwrap();
        let session = std::env::var("FORMO_TEST_SESSION").unwrap();
        assert!(
            !session.is_empty()
                && session
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        );
        format!("http://127.0.0.1:{port}/api/session/{session}/model")
    }

    pub(in crate::app::python_console) fn desktop_session()
    -> (String, impl Fn(Value, &str) -> Value) {
        let url = desktop_url();
        let revision = std::env::var("FORMO_TEST_REVISION").unwrap();
        let call = move |args: Value, base: &str| {
            let (tx, rx) = std::sync::mpsc::channel();
            let input = super::super::model_input(&args.to_string(), Some(base)).unwrap();
            dispatch(url.clone(), input, move |r| {
                tx.send(r).unwrap();
            });
            let bytes = rx
                .recv_timeout(std::time::Duration::from_secs(15))
                .unwrap()
                .unwrap();
            serde_json::from_slice::<Value>(&bytes).unwrap()
        };
        (revision, call)
    }

    #[test]
    #[ignore = "started by test_formo_rust_sdk with a temporary document"]
    fn live_desktop_extension() {
        let (revision, call) = desktop_session();
        let commands = call(json!({"plugin":"list"}), &revision);
        assert!(
            commands["tools"]
                .as_array()
                .unwrap()
                .iter()
                .any(|item| item["name"] == "formo.solid.inspect"
                    && item["outputSchema"].is_object())
        );
        let seed = call(
            json!({"version":1,"action":"apply","steps":[
                {"op":"linework","points":[[0,0,0],[1,0,0],[1,1,0],[0,1,0],[0,0,0]]}
            ]}),
            &revision,
        );
        let id = seed["events"][0]["changes"]["created"][0].as_str().unwrap();
        let base = seed["revision"].as_str().unwrap();
        let check = json!({"plugin":"formo.solid.inspect","action":"query",
            "arguments":{"targets":[{"id":id}]}});
        let mut fill =
            json!({"plugin":"formo.solid.fill","action":"preview","arguments":{"ids":[id]}});
        let before = call(check.clone(), base);
        let dry = call(fill.clone(), base);
        assert_eq!(dry["revision"], base);
        assert_eq!(dry["plugin"]["data"], before["plugin"]["data"]);
        assert_eq!(
            dry["plugin"]["data"]["definitions"][0]["loose"],
            json!([0, 1, 2, 3])
        );
        assert_eq!(before, call(check.clone(), base));
        fill["action"] = json!("apply");
        let made = call(fill.clone(), base);
        assert_eq!(made["plugin"]["source_revision"], base);
        assert_eq!(made["events"][0]["changes"]["updated"], json!([id]));
        assert_eq!(made["results"], dry["results"]);
        assert_eq!(call(fill, base)["error"]["code"], "conflict");
        let next = made["revision"].as_str().unwrap();
        let after = call(check.clone(), next);
        assert_eq!(
            after["plugin"]["data"]["definitions"][0]["boundary"],
            json!([0, 1, 2, 3])
        );
        let undo = call(json!({"version":1,"action":"undo"}), next);
        let back = undo["revision"].as_str().unwrap();
        assert_eq!(
            call(check.clone(), back)["plugin"]["data"],
            before["plugin"]["data"]
        );
        let redo = call(json!({"version":1,"action":"redo"}), back);
        assert_eq!(
            call(check, redo["revision"].as_str().unwrap())["plugin"]["data"],
            after["plugin"]["data"]
        );
    }

    #[test]
    #[ignore = "started by test_formo_rust_align with a temporary document"]
    fn live_desktop_align() {
        let (revision, call) = desktop_session();
        let steps = json!({"version":1,"action":"query","steps":[{"op":"list"}]});
        let list = call(steps, &revision);
        let items = list["results"][0]["items"].as_array().unwrap();
        let ids: Vec<_> = items.iter().map(|o| &o["id"]).collect();
        let targets: Vec<_> = ids.iter().map(|id| json!({"id":id})).collect();
        let read =
            json!({"version":1,"action":"query","steps":[{"op":"read_meshes","targets":targets}]});
        let before = call(read.clone(), &revision);
        let mode = std::env::var("FORMO_TEST_ALIGN_SCOPE").unwrap();
        let index = usize::from(mode != "group");
        let handle = &before["results"][0]["instances"][index]["handle"];
        let mut seed = json!({"handle":handle,"face":0});
        let updates = match mode.as_str() {
            "group" => json!([ids[0]]),
            "instance" => {
                seed["scope"] = json!({"kind":"instance"});
                json!([ids[index]])
            }
            "definition" => {
                seed["scope"] = json!({"kind":"definition", "expected":ids.len()});
                json!(ids)
            }
            _ => panic!("Unexpected test scope"),
        };
        let mut args = json!({"plugin":"formo.solid.align","action":"preview",
            "arguments":{"seeds":[seed]}});
        let preview = call(args.clone(), &revision);
        assert_eq!(
            preview["plugin"]["data"]["patches"][0]["reverse"],
            json!([1])
        );
        assert_eq!(call(read.clone(), &revision), before);
        args["action"] = json!("apply");
        let done = call(args, &revision);
        assert_eq!(done["results"], preview["results"]);
        assert_eq!(done["events"][0]["changes"]["updated"], updates);
        let undo = call(
            json!({"version":1,"action":"undo"}),
            done["revision"].as_str().unwrap(),
        );
        let back = undo["revision"].as_str().unwrap();
        assert_eq!(call(read, back)["results"], before["results"]);
        let redo = call(json!({"version":1,"action":"redo"}), back);
        assert_eq!(redo["ok"], true);
    }

    #[test]
    #[ignore = "started by test_formo_model_data with a temporary document"]
    fn live_desktop_levels() {
        let (revision, call) = desktop_session();
        let commands = call(json!({"plugin":"list"}), &revision);
        let tools = commands["tools"].as_array().unwrap();
        for name in [
            "formo.levels.place",
            "formo.levels.assembly",
            "formo.levels.read",
            "formo.levels.lock_layers",
            "formo.levels.grid_lines",
            "formo.levels.import_bundle",
            "formo.levels.export_bundle",
        ] {
            assert!(tools.iter().any(|tool| tool["name"] == name));
        }
        let root = json!({"type_key":"formo.levels:template","resource_id":"标准层","version":"1"});
        let source = call(
            json!({"version":1,"action":"preview","steps":[
                {"op":"put_resources","plugin":"formo.levels","items":[{"ref":root,"data_base64":"AQID"}]},
                {"op":"export_resource_bundle","plugin":"formo.levels","root":root}
            ]}),
            &revision,
        );
        let data = source["results"][1]["data_base64"].as_str().unwrap();
        let installed = call(
            json!({"plugin":"formo.levels.import_bundle","action":"apply",
            "arguments":{"data_base64":data}}),
            &revision,
        );
        assert_eq!(
            installed["events"][0]["changes"]["resource_libraries"],
            json!(["formo.levels"])
        );
        let current = installed["revision"].as_str().unwrap();
        let exported = call(
            json!({"plugin":"formo.levels.export_bundle","action":"query",
            "arguments":{"root":root}}),
            current,
        );
        assert_eq!(exported["results"][0], source["results"][1]);
        let undone = call(json!({"version":1,"action":"undo"}), current);
        let revision = undone["revision"].as_str().unwrap().to_owned();
        let grid = call(
            json!({"plugin":"formo.levels.grid_lines","action":"preview",
                "arguments":{"x_mm":[0,2000,3000],"y_mm":[0,4000]}}),
            &revision,
        );
        assert_eq!(grid["results"][1]["geometry"]["edges"], 5);
        assert_eq!(grid["revision"], revision);
        let seed = call(
            json!({"version":1,"action":"apply","unit":"mm","steps":[
                {"op":"define_layer","name":"楼板"},
                {"op":"box","size":[6000,4000,250],"as":"slab"},
                {"op":"make_component","target":{"ref":"slab"}}
            ]}),
            &revision,
        );
        let id = seed["events"][0]["changes"]["created"][0].as_str().unwrap();
        let rev = seed["revision"].as_str().unwrap();
        let args = json!({"source_id":id,"anchor_mm":[1000,2000],"levels":[
            {"name":"二层","elevation_mm":3000},{"name":"三层","elevation_mm":6100}]});
        let assembled = call(
            json!({"plugin":"formo.levels.assembly","action":"preview",
                "arguments":{"source_id":id,"levels":args["levels"],"name":"Block A",
                   "grid":{"counts":[3,1,1],"spacing":[6000,0,0]}}}),
            rev,
        );
        assert_eq!(assembled["revision"], rev);
        assert_eq!(assembled["results"][1]["geometry"]["faces"], 36);
        assert_eq!(assembled["results"][2]["items"][1]["child_count"], 3);
        let read = json!({"plugin":"formo.levels.read","action":"query","arguments":{}});
        let legacy = call(
            json!({"version":1,"action":"apply","steps":[
                 {"op":"set_document_data","plugin":"formo.levels","value":args}
            ]}),
            rev,
        );
        let before = legacy["revision"].as_str().unwrap();
        let upgrade = json!({"plugin":"formo.levels.upgrade","action":"apply","arguments":{}});
        let migrated = call(upgrade.clone(), before);
        assert_eq!(migrated["plugin"]["data"]["from"], 0);
        assert_eq!(migrated["events"][0]["changes"]["created"], json!([]));
        let now = migrated["revision"].as_str().unwrap();
        let observed = call(read.clone(), now);
        assert_eq!(
            observed["results"][0]["schema"],
            json!({"version":1,"objects":[{"id":id}]})
        );
        assert_eq!(observed["results"][0]["value"], args);
        assert_eq!(call(upgrade, now)["error"]["code"], "schema_current");
        let rollback = call(json!({"version":1,"action":"undo"}), now);
        let after = rollback["revision"].as_str().unwrap();
        assert_eq!(
            call(read.clone(), after)["results"][0],
            json!({"kind":"document_data","plugin":"formo.levels","value":args})
        );
        let clear_legacy = call(json!({"version":1,"action":"undo"}), after);
        let rev = clear_legacy["revision"].as_str().unwrap();

        let mut set = json!({"plugin":"formo.levels.place","action":"apply","arguments":args});
        let mut bad = set.clone();
        bad["arguments"]["source_id"] = json!("missing");
        let failed = call(bad, rev);
        assert_eq!(failed["error"]["code"], "not_found");
        assert_eq!(failed["revision"], rev);
        assert_eq!(call(read.clone(), rev)["results"][0]["value"], Value::Null);
        set["action"] = json!("preview");
        assert_eq!(call(set.clone(), rev)["results"][1]["count"], 2);
        set["action"] = json!("apply");
        let made = call(set, rev);
        assert_eq!(
            made["events"][0]["changes"]["document_data"],
            json!(["formo.levels"])
        );
        let next = made["revision"].as_str().unwrap();
        let schedule = call(read.clone(), next);
        assert_eq!(schedule["results"][0]["value"]["source_id"], id);
        let undo = call(json!({"version":1,"action":"undo"}), next);
        let back = undo["revision"].as_str().unwrap();
        assert_eq!(call(read.clone(), back)["results"][0]["value"], Value::Null);
        let redo = call(json!({"version":1,"action":"redo"}), back);
        assert_eq!(redo["events"][0]["changes"], made["events"][0]["changes"]);
        assert_eq!(
            call(read, redo["revision"].as_str().unwrap())["results"],
            schedule["results"]
        );
        let locked = call(
            json!({"plugin":"formo.levels.lock_layers","action":"apply","arguments":{"names":["楼板"]}}),
            redo["revision"].as_str().unwrap(),
        );
        assert_eq!(
            locked["events"][0]["changes"]["layers_updated"],
            json!(["楼板"])
        );
        assert_eq!(locked["results"][1]["items"][1]["locked"], true);
    }

    #[test]
    #[ignore = "started by test_formo_wasm_plugins with a temporary document"]
    fn live_desktop_wasm_round_trip() {
        let (revision, call) = desktop_session();
        let commands = call(json!({"plugin":"list"}), &revision);
        let tools = commands["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 28);
        assert!(tools.iter().any(|t| t["name"] == "formo.inspect.children"));
        assert!(
            tools
                .iter()
                .any(|t| t["name"] == "formo.example.object_state")
        );
        assert!(
            tools
                .iter()
                .any(|t| t["name"] == "formo.example.set_component_height")
        );
        assert!(tools.iter().any(|t| t["name"] == "formo.inspect.totals"));
        assert!(tools.iter().any(|t| t["name"] == "formo.inspect.snap"));
        assert!(
            tools
                .iter()
                .any(|t| t["name"] == "formo.example.rotate_instances")
        );
        for command in [
            "formo.inspect.rays",
            "formo.inspect.trace",
            "formo.inspect.nearest",
            "formo.inspect.sections",
            "formo.inspect.adjacency",
            "formo.inspect.classify",
            "formo.inspect.intersections",
        ] {
            assert!(tools.iter().any(|t| t["name"] == command));
        }
        assert!(tools.iter().any(|t| t["name"] == "formo.inspect.bundle"));
        assert!(tools.iter().any(|t| t["name"] == "formo.inspect.edges"));
        assert!(
            tools
                .iter()
                .any(|t| t["name"] == "formo.inspect.clearances")
        );
        assert!(tools.iter().any(|t| t["name"] == "formo.inspect.preview"));
        assert!(tools.iter().any(|t| t["name"] == "formo.example.recolor"));
        let wall = json!({"plugin":"formo.example.wall","action":"apply",
            "arguments":{"length_mm":4000,"height_mm":3000,"thickness_mm":200}});
        let created = call(wall.clone(), &revision);
        assert_eq!(created["ok"], true);
        let id = created["events"][0]["changes"]["created"][0]
            .as_str()
            .unwrap();
        let current = created["revision"].as_str().unwrap();
        assert_ne!(current, revision);
        let inspected = call(
            json!({"plugin":"formo.inspect.solids","action":"query",
            "arguments":{"ids":[id],"include_bounds":true}}),
            current,
        );
        assert_eq!(inspected["results"][0], created["results"][2]);
        assert_eq!(inspected["results"][1]["topology"]["watertight"], true);
        assert_eq!(inspected["revision"], current);
        let leaf = call(
            json!({"plugin":"formo.inspect.children","action":"query",
            "arguments":{"id":id}}),
            current,
        );
        assert_eq!(leaf["results"][0]["total"], 0);
        assert_eq!(leaf["revision"], current);
        let totals = call(
            json!({"plugin":"formo.inspect.totals","action":"query",
                "arguments":{"targets":[{"id":id}]}}),
            current,
        );
        assert_eq!(totals["revision"], current);
        assert_eq!(totals["events"], json!([]));
        let row = &totals["results"][0];
        assert_eq!(row["placements"], 1);
        assert_eq!(row["geometry"], created["results"][2]["geometry"]);
        assert_eq!(
            row["volume_m3"],
            inspected["results"][1]["topology"]["volume_m3"]
        );
        let rays = call(
            json!({"plugin":"formo.inspect.rays","action":"query",
            "arguments":{"targets":[{"id":id}],"rays":[
                {"origin":[1500,50,4000],"direction":[0,0,-2]},
                {"origin":[6000,50,4000],"direction":[0,0,-1]}
            ]}}),
            current,
        );
        assert_eq!(rays["revision"], current);
        let hits = &rays["results"][0]["items"];
        assert_eq!(hits[0]["id"], id);
        assert!((hits[0]["distance_m"].as_f64().unwrap() - 1.).abs() < 1e-9);
        assert_eq!(hits[1], Value::Null);
        for (op, cmd, probes) in [
            (
                "trace_rays",
                "formo.inspect.trace",
                json!({"rays":[{"origin":[1500,50,4000],"direction":[0,0,-2]}]}),
            ),
            (
                "nearest_surfaces",
                "formo.inspect.nearest",
                json!({"points":[[1500,50,4000]]}),
            ),
        ] {
            let mut arguments = probes;
            arguments["targets"] = json!([{"id":id}]);
            arguments["with_handles"] = json!(true);
            let guest = call(
                json!({"plugin":cmd,"action":"query","arguments":arguments}),
                current,
            );
            arguments["op"] = json!(op);
            let direct = call(
                json!({"version":1,"unit":"mm","action":"query","steps":[arguments]}),
                current,
            );
            assert_eq!(direct, guest);
            assert_eq!(direct["revision"], current);
            assert_eq!(direct["events"], json!([]));
            let item = &direct["results"][0]["items"][0];
            let point = if op == "trace_rays" {
                assert_eq!(item["total"], 2);
                &item["hits"][0]
            } else {
                assert_eq!(item["ties"], 1);
                &item["hit"]
            };
            assert_eq!(point["face"], hits[0]["face"]);
            assert!((point["distance_m"].as_f64().unwrap() - 1.).abs() < 1e-9);
        }
        let read = |op: &str, cmd: &str, mut arguments: Value| {
            let guest = call(
                json!({"plugin":cmd,"action":"query","arguments":arguments}),
                current,
            );
            arguments["op"] = json!(op);
            let direct = call(
                json!({"version":1,"unit":"mm","action":"query","steps":[arguments]}),
                current,
            );
            assert_eq!(direct, guest);
            assert_eq!(direct["revision"], current);
            assert_eq!(direct["events"], json!([]));
            direct["results"][0].clone()
        };
        let section = read(
            "intersect_planes",
            "formo.inspect.sections",
            json!({"targets":[{"id":id}],"planes":[{"origin":[0,0,1500],"normal":[0,0,7]}]}),
        );
        let features = read(
            "feature_reports",
            "formo.inspect.features",
            json!({"targets":[{"id":id}],"with_handles":true}),
        );
        assert_eq!(features["targets"], section["targets"]);
        assert_eq!(features["items"][0]["planes"].as_array().unwrap().len(), 6);
        let cut = &section["items"][0]["cuts"][0];
        assert_eq!(cut["segments"].as_array().unwrap().len(), 4);
        assert!((cut["contours"][0]["signed_area_m2"].as_f64().unwrap() - 0.8).abs() < 1e-6);
        let metrics = read(
            "intersect_planes",
            "formo.inspect.sections",
            json!({"targets":[{"id":id}],"planes":[{"origin":[0,0,1500],"normal":[0,0,7]}],
                "output":"measures"}),
        );
        assert_eq!(metrics["targets"], section["targets"]);
        assert_eq!(metrics["items"][0]["cuts"][0]["segments"], 4);
        assert_eq!(
            metrics["items"][0]["cuts"][0]["contours"][0]["length_m"],
            cut["contours"][0]["length_m"]
        );
        let classes = read(
            "classify_points",
            "formo.inspect.classify",
            json!({"targets":[{"id":id}],"points":[[1500,50,1500],[1500,50,3000],[1500,50,4000]],"with_handles":true}),
        );
        assert_eq!(classes["targets"], section["targets"]);
        for (i, state) in ["inside", "boundary", "outside"].into_iter().enumerate() {
            assert_eq!(classes["items"][i]["relations"][0]["state"], state);
        }
        assert_eq!(
            classes["items"][1]["relations"][0]["nearest"]["hit"]["face"],
            hits[0]["face"]
        );
        let intersection = read(
            "intersect_elements",
            "formo.inspect.intersections",
            json!({"targets":[{"id":id}],"expected":section["targets"],"pairs":[[
                {"kind":"face","target":0,"index":hits[0]["face"]},
                {"kind":"line","points":[[1500,50,4000],[1500,50,3900]]}
            ]]}),
        );
        assert_eq!(intersection["targets"], section["targets"]);
        let point = &intersection["items"][0]["points"][0];
        for (axis, v) in [1.5, 0.05, 3.].into_iter().enumerate() {
            assert!((point[axis].as_f64().unwrap() - v).abs() < 1e-8);
        }
        let near = read(
            "adjacency",
            "formo.inspect.adjacency",
            json!({"target":{"id":id},"expected":section["targets"][0],
                "elements":[cut["points"][0]["source"],cut["segments"][0]["source"]]}),
        );
        assert_eq!(near["handle"], section["targets"][0]);
        assert_eq!(near["items"][0]["uses"].as_array().unwrap().len(), 2);
        assert_eq!(near["items"][1]["edges"].as_array().unwrap().len(), 4);
        let snaps = call(
            json!({"plugin":"formo.inspect.snap","action":"query",
              "arguments":{"targets":[{"id":id}],"points":[[0,0,-1],[2000,0,3000],[0,600,0],[0,0,1]],"tolerance":2}}),
            current,
        );
        assert_eq!(snaps["revision"], current);
        assert_eq!(snaps["events"], json!([]));
        let snapped = &snaps["results"][0]["items"];
        assert_eq!(snapped[0]["id"], id);
        assert_eq!(snapped[0]["feature"], "vertex");
        assert_eq!(snapped[1]["feature"], "midpoint");
        assert_eq!(snapped[2], Value::Null);
        assert_eq!(snapped[3]["feature"], "edge");
        assert_eq!(snapped[3]["vertex"], Value::Null);
        let edges = call(
            json!({"plugin":"formo.inspect.edges","action":"query",
            "arguments":{"id":id,"offset":11,"limit":3}}),
            current,
        );
        assert_eq!(edges["revision"], current);
        assert_eq!(edges["results"][0]["total"], 12);
        assert_eq!(edges["results"][0]["items"][0]["index"], 11);
        assert_eq!(edges["results"][0]["items"][0]["faces"], 2);
        let turn = call(
            json!({"plugin":"formo.example.rotate_instances","action":"preview",
            "arguments":{"targets":[{"id":id}],"axis":"x","degrees":90}}),
            current,
        );
        assert_eq!(turn["ok"], true);
        assert_eq!(turn["revision"], current);
        assert_eq!(turn["events"], json!([]));
        assert_eq!(turn["results"][0]["first_id"], id);
        let stale = call(wall, &revision);
        assert_eq!(stale["error"]["code"], "conflict");
        assert_eq!(stale["revision"], current);
        let flat = call(
            json!({"version":1,"action":"apply","unit":"mm",
            "steps":[{"op":"polygon","vertices":[[0,0],[4000,0],[4000,3000],[0,3000]],
                      "holes":[[[1000,1000],[2000,1000],[2000,2000],[1000,2000]]]}]}),
            current,
        );
        assert_eq!(flat["ok"], true);
        let sheet = flat["events"][0]["changes"]["created"][0].as_str().unwrap();
        let raised = call(
            json!({"plugin":"formo.example.extrude_profiles","action":"apply",
            "arguments":{"ids":[sheet],"height_mm":250}}),
            flat["revision"].as_str().unwrap(),
        );
        assert_eq!(raised["ok"], true);
        assert_eq!(raised["events"][0]["changes"]["updated"][0], sheet);
        assert_eq!(raised["results"][2]["topology"]["volume_m3"], 2.75);
        let resized = call(
            json!({"plugin":"formo.example.set_heights","action":"apply",
            "arguments":{"ids":[sheet],"height_mm":500}}),
            raised["revision"].as_str().unwrap(),
        );
        assert_eq!(resized["events"][0]["changes"]["updated"], json!([sheet]));
        assert_eq!(resized["results"][2]["topology"]["volume_m3"], 5.5);
        let restore_height = call(
            json!({"version":1,"action":"undo"}),
            resized["revision"].as_str().unwrap(),
        );
        let check = call(
            json!({"plugin":"formo.inspect.solids","action":"query","arguments":{"ids":[sheet]}}),
            restore_height["revision"].as_str().unwrap(),
        );
        assert_eq!(check["results"][0]["topology"]["volume_m3"], 2.75);
        let undo = call(
            json!({"version":1,"action":"undo"}),
            restore_height["revision"].as_str().unwrap(),
        );
        assert_eq!(undo["events"][0]["changes"]["updated"][0], sheet);
        let undone = call(
            json!({"version":1,"action":"undo"}),
            undo["revision"].as_str().unwrap(),
        );
        assert_eq!(undone["events"][0]["changes"]["removed"][0], sheet);
        let events = call(
            json!({"plugin":"formo.inspect.changes","action":"query",
                   "arguments":{"since":revision}}),
            undone["revision"].as_str().unwrap(),
        );
        assert_eq!(events["events"], json!([]));
        assert_eq!(
            events["results"][0]["items"],
            json!([
                created["events"][0],
                flat["events"][0],
                raised["events"][0],
                resized["events"][0],
                restore_height["events"][0],
                undo["events"][0],
                undone["events"][0]
            ])
        );
        assert_eq!(events["results"][0]["next"], undone["revision"]);
        let copies = call(
            json!({"version":1,"action":"apply","unit":"mm",
            "steps":[{"op":"define_material","name":"Brick","rgb":[201,150,99]},
                     {"op":"paint","target":{"id":id},"material":"Brick"},
                     {"op":"make_component","target":{"id":id}},
                     {"op":"place_instances","target":{"id":id},"origins":[[0,0,3000],[6000,0,3000]]}]}),
            undone["revision"].as_str().unwrap(),
        );
        assert_eq!(copies["ok"], true);
        let lock = call(
            json!({"plugin":"formo.example.object_state","action":"apply",
                "arguments":{"targets":[{"id":id}],"operation":"lock"}}),
            copies["revision"].as_str().unwrap(),
        );
        assert_eq!(lock["events"][0]["changes"]["updated"], json!([id]));
        let state = call(
            json!({"version":1,"action":"query","steps":[{"op":"find_objects","filter":{"locked":true}}]}),
            lock["revision"].as_str().unwrap(),
        );
        assert_eq!(state["results"][0]["items"][0]["id"], id);
        assert_eq!(state["results"][0]["items"][0]["editable"], false);
        let unlocked = call(
            json!({"version":1,"action":"undo"}),
            lock["revision"].as_str().unwrap(),
        );
        let shift = call(
            json!({"plugin":"formo.example.shift_instances","action":"apply",
            "arguments":{"source_id":id,"min_mm":[0,0,3000],"max_mm":[6000,0,3000],
                         "delta_mm":[0,0,250],"expected":2}}),
            unlocked["revision"].as_str().unwrap(),
        );
        assert_eq!(shift["ok"], true);
        assert_eq!(
            shift["events"][0]["changes"]["updated"],
            copies["events"][0]["changes"]["created"]
        );
        let checked = call(
            json!({"version":1,"action":"query","unit":"mm",
            "steps":[{"op":"find_objects","filter":{"origin":[6000,0,3250]},"as":"second"}]}),
            shift["revision"].as_str().unwrap(),
        );
        assert_eq!(
            checked["results"][0]["items"][0]["id"],
            copies["events"][0]["changes"]["created"][1]
        );
        let pair_filter = json!({"filter":{"instances_of":{"id":id}},"expected":3});
        let gaps = call(
            json!({"plugin":"formo.inspect.clearances","action":"query",
                "arguments":{"max_gap":10000, "targets":pair_filter}}),
            shift["revision"].as_str().unwrap(),
        );
        let direct_gaps = call(
            json!({"version":1,"action":"query","unit":"mm",
                "steps":[{"op":"check_clearances","max_gap":10000,"targets":pair_filter}]}),
            shift["revision"].as_str().unwrap(),
        );
        assert_eq!(gaps, direct_gaps);
        assert_eq!(gaps["results"][0]["total"], 3);
        assert_eq!(gaps["revision"], shift["revision"]);
        let preview = call(
            json!({"plugin":"formo.inspect.preview","action":"query",
                "arguments":{"view":"iso","size":128,
                    "targets":{"filter":{"instances_of":{"id":id}},"expected":3}}}),
            shift["revision"].as_str().unwrap(),
        );
        assert_eq!(preview["ok"], true);
        assert_eq!(preview["revision"], shift["revision"]);
        let image = &preview["results"][0];
        assert_eq!(image["kind"], "render_selection");
        assert_eq!(image["view"], "iso");
        assert_eq!(image["ids"][0], id);
        assert_eq!(
            image["ids"][2],
            copies["events"][0]["changes"]["created"][1]
        );
        assert!(image["png_base64"].as_str().unwrap().starts_with("iVBORw"));
        let parsed = super::super::model_reply(serde_json::to_vec(&preview).unwrap()).unwrap();
        assert!(!parsed.refresh && !parsed.output.contains("png_base64"));
        assert_eq!(parsed.preview.unwrap().size, [128, 128]);
        let family = call(
            json!({"plugin":"formo.example.set_component_height","action":"apply",
                "arguments":{"source_id":id,"height_mm":2000,"expected":3}}),
            shift["revision"].as_str().unwrap(),
        );
        assert_eq!(family["results"][0]["count"], 3);
        let amounts = call(
            json!({"plugin":"formo.inspect.totals","action":"query",
                "arguments":{"targets":pair_filter}}),
            family["revision"].as_str().unwrap(),
        );
        assert_eq!(amounts["results"][0]["sources"], 1);
        assert!((amounts["results"][0]["volume_m3"].as_f64().unwrap() - 4.8).abs() < 1e-6);
        let prior = call(
            json!({"version":1,"action":"undo"}),
            family["revision"].as_str().unwrap(),
        );
        assert_eq!(
            prior["events"][0]["changes"]["updated"],
            family["events"][0]["changes"]["updated"]
        );
        let back = call(
            json!({"version":1,"action":"undo"}),
            prior["revision"].as_str().unwrap(),
        );
        assert_eq!(
            back["events"][0]["changes"]["updated"],
            shift["events"][0]["changes"]["updated"]
        );
        let colored = call(
            json!({"plugin":"formo.example.recolor","action":"apply",
            "arguments":{"colors":[{"name":"Brick","rgb":[80,42,31]}]}}),
            back["revision"].as_str().unwrap(),
        );
        assert_eq!(
            colored["events"][0]["changes"]["materials_updated"],
            json!(["Brick"])
        );
        let palette = call(
            json!({"version":1,"action":"query","steps":[{"op":"materials"}]}),
            colored["revision"].as_str().unwrap(),
        );
        assert_eq!(
            palette["results"][0]["items"][0]["rgb"],
            json!([80, 42, 31])
        );
        let plain = call(
            json!({"version":1,"action":"undo"}),
            colored["revision"].as_str().unwrap(),
        );
        let restored = call(
            json!({"version":1,"action":"undo"}),
            plain["revision"].as_str().unwrap(),
        );
        assert_eq!(
            restored["events"][0]["changes"]["removed"],
            copies["events"][0]["changes"]["created"]
        );
    }
}
