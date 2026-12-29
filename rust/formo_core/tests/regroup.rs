// SPDX-License-Identifier: GPL-3.0-or-later
//! Exercise the public protocol, including the FM proof after every edit.
use formo_core::model::{Access, Document};
use serde_json::{json, Value};

fn execute(doc: &mut Document, access: Access, action: &str, steps: Value) -> formo_api::Reply {
    let input =
        json!({"version":1,"unit":"mm","action":action,"base":doc.status().revision,"steps":steps});
    doc.execute_json(access, &serde_json::to_vec(&input).unwrap())
}

fn ok(doc: &mut Document, action: &str, steps: Value) -> Value {
    let reply = execute(doc, Access::OWNER, action, steps);
    assert!(reply.ok, "{action}: {:?}", reply.error);
    json!(reply)
}
fn reject(doc: &mut Document, action: &str, steps: Value, code: &str) {
    let prior = doc.export_fm();
    let status = doc.status();
    let result = execute(doc, Access::OWNER, action, steps);
    assert!(
        result.events.is_empty() && result.results.is_empty() && !result.ok,
        "{result:?}"
    );
    assert_eq!(result.error.unwrap().code, code);
    assert_eq!(doc.status(), status);
    assert_eq!(doc.export_fm(), prior);
}

fn saved(doc: &Document) -> Vec<u8> {
    let data = doc.export_fm();
    assert_eq!(Document::from_fm(&data).unwrap().export_fm(), data);
    data
}
fn group(ids: Value) -> Value {
    json!([{"op":"group_objects","name":"门窗组","ids":ids}])
}
fn ungroup(root: &Value) -> Value {
    json!([{"op":"ungroup","id":root}])
}
fn items(doc: &mut Document) -> Value {
    ok(doc, "query", json!([{"op":"list"}]))["results"][0]["items"].clone()
}
fn project() -> (Document, Vec<String>) {
    let data = include_bytes!("../../../tests/data/standalone/revised-building.fm");
    let mut doc = Document::from_fm(data).unwrap();
    let ids = items(&mut doc)
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["id"].as_str().unwrap().into())
        .collect();
    (doc, ids)
}
fn lines(doc: &mut Document) -> Vec<Value> {
    let reply = ok(doc, "query", json!([{"op":"list_dimensions","limit":10}]));
    let page = &reply["results"][0];
    let items = page["items"].as_array().unwrap();
    assert_eq!(page["total"], items.len());
    items.clone()
}

fn member_selection(doc: &mut Document, parent: &Value, member: &Value, all: bool) -> Value {
    let read = ok(
        doc,
        "query",
        json!([{"op":"read_meshes","targets":[{"root_id":parent,"path":[member]}]}]),
    );
    let handle = &read["results"][0]["instances"][0]["handle"];
    let mut elements = vec![json!({"kind":"face","index":0})];
    if all {
        elements.extend((0..4).map(|i| json!({"kind":"edge","index":i})));
    }
    json!({"id":member,"expected":handle,"elements":elements})
}

fn relocate(d: &mut Document, from: Value, ids: Value, to: Value, err: &str) -> Value {
    let before = saved(d);
    let status = d.status();
    let input = json!({"version":1,"unit":"mm","action":"apply","base":status.revision,"steps":[{"op":"reparent_objects","path":from,"ids":ids,"destination":to}]});
    let r = d.execute_gesture(serde_json::from_value(input).unwrap());
    if !err.is_empty() {
        assert!(
            !r.ok && r.events.is_empty() && r.results.is_empty(),
            "{r:?}"
        );
        assert_eq!(r.error.unwrap().code, err);
        assert_eq!(d.status(), status);
        assert_eq!(saved(d), before);
        return Value::Null;
    }
    assert!(r.ok && r.events.len() == 1, "{r:?}");
    let changes = &r.events[0].changes;
    assert!(changes.created.is_empty() && changes.removed.is_empty());
    assert_eq!(
        changes.top_level_delta(),
        (i64::from(to == json!([])) - i64::from(from == json!([])))
            * ids.as_array().unwrap().len() as i64
    );
    let after = saved(d);
    let undo = ok(d, "undo", json!([]));
    assert_eq!(undo["events"][0]["changes"], json!(changes.inverse()));
    assert_eq!(saved(d), before);
    ok(d, "redo", json!([]));
    assert_eq!(saved(d), after);
    json!(changes)
}

#[test]
fn reparent_existing_crosses_frames_and_preserves_binding_and_shared_identity() {
    let mut d = Document::default();
    let made = ok(
        &mut d,
        "apply",
        json!([
            {"op":"define_material","name":"Oak","rgb":[150,120,90]},
            {"op":"rectangle","size":[1000,1000],"as":"leaf"},
            {"op":"make_component","target":{"ref":"leaf"}},
            {"op":"instance","target":{"ref":"leaf"},"origin":[2000,0,0],"as":"peer"},
            {"op":"paint","target":{"ref":"peer"},"material":"Oak"},
            {"op":"add_dimension","target":{"ref":"peer"},"binding":{"kind":"span","axis":"x"},"offset":[0,250,0]},
            {"op":"rectangle","size":[250,250],"origin":[5000,0,0]},
            {"op":"rectangle","size":[250,250],"origin":[7000,0,0]}
        ]),
    );
    let ids = &made["events"][0]["changes"]["created"];
    let a = ok(&mut d, "apply", group(json!([ids[2]])))["results"][0]["parent"]["after"].clone();
    let b = ok(&mut d, "apply", group(json!([ids[3]])))["results"][0]["parent"]["after"].clone();
    ok(
        &mut d,
        "apply",
        json!([
            {"op":"rotate","target":{"id":a},"axis":"z","degrees":90},
            {"op":"mirror","target":{"id":a},"axis":"x","at":100},
            {"op":"translate","target":{"id":a},"delta":[300,-100,250]},
            {"op":"translate","target":{"id":b},"delta":[700,500,-250]}
        ]),
    );
    let dim = lines(&mut d);
    let mut old = json!([]);
    for (next, moving) in [
        (json!([a]), json!([ids[1], ids[0]])),
        (json!([b]), json!([ids[1]])),
        (json!([]), json!([ids[1]])),
    ] {
        let c = relocate(&mut d, old, moving.clone(), next.clone(), "");
        if moving.as_array().unwrap().len() == 2 {
            assert_eq!(c["reparented"]["members"], json!([ids[0], ids[1]]));
        }
        d = Document::from_fm(&saved(&d)).unwrap();
        let mut path = next.as_array().unwrap().clone();
        path.push(ids[1].clone());
        let mut expected = dim.clone();
        expected[0]["paths"] = json!([path, path]);
        assert_eq!(lines(&mut d), expected);
        d.capture_family_geometry(
            &d.status().revision,
            &[a.as_str().unwrap().into(), ids[0].as_str().unwrap().into()],
            2,
            &[formo_api::Element {
                kind: formo_api::ElementKind::Face,
                index: 0,
            }],
        )
        .unwrap();
        old = next;
    }
    assert_eq!(
        items(&mut d).as_array().unwrap().last().unwrap()["material"],
        "Oak"
    );
}

#[test]
fn reparent_existing_rejects_unwritable_cycles_and_stale_paths() {
    let (mut d, ids) = project();
    let a = ok(&mut d, "apply", group(json!([ids[1]])))["results"][0]["parent"]["after"].clone();
    let into = json!([a]);
    let one = json!([ids[2]]);
    reject(
        &mut d,
        "apply",
        json!([{"op":"reparent_objects","path":[],"ids":one,"destination":into}]),
        "permission",
    );
    relocate(&mut d, json!([]), into.clone(), into.clone(), "cycle");
    relocate(
        &mut d,
        into.clone(),
        json!([ids[1]]),
        json!([]),
        "empty_group",
    );
    relocate(
        &mut d,
        json!([]),
        json!([ids[1]]),
        into.clone(),
        "not_found",
    );
    relocate(
        &mut d,
        json!([]),
        json!([ids[2], ids[2]]),
        into.clone(),
        "duplicate_target",
    );
    ok(
        &mut d,
        "apply",
        json!([{"op":"set_document_data","plugin":"fixture","value":{},"schema":{"to":{"version":1,"objects":[{"id":ids[2]}]}}}]),
    );
    relocate(&mut d, json!([]), one, into, "object_in_use");
}

#[test]
fn reparent_existing_keeps_two_rims_and_changes_first_shared_writer() {
    for index in [0, 2] {
        let mut d = Document::default();
        let made = ok(
            &mut d,
            "apply",
            json!([
                {"op":"cylinder","radius":200,"height":1800,"segments":24,"as":"q"},
                {"op":"make_component","target":{"ref":"q"}},
                {"op":"cylinder","origin":[2000,0,0],"radius":120,"height":1200,"segments":32},
                {"op":"instance","target":{"ref":"q"},"origin":[4000,0,0],"as":"peer"},
                {"op":"add_dimension","target":{"ref":"peer"},"binding":{"kind":"span","axis":"z"},"offset":[0,200,0]},
                {"op":"box","origin":[5000,0,0],"size":[200,200,200]}
            ]),
        );
        let ids = &made["events"][0]["changes"]["created"];
        let a =
            ok(&mut d, "apply", group(json!([ids[3]])))["results"][0]["parent"]["after"].clone();
        let scene =
            |d: &Document| serde_json::from_slice::<Value>(&saved(d)).unwrap()["scene"].clone();
        let before = scene(&d);
        relocate(&mut d, json!([]), json!([ids[index]]), json!([a]), "");
        let s = scene(&d);
        let c = &s["groups"][2]["children"][1];
        let sibling = &s["groups"][if index == 0 { 1 } else { 0 }];
        assert_eq!(c["uid"], ids[index]);
        assert_eq!(c["proto"], sibling["proto"]);
        assert_eq!(
            s["protos"][c["proto"].as_u64().unwrap() as usize],
            before["protos"][0]
        );
        let other = &s["groups"][if index == 0 { 0 } else { 1 }];
        assert_eq!(
            s["protos"][other["proto"].as_u64().unwrap() as usize],
            before["protos"][1]
        );
        d = Document::from_fm(&saved(&d)).unwrap();
        relocate(&mut d, json!([a]), json!([ids[index]]), json!([]), "");
        let s = scene(&d);
        assert_eq!(s["groups"][3]["uid"], ids[index]);
        assert_eq!(
            s["protos"][s["groups"][3]["proto"].as_u64().unwrap() as usize],
            before["protos"][0]
        );
    }
}

#[test]
fn reparent_existing_protects_old_world_precision_layer_and_paint() {
    let mut d = Document::default();
    let made = ok(
        &mut d,
        "apply",
        json!([
           {"op":"box","size":[1000,1000,1000],"origin":[5,0,0]},
           {"op":"box","size":[1000,1000,1000],"origin":[6,0,0]},
           {"op":"define_material","name":"Oak","rgb":[150,120,90]},
           {"op":"define_layer","name":"L"},
           {"op":"activate_layer","name":"L"},
           {"op":"box","size":[1000,1000,1000],"origin":[5000,0,0]},
           {"op":"activate_layer","name":"Layer 0"}
        ]),
    );
    let ids = &made["events"][0]["changes"]["created"];
    let a = ok(&mut d, "apply", group(json!([ids[0], ids[1]])))["results"][0]["parent"]["after"]
        .clone();
    ok(
        &mut d,
        "apply",
        json!([{"op":"translate","target":{"id":a},"delta":[65536000,0,0]}]),
    );
    relocate(&mut d, json!([a]), json!([ids[0]]), json!([]), "precision");
    ok(&mut d, "undo", json!([]));
    ok(
        &mut d,
        "apply",
        json!([{"op":"set_layer_state","name":"L","locked":true}]),
    );
    relocate(&mut d, json!([]), json!([ids[2]]), json!([a]), "locked");
    ok(&mut d, "undo", json!([]));
    ok(
        &mut d,
        "apply",
        json!([{"op":"paint","target":{"id":a},"material":"Oak"}]),
    );
    relocate(&mut d, json!([]), json!([ids[2]]), json!([a]), "material");
    relocate(&mut d, json!([a]), json!([ids[0]]), json!([]), "");
    let row = items(&mut d).as_array().unwrap().last().unwrap().clone();
    assert_eq!(row["material"], "Oak");
    assert!(row["layer"].is_null());
}

#[test]
fn whole_component_regroup_preserves_shared_mesh_for_one_or_all_placements() {
    let mut d = Document::default();
    let made = ok(
        &mut d,
        "apply",
        json!([
            {"op":"define_material","name":"Oak","rgb":[150,120,90]},
            {"op":"rectangle","size":[1000,1000],"as":"leaf"},
            {"op":"make_component","target":{"ref":"leaf"}},
            {"op":"instance","target":{"ref":"leaf"},"origin":[2000,0,0],"as":"peer"},
            {"op":"paint","target":{"ref":"peer"},"material":"Oak"},
            {"op":"add_dimension","target":{"ref":"peer"},"binding":{"kind":"span","axis":"x"},"offset":[0,250,0]}
        ]),
    );
    let ids = &made["events"][0]["changes"]["created"];
    let editor = |d: &mut Document, steps: Value| {
        let input = json!({"version":1,"unit":"mm","action":"apply","base":d.status().revision,"steps":steps});
        d.execute_gesture(serde_json::from_value(input).unwrap())
    };
    let before = saved(&d);
    for i in 0..2 {
        let r = editor(&mut d, group(json!([ids[i]])));
        assert!(r.ok && r.events.len() == 1, "{r:?}");
        let root = json!(r)["results"][0]["parent"]["after"].clone();
        let wrapped = saved(&d);
        let mut reopened = Document::from_fm(&wrapped).unwrap();
        for doc in [&mut d, &mut reopened] {
            let path = [
                root.as_str().unwrap().to_owned(),
                ids[i].as_str().unwrap().to_owned(),
            ];
            doc.capture_family_geometry(
                &doc.status().revision,
                &path,
                2,
                &[formo_api::Element {
                    kind: formo_api::ElementKind::Face,
                    index: 0,
                }],
            )
            .unwrap();
            let lifted = editor(doc, ungroup(&root));
            assert!(lifted.ok, "{lifted:?}");
            assert_eq!(saved(doc), before);
            ok(doc, "undo", json!([]));
            assert_eq!(saved(doc), wrapped);
            ok(doc, "redo", json!([]));
            assert_eq!(saved(doc), before);
        }
        ok(&mut d, "undo", json!([]));
        ok(&mut d, "undo", json!([]));
        assert_eq!(saved(&d), before);
    }
    reject(&mut d, "apply", group(ids.clone()), "placement");
    let placed = editor(&mut d, group(json!([ids[1], ids[0]])));
    assert!(placed.ok, "{placed:?}");
    assert_eq!(placed.events.len(), 1);
    let root = json!(placed)["results"][0]["parent"]["after"].clone();
    let nested = saved(&d);
    let mut reopened = Document::from_fm(&nested).unwrap();
    for doc in [&mut d, &mut reopened] {
        let path = [
            root.as_str().unwrap().to_owned(),
            ids[1].as_str().unwrap().to_owned(),
        ];
        let face = formo_api::Element {
            kind: formo_api::ElementKind::Face,
            index: 0,
        };
        let clip = doc
            .capture_family_geometry(&doc.status().revision, &path, 2, &[face])
            .unwrap();
        assert!(clip.independent());
        let lifted = editor(doc, ungroup(&root));
        assert!(lifted.ok, "{lifted:?}");
        assert_eq!(saved(doc), before);
        ok(doc, "undo", json!([]));
        assert_eq!(saved(doc), nested);
        ok(doc, "redo", json!([]));
        assert_eq!(saved(doc), before);
    }
}

#[test]
fn whole_component_regroup_shares_edits_between_wrappers_after_reopening() {
    let mut d = Document::default();
    let made = ok(
        &mut d,
        "apply",
        json!([
            {"op":"rectangle","size":[1000,1000],"as":"leaf"},
            {"op":"make_component","target":{"ref":"leaf"}},
            {"op":"instance","target":{"ref":"leaf"},"origin":[2000,0,0]},
            {"op":"instance","target":{"ref":"leaf"},"origin":[4000,0,0]}
        ]),
    );
    let ids = &made["events"][0]["changes"]["created"];
    let gesture = |d: &mut Document, steps: Value| {
        let input = json!({"version":1,"unit":"mm","action":"apply","base":d.status().revision,"steps":steps});
        d.execute_gesture(serde_json::from_value(input).unwrap())
    };
    let mut roots = vec![Value::Null; 3];
    for i in [2, 0, 1] {
        let guard = if i == 2 {
            ids[0].clone()
        } else {
            roots[2].clone()
        };
        ok(
            &mut d,
            "apply",
            json!([{"op":"edit_objects","targets":[{"id":guard}],
            "edit":{"op":"set_locked","locked":true}}]),
        );
        let locked = saved(&d);
        let blocked = gesture(&mut d, group(json!([ids[i]])));
        assert!(!blocked.ok && blocked.events.is_empty(), "{blocked:?}");
        assert_eq!(saved(&d), locked);
        ok(&mut d, "undo", json!([]));
        let before = saved(&d);
        let r = gesture(&mut d, group(json!([ids[i]])));
        assert!(r.ok, "{r:?}");
        assert_eq!(r.events.len(), 1);
        assert!(r.events[0]
            .changes
            .definitions
            .iter()
            .any(|x| x.membership && !x.geometry));
        roots[i] = json!(r)["results"][0]["parent"]["after"].clone();
        let grouped = saved(&d);
        ok(&mut d, "undo", json!([]));
        assert_eq!(saved(&d), before);
        ok(&mut d, "redo", json!([]));
        assert_eq!(saved(&d), grouped);
        d = Document::from_fm(&grouped).unwrap();
    }
    let sel = member_selection(&mut d, &roots[1], &ids[1], false);
    let path: Vec<String> = serde_json::from_value(sel["expected"]["path"].clone()).unwrap();
    let edit = json!({"version":1,"unit":"mm","action":"apply","base":d.status().revision,"steps":[
        {"op":"edit_topology","target":{"root_id":roots[1],"path":[ids[1]]},
        "expected":sel["expected"],"scope":{"kind":"definition","expected":3},
        "edit":{"kind":"split_edge","edge":0,"parameter":0.5}}
    ]});
    let r = d.execute_family_gesture(Access::OWNER, &path, serde_json::from_value(edit).unwrap());
    assert!(r.ok, "{r:?}");
    for i in [0, 2, 1] {
        let prior = saved(&d);
        d = Document::from_fm(&prior).unwrap();
        let r = gesture(&mut d, ungroup(&roots[i]));
        assert!(r.ok, "{r:?}");
        let after = saved(&d);
        ok(&mut d, "undo", json!([]));
        assert_eq!(saved(&d), prior);
        ok(&mut d, "redo", json!([]));
        assert_eq!(saved(&d), after);
    }
    let scene: Value = serde_json::from_slice(&saved(&d)).unwrap();
    let rows = scene["scene"]["groups"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert!(rows.iter().all(|r| r["proto"] == rows[0]["proto"]));
    let mesh = &scene["scene"]["protos"][rows[0]["proto"].as_u64().unwrap() as usize];
    assert_eq!(mesh["edges"].as_array().unwrap().len(), 5);
}

#[test]
fn whole_component_regroup_tracks_shared_descendants_when_an_earlier_root_moves_them() {
    let mut d = Document::default();
    ok(
        &mut d,
        "apply",
        json!([
            {"op":"rectangle","as":"floor","size":[1000,1000]},
            {"op":"rectangle","as":"p","size":[1000,1000],"origin":[2000,0,0]},
            {"op":"make_component","target":{"ref":"p"}},
            {"op":"place_assembly","name":"Earlier","children":[
                {"op":"instance","target":{"ref":"p"},"origin":[4000,0,0]}]},
            {"op":"place_assembly","name":"Later","children":[
                {"op":"instance","target":{"ref":"p"},"origin":[6000,0,0]}]}
        ]),
    );
    let f: Value = serde_json::from_slice(&saved(&d)).unwrap();
    let roots = &f["scene"]["groups"];
    let id = |i: usize| roots[i]["uid"].as_str().unwrap().to_owned();
    let child = |i: usize| roots[i]["children"][0]["uid"].as_str().unwrap().to_owned();
    ok(
        &mut d,
        "apply",
        json!([{"op":"add_dimension","target":{"root_id":id(3),"path":[child(3)]},
        "binding":{"kind":"span","axis":"x"},"offset":[0,250,0]}]),
    );
    let before = saved(&d);
    let gesture = |doc: &mut Document, steps: Value| {
        let input = json!({"version":1,"unit":"mm","action":"apply","base":doc.status().revision,"steps":steps});
        doc.execute_gesture(serde_json::from_value(input).unwrap())
    };
    for include_owner in [false, true] {
        let mut ids = vec![id(3), id(0)];
        if include_owner {
            ids.push(id(1));
        }
        let wrap = group(json!(ids));
        let mut guarded = Document::from_fm(&before).unwrap();
        ok(
            &mut guarded,
            "apply",
            json!([{"op":"edit_objects","targets":[{"id":id(2)}],"edit":{"op":"set_locked","locked":true}}]),
        );
        let locked = saved(&guarded);
        let r = gesture(&mut guarded, wrap.clone());
        assert!(!r.ok && r.events.is_empty());
        assert_eq!(saved(&guarded), locked);
        let r = gesture(&mut d, wrap);
        assert!(r.ok, "{r:?}");
        let wrapper = json!(r)["results"][0]["parent"]["after"].clone();
        let wrapped = saved(&d);
        let mut reopened = Document::from_fm(&wrapped).unwrap();
        for doc in [&mut d, &mut reopened] {
            doc.capture_family_geometry(
                &doc.status().revision,
                &[wrapper.as_str().unwrap().to_owned(), id(3), child(3)],
                3,
                &[formo_api::Element {
                    kind: formo_api::ElementKind::Face,
                    index: 0,
                }],
            )
            .unwrap();
            let r = gesture(doc, ungroup(&wrapper));
            assert!(r.ok, "{r:?}");
            let lifted = saved(doc);
            doc.capture_family_geometry(
                &doc.status().revision,
                &[id(2), child(2)],
                3,
                &[formo_api::Element {
                    kind: formo_api::ElementKind::Face,
                    index: 0,
                }],
            )
            .unwrap();
            assert_eq!(lines(doc).len(), 1);
            ok(doc, "undo", json!([]));
            assert_eq!(saved(doc), wrapped);
            ok(doc, "redo", json!([]));
            assert_eq!(saved(doc), lifted);
        }
        ok(&mut d, "undo", json!([]));
        ok(&mut d, "undo", json!([]));
        assert_eq!(saved(&d), before);
    }
}

#[test]
fn scoped_regroup_moves_later_post_before_first_and_preserves_its_definition() {
    let mut d = Document::default();
    let made = ok(
        &mut d,
        "apply",
        json!([{"op":"rectangle","size":[1000,1000]}]),
    );
    let base = &made["events"][0]["changes"]["created"][0];
    let parent = ok(&mut d, "apply", group(json!([base])))["results"][0]["parent"]["after"].clone();
    let made = ok(
        &mut d,
        "apply",
        json!([
            {"op":"cylinder","origin":[2000,0,0],"radius":200,"height":2100,"segments":24,"as":"q"},
            {"op":"make_component","target":{"ref":"q"}},
            {"op":"add_dimension","target":{"ref":"q"},"binding":{"kind":"span","axis":"z"},"offset":[0,200,0]}
        ]),
    );
    let root = made["events"][0]["changes"]["created"][0]
        .as_str()
        .unwrap()
        .to_owned();
    let path = [parent.as_str().unwrap().to_owned()];
    let rev = d.status().revision;
    let clip = d
        .capture_geometry(&rev, &[], vec![(root.clone(), vec![])])
        .unwrap();
    let created = d.paste_geometry_array(&rev, &path, &clip, &[[2., 0., 0.], [4., 0., 0.]]);
    assert!(created.ok, "{created:?}");
    let children = &created.events[0].changes.members.as_ref().unwrap().created;
    let editor = |d: &mut Document, steps: Value| {
        d.execute_gesture(
            serde_json::from_value(json!({"version":1,"unit":"mm",
            "action":"apply","base":d.status().revision,"steps":steps}))
            .unwrap(),
        )
    };
    let before = saved(&d);
    let scene = |b: &[u8]| serde_json::from_slice::<Value>(b).unwrap()["scene"].clone();
    let orig = scene(&before);
    let panel = member_selection(&mut d, &parent, base, true);
    let r = editor(
        &mut d,
        json!([{"op":"group_members","path":[parent],"name":"Nested",
        "selections":[panel,{"id":children[1],"elements":[]}]}]),
    );
    assert!(r.ok && r.events.len() == 1, "{r:?}");
    let after = saved(&d);
    let wrapper = json!(r)["results"][0]["parent"]["after"].clone();
    let check = |b: &[u8], wrapped: bool| {
        let s = scene(b);
        let rows = &s["groups"][0]["children"];
        let (first, last) = if wrapped {
            (&rows[0]["children"][1], &rows[1])
        } else {
            (&rows[1], &rows[2])
        };
        assert_eq!(first["uid"], children[1]);
        assert_eq!(last["uid"], children[0]);
        let visible = &s["groups"][1];
        assert_eq!(visible["uid"], root);
        for row in [first, last] {
            assert_eq!(row["proto"], visible["proto"]);
        }
        let p = |s: &Value| s["groups"][1]["proto"].as_u64().unwrap() as usize;
        assert_eq!(s["protos"][p(&s)], orig["protos"][p(&orig)]);
        for end in ["a", "b"] {
            let anchor = &s["dimensions"][0]["anchors"][end];
            assert_eq!(anchor["proto"], p(&s));
            assert_eq!(anchor["path"], json!([root]));
        }
    };
    check(&after, true);
    let mut opened = Document::from_fm(&after).unwrap();
    let back = editor(
        &mut opened,
        json!([{"op":"ungroup_member","path":[parent],"id":wrapper}]),
    );
    assert!(back.ok, "{back:?}");
    let lifted = saved(&opened);
    check(&lifted, false);
    assert_eq!(saved(&Document::from_fm(&lifted).unwrap()), lifted);
    ok(&mut d, "undo", json!([]));
    assert_eq!(saved(&d), before);
    ok(&mut d, "redo", json!([]));
    assert_eq!(saved(&d), after);
}

#[test]
fn scoped_regroup_rechecks_component_peers_and_reassigns_the_first_occurrence() {
    let mut d = Document::default();
    let created = ok(
        &mut d,
        "apply",
        json!([
            {"op":"rectangle","size":[1000,1000],"as":"base"},
            {"op":"add_dimension","target":{"ref":"base"},"binding":{"kind":"span","axis":"x"},"offset":[0,250,0]},
            {"op":"rectangle","origin":[2000,0,0],"size":[1000,1000],"as":"leaf"},
            {"op":"make_component","target":{"ref":"leaf"}},
            {"op":"instance","target":{"ref":"leaf"},"origin":[6000,0,0]}
        ]),
    );
    let ids = &created["events"][0]["changes"]["created"];
    let parent =
        ok(&mut d, "apply", group(json!([ids[0]])))["results"][0]["parent"]["after"].clone();
    let clip = d
        .capture_geometry(
            &d.status().revision,
            &[],
            vec![(ids[1].as_str().unwrap().to_owned(), vec![])],
        )
        .unwrap();
    let path = [parent.as_str().unwrap().to_owned()];
    let copies =
        d.paste_geometry_array(&d.status().revision, &path, &clip, &[[0.; 3], [2., 0., 0.]]);
    assert!(copies.ok, "{copies:?}");
    let children = &copies.events[0].changes.members.as_ref().unwrap().created;
    let gesture = |doc: &mut Document, steps: Value| {
        let input = json!({"version":1,"unit":"mm","action":"apply","base":doc.status().revision,"steps":steps});
        doc.execute_gesture(serde_json::from_value(input).unwrap())
    };
    let make = |doc: &mut Document, index: usize| {
        let base = member_selection(doc, &parent, &ids[0], true);
        json!([{"op":"group_members","path":[parent],"name":"Nested",
            "selections":[base,{"id":children[index],"elements":[]}]}])
    };
    let before = saved(&d);
    let other = make(&mut d, 1);
    let moved = gesture(&mut d, other);
    assert!(moved.ok && moved.events.len() == 1, "{moved:?}");
    let crossed = saved(&d);
    let wrapper = json!(moved)["results"][0]["parent"]["after"].clone();
    let mut reopened = Document::from_fm(&crossed).unwrap();
    let explode = json!([{"op":"ungroup_member","path":[parent],"id":wrapper}]);
    let lifted = gesture(&mut reopened, explode);
    assert!(lifted.ok, "{lifted:?}");
    let path_to_first = [path[0].clone(), children[1].clone()];
    reopened
        .capture_family_geometry(
            &reopened.status().revision,
            &path_to_first,
            4,
            &[formo_api::Element {
                kind: formo_api::ElementKind::Face,
                index: 0,
            }],
        )
        .unwrap();
    saved(&reopened);
    ok(&mut reopened, "undo", json!([]));
    assert_eq!(saved(&reopened), crossed);
    ok(&mut d, "undo", json!([]));
    assert_eq!(saved(&d), before);
    ok(&mut d, "redo", json!([]));
    assert_eq!(saved(&d), crossed);
    ok(&mut d, "undo", json!([]));
    assert_eq!(saved(&d), before);
    ok(
        &mut d,
        "apply",
        json!([{"op":"edit_objects","targets":[{"id":ids[2]}],
        "edit":{"op":"set_locked","locked":true}}]),
    );
    let locked = saved(&d);
    let motion = |doc: &mut Document| {
        let sel = member_selection(doc, &parent, &ids[0], false);
        json!([
            {"op":"edit_topology","target":{"root_id":parent,"path":[ids[0]]},"expected":sel["expected"],
             "edit":{"kind":"move_elements","elements":sel["elements"],"delta":[0,0,250]}},
            {"op":"edit_objects","targets":[{"root_id":parent,"path":[children[1]]}],
             "edit":{"op":"translate","delta":[0,0,250]}}
        ])
    };
    let shift = motion(&mut d);
    let denied = gesture(&mut d, shift);
    assert!(!denied.ok && denied.events.is_empty());
    assert_eq!(denied.error.unwrap().code, "locked");
    assert_eq!(saved(&d), locked);
    let attempt = make(&mut d, 0);
    let denied = gesture(&mut d, attempt);
    assert!(!denied.ok && denied.events.is_empty());
    assert_eq!(denied.error.unwrap().code, "locked");
    assert_eq!(saved(&d), locked);
    ok(&mut d, "undo", json!([]));
    let shift = motion(&mut d);
    let shifted = gesture(&mut d, shift);
    assert!(shifted.ok, "{shifted:?}");
    assert_eq!(shifted.events.len(), 1);
    let defs = &shifted.events[0].changes.definitions;
    assert_eq!(defs.len(), 1);
    assert!(defs[0].placement && !defs[0].geometry && !defs[0].membership);
    let translated = saved(&d);
    assert_ne!(translated, before);
    ok(&mut d, "undo", json!([]));
    assert_eq!(saved(&d), before);
    let steps = make(&mut d, 0);
    reject(&mut d, "apply", steps.clone(), "shared_geometry");
    let result = gesture(&mut d, steps);
    assert!(result.ok, "{result:?}");
    assert_eq!(result.events.len(), 1);
    let wrapper = json!(result)["results"][0]["parent"]["after"].clone();
    let nested = saved(&d);
    let mut reopened = Document::from_fm(&nested).unwrap();
    let explode = json!([{"op":"ungroup_member","path":[parent],"id":wrapper}]);
    let lifted = gesture(&mut reopened, explode);
    assert!(lifted.ok, "{lifted:?}");
    assert_eq!(lifted.events.len(), 1);
    assert_eq!(saved(&reopened), before);
    ok(&mut reopened, "undo", json!([]));
    assert_eq!(saved(&reopened), nested);
    ok(&mut reopened, "redo", json!([]));
    assert_eq!(saved(&reopened), before);
}

#[test]
fn scoped_reviewed_instance_removal_binds_the_explicit_list_and_preserves_the_anchor() {
    let mut d = Document::default();
    let created = ok(
        &mut d,
        "apply",
        json!([
            {"op":"rectangle","size":[1000,1000]},
            {"op":"rectangle","origin":[2000,0,0],"size":[1000,1000],"as":"leaf"},
            {"op":"make_component","target":{"ref":"leaf"}}
        ]),
    );
    let ids = &created["events"][0]["changes"]["created"];
    let root = ok(&mut d, "apply", group(json!([ids[0]])))["results"][0]["parent"]["after"].clone();
    let owner = ids[1].as_str().unwrap();
    let clip = d
        .capture_geometry(&d.status().revision, &[], vec![(owner.into(), vec![])])
        .unwrap();
    let path = [root.as_str().unwrap().to_owned()];
    let copies =
        d.paste_geometry_array(&d.status().revision, &path, &clip, &[[0.; 3], [2., 0., 0.]]);
    let children = &copies.events[0].changes.members.as_ref().unwrap().created;
    let sel = member_selection(&mut d, &root, &ids[0], false);
    let request = json!({"version":1,"action":"apply","base":d.status().revision,"steps":[{
        "op":"edit_topology","target":{"root_id":root,"path":[ids[0]]},
        "expected":sel["expected"],"edit":{"kind":"erase_elements","elements":sel["elements"],"keep_shared":false}
    }]});
    let erase = |doc: &mut Document, access, i: usize, reviewed: &[String]| {
        doc.remove_reviewed_member_selection(
            access,
            serde_json::from_value(request.clone()).unwrap(),
            vec![children[i].clone()],
            reviewed,
        )
    };
    let grant = Access {
        remove: true,
        ..Access::OWNER
    };
    let before = saved(&d);
    for (access, i, list) in [
        (Access::OWNER, 1, &children[1..]),
        (grant, 0, &children[1..]),
        (grant, 1, &children[..1]),
        (grant, 1, &children[..]),
        (grant, 1, &children[..0]),
    ] {
        let denied = erase(&mut d, access, i, list);
        assert!(!denied.ok && denied.events.is_empty());
        assert_eq!(saved(&d), before);
    }
    // Reopen the same initial scene for each selection. A remaining
    // sibling must take over the anchor, never another removed row.
    for remove in [&children[..1], &children[..]] {
        let mut doc = Document::from_fm(&before).unwrap();
        let sel = member_selection(&mut doc, &root, &ids[0], false);
        let mut fresh = request.clone();
        fresh["base"] = json!(doc.status().revision);
        fresh["steps"][0]["expected"] = sel["expected"].clone();
        let reply = doc.remove_reviewed_member_selection(
            grant,
            serde_json::from_value(fresh).unwrap(),
            remove.to_vec(),
            remove,
        );
        assert!(reply.ok, "{reply:?}");
        assert_eq!(reply.events.len(), 1);
        let changes = &reply.events[0].changes;
        assert_eq!(changes.members.as_ref().unwrap().removed, remove);
        assert_eq!(changes.definitions.len(), 1);
        assert!(changes.definitions[0].membership && !changes.definitions[0].geometry);
        let after = saved(&doc);
        ok(&mut doc, "undo", json!([]));
        assert_eq!(saved(&doc), before);
        reject(&mut doc, "redo", json!([]), "permission");
        assert!(execute(&mut doc, grant, "redo", json!([])).ok);
        assert_eq!(saved(&doc), after);
        let mut reopened = Document::from_fm(&after).unwrap();
        for live in [&mut doc, &mut reopened] {
            let restored = live
                .capture_geometry(&live.status().revision, &[], vec![(owner.into(), vec![])])
                .unwrap();
            let restored =
                live.paste_geometry(&live.status().revision, &path, &restored, [0., 3., 0.]);
            assert!(restored.ok, "{restored:?}");
            let fm: Value = serde_json::from_slice(&saved(live)).unwrap();
            let roots = fm["scene"]["groups"].as_array().unwrap();
            let source = roots.iter().find(|r| r["uid"] == owner).unwrap();
            let slots = roots
                .iter()
                .find_map(|row| row["children"].as_array())
                .unwrap();
            let peers: Vec<_> = slots
                .iter()
                .filter(|row| row["component"] == true)
                .collect();
            assert_eq!(peers.len(), 3 - remove.len());
            assert!(peers.iter().all(|row| row["proto"] == source["proto"]));
            if remove.len() == 1 {
                assert_eq!(peers[0]["uid"], children[1]);
            }
        }
    }
    let result = erase(&mut d, grant, 1, &children[1..]);
    assert!(result.ok, "{result:?}");
    assert_eq!(result.events.len(), 1);
    let changes = &result.events[0].changes;
    assert_eq!(changes.members.as_ref().unwrap().removed, children[1..]);
    assert_eq!(changes.definitions.len(), 1);
    let info = &changes.definitions[0];
    assert_eq!(info.prototype_id, owner);
    assert!(info.membership && !info.geometry && !info.placement);
    let after = saved(&d);
    assert!(!erase(&mut d, grant, 1, &children[1..]).ok);
    ok(&mut d, "undo", json!([]));
    assert_eq!(saved(&d), before);
    reject(&mut d, "redo", json!([]), "permission");
    assert!(execute(&mut d, grant, "redo", json!([])).ok);
    assert_eq!(saved(&d), after);
}

#[test]
fn scoped_reviewed_subgroup_needs_each_embedded_instance_once() {
    let mut d = Document::default();
    ok(
        &mut d,
        "apply",
        json!([
            {"op":"rectangle","as":"p","size":[1000,1000]},
            {"op":"make_component","target":{"ref":"p"}},
            {"op":"place_assembly","name":"Hall","children":[
                {"op":"group","name":"Room","children":[
                    {"op":"instance","target":{"ref":"p"},"origin":[2000,0,0]},
                    {"op":"instance","target":{"ref":"p"},"origin":[4000,0,0]}]},
                {"op":"instance","target":{"ref":"p"},"origin":[6000,0,0]}]}
        ]),
    );
    let before = saved(&d);
    let file: Value = serde_json::from_slice(&before).unwrap();
    let hall = &file["scene"]["groups"][1];
    let room = &hall["children"][0];
    let id = |v: &Value| v["uid"].as_str().unwrap().to_owned();
    let path = [id(hall)];
    let selected = vec![id(room)];
    let children: Vec<_> = room["children"]
        .as_array()
        .unwrap()
        .iter()
        .map(id)
        .collect();
    let sibling = id(&hall["children"][1]);
    let base = d.status().revision;
    use formo_core::model::GroupRemovalReview::*;
    let all = [sibling.clone(), id(room)];
    let listed = [children[0].clone(), children[1].clone(), sibling.clone()];
    let review = |placements: &[String], instances: &[String]| {
        d.group_contents_review(&base, &path, &Default::default(), placements, instances)
    };
    assert_eq!(review(&all, &listed), EntireGroup);
    assert_eq!(review(&selected, &children), ElementsOnly);
    assert_eq!(review(&all, &children), ElementsOnly);
    assert_eq!(
        review(
            &all,
            &[sibling.clone(), children[0].clone(), children[1].clone()]
        ),
        ElementsOnly
    );
    assert_eq!(
        review(
            &all,
            &[children[0].clone(), children[0].clone(), sibling.clone()]
        ),
        ElementsOnly
    );
    assert_eq!(
        review(&[sibling.clone(), sibling.clone()], &listed),
        ElementsOnly
    );
    assert_eq!(review(&children, &listed), ElementsOnly);
    assert_eq!(d.status().revision, base);
    assert_eq!(saved(&d), before);
    let grant = Access {
        remove: true,
        ..Access::OWNER
    };
    for list in [
        vec![],
        children[..1].to_vec(),
        vec![children[0].clone(), sibling.clone()],
        vec![children[0].clone(); 2],
    ] {
        let denied =
            d.remove_reviewed_children(grant, base.clone(), &path, selected.clone(), &list);
        assert!(!denied.ok && denied.events.is_empty());
        assert_eq!(saved(&d), before);
    }
    let r = d.remove_reviewed_children(grant, base, &path, selected.clone(), &children);
    assert!(r.ok, "{r:?}");
    assert_eq!(r.events.len(), 1);
    assert_eq!(
        r.events[0].changes.members.as_ref().unwrap().removed,
        selected
    );
    let after = saved(&d);
    let reopened = Document::from_fm(&after).unwrap();
    reopened
        .capture_family_geometry(
            &reopened.status().revision,
            &[id(hall), sibling],
            2,
            &[formo_api::Element {
                kind: formo_api::ElementKind::Face,
                index: 0,
            }],
        )
        .unwrap();
    let undo = execute(&mut d, Access::OWNER, "undo", json!([]));
    assert!(undo.ok && undo.events.len() == 1);
    assert_eq!(saved(&d), before);
    let restored = d.erased_selection(&undo.events[0], &path).unwrap();
    assert_eq!(restored.whole, selected);
    assert!(restored.parts.is_empty());
    // Neither the enclosing root nor descendants are part of the review.
    for other in [vec![], vec![id(hall), id(room)]] {
        let rows = d.erased_selection(&undo.events[0], &other).unwrap();
        assert!(rows.whole.is_empty() && rows.parts.is_empty());
    }
    let redo = execute(&mut d, grant, "redo", json!([]));
    assert!(redo.ok && redo.events.len() == 1);
    assert_eq!(saved(&d), after);
    assert!(d.erased_rows(&undo.events[0], &path).is_none());
    let cleared = d.erased_selection(&redo.events[0], &path).unwrap();
    assert!(cleared.whole.is_empty() && cleared.parts.is_empty());
}

#[test]
fn scoped_reviewed_children_require_the_original_parent_and_removal_grant() {
    for bound in [false, true] {
        let mut d = Document::default();
        let mut steps = json!([
            {"op":"rectangle","size":[1000,1000],"as":"first"},
            {"op":"rectangle","origin":[2000,0,0],"size":[1000,1000]},
            {"op":"rectangle","origin":[4000,0,0],"size":[1000,1000]}
        ]);
        if bound {
            steps.as_array_mut().unwrap().push(json!({
                "op":"add_dimension","target":{"ref":"first"},
                "binding":{"kind":"span","axis":"x"},"offset":[0,250,0]
            }));
        }
        let ids = ok(&mut d, "apply", steps)["events"][0]["changes"]["created"].clone();
        let root = ok(&mut d, "apply", group(ids.clone()))["results"][0]["parent"]["after"].clone();
        let a = member_selection(&mut d, &root, &ids[0], true);
        let wrap = ok(
            &mut d,
            "apply",
            json!([{"op":"group_members","path":[root],"name":"Inner","selections":[a]}]),
        );
        let inner = wrap["results"][0]["parent"]["after"]
            .as_str()
            .unwrap()
            .to_owned();
        let before = saved(&d);
        let sel = member_selection(&mut d, &root, &ids[1], false);
        let req = json!({"version":1,"action":"apply","base":d.status().revision,"steps":[{
            "op":"edit_topology","target":{"root_id":root,"path":[ids[1]]},
            "expected":sel["expected"],"edit":{"kind":"erase_elements","elements":sel["elements"],"keep_shared":false}
        }]});
        let grant = Access {
            remove: true,
            ..Access::OWNER
        };
        let mut whole = Document::from_fm(&before).unwrap();
        let parent = vec![root.as_str().unwrap().to_owned()];
        let original = whole.status().revision;
        use formo_core::model::GroupRemovalReview::*;
        let mut parts = std::collections::BTreeMap::new();
        for member in [&ids[1], &ids[2]] {
            let row = member_selection(&mut whole, &root, member, true);
            parts.insert(
                member.as_str().unwrap().to_owned(),
                serde_json::from_value::<Vec<formo_api::Element>>(row["elements"].clone()).unwrap(),
            );
        }
        let closed = [inner.clone()];
        assert_eq!(
            whole.group_contents_review(&original, &parent, &parts, &closed, &[]),
            EntireGroup
        );
        assert_eq!(
            whole.group_contents_review(&original, &parent, &parts, &[], &[]),
            ElementsOnly
        );
        assert_eq!(
            whole.group_contents_review(&original, &parent, &parts, &closed, &parent),
            ElementsOnly
        );
        assert_eq!(
            whole.group_contents_review(
                &original,
                &parent,
                &Default::default(),
                &[
                    inner.clone(),
                    ids[1].as_str().unwrap().into(),
                    ids[2].as_str().unwrap().into()
                ],
                &[]
            ),
            ElementsOnly
        );
        let last = parts.get_mut(ids[2].as_str().unwrap()).unwrap();
        last[1] = last[2];
        assert_eq!(
            whole.group_contents_review(&original, &parent, &parts, &closed, &[]),
            ElementsOnly
        );
        assert_eq!(saved(&whole), before);
        for (access, route, selected) in [
            (Access::OWNER, parent.clone(), vec![inner.clone()]),
            (grant, vec![], vec![inner.clone()]),
            (grant, parent.clone(), vec![inner.clone(), inner.clone()]),
            (
                grant,
                parent.clone(),
                vec![ids[1].as_str().unwrap().to_owned()],
            ),
            (grant, vec![inner.clone()], parent.clone()),
        ] {
            let denied =
                whole.remove_reviewed_children(access, original.clone(), &route, selected, &[]);
            assert!(!denied.ok && denied.events.is_empty());
            assert_eq!(saved(&whole), before);
        }
        let removed = whole.remove_reviewed_children(
            grant,
            original.clone(),
            &parent,
            vec![inner.clone()],
            &[],
        );
        if bound {
            assert_eq!(removed.error.unwrap().code, "object_in_use");
            assert_eq!(saved(&whole), before);
        } else {
            assert!(removed.ok && removed.events.len() == 1, "{removed:?}");
            let changes = removed.events[0].changes.members.as_ref().unwrap();
            assert_eq!(changes.removed, [inner.clone()]);
            assert!(changes.updated.is_empty());
            let after = saved(&whole);
            ok(&mut whole, "undo", json!([]));
            assert_eq!(saved(&whole), before);
            assert!(
                !whole
                    .remove_reviewed_children(grant, original, &parent, vec![inner.clone()], &[])
                    .ok
            );
            assert!(!execute(&mut whole, Access::OWNER, "redo", json!([])).ok);
            assert!(execute(&mut whole, grant, "redo", json!([])).ok);
            assert_eq!(saved(&whole), after);
        }
        let erase = |d: &mut Document, access, groups| {
            d.remove_reviewed_members(access, serde_json::from_value(req.clone()).unwrap(), groups)
        };
        for (access, groups) in [
            (Access::OWNER, vec![inner.clone()]),
            (grant, vec![inner.clone(), inner.clone()]),
            (grant, vec![root.as_str().unwrap().to_owned()]),
            (grant, vec![ids[1].as_str().unwrap().to_owned()]),
            (grant, vec![ids[2].as_str().unwrap().to_owned()]),
        ] {
            let reply = erase(&mut d, access, groups);
            assert!(!reply.ok && reply.events.is_empty());
            assert_eq!(saved(&d), before);
        }
        let reply = erase(&mut d, grant, vec![inner.clone()]);
        if bound {
            assert_eq!(reply.error.unwrap().code, "object_in_use");
            assert_eq!(saved(&d), before);
            continue;
        }
        assert!(reply.ok, "{:?}", reply.error);
        assert_eq!(reply.events.len(), 1);
        let changes = reply.events[0].changes.members.as_ref().unwrap();
        assert_eq!(changes.removed, [inner.clone()]);
        assert_eq!(json!(changes.updated), json!([ids[1]]));
        let erased = saved(&d);
        assert_ne!(erased, before);
        ok(&mut d, "undo", json!([]));
        assert_eq!(saved(&d), before);
        assert!(!erase(&mut d, grant, vec![inner]).ok);
        reject(&mut d, "redo", json!([]), "permission");
        assert!(execute(&mut d, grant, "redo", json!([])).ok);
        assert_eq!(saved(&d), erased);
    }
}

#[test]
fn nested_group_review_binds_path_protects_dimensions_and_never_empties_parent() {
    for only_child in [false, true] {
        let mut d = Document::default();
        let created = ok(
            &mut d,
            "apply",
            json!([
                {"op":"rectangle","size":[1000,1000],"as":"fixed"},
                {"op":"rectangle","origin":[2000,0,0],"size":[1000,1000]},
                {"op":"add_dimension","target":{"ref":"fixed"},"binding":{"kind":"span","axis":"x"},"offset":[0,200,0]}
            ]),
        );
        let ids = &created["events"][0]["changes"]["created"];
        let root = ok(&mut d, "apply", group(ids.clone()))["results"][0]["parent"]["after"].clone();
        let mut selections = vec![member_selection(&mut d, &root, &ids[0], true)];
        if only_child {
            selections.push(member_selection(&mut d, &root, &ids[1], true));
        }
        let parts = selections
            .iter()
            .map(|row| {
                (
                    row["id"].as_str().unwrap().to_owned(),
                    serde_json::from_value(row["elements"].clone()).unwrap(),
                )
            })
            .collect();
        let reply = execute(
            &mut d,
            Access::OWNER,
            "apply",
            json!([{
                "op":"group_members","path":[root],"name":"Nested","selections":selections
            }]),
        );
        assert!(reply.ok, "{:?}", reply.error);
        let inner = reply.events[0]
            .changes
            .reparented
            .as_ref()
            .unwrap()
            .after
            .clone()
            .unwrap();
        let path = [root.as_str().unwrap().to_owned(), inner.clone()];
        let before = saved(&d);
        let mut d = Document::from_fm(&before).unwrap();
        let base = d.status().revision;
        use formo_core::model::GroupRemovalReview::*;
        assert_eq!(
            d.group_removal_review(&base, &path, &parts),
            if only_child {
                WouldEmptyParent
            } else {
                EntireGroup
            }
        );
        assert_eq!(d.group_removal_review("stale", &path, &parts), ElementsOnly);
        assert_eq!(
            d.group_removal_review(&base, &path[1..], &parts),
            ElementsOnly
        );
        assert_eq!(
            d.group_removal_review(&base, &path[..1], &parts),
            ElementsOnly
        );
        let reply = d.remove_reviewed_children(
            Access {
                remove: true,
                ..Access::OWNER
            },
            base.clone(),
            &path[..1],
            vec![inner],
            &[],
        );
        assert!(!reply.ok && reply.events.is_empty());
        assert_eq!(d.status().revision, base);
        assert_eq!(saved(&d), before);
        ok(
            &mut d,
            "apply",
            json!([{
                "op":"edit_objects","targets":[{"id":root}],"edit":{"op":"set_locked","locked":true}
            }]),
        );
        let locked = Document::from_fm(&saved(&d)).unwrap();
        assert_eq!(
            locked.group_removal_review(&locked.status().revision, &path, &parts),
            ElementsOnly
        );
    }
}

#[test]
fn scoped_member_erasure_checks_exact_rows_references_and_redo_grants() {
    use formo_api::{EventEntry, EventSource};
    use formo_core::model::RequestControl;
    let mut d = Document::default();
    let created = ok(
        &mut d,
        "apply",
        json!([
            {"op":"rectangle","size":[1000,1000],"as":"fixed"},
            {"op":"rectangle","origin":[2000,0,0],"size":[1000,1000]},
            {"op":"add_dimension","target":{"ref":"fixed"},"binding":{"kind":"span","axis":"x"},"offset":[0,200,0]}
        ]),
    );
    let ids = &created["events"][0]["changes"]["created"];
    let root = ok(&mut d, "apply", group(ids.clone()))["results"][0]["parent"]["after"].clone();
    let erase = |d: &mut Document, member: &Value| {
        let sel = member_selection(d, &root, member, true);
        json!({"op":"edit_topology","target":{"root_id":root,"path":[member]},"expected":sel["expected"],
            "edit":{"kind":"erase_elements","elements":sel["elements"],"keep_shared":false}})
    };
    let first = erase(&mut d, &ids[0]);
    let last = erase(&mut d, &ids[1]);
    let confirmed = Access {
        remove: true,
        ..Access::OWNER
    };
    let native = |d: &mut Document, steps: Value| {
        let req = serde_json::from_value(
            json!({"version":1,"action":"apply","base":d.status().revision,"steps":steps}),
        )
        .unwrap();
        d.execute_from(
            confirmed,
            req,
            &RequestControl::default(),
            &EventSource {
                entry: EventEntry::Workbench,
                plugin_command: None,
            },
        )
    };
    let before = saved(&d);
    let mut duplicate = last.clone();
    duplicate["edit"]["elements"][3] = duplicate["edit"]["elements"][1].clone();
    let mut selected: std::collections::BTreeMap<String, Vec<formo_api::Element>> = [&first, &last]
        .into_iter()
        .map(|step| {
            (
                step["target"]["path"][0].as_str().unwrap().to_owned(),
                serde_json::from_value(step["edit"]["elements"].clone()).unwrap(),
            )
        })
        .collect();
    let revision = d.status().revision;
    let parent = root.as_str().unwrap();
    assert!(d.selection_fills_group(&revision, parent, &selected));
    assert!(!d.selection_fills_group("stale", parent, &selected));
    let review = d.remove_confirmed_objects(confirmed, revision.clone(), vec![parent.to_owned()]);
    assert!(!review.ok && review.events.is_empty());
    assert_eq!(saved(&d), before);
    let other = ids[1].as_str().unwrap();
    selected.insert(
        other.into(),
        serde_json::from_value(duplicate["edit"]["elements"].clone()).unwrap(),
    );
    assert!(!d.selection_fills_group(&revision, parent, &selected));
    selected.remove(other);
    assert!(!d.selection_fills_group(&revision, parent, &selected));
    reject(&mut d, "apply", json!([last]), "permission");
    assert!(execute(&mut d, confirmed, "apply", json!([last]))
        .error
        .is_some());
    for (steps, code) in [
        (json!([duplicate]), "selection"),
        (json!([first]), "object_in_use"),
        (json!([first, last]), "empty_group"),
    ] {
        let denied = native(&mut d, steps);
        assert_eq!(denied.error.unwrap().code, code);
        assert!(denied.events.is_empty());
        assert_eq!(saved(&d), before);
    }
    let r = native(&mut d, json!([last]));
    assert!(r.ok, "{:?}", r.error);
    assert_eq!(r.events.len(), 1);
    let change = &r.events[0].changes;
    assert_eq!(
        json!(change.members.as_ref().unwrap().removed),
        json!([ids[1]])
    );
    assert_eq!(json!(change.updated), json!([root]));
    let after = saved(&d);
    let undo = ok(&mut d, "undo", json!([]));
    assert_eq!(
        undo["events"][0]["changes"]["members"]["created"],
        json!([ids[1]])
    );
    assert_eq!(saved(&d), before);
    reject(&mut d, "redo", json!([]), "permission");
    assert!(execute(&mut d, confirmed, "redo", json!([])).ok);
    assert_eq!(saved(&d), after);
}

#[test]
fn scoped_reference_and_layer_protection_are_checked_before_regroup_or_join() {
    let mut d = Document::default();
    let created = ok(
        &mut d,
        "apply",
        json!([
            {"op":"rectangle","size":[1000,1000]},
            {"op":"rectangle","origin":[2000,0,0],"size":[1000,1000]}
        ]),
    );
    let ids = &created["events"][0]["changes"]["created"];
    let root = ok(&mut d, "apply", group(ids.clone()))["results"][0]["parent"]["after"].clone();
    ok(
        &mut d,
        "apply",
        json!([{"op":"set_document_data","plugin":"child","value":{"x":1},
        "schema":{"to":{"version":1,"objects":[{"root_id":root,"path":[ids[1]]}]}}}]),
    );
    let mut d = Document::from_fm(&saved(&d)).unwrap();
    let b = member_selection(&mut d, &root, &ids[1], true);
    reject(
        &mut d,
        "apply",
        json!([{"op":"group_members","path":[root],"name":"Nested","selections":[b]}]),
        "object_in_use",
    );
    let before = saved(&d);
    let status = d.status();
    let r=d.execute_gesture(serde_json::from_value(json!({"version":1,"unit":"mm","action":"apply","base":status.revision,
        "steps":[{"op":"rectangle","origin":[1000,0,0],"size":[1000,1000]},{"op":"place_member","path":[root]}]})).unwrap());
    assert_eq!(r.error.unwrap().code, "object_in_use");
    assert_eq!(d.status(), status);
    assert_eq!(saved(&d), before);
    let mut scene: Value = serde_json::from_slice(&before).unwrap();
    scene["scene"]["groups"][0]["locked"] = json!(true);
    let mut locked = Document::from_fm(&serde_json::to_vec(&scene).unwrap()).unwrap();
    reject(
        &mut locked,
        "apply",
        json!([{"op":"rectangle","size":[100,100]},{"op":"place_member","path":[root]}]),
        "locked",
    );
}

#[test]
fn scoped_bridge_is_atomic_and_does_not_orphan_anchors() {
    for second in [false, true] {
        let mut d = Document::default();
        let mut rows = json!([
            {"op":"rectangle","size":[1000,1000],"as":"left"},
            {"op":"rectangle","origin":[2000,0,0],"size":[1000,1000],"as":"right"},
            {"op":"add_dimension","target":{"ref":"right"},"binding":{"kind":"span","axis":"x"},"offset":[0,200,0]}
        ]);
        if second {
            rows.as_array_mut().unwrap().push(json!({"op":"add_dimension","target":{"ref":"left"},"binding":{"kind":"span","axis":"x"},"offset":[0,200,0]}));
        }
        let made = ok(&mut d, "apply", rows);
        let ids = &made["events"][0]["changes"]["created"];
        let root = ok(&mut d, "apply", group(ids.clone()))["results"][0]["parent"]["after"].clone();
        let steps = json!([{"op":"rectangle","origin":[1000,0,0],"size":[1000,1000]},{"op":"place_member","path":[root]}]);
        let before = saved(&d);
        let status = d.status();
        ok(&mut d, "preview", steps.clone());
        assert_eq!(saved(&d), before);
        let mut mixed = steps.clone();
        mixed
            .as_array_mut()
            .unwrap()
            .push(json!({"op":"set_north","degrees":9}));
        reject(&mut d, "apply", mixed, "invalid_request");
        let r=d.execute_gesture(serde_json::from_value(json!({"version":1,"unit":"mm","action":"apply","base":status.revision,"steps":steps})).unwrap());
        if second {
            assert_eq!(r.error.unwrap().code, "object_in_use");
            assert_eq!(d.status(), status);
            assert_eq!(saved(&d), before);
            continue;
        }
        assert!(r.ok, "{:?}", r.error);
        let members = r.events[0].changes.members.as_ref().unwrap();
        assert!(members.created.is_empty());
        assert_eq!(json!(members.updated), json!([ids[1]]));
        assert_eq!(json!(members.removed), json!([ids[0]]));
        let after = saved(&d);
        ok(&mut d, "undo", json!([]));
        assert_eq!(saved(&d), before);
        ok(&mut d, "redo", json!([]));
        assert_eq!(saved(&d), after);
    }
}

#[test]
fn nested_regroup_cannot_renumber_an_unrelated_cylinder() {
    let mut d = Document::default();
    let first = ok(
        &mut d,
        "apply",
        json!([{"op":"rectangle","size":[1000,1000]}]),
    );
    let ids = &first["events"][0]["changes"]["created"];
    let root = ok(&mut d, "apply", group(ids.clone()))["results"][0]["parent"]["after"].clone();
    ok(
        &mut d,
        "apply",
        json!([{"op":"cylinder","radius":200,"height":2000,"segments":48}]),
    );
    let a = member_selection(&mut d, &root, &ids[0], true);
    let steps = json!([{"op":"group_members","path":[root],"name":"Nested","selections":[a]}]);
    for mode in ["preview", "apply"] {
        reject(&mut d, mode, steps.clone(), "protected_curve");
    }
}

#[test]
fn nested_mixed_members_preserve_anchor_paths_events_and_order_across_reopen() {
    let mut d = Document::default();
    let created = ok(
        &mut d,
        "apply",
        json!([
            {"op":"rectangle","size":[1000,1000],"as":"first"},
            {"op":"rectangle","origin":[2000,0,0],"size":[1000,1000]},
            {"op":"rectangle","origin":[4000,0,0],"size":[1000,1000]},
            {"op":"add_dimension","target":{"ref":"first"},"binding":{"kind":"span","axis":"x"},"offset":[0,250,0]}
        ]),
    );
    let ids = &created["events"][0]["changes"]["created"];
    let parent = ok(&mut d, "apply", group(ids.clone()))["results"][0]["parent"]["after"].clone();
    let before = saved(&d);
    let a = member_selection(&mut d, &parent, &ids[0], true);
    let b = member_selection(&mut d, &parent, &ids[1], false);
    let c = member_selection(&mut d, &parent, &ids[2], true);
    let make = |selections: Value| json!([{"op":"group_members","path":[parent],"name":"Inside","selections":selections}]);
    let steps = make(json!([c, b, a]));
    let mut wrong = a.clone();
    wrong["expected"]["path"][1] = ids[2].clone();
    reject(&mut d, "apply", make(json!([wrong])), "conflict");
    let mut mixed = steps.clone();
    mixed
        .as_array_mut()
        .unwrap()
        .push(json!({"op":"set_north","degrees":8}));
    reject(&mut d, "apply", mixed, "invalid_request");
    ok(&mut d, "preview", steps.clone());
    assert_eq!(saved(&d), before);
    let reply = execute(&mut d, Access::OWNER, "apply", steps);
    assert!(reply.ok, "{:?}", reply.error);
    assert_eq!(reply.events.len(), 1);
    let change = &reply.events[0].changes;
    assert_eq!(change.top_level_delta(), 0);
    assert_eq!(json!(change.updated), json!([parent]));
    assert!(change.created.is_empty() && change.removed.is_empty());
    let event = change.reparented.as_ref().unwrap();
    let wrapper = event.after.as_ref().unwrap();
    assert_eq!(json!(event.path), json!([parent]));
    assert_eq!(json!(event.members), json!([ids[0], ids[2]]));
    assert_eq!(event.extracted.len(), 1);
    let grouped = saved(&d);
    let file: Value = serde_json::from_slice(&grouped).unwrap();
    let kids = &file["scene"]["groups"][0]["children"];
    assert_eq!(kids[0]["uid"], *wrapper);
    assert_eq!(kids[1]["uid"], ids[1]);
    assert_eq!(kids[0]["children"][2]["uid"], event.extracted[0]);
    for end in ["a", "b"] {
        assert_eq!(
            file["scene"]["dimensions"][0]["anchors"][end]["path"],
            json!([parent, wrapper, ids[0]])
        );
    }
    let undone = ok(&mut d, "undo", json!([]));
    assert_eq!(undone["events"][0]["changes"], json!(change.inverse()));
    assert_eq!(saved(&d), before);
    ok(&mut d, "redo", json!([]));
    assert_eq!(saved(&d), grouped);
    let mut d = Document::from_fm(&grouped).unwrap();
    let explode = json!([{"op":"ungroup_member","path":[parent],"id":wrapper}]);
    ok(&mut d, "apply", explode);
    let flat = saved(&d);
    let file: Value = serde_json::from_slice(&flat).unwrap();
    assert_eq!(
        file["scene"]["dimensions"][0]["anchors"]["b"]["path"],
        json!([parent, ids[0]])
    );
    assert_eq!(
        file["scene"]["groups"][0]["children"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
    ok(&mut d, "undo", json!([]));
    assert_eq!(saved(&d), grouped);
    ok(&mut d, "redo", json!([]));
    assert_eq!(saved(&d), flat);
}

#[test]
fn grouping_and_dissolving_keep_both_subsequences_and_inverse_patches() {
    let mut doc = Document::default();
    let steps: Vec<_> = (0..6)
        .map(|i| json!({"op":"box","size":[100,100,100+i],"origin":[i*123,900,0]}))
        .collect();
    let ids = ok(&mut doc, "apply", json!(steps))["events"][0]["changes"]["created"]
        .as_array()
        .unwrap()
        .clone();
    let before = saved(&doc);
    for mask in 1usize..64 {
        let has = |index: usize| mask & (1 << index) != 0;
        let first = mask.trailing_zeros() as usize;
        let wanted: Vec<_> = (0..6).filter(|&i| has(i)).map(|i| ids[i].clone()).collect();
        let selection: Vec<_> = wanted.iter().rev().collect();
        let request = group(json!(selection));
        let rev = doc.status();
        let preview = ok(&mut doc, "preview", request.clone());
        assert_eq!(preview["results"][0]["ids"], json!(wanted));
        assert_eq!(
            preview["results"][0]["parent"]["after"]
                .as_str()
                .unwrap()
                .len(),
            32
        );
        assert_eq!(doc.status(), rev);
        assert_eq!(doc.export_fm(), before);
        let reply = ok(&mut doc, "apply", request);
        let event = &reply["events"][0]["changes"];
        let root = &event["created"][0];
        assert_eq!(event["updated"], json!(wanted));
        assert_eq!(event["reparented"], json!({"before":null,"after":root}));
        let mut survivors: Vec<_> = (0..6)
            .filter(|&i| !has(i))
            .map(|i| ids[i].clone())
            .collect();
        survivors.insert(first, root.clone());
        let after = saved(&doc);
        let actual = items(&mut doc);
        let roots: Vec<_> = actual
            .as_array()
            .unwrap()
            .iter()
            .map(|o| o["id"].clone())
            .collect();
        assert_eq!(roots, survivors);
        let listed = ok(
            &mut doc,
            "query",
            json!([{"op":"list_children","target":{"id":root}}]),
        );
        let children: Vec<_> = listed["results"][0]["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|o| o["id"].clone())
            .collect();
        assert_eq!(children, wanted);
        let back = ok(&mut doc, "undo", json!([]));
        assert_eq!(
            back["events"][0]["changes"]["reparented"],
            json!({"before":root,"after":null})
        );
        assert_eq!(doc.export_fm(), before);
        let redo = ok(&mut doc, "redo", json!([]));
        assert_eq!(redo["events"][0]["changes"], *event);
        assert_eq!(doc.export_fm(), after);
        let flat = ok(&mut doc, "apply", ungroup(root));
        assert_eq!(flat["events"][0]["changes"], back["events"][0]["changes"]);
        survivors.splice(first..=first, wanted);
        let restored: Vec<_> = items(&mut doc)
            .as_array()
            .unwrap()
            .iter()
            .map(|o| o["id"].clone())
            .collect();
        assert_eq!(restored, survivors);
        let exploded = saved(&doc);
        ok(&mut doc, "undo", json!([]));
        assert_eq!(doc.export_fm(), after);
        ok(&mut doc, "redo", json!([]));
        assert_eq!(doc.export_fm(), exploded);
        ok(&mut doc, "undo", json!([]));
        ok(&mut doc, "undo", json!([]));
        assert_eq!(doc.export_fm(), before);
    }
}

#[test]
fn native_wrapper_keeps_nested_dimension_paths_and_rejects_recipe_nesting() {
    fn editor(d: &mut Document, steps: Value) -> Value {
        let input = json!({"version":1,"unit":"mm","action":"apply","base":d.status().revision,"steps":steps});
        let reply = d.execute_gesture(serde_json::from_value(input).unwrap());
        assert!(reply.ok, "{:?}", reply.error);
        assert_eq!(reply.events.len(), 1);
        json!(reply)
    }
    let mut d = Document::default();
    let event = ok(
        &mut d,
        "apply",
        json!([
            {"op":"rectangle","as":"p","size":[2000,1000]},
            {"op":"add_dimension","target":{"ref":"p"},"binding":{"kind":"span","axis":"x"},"offset":[150,150,0]},
            {"op":"rectangle","origin":[4000,0,0],"size":[1000,1000]}
        ]),
    );
    let ids = &event["events"][0]["changes"]["created"];
    let inner =
        ok(&mut d, "apply", group(json!([ids[0]])))["events"][0]["changes"]["created"][0].clone();
    let before = saved(&d);
    let wrap = group(json!([inner, ids[1]]));
    reject(&mut d, "apply", wrap.clone(), "placement");
    let outer = editor(&mut d, wrap)["events"][0]["changes"]["created"][0].clone();
    let wrapped = saved(&d);
    let path = json!([outer, inner, ids[0]]);
    assert_eq!(lines(&mut d)[0]["paths"], json!([path, path]));
    ok(&mut d, "undo", json!([]));
    assert_eq!(saved(&d), before);
    ok(&mut d, "redo", json!([]));
    assert_eq!(saved(&d), wrapped);
    ok(
        &mut d,
        "apply",
        json!([
            {"op":"rotate","target":{"id":outer},"axis":"z","degrees":90,"pivot":[0,0,0]},
            {"op":"translate","target":{"id":outer},"delta":[100,200,300]}
        ]),
    );
    let moved = saved(&d);
    let mut d = Document::from_fm(&moved).unwrap();
    let mut dims = lines(&mut d);
    let original = member_selection(&mut d, &outer, &ids[1], false);
    let motion = json!([
        {"op":"edit_topology","target":{"root_id":outer,"path":[ids[1]]},"expected":original["expected"],
         "edit":{"kind":"move_elements","elements":original["elements"],"delta":[0,-250,0]}},
        {"op":"edit_objects","targets":[{"root_id":outer,"path":[inner]}],
         "edit":{"op":"translate","delta":[250,0,0]}}
    ]);
    // A group-only motion must bind its real parent even without any
    // topology handles. Neither a recipe nor a loose sibling gets this path.
    let group_only = json!([motion[1]]);
    assert!(!execute(&mut d, Access::OWNER, "apply", group_only.clone()).ok);
    let stale = json!({"version":1,"unit":"mm","action":"apply","base":d.status().revision,"steps":group_only});
    for targets in [
        json!([]),
        json!([{"root_id":outer,"path":[ids[1]]}]),
        json!([{"root_id":outer,"path":[inner]}, {"root_id":outer,"path":[inner]}]),
        json!([{"root_id":outer,"path":[inner]}, {"root_id":outer,"path":[inner,ids[0]]}]),
        json!([{"root_id":outer,"path":[inner]}, {"root_id":inner,"path":[ids[0]]}]),
    ] {
        let mut invalid = stale.clone();
        invalid["steps"][0]["targets"] = targets;
        let denied = d.execute_gesture(serde_json::from_value(invalid).unwrap());
        assert!(!denied.ok && denied.events.is_empty());
        assert_eq!(saved(&d), moved);
    }
    let applied = editor(&mut d, group_only);
    assert_eq!(
        applied["events"][0]["changes"]["members"]["updated"],
        json!([inner])
    );
    let placed = saved(&d);
    let dims_after = lines(&mut d);
    assert_eq!(dims_after[0]["paths"], dims[0]["paths"]);
    assert_ne!(dims_after, dims);
    assert_eq!(lines(&mut Document::from_fm(&placed).unwrap()), dims_after);
    let denied = d.execute_gesture(serde_json::from_value(stale).unwrap());
    assert!(!denied.ok && denied.events.is_empty());
    assert_eq!(saved(&d), placed);
    ok(&mut d, "undo", json!([]));
    assert_eq!(saved(&d), moved);
    ok(&mut d, "redo", json!([]));
    assert_eq!(saved(&d), placed);
    ok(&mut d, "undo", json!([]));
    let refreshed = member_selection(&mut d, &outer, &ids[1], false);
    let mut motion = motion;
    motion[0]["expected"] = refreshed["expected"].clone();
    let mut wrong = motion.clone();
    wrong[1]["edit"]["delta"] = json!([0, 250, 0]);
    let request =
        json!({"version":1,"unit":"mm","action":"apply","base":d.status().revision,"steps":wrong});
    let denied = d.execute_gesture(serde_json::from_value(request).unwrap());
    assert!(!denied.ok && denied.events.is_empty());
    assert_eq!(saved(&d), moved);
    assert!(!execute(&mut d, Access::OWNER, "apply", motion.clone()).ok);
    let shifted = editor(&mut d, motion);
    let changed = &shifted["events"][0]["changes"]["members"]["updated"];
    assert!(changed.as_array().unwrap().contains(&inner));
    assert!(changed.as_array().unwrap().contains(&ids[1]));
    let shifted_dims = lines(&mut d);
    assert_eq!(shifted_dims[0]["paths"], dims[0]["paths"]);
    assert_ne!(shifted_dims, dims);
    let translated = saved(&d);
    let mut check = Document::from_fm(&translated).unwrap();
    assert_eq!(lines(&mut check), shifted_dims);
    ok(&mut d, "undo", json!([]));
    assert_eq!(saved(&d), moved);
    ok(&mut d, "redo", json!([]));
    assert_eq!(saved(&d), translated);
    ok(&mut d, "undo", json!([]));
    let sibling = member_selection(&mut d, &outer, &ids[1], true);
    let add_layer = json!([{"op":"group_members","path":[outer],"name":"Wrapper",
        "selections":[sibling,{"id":inner,"elements":[]}]}]);
    reject(&mut d, "apply", add_layer.clone(), "placement");
    let change = editor(&mut d, add_layer);
    let wrapper = &change["results"][0]["parent"]["after"];
    let nested = saved(&d);
    let mut nested_dims = dims.clone();
    let path = json!([outer, wrapper, inner, ids[0]]);
    nested_dims[0]["paths"] = json!([path, path]);
    assert_eq!(lines(&mut d), nested_dims);
    ok(&mut d, "undo", json!([]));
    assert_eq!(saved(&d), moved);
    ok(&mut d, "redo", json!([]));
    assert_eq!(saved(&d), nested);
    let mut d = Document::from_fm(&nested).unwrap();
    let lift = json!([{"op":"ungroup_member","path":[outer],"id":wrapper}]);
    reject(&mut d, "apply", lift.clone(), "placement");
    editor(&mut d, lift);
    assert_eq!(lines(&mut d), dims);
    assert_eq!(saved(&d), moved);
    editor(&mut d, ungroup(&outer));
    dims[0]["paths"] = json!([[inner, ids[0]], [inner, ids[0]]]);
    assert_eq!(lines(&mut d), dims);
    let lifted = saved(&d);
    ok(&mut d, "undo", json!([]));
    assert_eq!(saved(&d), moved);
    ok(&mut d, "redo", json!([]));
    assert_eq!(saved(&d), lifted);
}

#[test]
fn two_dimensioned_walls_can_move_as_one_and_split_after_reopening() {
    let (mut doc, ids) = project();
    let north = &ids[1];
    let south = &ids[2];
    ok(
        &mut doc,
        "apply",
        json!([{"op":"add_dimension","target":{"id":south},"binding":{"kind":"span","axis":"z"},"offset":[450,0,0]}]),
    );
    let before = saved(&doc);
    let old = lines(&mut doc);
    assert_eq!(old.len(), 5);
    let reply = ok(&mut doc, "apply", group(json!([south, north])));
    let root = &reply["events"][0]["changes"]["created"][0];
    let after = saved(&doc);
    let moved = lines(&mut doc);
    assert_eq!(moved.len(), old.len());
    let mut num = 0;
    for (prior, current) in old.iter().zip(&moved) {
        let leaf = &prior["paths"][0][0];
        if leaf == north || leaf == south {
            num += 1;
            let mut expected = prior.clone();
            expected["paths"] = json!([[root, leaf], [root, leaf]]);
            assert_eq!(current, &expected);
        } else {
            assert_eq!(current, prior);
        }
    }
    assert_eq!(num, 2);
    reject(
        &mut doc,
        "query",
        json!([{"op":"get","target":{"id":north}}]),
        "not_found",
    );
    ok(&mut doc, "undo", json!([]));
    assert_eq!(doc.export_fm(), before);
    ok(&mut doc, "redo", json!([]));
    assert_eq!(doc.export_fm(), after);
    let t = json!({"id":root});
    ok(
        &mut doc,
        "apply",
        json!([
            {"op":"rotate","target":t,"axis":"z","degrees":90},
            {"op":"mirror","target":t,"axis":"x","at":100},
            {"op":"translate","target":t,"delta":[300,-100,250]}
        ]),
    );
    let rotated = saved(&doc);
    let mut reopened = Document::from_fm(&rotated).unwrap();
    let measurements = |doc: &mut Document, parent: Option<&Value>| {
        let ops: Vec<_> = [north, south]
            .iter()
            .map(|id| {
                let target = if let Some(id0) = parent {
                    json!({"root_id":id0,"path":[id]})
                } else {
                    json!({"id":id})
                };
                json!({"op":"measure","target":target})
            })
            .collect();
        let out = ok(doc, "query", json!(ops));
        out["results"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["geometry"].clone())
            .collect::<Vec<_>>()
    };
    let nested = measurements(&mut reopened, Some(root));
    let shifted = lines(&mut reopened);
    assert_eq!(shifted.len(), old.len());
    assert_ne!(shifted, moved);
    ok(&mut reopened, "apply", ungroup(root));
    assert_eq!(measurements(&mut reopened, None), nested);
    let dissolved = lines(&mut reopened);
    assert_eq!(dissolved.len(), old.len());
    for ((a, b), c) in old.iter().zip(&shifted).zip(&dissolved) {
        let mut expected = b.clone();
        expected["paths"] = a["paths"].clone();
        assert_eq!(&expected, c);
    }
    let flat = saved(&reopened);
    ok(&mut reopened, "undo", json!([]));
    assert_eq!(reopened.export_fm(), rotated);
    ok(&mut reopened, "redo", json!([]));
    assert_eq!(reopened.export_fm(), flat);
    assert_eq!(lines(&mut Document::from_fm(&flat).unwrap()), dissolved);
}

#[test]
fn reject_stale_missing_mixed_protected_or_unsupported_placements_as_a_set() {
    let (mut doc, ids) = project();
    let walls = group(json!([ids[1], ids[2]]));
    let before = doc.export_fm();
    let ro = execute(&mut doc, Access::READ, "apply", walls.clone());
    assert_eq!(ro.error.unwrap().code, "permission");
    assert_eq!(doc.export_fm(), before);
    for (bad, why) in [
        (group(json!([])), "limit"),
        (group(json!(vec![&ids[1]; 256])), "limit"),
        (group(json!([ids[1], ids[1]])), "duplicate_target"),
        (group(json!([ids[1], "not-present"])), "not_found"),
        (group(json!([ids[1], ids[5]])), "placement"),
        (group(json!([ids[1], ids[7]])), "placement"),
        (ungroup(&json!(ids[2])), "placement"),
        (json!([{"op":"list"},walls[0]]), "invalid_request"),
        (json!([walls[0],{"op":"list"}]), "invalid_request"),
    ] {
        for action in ["preview", "validate", "apply"] {
            reject(&mut doc, action, bad.clone(), why);
        }
    }
    let rev = doc.status().revision;
    ok(
        &mut doc,
        "apply",
        json!([{"op":"set_layer_state","name":"围护","locked":true}]),
    );
    let payload = json!({"version":1,"action":"apply","base":rev,"steps":walls});
    let stale = doc.execute_json(Access::OWNER, &serde_json::to_vec(&payload).unwrap());
    assert_eq!(stale.error.unwrap().code, "conflict");
    assert!(stale.events.is_empty());
    reject(&mut doc, "apply", group(json!([ids[0], ids[1]])), "locked");
    ok(&mut doc, "undo", json!([]));
    let made = ok(&mut doc, "apply", walls);
    let root = &made["results"][0]["parent"]["after"];
    reject(&mut doc, "apply", group(json!([root, ids[3]])), "placement");
    ok(
        &mut doc,
        "apply",
        json!([{"op":"set_layer_state","name":"围护","locked":true}]),
    );
    reject(&mut doc, "apply", ungroup(root), "locked");
    ok(&mut doc, "undo", json!([]));
    ok(
        &mut doc,
        "apply",
        json!([
            {"op":"define_material","name":"覆色","rgb":[51,99,170]},
            {"op":"paint","target":{"id":root},"material":"覆色"}
        ]),
    );
    let painted = saved(&doc);
    let lifted = ok(&mut doc, "apply", ungroup(root));
    assert!(lifted["events"][0]["changes"]["topics"]
        .as_array()
        .unwrap()
        .contains(&json!("materials")));
    ok(&mut doc, "undo", json!([]));
    assert_eq!(doc.export_fm(), painted);
}

#[test]
fn a_binding_to_a_root_or_a_member_blocks_relocation_without_parsing_unknown_json() {
    for typed in [true, false] {
        let (mut doc, ids) = project();
        let mut put = json!({"op":"set_document_data","plugin":"fixture","value":{"note":ids[1]}});
        if typed {
            put["schema"] = json!({"to":{"version":1,"objects":[{"id":ids[1]}]}});
        }
        ok(&mut doc, "apply", json!([put]));
        let mut doc = Document::from_fm(&saved(&doc)).unwrap();
        reject(
            &mut doc,
            "apply",
            group(json!([ids[2], ids[1]])),
            if typed {
                "object_in_use"
            } else {
                "protected_record"
            },
        );
        if typed {
            let done = ok(&mut doc, "apply", group(json!([ids[2], ids[3]])));
            let root = &done["results"][0]["parent"]["after"];
            let target = json!({"root_id":root,"path":[ids[3]]});
            ok(
                &mut doc,
                "apply",
                json!([{"op":"set_document_data","plugin":"child","value":{"x":1},
                "schema":{"to":{"version":1,"objects":[target]}}}]),
            );
            let mut doc = Document::from_fm(&saved(&doc)).unwrap();
            reject(&mut doc, "apply", ungroup(root), "object_in_use");
        }
    }
}

#[test]
fn capacity_failure_reverts_the_published_child_order_and_dimension_paths() {
    use formo_core::model::display::DrawingLimits;
    let (mut doc, ids) = project();
    doc.bind_drawing(DrawingLimits {
        placements: 8,
        triangles: 2000,
        edges: 2000,
    })
    .unwrap();
    let q = group(json!([ids[1], ids[3], ids[0]]));
    let prior = lines(&mut doc);
    for action in ["validate", "preview", "apply"] {
        reject(&mut doc, action, q.clone(), "display_limit");
        assert_eq!(doc.window_drawing().unwrap().items.len(), 8);
        assert_eq!(lines(&mut doc), prior);
        assert!(!doc.history_state().can_undo);
    }
    ok(
        &mut doc,
        "apply",
        json!([{"op":"translate","target":{"id":ids[1]},"delta":[300,0,0]}]),
    );
    assert_ne!(lines(&mut doc), prior);
    ok(&mut doc, "undo", json!([]));
    assert_eq!(lines(&mut doc), prior);
}

#[test]
fn editor_groups_one_curved_peer_without_changing_shared_rims() {
    let editor = |d: &mut Document, steps: Value| {
        d.execute_gesture(
            serde_json::from_value(json!({"version":1,"unit":"mm",
            "action":"apply","base":d.status().revision,"steps":steps}))
            .unwrap(),
        )
    };
    for i in [0usize, 2] {
        let mut d = Document::default();
        let made = ok(
            &mut d,
            "apply",
            json!([
                {"op":"cylinder","radius":200,"height":1800,"segments":24,"as":"q"},
                {"op":"make_component","target":{"ref":"q"}},
                {"op":"cylinder","origin":[2000,0,0],"radius":120,"height":1200,"segments":32},
                {"op":"instance","target":{"ref":"q"},"origin":[4000,0,0],"as":"peer"},
                {"op":"add_dimension","target":{"ref":"peer"},"binding":{"kind":"span","axis":"z"},"offset":[0,200,0]}
            ]),
        );
        let ids = &made["events"][0]["changes"]["created"];
        let before = saved(&d);
        let scene = |b: &[u8]| serde_json::from_slice::<Value>(b).unwrap()["scene"].clone();
        let prior = scene(&before);
        let r = editor(&mut d, group(json!([ids[i]])));
        assert!(r.ok && r.events.len() == 1, "{r:?}");
        let after = saved(&d);
        let s = scene(&after);
        let wrapper = &s["groups"][i];
        let child = &wrapper["children"][0];
        let other = &s["groups"][2 - i];
        assert_eq!(child["uid"], ids[i]);
        assert_eq!(child["proto"], other["proto"]);
        assert_eq!(
            s["protos"][child["proto"].as_u64().unwrap() as usize],
            prior["protos"][0]
        );
        assert_eq!(
            s["protos"][s["groups"][1]["proto"].as_u64().unwrap() as usize],
            prior["protos"][1]
        );
        let path = if i == 2 {
            json!([wrapper["uid"], ids[2]])
        } else {
            json!([ids[2]])
        };
        assert_eq!(s["dimensions"][0]["anchors"]["a"]["path"], path);
        let mut opened = Document::from_fm(&after).unwrap();
        let r = editor(&mut opened, ungroup(&wrapper["uid"]));
        assert!(r.ok && r.events.len() == 1, "{r:?}");
        let back = saved(&opened);
        assert_eq!(scene(&back), prior);
        ok(&mut opened, "undo", json!([]));
        assert_eq!(saved(&opened), after);
        ok(&mut opened, "redo", json!([]));
        assert_eq!(saved(&opened), back);
        ok(&mut d, "undo", json!([]));
        assert_eq!(saved(&d), before);
        ok(&mut d, "redo", json!([]));
        assert_eq!(saved(&d), after);
    }
}

#[test]
fn editor_regroup_keeps_curve_ids_and_dimension_paths_around_new_wrappers() {
    let editor = |d: &mut Document, steps: Value| {
        d.execute_gesture(serde_json::from_value(json!({"version":1,"unit":"mm","action":"apply","base":d.status().revision,"steps":steps})).unwrap())
    };
    for shared in [false, true] {
        let mut d = Document::default();
        let mut steps = json!([
            {"op":"define_layer","name":"Posts"},
            {"op":"define_material","name":"Zinc","rgb":[33,45,65]},
            {"op":"activate_layer","name":"Posts"},
            {"op":"cylinder","radius":250,"height":1500,"segments":24,"as":"p"},
            {"op":"paint","target":{"ref":"p"},"material":"Zinc"},
            {"op":"add_dimension","target":{"ref":"p"},"binding":{"kind":"span","axis":"z"},"offset":[0,100,0]}
        ]);
        if shared {
            steps
                .as_array_mut()
                .unwrap()
                .push(json!({"op":"make_component","target":{"ref":"p"}}));
        }
        steps.as_array_mut().unwrap().extend([
            json!({"op":"activate_layer","name":"Layer 0"}),
            json!({"op":"cylinder","origin":[2000,0,0],"radius":120,"height":2300,"segments":32,"as":"kept"}),
            json!({"op":"add_dimension","target":{"ref":"kept"},"binding":{"kind":"span","axis":"z"},"offset":[0,200,0]})
        ]);
        steps.as_array_mut().unwrap().push(if shared {
            json!({"op":"instance","target":{"ref":"p"},"origin":[4000,0,0]})
        } else {
            json!({"op":"rectangle","origin":[4000,0,0],"size":[500,500]})
        });
        let created = ok(&mut d, "apply", steps);
        let ids = &created["events"][0]["changes"]["created"];
        let prior = saved(&d);
        let original: Value = serde_json::from_slice(&prior).unwrap();
        let request = group(json!([ids[2], ids[0]]));
        let result = editor(&mut d, request);
        assert!(result.ok && result.events.len() == 1, "{result:?}");
        let grouped = saved(&d);
        let file: Value = serde_json::from_slice(&grouped).unwrap();
        let s = &file["scene"];
        let parent = &s["groups"][0];
        let kept = &s["groups"][1];
        let post = &parent["children"][0];
        assert_eq!(post["uid"], ids[0]);
        assert_eq!(post["material"]["mat"], "Zinc");
        assert_eq!(post["layer"], "Posts");
        if shared {
            assert_eq!(post["proto"], parent["children"][1]["proto"]);
        }
        for (i, row) in [post, kept].into_iter().enumerate() {
            assert_eq!(
                s["protos"][row["proto"].as_u64().unwrap() as usize],
                original["scene"]["protos"][i]
            );
            let path = if i == 0 {
                json!([parent["uid"], ids[0]])
            } else {
                json!([ids[1]])
            };
            for end in ["a", "b"] {
                let anchor = &s["dimensions"][i]["anchors"][end];
                assert_eq!(anchor["path"], path);
                assert_eq!(anchor["proto"], row["proto"]);
                assert_eq!(
                    anchor["edge"],
                    original["scene"]["dimensions"][i]["anchors"][end]["edge"]
                );
            }
        }
        ok(&mut d, "undo", json!([]));
        assert_eq!(saved(&d), prior);
        ok(&mut d, "redo", json!([]));
        assert_eq!(saved(&d), grouped);
        let mut opened = Document::from_fm(&grouped).unwrap();
        let result = editor(&mut opened, ungroup(&parent["uid"]));
        assert!(result.ok && result.events.len() == 1, "{result:?}");
        let lifted = saved(&opened);
        let file: Value = serde_json::from_slice(&lifted).unwrap();
        let s = &file["scene"];
        for (i, j) in [(0usize, 0usize), (1, 2)] {
            let row = &s["groups"][j];
            assert_eq!(row["uid"], ids[i]);
            assert_eq!(
                s["protos"][row["proto"].as_u64().unwrap() as usize],
                original["scene"]["protos"][i]
            );
            assert_eq!(s["dimensions"][i]["anchors"]["a"]["path"], json!([ids[i]]));
        }
        ok(&mut opened, "undo", json!([]));
        assert_eq!(saved(&opened), grouped);
        ok(&mut opened, "redo", json!([]));
        assert_eq!(saved(&opened), lifted);
    }
}

#[test]
fn no_shift_of_native_rim_ids_or_implicit_detachment_from_an_instance() {
    let mut doc = Document::default();
    let reply = ok(
        &mut doc,
        "apply",
        json!([
            {"op":"box","size":[200,20,50]},
            {"op":"cylinder","radius":200,"height":2000,"segments":48},
            {"op":"box","size":[300,20,50]},
            {"op":"box","size":[300,20,60]}
        ]),
    );
    let ids = &reply["events"][0]["changes"]["created"];
    let before = saved(&doc);
    reject(
        &mut doc,
        "apply",
        group(json!([ids[0], ids[2]])),
        "protected_curve",
    );
    reject(&mut doc, "apply", group(json!([ids[1]])), "protected_curve");
    let pair = ok(&mut doc, "apply", group(json!([ids[2], ids[3]])));
    let root = &pair["results"][0]["parent"]["after"];
    let mut doc = Document::from_fm(&saved(&doc)).unwrap();
    ok(&mut doc, "apply", ungroup(root));
    assert_eq!(saved(&doc), before);
}

#[test]
fn merged_panel_keeps_detached_wire_and_rejects_unrepresented_group_images() {
    let mut doc = Document::default();
    let created = ok(
        &mut doc,
        "apply",
        json!([
            {"op":"define_material","name":"Ink","rgb":[64,78,91]},
            {"op":"build_mesh","mesh":{
                "points":[[0,0,0],[1000,0,0],[1000,1000,0],[0,1000,0],[2000,0,0],[3000,0,0]],
                "edges":[[0,1],[1,2],[2,3],[3,0],[0,2],[4,5]],
                "faces":[[[0,1,2]],[[0,2,3]]]},
                "attributes":{"edges":[{"edge":5,"material":"Ink"}]}}
        ]),
    );
    let ids = &created["events"][0]["changes"]["created"];
    let before = saved(&doc);
    let read = ok(
        &mut doc,
        "query",
        json!([{"op":"read_meshes","targets":[{"id":ids[0]}]}]),
    );
    ok(
        &mut doc,
        "apply",
        json!([{"op":"edit_topology","target":{"id":ids[0]},
                "expected":read["results"][0]["instances"][0]["handle"],
                "edit":{"kind":"merge_faces","edge":4}}]),
    );
    let merged = saved(&doc);
    ok(&mut doc, "undo", json!([]));
    assert_eq!(saved(&doc), before);
    ok(&mut doc, "redo", json!([]));
    assert_eq!(saved(&doc), merged);
    let joined = ok(&mut doc, "apply", group(ids.clone()));
    let parent = &joined["results"][0]["parent"]["after"];
    let grouped = String::from_utf8(saved(&doc)).unwrap();
    // Change only the target record, keeping the valid native byte order.
    for uid in [parent, &ids[0]] {
        let needle = format!(r#""uid":{uid}"#);
        let with_image = grouped.replacen(
            &needle,
            &format!(r#"{needle},"images":[{{"path":"textures/ref.png"}}]"#),
            1,
        );
        assert_ne!(with_image, grouped);
        let refused = Document::from_fm(with_image.as_bytes()).err().unwrap();
        assert_eq!(refused.code, "unsupported_document");
    }
    let mut reopened = Document::from_fm(grouped.as_bytes()).unwrap();
    ok(&mut reopened, "apply", ungroup(parent));
    assert_eq!(saved(&reopened), merged);
    let mut cache = Default::default();
    let drawing = reopened.drawing(&mut cache).unwrap();
    let def = &drawing.definitions[0];
    assert_eq!((def.face_count(), def.edges().len()), (1, 5));
    let edge = &def.attributes.unwrap().edges[0];
    assert_eq!(edge.material.as_deref(), Some("Ink"));
    assert_eq!(
        def.edges()[edge.edge].map(|i| def.points()[i]),
        [[2., 0., 0.], [3., 0., 0.]]
    );
}

#[test]
fn painted_split_face_and_free_edge_keep_attributes_and_blocked_layers() {
    let mut doc = Document::default();
    let reply = ok(
        &mut doc,
        "apply",
        json!([
            {"op":"define_material","name":"A","rgb":[255,0,0]},
            {"op":"define_material","name":"B","rgb":[0,0,255]},
            {"op":"define_layer","name":"饰面"},
            {"op":"build_mesh","mesh":{"points":[[0,0,0],[1000,0,0],[1000,1000,0],[0,1000,0],[0,1300,0]],
            "edges":[[0,1],[1,2],[2,3],[3,0],[0,2],[3,4]],"faces":[[[0,1,2]],[[0,2,3]]]},
            "attributes":{"edges":[{"edge":1,"layer":"饰面"},{"edge":4,"layer":"饰面","material":"B"},{"edge":5,"material":"A"}],
            "faces":[{"face":0,"material":"A","layer":"饰面","back_material":"B","hidden":true},
            {"face":1,"material":"B","double_sided":true}]}},
            {"op":"box","size":[1,1,1]}
        ]),
    );
    let ids = &reply["events"][0]["changes"]["created"];
    let before = saved(&doc);
    let group = group(ids.clone());
    let lock = json!([{"op":"set_layer_state","name":"饰面","locked":true}]);
    ok(&mut doc, "apply", lock.clone());
    reject(&mut doc, "apply", group.clone(), "layer");
    ok(&mut doc, "undo", json!([]));
    let done = ok(&mut doc, "apply", group);
    let root = &done["results"][0]["parent"]["after"];
    let mut doc = Document::from_fm(&saved(&doc)).unwrap();
    ok(&mut doc, "apply", lock);
    reject(&mut doc, "apply", ungroup(root), "layer");
    ok(&mut doc, "undo", json!([]));
    ok(&mut doc, "apply", ungroup(root));
    assert_eq!(saved(&doc), before);
}

#[test]
fn flattening_must_not_permanently_round_two_distinct_child_origins_together() {
    let mut doc = Document::default();
    let made = ok(
        &mut doc,
        "apply",
        json!([
            {"op":"box","size":[1000,1000,1000],"origin":[5,0,0]},
            {"op":"box","size":[1000,1000,1000],"origin":[6,0,0]}
        ]),
    );
    let joined = ok(
        &mut doc,
        "apply",
        group(made["events"][0]["changes"]["created"].clone()),
    );
    let root = &joined["results"][0]["parent"]["after"];
    let t = json!({"id":root});
    ok(
        &mut doc,
        "apply",
        json!([
            {"op":"translate","target":t,"delta":[65536000,0,0]}
        ]),
    );
    let snapshot = saved(&doc);
    let mut doc = Document::from_fm(&snapshot).unwrap();
    for action in ["preview", "validate", "apply"] {
        reject(&mut doc, action, ungroup(root), "precision");
    }
    ok(
        &mut doc,
        "apply",
        json!([{"op":"translate","target":t,"delta":[-65536000,0,0]}]),
    );
    ok(&mut doc, "apply", ungroup(root));
    let rows = items(&mut doc);
    assert_ne!(rows[0]["translation"][0], rows[1]["translation"][0]);
}

#[test]
fn dissolve_inherits_group_paint_only_when_the_member_has_none() {
    let mut doc = Document::default();
    let original = ok(
        &mut doc,
        "apply",
        json!([
            {"op":"define_material","name":"G","rgb":[216,111,93]},
            {"op":"define_material","name":"B","rgb":[15,69,143]},
            {"op":"box","as":"one","size":[10,20,30]},
            {"op":"box","as":"two","size":[10,20,30]},
            {"op":"box","as":"three","size":[10,20,30]},
            {"op":"paint","target":{"ref":"two"},"material":"G"},
            {"op":"paint","target":{"ref":"three"},"material":"B"},
            {"op":"define_layer","name":"外层"},
            {"op":"activate_layer","name":"外层"}
        ]),
    );
    let joined = ok(
        &mut doc,
        "apply",
        group(original["events"][0]["changes"]["created"].clone()),
    );
    let root = &joined["results"][0]["parent"]["after"];
    assert_eq!(items(&mut doc)[0]["layer"], "外层");
    ok(
        &mut doc,
        "apply",
        json!([{"op":"paint","target":{"id":root},"material":"G"}]),
    );
    let grouped = saved(&doc);
    let mut reopened = Document::from_fm(&grouped).unwrap();
    let changed = ok(&mut reopened, "apply", ungroup(root));
    let topics = changed["events"][0]["changes"]["topics"]
        .as_array()
        .unwrap();
    assert!(topics.contains(&json!("materials")) && topics.contains(&json!("layers")));
    let flat = saved(&reopened);
    let rows = items(&mut reopened);
    let rows = rows.as_array().unwrap();
    assert_eq!(
        rows.iter()
            .map(|row| row["material"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["G", "G", "B"]
    );
    assert!(rows.iter().all(|r| r["layer"].is_null()));
    ok(&mut reopened, "undo", json!([]));
    assert_eq!(saved(&reopened), grouped);
    ok(&mut reopened, "redo", json!([]));
    assert_eq!(saved(&reopened), flat);
}

#[test]
fn moving_a_cylinder_to_the_same_definition_ordinal_is_safe_but_lifting_it_is_not() {
    let mut doc = Document::default();
    let reply = ok(
        &mut doc,
        "apply",
        json!([
            {"op":"box","size":[200,20,50]},
            {"op":"box","size":[250,20,80]},
            {"op":"cylinder","radius":200,"height":2000,"segments":48}
        ]),
    );
    let ids = &reply["events"][0]["changes"]["created"];
    let before = saved(&doc);
    let done = ok(&mut doc, "apply", group(json!([ids[2], ids[0]])));
    let root = &done["results"][0]["parent"]["after"];
    let after = saved(&doc);
    let proto = |bytes: &[u8]| {
        serde_json::from_slice::<Value>(bytes).unwrap()["scene"]["protos"][2].clone()
    };
    assert_eq!(proto(&before), proto(&after));
    reject(&mut doc, "apply", ungroup(root), "protected_curve");
    let mut open = Document::from_fm(&after).unwrap();
    reject(&mut open, "preview", ungroup(root), "protected_curve");
    ok(&mut doc, "undo", json!([]));
    assert_eq!(saved(&doc), before);
}

#[test]
fn replace_first_component_transfers_both_families_and_preserves_placements() {
    let mut d = Document::default();
    ok(
        &mut d,
        "apply",
        json!([
            {"op":"define_material","name":"Oak","rgb":[150,120,90]},
            {"op":"define_layer","name":"Door"},
            {"op":"activate_layer","name":"Door"},
            {"op":"rectangle","size":[900,1000],"origin":[250,500,0],"name":"Old","as":"a"},
            {"op":"make_component","target":{"ref":"a"}},
            {"op":"paint","target":{"ref":"a"},"material":"Oak"},
            {"op":"activate_layer","name":"Layer 0"},
            {"op":"instance","target":{"ref":"a"},"origin":[2000,0,0],"as":"b"},
            {"op":"add_dimension","target":{"ref":"b"},"binding":{"kind":"span","axis":"x"},"offset":[0,250,0]},
            {"op":"rectangle","size":[700,1100],"origin":[4000,0,0],"name":"New","as":"c"},
            {"op":"make_component","target":{"ref":"c"}},
            {"op":"instance","target":{"ref":"a"},"origin":[6000,0,0]},
            {"op":"instance","target":{"ref":"c"},"origin":[8000,0,0]},
            {"op":"instance","target":{"ref":"a"},"origin":[10000,0,0]}
        ]),
    );
    let original = items(&mut d);
    let ids: Vec<_> = original
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_str().unwrap().to_string())
        .collect();
    let input = json!({"version":1,"unit":"mm","action":"apply","base":d.status().revision,"steps":group(json!([ids[3],ids[4]]))});
    let grouped = d.execute_gesture(serde_json::from_value(input).unwrap());
    assert!(grouped.ok, "{grouped:?}");
    let before = saved(&d);
    let dimensions = lines(&mut d);
    let base = d.status().revision;
    for list in [
        vec![ids[0].clone(), ids[1].clone()],
        vec![ids[2].clone()],
        vec![ids[5].clone(); 2],
    ] {
        let r = d.replace_components(&base, &list, &ids[2]);
        assert!(
            !r.ok && r.events.is_empty() && r.results.is_empty(),
            "{r:?}"
        );
        assert_eq!(saved(&d), before);
    }
    let targets = [ids[5].clone(), ids[0].clone()];
    let r = d.replace_components(&base, &targets, &ids[2]);
    assert!(r.ok && r.events.len() == 1, "{r:?}");
    let after = saved(&d);
    assert!(!d.replace_components(&base, &targets, &ids[2]).ok);
    let mut reopened = Document::from_fm(&after).unwrap();
    for doc in [&mut d, &mut reopened] {
        let rows = items(doc);
        for field in ["id", "translation", "material", "layer"] {
            assert_eq!(rows[0][field], original[0][field], "{rows}");
        }
        assert_eq!(rows[0]["name"], "New");
        assert_eq!(lines(doc), dimensions);
        let root = rows[3]["id"].as_str().unwrap();
        for (index, count) in [(3, 2), (4, 4)] {
            doc.capture_family_geometry(
                &doc.status().revision,
                &[root.to_owned(), ids[index].clone()],
                count,
                &[formo_api::Element {
                    kind: formo_api::ElementKind::Face,
                    index: 0,
                }],
            )
            .unwrap();
        }
    }
    ok(&mut d, "undo", json!([]));
    assert_eq!(saved(&d), before);
    ok(&mut d, "redo", json!([]));
    assert_eq!(saved(&d), after);
}

#[test]
fn replace_last_instance_keeps_a_definition_without_an_occurrence() {
    let mut d = Document::default();
    ok(
        &mut d,
        "apply",
        json!([
           {"op":"define_material","name":"Oak","rgb":[150,120,90]},
           {"op":"define_layer","name":"Panels"},
           {"op":"rectangle","name":"Frame","as":"a","size":[900,800],"origin":[2000,3000,1000]},
           {"op":"edit_topology","target":{"ref":"a"},"edit":{"kind":"set_attributes","attributes":{"faces":[{"face":0,"back_material":"Oak","layer":"Panels"}]}}},
           {"op":"make_component","target":{"ref":"a"}},
           {"op":"rectangle","name":"Door","as":"b","size":[1200,2400]},
           {"op":"make_component","target":{"ref":"b"}}
        ]),
    );
    let orig = items(&mut d);
    let target = orig[0]["id"].as_str().unwrap().to_string();
    let source = orig[1]["id"].as_str().unwrap();
    let before = saved(&d);
    let clip = d
        .capture_geometry(&d.status().revision, &[], vec![(target.clone(), vec![])])
        .unwrap();
    let r = d.replace_components(&d.status().revision, &[target.clone()], source);
    assert!(r.ok && r.events.len() == 1, "{r:?}");
    let kept = saved(&d);
    let stale = d.paste_geometry(&d.status().revision, &[], &clip, [10., 0., 0.]);
    assert!(!stale.ok && stale.events.is_empty(), "{stale:?}");
    assert_eq!(stale.error.unwrap().code, "conflict");
    assert_eq!(saved(&d), kept);
    let file: Value = serde_json::from_slice(&kept).unwrap();
    assert_eq!(file["igz_format"], 31);
    assert_eq!(file["scene"]["groups"].as_array().unwrap().len(), 2);
    let template = &file["scene"]["kept_components"][0];
    assert_eq!(template["name"], "Frame");
    assert_ne!(template["uid"], target);
    assert_eq!(items(&mut d)[0]["name"], "Door");
    for invalid in [
        ("proto", json!(0)),
        ("uid", json!(target)),
        ("hidden", json!(true)),
        ("layer", json!("Panels")),
    ] {
        let mut broken = file.clone();
        broken["scene"]["kept_components"][0][invalid.0] = invalid.1;
        assert!(Document::from_fm(&serde_json::to_vec(&broken).unwrap()).is_err());
    }
    ok(&mut d, "undo", json!([]));
    assert_eq!(saved(&d), before);
    ok(&mut d, "redo", json!([]));
    assert_eq!(saved(&d), kept);
    let mut reopened = Document::from_fm(&kept).unwrap();
    let key = template["uid"].as_str().unwrap();
    assert!(reopened
        .library_thumbnail(key)
        .unwrap()
        .starts_with("iVBOR"));
    ok(
        &mut reopened,
        "apply",
        json!([{"op":"rename_layer","name":"Panels","new_name":"Steel"}]),
    );
    let renamed = saved(&reopened);
    assert!(String::from_utf8_lossy(&renamed).contains("Steel"));
    assert!(!String::from_utf8_lossy(&renamed).contains("Panels"));
    ok(
        &mut reopened,
        "apply",
        json!([{"op":"set_layer_state","name":"Steel","visible":false}]),
    );
    assert!(reopened.library_preview(key).is_err());
    assert!(reopened.library_thumbnail(key).is_err());
    assert!(
        !reopened
            .place_library_component(&reopened.status().revision, key, [5., 2., 1.])
            .ok
    );
    ok(&mut reopened, "undo", json!([]));
    ok(&mut reopened, "undo", json!([]));
    assert_eq!(saved(&reopened), kept);
    let r = reopened.replace_components(
        &reopened.status().revision,
        &[target.clone(), source.to_owned()],
        key,
    );
    assert!(r.ok && r.events.len() == 1, "{r:?}");
    let swap = saved(&reopened);
    let sw: Value = serde_json::from_slice(&swap).unwrap();
    assert_eq!(sw["scene"]["kept_components"][0]["name"], "Door");
    assert_eq!(sw["scene"]["groups"][0]["name"], "Frame");
    ok(&mut reopened, "undo", json!([]));
    assert_eq!(saved(&reopened), kept);
    ok(&mut reopened, "redo", json!([]));
    assert_eq!(saved(&reopened), swap);
    ok(&mut reopened, "undo", json!([]));
    let r = reopened.place_library_component(&reopened.status().revision, key, [5., 2., 1.]);
    assert!(
        r.ok && r.events.len() == 1 && r.events[0].changes.created.len() == 1,
        "{r:?}"
    );
    let restored = saved(&reopened);
    let new: Value = serde_json::from_slice(&restored).unwrap();
    assert_ne!(new["igz_format"], 31);
    assert_eq!(new["scene"]["groups"][2]["name"], "Frame");
    assert_eq!(new["scene"]["protos"][1], file["scene"]["protos"][1]);
    assert!(
        !reopened
            .place_library_component(&reopened.status().revision, key, [0.; 3])
            .ok
    );
    ok(&mut reopened, "undo", json!([]));
    assert_eq!(saved(&reopened), kept);
    ok(&mut reopened, "redo", json!([]));
    assert_eq!(saved(&reopened), restored);
}

#[test]
fn replace_two_curved_components_and_reinsert_preserves_the_exact_rims() {
    let mut d = Document::default();
    ok(
        &mut d,
        "apply",
        json!([
           {"op":"cylinder","as":"a","radius":200,"height":800,"segments":24},
           {"op":"make_component","target":{"ref":"a"}},
           {"op":"cylinder","as":"b","radius":320,"height":1400,"segments":32,"origin":[2000,0,0]},
           {"op":"make_component","target":{"ref":"b"}}
        ]),
    );
    let list = items(&mut d);
    let a = list[0]["id"].as_str().unwrap().to_owned();
    let b = list[1]["id"].as_str().unwrap();
    let before = saved(&d);
    let protos =
        |bytes: &[u8]| serde_json::from_slice::<Value>(bytes).unwrap()["scene"]["protos"].clone();
    let first = protos(&before);
    let r = d.replace_components(&d.status().revision, &[a], b);
    assert!(r.ok, "{r:?}");
    let kept = saved(&d);
    assert_eq!(protos(&kept), json!([first[1], first[0]]));
    ok(&mut d, "undo", json!([]));
    assert_eq!(saved(&d), before);
    ok(&mut d, "redo", json!([]));
    assert_eq!(saved(&d), kept);
    let mut d = Document::from_fm(&kept).unwrap();
    ok(
        &mut d,
        "apply",
        json!([{"op":"cylinder","radius":80,"height":280,"segments":16,"origin":[4000,0,0]}]),
    );
    let added = saved(&d);
    let p = protos(&added);
    assert_eq!(p[0], first[1]);
    assert_eq!(p[2], first[0]);
    let key = d.kept_components().next().unwrap().0.to_string();
    let r = d.place_library_component(&d.status().revision, &key, [6., 0., 0.]);
    assert!(r.ok, "{r:?}");
    assert_eq!(protos(&saved(&d)), p);
    ok(&mut d, "undo", json!([]));
    assert_eq!(saved(&d), added);
}

fn bind_new_component(d: &mut Document, key: &'static str) -> String {
    let made = ok(
        d,
        "apply",
        json!([
            {"op":"rectangle","name":"Panel","size":[800,600],"as":"panel"},
            {"op":"make_component","target":{"ref":"panel"}}
        ]),
    );
    let id = made["events"][0]["changes"]["created"][0].as_str().unwrap();
    let bytes = saved(d);
    let status = d.status();
    assert!(d.bind_starter(key, id));
    assert_eq!(d.status(), status);
    assert_eq!(d.export_fm(), bytes);
    assert_eq!(d.starter_owner(key), Some(id));
    assert!(Document::from_fm(&bytes)
        .unwrap()
        .starter_owner(key)
        .is_none());
    assert!(!d.bind_starter(key, id));
    id.to_owned()
}

#[test]
fn starter_binding_follows_make_unique_without_crossing_the_new_family() {
    let mut d = Document::default();
    d.set_undo_limit(0);
    let first = bind_new_component(&mut d, "panel");
    ok(&mut d, "undo", json!([]));
    assert!(d.starter_owner("panel").is_none());
    ok(&mut d, "redo", json!([]));
    assert_eq!(d.starter_owner("panel"), Some(first.as_str()));
    let placed = d.place_starter_instance(&d.status().revision, &first, [2., 0., 0.]);
    assert!(placed.ok);
    let second = placed.events[0].changes.created[0].clone();
    assert!(!d.bind_starter("other", &second));
    let before = saved(&d);
    let unique = json!([{"op":"make_unique","target":{"id":first}}]);
    let preview = execute(&mut d, Access::OWNER, "preview", unique.clone());
    assert!(preview.ok && preview.events.is_empty(), "{preview:?}");
    assert_eq!(d.starter_owner("panel"), Some(first.as_str()));
    assert_eq!(saved(&d), before);
    ok(&mut d, "apply", unique);
    assert!(d.is_root_definition(&first));
    assert_eq!(d.starter_owner("panel"), Some(second.as_str()));
    let after = saved(&d);
    ok(&mut d, "undo", json!([]));
    assert_eq!(d.starter_owner("panel"), Some(first.as_str()));
    assert_eq!(saved(&d), before);
    ok(&mut d, "redo", json!([]));
    assert_eq!(d.starter_owner("panel"), Some(second.as_str()));
    assert_eq!(saved(&d), after);
    let repeated = d.place_starter_instance(&d.status().revision, &second, [4., 0., 0.]);
    assert!(repeated.ok && repeated.events.len() == 1);
    let fm: Value = serde_json::from_slice(&saved(&d)).unwrap();
    let rows = &fm["scene"]["groups"];
    assert_ne!(rows[0]["proto"], rows[2]["proto"]);
    assert_eq!(rows[1]["proto"], rows[2]["proto"]);
}

#[test]
fn starter_binding_tracks_surviving_roots_and_undo_of_fresh_insertion() {
    let mut d = Document::default();
    let first = bind_new_component(&mut d, "panel");
    let placed = d.place_starter_instance(&d.status().revision, &first, [2., 0., 0.]);
    let peer = placed.events[0].changes.created[0].clone();
    let original = saved(&d);
    let wrap = |d: &mut Document, ids: Value| {
        let input = json!({"version":1, "unit":"mm", "action":"apply",
            "base":d.status().revision, "steps":group(ids)});
        let reply = d.execute_gesture(serde_json::from_value(input).unwrap());
        assert!(reply.ok && reply.events.len() == 1, "{reply:?}");
    };
    wrap(&mut d, json!([first]));
    assert_eq!(d.starter_owner("panel"), Some(peer.as_str()));
    let one_wrapped = saved(&d);
    ok(&mut d, "undo", json!([]));
    assert_eq!(d.starter_owner("panel"), Some(first.as_str()));
    assert_eq!(saved(&d), original);
    ok(&mut d, "redo", json!([]));
    assert_eq!(d.starter_owner("panel"), Some(peer.as_str()));
    assert_eq!(saved(&d), one_wrapped);
    ok(&mut d, "undo", json!([]));
    wrap(&mut d, json!([first, peer]));
    let anchor = d.starter_owner("panel").unwrap().to_owned();
    assert_eq!(anchor, first);
    let nested = saved(&d);
    let reply = d.place_starter_instance(&d.status().revision, &anchor, [5., 0., 0.]);
    assert!(reply.ok && reply.events.len() == 1, "{reply:?}");
    let fresh = reply.events[0].changes.created[0].clone();
    assert_eq!(d.starter_owner("panel"), Some(fresh.as_str()));
    ok(&mut d, "undo", json!([]));
    assert_eq!(d.starter_owner("panel"), Some(anchor.as_str()));
    assert_eq!(saved(&d), nested);
    ok(&mut d, "undo", json!([]));
    assert_eq!(d.starter_owner("panel"), Some(first.as_str()));
    assert_eq!(saved(&d), original);
    ok(&mut d, "redo", json!([]));
    ok(&mut d, "redo", json!([]));
    assert_eq!(d.starter_owner("panel"), Some(fresh.as_str()));
}

#[test]
fn starter_binding_distinguishes_identical_definitions_when_an_id_is_reused() {
    let mut d = Document::default();
    let a = bind_new_component(&mut d, "a");
    let b = bind_new_component(&mut d, "b");
    let placed = d.place_starter_instance(&d.status().revision, &a, [2., 0., 0.]);
    let peer = placed.events[0].changes.created[0].clone();
    let before = saved(&d);
    let reply = d.replace_components(&d.status().revision, std::slice::from_ref(&a), &b);
    assert!(reply.ok && reply.events.len() == 1, "{reply:?}");
    assert_eq!(d.starter_owner("a"), Some(peer.as_str()));
    assert_eq!(d.starter_owner("b"), Some(a.as_str()));
    let switched = saved(&d);
    ok(&mut d, "undo", json!([]));
    assert_eq!(d.starter_owner("a"), Some(a.as_str()));
    assert_eq!(d.starter_owner("b"), Some(b.as_str()));
    assert_eq!(saved(&d), before);
    ok(&mut d, "redo", json!([]));
    assert_eq!(d.starter_owner("a"), Some(peer.as_str()));
    assert_eq!(d.starter_owner("b"), Some(a.as_str()));
    assert_eq!(saved(&d), switched);
    let reply = d.replace_components(&d.status().revision, &[peer], &a);
    assert!(reply.ok, "{reply:?}");
    assert!(d.starter_owner("a").is_none());
    assert_eq!(d.starter_owner("b"), Some(a.as_str()));
}

#[test]
fn starter_repeat_resets_the_occurrence_but_keeps_the_shared_definition() {
    let mut d = Document::default();
    ok(&mut d, "apply", json!([
        {"op":"define_material","name":"Blue","rgb":[20,40,160]},
        {"op":"define_layer","name":"Site"},
        {"op":"box","as":"part","size":[1200,300,500]},
        {"op":"make_component","target":{"ref":"part"}},
        {"op":"instance","target":{"ref":"part"},"origin":[3000,0,0]}
    ]));
    let ids = items(&mut d);
    let owner = ids[0]["id"].as_str().unwrap();
    let peer = ids[1]["id"].as_str().unwrap();
    let original = d.starter_instance_preview(owner).unwrap();
    let old = d.status().revision;
    ok(&mut d, "apply", json!([
        {"op":"scale_exact","target":{"id":owner},"factors":[2,3,1]}
    ]));
    ok(&mut d, "apply", json!([
        {"op":"rotate","target":{"id":owner},"axis":"z","degrees":90,"pivot":[0,0,0]},
        {"op":"paint","target":{"id":owner},"material":"Blue"},
        {"op":"activate_layer","name":"Site"}
    ]));
    let before = saved(&d);
    let base = d.status().revision;
    assert_eq!(d.starter_instance_preview(owner).unwrap(), original);
    assert!(d.starter_instance_preview(peer).is_err());
    for (rev, id) in [(&old, owner), (&base, peer)] {
        let refused = d.place_starter_instance(rev, id, [0.; 3]);
        assert!(!refused.ok && refused.events.is_empty());
        assert_eq!(d.status().revision, base);
        assert_eq!(d.export_fm(), before);
    }
    let reply = d.place_starter_instance(&base, owner, [6., 0., 0.]);
    assert!(reply.ok && reply.events.len() == 1, "{reply:?}");
    let after = saved(&d);
    let file: Value = serde_json::from_slice(&after).unwrap();
    let rows = &file["scene"]["groups"];
    assert_eq!(rows[2]["proto"], rows[0]["proto"]);
    assert_eq!(rows[2]["layer"], "Site");
    assert_eq!(rows[0]["material"]["mat"], "Blue");
    assert_eq!(rows[0]["instance_scale"], json!([2.0, 3.0, 1.0]));
    assert_eq!(rows[2]["xform"].as_array().unwrap()[..12], rows[1]["xform"].as_array().unwrap()[..12]);
    assert_eq!(rows[2]["xform"][12], 6.);
    assert!(rows[2]["instance_scale"].is_null() && rows[2]["material"].is_null());
    ok(&mut d, "undo", json!([]));
    assert_eq!(saved(&d), before);
    ok(&mut d, "redo", json!([]));
    assert_eq!(saved(&d), after);
    ok(&mut d, "apply", json!([
        {"op":"edit_objects","targets":[{"id":owner}],"edit":{"op":"set_locked","locked":true}}
    ]));
    let locked = saved(&d);
    assert!(d.starter_instance_preview(owner).is_err());
    let refused = d.place_starter_instance(&d.status().revision, owner, [0.; 3]);
    assert!(!refused.ok && refused.events.is_empty());
    assert_eq!(d.export_fm(), locked);
}

#[test]
fn replace_components_rechecks_links_scale_and_identical_keys_before_commit() {
    let mut d = Document::default();
    ok(
        &mut d,
        "apply",
        json!([
           {"op":"rectangle","as":"a","name":"Panel","size":[900,800]},
           {"op":"make_component","target":{"ref":"a"}},
           {"op":"instance","target":{"ref":"a"},"origin":[3000,0,0]},
           {"op":"rectangle","as":"b","name":"Panel","size":[900,800],"origin":[5000,0,0]},
           {"op":"make_component","target":{"ref":"b"}}
        ]),
    );
    let rows = items(&mut d);
    let a = rows[0]["id"].as_str().unwrap().to_string();
    let b = rows[2]["id"].as_str().unwrap();
    ok(
        &mut d,
        "apply",
        json!([{"op":"scale_exact","target":{"id":a},"factors":[2,3,1]}]),
    );
    let before = saved(&d);
    let clip = d
        .capture_geometry(&d.status().revision, &[], vec![(a.clone(), vec![])])
        .unwrap();
    for (change, code) in [
        (
            json!({"op":"set_document_data","plugin":"org.panel","value":{"cost":12},"schema":{"from":null,"to":{"version":1,"objects":[{"id":a}]}}}),
            "object_in_use",
        ),
        (
            json!({"op":"set_document_data","plugin":"org.panel","value":{"cost":12}}),
            "protected_record",
        ),
        (
            json!({"op":"edit_objects","targets":[{"id":rows[1]["id"]}],"edit":{"op":"set_locked","locked":true}}),
            "locked",
        ),
    ] {
        ok(&mut d, "apply", json!([change]));
        let guarded = saved(&d);
        let status = d.status();
        let r = d.replace_components(&status.revision, std::slice::from_ref(&a), b);
        assert!(r.events.is_empty() && !r.ok, "{r:?}");
        assert_eq!(r.error.unwrap().code, code);
        assert_eq!(d.status(), status);
        assert_eq!(saved(&d), guarded);
        ok(&mut d, "undo", json!([]));
        assert_eq!(saved(&d), before);
    }
    let r = d.replace_components(&d.status().revision, std::slice::from_ref(&a), b);
    assert!(r.ok && r.events.len() == 1, "{r:?}");
    let after = saved(&d);
    let file = |bytes: &[u8]| {
        serde_json::from_slice::<Value>(bytes).unwrap()["scene"]["groups"][0].clone()
    };
    let new = file(&after);
    assert_eq!(new["instance_scale"], json!([2.0, 3.0, 1.0]));
    assert_eq!(new["xform"], file(&before)["xform"]);
    let stale = d.paste_geometry(&d.status().revision, &[], &clip, [6., 0., 0.]);
    assert_eq!(stale.error.unwrap().code, "conflict");
    assert_eq!(saved(&d), after);
    ok(&mut d, "undo", json!([]));
    assert_eq!(saved(&d), before);
    let live = d.paste_geometry(&d.status().revision, &[], &clip, [6., 0., 0.]);
    assert!(live.ok, "{live:?}");
}

#[test]
fn replace_from_nested_only_or_place_first_root_keeps_definition() {
    let mut d = Document::default();
    let made = ok(
        &mut d,
        "apply",
        json!([
           {"op":"rectangle","as":"a","name":"Frame","size":[900,800]},
           {"op":"make_component","target":{"ref":"a"}},
           {"op":"rectangle","as":"b","name":"Door","size":[1200,2000],"origin":[2000,0,0]},
           {"op":"make_component","target":{"ref":"b"}}
        ]),
    );
    let ids = &made["events"][0]["changes"]["created"];
    let a = ids[0].as_str().unwrap().to_string();
    let b = ids[1].as_str().unwrap().to_string();
    let input = json!({"version":1,"unit":"mm","action":"apply","base":d.status().revision,"steps":group(json!([a]))});
    let wrapped = d.execute_gesture(serde_json::from_value(input).unwrap());
    assert!(wrapped.ok, "{wrapped:?}");
    let root = wrapped.events[0].changes.created[0].clone();
    let before = saved(&d);
    ok(
        &mut d,
        "apply",
        json!([{"op":"edit_objects","targets":[{"id":root}],"edit":{"op":"set_locked","locked":true}}]),
    );
    let locked = saved(&d);
    assert!(d.library_preview(&a).is_err());
    assert!(
        !d.place_library_component(&d.status().revision, &a, [5., 0., 0.])
            .ok
    );
    assert!(
        !d.replace_components(&d.status().revision, std::slice::from_ref(&b), &a)
            .ok
    );
    assert_eq!(saved(&d), locked);
    ok(&mut d, "undo", json!([]));
    for replace in [false, true] {
        assert!(d.library_preview(&a).is_ok());
        let r = if replace {
            d.replace_components(&d.status().revision, std::slice::from_ref(&b), &a)
        } else {
            d.place_library_component(&d.status().revision, &a, [5., 0., 0.])
        };
        assert!(r.ok && r.events.len() == 1, "{r:?}");
        let after = saved(&d);
        let reopened = Document::from_fm(&after).unwrap();
        for doc in [&d, &reopened] {
            assert_eq!(doc.kept_components().count(), usize::from(replace));
            doc.capture_family_geometry(
                &doc.status().revision,
                &[root.clone(), a.clone()],
                2,
                &[formo_api::Element {
                    kind: formo_api::ElementKind::Face,
                    index: 0,
                }],
            )
            .unwrap();
        }
        ok(&mut d, "undo", json!([]));
        assert_eq!(saved(&d), before);
        ok(&mut d, "redo", json!([]));
        assert_eq!(saved(&d), after);
        ok(&mut d, "undo", json!([]));
    }
}

fn family_group_handle(doc: &mut Document, target: Value) -> formo_api::MeshHandle {
    let read = ok(
        doc,
        "query",
        json!([{"op":"read_meshes","targets":[target]}]),
    );
    serde_json::from_value(read["results"][0]["instances"][0]["handle"].clone()).unwrap()
}

#[test]
fn family_group_preflight_binds_all_occurrences_and_preserves_history() {
    use formo_api::{Element, ElementKind};
    let mut d = Document::default();
    let made = ok(
        &mut d,
        "apply",
        json!([
            {"op":"rectangle","as":"a","size":[900,800]},
            {"op":"make_component","target":{"ref":"a"}},
            {"op":"instance","target":{"ref":"a"},"origin":[3000,0,0]}
        ]),
    );
    let ids = &made["events"][0]["changes"]["created"];
    let h = family_group_handle(&mut d, json!({"id":ids[1]}));
    let face = [Element {
        kind: ElementKind::Face,
        index: 0,
    }];
    let mut all = face.to_vec();
    all.extend((0..4).map(|index| Element {
        kind: ElementKind::Edge,
        index,
    }));
    let before = saved(&d);
    let status = d.status();
    let base = &status.revision;
    for selection in [face.as_slice(), all.as_slice()] {
        d.check_family_group(base, &h.path, 2, &h, selection)
            .unwrap();
    }
    let other = family_group_handle(&mut d, json!({"id":ids[0]}));
    assert!(d
        .check_family_group(base, &other.path, 2, &h, &face)
        .is_err());
    assert!(d.check_family_group(base, &h.path, 1, &h, &face).is_err());
    assert!(d
        .check_family_group(base, &h.path, 2, &h, &[face[0]; 2])
        .is_err());
    let mut stale = h.clone();
    stale.stamp.push('x');
    assert!(d
        .check_family_group(base, &h.path, 2, &stale, &face)
        .is_err());
    assert_eq!(d.status(), status);
    assert_eq!(saved(&d), before);

    for (change, code) in [
        (
            json!({"op":"edit_objects","targets":[{"id":ids[0]}],"edit":{"op":"set_locked","locked":true}}),
            "locked",
        ),
        (
            json!({"op":"add_dimension","target":{"id":ids[0]},"binding":{"kind":"span","axis":"x"},"offset":[0,200,0]}),
            "dimension_in_use",
        ),
        (
            json!({"op":"set_document_data","plugin":"org.panel","value":{"cost":12},"schema":{"to":{"version":1,"objects":[{"id":ids[0]}]}}}),
            "object_in_use",
        ),
        (
            json!({"op":"scale_exact","target":{"id":ids[0]},"factors":[2,3,1]}),
            "shared_geometry",
        ),
    ] {
        ok(&mut d, "apply", json!([change]));
        let guarded = saved(&d);
        let current = d.status();
        assert_eq!(
            d.check_family_group(base, &h.path, 2, &h, &face)
                .unwrap_err()
                .code,
            "conflict"
        );
        assert_eq!(
            d.check_family_group(&current.revision, &h.path, 2, &h, &face)
                .unwrap_err()
                .code,
            code
        );
        assert_eq!(d.status(), current);
        assert_eq!(saved(&d), guarded);
        ok(&mut d, "undo", json!([]));
        let undone = d.status();
        d.check_family_group(&undone.revision, &h.path, 2, &h, &face)
            .unwrap();
        assert_eq!(d.status(), undone);
        assert_eq!(saved(&d), before);
        ok(&mut d, "redo", json!([]));
        assert_eq!(saved(&d), guarded);
        ok(&mut d, "undo", json!([]));
    }
}

#[test]
fn family_group_preflight_checks_hidden_peer_parent_after_reopen() {
    use formo_api::{Element, ElementKind};
    let mut d = Document::default();
    ok(
        &mut d,
        "apply",
        json!([
            {"op":"rectangle","as":"a","size":[900,800]},
            {"op":"make_component","target":{"ref":"a"}},
            {"op":"place_assembly","name":"Room","children":[
                {"op":"instance","target":{"ref":"a"},"origin":[2000,0,0]},
                {"op":"instance","target":{"ref":"a"},"origin":[4000,0,0]}
            ]}
        ]),
    );
    let bytes = saved(&d);
    let model: Value = serde_json::from_slice(&bytes).unwrap();
    let rows = &model["scene"]["groups"];
    let root = &rows[1]["uid"];
    let first = json!({"id":rows[0]["uid"]});
    let nested = json!({"root_id":root,"path":[rows[1]["children"][1]["uid"]]});
    let mut d = Document::from_fm(&bytes).unwrap();
    let owner = family_group_handle(&mut d, first.clone());
    let child = family_group_handle(&mut d, nested.clone());
    let face = [Element {
        kind: ElementKind::Face,
        index: 0,
    }];
    let status = d.status();
    for h in [&owner, &child] {
        d.check_family_group(&status.revision, &h.path, 3, h, &face)
            .unwrap();
        assert!(d
            .check_family_group(&status.revision, &h.path, 2, h, &face)
            .is_err());
    }
    assert_eq!(d.status(), status);
    assert_eq!(saved(&d), bytes);
    ok(
        &mut d,
        "apply",
        json!([{"op":"edit_objects","targets":[{"id":root}],"edit":{"op":"set_hidden","hidden":true}}]),
    );
    let hidden = saved(&d);
    let status = d.status();
    assert_eq!(
        d.check_family_group(&status.revision, &owner.path, 3, &owner, &face)
            .unwrap_err()
            .code,
        "locked"
    );
    assert_eq!(d.status(), status);
    assert_eq!(saved(&d), hidden);
    ok(&mut d, "undo", json!([]));
    ok(
        &mut d,
        "apply",
        json!([{"op":"make_unique","target":first}]),
    );
    let embedded = saved(&d);
    let mut reopened = Document::from_fm(&embedded).unwrap();
    let h = family_group_handle(&mut reopened, nested);
    let status = reopened.status();
    reopened
        .check_family_group(&status.revision, &h.path, 2, &h, &face)
        .unwrap();
    assert_eq!(reopened.status(), status);
    assert_eq!(saved(&reopened), embedded);
}

#[test]
fn family_group_preflight_distinguishes_sibling_anchors_from_definition_anchors() {
    use formo_api::{Element, ElementKind};
    let mut d = Document::default();
    ok(
        &mut d,
        "apply",
        json!([
            {"op":"rectangle","as":"a","size":[900,800]},
            {"op":"make_component","target":{"ref":"a"}},
            {"op":"rectangle","as":"b","size":[900,800],"origin":[1500,0,0]},
            {"op":"make_component","target":{"ref":"b"}},
            {"op":"place_assembly","name":"Room","children":[
                {"op":"group","name":"Bay","children":[
                    {"op":"instance","target":{"ref":"a"},"origin":[3000,0,0]},
                    {"op":"instance","target":{"ref":"b"},"origin":[4500,0,0]}
                ]},
                {"op":"instance","target":{"ref":"a"},"origin":[6000,0,0]}
            ]}
        ]),
    );
    let scene: Value = serde_json::from_slice(&saved(&d)).unwrap();
    let rows = &scene["scene"]["groups"];
    let room = &rows[2];
    let bay = &room["children"][0];
    let root = json!({"id":rows[0]["uid"]});
    let member =
        |i: usize| json!({"root_id":room["uid"],"path":[bay["uid"],bay["children"][i]["uid"]]});
    let peer = json!({"root_id":room["uid"],"path":[room["children"][1]["uid"]]});
    let dimension = |target: Value| {
        json!({"op":"add_dimension","target":target,
        "binding":{"kind":"span","axis":"x"},"offset":[0,250,0]})
    };
    ok(&mut d, "apply", json!([dimension(member(1))]));
    let sibling = saved(&d);
    let mut d = Document::from_fm(&sibling).unwrap();
    let face = [Element {
        kind: ElementKind::Face,
        index: 0,
    }];
    let owner = family_group_handle(&mut d, root.clone());
    let picked = family_group_handle(&mut d, peer.clone());
    let check = |d: &Document, required: Option<&str>| {
        let status = d.status();
        let before = d.export_fm();
        for h in [&owner, &picked] {
            let result = d.check_family_group(&status.revision, &h.path, 3, h, &face);
            assert_eq!(
                result.as_ref().err().map(|e| e.code.as_str()),
                required,
                "{result:?}"
            );
        }
        assert_eq!(d.status(), status);
        assert_eq!(d.export_fm(), before);
    };
    check(&d, None);
    for (change, code) in [
        (dimension(member(0)), "dimension_in_use"),
        (dimension(peer.clone()), "dimension_in_use"),
        (dimension(root.clone()), "dimension_in_use"),
        (
            json!({"op":"set_document_data","plugin":"org.room","value":{"cost":8},
            "schema":{"to":{"version":1,"objects":[{"id":room["uid"]}]}}}),
            "object_in_use",
        ),
    ] {
        ok(&mut d, "apply", json!([change]));
        check(&d, Some(code));
        ok(&mut d, "undo", json!([]));
        assert_eq!(saved(&d), sibling);
        check(&d, None);
        ok(&mut d, "redo", json!([]));
        check(&d, Some(code));
        ok(&mut d, "undo", json!([]));
    }
    // Once the remaining family is entirely nested, a dimension on a
    // same-shaped sibling is still unrelated. The other nested peer is not.
    ok(&mut d, "apply", json!([{"op":"make_unique","target":root}]));
    let bytes = saved(&d);
    let mut d = Document::from_fm(&bytes).unwrap();
    let h = family_group_handle(&mut d, peer);
    d.check_family_group(&d.status().revision, &h.path, 2, &h, &face)
        .unwrap();
    ok(&mut d, "apply", json!([dimension(member(0))]));
    let status = d.status();
    assert_eq!(
        d.check_family_group(&status.revision, &h.path, 2, &h, &face)
            .unwrap_err()
            .code,
        "dimension_in_use"
    );
    assert_eq!(d.status(), status);
    ok(&mut d, "undo", json!([]));
    assert_eq!(saved(&d), bytes);
}

fn ungroup_gesture(d: &mut Document, steps: Value) -> formo_api::Reply {
    d.execute_gesture(
        serde_json::from_value(json!({
            "version":1,"unit":"mm","action":"apply","base":d.status().revision,"steps":steps
        }))
        .unwrap(),
    )
}

fn special_group(text: bool) -> Value {
    if text {
        json!({"op":"solid_text","settings":{"text":"I","font":"Sample","height":500,
            "thickness":50,"bold":false,"italic":false},
            "glyphs":[{"character":0,"contours":[[[0,0],[1,0],[1,4],[0,4]]]}]})
    } else {
        json!({"op":"terrain","edit":{"kind":"grid","start":[4000,3000,1000],
            "end":[0,0,6500],"cell":1000}})
    }
}

#[test]
fn ungroup_preserves_special_records_on_preview_undo_redo_and_reopen() {
    use formo_core::model::display::DrawingLimits;
    for text in [true, false] {
        let mut d = Document::default();
        let made = ungroup_gesture(&mut d, json!([special_group(text)]));
        assert!(made.ok, "{made:?}");
        let id = &made.events[0].changes.created[0];
        let explode = ungroup(&json!(id));
        let before = saved(&d);
        let check = |doc: &Document| {
            if text {
                assert_eq!(doc.text_settings(id).unwrap().thickness, 0.05);
            } else {
                let fm: Value = serde_json::from_slice(&doc.export_fm()).unwrap();
                assert!(fm["scene"]["groups"][0]["terrain"].is_object());
            }
            assert_eq!(saved(doc), before);
        };
        let mut d = Document::from_fm(&before).unwrap();
        d.bind_drawing(DrawingLimits {
            placements: 16,
            triangles: 4096,
            edges: 4096,
        })
        .unwrap();
        let status = d.status();
        for action in ["preview", "validate"] {
            let r = execute(&mut d, Access::OWNER, action, explode.clone());
            assert!(r.ok && r.events.is_empty(), "{r:?}");
            assert_eq!(d.status(), status);
            check(&d);
        }
        let applied = ungroup_gesture(&mut d, explode.clone());
        assert!(applied.ok && applied.events.len() == 1, "{applied:?}");
        let after = saved(&d);
        assert_ne!(after, before);
        for _ in 0..2 {
            ok(&mut d, "undo", json!([]));
            check(&d);
            ok(&mut d, "redo", json!([]));
            assert_eq!(saved(&d), after);
        }
        ok(&mut d, "undo", json!([]));
        let mut restored = Document::from_fm(&saved(&d)).unwrap();
        check(&restored);
        let mut edit = special_group(text);
        if text {
            edit["replace"] = json!(id);
            edit["settings"]["thickness"] = json!(70);
        } else {
            edit["edit"] = json!({"kind":"deform","target":id,"start":[2000,2000,1000],"radius":2000,"height":700});
        }
        let req=serde_json::from_value(json!({"version":1,"unit":"mm","action":"apply","base":restored.status().revision,"steps":[edit]})).unwrap();
        let edited = restored.execute_from(
            Access {
                remove: text,
                ..Access::OWNER
            },
            req,
            &Default::default(),
            &formo_api::EventSource {
                entry: formo_api::EventEntry::Workbench,
                ..Default::default()
            },
        );
        assert!(edited.ok && edited.events.len() == 1, "{edited:?}");
        assert_ne!(saved(&restored), before);
        ok(&mut restored, "undo", json!([]));
        check(&restored);
    }
}

#[test]
fn ungroup_conflict_restores_the_original_lettering_and_history() {
    let mut d = Document::default();
    let create = json!([special_group(true)]);
    let a = ungroup_gesture(&mut d, create.clone());
    let b = ungroup_gesture(&mut d, create);
    assert!(a.ok && b.ok, "{a:?} {b:?}");
    let root = |reply: &formo_api::Reply| reply.events[0].changes.created[0].clone();
    let first = root(&a);
    let other = root(&b);
    let grouped = saved(&d);
    let one = ungroup_gesture(&mut d, ungroup(&json!(first)));
    assert!(one.ok, "{one:?}");
    let before = saved(&d);
    let status = d.status();
    // The temporary lift must be rolled back when its faces exactly
    // overlap the already exploded copy.
    let denied = ungroup_gesture(&mut d, ungroup(&json!(other)));
    assert!(!denied.ok && denied.events.is_empty(), "{denied:?}");
    assert_eq!(d.status(), status);
    assert!(d.text_settings(&other).is_some());
    assert_eq!(saved(&d), before);
    ok(&mut d, "undo", json!([]));
    assert_eq!(saved(&d), grouped);
    ok(&mut d, "redo", json!([]));
    assert_eq!(saved(&d), before);
}

#[test]
fn regroup_selection_restores_native_element_rows_and_whole_peers_only() {
    for (nested, mixed) in [(false, false), (false, true), (true, true)] {
        let mut d = Document::default();
        let made = ok(
            &mut d,
            "apply",
            json!([
                {"op":"rectangle","size":[1000,1000]},
                {"op":"rectangle","origin":[3000,0,0],"size":[1000,1000],"as":"peer"},
                {"op":"make_component","target":{"ref":"peer"}}
            ]),
        );
        let ids = &made["events"][0]["changes"]["created"];
        let a = ids[0].as_str().unwrap();
        let peer = ids[1].as_str().unwrap();
        let mut path = Vec::<String>::new();
        if nested {
            let outer = ungroup_gesture(&mut d, group(ids.clone()));
            assert!(outer.ok, "{outer:?}");
            path.push(outer.events[0].changes.created[0].clone());
        }
        let target = if nested {
            json!({"root_id":path[0],"path":[a]})
        } else {
            json!({"id":a})
        };
        let h = family_group_handle(&mut d, target.clone());
        let elements = json!([{"kind":"face","index":0},{"kind":"edge","index":1}]);
        let selected = json!({"id":a,"expected":h,"elements":elements});
        let whole = if mixed { vec![peer.to_owned()] } else { vec![] };
        let request = if nested {
            json!([{"op":"group_members","path":path,"name":"Subset","selections":[selected,{"id":peer,"elements":[]}]}])
        } else {
            json!([
                {"op":"group_elements","name":"Subset","whole":whole,"selections":[selected]},
                {"op":"edit_topology","target":target,"expected":h,
                  "edit":{"kind":"erase_elements","elements":elements,"keep_shared":true}}
            ])
        };
        let before = saved(&d);
        let grouped = ungroup_gesture(&mut d, request);
        assert!(grouped.ok, "{grouped:?}");
        let event = &grouped.events[0];
        let wrapper = if nested {
            event
                .changes
                .reparented
                .as_ref()
                .unwrap()
                .after
                .clone()
                .unwrap()
        } else {
            event.changes.created[0].clone()
        };
        let rows = d.regroup_selection(event, &path).unwrap();
        assert_eq!(rows.whole, [wrapper.clone()]);
        assert!(rows.parts.is_empty());
        assert!(d.regroup_selection(event, &["wrong".into()]).is_none());
        let after = saved(&d);
        let undo = execute(&mut d, Access::OWNER, "undo", json!([]));
        assert!(d.regroup_selection(event, &path).is_none());
        let rows = d.regroup_selection(&undo.events[0], &path).unwrap();
        assert_eq!(rows.whole, whole);
        assert_eq!(rows.parts.len(), 1);
        assert_eq!(json!(rows.parts[a]), elements);
        assert_eq!(saved(&d), before);
        let redo = execute(&mut d, Access::OWNER, "redo", json!([]));
        let rows = d.regroup_selection(&redo.events[0], &path).unwrap();
        assert_eq!(rows.whole, [wrapper]);
        assert!(rows.parts.is_empty());
        assert_eq!(saved(&d), after);
        let mut stale = event.clone();
        stale.revision = redo.events[0].revision.clone();
        assert!(d.regroup_selection(&stale, &path).is_none());
        assert!(Document::from_fm(&after)
            .unwrap()
            .regroup_selection(&redo.events[0], &path)
            .is_none());
    }
}

#[test]
fn detach_corner_keeps_the_original_seam_and_all_unselected_edges() {
    for nested in [false, true] {
        let mut d = Document::default();
        let made = ok(
            &mut d,
            "apply",
            json!([
                {"op":"define_material","name":"Front","rgb":[220,160,30]},
                {"op":"define_material","name":"Back","rgb":[40,90,160]},
                {"op":"build_mesh","mesh":{
                    "points":[[0,0,0],[1000,0,0],[1000,1000,0],[0,1000,0]],
                    "edges":[[0,1],[1,2],[2,3],[3,0],[0,2]],
                    "faces":[[[0,1,2]],[[0,2,3]]]},
                 "attributes":{"edges":[{"edge":4,"material":"Front"}],"faces":[
                    {"face":0,"material":"Front","back_material":"Back"},
                    {"face":1,"material":"Back","back_material":"Front"}]}}
            ]),
        );
        let ids = &made["events"][0]["changes"]["created"];
        let id = ids[0].as_str().unwrap();
        let original: Value = serde_json::from_slice(&saved(&d)).unwrap();
        let panel = &original["scene"]["protos"][0];
        let mut path = Vec::new();
        let target = if nested {
            let outer = ungroup_gesture(&mut d, group(ids.clone()));
            path.push(outer.events[0].changes.created[0].clone());
            json!({"root_id":path[0],"path":[id]})
        } else {
            json!({"id":id})
        };
        let h = family_group_handle(&mut d, target.clone());
        let steps = |elements: &Value| {
            let part = json!({"id":id,"expected":h,"elements":elements});
            if nested {
                json!([{"op":"group_members","path":path,"name":"Panel","selections":[part]}])
            } else {
                json!([
                    {"op":"group_elements","name":"Panel","selections":[part]},
                    {"op":"edit_topology","target":target,"expected":h,
                     "edit":{"kind":"erase_elements","elements":elements,"keep_shared":true}}
                ])
            }
        };
        let before = saved(&d);
        let status = d.status();
        // The opposite corner belongs only to the stationary triangle.
        let mut elements = json!([{"kind":"vertex","index":3},{"kind":"face","index":0}]);
        let rejected = ungroup_gesture(&mut d, steps(&elements));
        assert!(!rejected.ok && rejected.events.is_empty(), "{rejected:?}");
        assert_eq!(rejected.error.unwrap().code, "isolated_vertex");
        assert_eq!(d.status(), status);
        assert_eq!(saved(&d), before);
        elements[0]["index"] = json!(0);
        let made = ungroup_gesture(&mut d, steps(&elements));
        assert!(made.ok && made.events.len() == 1, "{made:?}");
        let rows = d.regroup_selection(&made.events[0], &path).unwrap();
        assert_eq!(rows.whole.len(), 1);
        let after = saved(&d);
        let file: Value = serde_json::from_slice(&after).unwrap();
        let scene = &file["scene"];
        let roots = &scene["groups"];
        let siblings = if nested { &roots[0]["children"] } else { roots };
        let find = |name: &str| {
            siblings
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["uid"] == name)
                .unwrap()
        };
        let outside = &scene["protos"][find(id)["proto"].as_u64().unwrap() as usize];
        let child = &find(&rows.whole[0])["children"][0];
        let inside = &scene["protos"][child["proto"].as_u64().unwrap() as usize];
        // Neither the explicit point nor its face selects an edge for removal.
        // The painted diagonal must appear exactly once on each side.
        assert_eq!(outside["edges"], panel["edges"]);
        assert_eq!(outside["faces"], json!([panel["faces"][1]]));
        let edges = &panel["edges"];
        assert_eq!(inside["edges"], json!([edges[0], edges[1], edges[4]]));
        assert_eq!(inside["faces"], json!([panel["faces"][0]]));
        let undo = execute(&mut d, Access::OWNER, "undo", json!([]));
        assert!(undo.ok && undo.events.len() == 1);
        let restored = d.regroup_selection(&undo.events[0], &path).unwrap();
        assert_eq!(json!(restored.parts[id]), elements);
        assert_eq!(saved(&d), before);
        let redo = execute(&mut d, Access::OWNER, "redo", json!([]));
        assert!(redo.ok && redo.events.len() == 1);
        assert_eq!(saved(&d), after);
    }
}

#[test]
fn detach_corner_component_keeps_the_hole_and_leaves_both_rims_outside() {
    let mut d = Document::default();
    let made = ok(
        &mut d,
        "apply",
        json!([{"op":"build_mesh","mesh":{
            "points":[[0,0,0],[2000,0,0],[2000,1000,0],[0,1000,0],
                [500,250,0],[500,750,0],[1500,750,0],[1500,250,0]],
            "edges":[[0,1],[1,2],[2,3],[3,0],[4,5],[5,6],[6,7],[7,4]],
            "faces":[[[0,1,2,3],[4,5,6,7]]]
        }}]),
    );
    let id = made["events"][0]["changes"]["created"][0].as_str().unwrap();
    let target = json!({"id":id});
    let h = family_group_handle(&mut d, target.clone());
    let elements = json!([{"kind":"vertex","index":5},{"kind":"face","index":0}]);
    let steps = json!([
        {"op":"copy_elements","target":target,"as":"panel","expected":h,"elements":elements},
        {"op":"rename","target":{"ref":"panel"},"name":"Panel"},
        {"op":"make_component","target":{"ref":"panel"}},
        {"op":"edit_topology","target":target,"expected":h,
         "edit":{"kind":"erase_elements","elements":elements,"keep_shared":true}}
    ]);
    let before = saved(&d);
    reject(&mut d, "apply", steps.clone(), "invalid_request");
    let made = ungroup_gesture(&mut d, steps);
    assert!(made.ok && made.events.len() == 1, "{made:?}");
    let after = saved(&d);
    let old: Value = serde_json::from_slice(&before).unwrap();
    let panel = &old["scene"]["protos"][0];
    assert_eq!(panel["faces"][0]["holes"].as_array().unwrap().len(), 1);
    let file: Value = serde_json::from_slice(&after).unwrap();
    let scene = &file["scene"];
    let roots = scene["groups"].as_array().unwrap();
    assert_eq!(roots.len(), 2);
    for root in roots {
        let mesh = &scene["protos"][root["proto"].as_u64().unwrap() as usize];
        if root["uid"] == id {
            assert_eq!(mesh["edges"], panel["edges"]);
            assert_eq!(mesh["faces"], json!([]));
        } else {
            assert_eq!(mesh, panel);
        }
    }
    let undo = execute(&mut d, Access::OWNER, "undo", json!([]));
    assert!(undo.ok && undo.events.len() == 1);
    let restored = d.regroup_selection(&undo.events[0], &[]).unwrap();
    assert_eq!(json!(restored.parts[id]), elements);
    assert_eq!(saved(&d), before);
    let redo = execute(&mut d, Access::OWNER, "redo", json!([]));
    assert!(redo.ok && redo.events.len() == 1);
    assert_eq!(saved(&d), after);
}

#[test]
fn regroup_selection_maps_lifted_face_and_seam_in_both_weld_directions() {
    use formo_api::ElementKind;
    for (nested, split) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut d = Document::default();
        let mut steps = json!([
            {"op":"rectangle","size":[1000,1000]},
            {"op":"rectangle","origin":[1000,0,0],"size":[1000,1000],"as":"fixed"}
        ]);
        if split {
            // Two T junctions divide one selected edge into three intervals.
            steps[1]["origin"] = json!([1000,250,0]);
            steps[1]["size"] = json!([1000,500]);
        }
        if nested {
            // This anchor forces the stationary peer to own the weld.
            steps
                .as_array_mut()
                .unwrap()
                .push(json!({"op":"add_dimension","target":{"ref":"fixed"},
                "binding":{"kind":"span","axis":"x"},"offset":[0,250,0]}));
        }
        let made = execute(&mut d, Access::OWNER, "apply", steps);
        assert!(d.regroup_selection(&made.events[0], &[]).is_none());
        let ids = &made.events[0].changes.created;
        let mut path = Vec::new();
        let (root, explode) = if nested {
            let outer =
                ok(&mut d, "apply", group(json!(ids)))["results"][0]["parent"]["after"].clone();
            path.push(outer.as_str().unwrap().to_owned());
            let full = member_selection(&mut d, &outer, &json!(ids[0]), true);
            let inner = ungroup_gesture(
                &mut d,
                json!([{"op":"group_members","path":path,"name":"Inside","selections":[full]}]),
            );
            assert!(inner.ok, "{inner:?}");
            let root = inner.events[0]
                .changes
                .reparented
                .as_ref()
                .unwrap()
                .after
                .clone()
                .unwrap();
            let explode = json!([{"op":"ungroup_member","path":path,"id":root}]);
            (root, explode)
        } else {
            let root = ungroup_gesture(&mut d, group(json!([ids[0]]))).events[0]
                .changes
                .created[0]
                .clone();
            let explode = ungroup(&json!(root));
            (root, explode)
        };
        let before = saved(&d);
        let mut d = Document::from_fm(&before).unwrap();
        let applied = ungroup_gesture(&mut d, explode);
        assert!(applied.ok, "{applied:?}");
        let owner = &ids[usize::from(nested)];
        let rows = d.regroup_selection(&applied.events[0], &path).unwrap();
        assert!(rows.whole.is_empty());
        assert_eq!(rows.parts.len(), 1);
        let part = &rows.parts[owner];
        let indices = |kind| {
            part.iter()
                .filter_map(|e| (e.kind == kind).then_some(e.index))
                .collect::<Vec<_>>()
        };
        assert_eq!(indices(ElementKind::Face), [usize::from(nested)]);
        let edges = indices(ElementKind::Edge);
        assert_eq!(edges.len(), if split { 6 } else { 4 });
        // The stationary face contributes no outer edges. Its one reused
        // edge is selected together with the newly lifted edges.
        assert_eq!(
            edges.iter().filter(|&&i| i < 4).count(),
            if nested { 1 } else { 4 }
        );
        let after = saved(&d);
        let undo = execute(&mut d, Access::OWNER, "undo", json!([]));
        let prior = d.regroup_selection(&undo.events[0], &path).unwrap();
        assert_eq!(prior.whole, [root]);
        assert!(prior.parts.is_empty());
        assert_eq!(saved(&d), before);
        let redo = execute(&mut d, Access::OWNER, "redo", json!([]));
        let next = d.regroup_selection(&redo.events[0], &path).unwrap();
        assert_eq!(next.parts, rows.parts);
        assert_eq!(next.whole, rows.whole);
        assert_eq!(saved(&d), after);
    }
}

#[test]
fn component_selection_restores_original_rows_for_detached_and_absorbed_meshes() {
    let partial = json!([{"kind":"face","index":0},{"kind":"edge","index":2}]);
    let mut full = partial.clone();
    for index in [0, 1, 3] {
        full.as_array_mut()
            .unwrap()
            .push(json!({"kind":"edge","index":index}));
    }
    for (first, second) in [
        (&partial, None),
        (&partial, Some(&partial)),
        (&full, Some(&partial)),
        (&full, Some(&full)),
    ] {
        let mut d = Document::default();
        let made = ok(
            &mut d,
            "apply",
            json!([
                {"op":"rectangle","size":[1000,1000]},
                {"op":"rectangle","origin":[1000,0,0],"size":[1000,1000]}
            ]),
        );
        let ids = &made["events"][0]["changes"]["created"];
        let a = ids[0].as_str().unwrap();
        let b = ids[1].as_str().unwrap();
        let target = json!({"id":a});
        let h = family_group_handle(&mut d, target.clone());
        let steps = if let Some(other) = second {
            let peer = family_group_handle(&mut d, json!({"id":b}));
            json!([{"op":"component_elements","name":"Pair","selections":[
                {"id":a,"expected":h,"elements":first},
                {"id":b,"expected":peer,"elements":other}
            ]}])
        } else {
            json!([
                {"op":"copy_elements","target":target,"as":"panel","expected":h,"elements":first},
                {"op":"rename","target":{"ref":"panel"},"name":"Panel"},
                {"op":"make_component","target":{"ref":"panel"}},
                {"op":"edit_topology","target":target,"expected":h,
                  "edit":{"kind":"erase_elements","elements":first,"keep_shared":true}}
            ])
        };
        let before = saved(&d);
        reject(
            &mut d,
            "apply",
            steps.clone(),
            if second.is_some() { "permission" } else { "invalid_request" },
        );
        let made = ungroup_gesture(&mut d, steps);
        assert!(made.ok, "{made:?}");
        assert_eq!(made.events.len(), 1);
        let event = &made.events[0];
        let wrapper = event.changes.created[0].clone();
        let rows = d.regroup_selection(event, &[]).unwrap();
        assert_eq!(rows.whole, [wrapper.clone()]);
        assert!(rows.parts.is_empty());
        assert!(d.regroup_selection(event, &["wrong".into()]).is_none());
        let after = saved(&d);
        let undo = execute(&mut d, Access::OWNER, "undo", json!([]));
        assert!(d.regroup_selection(event, &[]).is_none());
        let rows = d.regroup_selection(&undo.events[0], &[]).unwrap();
        assert!(rows.whole.is_empty());
        assert_eq!(rows.parts.len(), if second.is_some() { 2 } else { 1 });
        assert_eq!(&json!(rows.parts[a]), first);
        if let Some(other) = second {
            assert_eq!(&json!(rows.parts[b]), other);
        }
        assert_eq!(saved(&d), before);
        let redo = execute(&mut d, Access::OWNER, "redo", json!([]));
        let rows = d.regroup_selection(&redo.events[0], &[]).unwrap();
        assert_eq!(rows.whole, [wrapper]);
        assert!(rows.parts.is_empty());
        assert_eq!(saved(&d), after);
    }
}

#[test]
fn component_selection_ignores_copy_without_detachment() {
    let mut d = Document::default();
    let made = ok(
        &mut d,
        "apply",
        json!([{"op":"rectangle","size":[1000,1000]}]),
    );
    let target = json!({"id":made["events"][0]["changes"]["created"][0]});
    let h = family_group_handle(&mut d, target.clone());
    let reply = ungroup_gesture(
        &mut d,
        json!([
            {"op":"copy_elements","target":target,"as":"panel","expected":h,"elements":[{"kind":"face","index":0}]},
            {"op":"rename","target":{"ref":"panel"},"name":"Panel"},
            {"op":"make_component","target":{"ref":"panel"}}
        ]),
    );
    assert!(reply.ok, "{reply:?}");
    assert!(d.regroup_selection(&reply.events[0], &[]).is_none());
    let undo = execute(&mut d, Access::OWNER, "undo", json!([]));
    assert!(d.regroup_selection(&undo.events[0], &[]).is_none());
}

fn regroup_request(d: &Document, steps: Value) -> formo_api::Request {
    serde_json::from_value(json!({
        "version":1,"unit":"mm","action":"apply","base":d.status().revision,"steps":steps
    }))
    .unwrap()
}

fn guided_panels() -> (Document, Value) {
    let mut d = Document::default();
    let made = ok(
        &mut d,
        "apply",
        json!([
            {"op":"rectangle","size":[1000,1000]},
            {"op":"rectangle","origin":[1000,0,0],"size":[1000,1000]},
            {"op":"add_guide","point":[100,0,0]},
            {"op":"add_guide","point":[200,0,0]},
            {"op":"add_guide","point":[300,0,0],"parallel_to":[[0,0,0],[0,100,0]]},
            {"op":"add_guide_circle","center":[250,500,0],"normal":[0,0,1],"radius":150}
        ]),
    );
    (d, made["events"][0]["changes"]["created"].clone())
}

fn panel_regroup_steps(d: &mut Document, kind: &str, ids: &Value, elems: &Value) -> Value {
    let a = ids[0].as_str().unwrap();
    let b = ids[1].as_str().unwrap();
    let target = json!({"id":a});
    let h = family_group_handle(d, target.clone());
    let peer = family_group_handle(d, json!({"id":b}));
    let part = json!({"id":a,"expected":h,"elements":elems});
    let detach = json!({"op":"edit_topology","target":target,"expected":h,
    "edit":{"kind":"erase_elements","elements":elems,"keep_shared":true}});
    match kind {
        "group" => group(ids.clone()),
        "mixed" => {
            json!([{"op":"group_elements","name":"Mixed","whole":[b],"selections":[part]},detach])
        }
        "promote" => {
            json!([{"op":"rename","target":target,"name":"Single"},{"op":"make_component","target":target}])
        }
        "local" => json!([
            {"op":"copy_elements","target":target,"as":"panel","expected":h,"elements":elems},
            {"op":"rename","target":{"ref":"panel"},"name":"Panel"},
            {"op":"make_component","target":{"ref":"panel"}}, detach
        ]),
        "pair" => json!([{"op":"component_elements","name":"Pair","selections":[part,
        {"id":b,"expected":peer,"elements":elems}]}]),
        _ => unreachable!(),
    }
}

#[test]
fn regroup_rows_keep_companion_guides_outside_the_new_group_or_component() {
    for kind in ["group", "mixed", "promote", "local", "pair"] {
        let (mut d, ids) = guided_panels();
        let a = ids[0].as_str().unwrap();
        let b = ids[1].as_str().unwrap();
        let elems = json!([{"kind":"face","index":0}]);
        let steps = panel_regroup_steps(&mut d, kind, &ids, &elems);
        let before = saved(&d);
        let made = d.execute_regroup_gesture(regroup_request(&d, steps), vec![0, 2, 3]);
        assert!(made.ok, "{kind}: {made:?}");
        assert_eq!(made.events.len(), 1);
        let event = &made.events[0];
        assert!(!event.changes.guides_changed);
        let (picked, guides) = d.regroup_rows(event, &[]).unwrap();
        assert!(guides.is_empty() && picked.parts.is_empty());
        assert_eq!(picked.whole.len(), 1);
        if kind == "promote" {
            assert_eq!(picked.whole, [a]);
        } else {
            assert!(![a, b].contains(&picked.whole[0].as_str()));
        }
        let after = saved(&d);
        let undo = execute(&mut d, Access::OWNER, "undo", json!([]));
        let undone = &undo.events[0];
        assert!(d.regroup_rows(event, &[]).is_none());
        assert!(d.regroup_rows(undone, &picked.whole).is_none());
        assert!(d.regroup_selection(undone, &[]).is_none());
        let (rows, guides) = d.regroup_rows(undone, &[]).unwrap();
        assert_eq!(guides, [0, 2, 3]);
        match kind {
            "group" => assert_eq!(rows.whole, [a, b]),
            "mixed" => assert_eq!(rows.whole, [b]),
            "promote" => assert_eq!(rows.whole, [a]),
            _ => assert!(rows.whole.is_empty()),
        }
        if matches!(kind, "mixed" | "local" | "pair") {
            assert_eq!(json!(rows.parts[a]), elems);
            assert_eq!(rows.parts.len(), if kind == "pair" { 2 } else { 1 });
            if kind == "pair" {
                assert_eq!(json!(rows.parts[b]), elems);
            }
        } else {
            assert!(rows.parts.is_empty());
        }
        assert_eq!(saved(&d), before);
        let redo = execute(&mut d, Access::OWNER, "redo", json!([]));
        let (rows, guides) = d.regroup_rows(&redo.events[0], &[]).unwrap();
        assert!(guides.is_empty() && rows.parts.is_empty());
        assert_eq!(rows.whole, picked.whole);
        assert_eq!(saved(&d), after);
        assert!(Document::from_fm(&after)
            .unwrap()
            .regroup_rows(&redo.events[0], &[])
            .is_none());
    }
}

#[test]
fn regroup_rows_reject_invalid_guides_or_unrelated_commands_before_writes() {
    let mut d = Document::default();
    let made = ok(
        &mut d,
        "apply",
        json!([
            {"op":"rectangle","size":[1000,1000]},
            {"op":"add_guide","point":[0,0,0]},
            {"op":"define_layer","name":"Aids"},{"op":"activate_layer","name":"Aids"},
            {"op":"add_guide","point":[100,100,0]}
        ]),
    );
    let ids = &made["events"][0]["changes"]["created"];
    ok(
        &mut d,
        "apply",
        json!([{"op":"activate_layer","name":"Layer 0"},{"op":"set_layer_state","name":"Aids","locked":true}]),
    );
    let before = saved(&d);
    let revision = d.status().revision;
    for (steps, guides) in [
        (group(ids.clone()), vec![0, 0]),
        (group(ids.clone()), vec![2]),
        (group(ids.clone()), vec![1]),
        (
            json!([{"op":"rename","target":{"id":ids[0]},"name":"Wrong"}]),
            vec![0],
        ),
        (json!([{"op":"rectangle","size":[100,100]}]), vec![0]),
    ] {
        let failed = d.execute_regroup_gesture(regroup_request(&d, steps), guides);
        assert!(!failed.ok && failed.events.is_empty(), "{failed:?}");
        assert_eq!(d.status().revision, revision);
        assert_eq!(saved(&d), before);
    }
    let undo = execute(&mut d, Access::OWNER, "undo", json!([]));
    assert!(d.regroup_rows(&undo.events[0], &[]).is_none());
    ok(
        &mut d,
        "apply",
        json!([{"op":"activate_layer","name":"Layer 0"},{"op":"set_layer_state","name":"Aids","visible":false}]),
    );
    let failed = d.execute_regroup_gesture(regroup_request(&d, group(ids.clone())), vec![1]);
    assert!(!failed.ok && failed.events.is_empty());
    assert_eq!(failed.error.unwrap().code, "layer");
}

#[test]
fn regroup_rows_do_not_charge_unchanged_guides_as_edit_steps() {
    let mut d = Document::default();
    let made = ok(
        &mut d,
        "apply",
        json!([{"op":"rectangle","size":[1000,1000]}, {"op":"add_guide","point":[0,0,0]}]),
    );
    let steps = (1..=formo_api::MAX_STEPS)
        .map(|i| json!({"op":"add_guide","point":[i,0,0]}))
        .collect();
    ok(&mut d, "apply", Value::Array(steps));
    let ids = &made["events"][0]["changes"]["created"];
    let guides: Vec<_> = (0..=formo_api::MAX_STEPS).collect();
    let reply = d.execute_regroup_gesture(regroup_request(&d, group(ids.clone())), guides.clone());
    assert!(reply.ok, "{reply:?}");
    let undo = execute(&mut d, Access::OWNER, "undo", json!([]));
    assert_eq!(d.regroup_rows(&undo.events[0], &[]).unwrap().1, guides);
}

fn annotated_panels() -> (Document, Value) {
    let (mut d, ids) = guided_panels();
    for (row, text) in ["West", "East"].into_iter().enumerate() {
        if row == 1 {
            ok(
                &mut d,
                "apply",
                json!([
                    {"op":"define_layer","name":"Notes"},
                    {"op":"activate_layer","name":"Notes"}
                ]),
            );
        }
        ok(
            &mut d,
            "apply",
            json!([{"op":"add_fixed_dimension",
            "points":[[0,0,0],[2000,0,0]],"offset":[0,500 + 250*row,0]}]),
        );
        let label = regroup_request(
            &d,
            json!([{"op":"edit_leader","edit":{"kind":"place",
            "anchor":[0,0,0],"at":[500 + 250*row,1000,0],"text":text}}]),
        );
        let placed = d.execute_gesture(label);
        assert!(placed.ok, "{placed:?}");
    }
    ok(
        &mut d,
        "apply",
        json!([{"op":"activate_layer","name":"Layer 0"}]),
    );
    (d, ids)
}

#[test]
fn regroup_annotations_keep_the_reviewed_rows_outside_groups_and_components() {
    let (d, ids) = annotated_panels();
    let before = saved(&d);
    let original: Value = serde_json::from_slice(&before).unwrap();
    let a = ids[0].as_str().unwrap();
    let b = ids[1].as_str().unwrap();
    let elems = json!([{"kind":"face","index":0}]);
    for (kind, guides, dims, labels) in [
        ("group", vec![], vec![1], vec![]),
        ("mixed", vec![3, 0], vec![1, 0], vec![0]),
        ("promote", vec![], vec![], vec![1]),
        ("local", vec![2], vec![0], vec![1, 0]),
        ("pair", vec![], vec![1], vec![1]),
    ] {
        let mut d = Document::from_fm(&before).unwrap();
        let steps = panel_regroup_steps(&mut d, kind, &ids, &elems);
        let request = regroup_request(&d, steps);
        let made = d.execute_regroup_gesture_with_annotations(
            request,
            guides.clone(),
            dims.clone(),
            labels.clone(),
        );
        assert!(made.ok && made.events.len() == 1, "{kind}: {made:?}");
        let event = &made.events[0];
        assert!(!event.changes.guides_changed && !event.changes.labels_changed);
        let current = |d: &Document, event: &formo_api::Event| {
            let (geometry, g, m, l) = d.regroup_rows_with_annotations(event, &[]).unwrap();
            assert!(geometry.parts.is_empty() && g.is_empty() && m.is_empty() && l.is_empty());
            assert_eq!(geometry.whole.len(), 1);
            assert_eq!(d.regroup_rows(event, &[]).unwrap().0.whole, geometry.whole);
            geometry.whole
        };
        let selected = current(&d, event);
        if kind == "promote" {
            assert_eq!(selected, [a]);
        } else {
            assert_eq!(selected, event.changes.created);
        }
        let after = saved(&d);
        let file: Value = serde_json::from_slice(&after).unwrap();
        for key in ["text_labels", "dimensions", "guides", "guide_circles"] {
            assert_eq!(file["scene"][key], original["scene"][key]);
        }
        let reopened = Document::from_fm(&after).unwrap();
        assert!(reopened.regroup_rows_with_annotations(event, &[]).is_none());
        let undo = execute(&mut d, Access::OWNER, "undo", json!([]));
        let origin = &undo.events[0];
        assert_eq!(saved(&d), before);
        assert!(d.regroup_rows_with_annotations(event, &[]).is_none());
        assert!(d.regroup_rows_with_annotations(origin, &selected).is_none());
        assert!(
            d.regroup_rows(origin, &[]).is_none() && d.regroup_selection(origin, &[]).is_none()
        );
        let (picked, g, m, l) = d.regroup_rows_with_annotations(origin, &[]).unwrap();
        assert_eq!((g, m, l), (guides, dims, labels));
        match kind {
            "group" => assert_eq!(picked.whole, [a, b]),
            "promote" => assert_eq!(picked.whole, [a]),
            "mixed" => assert_eq!(picked.whole, [b]),
            _ => assert!(picked.whole.is_empty()),
        }
        let expected = match kind {
            "pair" => 2,
            "mixed" | "local" => 1,
            _ => 0,
        };
        assert_eq!(picked.parts.len(), expected);
        for id in [a, b].iter().take(expected) {
            assert_eq!(json!(picked.parts[*id]), elems);
        }
        let redo = execute(&mut d, Access::OWNER, "redo", json!([]));
        assert_eq!(current(&d, &redo.events[0]), selected);
        assert!(d.regroup_rows_with_annotations(origin, &[]).is_none());
        assert_eq!(saved(&d), after);
    }
}

#[test]
fn regroup_annotations_keep_bound_paths_and_reject_absorbing_the_measured_owner() {
    let (mut d, ids) = annotated_panels();
    ok(
        &mut d,
        "apply",
        json!([{"op":"add_dimension","target":{"id":ids[1]},
        "binding":{"kind":"span","axis":"x"},"offset":[0,250,0]}]),
    );
    let before = saved(&d);
    let mut dims = lines(&mut d);
    let made = d.execute_regroup_gesture_with_annotations(
        regroup_request(&d, group(ids.clone())),
        vec![],
        vec![2, 0],
        vec![1],
    );
    assert!(made.ok, "{made:?}");
    let wrapper = &made.events[0].changes.created[0];
    let path = json!([wrapper, ids[1]]);
    dims[2]["paths"] = json!([path, path]);
    let mut opened = Document::from_fm(&saved(&d)).unwrap();
    assert_eq!(lines(&mut opened), dims);
    let undo = execute(&mut d, Access::OWNER, "undo", json!([]));
    let (_, _, restored, labels) = d
        .regroup_rows_with_annotations(&undo.events[0], &[])
        .unwrap();
    assert_eq!(restored, [2, 0]);
    assert_eq!(labels, [1]);
    assert_eq!(saved(&d), before);

    let mut steps = panel_regroup_steps(&mut d, "pair", &ids, &json!([{"kind":"face","index":0}]));
    for i in 0..4 {
        steps[0]["selections"][1]["elements"]
            .as_array_mut()
            .unwrap()
            .push(json!({"kind":"edge","index":i}));
    }
    let status = d.status();
    for picked in [vec![2], vec![0]] {
        let denied = d.execute_regroup_gesture_with_annotations(
            regroup_request(&d, steps.clone()),
            vec![],
            picked,
            vec![0],
        );
        assert!(!denied.ok && denied.events.is_empty(), "{denied:?}");
        assert_eq!(denied.error.unwrap().code, "object_in_use");
        assert_eq!(d.status(), status);
        assert_eq!(d.export_fm(), before);
    }
    ok(&mut d, "redo", json!([]));
    assert_eq!(lines(&mut d), dims);
}

#[test]
fn regroup_annotations_invalid_rows_layers_or_non_group_commands_leave_no_history() {
    let (mut d, ids) = annotated_panels();
    let before = saved(&d);
    let stale = regroup_request(&d, group(ids.clone()));
    let refused = |d: &mut Document, request, guides, dims, labels| {
        let status = d.status();
        let original = d.export_fm();
        let failed = d.execute_regroup_gesture_with_annotations(request, guides, dims, labels);
        assert!(!failed.ok && failed.events.is_empty(), "{failed:?}");
        assert_eq!(d.status(), status);
        assert_eq!(d.export_fm(), original);
    };
    for (guides, dims, labels) in [
        (vec![0, 0], vec![0], vec![0]),
        (vec![0], vec![1, 1], vec![0]),
        (vec![], vec![0], vec![0, 0]),
        (vec![0], vec![2], vec![0]),
        (vec![1], vec![0], vec![usize::MAX]),
    ] {
        refused(&mut d, stale.clone(), guides, dims, labels);
    }
    let unrelated = regroup_request(
        &d,
        json!([{"op":"rename","target":{"id":ids[0]},"name":"Other"}]),
    );
    refused(&mut d, unrelated, vec![], vec![0], vec![1]);
    for state in [
        json!({"op":"set_layer_state","name":"Notes","locked":true}),
        json!({"op":"set_layer_state","name":"Notes","visible":false}),
    ] {
        ok(&mut d, "apply", json!([state]));
        let current = regroup_request(&d, group(ids.clone()));
        refused(&mut d, stale.clone(), vec![], vec![0], vec![0]);
        refused(&mut d, current.clone(), vec![], vec![1], vec![0]);
        refused(&mut d, current, vec![], vec![0], vec![1]);
        let undo = execute(&mut d, Access::OWNER, "undo", json!([]));
        assert!(d
            .regroup_rows_with_annotations(&undo.events[0], &[])
            .is_none());
        assert_eq!(saved(&d), before);
    }
}

#[test]
fn mixed_explode_annotations_only_selects_the_lifted_panel_and_restores_its_wrapper() {
    use formo_api::ElementKind;
    for weld in [true, false] {
        let (mut d, ids) = annotated_panels();
        let panel = ids[0].as_str().unwrap();
        if !weld {
            ok(
                &mut d,
                "apply",
                json!([{"op":"make_component","target":{"id":panel}}]),
            );
        }
        ok(
            &mut d,
            "apply",
            json!([
                {"op":"define_material","name":"Brick","rgb":[192,60,35]},
                {"op":"define_material","name":"Stone","rgb":[120,100,95]},
                {"op":"paint","target":{"id":panel},"material":"Brick"},
                {"op":"paint","target":{"id":ids[1]},"material":"Stone"},
                {"op":"add_dimension","target":{"id":panel},
                    "binding":{"kind":"span","axis":"x"},"offset":[0,250,0]}
            ]),
        );
        let original = lines(&mut d);
        let grouped = ungroup_gesture(&mut d, group(json!([panel])));
        assert!(grouped.ok, "{grouped:?}");
        let wrapper = &grouped.events[0].changes.created[0];
        let before = saved(&d);
        let mut d = Document::from_fm(&before).unwrap();
        let request = regroup_request(&d, ungroup(&json!(wrapper)));
        let made = if weld {
            d.execute_regroup_gesture_with_annotations(request, vec![3, 0], vec![2, 0], vec![1, 0])
        } else {
            d.execute_regroup_gesture(request, vec![3, 0])
        };
        assert!(made.ok && made.events.len() == 1, "{made:?}");
        let lifted = |d: &Document, event: &formo_api::Event| {
            assert!(!event.changes.guides_changed && !event.changes.labels_changed);
            let (pick, g, m, l) = d.regroup_rows_with_annotations(event, &[]).unwrap();
            assert!(g.is_empty() && m.is_empty() && l.is_empty());
            if weld {
                assert!(pick.whole.is_empty());
                assert_eq!(pick.parts.len(), 1);
                let part = &pick.parts[panel];
                let indices = |kind| {
                    part.iter()
                        .filter_map(|e| (e.kind == kind).then_some(e.index))
                        .collect::<Vec<_>>()
                };
                assert_eq!(indices(ElementKind::Face), [0]);
                assert_eq!(indices(ElementKind::Edge), [0, 1, 2, 3]);
            } else {
                assert_eq!(pick.whole, [panel]);
                assert!(pick.parts.is_empty());
            }
        };
        lifted(&d, &made.events[0]);
        let after = saved(&d);
        let mut reopened = Document::from_fm(&after).unwrap();
        assert_eq!(lines(&mut reopened), original);
        assert!(reopened
            .regroup_rows_with_annotations(&made.events[0], &[])
            .is_none());
        let file: Value = serde_json::from_slice(&after).unwrap();
        let old: Value = serde_json::from_slice(&before).unwrap();
        for key in ["guides", "guide_circles", "text_labels"] {
            assert_eq!(file["scene"][key], old["scene"][key]);
        }
        if weld {
            let mesh = &file["scene"]["protos"][0];
            assert_eq!(mesh["edges"].as_array().unwrap().len(), 7);
            assert_eq!(mesh["faces"].as_array().unwrap().len(), 2);
            for (i, material) in ["Brick", "Stone"].iter().enumerate() {
                assert_eq!(mesh["faces"][i]["mat"], *material);
                assert_eq!(mesh["faces"][i]["back"], true);
            }
        }
        let undo = execute(&mut d, Access::OWNER, "undo", json!([]));
        assert_eq!(saved(&d), before);
        assert!(d
            .regroup_rows_with_annotations(&made.events[0], &[])
            .is_none());
        let prior = &undo.events[0];
        assert!(d
            .regroup_rows_with_annotations(prior, std::slice::from_ref(wrapper))
            .is_none());
        let (pick, g, m, l) = d.regroup_rows_with_annotations(prior, &[]).unwrap();
        assert_eq!(pick.whole, std::slice::from_ref(wrapper));
        assert!(pick.parts.is_empty());
        assert_eq!(g, [3, 0]);
        if weld {
            assert_eq!(m, [2, 0]);
            assert_eq!(l, [1, 0]);
            assert!(d.regroup_rows(prior, &[]).is_none());
        } else {
            assert!(m.is_empty() && l.is_empty());
            assert_eq!(d.regroup_rows(prior, &[]).unwrap().1, g);
        }
        let redo = execute(&mut d, Access::OWNER, "redo", json!([]));
        lifted(&d, &redo.events[0]);
        assert_eq!(saved(&d), after);
    }
}

#[test]
fn mixed_explode_annotations_rejects_invalid_rows_stale_scope_and_protected_contacts() {
    let (mut d, ids) = annotated_panels();
    let wrapped = ungroup_gesture(&mut d, group(json!([ids[0]])));
    let root = &wrapped.events[0].changes.created[0];
    let steps = ungroup(&json!(root));
    let before = saved(&d);
    let current = regroup_request(&d, steps.clone());
    let denied = |d: &mut Document, req, g, m, l| {
        let original = d.export_fm();
        let status = d.status();
        let reply = d.execute_regroup_gesture_with_annotations(req, g, m, l);
        assert!(!reply.ok && reply.events.is_empty(), "{reply:?}");
        assert_eq!(d.status(), status);
        assert_eq!(d.export_fm(), original);
    };
    for (g, m, l) in [
        (vec![], vec![], vec![]),
        (vec![1, 1], vec![0], vec![1]),
        (vec![2], vec![0, 0], vec![1]),
        (vec![3], vec![0], vec![1, 1]),
        (vec![4], vec![0], vec![1]),
        (vec![0], vec![2], vec![1]),
        (vec![0], vec![0], vec![2]),
    ] {
        denied(&mut d, current.clone(), g, m, l);
    }
    for malformed in [
        ungroup(&ids[1]),
        json!([steps[0], steps[0]]),
        json!([steps[0],{"op":"rename","target":{"id":ids[1]},"name":"Changed"}]),
        json!([{"op":"ungroup_member","path":[root],"id":ids[0]}]),
    ] {
        let req = regroup_request(&d, malformed);
        denied(&mut d, req, vec![0], vec![1], vec![0]);
    }
    let mut preview = current.clone();
    preview.action = formo_api::Action::Preview;
    denied(&mut d, preview, vec![0], vec![1], vec![0]);
    let mut no_base = current.clone();
    no_base.base = None;
    denied(&mut d, no_base, vec![0], vec![1], vec![0]);
    for block in [
        json!({"op":"set_layer_state","name":"Notes","locked":true}),
        json!({"op":"set_layer_state","name":"Notes","visible":false}),
        json!({"op":"edit_objects","targets":[{"id":root}],"edit":{"op":"set_locked","locked":true}}),
        json!({"op":"set_document_data","plugin":"fixture","value":{"tag":"West"},
            "schema":{"to":{"version":1,"objects":[{"root_id":root,"path":[ids[0]]}]}}}),
    ] {
        ok(&mut d, "apply", json!([block]));
        let req = regroup_request(&d, steps.clone());
        denied(&mut d, req.clone(), vec![], vec![1], vec![]);
        denied(&mut d, req, vec![], vec![], vec![1]);
        ok(&mut d, "undo", json!([]));
        assert_eq!(saved(&d), before);
        denied(&mut d, current.clone(), vec![], vec![0], vec![]);
    }
    let retry = d.execute_regroup_gesture_with_annotations(
        regroup_request(&d, steps),
        vec![],
        vec![],
        vec![1],
    );
    assert!(retry.ok, "{retry:?}");
    let undo = execute(&mut d, Access::OWNER, "undo", json!([]));
    let (_, g, m, l) = d
        .regroup_rows_with_annotations(&undo.events[0], &[])
        .unwrap();
    assert!(g.is_empty() && m.is_empty());
    assert_eq!(l, [1]);
    assert_eq!(saved(&d), before);
}

#[test]
fn measured_explode_restores_a_lifted_face_on_original_edges_without_touching_the_wire() {
    // Same edge order, guide origins and dimension endpoints as the annotated
    // desktop replay. Only the left face is lifted, leaving all eight edges.
    let mut d = Document::default();
    let made = ok(
        &mut d,
        "apply",
        json!([
            {"op":"define_material","name":"Brick","rgb":[192,60,35]},
            {"op":"define_material","name":"Stone","rgb":[120,100,95]},
            {"op":"build_mesh","mesh":{
                "points":[[0,0,0],[1000,0,0],[2000,0,0],[0,1000,0],[1000,1000,0],[2000,1000,0],[-1600,0,0],[-1600,1000,0]],
                "edges":[[1,4],[6,7]],"faces":[[[0,1,4,3]],[[1,2,5,4]]]},
                "attributes":{"faces":[{"face":0,"material":"Brick","back_material":"Stone"},
                    {"face":1,"material":"Stone","back_material":"Brick"}]}},
            {"op":"add_guide","point":[250,250,0],"origin":[125,250,0]},
            {"op":"add_guide","point":[1500,250,0]}
        ]),
    );
    let id = made["events"][0]["changes"]["created"][0].as_str().unwrap();
    let target = json!({"id":id});
    let query = ok(
        &mut d,
        "query",
        json!([{"op":"read_meshes","targets":[target]}]),
    );
    let read = &query["results"][0];
    let points = read["definitions"][0]["points"].as_array().unwrap();
    let endpoints = [1., 2.].map(|x| {
        points
            .iter()
            .position(|p| p == &json!([x, 0., 0.]))
            .unwrap()
    });
    ok(
        &mut d,
        "apply",
        json!([{"op":"add_dimension","target":target,
        "binding":{"kind":"vertices","expected":read["instances"][0]["handle"],"vertices":endpoints},
        "offset":[0,500,0]}]),
    );
    let label = ungroup_gesture(
        &mut d,
        json!([{"op":"edit_leader","edit":{"kind":"place",
        "anchor":[2000,1000,0],"at":[1500,750,0],"text":"Facade"}}]),
    );
    assert!(label.ok, "{label:?}");
    let original: Value = serde_json::from_slice(&saved(&d)).unwrap();
    let h = family_group_handle(&mut d, target.clone());
    let face = json!([{"kind":"face","index":0}]);
    let group = ungroup_gesture(
        &mut d,
        json!([
            {"op":"group_elements","name":"Panel","whole":[],
                "selections":[{"id":id,"expected":h,"elements":face}]},
            {"op":"edit_topology","target":target,"expected":h,
                "edit":{"kind":"erase_elements","elements":face,"keep_shared":true}}
        ]),
    );
    assert!(group.ok, "{group:?}");
    let before = saved(&d);
    let grouped: Value = serde_json::from_slice(&before).unwrap();
    let shell = &grouped["scene"]["groups"][1];
    let child = &shell["children"][0];
    let inside = &grouped["scene"]["protos"][child["proto"].as_u64().unwrap() as usize];
    let mut d = Document::from_fm(&before).unwrap();
    let result = d.execute_regroup_gesture_with_annotations(
        regroup_request(&d, ungroup(&shell["uid"])),
        vec![1],
        vec![0],
        vec![0],
    );
    assert!(result.ok && result.events.len() == 1, "{result:?}");
    let after = saved(&d);
    let flat: Value = serde_json::from_slice(&after).unwrap();
    let scene = &flat["scene"];
    assert_eq!(scene["groups"].as_array().unwrap().len(), 1);
    assert_eq!(scene["groups"][0]["uid"], id);
    for key in ["dimensions", "guides", "text_labels"] {
        assert_eq!(scene[key], original["scene"][key]);
    }
    for which in ["a", "b"] {
        assert_eq!(
            scene["dimensions"][0]["anchors"][which]["path"],
            json!([id])
        );
    }
    let mesh = &scene["protos"][0];
    let old = &original["scene"]["protos"][0];
    let edges = mesh["edges"].as_array().unwrap();
    assert_eq!(edges.len(), 8);
    assert!(old["edges"]
        .as_array()
        .unwrap()
        .iter()
        .all(|edge| edges.contains(edge)));
    assert_eq!(mesh["faces"], json!([old["faces"][1], old["faces"][0]]));
    let picked = |doc: &Document, event: &formo_api::Event| {
        let parent = event.changes.reparented.as_ref().unwrap();
        assert_eq!(json!(parent.joined), json!([[child["uid"], id]]));
        let (sel, g, m, l) = doc.regroup_rows_with_annotations(event, &[]).unwrap();
        assert!(sel.whole.is_empty() && g.is_empty() && m.is_empty() && l.is_empty());
        assert_eq!(sel.parts.len(), 1);
        let mut selected = Vec::new();
        for (i, edge) in edges.iter().enumerate() {
            if inside["edges"].as_array().unwrap().contains(edge) {
                selected.push(json!({"kind":"edge","index":i}));
            }
        }
        assert_eq!(selected.len(), 4);
        selected.push(json!({"kind":"face","index":1}));
        assert_eq!(json!(sel.parts[id]), json!(selected));
    };
    picked(&d, &result.events[0]);
    let undo = execute(&mut d, Access::OWNER, "undo", json!([]));
    assert_eq!(saved(&d), before);
    let (sel, g, m, l) = d
        .regroup_rows_with_annotations(&undo.events[0], &[])
        .unwrap();
    assert_eq!(json!(sel.whole), json!([shell["uid"]]));
    assert!(sel.parts.is_empty());
    assert_eq!((g, m, l), (vec![1], vec![0], vec![0]));
    let redo = execute(&mut d, Access::OWNER, "redo", json!([]));
    picked(&d, &redo.events[0]);
    assert_eq!(saved(&d), after);
}

#[test]
fn measured_explode_welds_the_unbound_panel_in_either_creation_order() {
    use formo_api::ElementKind;
    for reverse in [false, true] {
        for split in [false, true] {
            let (mut d, ids) = if !split {
                annotated_panels()
            } else {
                let mut d = Document::default();
                let mut shapes = json!([
                    {"op":"rectangle","size":[1000,1000]},
                    {"op":"rectangle","origin":[1000,250,0],"size":[1000,500]}
                ]);
                if reverse {
                    shapes.as_array_mut().unwrap().reverse();
                }
                let made = ok(&mut d, "apply", shapes);
                (d, made["events"][0]["changes"]["created"].clone())
            };
            let i = usize::from(reverse);
            let lifted = &ids[i];
            let owner = ids[1 - i].as_str().unwrap();
            ok(
                &mut d,
                "apply",
                json!([{"op":"add_dimension","target":{"id":owner},
                "binding":{"kind":"span","axis":"x"},"offset":[0,250,0]}]),
            );
            let expected = lines(&mut d);
            let wrapped = ungroup_gesture(&mut d, group(json!([lifted])));
            let wrapper = &wrapped.events[0].changes.created[0];
            let before = saved(&d);
            let steps = ungroup(&json!(wrapper));
            let result = if split {
                ungroup_gesture(&mut d, steps)
            } else {
                // The measured neighbor survives even when its dimension is
                // not selected. Its dimension was the only binding in M340.
                d.execute_regroup_gesture_with_annotations(
                    regroup_request(&d, steps),
                    vec![],
                    vec![1],
                    vec![],
                )
            };
            assert!(result.ok && result.events.len() == 1, "{result:?}");
            let event = &result.events[0];
            assert_eq!(
                json!(event.changes.reparented.as_ref().unwrap().joined),
                json!([[lifted, owner]])
            );
            let selected = d.regroup_selection(event, &[]).unwrap();
            assert!(selected.whole.is_empty());
            assert_eq!(selected.parts.len(), 1);
            let part = &selected.parts[owner];
            let indices = |kind| {
                part.iter()
                    .filter_map(|e| (e.kind == kind).then_some(e.index))
                    .collect::<Vec<_>>()
            };
            assert_eq!(indices(ElementKind::Face), [1]);
            let edges = indices(ElementKind::Edge);
            assert_eq!(edges.len(), if split { 6 } else { 4 });
            assert_eq!(edges.iter().filter(|&&e| e < 4).count(), 1);
            let after = saved(&d);
            let mut reopened = Document::from_fm(&after).unwrap();
            assert_eq!(lines(&mut reopened), expected);
            ok(&mut d, "undo", json!([]));
            assert_eq!(saved(&d), before);
            ok(&mut d, "redo", json!([]));
            assert_eq!(saved(&d), after);
        }
    }
}

#[test]
fn measured_explode_rejects_two_anchors_or_plugin_references_atomically() {
    for protection in ["both", "child", "owner", "bridge"] {
        let (mut d, ids) = annotated_panels();
        let dimension = |id: &Value| {
            json!({"op":"add_dimension","target":{"id":id},
            "binding":{"kind":"span","axis":"x"},"offset":[0,250,0]})
        };
        ok(&mut d, "apply", json!([dimension(&ids[1])]));
        match protection {
            "both" => {
                ok(&mut d, "apply", json!([dimension(&ids[0])]));
            }
            "bridge" => {
                let other = ok(
                    &mut d,
                    "apply",
                    json!([
                        {"op":"rectangle","origin":[-1000,0,0],"size":[1000,1000]}
                    ]),
                );
                ok(
                    &mut d,
                    "apply",
                    json!([dimension(&other["events"][0]["changes"]["created"][0])]),
                );
            }
            _ => {}
        }
        let grouped = ungroup_gesture(&mut d, group(json!([ids[0]])));
        assert!(grouped.ok, "{grouped:?}");
        let wrapper = &grouped.events[0].changes.created[0];
        if matches!(protection, "child" | "owner") {
            let target = if protection == "child" {
                json!({"root_id":wrapper,"path":[ids[0]]})
            } else {
                json!({"id":ids[1]})
            };
            ok(
                &mut d,
                "apply",
                json!([{"op":"set_document_data","plugin":"fixture","value":{"tag":"Keep"},
                "schema":{"to":{"version":1,"objects":[target]}}}]),
            );
        }
        let before = saved(&d);
        let status = d.status();
        for (m, l) in [(vec![1], vec![]), (vec![], vec![1]), (vec![2], vec![0])] {
            let fail = d.execute_regroup_gesture_with_annotations(
                regroup_request(&d, ungroup(&json!(wrapper))),
                vec![],
                m,
                l,
            );
            assert!(!fail.ok && fail.events.is_empty(), "{protection}: {fail:?}");
            assert_eq!(d.status(), status);
            assert_eq!(d.export_fm(), before);
        }
        ok(&mut d, "undo", json!([]));
        ok(&mut d, "redo", json!([]));
        assert_eq!(saved(&d), before);
    }
}

#[test]
fn measured_explode_rejects_one_dimension_spanning_both_owners_in_either_direction() {
    for first in [0usize, 1] {
        let (mut d, ids) = guided_panels();
        let a = json!({"id":ids[first]});
        let b = json!({"id":ids[1-first]});
        let handles = [
            family_group_handle(&mut d, a.clone()),
            family_group_handle(&mut d, b),
        ];
        ok(
            &mut d,
            "apply",
            json!([{"op":"add_dimension","target":a,
            "binding":{"kind":"between_vertices","expected":handles,"vertices":[0,0]},
            "offset":[0,250,0]}]),
        );
        let wrapped = ungroup_gesture(&mut d, group(json!([ids[0]])));
        assert!(wrapped.ok, "{wrapped:?}");
        let wrapper = &wrapped.events[0].changes.created[0];
        let before = saved(&d);
        let mut paths = [json!([wrapper, ids[0]]), json!([ids[1]])];
        if first == 1 {
            paths.reverse();
        }
        let bound = lines(&mut d);
        assert_eq!(bound[0]["paths"], json!(paths));
        let status = d.status();
        let fail = d.execute_regroup_gesture_with_annotations(
            regroup_request(&d, ungroup(&json!(wrapper))),
            vec![0],
            vec![0],
            vec![],
        );
        assert!(!fail.ok && fail.events.is_empty(), "{fail:?}");
        assert_eq!(d.status(), status);
        assert_eq!(saved(&d), before);
        assert_eq!(lines(&mut d), bound);
        ok(&mut d, "undo", json!([]));
        assert_eq!(
            lines(&mut d)[0]["paths"],
            json!([[ids[first]], [ids[1 - first]]])
        );
        ok(&mut d, "redo", json!([]));
        assert_eq!(saved(&d), before);
    }
}

#[test]
fn measured_explode_ignores_a_protected_neighbor_with_only_overlapping_bounds() {
    let mut d = Document::default();
    // This measured triangle is visited first. Its box overlaps the left
    // panel at the upper left, but the diagonal stays clear of the corner.
    let created = ok(
        &mut d,
        "apply",
        json!([
            {"op":"build_mesh","as":"near","mesh":{
                "points":[[100,1400,0],[-400,1400,0],[-400,900,0]],
                "edges":[[0,1],[1,2],[2,0]],"faces":[[[0,1,2]]]}},
            {"op":"rectangle","size":[1000,1000]},
            {"op":"rectangle","as":"right","origin":[1000,0,0],"size":[1000,1000]},
            {"op":"add_dimension","target":{"ref":"near"},
                "binding":{"kind":"span","axis":"x"},"offset":[0,250,0]},
            {"op":"add_dimension","target":{"ref":"right"},
                "binding":{"kind":"span","axis":"x"},"offset":[0,250,0]}
        ]),
    );
    let ids = &created["events"][0]["changes"]["created"];
    ok(
        &mut d,
        "apply",
        json!([{"op":"set_document_data","plugin":"fixture","value":{"tag":"Keep"},
        "schema":{"to":{"version":1,"objects":[{"id":ids[0]}]}}}]),
    );
    let wrapped = ungroup_gesture(&mut d, group(json!([ids[1]])));
    assert!(wrapped.ok, "{wrapped:?}");
    let wrapper = &wrapped.events[0].changes.created[0];
    let before = saved(&d);
    let expected = lines(&mut d);
    let applied = d.execute_regroup_gesture_with_annotations(
        regroup_request(&d, ungroup(&json!(wrapper))),
        vec![],
        vec![0, 1],
        vec![],
    );
    assert!(applied.ok && applied.events.len() == 1, "{applied:?}");
    let event = &applied.events[0];
    assert_eq!(
        json!(event.changes.reparented.as_ref().unwrap().joined),
        json!([[ids[1], ids[2]]])
    );
    let after = saved(&d);
    let old: Value = serde_json::from_slice(&before).unwrap();
    let new: Value = serde_json::from_slice(&after).unwrap();
    assert!(old["scene"]["plugin_data"].is_object());
    assert_eq!(new["scene"]["plugin_data"], old["scene"]["plugin_data"]);
    for key in ["groups", "protos"] {
        assert_eq!(new["scene"][key][0], old["scene"][key][0]);
    }
    let mut reopened = Document::from_fm(&after).unwrap();
    assert_eq!(lines(&mut reopened), expected);
    ok(&mut d, "undo", json!([]));
    assert_eq!(saved(&d), before);
    ok(&mut d, "redo", json!([]));
    assert_eq!(saved(&d), after);
}

fn unique_panel_selection() -> (Document, Vec<String>, formo_core::model::CopiedSelection) {
    let (mut d, panels) = annotated_panels();
    let mut ids: Vec<String> = serde_json::from_value(panels).unwrap();
    let made = execute(
        &mut d,
        Access::OWNER,
        "apply",
        json!([
            {"op":"rename","target":{"id":ids[1]},"name":"Panel"},
            {"op":"make_component","target":{"id":ids[1]}},
            {"op":"instance","target":{"id":ids[1]},"origin":[3000,0,0]},
            {"op":"instance","target":{"id":ids[1]},"origin":[5000,0,0]},
            {"op":"instance","target":{"id":ids[1]},"origin":[7000,0,0]},
            {"op":"box","size":[1000,1000,1000],"origin":[9000,0,0]}
        ]),
    );
    assert!(made.ok, "{made:?}");
    ids.extend(made.events[0].changes.created.iter().cloned());
    let wrapped = ungroup_gesture(&mut d, group(json!([ids[5]])));
    assert!(wrapped.ok, "{wrapped:?}");
    ids[5] = wrapped.events[0].changes.created[0].clone();
    ok(
        &mut d,
        "apply",
        json!([
            {"op":"define_material","name":"Clay","rgb":[125,75,10]},
            {"op":"paint","target":{"id":ids[3]},"material":"Clay"},
            {"op":"edit_objects","targets":[{"id":ids[3]}],"edit":{"op":"assign_layer","layer":"Notes"}},
            {"op":"add_dimension","target":{"id":ids[3]},"binding":{"kind":"span","axis":"x"},"offset":[0,300,0]},
            {"op":"add_dimension","target":{"id":ids[4]},"binding":{"kind":"span","axis":"x"},"offset":[0,300,0]}
        ]),
    );
    let geometry = formo_core::model::CopiedSelection {
        whole: vec![ids[3].clone(), ids[5].clone(), ids[1].clone()],
        parts: [(
            ids[0].clone(),
            serde_json::from_value(json!([
                {"kind":"edge","index":2},{"kind":"face","index":0}
            ]))
            .unwrap(),
        )]
        .into(),
    };
    (d, ids, geometry)
}

#[test]
fn mixed_unique_annotations_preserves_exact_rows_across_definition_handoff_and_history() {
    let (mut d, ids, geometry) = unique_panel_selection();
    let before = saved(&d);
    let measures = lines(&mut d);
    for (g, m, l) in [
        (vec![3, 0], vec![3, 0, 2], vec![1, 0]),
        (vec![2], vec![], vec![]),
        (vec![], vec![2], vec![]),
        (vec![], vec![], vec![0]),
    ] {
        let mut d = Document::from_fm(&before).unwrap();
        let mut steps = json!([
            {"op":"make_unique","target":{"id":ids[1]}},
            {"op":"make_unique","target":{"id":ids[3]}}
        ]);
        if !m.is_empty() {
            steps
                .as_array_mut()
                .unwrap()
                .push(json!({"op":"edit_objects","targets":[{"id":ids[3]}],
                "edit":{"op":"rename","names":["Panel #2"]}}));
        }
        let request = regroup_request(&d, steps);
        let made = d.execute_make_unique_gesture(
            request,
            geometry.clone(),
            g.clone(),
            m.clone(),
            l.clone(),
        );
        assert!(made.ok && made.events.len() == 1, "{made:?}");
        let check = |d: &Document, event: &formo_api::Event| {
            let (selected, guides, dims, labels) =
                d.make_unique_rows_with_annotations(event, &[]).unwrap();
            assert_eq!(selected.whole, geometry.whole);
            assert_eq!(selected.parts, geometry.parts);
            assert_eq!(guides, g);
            assert_eq!(dims, m);
            assert_eq!(labels, l);
            assert!(d
                .make_unique_rows_with_annotations(event, &ids[5..])
                .is_none());
            let foreign = serde_json::from_value(json!(event)).unwrap();
            assert!(d.make_unique_rows_with_annotations(&foreign, &[]).is_none());
            let mut forged = event.clone();
            forged.replay_of = Some("wrong".into());
            assert!(d.make_unique_rows_with_annotations(&forged, &[]).is_none());
        };
        check(&d, &made.events[0]);
        let after = saved(&d);
        let old: Value = serde_json::from_slice(&before).unwrap();
        let new: Value = serde_json::from_slice(&after).unwrap();
        let rows = &new["scene"]["groups"];
        let prior = &old["scene"]["groups"];
        assert_eq!(rows[0], prior[0]);
        assert_eq!(rows[5]["uid"], ids[5]);
        let child = &rows[5]["children"][0];
        let previous = &prior[5]["children"][0];
        assert_eq!(child["uid"], previous["uid"]);
        assert_eq!(
            new["scene"]["protos"][child["proto"].as_u64().unwrap() as usize],
            old["scene"]["protos"][previous["proto"].as_u64().unwrap() as usize]
        );
        assert_eq!(new["scene"]["protos"][0], old["scene"]["protos"][0]);
        assert_eq!(rows[2]["proto"], rows[4]["proto"]);
        assert_ne!(rows[1]["proto"], rows[2]["proto"]);
        assert_ne!(rows[3]["proto"], rows[2]["proto"]);
        assert_ne!(rows[1]["proto"], rows[3]["proto"]);
        for i in 1..=4 {
            assert_eq!(rows[i]["uid"], ids[i]);
            assert_eq!(rows[i]["component"], true);
            assert_eq!(rows[i]["xform"], prior[i]["xform"]);
        }
        assert_eq!(rows[3]["material"]["mat"], "Clay");
        assert_eq!(rows[3]["layer"], "Notes");
        if !m.is_empty() {
            assert_eq!(rows[3]["name"], "Panel #2");
        }
        for key in ["guides", "guide_circles", "text_labels"] {
            assert_eq!(old["scene"][key], new["scene"][key]);
        }
        let mut reopened = Document::from_fm(&after).unwrap();
        assert_eq!(lines(&mut reopened), measures);
        assert!(reopened
            .make_unique_rows_with_annotations(&made.events[0], &[])
            .is_none());
        let undo = execute(&mut d, Access::OWNER, "undo", json!([]));
        assert_eq!(saved(&d), before);
        check(&d, &undo.events[0]);
        assert!(d
            .make_unique_rows_with_annotations(&made.events[0], &[])
            .is_none());
        let redo = execute(&mut d, Access::OWNER, "redo", json!([]));
        assert_eq!(saved(&d), after);
        check(&d, &redo.events[0]);
    }
}

#[test]
fn mixed_unique_annotations_rejects_unrelated_commands_stale_targets_and_invalid_rows() {
    use formo_api::ElementKind;
    let (mut d, ids, pick) = unique_panel_selection();
    let before = saved(&d);
    let unique = |i: usize| json!({"op":"make_unique","target":{"id":ids[i]}});
    let rename = |i: usize| {
        json!({"op":"edit_objects","targets":[{"id":ids[i]}],
            "edit":{"op":"rename","names":["Panel #2"]}})
    };
    let command = json!([unique(1), unique(3)]);
    let base = regroup_request(&d, command.clone());
    let reject = |doc: &mut Document, req, geometry, g, m, l| {
        let original = doc.export_fm();
        let status = doc.status();
        let reply = doc.execute_make_unique_gesture(req, geometry, g, m, l);
        assert!(!reply.ok && reply.events.is_empty(), "{reply:?}");
        assert_eq!(doc.status(), status);
        assert_eq!(doc.export_fm(), original);
    };
    for steps in [
        json!([unique(1)]),
        json!([unique(1), unique(2), unique(3)]),
        json!([unique(1), unique(1), unique(3)]),
        json!([unique(1), unique(3), unique(5)]),
        json!([unique(1), rename(1), unique(3)]),
        json!([unique(1), unique(3), rename(2)]),
        json!([unique(1),unique(3),{"op":"edit_objects","targets":[{"id":ids[1]},{"id":ids[1]}],
            "edit":{"op":"rename","names":["A","B"]}}]),
        json!([unique(1),unique(3),{"op":"translate","target":{"id":ids[1]},"delta":[100,0,0]}]),
    ] {
        let req = regroup_request(&d, steps);
        reject(&mut d, req, pick.clone(), vec![], vec![0], vec![]);
    }
    for (g, m, l) in [
        (vec![], vec![], vec![]),
        (vec![1, 1], vec![0], vec![]),
        (vec![], vec![2, 2], vec![0]),
        (vec![], vec![1], vec![1, 1]),
        (vec![4], vec![], vec![]),
        (vec![], vec![4], vec![]),
        (vec![], vec![], vec![2]),
    ] {
        reject(&mut d, base.clone(), pick.clone(), g, m, l);
    }
    for bad in [
        "overlap",
        "duplicate",
        "partial",
        "unknown",
        "vertex",
        "edge",
        "face",
        "repeated",
    ] {
        let mut invalid = pick.clone();
        let mut elems = invalid.parts.remove(&ids[0]).unwrap();
        match bad {
            "overlap" => invalid.whole.push(ids[0].clone()),
            "duplicate" => invalid.whole.push(ids[5].clone()),
            "partial" => {
                invalid.whole.retain(|id| id != &ids[1]);
                invalid.parts.insert(ids[1].clone(), elems.clone());
            }
            "unknown" => invalid.whole.push("missing".into()),
            "vertex" => {
                elems[0].kind = ElementKind::Vertex;
                elems[0].index = 4; // A rectangle has four public vertex rows.
            }
            "edge" => elems[0].index = 4,
            "face" => elems[1].index = 1,
            _ => elems.push(elems[0]),
        }
        invalid.parts.insert(ids[0].clone(), elems);
        reject(&mut d, base.clone(), invalid, vec![0], vec![], vec![]);
    }
    let mut preview = base.clone();
    preview.action = formo_api::Action::Preview;
    reject(&mut d, preview, pick.clone(), vec![0], vec![], vec![]);
    let mut missing = base.clone();
    missing.base = None;
    reject(&mut d, missing, pick.clone(), vec![0], vec![], vec![]);
    for block in [
        json!({"op":"edit_objects","targets":[{"id":ids[0]}],"edit":{"op":"set_hidden","hidden":true}}),
        json!({"op":"edit_objects","targets":[{"id":ids[5]}],"edit":{"op":"set_locked","locked":true}}),
        json!({"op":"set_layer_state","name":"Notes","visible":false}),
        json!({"op":"set_layer_state","name":"Notes","locked":true}),
    ] {
        ok(&mut d, "apply", json!([block]));
        let req = regroup_request(&d, command.clone());
        reject(&mut d, req, pick.clone(), vec![0], vec![1], vec![1]);
        ok(&mut d, "undo", json!([]));
        assert_eq!(saved(&d), before);
        reject(&mut d, base.clone(), pick.clone(), vec![0], vec![], vec![]);
    }
    // An ordinary unannotated transaction cannot acquire this selection.
    let ordinary = ungroup_gesture(&mut d, command);
    assert!(ordinary.ok, "{ordinary:?}");
    assert!(d
        .make_unique_rows_with_annotations(&ordinary.events[0], &[])
        .is_none());
    let undo = execute(&mut d, Access::OWNER, "undo", json!([]));
    assert!(d
        .make_unique_rows_with_annotations(&undo.events[0], &[])
        .is_none());
    assert_eq!(saved(&d), before);
}

fn unique_vertex_scene() -> (Document, Vec<String>, String) {
    let (mut d, ids, _) = unique_panel_selection();
    // First-use vertex order is 4, 5, 3, 0, 1, 2 in the input point table.
    // Only edge 3 is pickable, so its two ends have public indices 4 and 5.
    let made = execute(
        &mut d,
        Access::OWNER,
        "apply",
        json!([
            {"op":"define_layer","name":"Outline"},
            {"op":"build_mesh","mesh":{
                "points":[[0,4000,0],[1000,4000,0],[1000,5000,0],[0,5000,0],[2000,4000,0],[2000,5000,0]],
                "edges":[[4,5],[3,0],[0,1],[1,2],[2,3]],"faces":[[[0,1,2,3]]],
                "hidden":[1,2],"soft":[0,4]},
                "attributes":{"edges":[{"edge":3,"layer":"Outline"}]}}
        ]),
    );
    assert!(made.ok, "{made:?}");
    let loose = made.events[0].changes.created[0].clone();
    let target = json!({"id":loose});
    let data = ok(
        &mut d,
        "query",
        json!([{"op":"read_meshes","targets":[target]}]),
    );
    let mesh = &data["results"][0];
    assert_eq!(mesh["definitions"][0]["edges"][3], json!([4, 5]));
    ok(
        &mut d,
        "apply",
        json!([{"op":"add_dimension","target":target,
        "binding":{"kind":"vertices","expected":mesh["instances"][0]["handle"],"vertices":[4,5]},
        "offset":[200,0,0]}]),
    );
    (d, ids, loose)
}

#[test]
fn unique_vertex_restores_the_original_index_alone_or_with_edges_and_faces() {
    let (mut d, ids, loose) = unique_vertex_scene();
    let before = saved(&d);
    let measures = lines(&mut d);
    for mixed in [false, true] {
        let mut d = Document::from_fm(&before).unwrap();
        let mut pick = formo_core::model::CopiedSelection::default();
        pick.whole.push(ids[3].clone());
        let (g, m, l, rows) = if mixed {
            (
                vec![],
                vec![4, 2],
                vec![1],
                json!([
                    {"kind":"vertex","index":5},{"kind":"face","index":0},
                    {"kind":"edge","index":3},{"kind":"vertex","index":4}
                ]),
            )
        } else {
            (
                vec![0],
                vec![],
                vec![],
                json!([{"kind":"vertex","index":4}]),
            )
        };
        pick.parts
            .insert(loose.clone(), serde_json::from_value(rows).unwrap());
        let req = regroup_request(&d, json!([{"op":"make_unique","target":{"id":ids[3]}}]));
        let made =
            d.execute_make_unique_gesture(req, pick.clone(), g.clone(), m.clone(), l.clone());
        assert!(made.ok && made.events.len() == 1, "{made:?}");
        let check = |d: &Document, event: &formo_api::Event| {
            let (sel, guides, dims, labels) =
                d.make_unique_rows_with_annotations(event, &[]).unwrap();
            assert_eq!(sel.whole, pick.whole);
            assert_eq!(sel.parts, pick.parts);
            assert_eq!(guides, g);
            assert_eq!(dims, m);
            assert_eq!(labels, l);
        };
        check(&d, &made.events[0]);
        let after = saved(&d);
        let mut reopened = Document::from_fm(&after).unwrap();
        assert_eq!(lines(&mut reopened), measures);
        let file: Value = serde_json::from_slice(&after).unwrap();
        let groups = &file["scene"]["groups"];
        assert_eq!(groups[1]["proto"], groups[2]["proto"]);
        assert_eq!(groups[1]["proto"], groups[4]["proto"]);
        assert_ne!(groups[1]["proto"], groups[3]["proto"]);
        let inspect = |d: &mut Document| {
            ok(
                d,
                "query",
                json!([
                    {"op":"read_meshes","targets":[{"id":loose}]}
                ]),
            )["results"][0]["definitions"][0]
                .clone()
        };
        let mut original = Document::from_fm(&before).unwrap();
        assert_eq!(inspect(&mut reopened), inspect(&mut original));
        let undo = execute(&mut d, Access::OWNER, "undo", json!([]));
        check(&d, &undo.events[0]);
        assert_eq!(saved(&d), before);
        let redo = execute(&mut d, Access::OWNER, "redo", json!([]));
        check(&d, &redo.events[0]);
        assert_eq!(saved(&d), after);
    }
}

#[test]
fn unique_vertex_rejects_hidden_soft_duplicate_or_blocked_grips_without_history() {
    use formo_api::{Element, ElementKind};
    let (mut d, ids, loose) = unique_vertex_scene();
    let before = saved(&d);
    let refuse = |d: &mut Document, indices: &[usize]| {
        let status = d.status();
        let original = d.export_fm();
        let mut pick = formo_core::model::CopiedSelection::default();
        pick.whole.push(ids[3].clone());
        pick.parts.insert(
            loose.clone(),
            indices
                .iter()
                .map(|&index| Element {
                    kind: ElementKind::Vertex,
                    index,
                })
                .collect(),
        );
        let req = regroup_request(d, json!([{"op":"make_unique","target":{"id":ids[3]}}]));
        let fail = d.execute_make_unique_gesture(req, pick, vec![0], vec![], vec![]);
        assert!(!fail.ok && fail.events.is_empty(), "{indices:?}: {fail:?}");
        assert_eq!(d.status(), status);
        assert_eq!(d.export_fm(), original);
    };
    // Soft wire, soft/hidden junction, fully hidden corner on a visible
    // face, and invalid or duplicate indices alongside one valid point.
    for bad in [0, 1, 2, 3, 4, 6, usize::MAX] {
        refuse(&mut d, &[4, bad]);
    }
    for block in [
        json!({"op":"set_layer_state","name":"Outline","locked":true}),
        json!({"op":"set_layer_state","name":"Outline","visible":false}),
        json!({"op":"edit_objects","targets":[{"id":loose}],"edit":{"op":"set_locked","locked":true}}),
        json!({"op":"edit_objects","targets":[{"id":loose}],"edit":{"op":"set_hidden","hidden":true}}),
    ] {
        ok(&mut d, "apply", json!([block]));
        refuse(&mut d, &[4]);
        ok(&mut d, "undo", json!([]));
        assert_eq!(saved(&d), before);
    }
}

#[test]
fn mixed_replace_transfers_only_selected_families_and_keeps_the_last_definition() {
    let (mut d, mut ids, mut pick) = unique_panel_selection();
    let made = execute(
        &mut d,
        Access::OWNER,
        "apply",
        json!([
            {"op":"rectangle","name":"Solo","as":"solo","origin":[11000,0,0],"size":[800,900]},
            {"op":"make_component","target":{"ref":"solo"}},
            {"op":"paint","target":{"ref":"solo"},"material":"Clay"},
            {"op":"edit_objects","targets":[{"ref":"solo"}],"edit":{"op":"assign_layer","layer":"Notes"}},
            {"op":"rectangle","name":"New","as":"new","origin":[13000,0,0],"size":[1200,2000]},
            {"op":"make_component","target":{"ref":"new"}},
            {"op":"instance","target":{"ref":"new"},"origin":[15000,0,0]}
        ]),
    );
    assert!(made.ok, "{made:?}");
    ids.extend(made.events[0].changes.created.iter().cloned());
    // Replace the first panel and the last Solo. Instance 8 already belongs
    // to New. The ordinary group and loose elements are only companions.
    let targets = [ids[1].clone(), ids[6].clone(), ids[8].clone()];
    pick.whole = vec![
        ids[6].clone(),
        ids[5].clone(),
        ids[8].clone(),
        ids[1].clone(),
    ];
    pick.parts
        .get_mut(&ids[0])
        .unwrap()
        .push(formo_api::Element {
            kind: formo_api::ElementKind::Vertex,
            index: 1,
        });
    let dimensions = lines(&mut d);
    let before = saved(&d);
    let result = d.replace_components_with_selection(
        &d.status().revision,
        &targets,
        &ids[7],
        pick.clone(),
        vec![3, 0],
        vec![3, 1],
        vec![1, 0],
    );
    assert!(result.ok && result.events.len() == 1, "{result:?}");
    let check = |d: &Document, event: &formo_api::Event| {
        let (sel, g, m, l) = d.replacement_rows_with_annotations(event, &[]).unwrap();
        assert_eq!(sel.whole, pick.whole);
        assert_eq!(sel.parts, pick.parts);
        assert_eq!((g, m, l), (vec![3, 0], vec![3, 1], vec![1, 0]));
        assert!(d
            .replacement_rows_with_annotations(event, &ids[5..6])
            .is_none());
        let mut forged = event.clone();
        forged.replay_of = Some("wrong".into());
        assert!(d.replacement_rows_with_annotations(&forged, &[]).is_none());
        let foreign = serde_json::from_value(json!(event)).unwrap();
        assert!(d.replacement_rows_with_annotations(&foreign, &[]).is_none());
    };
    check(&d, &result.events[0]);
    let after = saved(&d);
    let a: Value = serde_json::from_slice(&before).unwrap();
    let b: Value = serde_json::from_slice(&after).unwrap();
    let (prior, rows) = (&a["scene"]["groups"], &b["scene"]["groups"]);
    for i in [1usize, 6] {
        assert_eq!(rows[i]["name"], "New");
        assert_eq!(rows[i]["proto"], rows[7]["proto"]);
        for key in ["uid", "material", "layer", "xform"] {
            assert_eq!(rows[i][key], prior[i][key]);
        }
    }
    assert_eq!(rows[6]["layer"], "Notes");
    assert_eq!(rows[6]["material"]["mat"], "Clay");
    assert_eq!(rows[8]["proto"], rows[7]["proto"]);
    assert_eq!(rows[8]["name"], prior[8]["name"]);
    assert_eq!(rows[2]["proto"], rows[3]["proto"]);
    assert_eq!(rows[2]["proto"], rows[4]["proto"]);
    assert_ne!(rows[2]["proto"], rows[7]["proto"]);
    assert_eq!(rows[0], prior[0]);
    assert_eq!(a["scene"]["protos"][0], b["scene"]["protos"][0]);
    assert_eq!(
        rows[5]["children"][0]["uid"],
        prior[5]["children"][0]["uid"]
    );
    for key in ["guides", "guide_circles", "text_labels"] {
        assert_eq!(a["scene"][key], b["scene"][key]);
    }
    let mut reopened = Document::from_fm(&after).unwrap();
    assert_eq!(lines(&mut reopened), dimensions);
    assert!(reopened
        .replacement_rows_with_annotations(&result.events[0], &[])
        .is_none());
    let key = b["scene"]["kept_components"][0]["uid"].as_str().unwrap();
    assert_eq!(
        reopened.kept_components().collect::<Vec<_>>(),
        [(key, "Solo", true)]
    );
    let mut local = pick.clone();
    local.whole = vec![ids[6].clone()];
    let restore = reopened.replace_components_with_selection(
        &reopened.status().revision,
        &ids[6..7],
        key,
        local.clone(),
        vec![],
        vec![],
        vec![],
    );
    assert!(restore.ok, "{restore:?}");
    let (selected, g, m, l) = reopened
        .replacement_rows_with_annotations(&restore.events[0], &[])
        .unwrap();
    assert_eq!(selected.whole, local.whole);
    assert_eq!(selected.parts, local.parts);
    assert!(g.is_empty() && m.is_empty() && l.is_empty());
    assert_eq!(reopened.kept_components().count(), 0);
    assert_eq!(items(&mut reopened)[6]["name"], "Solo");
    ok(&mut reopened, "undo", json!([]));
    assert_eq!(saved(&reopened), after);
    let undo = execute(&mut d, Access::OWNER, "undo", json!([]));
    check(&d, &undo.events[0]);
    assert!(d
        .replacement_rows_with_annotations(&result.events[0], &[])
        .is_none());
    assert_eq!(saved(&d), before);
    let redo = execute(&mut d, Access::OWNER, "redo", json!([]));
    check(&d, &redo.events[0]);
    assert_eq!(saved(&d), after);
}

#[test]
fn mixed_replace_checks_target_membership_references_rows_and_revision_before_writing() {
    let (mut d, ids, mut pick) = unique_panel_selection();
    let stale = d.status().revision;
    ok(
        &mut d,
        "apply",
        json!([{"op":"make_unique","target":{"id":ids[2]}}]),
    );
    let before = saved(&d);
    let source = &ids[2];
    let target = &ids[1..2];
    pick.whole = target.to_vec();
    let mut only = pick.clone();
    only.parts.clear();
    let reject = |d: &mut Document, base: &str, targets: &[String], geometry, g, m, l| {
        let status = d.status();
        let original = d.export_fm();
        let bad = d.replace_components_with_selection(base, targets, source, geometry, g, m, l);
        assert!(
            !bad.ok && bad.events.is_empty() && bad.results.is_empty(),
            "{bad:?}"
        );
        assert_eq!(d.status(), status);
        assert_eq!(d.export_fm(), original);
        bad.error.unwrap().code
    };
    let rev = d.status().revision;
    reject(
        &mut d,
        &stale,
        target,
        pick.clone(),
        vec![0],
        vec![],
        vec![],
    );
    reject(&mut d, &rev, target, only.clone(), vec![], vec![], vec![]);
    for targets in [
        vec![ids[3].clone()],
        vec![ids[1].clone(); 2],
        vec![ids[5].clone()],
        vec![],
    ] {
        reject(
            &mut d,
            &rev,
            &targets,
            pick.clone(),
            vec![1],
            vec![],
            vec![],
        );
    }
    let mut bound = pick.clone();
    bound.whole.push(ids[3].clone());
    for dims in [vec![2], vec![]] {
        assert_eq!(
            reject(
                &mut d,
                &rev,
                &bound.whole,
                bound.clone(),
                vec![1],
                dims,
                vec![]
            ),
            "dimension_in_use"
        );
    }
    let mut same = pick.clone();
    same.whole = vec![source.clone()];
    assert_eq!(
        reject(
            &mut d,
            &rev,
            &same.whole,
            same.clone(),
            vec![1],
            vec![],
            vec![]
        ),
        "same_component"
    );
    for (g, m, l) in [
        (vec![1, 1], vec![], vec![]),
        (vec![4], vec![], vec![]),
        (vec![], vec![3, 3], vec![]),
        (vec![], vec![4], vec![]),
        (vec![], vec![], vec![0, 0]),
        (vec![], vec![], vec![2]),
    ] {
        reject(&mut d, &rev, target, pick.clone(), g, m, l);
    }
    for index in [0, 1, 2] {
        let mut bad = pick.clone();
        match index {
            0 => bad.whole.push(ids[0].clone()),
            1 => bad.parts.get_mut(&ids[0]).unwrap()[0].index = 4,
            _ => {
                bad.parts
                    .insert(ids[1].clone(), pick.parts[&ids[0]].clone());
            }
        }
        reject(&mut d, &rev, target, bad, vec![0], vec![], vec![]);
    }
    for block in [
        json!({"op":"set_layer_state","name":"Notes","locked":true}),
        json!({"op":"edit_objects","targets":[{"id":ids[0]}],"edit":{"op":"set_hidden","hidden":true}}),
        json!({"op":"set_document_data","plugin":"fixture","value":{"tag":"Keep"},
            "schema":{"to":{"version":1,"objects":[{"id":ids[1]}]}}}),
    ] {
        ok(&mut d, "apply", json!([block]));
        let base = d.status().revision;
        reject(
            &mut d,
            &base,
            target,
            pick.clone(),
            vec![],
            vec![1],
            vec![1],
        );
        ok(&mut d, "undo", json!([]));
        assert_eq!(saved(&d), before);
    }
    for (group, g, m, l) in [
        (true, vec![], vec![], vec![]),
        (false, vec![2], vec![], vec![]),
        (false, vec![], vec![2], vec![]),
        (false, vec![], vec![], vec![1]),
    ] {
        let mut rows = only.clone();
        if group {
            rows.whole.push(ids[5].clone());
        }
        let r = d.replace_components_with_selection(
            &d.status().revision,
            target,
            source,
            rows.clone(),
            g.clone(),
            m.clone(),
            l.clone(),
        );
        assert!(r.ok && r.events.len() == 1, "{r:?}");
        let (sel, guides, dims, labels) = d
            .replacement_rows_with_annotations(&r.events[0], &[])
            .unwrap();
        assert_eq!(sel.whole, rows.whole);
        assert!(sel.parts.is_empty());
        assert_eq!((guides, dims, labels), (g, m, l));
        ok(&mut d, "undo", json!([]));
        assert_eq!(saved(&d), before);
    }
    let ordinary = d.replace_components(&d.status().revision, target, source);
    assert!(ordinary.ok, "{ordinary:?}");
    assert!(d
        .replacement_rows_with_annotations(&ordinary.events[0], &[])
        .is_none());
}

#[test]
fn mixed_replace_excludes_picture_components_and_picture_companions() {
    for component in [true, false] {
        let (mut d, ids, mut pick) = unique_panel_selection();
        ok(
            &mut d,
            "apply",
            json!([{"op":"make_unique","target":{"id":ids[2]}}]),
        );
        let placed = ungroup_gesture(
            &mut d,
            json!([{"op":"place_reference_image","name":"Survey",
            "origin":[12000,0,0],"u":[1000,0,0],"v":[0,500,0],
            "image":{"pixels":[2,1],"metres":[1,0.5],"rgba":"/wAAfwAA/wA="}}]),
        );
        assert!(placed.ok, "{placed:?}");
        let mut step = json!({"op":"group_reference_image","material":"Survey"});
        if component {
            step["component"] = json!("Facade");
        }
        let grouped = ungroup_gesture(&mut d, json!([step]));
        assert!(grouped.ok, "{grouped:?}");
        let image = &grouped.events[0].changes.created[0];
        let original = saved(&d);
        let status = d.status();
        let mut cases = vec![(&ids[1], &ids[2], vec![ids[1].clone(), image.clone()])];
        if component {
            cases.push((image, &ids[2], vec![image.clone()]));
            cases.push((&ids[1], image, vec![ids[1].clone()]));
        }
        for (target, source, whole) in cases {
            pick.whole = whole;
            let bad = d.replace_components_with_selection(
                &status.revision,
                std::slice::from_ref(target),
                source,
                pick.clone(),
                vec![0],
                vec![],
                vec![],
            );
            assert!(!bad.ok && bad.events.is_empty(), "{bad:?}");
            assert_eq!(d.status(), status);
            assert_eq!(d.export_fm(), original);
        }
    }
}

fn painted_panel_selection() -> (Document, Vec<String>, formo_core::model::CopiedSelection) {
    use formo_api::{Element, ElementKind};
    let (mut d, ids, mut pick) = unique_panel_selection();
    pick.whole.truncate(2); // One placed instance and the ordinary group.
    for (name, rgba) in [("Brick", "/wAA/wAA//8="), ("Stone", "/wAAfwAA/wA=")] {
        let paint = ungroup_gesture(
            &mut d,
            json!([
                {"op":"define_material","name":name,"rgb":[42,120,85]},
                {"op":"set_material_texture","name":name,"image":{"pixels":[2,1],"metres":[0.8,0.4],"rgba":rgba}}
            ]),
        );
        assert!(paint.ok, "{paint:?}");
    }
    let added = execute(
        &mut d,
        Access::OWNER,
        "apply",
        json!([
            {"op":"build_mesh","mesh":{
                "points":[[0,3000,0],[1000,3000,0],[1000,4000,0],[0,4000,0]],
                "edges":[[0,1],[1,2],[2,3],[3,0]],"soft":[2],"faces":[[[0,1,2,3]]]},
                "attributes":{"edges":[{"edge":0,"material":"Clay"},{"edge":1,"layer":"Notes"}],
                    "faces":[{"face":0,"material":"Brick","back_material":"Stone"}]}}
        ]),
    );
    assert!(added.ok, "{added:?}");
    let panel = &added.events[0].changes.created[0];
    let target = json!({"id":panel});
    for (back, material, uvw) in [
        (false, "Brick", [1., 0.25, 0., 0.25, 0., 2., 0., -0.125]),
        (true, "Stone", [0., 1., 0., 0.125, -1., 0., 0., 0.]),
    ] {
        let h = family_group_handle(&mut d, target.clone());
        let placed = ungroup_gesture(
            &mut d,
            json!([{"op":"edit_topology","target":target,"expected":h,
            "edit":{"kind":"position_texture","face":0,"back":back,"material":material,"uvw":uvw}}]),
        );
        assert!(placed.ok, "{placed:?}");
    }
    ok(
        &mut d,
        "apply",
        json!([{"op":"add_dimension","target":target,
        "binding":{"kind":"span","axis":"x"},"offset":[0,-250,0]}]),
    );
    pick.parts.insert(
        panel.clone(),
        vec![
            Element {
                kind: ElementKind::Face,
                index: 0,
            },
            Element {
                kind: ElementKind::Edge,
                index: 0,
            },
        ],
    );
    (d, ids, pick)
}

fn set_stored_layer(item: &mut Value, layer: Option<&str>) {
    if let Some(name) = layer {
        item["layer"] = json!(name);
    } else {
        item.as_object_mut().unwrap().remove("layer");
    }
}

fn check_panel_layer(old: &Value, scene: &Value, layer: Option<&str>, with_seam: bool) {
    let mut groups = old["groups"].clone();
    let mut meshes = old["protos"].clone();
    for i in [3usize, 5] {
        set_stored_layer(&mut groups[i], layer);
    }
    for (i, edge) in [(0usize, 2usize), (6, 0)] {
        let mesh = &mut meshes[groups[i]["proto"].as_u64().unwrap() as usize];
        set_stored_layer(&mut mesh["edges"][edge], layer);
        set_stored_layer(&mut mesh["faces"][0], layer);
    }
    if with_seam {
        let mesh = &mut meshes[groups[7]["proto"].as_u64().unwrap() as usize];
        set_stored_layer(&mut mesh["edges"][4], layer);
    }
    let face = &meshes[groups[6]["proto"].as_u64().unwrap() as usize]["faces"][0];
    assert!(face["front_uv"].is_array() && face["back_uv"].is_array());
    assert_eq!(scene["protos"], meshes);
    // Attribute edits can append topology history on the edited
    // roots. Their placements, group membership and all other records stay put.
    let mut actual = scene["groups"].clone();
    for i in [0usize, 6].into_iter().chain(with_seam.then_some(7)) {
        for rows in [&mut actual, &mut groups] {
            rows[i].as_object_mut().unwrap().remove("ext");
        }
    }
    assert_eq!(actual, groups);
    assert_eq!(groups[1]["proto"], groups[3]["proto"]);
}

#[test]
fn selection_layer_keeps_both_uv_maps_bound_endpoints_and_shared_placements() {
    use formo_api::EventTopic;
    let (mut d, ids, pick) = painted_panel_selection();
    let before = saved(&d);
    let original: Value = serde_json::from_slice(&before).unwrap();
    let old = &original["scene"];
    let check_selection = |d: &Document, e: &formo_api::Event| {
        let sel = d.selection_layer_rows(e, &[]).unwrap();
        assert_eq!(sel.whole, pick.whole);
        assert_eq!(sel.parts, pick.parts);
        assert!(d.selection_layer_rows(e, &ids[5..6]).is_none());
        let foreign = serde_json::from_value(json!(e)).unwrap();
        assert!(d.selection_layer_rows(&foreign, &[]).is_none());
    };
    let check_file = |data: &[u8], layer: Option<&str>| {
        let file: Value = serde_json::from_slice(data).unwrap();
        let scene = &file["scene"];
        for key in [
            "material_images",
            "materials",
            "dimensions",
            "guides",
            "guide_circles",
            "text_labels",
            "active_layer",
        ] {
            assert_eq!(scene[key], old[key], "{key}");
        }
        check_panel_layer(old, scene, layer, false);
    };
    let done = d.assign_selection_layer(&d.status().revision, pick.clone(), "Finish", true);
    assert!(done.ok && done.events.len() == 1, "{done:?}");
    let event = &done.events[0];
    assert_eq!(event.changes.layers_added, ["Finish"]);
    assert!(event.changes.topics.contains(&EventTopic::Layers));
    check_selection(&d, event);
    let after = saved(&d);
    check_file(&after, Some("Finish"));
    let undo = execute(&mut d, Access::OWNER, "undo", json!([]));
    check_selection(&d, &undo.events[0]);
    assert_eq!(saved(&d), before);
    assert!(d.selection_layer_rows(event, &[]).is_none());
    let redo = execute(&mut d, Access::OWNER, "redo", json!([]));
    check_selection(&d, &redo.events[0]);
    assert_eq!(saved(&d), after);
    let mut reopened = Document::from_fm(&after).unwrap();
    assert!(reopened
        .selection_layer_rows(&redo.events[0], &[])
        .is_none());
    let reset = reopened.assign_selection_layer(
        &reopened.status().revision,
        pick.clone(),
        "Layer 0",
        false,
    );
    assert!(reset.ok && reset.events.len() == 1, "{reset:?}");
    check_selection(&reopened, &reset.events[0]);
    check_file(&saved(&reopened), None);
    ok(&mut reopened, "undo", json!([]));
    assert_eq!(saved(&reopened), after);
}

fn member_layer_fixture() -> (Document, Vec<String>, formo_core::model::CopiedSelection) {
    let (mut d, _, pick) = painted_panel_selection();
    let rows: Vec<_> = pick.whole.iter().chain(pick.parts.keys()).collect();
    let grouped = ungroup_gesture(&mut d, group(json!(rows)));
    assert!(grouped.ok, "{grouped:?}");
    let path = grouped.events[0].changes.created.clone();
    assert_eq!(path.len(), 1);
    (d, path, pick)
}

#[test]
fn member_selection_layer_preserves_sibling_instances_uvs_dimensions_and_history() {
    let (mut d, path, pick) = member_layer_fixture();
    let before = saved(&d);
    let current = d.status().revision;
    let changed = d.assign_member_selection_layer(&current, &path, pick.clone(), "Finish", true);
    assert!(changed.ok && changed.events.len() == 1, "{changed:?}");
    let verify = |doc: &Document, event: &formo_api::Event| {
        let c = &event.changes;
        assert_eq!(c.updated, path);
        assert!(c.topics.contains(&formo_api::EventTopic::Layers));
        let members = c.members.as_ref().unwrap();
        assert_eq!(members.path, path);
        let mut actual = members.updated.clone();
        let mut expected: Vec<_> = pick.whole.iter().chain(pick.parts.keys()).cloned().collect();
        actual.sort();
        expected.sort();
        assert_eq!(actual, expected);
        let rows = doc.selection_layer_rows(event, &path).unwrap();
        assert_eq!(rows.parts, pick.parts);
        assert_eq!(rows.whole, pick.whole);
        assert!(doc.selection_layer_rows(event, &[]).is_none());
        assert!(doc.selection_layer_rows(event, &pick.whole[..1]).is_none());
        let foreign = serde_json::from_value(json!(event)).unwrap();
        assert!(doc.selection_layer_rows(&foreign, &path).is_none());
    };
    let event = &changed.events[0];
    verify(&d, event);
    assert_eq!(event.changes.layers_added, ["Finish"]);
    let after = saved(&d);
    let mut old: Value = serde_json::from_slice(&before).unwrap();
    let new: Value = serde_json::from_slice(&after).unwrap();
    let mut expected = old["scene"]["protos"].clone();
    {
        let parent = old["scene"]["groups"].as_array_mut().unwrap()
            .iter_mut().find(|g| g["uid"] == path[0]).unwrap();
        for child in parent["children"].as_array_mut().unwrap() {
            let id = child["uid"].as_str().unwrap().to_owned();
            if pick.whole.contains(&id) {
                set_stored_layer(child, Some("Finish"));
            } else {
                let mesh = &mut expected[child["proto"].as_u64().unwrap() as usize];
                for row in &pick.parts[&id] {
                    let key = if row.kind == formo_api::ElementKind::Edge { "edges" } else { "faces" };
                    set_stored_layer(&mut mesh[key][row.index], Some("Finish"));
                }
            }
        }
    }
    assert_eq!(new["scene"]["protos"], expected);
    for key in ["dimensions", "materials", "material_images", "active_layer", "guides", "text_labels"] {
        assert_eq!(new["scene"][key], old["scene"][key], "{key}");
    }
    let mut actual = new["scene"]["groups"].clone();
    for groups in [&mut old["scene"]["groups"], &mut actual] {
        let parent = groups.as_array_mut().unwrap().iter_mut().find(|g| g["uid"] == path[0]).unwrap();
        for child in parent["children"].as_array_mut().unwrap() {
            if pick.parts.contains_key(child["uid"].as_str().unwrap()) {
                child.as_object_mut().unwrap().remove("ext");
            }
        }
    }
    assert_eq!(actual, old["scene"]["groups"]);
    let undo = execute(&mut d, Access::OWNER, "undo", json!([]));
    verify(&d, &undo.events[0]);
    assert_eq!(undo.events[0].changes.layers_removed, ["Finish"]);
    assert_eq!(saved(&d), before);
    assert!(d.selection_layer_rows(event, &path).is_none());
    let redo = execute(&mut d, Access::OWNER, "redo", json!([]));
    verify(&d, &redo.events[0]);
    assert_eq!(redo.events[0].changes.layers_added, ["Finish"]);
    assert_eq!(saved(&d), after);
    let mut reopened = Document::from_fm(&after).unwrap();
    assert!(reopened.selection_layer_rows(&redo.events[0], &path).is_none());
    let reset = reopened.assign_member_selection_layer(
        &reopened.status().revision, &path, pick, "Layer 0", false,
    );
    assert!(reset.ok && reset.events.len() == 1, "{reset:?}");
    saved(&reopened);
}

#[test]
fn member_selection_layer_partial_only_binds_the_full_rotated_group_path() {
    let (mut d, ids) = guided_panels();
    let inner = ungroup_gesture(&mut d, group(ids.clone())).events[0].changes.created[0].clone();
    let outer = ungroup_gesture(&mut d, group(json!([inner]))).events[0].changes.created[0].clone();
    ok(&mut d, "apply", json!([{
        "op":"rotate","target":{"id":outer},"axis":"z","degrees":90,"pivot":[0,0,0]
    }]));
    let path = [outer, inner];
    let pick = formo_core::model::CopiedSelection {
        parts: [
            (ids[0].as_str().unwrap().to_owned(), vec![formo_api::Element {
                kind: formo_api::ElementKind::Face, index: 0,
            }]),
            (ids[1].as_str().unwrap().to_owned(), vec![formo_api::Element {
                kind: formo_api::ElementKind::Edge, index: 1,
            }]),
        ].into(),
        ..Default::default()
    };
    let before = saved(&d);
    let base = d.status().revision;
    let wrong = d.assign_member_selection_layer(&base, &path[..1], pick.clone(), "Panel", true);
    assert!(!wrong.ok && wrong.events.is_empty());
    assert_eq!(saved(&d), before);
    let changed = d.assign_member_selection_layer(&base, &path, pick.clone(), "Panel", true);
    assert!(changed.ok && changed.events.len() == 1, "{changed:?}");
    let event = &changed.events[0];
    assert_eq!(event.changes.updated, path[..1]);
    let members = event.changes.members.as_ref().unwrap();
    assert_eq!(members.path, path);
    assert_eq!(members.updated.len(), 2);
    assert!(pick.parts.keys().all(|id| members.updated.contains(id)));
    assert_eq!(d.selection_layer_rows(event, &path).unwrap().parts, pick.parts);
    assert!(d.selection_layer_rows(event, &path[..1]).is_none());
    let after = saved(&d);
    ok(&mut d, "undo", json!([]));
    assert_eq!(saved(&d), before);
    ok(&mut d, "redo", json!([]));
    assert_eq!(saved(&d), after);
}

#[test]
fn member_selection_layer_rechecks_skipped_rows_locks_and_exact_parent() {
    let (mut d, path, pick) = member_layer_fixture();
    let before = saved(&d);
    let base = d.status().revision;
    let assigned = d.assign_member_selection_layer(&base, &path, pick.clone(), "Notes", false);
    assert!(assigned.ok && assigned.events.len() == 1, "{assigned:?}");
    let event = &assigned.events[0];
    assert!(!event.changes.members.as_ref().unwrap().updated.contains(&pick.whole[0]));
    assert_eq!(d.selection_layer_rows(event, &path).unwrap().whole, pick.whole);
    let unchanged = d.status();
    let skip = d.assign_member_selection_layer(&unchanged.revision, &path, pick.clone(), "Notes", false);
    assert!(skip.ok && skip.events.is_empty() && skip.results.is_empty());
    assert_eq!(d.status(), unchanged);
    let stale = d.assign_member_selection_layer(&base, &path, pick.clone(), "Other", true);
    assert!(!stale.ok && stale.events.is_empty());
    ok(&mut d, "undo", json!([]));
    assert_eq!(saved(&d), before);
    let reject = |d: &mut Document, scope: &[String], rows, layer: &str, create| {
        let status = d.status();
        let bytes = d.export_fm();
        let result = d.assign_member_selection_layer(&status.revision, scope, rows, layer, create);
        assert!(!result.ok && result.events.is_empty(), "{result:?}");
        assert_eq!(d.status(), status);
        assert_eq!(d.export_fm(), bytes);
    };
    reject(&mut d, &[], pick.clone(), "Other", true);
    reject(&mut d, &path, pick.clone(), "Notes", true);
    reject(&mut d, &path, pick.clone(), "Missing", false);
    for id in &pick.whole {
        reject(&mut d, &[path[0].clone(), id.clone()], pick.clone(), "Other", true);
    }
    for bad in ["unknown", "overlap", "component", "vertex", "duplicate", "invalid"] {
        let mut changed = pick.clone();
        let id = changed.parts.keys().next().unwrap().clone();
        let rows = changed.parts.get_mut(&id).unwrap();
        match bad {
            "unknown" => changed.whole.push(path[0].clone()),
            "overlap" => changed.whole.push(id),
            "component" => {
                let copy = rows.clone();
                changed.parts.insert(changed.whole.remove(0), copy);
            }
            "vertex" => rows[0].kind = formo_api::ElementKind::Vertex,
            "duplicate" => rows.push(rows[0]),
            _ => rows[0].index = usize::MAX,
        }
        reject(&mut d, &path, changed, "Other", true);
    }
    for op in [
        json!({"op":"set_layer_state","name":"Notes","locked":true}),
        json!({"op":"set_layer_state","name":"Notes","visible":false}),
        json!({"op":"edit_objects","targets":[{"id":path[0]}],"edit":{"op":"set_locked","locked":true}}),
    ] {
        ok(&mut d, "apply", json!([op]));
        reject(&mut d, &path, pick.clone(), "Other", true);
        ok(&mut d, "undo", json!([]));
        assert_eq!(saved(&d), before);
    }
}

#[test]
fn selection_layer_skips_unchanged_rows_without_discarding_the_original_mixed_pick() {
    let (mut d, ids, pick) = unique_panel_selection();
    let before = saved(&d);
    let base = d.status().revision;
    let assigned = d.assign_selection_layer(&base, pick.clone(), "Notes", false);
    assert!(assigned.ok && assigned.events.len() == 1, "{assigned:?}");
    let event = &assigned.events[0];
    assert!(event.changes.layers_added.is_empty());
    assert!(!event.changes.updated.contains(&ids[3]));
    let selected = d.selection_layer_rows(event, &[]).unwrap();
    assert_eq!(selected.whole, pick.whole);
    assert_eq!(selected.parts, pick.parts);
    let current = d.status();
    let after = saved(&d);
    let stale = d.assign_selection_layer(&base, pick.clone(), "Notes", false);
    assert!(!stale.ok && stale.events.is_empty());
    let skip = d.assign_selection_layer(&current.revision, pick, "Notes", false);
    assert!(
        skip.ok && skip.events.is_empty() && skip.results.is_empty(),
        "{skip:?}"
    );
    assert_eq!(d.status(), current);
    assert_eq!(saved(&d), after);
    ok(&mut d, "undo", json!([]));
    assert_eq!(saved(&d), before);
    ok(&mut d, "redo", json!([]));
    assert_eq!(saved(&d), after);
}

#[test]
fn selection_layer_rejects_invalid_parts_protected_rows_and_partial_writes() {
    use formo_api::ElementKind;
    let (mut d, ids, pick) = unique_panel_selection();
    let before = saved(&d);
    let refuse = |d: &mut Document, selection, name: &str, create| {
        let status = d.status();
        let original = d.export_fm();
        let r = d.assign_selection_layer(&status.revision, selection, name, create);
        assert!(
            !r.ok && r.results.is_empty() && r.events.is_empty(),
            "{r:?}"
        );
        assert_eq!(d.status(), status);
        assert_eq!(d.export_fm(), original);
    };
    for (name, create) in [
        ("Notes", true),
        ("Layer 0", true),
        ("Missing", false),
        (" ", true),
    ] {
        refuse(&mut d, pick.clone(), name, create);
    }
    let local = &ids[0];
    for bad in [
        "vertex",
        "edge",
        "face",
        "duplicate",
        "overlap",
        "repeated",
        "partial",
        "unknown",
        "empty",
        "whole",
    ] {
        let mut p = pick.clone();
        let rows = p.parts.get_mut(local).unwrap();
        match bad {
            "vertex" => rows[0].kind = ElementKind::Vertex,
            "edge" => rows[0].index = 4,
            "face" => rows[1].index = 1,
            "duplicate" => rows.push(rows[0]),
            "overlap" => p.whole.push(local.clone()),
            "repeated" => p.whole.push(ids[5].clone()),
            "partial" => {
                p.parts.insert(ids[2].clone(), pick.parts[local].clone());
            }
            "unknown" => p.whole.push("absent".into()),
            "empty" => rows.clear(),
            _ => p.parts.clear(),
        }
        refuse(&mut d, p, "Finish", true);
    }
    for block in [
        json!({"op":"set_layer_state","name":"Notes","locked":true}),
        json!({"op":"set_layer_state","name":"Notes","visible":false}),
        json!({"op":"edit_objects","targets":[{"id":ids[5]}],"edit":{"op":"set_locked","locked":true}}),
        json!({"op":"edit_objects","targets":[{"id":local}],"edit":{"op":"set_hidden","hidden":true}}),
    ] {
        ok(&mut d, "apply", json!([block]));
        refuse(&mut d, pick.clone(), "Finish", true);
        let mut parts = pick.clone();
        parts.whole.clear();
        if block["op"] == "set_layer_state" {
            refuse(&mut d, parts, "Notes", false);
        }
        ok(&mut d, "undo", json!([]));
        assert_eq!(saved(&d), before);
    }
    for hidden in &pick.parts[local] {
        let h = family_group_handle(&mut d, json!({"id":local}));
        ok(
            &mut d,
            "apply",
            json!([{"op":"edit_topology","target":{"id":local},"expected":h,
            "edit":{"kind":"set_hidden","hidden":true,"elements":[hidden]}}]),
        );
        refuse(&mut d, pick.clone(), "Finish", true);
        ok(&mut d, "undo", json!([]));
        assert_eq!(saved(&d), before);
    }
    for text in [true, false] {
        let made = ungroup_gesture(&mut d, json!([special_group(text)]));
        assert!(made.ok, "{made:?}");
        let mut special = pick.clone();
        special
            .whole
            .push(made.events[0].changes.created[0].clone());
        refuse(&mut d, special, "Finish", true);
        ok(&mut d, "undo", json!([]));
        assert_eq!(saved(&d), before);
    }
}

#[test]
fn mixed_layer_preserves_seam_uv_placements_and_bound_dimensions_in_one_step() {
    use formo_api::EventTopic;

    let (mut d, ids, mut pick) = painted_panel_selection();
    let created = ok(
        &mut d,
        "apply",
        json!([{"op":"build_mesh","mesh":{
            "points":[[0,5500,0],[1000,5500,0],[1000,6500,0],[0,6500,0]],
            "edges":[[0,1],[1,2],[2,3],[3,0],[0,2]],"faces":[[[0,1,2]],[[0,2,3]]]},
            "attributes":{"edges":[{"edge":4,"material":"Clay"}],
                "faces":[{"face":1,"material":"Clay","double_sided":true}]}}]),
    );
    let seam = created["events"][0]["changes"]["created"][0]
        .as_str()
        .unwrap();
    pick.parts.insert(
        seam.into(),
        serde_json::from_value(json!([{"kind":"edge","index":4}])).unwrap(),
    );
    let before = saved(&d);
    let original: Value = serde_json::from_slice(&before).unwrap();
    let old = &original["scene"];
    let assign = |d: &mut Document, name: &str, create| {
        d.assign_selection_layer_with_annotations(
            &d.status().revision,
            pick.clone(),
            name,
            create,
            vec![0, 2, 3],
            vec![1, 2, 4],
            vec![0, 1],
        )
    };
    let check = |d: &Document, event: &formo_api::Event| {
        let (geometry, guides, dimensions, labels) =
            d.selection_layer_rows_with_annotations(event, &[]).unwrap();
        assert_eq!(geometry.parts, pick.parts);
        assert_eq!(geometry.whole, pick.whole);
        assert_eq!(guides, [0, 2, 3]);
        assert_eq!(dimensions, [1, 2, 4]);
        assert_eq!(labels, [0, 1]);
        assert!(d.selection_layer_rows(event, &[]).is_none());
        assert!(d
            .selection_layer_rows_with_annotations(event, &ids[5..6])
            .is_none());
        let foreign = serde_json::from_value(json!(event)).unwrap();
        assert!(d
            .selection_layer_rows_with_annotations(&foreign, &[])
            .is_none());
        for i in [2, 3, 4] {
            assert_eq!(d.dimension_bindings(i), Some([true, true]));
        }
    };
    let check_file = |data: &[u8], layer: Option<&str>| {
        let file: Value = serde_json::from_slice(data).unwrap();
        let scene = &file["scene"];
        for (key, selected) in [
            ("guides", &[0usize, 2][..]),
            ("guide_circles", &[0][..]),
            ("dimensions", &[1, 2, 4][..]),
            ("text_labels", &[0, 1][..]),
        ] {
            let mut expected = old[key].clone();
            for &slot in selected {
                set_stored_layer(&mut expected[slot], layer);
            }
            assert_eq!(scene[key], expected, "{key}");
        }
        check_panel_layer(old, scene, layer, true);
        for key in ["materials", "material_images", "active_layer"] {
            assert_eq!(scene[key], old[key]);
        }
    };
    let done = assign(&mut d, "Finish", true);
    assert!(done.ok && done.events.len() == 1, "{done:?}");
    let event = &done.events[0];
    assert_eq!(event.changes.layers_added, ["Finish"]);
    assert!(event.changes.guides_changed && event.changes.labels_changed);
    assert!(event.changes.topics.contains(&EventTopic::Dimensions));
    assert!(event.changes.topics.contains(&EventTopic::Layers));
    check(&d, event);
    let after = saved(&d);
    check_file(&after, Some("Finish"));
    let undo = execute(&mut d, Access::OWNER, "undo", json!([]));
    check(&d, &undo.events[0]);
    assert_eq!(saved(&d), before);
    assert!(d
        .selection_layer_rows_with_annotations(event, &[])
        .is_none());
    let redo = execute(&mut d, Access::OWNER, "redo", json!([]));
    check(&d, &redo.events[0]);
    assert_eq!(saved(&d), after);

    let mut reopened = Document::from_fm(&after).unwrap();
    assert!(reopened
        .selection_layer_rows_with_annotations(&redo.events[0], &[])
        .is_none());
    let reset = assign(&mut reopened, "Layer 0", false);
    assert!(reset.ok && reset.events.len() == 1, "{reset:?}");
    check(&reopened, &reset.events[0]);
    check_file(&saved(&reopened), None);
    ok(&mut reopened, "undo", json!([]));
    assert_eq!(saved(&reopened), after);
}

#[test]
fn mixed_layer_individual_rows_and_same_layer_skips_keep_exact_storage_order() {
    let (mut d, ids, _) = unique_panel_selection();
    // A measured point added after a circle precedes it in the reopened FM.
    ok(
        &mut d,
        "apply",
        json!([{"op":"add_guide","point":[500,0,0],"origin":[400,0,0]}]),
    );
    let assign = |d: &mut Document, geometry, guides, dimensions, labels| {
        d.assign_selection_layer_with_annotations(
            &d.status().revision,
            geometry,
            "Notes",
            false,
            guides,
            dimensions,
            labels,
        )
    };
    let start = saved(&d);
    for (guides, dims, labels, key, slot) in [
        (vec![4], vec![], vec![], "guides", 3usize),
        (vec![2], vec![], vec![], "guides", 2),
        (vec![3], vec![], vec![], "guide_circles", 0),
        (vec![], vec![2], vec![], "dimensions", 2),
        (vec![], vec![], vec![0], "text_labels", 0),
    ] {
        let result = assign(
            &mut d,
            Default::default(),
            guides.clone(),
            dims.clone(),
            labels.clone(),
        );
        assert!(result.ok && result.events.len() == 1, "{result:?}");
        let event = &result.events[0];
        assert_eq!(event.changes.guides_changed, !guides.is_empty());
        assert_eq!(event.changes.labels_changed, !labels.is_empty());
        let (geom, g, m, l) = d.selection_layer_rows_with_annotations(event, &[]).unwrap();
        assert!(geom.whole.is_empty() && geom.parts.is_empty());
        assert_eq!((g, m, l), (guides, dims, labels));
        let mut expected: Value = serde_json::from_slice(&start).unwrap();
        expected["scene"][key][slot]["layer"] = json!("Notes");
        let after: Value = serde_json::from_slice(&saved(&d)).unwrap();
        assert_eq!(after, expected);
        // Even without a geometry step, undo and redo must enforce the original resource grant.
        for action in ["undo", "redo"] {
            let status = d.status();
            let data = saved(&d);
            let rejected = execute(
                &mut d,
                Access { resources: false, ..Access::OWNER },
                action,
                json!([]),
            );
            assert!(!rejected.ok && rejected.events.is_empty() && rejected.results.is_empty());
            assert_eq!(rejected.error.unwrap().code, "permission");
            assert_eq!(d.status(), status);
            assert_eq!(saved(&d), data);
            ok(&mut d, action, json!([]));
        }
        assert_eq!(serde_json::from_slice::<Value>(&saved(&d)).unwrap(), expected);
        ok(&mut d, "undo", json!([]));
        assert_eq!(saved(&d), start);
    }
    let mut reopened = Document::from_fm(&start).unwrap();
    let mixed = |d: &mut Document| {
        let geometry = formo_core::model::CopiedSelection {
            whole: vec![ids[3].clone(), ids[5].clone()],
            ..Default::default()
        };
        assign(d, geometry, vec![4], vec![0, 1], vec![1])
    };
    let done = mixed(&mut reopened);
    assert!(done.ok && done.events.len() == 1, "{done:?}");
    let event = &done.events[0];
    assert!(!event.changes.updated.contains(&ids[3]));
    assert!(!event.changes.labels_changed);
    let (geometry, g, m, l) = reopened
        .selection_layer_rows_with_annotations(event, &[])
        .unwrap();
    assert_eq!(geometry.whole, [ids[3].clone(), ids[5].clone()]);
    assert_eq!((g, m, l), (vec![4], vec![0, 1], vec![1]));
    let current = reopened.status();
    let after = saved(&reopened);
    let file: Value = serde_json::from_slice(&after).unwrap();
    assert_eq!(file["scene"]["guide_circles"][0]["layer"], "Notes");
    assert!(file["scene"]["guides"][3].get("layer").is_none());
    let skip = mixed(&mut reopened);
    assert!(
        skip.ok && skip.results.is_empty() && skip.events.is_empty(),
        "{skip:?}"
    );
    assert_eq!(reopened.status(), current);
    assert_eq!(saved(&reopened), after);
    ok(&mut reopened, "undo", json!([]));
    assert_eq!(saved(&reopened), start);
}

#[test]
fn mixed_layer_rejects_stale_unsorted_duplicate_or_protected_rows_as_a_batch() {
    let (mut d, ids, pick) = unique_panel_selection();
    let stale = d.status().revision;
    let made = d.assign_selection_layer_with_annotations(
        &stale,
        Default::default(),
        "Notes",
        false,
        vec![2],
        vec![],
        vec![],
    );
    assert!(made.ok && made.events.len() == 1, "{made:?}");
    let before = saved(&d);
    let refuse = |d: &mut Document, base: &str, geometry, name: &str, guides, dims, labels| {
        let status = d.status();
        let original = d.export_fm();
        let result = d.assign_selection_layer_with_annotations(
            base,
            geometry,
            name,
            name == "Finish",
            guides,
            dims,
            labels,
        );
        assert!(
            !result.ok && result.events.is_empty() && result.results.is_empty(),
            "{result:?}"
        );
        assert_eq!(d.status(), status);
        assert_eq!(d.export_fm(), original);
    };
    let base = d.status().revision;
    refuse(
        &mut d,
        &stale,
        pick.clone(),
        "Finish",
        vec![0],
        vec![0],
        vec![0],
    );
    for (g, m, l) in [
        (vec![], vec![], vec![]),
        (vec![1, 1], vec![0], vec![0]),
        (vec![0], vec![2, 2], vec![0]),
        (vec![0], vec![0], vec![1, 1]),
        (vec![3, 0], vec![0], vec![0]),
        (vec![0], vec![2, 0], vec![0]),
        (vec![0], vec![0], vec![1, 0]),
        (vec![0, 4], vec![0], vec![0]),
        (vec![0], vec![0, 4], vec![0]),
        (vec![0], vec![0], vec![0, usize::MAX]),
    ] {
        refuse(&mut d, &base, pick.clone(), "Finish", g, m, l);
    }
    let mut vertex = pick.clone();
    vertex.parts.get_mut(&ids[0]).unwrap()[0].kind = formo_api::ElementKind::Vertex;
    refuse(&mut d, &base, vertex, "Finish", vec![0], vec![0], vec![0]);
    let mut loose = pick.clone();
    loose.whole.clear();
    for block in [
        json!({"op":"set_layer_state","name":"Notes","locked":true}),
        json!({"op":"set_layer_state","name":"Notes","visible":false}),
    ] {
        ok(&mut d, "apply", json!([block]));
        let base = d.status().revision;
        for (name, g, m, l) in [
            ("Notes", 0, 0, 0),
            ("Finish", 2, 0, 0),
            ("Finish", 0, 1, 0),
            ("Finish", 0, 0, 1),
        ] {
            refuse(
                &mut d,
                &base,
                loose.clone(),
                name,
                vec![g],
                vec![m],
                vec![l],
            );
        }
        ok(&mut d, "undo", json!([]));
        assert_eq!(saved(&d), before);
    }
}

#[test]
fn mixed_ungroup_weld_selects_only_lifted_rows_and_restores_the_measured_peer() {
    use formo_api::{Element, ElementKind};
    use formo_core::model::CopiedSelection;

    let (mut d, ids) = annotated_panels();
    let peer = ids[1].as_str().unwrap();
    // Force the companion to survive the weld. Its selected face is not a lifted row.
    ok(
        &mut d,
        "apply",
        json!([{"op":"add_dimension","target":{"id":peer},
        "binding":{"kind":"span","axis":"x"},"offset":[0,250,0]}]),
    );
    let expected = lines(&mut d);
    let wrapped = ungroup_gesture(&mut d, group(json!([ids[0]])));
    let wrapper = &wrapped.events[0].changes.created[0];
    let original = CopiedSelection {
        whole: vec![wrapper.clone()],
        parts: [(
            peer.to_owned(),
            vec![Element {
                kind: ElementKind::Face,
                index: 0,
            }],
        )]
        .into(),
    };
    let before = saved(&d);
    let request = regroup_request(&d, ungroup(&json!(wrapper)));
    let made = d.execute_ungroup_gesture(request, original.clone());
    assert!(made.ok && made.events.len() == 1, "{made:?}");
    let event = &made.events[0];
    assert_eq!(
        json!(event.changes.reparented.as_ref().unwrap().joined),
        json!([[ids[0], peer]])
    );
    let check = |d: &Document, current: &formo_api::Event| {
        let pick = d.regroup_selection(current, &[]).unwrap();
        assert!(pick.whole.is_empty());
        assert_eq!(pick.parts.len(), 1);
        let rows = &pick.parts[peer];
        assert_eq!(rows.len(), 5);
        let indices = |kind| {
            rows.iter()
                .filter_map(|e| (e.kind == kind).then_some(e.index))
                .collect::<Vec<_>>()
        };
        assert_eq!(indices(ElementKind::Face), [1]);
        let edges = indices(ElementKind::Edge);
        assert_eq!(edges.len(), 4);
        assert_eq!(edges.iter().filter(|&&i| i < 4).count(), 1);
    };
    check(&d, event);
    let after = saved(&d);
    let mut reopened = Document::from_fm(&after).unwrap();
    assert_eq!(lines(&mut reopened), expected);
    assert!(reopened.regroup_selection(event, &[]).is_none());

    let undo = execute(&mut d, Access::OWNER, "undo", json!([]));
    assert!(undo.ok && undo.events.len() == 1, "{undo:?}");
    assert_eq!(undo.events[0].replay_of.as_ref(), Some(&event.revision));
    assert_eq!(undo.events[0].changes.as_ref(), &event.changes.inverse());
    assert!(d.regroup_selection(event, &[]).is_none());
    let prior = d.regroup_selection(&undo.events[0], &[]).unwrap();
    assert_eq!(prior.whole, original.whole);
    assert_eq!(prior.parts, original.parts);
    assert_eq!(saved(&d), before);
    let redo = execute(&mut d, Access::OWNER, "redo", json!([]));
    assert!(redo.ok && redo.events.len() == 1, "{redo:?}");
    assert_eq!(redo.events[0].replay_of.as_ref(), Some(&event.revision));
    assert_eq!(redo.events[0].changes, event.changes);
    check(&d, &redo.events[0]);
    assert_eq!(saved(&d), after);
}

#[test]
fn mixed_ungroup_member_checks_the_entire_pick_and_restores_it_only_in_its_parent() {
    use formo_api::{Element, ElementKind};
    use formo_core::model::CopiedSelection;

    let mut d = Document::default();
    let built = execute(
        &mut d,
        Access::OWNER,
        "apply",
        json!([
            {"op":"rectangle","size":[1000,1000]},
            {"op":"define_layer","name":"Trim"},
            {"op":"activate_layer","name":"Trim"},
            {"op":"rectangle","origin":[2500,0,0],"size":[1000,1000]},
            {"op":"activate_layer","name":"Layer 0"},
            {"op":"rectangle","origin":[5000,0,0],"size":[1000,1000]}
        ]),
    );
    assert!(built.ok, "{built:?}");
    let ids = &built.events[0].changes.created;
    let wrapped = ungroup_gesture(&mut d, group(json!([ids[0]])));
    let wrapper = &wrapped.events[0].changes.created[0];
    let grouped = ungroup_gesture(&mut d, group(json!([wrapper, ids[1]])));
    let path = grouped.events[0].changes.created.as_slice();
    assert_eq!(path.len(), 1);
    let steps = json!([{"op":"ungroup_member","path":path,"id":wrapper}]);
    let edge = Element {
        kind: ElementKind::Edge,
        index: 1,
    };
    let pick = |target: &str, peer: &str, elements| CopiedSelection {
        whole: vec![target.to_owned()],
        parts: [(peer.to_owned(), elements)].into(),
    };
    let original = pick(wrapper, &ids[1], vec![edge]);
    let request = regroup_request(&d, steps.clone());
    let reject_pick = |d: &mut Document, request, geometry| {
        let before = (d.status(), d.export_fm());
        let reply = d.execute_ungroup_gesture(request, geometry);
        assert!(
            !reply.ok && reply.events.is_empty() && reply.results.is_empty(),
            "{reply:?}"
        );
        assert_eq!((d.status(), d.export_fm()), before);
    };
    for invalid in [
        CopiedSelection {
            whole: vec![wrapper.clone()],
            ..Default::default()
        },
        pick(wrapper, &ids[1], vec![]),
        pick(wrapper, &ids[1], vec![edge, edge]),
        pick(
            wrapper,
            &ids[1],
            vec![
                edge,
                Element {
                    kind: ElementKind::Vertex,
                    index: 1,
                },
            ],
        ),
        pick(
            wrapper,
            &ids[1],
            vec![Element {
                kind: ElementKind::Face,
                index: 1,
            }],
        ),
        pick(&ids[0], &ids[1], vec![edge]),
        pick(wrapper, &ids[2], vec![edge]),
    ] {
        reject_pick(&mut d, request.clone(), invalid);
    }
    let unrelated = regroup_request(&d, ungroup(&json!(path[0])));
    reject_pick(&mut d, unrelated, original.clone());
    let mut unbound = request.clone();
    unbound.base = None;
    reject_pick(&mut d, unbound, original.clone());
    let mut preview = request.clone();
    preview.action = formo_api::Action::Preview;
    reject_pick(&mut d, preview, original.clone());
    ok(
        &mut d,
        "apply",
        json!([{"op":"set_layer_state","name":"Trim","locked":true}]),
    );
    let locked = regroup_request(&d, steps.clone());
    reject_pick(&mut d, locked, original.clone());
    ok(&mut d, "undo", json!([]));
    reject_pick(&mut d, request, original.clone());

    let before = saved(&d);
    let made = d.execute_ungroup_gesture(regroup_request(&d, steps), original.clone());
    assert!(made.ok && made.events.len() == 1, "{made:?}");
    let check = |d: &Document, event: &formo_api::Event| {
        assert!(d.regroup_selection(event, &[]).is_none());
        let lifted = d.regroup_selection(event, path).unwrap();
        assert_eq!(lifted.whole, &ids[..1]);
        assert!(lifted.parts.is_empty());
    };
    check(&d, &made.events[0]);
    let after = saved(&d);
    let undo = execute(&mut d, Access::OWNER, "undo", json!([]));
    assert!(undo.ok && undo.events.len() == 1, "{undo:?}");
    assert!(d.regroup_selection(&undo.events[0], &[]).is_none());
    let prior = d.regroup_selection(&undo.events[0], path).unwrap();
    assert_eq!(prior.whole, original.whole);
    assert_eq!(prior.parts, original.parts);
    assert_eq!(saved(&d), before);
    let redo = execute(&mut d, Access::OWNER, "redo", json!([]));
    assert!(redo.ok && redo.events.len() == 1, "{redo:?}");
    check(&d, &redo.events[0]);
    assert_eq!(saved(&d), after);
}

fn lock_steps(parent: Option<&str>, ids: &[String]) -> Value {
    let targets: Vec<_> = ids
        .iter()
        .map(|id| match parent {
            Some(root) => json!({"root_id":root,"path":[id]}),
            None => json!({"id":id}),
        })
        .collect();
    json!([{"op":"edit_objects","targets":targets,"edit":{"op":"set_locked","locked":true}}])
}

#[test]
fn mixed_lock_group_and_instance_leave_loose_rows_selected_and_undo_restores_the_pick() {
    for nested in [false, true] {
        let (mut d, path, pick) = if nested {
            member_layer_fixture()
        } else {
            let (d, _, pick) = painted_panel_selection();
            (d, vec![], pick)
        };
        let before = saved(&d);
        let request = regroup_request(
            &d,
            lock_steps(path.first().map(String::as_str), &pick.whole),
        );
        let made = d.execute_lock_gesture(request, pick.clone());
        assert!(made.ok && made.events.len() == 1, "{made:?}");
        let event = &made.events[0];
        let c = &event.changes;
        let mut updated = if nested {
            assert_eq!(c.updated, path);
            let members = c.members.as_ref().unwrap();
            assert_eq!(members.path, path);
            members.updated.clone()
        } else {
            assert!(c.members.is_none());
            c.updated.clone()
        };
        updated.sort();
        let mut expected_ids = pick.whole.clone();
        expected_ids.sort();
        assert_eq!(updated, expected_ids);
        let check = |d: &Document, event: &formo_api::Event, restore: bool| {
            let rows = d.regroup_selection(event, &path).unwrap();
            assert_eq!(rows.parts, pick.parts);
            if restore {
                assert_eq!(rows.whole, pick.whole);
            } else {
                assert!(rows.whole.is_empty());
            }
            let other = if nested { &[][..] } else { &pick.whole[1..] };
            assert!(d.regroup_selection(event, other).is_none());
        };
        check(&d, event, false);
        let after = saved(&d);
        let opened = Document::from_fm(&after).unwrap();
        assert!(opened.regroup_selection(event, &path).is_none());

        // No lock on a mesh owner, a shared peer or the enclosing parent.
        let mut expected: Value = serde_json::from_slice(&before).unwrap();
        let mut rows = expected["scene"]["groups"].as_array_mut().unwrap();
        if let Some(parent) = path.first() {
            let outer = rows.iter_mut().find(|g| g["uid"] == *parent).unwrap();
            rows = outer["children"].as_array_mut().unwrap();
        }
        for id in &pick.whole {
            rows.iter_mut().find(|g| g["uid"] == *id).unwrap()["locked"] = json!(true);
        }
        let written: Value = serde_json::from_slice(&after).unwrap();
        assert_eq!(written["scene"], expected["scene"]);
        let undo = execute(&mut d, Access::OWNER, "undo", json!([]));
        assert!(undo.ok && undo.events.len() == 1, "{undo:?}");
        assert_eq!(undo.events[0].changes.as_ref(), &c.inverse());
        assert!(d.regroup_selection(event, &path).is_none());
        check(&d, &undo.events[0], true);
        assert_eq!(saved(&d), before);
        let redo = execute(&mut d, Access::OWNER, "redo", json!([]));
        assert!(redo.ok && redo.events.len() == 1, "{redo:?}");
        assert_eq!(redo.events[0].changes, event.changes);
        check(&d, &redo.events[0], false);
        assert_eq!(saved(&d), after);
    }
}

#[test]
fn mixed_lock_rejects_wrong_targets_scope_revision_and_layer_without_writes() {
    let (mut d, ids, pick) = painted_panel_selection();
    let reject_pick = |d: &mut Document, request, geometry| {
        let before = (d.status(), d.export_fm());
        let reply = d.execute_lock_gesture(request, geometry);
        assert!(
            !reply.ok && reply.events.is_empty() && reply.results.is_empty(),
            "{reply:?}"
        );
        assert_eq!((d.status(), d.export_fm()), before);
    };
    let steps = lock_steps(None, &pick.whole);
    let request = regroup_request(&d, steps.clone());
    let mut unbound = request.clone();
    unbound.base = None;
    reject_pick(&mut d, unbound, pick.clone());
    let mut other = steps.clone();
    other[0]["targets"][1] = json!({"id":ids[2]});
    let unrelated = regroup_request(&d, other);
    reject_pick(&mut d, unrelated, pick.clone());
    let mut wrong = steps.clone();
    wrong[0]["edit"]["locked"] = json!(false);
    let unlock = regroup_request(&d, wrong);
    reject_pick(&mut d, unlock, pick.clone());
    let mut loose = pick.clone();
    loose.whole = vec![ids[0].clone()];
    loose.parts.remove(&ids[0]);
    let expanded = regroup_request(&d, lock_steps(None, &loose.whole));
    reject_pick(&mut d, expanded, loose);
    let mut vertex = pick.clone();
    vertex
        .parts
        .get_mut(&ids[0])
        .unwrap()
        .push(formo_api::Element {
            kind: formo_api::ElementKind::Vertex,
            index: 0,
        });
    reject_pick(&mut d, request.clone(), vertex);
    ok(
        &mut d,
        "apply",
        json!([{"op":"set_layer_state","name":"Notes","locked":true}]),
    );
    let locked = regroup_request(&d, steps);
    reject_pick(&mut d, locked, pick.clone());
    ok(&mut d, "undo", json!([]));
    reject_pick(&mut d, request, pick);

    let (mut d, path, mut pick) = member_layer_fixture();
    let added = ok(
        &mut d,
        "apply",
        json!([{"op":"rectangle","origin":[12000,0,0],"size":[1000,1000]}]),
    );
    let outside = added["events"][0]["changes"]["created"][0]
        .as_str()
        .unwrap();
    let request = regroup_request(
        &d,
        lock_steps(path.first().map(String::as_str), &pick.whole),
    );
    pick.parts.insert(
        outside.to_owned(),
        vec![formo_api::Element {
            kind: formo_api::ElementKind::Face,
            index: 0,
        }],
    );
    reject_pick(&mut d, request, pick);
}
