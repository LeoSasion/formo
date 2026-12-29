// SPDX-License-Identifier: GPL-3.0-or-later
//! A single gesture may detach several direct siblings, never a whole family by accident.
use formo_api::{Action, Event, Reply, Request, Step};
use formo_core::model::{CopiedSelection, Document};
use serde_json::{Value, json};

fn run(doc: &mut Document, action: &str, steps: Value) -> Reply {
    let req = json!({"version":1,"unit":"mm","action":action,"base":doc.status().revision,
        "steps":steps});
    let reply = doc.execute_gesture(serde_json::from_value(req).unwrap());
    assert!(reply.ok, "{reply:?}");
    reply
}

struct Room {
    root: String,
    ids: Vec<String>,
}

fn family() -> (Document, Room) {
    let mut d = Document::default();
    // A is wholly inside the group, B still has a top-level definition.
    // The singleton and curve owner are atomic refusal cases.
    let made = run(
        &mut d,
        "apply",
        json!([
            {"op":"define_material","name":"Blue","rgb":[0,0,255]},
            {"op":"define_material","name":"Red","rgb":[255,0,0]},
            {"op":"build_mesh","as":"a","mesh":{
                "points":[[0,0,0],[1000,0,0],[1000,1000,0],[0,1000,0]],
                "edges":[[0,1],[1,2],[2,3],[3,0]],"faces":[[[0,1,2,3]]]
            },"attributes":{
                "edges":[{"edge":0,"material":"Red"}],
                "faces":[{"face":0,"material":"Blue","back_material":"Red"}]
            }},
            {"op":"make_component","target":{"ref":"a"}},
            {"op":"instance","target":{"ref":"a"},"origin":[2000,0,0]},
            {"op":"instance","target":{"ref":"a"},"origin":[4000,0,0]},
            {"op":"instance","target":{"ref":"a"},"origin":[6000,0,0]},
            {"op":"rectangle","as":"b","origin":[8000,0,0],"size":[900,700]},
            {"op":"make_component","target":{"ref":"b"}},
            {"op":"define_layer","name":"Trim"},
            {"op":"activate_layer","name":"Trim"},
            {"op":"instance","target":{"ref":"b"},"origin":[10000,0,0]},
            {"op":"instance","target":{"ref":"b"},"origin":[12000,0,0]},
            {"op":"activate_layer","name":"Layer 0"},
            {"op":"rectangle","as":"only","origin":[14000,0,0],"size":[600,600]},
            {"op":"make_component","target":{"ref":"only"}},
            {"op":"cylinder","as":"rim","origin":[16000,0,0],"radius":150,"height":700,"segments":12},
            {"op":"make_component","target":{"ref":"rim"}},
            {"op":"instance","target":{"ref":"rim"},"origin":[18000,0,0]}
        ]),
    );
    let ids = made.events[0].changes.created.clone();
    let inside: Vec<_> = ids.iter().filter(|id| *id != &ids[4]).collect();
    let grouped = run(
        &mut d,
        "apply",
        json!([{"op":"group_objects","name":"Room","ids":inside}]),
    );
    let root = grouped.events[0].changes.created[0].clone();
    (d, Room { root, ids })
}

impl Room {
    fn bind(&self, d: &mut Document, selected: &[usize]) -> (Request, CopiedSelection) {
        let mut req = Request::new(Action::Apply);
        req.base = Some(d.status().revision);
        let mut pick = CopiedSelection::default();
        // The UI emits commands in model order and retains pointer order
        // separately. Children here were grouped in their creation order.
        pick.whole = selected.iter().map(|&i| self.ids[i].clone()).collect();
        let mut indices = selected.to_vec();
        indices.sort_unstable();
        for i in indices {
            let id = &self.ids[i];
            let info = run(
                d,
                "query",
                json!([{"op":"read_meshes","targets":[
                    {"root_id":self.root,"path":[id]}
                ]}]),
            );
            let handle = json!(info.results[0])["instances"][0]["handle"].clone();
            req.steps.push(Step::MakeUniqueMember {
                path: vec![self.root.clone()],
                id: id.clone(),
                expected: serde_json::from_value(handle).unwrap(),
                name: (i != 2).then(|| format!("Detached #{i}")),
            });
        }
        (req, pick)
    }

    fn check(&self, d: &Document, event: &Event, pick: &CopiedSelection) {
        let scope = std::slice::from_ref(&self.root);
        assert_eq!(event.changes.updated, scope);
        let members = event.changes.members.as_ref().unwrap();
        assert_eq!(members.path, scope);
        let mut ids = pick.whole.clone();
        ids.sort();
        assert_eq!(members.updated, ids);
        assert!(members.created.is_empty() && members.removed.is_empty());
        assert!(d.make_unique_rows_with_annotations(event, &[]).is_none());
        let (restored, ..) = d.make_unique_rows_with_annotations(event, scope).unwrap();
        assert_eq!(restored.whole, pick.whole);
        assert!(restored.parts.is_empty());
    }

    fn row<'a>(&self, scene: &'a Value, index: usize) -> &'a Value {
        let groups = scene["groups"].as_array().unwrap();
        groups
            .iter()
            .chain(
                groups
                    .iter()
                    .flat_map(|row| row["children"].as_array().into_iter().flatten()),
            )
            .find(|row| row["uid"] == self.ids[index])
            .unwrap()
    }
}

fn detach(selected: &[usize]) {
    let (mut d, room) = family();
    let measured = [0, 1, 2, 5, 6];
    for i in measured {
        run(
            &mut d,
            "apply",
            json!([{"op":"add_dimension",
            "target":{"root_id":room.root,"path":[room.ids[i]]},
            "binding":{"kind":"span","axis":"x"},"offset":[0,250,0]}]),
        );
    }
    let (req, pick) = room.bind(&mut d, selected);
    let before = d.export_fm();
    let reply = d.execute_make_unique_member_gesture(req, pick.clone());
    assert!(reply.ok && reply.events.len() == 1, "{reply:?}");
    assert_eq!(reply.results.len(), selected.len());
    room.check(&d, &reply.events[0], &pick);
    let after = d.export_fm();
    let scene = |bytes: &[u8]| serde_json::from_slice::<Value>(bytes).unwrap()["scene"].clone();
    let old = scene(&before);
    let new = scene(&after);
    for i in 0..room.ids.len() {
        let original = room.row(&old, i);
        let now = room.row(&new, i);
        let mut expected = original.clone();
        if selected.contains(&i) && i != 2 {
            expected["name"] = json!(format!("Detached #{i}"));
        }
        expected["proto"] = now["proto"].clone();
        assert_eq!(now, &expected);
        let proto = |r: &Value| r["proto"].as_u64().unwrap() as usize;
        assert_eq!(old["protos"][proto(original)], new["protos"][proto(now)]);
        for j in 0..i {
            let shared = original["proto"] == room.row(&old, j)["proto"]
                && !selected.contains(&i)
                && !selected.contains(&j);
            assert_eq!(
                now["proto"] == room.row(&new, j)["proto"],
                shared,
                "{i}, {j}"
            );
        }
    }
    for (n, i) in measured.into_iter().enumerate() {
        for end in ["a", "b"] {
            let anchor = &new["dimensions"][n]["anchors"][end];
            assert_eq!(anchor["path"], json!([room.root, room.ids[i]]));
            assert_eq!(anchor["proto"], room.row(&new, i)["proto"]);
        }
    }
    assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
    for (action, bytes) in [("undo", before), ("redo", after)] {
        let result = run(&mut d, action, json!([]));
        assert_eq!(result.events.len(), 1);
        room.check(&d, &result.events[0], &pick);
        assert_eq!(d.export_fm(), bytes);
    }
}

#[test]
fn member_unique_many_all_siblings_use_the_pre_edit_family() {
    detach(&[0, 3, 2, 1]);
}

#[test]
fn member_unique_many_hands_off_only_to_unselected_peers_across_definitions() {
    detach(&[6, 0, 5, 2]);
}

fn refuse(d: &mut Document, req: Request, pick: CopiedSelection) -> String {
    let before = (d.status(), d.export_fm());
    let reply = d.execute_make_unique_member_gesture(req, pick);
    assert!(
        !reply.ok && reply.results.is_empty() && reply.events.is_empty(),
        "{reply:?}"
    );
    assert_eq!((d.status(), d.export_fm()), before);
    reply.error.unwrap().code.to_string()
}

#[test]
fn member_unique_many_rejects_a_late_invalid_target_without_publishing_earlier_forks() {
    let (mut d, room) = family();
    for (index, code) in [(7, "not_shared"), (8, "protected_curve")] {
        let (req, pick) = room.bind(&mut d, &[0, 1, index]);
        assert_eq!(refuse(&mut d, req, pick), code);
    }
    let (req, pick) = room.bind(&mut d, &[0, 5]);
    let before = (d.status(), d.export_fm());
    let direct = d.execute_gesture(req.clone());
    assert!(!direct.ok && direct.events.is_empty());
    assert_eq!((d.status(), d.export_fm()), before);
    let mut reversed = req.clone();
    reversed.steps.reverse();
    assert_eq!(refuse(&mut d, reversed, pick.clone()), "selection");
    let mut repeated = req.clone();
    repeated.steps.push(req.steps[0].clone());
    refuse(&mut d, repeated, pick.clone());
    for path_mismatch in [false, true] {
        let mut wrong = req.clone();
        let Step::MakeUniqueMember { path, expected, .. } = &mut wrong.steps[1] else {
            unreachable!()
        };
        if path_mismatch {
            path[0].clone_from(&room.ids[4]);
            expected.path[0].clone_from(&room.ids[4]);
        } else {
            expected.stamp.push('0');
        }
        refuse(&mut d, wrong, pick.clone());
    }
    // Only the second family has an external peer. Its grants and declared
    // record dependencies must be checked even when the first family passes.
    for (change, code) in [
        (
            json!({"op":"edit_objects","targets":[{"id":room.ids[4]}],
            "edit":{"op":"set_locked","locked":true}}),
            "locked",
        ),
        (
            json!({"op":"edit_objects","targets":[{"id":room.ids[4]}],
            "edit":{"op":"set_hidden","hidden":true}}),
            "locked",
        ),
        (
            json!({"op":"set_document_data","plugin":"fixture","value":{"attached":true},
            "schema":{"to":{"version":1,"objects":[{"id":room.ids[4]}]}}}),
            "object_in_use",
        ),
        (
            json!({"op":"set_document_data","plugin":"fixture","value":{"attached":true}}),
            "protected_record",
        ),
    ] {
        run(&mut d, "apply", json!([change]));
        let mut current = req.clone();
        current.base = Some(d.status().revision);
        assert_eq!(refuse(&mut d, current, pick.clone()), code);
        run(&mut d, "undo", json!([]));
    }
}

// The first child is the embedded holder. Pick the next two in reverse
// pointer order and keep an unselected peer under a different parent.
fn detach_pair(source: Value, axis: &str) -> (Value, Value) {
    let mut d = Document::default();
    run(
        &mut d,
        "apply",
        json!([
            source,
            {"op":"make_component","target":{"ref":"part"}},
            {"op":"place_assembly","name":"Room","children":[
                {"op":"instance","target":{"ref":"part"},"origin":[2000,0,0]},
                {"op":"instance","target":{"ref":"part"},"origin":[4000,0,0]},
                {"op":"instance","target":{"ref":"part"},"origin":[6000,0,0]}
            ]},
            {"op":"place_assembly","name":"Other","children":[
                {"op":"instance","target":{"ref":"part"},"origin":[8000,0,0]}
            ]},
            {"op":"cylinder","origin":[10000,0,0],"radius":120,"height":1200,"segments":32}
        ]),
    );
    let scene = |bytes: &[u8]| serde_json::from_slice::<Value>(bytes).unwrap()["scene"].clone();
    let initial = scene(&d.export_fm());
    let roots = &initial["groups"];
    let room = Room {
        root: roots[1]["uid"].as_str().unwrap().into(),
        ids: roots[1]["children"]
            .as_array()
            .unwrap()
            .iter()
            .map(|child| child["uid"].as_str().unwrap().into())
            .collect(),
    };
    let measured = [(1usize, 0usize), (1, 1), (1, 2), (2, 0)];
    for (parent, child) in measured {
        let group = &roots[parent];
        let member = &group["children"][child];
        assert_eq!(member["proto"], roots[0]["proto"]);
        run(
            &mut d,
            "apply",
            json!([{"op":"add_dimension",
            "target":{"root_id":group["uid"],"path":[member["uid"]]},
            "binding":{"kind":"span","axis":axis},"offset":[0,200,0]}]),
        );
    }
    let (req, pick) = room.bind(&mut d, &[2, 1]);
    let before = d.export_fm();
    let reply = d.execute_make_unique_member_gesture(req, pick.clone());
    assert!(reply.ok && reply.events.len() == 1, "{reply:?}");
    room.check(&d, &reply.events[0], &pick);
    let after = d.export_fm();
    let old = scene(&before);
    let new = scene(&after);
    let groups = &new["groups"];
    let members = &groups[1]["children"];
    let mut expected = roots.clone();
    expected[1]["children"][1]["name"] = json!("Detached #1");
    for i in [2, 3] {
        expected[i]["proto"] = groups[i]["proto"].clone();
    }
    for i in [1, 2] {
        assert_ne!(members[i]["proto"], groups[0]["proto"]);
        expected[1]["children"][i]["proto"] = members[i]["proto"].clone();
    }
    assert_ne!(members[1]["proto"], members[2]["proto"]);
    assert_eq!(groups, &expected);
    for (n, (parent, child)) in measured.into_iter().enumerate() {
        let group = &groups[parent];
        let member = &group["children"][child];
        let dim = &new["dimensions"][n];
        for end in ["a", "b"] {
            let anchor = &dim["anchors"][end];
            assert_eq!(anchor["path"], json!([group["uid"], member["uid"]]));
            assert_eq!(anchor["proto"], member["proto"]);
            assert_eq!(
                anchor["local"],
                old["dimensions"][n]["anchors"][end]["local"]
            );
            assert_eq!(dim[end], old["dimensions"][n][end]);
        }
    }
    for i in [0, 3] {
        assert_eq!(mesh(&old, &roots[i]), mesh(&new, &groups[i]));
    }
    for (action, bytes) in [("undo", &before), ("redo", &after)] {
        let result = run(&mut d, action, json!([]));
        assert_eq!(result.events.len(), 1);
        room.check(&d, &result.events[0], &pick);
        assert_eq!(&d.export_fm(), bytes);
    }
    assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
    (old, new)
}

fn mesh<'a>(scene: &'a Value, group: &Value) -> &'a Value {
    &scene["protos"][group["proto"].as_u64().unwrap() as usize]
}

#[test]
fn member_unique_many_curve_copies_get_distinct_rims_and_keep_other_group_anchors() {
    let (old, new) = detach_pair(
        json!({"op":"cylinder","as":"part","radius":200,"height":1800,"segments":24}),
        "z",
    );
    let groups = &new["groups"];
    let copies = &groups[1]["children"];
    let mut ids = std::collections::HashSet::new();
    for row in [&groups[0], &groups[3], &copies[1], &copies[2]] {
        let edges = mesh(&new, row)["edges"].as_array().unwrap();
        assert_eq!(edges.len() % 3, 0);
        for k in 0..2 {
            let id = edges[k]["curve"].as_u64().unwrap();
            assert!(id > 0 && ids.insert(id));
            assert!(edges.chunks_exact(3).all(|chunk| chunk[k]["curve"] == id));
        }
    }
    let source = mesh(&old, &old["groups"][0]);
    for i in [1, 2] {
        let mut copy = mesh(&new, &copies[i]).clone();
        for (j, edge) in copy["edges"].as_array_mut().unwrap().iter_mut().enumerate() {
            if j % 3 != 2 {
                edge["curve"] = source["edges"][j]["curve"].clone();
            }
        }
        assert_eq!(&copy, source);
    }
}

#[test]
fn member_unique_many_hidden_seam_stays_hidden_on_both_copies_and_shared_peers() {
    let (old, new) = detach_pair(
        json!({"op":"build_mesh","as":"part","mesh":{
            "points":[[0,0,0],[1000,0,0],[1000,1000,0],[0,1000,0]],
            "edges":[[0,1],[1,2],[2,3],[3,0],[0,2]],
            "faces":[[[0,1,2]],[[0,2,3]]],"hidden":[4],"soft":[4]
        }}),
        "x",
    );
    let source = mesh(&old, &old["groups"][0]);
    assert_eq!(source["edges"][4]["hidden"], true);
    assert_eq!(source["edges"][4]["soft"], true);
    for child in new["groups"][1]["children"].as_array().unwrap() {
        assert_eq!(mesh(&new, child), source);
    }
    assert_eq!(mesh(&new, &new["groups"][2]["children"][0]), source);
}
