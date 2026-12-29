// SPDX-License-Identifier: GPL-3.0-or-later
//! Legacy layer folder order, native FM version gates and document transactions.
use formo_api::{EventEntry, EventSource, Reply};
use formo_core::model::{Access, Document, RequestControl};
use serde_json::{json, Value};

fn qt() -> Value {
    serde_json::from_slice(include_bytes!("fixtures/qt-scenes.fm")).unwrap()
}

fn native(d: &Document) -> Value {
    serde_json::from_slice(&d.export_fm()).unwrap()
}

#[test]
fn layer_folders_legacy_implicit_child_preserves_order_and_namespaces() {
    let mut input = qt();
    input["scene"]["layer_folders"] = json!(["Roof", "Empty", "Upper"]);
    input["scene"]["layers"][1]["folder"] = json!("Detail");
    input["scene"]["layer_folder_parents"] = json!({"Detail":"Roof","Roof":"Upper"});
    let d = Document::from_fm(&serde_json::to_vec(&input).unwrap()).unwrap();
    let saved = native(&d);
    assert_eq!(saved["igz_format"], 43);
    assert_eq!(saved["layer_content_format"], 20);
    assert_eq!(
        saved["scene"]["native_layer_folders"],
        json!([{"name":"Roof","parent":"Upper"},{"name":"Empty"},
               {"name":"Upper"},{"name":"Detail","parent":"Roof"}])
    );
    assert_eq!(saved["scene"]["layers"], input["scene"]["layers"]);
    assert!(saved["scene"].get("layer_folders").is_none());
    assert!(saved["scene"].get("layer_folder_parents").is_none());
    let bytes = d.export_fm();
    assert_eq!(Document::from_fm(&bytes).unwrap().export_fm(), bytes);
}

fn open(input: &Value) -> Document {
    Document::from_fm(&serde_json::to_vec(input).unwrap()).unwrap()
}

fn reopen(d: &Document) -> Document {
    let bytes = d.export_fm();
    let reopened = Document::from_fm(&bytes).unwrap();
    assert_eq!(reopened.export_fm(), bytes);
    reopened
}

fn reject(input: &Value, case: &str) {
    assert!(
        Document::from_fm(&serde_json::to_vec(input).unwrap()).is_err(),
        "{case}"
    );
}

fn request(d: &mut Document, access: Access, action: &str, steps: Value) -> Reply {
    let req = json!({"version":1,"action":action,"steps":steps,"base":d.status().revision});
    d.execute_from(
        access,
        serde_json::from_value(req).unwrap(),
        &RequestControl::default(),
        &EventSource {
            entry: EventEntry::Workbench,
            ..Default::default()
        },
    )
}

fn folder(edit: Value) -> Value {
    json!({"op":"edit_layer_folder","edit":edit})
}

fn new_hidden_layer(name: &str, parent: Option<&str>) -> Value {
    let mut edit = json!({"kind":"create_layer_hidden_in_scenes","name":name});
    if let Some(parent) = parent {
        edit["parent"] = json!(parent);
    }
    folder(edit)
}

#[test]
fn new_layer_hidden_in_scenes_preserves_qt_views_and_is_one_edit() {
    for parent in [None, Some("Upper")] {
        let mut input = qt();
        input["scene"]["active_layer"] = json!("Roof");
        input["scene"]["layer_folders"] = json!(["Upper"]);
        input["scene"]["section_planes"] = json!([{
            "uid":43,"point":[2,0,0],"normal":[1,0,0],"name":"East","symbol":"E","layer":"Roof"
        }]);
        input["scene"]["saved_views"][0]["section"]["active"] = json!(43);
        let mut d = open(&input);
        let prior = d.export_fm();
        let base = d.status().revision;
        let mut expected = native(&d);
        let create = new_hidden_layer("Atrium", parent);
        let preview = request(&mut d, Access::OWNER, "preview", json!([create]));
        assert!(preview.ok && preview.events.is_empty(), "{preview:?}");
        assert_eq!(d.status().revision, base);
        assert_eq!(d.export_fm(), prior);
        let check = |r: &Reply, undo: bool| {
            assert!(r.ok && r.events.len() == 1, "{r:?}");
            let c = &r.events[0].changes;
            assert!(c.scenes_changed && c.active_layer.is_none());
            assert_eq!(c.layer_folders_changed, parent.is_some());
            assert!(!c.sections_changed && c.layers_updated.is_empty());
            if undo {
                assert_eq!(c.layers_removed, ["Atrium"]);
            } else {
                assert_eq!(c.layers_added, ["Atrium"]);
            }
        };
        check(&apply(&mut d, create), false);
        let mut row = json!({"name":"Atrium"});
        if let Some(folder) = parent {
            row["folder"] = json!(folder);
        }
        expected["scene"]["layers"]
            .as_array_mut()
            .unwrap()
            .push(row);
        let views = &mut expected["scene"]["named_scenes"]["views"];
        views[0]["hidden_layers"] = json!(["Atrium", "Roof"]);
        views[1]["hidden_layers"] = json!(["Atrium"]);
        assert_eq!(native(&d), expected);
        assert!(d.layer_usage().held.contains("Atrium"));
        let saved = d.export_fm();
        let limited = Access {
            resources: false,
            ..Access::OWNER
        };
        assert!(!request(&mut d, limited, "undo", json!([])).ok);
        assert_eq!(d.export_fm(), saved);
        check(&history(&mut d, "undo", false), true);
        assert_eq!(d.export_fm(), prior);
        assert!(!d.layer_usage().held.contains("Atrium"));
        assert!(!request(&mut d, limited, "redo", json!([])).ok);
        assert_eq!(d.export_fm(), prior);
        check(&history(&mut d, "redo", false), false);
        assert_eq!(d.export_fm(), saved);

        let mut d = reopen(&d);
        apply(
            &mut d,
            json!({"op":"rename_layer","name":"Atrium","new_name":"Zinc"}),
        );
        apply(
            &mut d,
            json!({"op":"edit_scene","edit":{"kind":"add","name":"Later",
                "camera":{"target":[0,1,2],"distance":8.25,"yaw":0.1,"pitch":0.4,"fov_deg":45.,"perspective":true}
            }}),
        );
        let mut d = reopen(&d);
        let scene = &native(&d)["scene"];
        let views = &scene["named_scenes"]["views"];
        assert_eq!(views[0]["hidden_layers"], json!(["Roof", "Zinc"]));
        assert_eq!(views[1]["hidden_layers"], json!(["Zinc"]));
        assert_eq!(views[2]["hidden_layers"], json!([]));
        for (index, visible) in [(1usize, false), (2, true)] {
            apply(
                &mut d,
                json!({"op":"edit_scene","edit":{"kind":"show","id":views[index]["id"]}}),
            );
            let drawing = d.drawing(&mut Default::default()).unwrap();
            assert_eq!(drawing.layers[2].visible, visible);
            assert_eq!(drawing.active_layer, "Roof");
        }
    }
}

#[test]
fn new_layer_hidden_in_scenes_skips_empty_book_and_ordinary_creation() {
    let mut d = Document::default();
    let initial = d.export_fm();
    let added = apply(&mut d, new_hidden_layer("First", None));
    assert!(!added.events[0].changes.scenes_changed);
    assert!(reopen(&d).scenes().views.is_empty());
    assert!(history(&mut d, "undo", false).ok);
    assert_eq!(d.export_fm(), initial);
    let mut d = open(&qt());
    let before = d.scenes().clone();
    for step in [
        folder(json!({"kind":"create","name":"Project"})),
        folder(json!({"kind":"create_layer","name":"Grid","parent":"Project"})),
        json!({"op":"define_layer","name":"Floor"}),
    ] {
        let r = apply(&mut d, step);
        assert!(!r.events[0].changes.scenes_changed);
    }
    assert_eq!(reopen(&d).scenes(), &before);
}

#[test]
fn new_layer_hidden_in_scenes_rejects_invalid_stale_or_cancelled_requests() {
    let mut d = open(&qt());
    let before = (d.status(), d.export_fm());
    let step = new_hidden_layer("Ceiling", None);
    for steps in [
        json!([new_hidden_layer("Roof", None)]),
        json!([new_hidden_layer("Layer 0", None)]),
        json!([new_hidden_layer(" ", None)]),
        json!([new_hidden_layer("Ceiling", Some("Gone"))]),
        json!([step, {"op":"define_layer","name":"Other"}]),
    ] {
        let r = request(&mut d, Access::OWNER, "apply", steps);
        assert!(!r.ok && r.events.is_empty(), "{r:?}");
        assert_eq!((d.status(), d.export_fm()), before);
    }
    let wb = EventSource {
        entry: EventEntry::Workbench,
        ..Default::default()
    };
    let valid: formo_api::Request = serde_json::from_value(json!({
        "version":1,"base":d.status().revision,"action":"apply","steps":[step]
    }))
    .unwrap();
    let mut stale = valid.clone();
    stale.base = Some("stale".into());
    let mut unbound = valid.clone();
    unbound.base = None;
    let limited = Access {
        resources: false,
        ..Access::OWNER
    };
    for (access, source, req) in [
        (Access::READ, wb.clone(), valid.clone()),
        (limited, wb.clone(), valid.clone()),
        (Access::OWNER, EventSource::default(), valid.clone()),
        (
            Access::OWNER,
            EventSource {
                plugin_command: Some("example.layers".into()),
                ..wb.clone()
            },
            valid.clone(),
        ),
        (Access::OWNER, wb.clone(), stale),
        (Access::OWNER, wb.clone(), unbound),
    ] {
        let r = d.execute_from(access, req, &RequestControl::default(), &source);
        assert!(!r.ok && r.events.is_empty(), "{r:?}");
        assert_eq!((d.status(), d.export_fm()), before);
    }
    let control = RequestControl::default();
    assert!(control.cancel());
    let r = d.execute_from(Access::OWNER, valid, &control, &wb);
    assert!(!r.ok && r.events.is_empty(), "{r:?}");
    assert_eq!(r.error.unwrap().code, "cancelled");
    assert_eq!((d.status(), d.export_fm()), before);
}

fn apply(d: &mut Document, step: Value) -> Reply {
    let r = request(d, Access::OWNER, "apply", json!([step]));
    assert!(r.ok && r.events.len() == 1, "{r:?}");
    r
}

fn history(d: &mut Document, action: &str, remove: bool) -> Reply {
    request(
        d,
        Access {
            remove,
            ..Access::OWNER
        },
        action,
        json!([]),
    )
}

fn listed(d: &mut Document) -> Value {
    let before = d.status().revision;
    let r = request(d, Access::READ, "query", json!([{"op":"layer_folders"}]));
    assert!(r.ok && r.events.is_empty(), "{r:?}");
    assert_eq!(d.status().revision, before);
    let value = json!(r);
    assert_eq!(value["results"][0]["kind"], "layer_folders");
    let items = &value["results"][0]["items"];
    assert_eq!(items, &json!(d.layer_folders()));
    items.clone()
}

#[test]
fn layer_folders_empty_tables_keep_the_previous_encoding_and_empty_folders_survive() {
    let mut input = qt();
    let control = open(&input).export_fm();
    let model = &mut input["scene"];
    model["layer_folders"] = json!([]);
    model["layer_folder_parents"] = json!({});
    assert_eq!(open(&input).export_fm(), control);
    input["scene"]["layer_folders"] = json!(["Empty"]);
    let mut d = reopen(&open(&input));
    assert_eq!(listed(&mut d), json!([{"name":"Empty"}]));
    let remove = folder(json!({"kind":"remove","name":"Empty"}));
    let r = request(
        &mut d,
        Access {
            remove: true,
            ..Access::OWNER
        },
        "apply",
        json!([remove]),
    );
    assert!(r.ok && r.events.len() == 1, "{r:?}");
    assert_eq!(d.export_fm(), control);
    assert!(listed(&mut d).as_array().unwrap().is_empty());
}

#[test]
fn layer_folders_document_order_is_independent_of_file_tree_order() {
    for implicit in [true, false] {
        let mut input = qt();
        let model = &mut input["scene"];
        model["active_layer"] = json!("Roof");
        model["layers"] = json!([{"name":"Layer 0"},{"name":"Roof","folder":"B"},
            {"name":"Trim","folder":"B"},{"name":"Deck","folder":"A"}]);
        model["layer_folders"] = if implicit {
            json!(["屋面"])
        } else {
            json!(["A", "B", "屋面"])
        };
        model["layer_folder_parents"] = json!({"B":"屋面","A":"屋面"});
        let mut d = reopen(&open(&input));
        let expected = if implicit {
            json!([{"name":"屋面"},{"name":"B","parent":"屋面"},{"name":"A","parent":"屋面"}])
        } else {
            json!([{"name":"A","parent":"屋面"},{"name":"B","parent":"屋面"},{"name":"屋面"}])
        };
        assert_eq!(listed(&mut d), expected);
        let saved = native(&d);
        assert_eq!(saved["scene"]["layers"], input["scene"]["layers"]);
        assert_eq!(saved["scene"]["active_layer"], "Roof");
        let control = native(&open(&qt()));
        for field in [
            "groups",
            "protos",
            "named_scenes",
            "dimension_style",
            "ifc_namespace",
        ] {
            assert_eq!(saved["scene"][field], control["scene"][field], "{field}");
        }
    }
    let mut input = qt();
    input.as_object_mut().unwrap().remove("layout");
    input["scene"]["layers"][1]["folder"] = json!("Roof");
    let mut implicit = reopen(&open(&input));
    assert_eq!(listed(&mut implicit), json!([{"name":"Roof"}]));
}

#[test]
fn layer_folders_legacy_rejects_invalid_owners_parents_duplicates_and_unknown_state() {
    let mut base = qt();
    base["scene"]["layer_folders"] = json!(["A", "B", "C"]);
    base["scene"]["layers"][1]["folder"] = json!("B");
    let _ = open(&base);
    for (path, value) in [
        ("layer_folders", json!(["A", "A"])),
        ("layer_folders", json!([""])),
        ("layer_folders", json!([" "])),
        ("layer_folders", json!([9])),
        ("layer_folders", json!({"A":true})),
        ("layer_folders", Value::Null),
        ("layer_folder_parents", json!({"Missing":"A"})),
        ("layer_folder_parents", json!({"A":"Missing"})),
        ("layer_folder_parents", json!({"A":"A"})),
        ("layer_folder_parents", json!({"A":"B","B":"A"})),
        ("layer_folder_parents", json!({"A":"B","B":"C","C":"A"})),
        ("layer_folder_parents", json!({"B":true})),
        ("layer_folder_parents", Value::Null),
        ("future", json!({"keep":true})),
        ("native_layer_folders", json!([{"name":"A"}])),
    ] {
        let mut bad = base.clone();
        bad["scene"][path] = value;
        reject(&bad, path);
    }
    for (index, value) in [
        (0usize, json!("A")),
        (1, json!(false)),
        (1, Value::Null),
        (1, json!("")),
    ] {
        let mut bad = base.clone();
        bad["scene"]["layers"][index]["folder"] = value;
        reject(&bad, "invalid layer membership");
    }
    let mut bad = base.clone();
    bad["scene"]
        .as_object_mut()
        .unwrap()
        .remove("dimension_style");
    reject(&bad, "missing Qt identity marker");
    let mut bad = qt();
    bad["scene"]["layer_folder_parents"] = json!({"A":"B"});
    reject(&bad, "parents alone cannot introduce folders");
    let mut bad = base.clone();
    bad["scene"]["layer_folders"] = json!((0..128).map(|i| format!("F{i}")).collect::<Vec<_>>());
    reject(&bad, "implicit 129th folder");
    bad["scene"]["layers"][1]["folder"] = json!("F0");
    assert_eq!(reopen(&open(&bad)).layer_folders().len(), 128);
    let mut parents = serde_json::Map::new();
    for i in 1..=33 {
        parents.insert(format!("F{i}"), json!(format!("F{}", i - 1)));
    }
    bad["scene"]["layer_folder_parents"] = Value::Object(parents);
    reject(&bad, "more than 32 ancestors");
    let source = serde_json::to_string(&base).unwrap();
    let duplicate = source.replace(r#""folder":"B""#, r#""folder":"A","folder":"B""#);
    assert_ne!(duplicate, source);
    assert!(Document::from_fm(duplicate.as_bytes()).is_err());
}

#[test]
fn layer_folders_qt_cuts_keep_all_version_gates_and_scene_links() {
    for referenced in [false, true] {
        let mut input = qt();
        input["scene"]["section_planes"] = json!([{
            "uid":43,"point":[2,0,0],"normal":[1,0,0],"name":"East","symbol":"E","layer":"Roof"
        }]);
        let inner = if referenced {
            input["scene"]["saved_views"][0]["section"]["active"] = json!(43);
            42
        } else {
            41
        };
        let prior = native(&open(&input));
        assert_eq!(prior["igz_format"], inner);
        input["scene"]["layers"][1]["folder"] = json!("Roof");
        let mut d = reopen(&open(&input));
        let saved = native(&d);
        // Test mutations against a Qt-origin document: key order alone
        // cannot make the control or a valid payload fail its open proof.
        assert_eq!(native(&open(&saved)), saved);
        assert_eq!(saved["igz_format"], 43);
        assert_eq!(saved["layer_content_format"], inner);
        assert_eq!(saved["content_format"], 20);
        for field in ["sections", "named_scenes", "groups", "protos"] {
            assert_eq!(saved["scene"][field], prior["scene"][field]);
        }
        for (key, value) in [
            ("igz_format", json!(inner)),
            (
                "layer_content_format",
                json!(if referenced { 41 } else { 42 }),
            ),
            ("layer_content_format", json!(43)),
            ("layer_content_format", json!(20)),
            ("layer_content_format", Value::Null),
            ("content_format", json!(7)),
        ] {
            let mut bad = saved.clone();
            bad[key] = value;
            reject(&bad, key);
        }
        let mut bad = saved.clone();
        bad["igz_format"] = json!(inner);
        bad.as_object_mut().unwrap().remove("layer_content_format");
        reject(&bad, "stripped folder header");
        bad["scene"]
            .as_object_mut()
            .unwrap()
            .remove("native_layer_folders");
        reject(&bad, "membership without native table");
        bad["scene"]["layer_folders"] = json!(["Roof"]);
        reject(&bad, "legacy table in native inner file");
        for (key, value) in [
            ("layer_folders", json!(["Roof"])),
            ("layer_folder_parents", json!({})),
            ("section_planes", input["scene"]["section_planes"].clone()),
            ("native_layer_folders", json!([])),
            ("native_layer_folders", json!([{"name":"Other"}])),
            (
                "native_layer_folders",
                json!([{"name":"Roof","parent":"Gone"}]),
            ),
            (
                "native_layer_folders",
                json!([{"name":"Roof","future":true}]),
            ),
        ] {
            let mut bad = saved.clone();
            bad["scene"][key] = value;
            reject(&bad, key);
        }
        let plan = d.scenes().views[0].id.clone();
        apply(
            &mut d,
            json!({"op":"edit_scene","edit":{"kind":"show","id":plan}}),
        );
        assert_eq!(d.sections()[0].active, referenced);
        assert_eq!(d.sections()[0].layer_name(), "Roof");
        let masked = native(&reopen(&d));
        assert_eq!(masked["scene"]["layers"][1]["visible"], false);
        assert_eq!(masked["scene"]["layers"][1]["folder"], "Roof");
    }
}

#[test]
fn layer_folders_native_gate_wraps_reference_image_line_style_and_section_layer() {
    let mut d = Document::default();
    let blank = d.export_fm();
    apply(&mut d, folder(json!({"kind":"create","name":"Notes"})));
    let wrapped = native(&reopen(&d));
    assert_eq!(wrapped["igz_format"], 43);
    assert_eq!(wrapped["layer_content_format"], 1);
    assert!(wrapped.get("content_format").is_none());
    assert!(history(&mut d, "undo", false).ok);
    assert_eq!(d.export_fm(), blank);
    apply(
        &mut d,
        json!({"op":"place_reference_image","name":"Plan","origin":[0,0,0],
        "u":[1,0,0],"v":[0,0.5,0],
        "image":{"pixels":[2,1],"metres":[1,0.5],"rgba":"/wAAfwAA/wA="}}),
    );
    apply(
        &mut d,
        json!({"op":"edit_section","edit":{"kind":"place","plane":{"origin":[0,0,1],"normal":[0,0,1]}}}),
    );
    apply(
        &mut d,
        json!({"op":"edit_section","edit":{"kind":"assign_layer","id":1,"layer":"Cuts","create":true}}),
    );
    apply(
        &mut d,
        json!({"op":"set_layer_linetype","name":"Cuts","linetype":"dashed"}),
    );
    let prior = native(&d);
    assert_eq!(prior["igz_format"], 41);
    apply(&mut d, folder(json!({"kind":"create","name":"Notes"})));
    let new = native(&reopen(&d));
    assert_eq!(new["igz_format"], 43);
    assert_eq!(new["layer_content_format"], 41);
    assert_eq!(new["content_format"], 32);
    assert_eq!(new["scene_format"], 27);
    assert_eq!(new["base_format"], prior["base_format"]);
    let mut stripped = new.clone();
    let inner = stripped
        .as_object_mut()
        .unwrap()
        .remove("layer_content_format")
        .unwrap();
    stripped["igz_format"] = inner;
    stripped["scene"]
        .as_object_mut()
        .unwrap()
        .remove("native_layer_folders");
    assert_eq!(stripped, prior);
    let text = String::from_utf8(d.export_fm()).unwrap();
    for (key, value) in [
        ("layer_content_format", 42),
        ("content_format", 33),
        ("scene_format", 28),
        ("base_format", 13),
    ] {
        let old = format!(r#""{key}":{}"#, new[key]);
        let bad = text.replacen(&old, &format!(r#""{key}":{value}"#), 1);
        assert_ne!(bad, text);
        assert!(Document::from_fm(bad.as_bytes()).is_err(), "{key}");
    }
}

#[test]
fn layer_folders_edit_hierarchy_move_and_rename_are_single_history_steps() {
    let mut d = open(&qt());
    let prior = d.export_fm();
    let edit = |d: &mut Document, change: Value| {
        let before = d.export_fm();
        let r = apply(d, folder(change));
        assert!(r.events[0].changes.layer_folders_changed);
        let after = reopen(d).export_fm();
        assert!(history(d, "undo", false).ok);
        assert_eq!(d.export_fm(), before);
        assert!(history(d, "redo", false).ok);
        assert_eq!(d.export_fm(), after);
    };
    edit(&mut d, json!({"kind":"create","name":"Roof"}));
    edit(
        &mut d,
        json!({"kind":"create","name":"Detail","parent":"Roof"}),
    );
    edit(&mut d, json!({"kind":"create","name":"Loose"}));
    edit(
        &mut d,
        json!({"kind":"create_layer","name":"Trim","parent":"Detail"}),
    );
    edit(
        &mut d,
        json!({"kind":"move","folders":["Loose"],"layers":["Roof"],"parent":"Detail"}),
    );
    edit(
        &mut d,
        json!({"kind":"rename","name":"Detail","new_name":"Upper"}),
    );
    assert_eq!(
        listed(&mut d),
        json!([{"name":"Roof"},{"name":"Upper","parent":"Roof"},
        {"name":"Loose","parent":"Upper"}])
    );
    let saved = native(&d);
    let layers = &saved["scene"]["layers"];
    assert_eq!(layers[1], json!({"name":"Roof","folder":"Upper"}));
    assert_eq!(layers[2], json!({"name":"Trim","folder":"Upper"}));
    let original: Value = serde_json::from_slice(&prior).unwrap();
    assert_eq!(
        saved["scene"]["named_scenes"],
        original["scene"]["named_scenes"]
    );
    let mut d = reopen(&d);
    edit(
        &mut d,
        json!({"kind":"move","folders":["Upper"],"layers":[],"parent":null}),
    );
    assert_eq!(listed(&mut d)[1], json!({"name":"Upper"}));
    assert_eq!(native(&d)["scene"]["layers"], *layers);
}

#[test]
fn layer_folders_recursive_state_releases_the_active_layer_and_preserves_masks() {
    let mut input = qt();
    let model = &mut input["scene"];
    model["layer_folders"] = json!(["Outer", "Inner"]);
    model["layer_folder_parents"] = json!({"Inner":"Outer"});
    model["active_layer"] = json!("Roof");
    model["layers"] = json!([{"name":"Layer 0"},{"name":"Roof","folder":"Inner"},
        {"name":"Trim","folder":"Outer"},{"name":"Loose"}]);
    let mut d = open(&input);
    let before = d.export_fm();
    let original = native(&d);
    for (field, value) in [("visible", false), ("locked", true)] {
        let change = folder(json!({"kind":"state","name":"Outer",(field):value}));
        let r = apply(&mut d, change.clone());
        let active = r.events[0].changes.active_layer.as_ref().unwrap();
        assert_eq!(active.before, "Roof");
        assert_eq!(active.after, "Layer 0");
        let after = native(&reopen(&d));
        assert!(after["scene"].get("active_layer").is_none());
        for index in [1usize, 2] {
            assert_eq!(after["scene"]["layers"][index][field], value);
        }
        assert_eq!(after["scene"]["layers"][3], json!({"name":"Loose"}));
        assert_eq!(
            after["scene"]["named_scenes"],
            original["scene"]["named_scenes"]
        );
        let revision = d.status().revision;
        let same = request(&mut d, Access::OWNER, "apply", json!([change]));
        assert!(same.ok && same.events.is_empty(), "{same:?}");
        assert_eq!(d.status().revision, revision);
        assert!(history(&mut d, "undo", false).ok);
        assert_eq!(d.export_fm(), before);
    }
}

#[test]
fn layer_folders_remove_requires_authority_and_lifts_direct_members_only() {
    let mut input = qt();
    let model = &mut input["scene"];
    model["layer_folders"] = json!(["Root", "Branch", "Leaf"]);
    model["layer_folder_parents"] = json!({"Branch":"Root","Leaf":"Branch"});
    model["layers"] = json!([{"name":"Layer 0"},{"name":"Roof","folder":"Branch"},
        {"name":"Trim","folder":"Leaf"}]);
    let mut d = open(&input);
    let before = d.export_fm();
    let remove = folder(json!({"kind":"remove","name":"Branch"}));
    let denied = request(&mut d, Access::OWNER, "apply", json!([remove]));
    assert!(!denied.ok && denied.events.is_empty());
    assert_eq!(d.export_fm(), before);
    let r = request(
        &mut d,
        Access {
            remove: true,
            ..Access::OWNER
        },
        "apply",
        json!([remove]),
    );
    assert!(
        r.ok && r.events.len() == 1 && r.events[0].changes.layer_folders_changed,
        "{r:?}"
    );
    let after = d.export_fm();
    let mut opened = reopen(&d);
    assert_eq!(
        listed(&mut opened),
        json!([{"name":"Root"},{"name":"Leaf","parent":"Root"}])
    );
    let saved = native(&opened);
    assert_eq!(saved["scene"]["layers"][1]["folder"], "Root");
    assert_eq!(saved["scene"]["layers"][2]["folder"], "Leaf");
    assert!(history(&mut d, "undo", false).ok);
    assert_eq!(d.export_fm(), before);
    assert!(!history(&mut d, "redo", false).ok);
    assert_eq!(d.export_fm(), before);
    assert!(history(&mut d, "redo", true).ok);
    assert_eq!(d.export_fm(), after);
}

#[test]
fn layer_folders_invalid_or_unauthorized_edits_leave_the_entire_document_intact() {
    let mut input = qt();
    input["scene"]["layer_folders"] = json!(["Outer", "Inner"]);
    input["scene"]["layer_folder_parents"] = json!({"Inner":"Outer"});
    input["scene"]["layers"] = json!([{"name":"Layer 0"},{"name":"Roof","folder":"Inner"},
        {"name":"Frozen","locked":true},{"name":"Hidden","visible":false}]);
    let mut d = open(&input);
    let before = d.export_fm();
    let revision = d.status().revision;
    let add = folder(json!({"kind":"create","name":"New"}));
    assert!(!request(&mut d, Access::READ, "apply", json!([add])).ok);
    for change in [
        json!({"kind":"create","name":"Outer"}),
        json!({"kind":"create","name":"Other","parent":"Gone"}),
        json!({"kind":"create_layer","name":"New","parent":"Gone"}),
        json!({"kind":"create_layer","name":"Roof","parent":"Outer"}),
        json!({"kind":"rename","name":"Outer","new_name":"Inner"}),
        json!({"kind":"move","folders":["Outer"],"layers":[],"parent":"Inner"}),
        json!({"kind":"move","folders":["Outer"],"layers":["Roof"],"parent":null}),
        json!({"kind":"move","folders":[],"layers":["Roof","Layer 0"],"parent":"Outer"}),
        json!({"kind":"move","folders":[],"layers":["Roof","Frozen"],"parent":"Outer"}),
        json!({"kind":"move","folders":[],"layers":["Roof","Hidden"],"parent":"Outer"}),
        json!({"kind":"move","folders":[],"layers":["Roof","Missing"],"parent":"Outer"}),
        json!({"kind":"state","name":"Gone","locked":true}),
    ] {
        let r = request(
            &mut d,
            Access::OWNER,
            "apply",
            json!([folder(change.clone())]),
        );
        assert!(!r.ok && r.events.is_empty(), "{change}: {r:?}");
        assert_eq!(d.status().revision, revision);
        assert_eq!(d.export_fm(), before);
    }
}
