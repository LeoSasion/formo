// SPDX-License-Identifier: GPL-3.0-or-later
use formo_plugin_api::{
    Call, Capability::*, Command, Entry::*, Failure, Recipe, Response, Step, Unit,
};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Args {
    limit: usize,
}
struct List;
impl Command for List {
    type Arguments = Args;
    const NAME: &'static str = "objects";
    const DESCRIPTION: &'static str = "First page";
    const ENTRIES: &'static [formo_plugin_api::Entry] = &[Cli, Workbench];
    const PERMISSIONS: &'static [formo_plugin_api::Capability] = &[ModelRead];
    fn plan(args: Args) -> Result<Recipe, Failure> {
        Ok(Recipe {
            unit: Unit::M,
            steps: vec![Step::List {
                offset: 0,
                limit: args.limit,
            }],
        })
    }
}
formo_plugin_api::export_plugin!("example", List);

fn plan(args: serde_json::Value) -> Response {
    let bytes = serde_json::to_vec(&Call::Plan {
        command: "objects".into(),
        arguments: args,
    })
    .unwrap();
    serde_json::from_slice(&formo_plugin_api::dispatch(&bytes, handle)).unwrap()
}

#[test]
fn guest_receives_only_typed_arguments_and_declares_its_entries() {
    let Response::Manifest { manifest } = handle(Call::Describe) else {
        panic!()
    };
    let spec = &manifest.commands[0];
    assert_eq!(manifest.abi_version, formo_plugin_api::ABI_VERSION);
    assert_eq!(manifest.model_version, formo_plugin_api::MODEL_VERSION);
    assert_eq!(spec.execution, formo_plugin_api::ExecutionKind::Recipe);
    assert_eq!(spec.input_schema["additionalProperties"], false);
    let Response::Recipe { recipe } = plan(json!({"limit":20})) else {
        panic!()
    };
    assert!(spec.permits(Cli, &recipe));
    assert!(spec.permits(Workbench, &recipe));
    assert!(!spec.permits(Mcp, &recipe));
    for bad in [
        json!({"limit":1,"action":"apply"}),
        json!({"limit":1,"base":"v"}),
        json!({"limit":"1"}),
        json!({}),
    ] {
        let Response::Error { error } = plan(bad) else {
            panic!()
        };
        assert_eq!(error.code, "plugin_arguments");
    }
}

#[test]
fn one_undeclared_write_invalidates_the_whole_plan() {
    let mut spec = List::spec();
    let mut recipe = List::plan(Args { limit: 50 }).unwrap();
    recipe.steps.push(Step::Cylinder {
        name: None,
        alias: None,
        origin: [0.; 3],
        radius: 1.,
        height: 2.,
        segments: 768,
    });
    assert!(!spec.permits(Cli, &recipe));
    spec.permissions.push(ModelWrite);
    assert!(spec.permits(Cli, &recipe));
    recipe.steps.push(Step::DefineMaterial {
        name: "砖".into(),
        rgb: [180, 40, 10],
    });
    assert!(!spec.permits(Cli, &recipe));
    spec.permissions.push(ResourceWrite);
    assert!(spec.permits(Cli, &recipe));
    assert!(!spec.permits(Mcp, &recipe));
    spec.permissions = vec![ResourceWrite, ModelWrite];
    assert!(!spec.permits(Cli, &recipe));
    spec.permissions = vec![ResourceWrite, ModelRead];
    assert!(!spec.permits(Cli, &recipe));
}

#[test]
fn layer_commands_use_the_same_capabilities_as_the_host() {
    let mut spec = List::spec();
    let mut recipe = List::plan(Args { limit: 10 }).unwrap();
    recipe.steps.push(Step::Layers {
        offset: 0,
        limit: 10,
    });
    assert!(spec.permits(Cli, &recipe));
    spec.permissions.push(ModelWrite);
    for step in [
        Step::DefineLayer { name: "A".into() },
        Step::ActivateLayer { name: "A".into() },
    ] {
        recipe.steps.push(step);
        assert!(!spec.permits(Cli, &recipe));
        spec.permissions.push(ResourceWrite);
        assert!(spec.permits(Cli, &recipe));
        spec.permissions.pop();
        recipe.steps.pop();
    }
}

#[test]
fn document_record_grants_are_exact_even_for_dotted_namespace_prefixes() {
    let mut spec = List::spec();
    let mut recipe = Recipe {
        unit: Unit::M,
        steps: vec![Step::GetDocumentData {
            plugin: "org.levels".into(),
        }],
    };
    assert!(!spec.permits_for("org.levels", Cli, &recipe));
    spec.permissions.push(DocumentData);
    assert!(spec.permits_for("org.levels", Cli, &recipe));
    assert!(!spec.permits(Cli, &recipe));
    for wrong in ["org", "org.levels.east", "Org.levels", ""] {
        assert!(!spec.permits_for(wrong, Cli, &recipe));
    }
    assert!(!spec.permits_for("org.levels", Mcp, &recipe));
    recipe.steps.push(Step::SetDocumentData {
        plugin: "org.levels".into(),
        value: json!({"unit":"mm"}),
        schema: None,
    });
    assert!(!spec.permits_for("org.levels", Cli, &recipe));
    spec.permissions.push(ModelWrite);
    assert!(!spec.permits_for("org.levels", Cli, &recipe));
    spec.permissions.push(ResourceWrite);
    assert!(spec.permits_for("org.levels", Cli, &recipe));
    recipe.steps.push(Step::GetDocumentData {
        plugin: "different".into(),
    });
    assert!(!spec.permits_for("org.levels", Cli, &recipe));
}
