// SPDX-License-Identifier: GPL-3.0-or-later
use formo_api::{EventEntry, EventSource};
use formo_core::model::{Access, Document, RequestControl};
use serde_json::{json, Value};

fn apply(doc: &mut Document, steps: Value, action: &str, remove: bool, ok: bool) -> Value {
    let bytes = doc.export_fm();
    let status = doc.status();
    let req = serde_json::from_value(
        json!({"version":1,"action":action,"base":status.revision,"unit":"mm","steps":steps}),
    )
    .unwrap();
    let res = doc.execute_from(
        Access {
            remove,
            ..Access::OWNER
        },
        req,
        &RequestControl::default(),
        &EventSource {
            entry: EventEntry::Workbench,
            ..Default::default()
        },
    );
    assert_eq!(res.ok, ok, "{res:?}");
    if !ok || action == "preview" {
        assert_eq!(doc.status(), status);
        assert_eq!(doc.export_fm(), bytes);
        assert!(res.events.is_empty());
    } else {
        assert_eq!(res.events.len(), 1);
    }
    json!(res)
}

#[test]
fn face_me_feet_use_bottom_band_and_ignore_transparent_padding() {
    use formo_core::model::textures::Tile;
    let mut rgba = vec![0; 4 * 24 * 4];
    let read = |bytes| Tile::from_pixels([4,24], [1.,6.], bytes).unwrap().foot_fraction();
    assert_eq!(read(rgba.clone()), 0.5);
    for (x,y) in [(0,1),(0,20),(1,21)] { rgba[(4*y+x)*4+3] = 128; }
    rgba[(4*22+3)*4+3] = 127;
    assert_eq!(read(rgba),0.25);
}

#[test]
fn scale_figure_is_initial_content_and_retains_units_and_first_undo() {
    let image = || formo_api::TextureImage {
        pixels: [2,1], metres: [2.,1.], rgba: "/wAA/wAA//8=".into(),
    };
    let units = serde_json::from_value(json!({"length":"mm","precision":2})).unwrap();
    let mut d = Document::with_scale_figure(Some(units), "Tree".into(), image(), [-0.65,-0.6,0.]).unwrap();
    let before = d.export_fm();
    let model: Value = serde_json::from_slice(&before).unwrap();
    let group = &model["scene"]["groups"][0];
    assert_eq!(group["picture"]["face_me"],true);
    assert_eq!(group["name"],"Tree");
    assert_eq!(d.history_state().state,0);
    assert_eq!(Document::from_fm(&before).unwrap().export_fm(),before);
    apply(&mut d,json!([]),"undo",true,false);
    apply(&mut d,json!([{"op":"rectangle","size":[300,200]}]),"apply",false,true);
    apply(&mut d,json!([]),"undo",false,true);
    assert_eq!(d.export_fm(),before);
    assert!(Document::with_scale_figure(None,"Tree".into(),image(),[f64::NAN,0.,0.]).is_err());
}

#[test]
fn starter_after_background_decode_rechecks_target_revision() {
    let mut doc = Document::default();
    let base = doc.status().revision;
    let bytes = include_bytes!("../../../resources/components/banco.igz");
    let decoded = formo_core::model::StarterModel::decode(bytes, "Bench".into()).unwrap();
    apply(&mut doc, json!([{"op":"rectangle","size":[300,200]}]), "apply", false, true);
    let state = doc.status();
    let fm = doc.export_fm();
    assert_eq!(decoded.bind(&doc, &base).err().unwrap().code, "conflict");
    assert_eq!(doc.status(), state);
    assert_eq!(doc.export_fm(), fm);
}

#[test]
fn starter_binding_survives_confirmed_relayout_history_and_qt_repeats() {
    for legacy in [false, true] {
        let mut doc = if legacy {
            Document::from_fm(include_bytes!("fixtures/qt-scenes.fm")).unwrap()
        } else {
            Document::default()
        };
        let base = doc.status().revision;
        let (clip, _) = doc.prepare_starter_insert(
            &base, include_bytes!("../../../resources/components/banco.igz"), "Bench".into()
        ).unwrap();
        let first = doc.paste_geometry(&base, &[], &clip, [1., 1., 0.]);
        assert!(first.ok, "{first:?}");
        let old = &first.events[0].changes.created[0];
        if legacy {
            assert!(doc.starter_instance_preview(old).is_err());
        }
        assert!(doc.bind_starter("banco", old));
        assert!(!doc.starter_instance_preview(old).unwrap().is_empty());
        let before = doc.export_fm();
        let layout = |doc: &mut Document, remove, distance| {
            doc.replace_paste_array(
                Access { remove, ..Access::OWNER }, &first.revision, 1, &first.revision,
                &[], &clip, &[[distance, 1., 0.], [4., 1., 0.]],
            )
        };
        for denied in [layout(&mut doc, false, 2.), layout(&mut doc, true, 1e100)] {
            assert!(!denied.ok && denied.events.is_empty());
            assert_eq!(doc.starter_owner("banco"), Some(old.as_str()));
            assert_eq!(doc.export_fm(), before);
        }
        let changed = layout(&mut doc, true, 2.);
        assert!(changed.ok && changed.events.len() == 1, "{changed:?}");
        let owner = doc.starter_owner("banco").unwrap().to_owned();
        assert_ne!(owner, *old);
        assert_eq!(changed.events[0].changes.created[0], owner);
        let after = doc.export_fm();
        apply(&mut doc, json!([]), "undo", false, true);
        assert_eq!(doc.starter_owner("banco"), Some(old.as_str()));
        assert_eq!(doc.export_fm(), before);
        apply(&mut doc, json!([]), "redo", true, true);
        assert_eq!(doc.starter_owner("banco"), Some(owner.as_str()));
        assert_eq!(doc.export_fm(), after);
        let repeat = doc.place_starter_instance(&doc.status().revision, &owner, [6., 1., 0.]);
        assert!(repeat.ok, "{repeat:?}");
        let reopened = Document::from_fm(&doc.export_fm()).unwrap();
        let model: Value = serde_json::from_slice(&reopened.export_fm()).unwrap();
        let groups = model["scene"]["groups"].as_array().unwrap();
        let benches = &groups[groups.len() - 3..];
        assert!(benches[0]["proto"].is_number());
        assert!(benches.iter().all(|g| g["proto"] == benches[0]["proto"]));
    }
}

#[test]
fn starter_insert_retains_shared_boundary_paint_and_history() {
    let doc = Document::default();
    let tree = include_bytes!("../../../resources/components/arbol.igz");
    let rejected = doc.prepare_starter_insert(&doc.status().revision, tree, "Tree".into());
    assert_eq!(rejected.err().unwrap().code, "polygon");
    for (name, bytes, edge_count, face_count) in [
        ("Bench", include_bytes!("../../../resources/components/banco.igz").as_slice(), 4011, 1361),
    ] {
        let mut dest = Document::default();
        let original = dest.export_fm();
        let base = dest.status().revision;
        assert!(Document::from_insert_file(bytes, |_, _| None).is_err());
        let (clip, edges) = dest.prepare_starter_insert(&base, bytes, name.into()).unwrap();
        assert_eq!(edges.len(), edge_count);
        assert_eq!(dest.export_fm(), original);
        let reply = dest.paste_geometry_array(&base, &[], &clip, &[[2., 1., 0.], [4., 1., 0.]]);
        assert!(reply.ok && reply.events.len() == 1, "{name} {:?}", reply.error);
        let fm = dest.export_fm();
        let saved: Value = serde_json::from_slice(&fm).unwrap();
        let scene = &saved["scene"];
        let first = &scene["groups"][0];
        assert_eq!(first["name"], name);
        assert_eq!(first["component"], true);
        assert_eq!(first["proto"], scene["groups"][1]["proto"]);
        assert_eq!(first["xform"][12], 2.);
        let mesh = &scene["protos"][first["proto"].as_u64().unwrap() as usize];
        assert_eq!(mesh["edges"].as_array().unwrap().len(), edge_count);
        assert_eq!(mesh["faces"].as_array().unwrap().len(), face_count);
        assert!(mesh["edges"].as_array().unwrap()[3703..].iter().all(|e| e["soft"]==true));
        assert_eq!(mesh["edges"].as_array().unwrap()[..3703].iter().filter(|e| e["soft"]==true).count(),3563);
        assert!(mesh["faces"].as_array().unwrap().iter().all(|f|
            f["back"]==true && f["mat"].is_string() && f["color"].is_array()));
        assert!(dest.is_root_definition(first["uid"].as_str().unwrap()));
        assert!(!dest.is_root_definition(scene["groups"][1]["uid"].as_str().unwrap()));
        assert_eq!(scene["materials"].as_array().unwrap().len(), 2);
        assert_eq!(Document::from_fm(&fm).unwrap().export_fm(), fm);
        apply(&mut dest,json!([]),"undo",false,true);
        assert_eq!(dest.export_fm(),original);
        apply(&mut dest,json!([]),"redo",false,true);
        assert_eq!(dest.export_fm(),fm);
    }
}

#[test]
fn model_insert_legacy_archive_requires_exact_attachments_and_explicit_initial_marker() {
    use std::io::{Cursor, Read, Write};
    use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};
    let input = include_bytes!("fixtures/qt-insert-picture.igz");
    let pixels = include_bytes!("../../../resources/textures/checker.png");
    let mut zip = ZipArchive::new(Cursor::new(input.as_slice())).unwrap();
    let mut bytes = Vec::new();
    zip.by_name("document.json")
        .unwrap()
        .read_to_end(&mut bytes)
        .unwrap();
    let file: Value = serde_json::from_slice(&bytes).unwrap();
    let key = file["scene"]["groups"][0]["faces"][0]["texture"]["embed"]
        .as_str()
        .unwrap();
    let archive = |file: &Value, names: &[&str]| {
        let mut out = ZipWriter::new(Cursor::new(Vec::new()));
        out.start_file("document.json", SimpleFileOptions::default())
            .unwrap();
        out.write_all(&serde_json::to_vec(file).unwrap()).unwrap();
        for name in names {
            out.start_file(
                *name,
                SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored),
            )
            .unwrap();
            out.write_all(pixels).unwrap();
        }
        out.finish().unwrap().into_inner()
    };
    let decode = |b: &[u8], metres| {
        assert_eq!(b, pixels);
        Some(formo_api::TextureImage {
            pixels: [1, 1],
            metres,
            rgba: "/wAA/w==".into(),
        })
    };
    let mut calls = 0;
    let src = Document::from_insert_file(input, |b, m| {
        calls += 1;
        decode(b, m)
    })
    .unwrap();
    assert_eq!(calls, 1);
    let stored = src.export_fm();
    let loaded = Document::from_fm(&stored).unwrap();
    assert!(loaded.initial_figure().is_some());
    let mut dest = Document::default();
    let before = dest.export_fm();
    let base = dest.status().revision;
    let clip = dest
        .prepare_model_insert(&base, &loaded, &loaded.status().revision, "Two".into())
        .unwrap();
    let reply = dest.paste_geometry(&base, &[], &clip, [1., 2., 0.]);
    assert!(reply.ok && reply.events.len() == 1, "{reply:?}");
    let saved = dest.export_fm();
    let scene: Value = serde_json::from_slice(&saved).unwrap();
    let children = scene["scene"]["groups"][0]["children"].as_array().unwrap();
    assert_eq!(children.len(), 1);
    assert_eq!(children[0]["name"], "Marker");
    assert_eq!(children[0]["picture"]["face_me"], true);
    assert_eq!(children[0]["picture"]["material"], "Marker (2)");
    assert!(scene.get("initial_figure").is_none());
    assert_eq!(Document::from_fm(&saved).unwrap().export_fm(), saved);
    apply(&mut dest, json!([]), "undo", false, true);
    assert_eq!(dest.export_fm(), before);
    assert!(Document::from_insert_file(input, |_, _| None).is_err());
    // The second image's requested texture key matches an anonymous red
    // paint. Both must remain available, whichever group is read first.
    for image_first in [true, false] {
        let mut mixed = file.clone();
        mixed["scene"]["groups"][1]["name"] = json!("FORMO #FF0000");
        let mut panel = json!({
            "name":"Panel",
            "edges":file["scene"]["groups"][1]["edges"],
            "faces":[{"vertices":file["scene"]["groups"][1]["faces"][0]["vertices"],
                "color":[1.,0.,0.]}]
        });
        panel["edges"][0]["soft"] = json!(true);
        let panel_at = if image_first { 2 } else { 1 };
        mixed["scene"]["groups"]
            .as_array_mut()
            .unwrap()
            .insert(panel_at, panel);
        let src = Document::from_insert_file(&archive(&mixed, &[key]), decode).unwrap();
        let fm = src.export_fm();
        assert_eq!(Document::from_fm(&fm).unwrap().export_fm(), fm);
        let saved: Value = serde_json::from_slice(&fm).unwrap();
        let scene = &saved["scene"];
        let paint = &scene["protos"][scene["groups"][panel_at]["proto"].as_u64().unwrap() as usize]
            ["faces"][0];
        let image = &scene["groups"][3 - panel_at]["picture"];
        assert_eq!(paint["color"], json!([1., 0., 0.]));
        assert!(paint["mat"].is_string() && image["material"].is_string());
        assert_ne!(paint["mat"], image["material"]);
    }
    for (field, value) in [("color", json!([1., 0., 0.])), ("back", json!(true))] {
        let mut bad = file.clone();
        bad["scene"]["groups"][0]["faces"][0][field] = value;
        assert!(Document::from_insert_file(&archive(&bad, &[key]), decode).is_err());
    }
    let mut bad = file.clone();
    bad["scene"]["groups"][0]["edges"][0]["soft"] = json!(true);
    assert!(Document::from_insert_file(&archive(&bad, &[key]), decode).is_err());
    for names in [vec![], vec![key, "extra"], vec!["textures/missing.png"]] {
        assert!(Document::from_insert_file(&archive(&file, &names), decode).is_err());
    }
    for (field, v) in [
        ("billboard", json!("mesh")),
        ("locked", json!(true)),
        ("ext", json!({"scale_figure":true})),
        ("ifc", json!({})),
        ("source", json!("model.igz")),
    ] {
        let mut bad = file.clone();
        bad["scene"]["groups"][1][field] = v;
        assert!(
            Document::from_insert_file(&archive(&bad, &[key]), decode).is_err(),
            "{field}"
        );
    }
    let mut bad = file.clone();
    bad["scene"]["groups"][0]["faces"][0]["texture"]["sw"] = json!(1.1);
    assert!(Document::from_insert_file(&archive(&bad, &[key]), decode).is_err());
    for path in [
        "textures/../x.png",
        "textures/other/file.png",
        "textures/..",
        "outside.png",
    ] {
        let mut bad = file.clone();
        for i in 0..2 {
            bad["scene"]["groups"][i]["faces"][0]["texture"]["embed"] = json!(path);
        }
        assert!(Document::from_insert_file(&archive(&bad, &[path]), decode).is_err());
    }
    let mut corrupt = archive(&file, &[key]);
    let start = corrupt
        .windows(pixels.len())
        .position(|part| part == pixels)
        .unwrap();
    corrupt[start + 5] ^= 1;
    assert!(
        Document::from_insert_file(&corrupt, |_, _| panic!("decoded corrupt attachment")).is_err()
    );
}

#[test]
fn model_insert_reads_the_old_loose_scene_only_as_geometry_and_keeps_every_boundary() {
    let bytes = include_bytes!("../../../examples/pestanas-prueba.igz");
    let original: Value = serde_json::from_slice(bytes).unwrap();
    assert!(Document::from_fm(bytes).is_err());
    let source = Document::from_insert_file(bytes, |_, _| None).unwrap();
    let mut dest = Document::default();
    let before = dest.export_fm();
    let base = dest.status().revision;
    let clip = dest
        .prepare_model_insert(&base, &source, &source.status().revision, "Library".into())
        .unwrap();
    let reply = dest.paste_geometry(&base, &[], &clip, [2., 0., 0.]);
    assert!(reply.ok && reply.events.len() == 1, "{reply:?}");
    let inserted = dest.export_fm();
    let saved: Value = serde_json::from_slice(&inserted).unwrap();
    let group = &saved["scene"]["groups"][0];
    let proto = &saved["scene"]["protos"][group["children"][0]["proto"].as_u64().unwrap() as usize];
    for k in ["edges", "faces"] {
        assert_eq!(proto[k], original["scene"][k], "{k}");
    }
    assert_eq!(group["xform"][12], 2.);
    assert_eq!(Document::from_fm(&inserted).unwrap().export_fm(), inserted);
    apply(&mut dest, json!([]), "undo", false, true);
    assert_eq!(dest.export_fm(), before);
    apply(&mut dest, json!([]), "redo", false, true);
    assert_eq!(dest.export_fm(), inserted);
    for (key, value) in [
        ("dimensions", json!([{}])),
        ("plugin_data", json!([{}])),
        ("text_labels", json!([{}])),
        ("ifc", json!({})),
        ("unsupported", json!(true)),
    ] {
        let mut bad = original.clone();
        bad["scene"][key] = value;
        assert!(
            Document::from_insert_file(&serde_json::to_vec(&bad).unwrap(), |_, _| None).is_err()
        );
    }
    let mut bad = original.clone();
    bad["scene"]["edges"].as_array_mut().unwrap().remove(0);
    assert!(Document::from_insert_file(&serde_json::to_vec(&bad).unwrap(), |_, _| None).is_err());
    for invalid in [
        json!({"igz_format":2,"app_version":"0.6.0","scene":original["scene"]}),
        json!({"igz_format":1,"app_version":"0.6.0","scene":{"faces":[],"edges":[
            {"a":[8192.0003,0.,0.],"b":[8193.,0.,0.]}
        ]}}),
    ] {
        assert!(
            Document::from_insert_file(&serde_json::to_vec(&invalid).unwrap(), |_, _| None)
                .is_err()
        );
    }
    let mut bad = original;
    bad["scene"]["faces"][0]["vertices"][0][0] = json!(0.000001);
    assert!(Document::from_insert_file(&serde_json::to_vec(&bad).unwrap(), |_, _| None).is_err());
}

#[test]
fn model_insert_legacy_colours_keep_hole_shared_soft_edge_and_two_sides() {
    // Qt format 1 stores ordered edge endpoints and face loops independently.
    let outer = [[0, 0, 0], [4, 0, 0], [4, 4, 0], [0, 4, 0]];
    let hole = [[1, 1, 0], [1, 2, 0], [2, 2, 0], [2, 1, 0]];
    let next = [[4, 0, 0], [5, 0, 0], [5, 4, 0], [4, 4, 0]];
    let mut edges = Vec::new();
    for (ring, count) in [(&outer, 4), (&hole, 4), (&next, 3)] {
        for i in 0..count {
            edges.push(json!({"a":ring[i],"b":ring[(i+1)%4]}));
        }
    }
    edges[1]["soft"] = json!(true);
    let file = json!({"igz_format":1,"app_version":"0.6.0","scene":{
        "edges":edges,"faces":[
            {"vertices":outer,"holes":[hole],"color":[1.,0.,0.],"back":{"color":[0.,0.,1.]}},
            {"vertices":next,"color":[1.,0.,0.],"back":true}
        ]
    }});
    let input = serde_json::to_vec(&file).unwrap();
    let source = Document::from_insert_file(&input, |_, _| None).unwrap();
    let original = source.export_fm();
    assert_eq!(Document::from_fm(&original).unwrap().export_fm(), original);
    let mut dest = Document::default();
    apply(
        &mut dest,
        json!([
            {"op":"define_material","name":"FORMO #FF0000","rgb":[10,20,30]}
        ]),
        "apply",
        false,
        true,
    );
    let before = dest.export_fm();
    let base = dest.status().revision;
    let clip = dest
        .prepare_model_insert(&base, &source, &source.status().revision, "Panel".into())
        .unwrap();
    assert_eq!(dest.export_fm(), before);
    let reply = dest.paste_geometry(&base, &[], &clip, [3., 0., 0.]);
    assert!(reply.ok && reply.events.len() == 1, "{reply:?}");
    let inserted = dest.export_fm();
    let saved: Value = serde_json::from_slice(&inserted).unwrap();
    let scene = &saved["scene"];
    assert_eq!(scene["materials"].as_array().unwrap().len(), 3);
    let child = &scene["groups"][0]["children"][0];
    let mesh = &scene["protos"][child["proto"].as_u64().unwrap() as usize];
    assert_eq!(mesh["edges"].as_array().unwrap().len(), 11);
    assert_eq!(mesh["edges"][1]["soft"], true);
    let faces = &mesh["faces"];
    assert_eq!(faces[0]["holes"][0].as_array().unwrap().len(), 4);
    assert_eq!(faces[0]["mat"], "FORMO #FF0000 (2)");
    assert_eq!(faces[0]["back"]["mat"], "FORMO #0000FF");
    assert_eq!(faces[0]["back"]["color"][2].as_f64(), Some(1.));
    assert_eq!(faces[1]["mat"], faces[0]["mat"]);
    assert_eq!(faces[1]["back"], true);
    assert_eq!(Document::from_fm(&inserted).unwrap().export_fm(), inserted);
    apply(&mut dest, json!([]), "undo", false, true);
    assert_eq!(dest.export_fm(), before);
    apply(&mut dest, json!([]), "redo", false, true);
    assert_eq!(dest.export_fm(), inserted);
    assert_eq!(source.export_fm(), original);

    for (key, value) in [
        ("color", json!([1.01, 0., 0.])),
        ("color", json!([0.1, 0., 0.])),
        ("back", json!(false)),
        ("back", json!({"color":[0., 0., 0.99]})),
        ("back", json!({"color":[0., 0., 1.],"mat":"Protected"})),
        (
            "back",
            json!({"color":[0., 0., 1.],"texture":{"embed":"textures/test.png"}}),
        ),
        ("mat", json!("Protected")),
        ("layer", json!("Locked")),
    ] {
        let mut bad = file.clone();
        bad["scene"]["faces"][1][key] = value;
        assert!(
            Document::from_insert_file(&serde_json::to_vec(&bad).unwrap(), |_, _| None).is_err(),
            "{key}"
        );
    }
    let mut missing = file;
    missing["scene"]["edges"].as_array_mut().unwrap().remove(4);
    assert!(
        Document::from_insert_file(&serde_json::to_vec(&missing).unwrap(), |_, _| None).is_err()
    );
}

#[test]
fn model_insert_names_a_default_group_after_the_file_without_changing_the_source() {
    for (name, expected) in [("Group", "Arch"), ("组", "Arch"), ("Group 7", "Arch"),
        ("Group 7B", "Group 7B"), ("门洞", "门洞")] {
        let mut source = Document::default();
        let made = apply(&mut source, json!([{"op":"rectangle","size":[500,500]}]),
            "apply", false, true);
        let ids = &made["events"][0]["changes"]["created"];
        apply(&mut source, json!([{"op":"group_objects","name":name,"ids":ids}]),
            "apply", true, true);
        let original = source.export_fm();
        let mut dest = Document::default();
        let base = dest.status().revision;
        let clip = dest.prepare_model_insert(&base, &source, &source.status().revision, "Arch".into()).unwrap();
        assert!(dest.paste_geometry(&base, &[], &clip, [0.;3]).ok);
        let bytes = dest.export_fm();
        let saved: Value = serde_json::from_slice(&bytes).unwrap();
        let row = &saved["scene"]["groups"][0];
        assert_eq!(row["name"],expected);
        assert!(row["children"][0].get("children").is_none());
        assert_eq!(Document::from_fm(&bytes).unwrap().export_fm(),bytes);
        assert_eq!(source.export_fm(),original);
    }
}

#[test]
fn model_insert_preserves_one_group_pose_layer_and_children_without_an_outer_group() {
    let mut source = Document::default();
    apply(&mut source, json!([
        {"op":"define_layer","name":"Doors"},
        {"op":"define_material","name":"Stone","rgb":[50,60,70]}
    ]), "apply", false, true);
    let made = apply(&mut source, json!([
        {"op":"rectangle","size":[500,500]},
        {"op":"rectangle","origin":[1000,0,0],"size":[500,500]}
    ]), "apply", false, true);
    let ids = &made["events"][0]["changes"]["created"];
    apply(&mut source, json!([{"op":"activate_layer","name":"Doors"}]), "apply", false, true);
    let grouped = apply(&mut source, json!([
        {"op":"group_objects","name":"Stone arch","ids":ids}
    ]), "apply", true, true);
    let root = &grouped["events"][0]["changes"]["created"][0];
    apply(&mut source, json!([
        {"op":"rotate","target":{"id":root},"degrees":90,"axis":"z","pivot":[0,0,0]},
        {"op":"translate","target":{"id":root},"delta":[1000,2000,-500]},
        {"op":"paint","target":{"id":root},"material":"Stone"}
    ]), "apply", false, true);
    let input = source.export_fm();
    let original: Value = serde_json::from_slice(&input).unwrap();
    let group = &original["scene"]["groups"][0];
    let mut dest = Document::default();
    apply(&mut dest, json!([
        {"op":"define_material","name":"Stone","rgb":[25,30,35]},
        {"op":"define_layer","name":"Site"},
        {"op":"activate_layer","name":"Site"}
    ]), "apply", false, true);
    let before = dest.export_fm();
    let base = dest.status().revision;
    let clip = dest.prepare_model_insert(&base,&source,&source.status().revision,"Building".into()).unwrap();
    let reply = dest.paste_geometry(&base,&[],&clip,[3.,0.,0.]);
    assert!(reply.ok && reply.events.len()==1,"{reply:?}");
    let bytes = dest.export_fm();
    let saved: Value = serde_json::from_slice(&bytes).unwrap();
    let row = &saved["scene"]["groups"][0];
    assert_eq!(row["name"],"Stone arch");
    assert_ne!(row["uid"],group["uid"]);
    assert_eq!(row["layer"],"Doors");
    assert_eq!(row["material"]["mat"],"Stone (2)");
    let mut transform = group["xform"].clone();
    transform[12] = json!(transform[12].as_f64().unwrap()+3.);
    assert_eq!(row["xform"],transform);
    assert_eq!(row["children"].as_array().unwrap().len(),2);
    for i in 0..2 {
        assert_ne!(row["children"][i]["uid"],group["children"][i]["uid"]);
        assert_eq!(row["children"][i]["xform"],group["children"][i]["xform"]);
    }
    assert_eq!(Document::from_fm(&bytes).unwrap().export_fm(),bytes);
    apply(&mut dest,json!([]),"undo",false,true);
    assert_eq!(dest.export_fm(),before);
    apply(&mut dest,json!([]),"redo",false,true);
    assert_eq!(dest.export_fm(),bytes);
    assert_eq!(source.export_fm(),input);
}

#[test]
fn model_insert_rewrites_only_incoming_material_references_and_reuses_numbered_matches() {
    let mut source = Document::default();
    apply(&mut source,json!([
        {"op":"define_material","name":"Brick","rgb":[34,45,56]},
        {"op":"define_material","name":"Brick (2)","rgb":[56,34,45]},
        image("Brick", RED_BLUE)
    ]),"apply",false,true);
    let id = apply(&mut source,json!([{"op":"build_mesh","mesh":{
        "points":[[0,0,0],[1000,0,0],[2000,0,0],[0,1000,0],[1000,1000,0],[2000,1000,0]],
        "faces":[[[0,1,4,3]],[[1,2,5,4]]]},
        "attributes":{"edges":[{"edge":0,"material":"Brick"}],
            "faces":[{"face":0,"material":"Brick","double_sided":true},
                     {"face":1,"material":"Brick (2)","back_material":"Brick"}]}}]),
        "apply", false, true)["events"][0]["changes"]["created"][0].clone();
    for (back, uv) in [(false,json!([1.,0.,0.,0.25,0.,2.,0.,-0.1])),
        (true,json!([0.,1.,0.,0.1,-1.,0.,0.,0.]))] {
        let step = position(&mut source,&id,back,uv);
        apply(&mut source,step,"apply",false,true);
    }
    apply(&mut source,json!([
        {"op":"make_component","target":{"id":id}},
        {"op":"paint","target":{"id":id},"material":"Brick"},
        {"op":"instance","target":{"id":id},"origin":[3000,0,0]}
    ]),"apply",false,true);
    let input = source.export_fm();
    let src:Value = serde_json::from_slice(&input).unwrap();
    let mut dest = Document::default();
    apply(&mut dest,json!([
        {"op":"define_material","name":"Brick","rgb":[34,45,56]},
        image("Brick","AAAA/wAA//8=")
    ]),"apply",false,true);
    let original = dest.export_fm();
    for n in 0..2 {
        let base = dest.status().revision;
        let clip = dest.prepare_model_insert(&base,&source,&source.status().revision,"Model".into()).unwrap();
        let result = dest.paste_geometry(&base,&[],&clip,[0.,n as f64 * 3.,0.]);
        assert!(result.ok,"{result:?}");
        let file = dest.export_fm();
        let obj:Value = serde_json::from_slice(&file).unwrap();
        let scene = &obj["scene"];
        let rows = &scene["groups"][n]["children"];
        assert_eq!(rows[0]["proto"],rows[1]["proto"]);
        let expected:Value = serde_json::from_str(&src["scene"]["protos"][0].to_string()
            .replace("\"Brick\"","\"Brick (3)\"")).unwrap();
        let proto = rows[0]["proto"].as_u64().unwrap() as usize;
        assert_eq!(scene["protos"][proto],expected);
        assert_eq!(rows[0]["material"]["mat"],"Brick (3)");
        assert_eq!(scene["material_images"].as_array().unwrap().len(),2);
        assert_eq!(scene["material_images"][0][1]["rgba"],"AAAA/wAA//8=");
        assert_eq!(scene["material_images"][1][0],"Brick (3)");
        assert_eq!(scene["material_images"][1][1]["rgba"],RED_BLUE);
        let reopened = Document::from_fm(&file).unwrap();
        assert_eq!(reopened.export_fm(),file);
        let path = [scene["groups"][n]["uid"].as_str().unwrap().to_owned(),
                    rows[0]["uid"].as_str().unwrap().to_owned()];
        reopened.capture_family_geometry(&reopened.status().revision,&path,2,
            &[formo_api::Element {kind:formo_api::ElementKind::Face,index:0}]).unwrap();
        apply(&mut dest,json!([]),"undo",false,true);
        if n == 0 { assert_eq!(dest.export_fm(),original); }
        apply(&mut dest,json!([]),"redo",false,true);
        assert_eq!(dest.export_fm(),file);
        dest = reopened;
    }
    let mut array = Document::from_fm(&original).unwrap();
    let base = array.status().revision;
    let clip = array.prepare_model_insert(&base,&source,&source.status().revision,"Array".into()).unwrap();
    let placed = array.paste_geometry_array(&base,&[],&clip,&[[0.;3],[3.,0.,0.]]);
    assert!(placed.ok && placed.events.len()==1,"{placed:?}");
    let next = array.paste_geometry(&placed.revision,&[],&clip,[6.,0.,0.]);
    assert!(next.ok,"{next:?}");
    let file = array.export_fm();
    let scene: Value = serde_json::from_slice(&file).unwrap();
    let groups = scene["scene"]["groups"].as_array().unwrap();
    assert_eq!(groups.len(),3);
    for row in groups {
        for child in row["children"].as_array().unwrap() {
            assert_eq!(child["proto"],groups[0]["children"][0]["proto"]);
        }
    }
    assert_eq!(Document::from_fm(&file).unwrap().export_fm(),file);
    apply(&mut array,json!([]),"undo",false,true);
    apply(&mut array,json!([]),"undo",false,true);
    assert_eq!(array.export_fm(),original);
    assert_eq!(source.export_fm(),input);
}

#[test]
fn model_insert_numbers_long_names_without_overwriting_another_source_key() {
    let prefix = "墙".repeat(116);
    let a = format!("{prefix}左侧墙面");
    let b = format!("{prefix}右侧墙面");
    let mut source = Document::default();
    let mut dest = Document::default();
    for (i,key) in [&a,&b].into_iter().enumerate() {
        apply(&mut source,json!([
            {"op":"define_material","name":key,"rgb":[12,120,15+i]},
            {"op":"rectangle","size":[300,200],"origin":[1000*i,0,0],"as":"piece"},
            {"op":"paint","target":{"ref":"piece"},"material":key}
        ]),"apply",false,true);
        apply(&mut dest,json!([{"op":"define_material","name":key,"rgb":[99,99,99]}]),"apply",false,true);
    }
    for n in 0..2 {
        let base = dest.status().revision;
        let clip = dest.prepare_model_insert(&base,&source,&source.status().revision,"Layer".into()).unwrap();
        let reply = dest.paste_geometry(&base,&[],&clip,[0.,n as f64,0.]);
        assert!(reply.ok,"{reply:?}");
        let bytes = dest.export_fm();
        let saved: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(saved["scene"]["materials"].as_array().unwrap().len(),4);
        let children = &saved["scene"]["groups"][n]["children"];
        for i in 0..2 {
            assert_eq!(children[i]["material"]["mat"],format!("{prefix} ({})",i+2));
        }
        dest = Document::from_fm(&bytes).unwrap();
        assert_eq!(dest.export_fm(),bytes);
    }
}

#[test]
fn model_insert_rebuilds_shared_members_and_checks_resources_and_layers() {
    let mut source = Document::default();
    let mut dest = Document::default();
    let layer = json!([{"op":"define_layer","name":"Stone"}]);
    apply(&mut source,layer.clone(),"apply",false,true);
    apply(&mut dest,layer.clone(),"apply",false,true);
    let resources = json!([
        {"op":"define_material","name":"Brick","rgb":[34,45,56]},image("Brick",RED_BLUE)
    ]);
    apply(&mut source,resources.clone(),"apply",false,true);
    apply(&mut source,json!([
        {"op":"activate_layer","name":"Stone"},
        {"op":"rectangle","as":"p","size":[1000,1000]},
        {"op":"make_component","target":{"ref":"p"}},
        {"op":"instance","target":{"ref":"p"},"as":"second","origin":[2000,0,0]},
        {"op":"paint","target":{"ref":"second"},"material":"Brick"}
    ]),"apply",false,true);
    let prepare = |src: &Document, dest: &Document| {
        dest.prepare_model_insert(&dest.status().revision,src,&src.status().revision,"Pair".into())
    };
    let before = source.export_fm();
    let mut conflict = resources.clone();
    conflict[1]["image"]["metres"] = json!([1.6,0.8]);
    let mut other = Document::default();
    apply(&mut other,layer,"apply",false,true);
    apply(&mut other,conflict,"apply",false,true);
    let original = other.export_fm();
    let remapped = prepare(&source,&other).unwrap();
    let result = other.paste_geometry(&other.status().revision,&[],&remapped,[1.,0.,0.]);
    assert!(result.ok,"{result:?}");
    assert_eq!(other.textures().get("Brick").unwrap().metres,[1.6,0.8]);
    assert_eq!(other.textures().get("Brick (2)").unwrap().metres,[0.8,0.4]);
    let new_scene:Value = serde_json::from_slice(&other.export_fm()).unwrap();
    assert_eq!(new_scene["scene"]["groups"][0]["children"][1]["material"]["mat"],"Brick (2)");
    apply(&mut other,json!([]),"undo",false,true);
    assert_eq!(other.export_fm(),original);
    let mut blank = Document::default();
    let empty = blank.export_fm();
    let initial = prepare(&source,&blank).unwrap();
    let reply = blank.paste_geometry(&blank.status().revision,&[],&initial,[1.,0.,0.]);
    assert!(reply.ok && reply.events.len()==1,"{reply:?}");
    let once = blank.export_fm();
    let inserted:Value = serde_json::from_slice(&once).unwrap();
    assert_eq!(inserted["scene"]["material_images"][0][1]["rgba"],RED_BLUE);
    assert_eq!(inserted["scene"]["layers"][1]["name"],"Stone");
    let denied = blank.execute_json(Access { resources:false, ..Access::OWNER },
        &serde_json::to_vec(&json!({"version":1,"action":"undo","base":blank.status().revision,"steps":[]})).unwrap());
    assert!(!denied.ok && denied.events.is_empty());
    assert_eq!(blank.export_fm(),once);
    apply(&mut blank,json!([]),"undo",false,true);
    assert_eq!(blank.export_fm(),empty);
    apply(&mut blank,json!([]),"redo",false,true);
    assert_eq!(blank.export_fm(),once);
    assert_eq!(Document::from_fm(&once).unwrap().export_fm(),once);
    let mut array = Document::default();
    let seed = prepare(&source,&array).unwrap();
    let first = array.paste_geometry(&array.status().revision,&[],&seed,[2.,0.,0.]);
    assert!(first.ok);
    assert_eq!(first.events[0].changes.layers_added, ["Stone"]);
    assert_eq!(first.events[0].changes.materials_added, ["Brick"]);
    let second = array.paste_geometry(&first.revision,&[],&seed,[4.,0.,0.]);
    assert!(second.ok,"{second:?}");
    let two = array.export_fm();
    let replace = |d: &mut Document, resources:bool, delta| d.replace_paste_array(
        Access {resources,remove:true,..Access::OWNER}, &first.revision,2,&second.revision,
        &[],&seed,&[[delta,0.,0.]],
    );
    assert!(!replace(&mut array,false,2.).ok);
    assert_eq!(array.export_fm(),two);
    assert!(!replace(&mut array,true,1e100).ok);
    assert_eq!(array.export_fm(),two);
    let result = replace(&mut array,true,2.);
    assert!(result.ok && result.events.len()==1,"{result:?}");
    let one = array.export_fm();
    let after:Value = serde_json::from_slice(&one).unwrap();
    assert_eq!(after["scene"]["groups"].as_array().unwrap().len(),1);
    assert_eq!(after["scene"]["material_images"],inserted["scene"]["material_images"]);
    assert_eq!(after["scene"]["layers"],inserted["scene"]["layers"]);
    let undo = apply(&mut array,json!([]),"undo",false,true);
    assert_eq!(array.export_fm(),two);
    apply(&mut array,json!([]),"redo",false,false);
    let redo = apply(&mut array,json!([]),"redo",true,true);
    assert_eq!(array.export_fm(),one);
    for event in [json!(result.events[0]), undo["events"][0].clone(), redo["events"][0].clone()] {
        let c: formo_api::Changes = serde_json::from_value(event["changes"].clone()).unwrap();
        assert!(c.layers_added.is_empty() && c.layers_removed.is_empty());
        assert!(c.materials_added.is_empty() && c.materials_removed.is_empty());
    }
    apply(&mut dest,resources,"apply",false,true);
    let clip = prepare(&source,&dest).unwrap();
    assert!(clip.creates_definitions());
    let base = dest.status().revision;
    let pasted = dest.paste_geometry_array(&base,&[],&clip,&[[3.,0.,0.],[6.,0.,0.]]);
    assert!(pasted.ok && pasted.events.len()==1,"{pasted:?}");
    let saved = dest.export_fm();
    let scene:Value = serde_json::from_slice(&saved).unwrap();
    let groups = scene["scene"]["groups"].as_array().unwrap();
    assert_eq!(groups.len(),2);
    for g in groups {
        let children = g["children"].as_array().unwrap();
        assert_eq!(children.len(),2);
        assert!(children[1]["material"].is_object());
        for child in children {
            assert_eq!(child["layer"],"Stone");
            assert_eq!(child["component"],true);
            assert_eq!(child["proto"],groups[0]["children"][0]["proto"]);
        }
    }
    assert_eq!(Document::from_fm(&saved).unwrap().export_fm(),saved);
    assert_eq!(source.export_fm(),before);
    apply(&mut dest,json!([{"op":"set_layer_state","name":"Stone","locked":true}]),"apply",false,true);
    let locked = dest.export_fm();
    assert!(!dest.paste_geometry(&dest.status().revision,&[],&clip,[9.,0.,0.]).ok);
    assert_eq!(dest.export_fm(),locked);
    let id = serde_json::from_slice::<Value>(&before).unwrap()["scene"]["groups"][0]["uid"].clone();
    apply(&mut source,json!([{"op":"add_dimension","target":{"id":id},
        "binding":{"kind":"span","axis":"x"},"offset":[0,200,0]}]),"apply",false,true);
    assert!(prepare(&source,&Document::from_fm(&saved).unwrap()).is_err());
}

#[test]
fn model_insert_preserves_new_picture_tiles_and_protects_an_existing_group() {
    for multi in [false, true] {
        let mut src = Document::default();
        for (name, x) in [("Survey", 0), ("East", 2500)].into_iter().take(if multi { 2 } else { 1 }) {
            apply(&mut src, json!([{
                "op":"place_reference_image","name":name,"origin":[x,0,0],
                "u":[1000,0,0],"v":[0,500,0],
                "image":{"pixels":[2,1],"metres":[1,0.5],"rgba":RED_BLUE}
            }]), "apply", false, true);
        }
        let (group, key) = if multi {
            (json!({"op":"group_reference_images","materials":["Survey","East"]}), "pictures")
        } else {
            (json!({"op":"group_reference_image","material":"Survey"}), "picture")
        };
        apply(&mut src, json!([group]), "apply", false, true);
        let original: Value = serde_json::from_slice(&src.export_fm()).unwrap();
        let mut dst = Document::default();
        let empty = dst.export_fm();
        let base = dst.status().revision;
        let clip = dst.prepare_model_insert(&base, &src, &src.status().revision, "Test".into()).unwrap();
        let paste = dst.paste_geometry(&base, &[], &clip, [2., 0., 0.]);
        assert!(paste.ok, "{paste:?}");
        let once = dst.export_fm();
        let saved: Value = serde_json::from_slice(&once).unwrap();
        assert_eq!(saved["scene"]["material_images"], original["scene"]["material_images"]);
        assert_eq!(saved["scene"]["groups"][0]["children"][0][key], original["scene"]["groups"][0][key]);
        assert!(!original["scene"]["groups"][0][key].is_null());
        assert_eq!(Document::from_fm(&once).unwrap().export_fm(), once);
        apply(&mut dst, json!([image("Survey", "/wAAfwAA/wA=")]), "apply", false, false);
        apply(&mut dst, json!([]), "undo", false, true);
        assert_eq!(dst.export_fm(), empty);
        apply(&mut dst, json!([]), "redo", false, true);
        assert_eq!(dst.export_fm(), once);
    }
}

#[test]
fn live_project_inserts_the_geometry_that_replaced_its_scale_figure() {
    let mut src = Document::with_scale_figure(None, "Engineer".into(), formo_api::TextureImage {
        pixels: [2, 1], metres: [2., 1.], rgba: RED_BLUE.into(),
    }, [0.; 3]).unwrap();
    let id = src.initial_figure().unwrap().to_owned();
    apply(&mut src, json!([{"op":"make_component","target":{"id":id}}]), "apply", false, true);
    let rect = apply(&mut src, json!([
        {"op":"rectangle","name":"Panel","as":"p","size":[1000,500],"origin":[2000,0,0]},
        {"op":"make_component","target":{"ref":"p"}}
    ]), "apply", false, true);
    let panel = rect["events"][0]["changes"]["created"][0].as_str().unwrap();
    assert!(src.replace_components(&src.status().revision, &[id.clone()], panel).ok);
    let reopened = Document::from_fm(&src.export_fm()).unwrap();
    for doc in [&src, &reopened] {
        assert!(doc.initial_figure().is_none());
        let mut dst = Document::default();
        let base = dst.status().revision;
        let clip = dst.prepare_model_insert(&base, doc, &doc.status().revision, "Room".into()).unwrap();
        assert!(dst.paste_geometry(&base, &[], &clip, [0.; 3]).ok);
        let scene: Value = serde_json::from_slice(&dst.export_fm()).unwrap();
        assert_eq!(scene["scene"]["groups"][0]["children"].as_array().unwrap().len(), 2);
    }
    apply(&mut src, json!([]), "undo", false, true);
    assert_eq!(src.initial_figure(), Some(id.as_str()));
    apply(&mut src, json!([]), "redo", true, true);
    assert!(src.initial_figure().is_none());
}

#[test]
fn model_insert_keeps_both_trees_when_a_face_me_component_replaces_the_figure() {
    const TREE: &str = "AAAA/wAA//8=";
    let mut src = Document::with_scale_figure(
        None,
        "Engineer".into(),
        formo_api::TextureImage {
            pixels: [2, 1],
            metres: [2., 1.],
            rgba: RED_BLUE.into(),
        },
        [0.; 3],
    ).unwrap();
    let figure = src.initial_figure().unwrap().to_owned();
    apply(&mut src, json!([{"op":"make_component","target":{"id":figure}}]), "apply", false, true);
    let placed = apply(&mut src, json!([{
        "op":"place_face_me_image","name":"Tree","origin":[3000,0,0],
        "image":{"pixels":[2,1],"metres":[2,1],"rgba":TREE}
    }]), "apply", false, true);
    let tree = placed["events"][0]["changes"]["created"][0].as_str().unwrap();
    apply(&mut src, json!([{"op":"make_component","target":{"id":tree}}]), "apply", false, true);

    let check_insert = |source: &Document, expected: usize| {
        let reopened = Document::from_fm(&source.export_fm()).unwrap();
        for doc in [source, &reopened] {
            let mut dst = Document::default();
            let base = dst.status().revision;
            let clip = dst.prepare_model_insert(&base, doc, &doc.status().revision, "Room".into()).unwrap();
            let result = dst.paste_geometry(&base, &[], &clip, [0.; 3]);
            assert!(result.ok && result.events.len() == 1, "{result:?}");
            let fm: Value = serde_json::from_slice(&dst.export_fm()).unwrap();
            let children = fm["scene"]["groups"][0]["children"].as_array().unwrap();
            assert_eq!(children.len(), expected);
            assert_eq!(children[0]["picture"]["face_me"], true);
            assert_eq!(children[0]["picture"]["material"], "Tree");
            assert!(fm["scene"]["material_images"].as_array().unwrap().iter()
                .any(|pair| pair[0] == "Tree" && pair[1]["rgba"] == TREE));
            if expected == 2 {
                assert!(doc.initial_figure().is_none());
                assert!(children[0]["proto"].is_number());
                assert_eq!(children[0]["proto"], children[1]["proto"]);
                assert_ne!(children[0]["xform"], children[1]["xform"]);
            } else {
                assert_eq!(doc.initial_figure(), Some(figure.as_str()));
            }
        }
    };
    let before = src.export_fm();
    let replaced = src.replace_components(&src.status().revision, std::slice::from_ref(&figure), tree);
    assert!(replaced.ok && replaced.events.len() == 1, "{replaced:?}");
    let after = src.export_fm();
    check_insert(&src, 2);
    apply(&mut src, json!([]), "undo", false, true);
    assert_eq!(src.export_fm(), before);
    check_insert(&src, 1);
    apply(&mut src, json!([]), "redo", true, true);
    assert_eq!(src.export_fm(), after);
    check_insert(&src, 2);
}

#[test]
fn model_insert_identifies_only_the_initial_occurrence_after_reopen() {
    let source = Document::with_scale_figure(None, "Engineer".into(), formo_api::TextureImage {
        pixels: [2,1], metres: [2.,1.], rgba: "/wAA/wAA//8=".into(),
    }, [0.;3]).unwrap();
    let original = source.export_fm();
    let scene: Value = serde_json::from_slice(&original).unwrap();
    let uid = scene["scene"]["groups"][0]["uid"].as_str().unwrap();
    assert_eq!(scene["igz_format"],40);
    assert_eq!(scene["initial_figure"],uid);
    let source_id = uid.to_owned();
    let mut source = Document::from_fm(&original).unwrap();
    let mut target = Document::default();
    let base = target.status().revision;
    let prepare = |src: &Document, dest: &Document| {
        dest.prepare_model_insert(&dest.status().revision, src, &src.status().revision, "Room".into())
    };
    assert!(prepare(&source,&target).is_err());
    for (field, value) in [("initial_figure",json!("missing")),("initial_figure",Value::Null),
                           ("igz_format",json!(39))] {
        let mut bad = scene.clone();
        bad[field] = value;
        assert!(Document::from_fm(&serde_json::to_vec(&bad).unwrap()).is_err());
    }
    let old = source.status().revision;
    apply(&mut source,json!([{"op":"rectangle","size":[500,400]}]),"apply",false,true);
    assert!(target.prepare_model_insert(&base,&source,&old,"Room".into()).is_err());
    let bytes = source.export_fm();
    let source_again = Document::from_fm(&bytes).unwrap();
    let prepared = prepare(&source_again,&target).unwrap();
    let before = target.export_fm();
    assert!(prepared.groups_only());
    let result = target.paste_geometry(&base,&[],&prepared,[3.,0.,0.]);
    assert!(result.ok && result.events.len()==1,"{result:?}");
    let pasted = target.export_fm();
    let model:Value = serde_json::from_slice(&pasted).unwrap();
    assert_eq!(model["scene"]["groups"][0]["name"],"Room");
    assert_eq!(model["scene"]["groups"][0]["children"].as_array().unwrap().len(),1);
    assert!(model.get("initial_figure").is_none());
    assert_eq!(Document::from_fm(&pasted).unwrap().export_fm(),pasted);
    apply(&mut target,json!([]),"undo",false,true);
    assert_eq!(target.export_fm(),before);
    apply(&mut target,json!([]),"redo",false,true);
    assert_eq!(target.export_fm(),pasted);
    assert_eq!(source_again.export_fm(),bytes);

    // Explicit clipboard operations never exclude the initial occurrence.
    let revision = source.status().revision;
    let clip = source.capture_geometry(&revision,&[],vec![(source_id.clone(),vec![])]).unwrap();
    assert!(source.paste_geometry(&revision,&[],&clip,[0.;3]).ok);
    let twin = Document::from_fm(&source.export_fm()).unwrap();
    assert_eq!(twin.initial_figure(),Some(source_id.as_str()));
    let mut blank = Document::default();
    let prepared = prepare(&twin,&blank).unwrap();
    let result = blank.paste_geometry(&blank.status().revision,&[],&prepared,[0.;3]);
    assert!(result.ok,"{result:?}");
    let copied = blank.export_fm();
    assert_eq!(Document::from_fm(&copied).unwrap().export_fm(),copied);
    let model:Value = serde_json::from_slice(&copied).unwrap();
    assert_eq!(model["igz_format"],39);
    assert!(model.get("initial_figure").is_none());
    assert_eq!(model["scene"]["material_images"],scene["scene"]["material_images"]);
    let mut solid = Document::default();
    apply(&mut solid,json!([{"op":"define_material","name":"Engineer","rgb":[1,2,3]}]),"apply",false,true);
    let snapshot = solid.export_fm();
    let staged = prepare(&twin,&solid).unwrap();
    let reply = solid.paste_geometry(&solid.status().revision,&[],&staged,[4.,0.,0.]);
    assert!(reply.ok,"{reply:?}");
    let file = solid.export_fm();
    let imported:Value = serde_json::from_slice(&file).unwrap();
    let child = &imported["scene"]["groups"][0]["children"][1];
    assert_eq!(child["picture"]["material"],"Engineer (2)");
    assert_eq!(child["name"],"Engineer");
    assert!(imported.get("initial_figure").is_none());
    assert_eq!(Document::from_fm(&file).unwrap().export_fm(),file);
    apply(&mut solid,json!([]),"undo",false,true);
    assert_eq!(solid.export_fm(),snapshot);
    let mut matching = Document::from_fm(&original).unwrap();
    let frozen = prepare(&twin,&matching).unwrap();
    assert!(matching.paste_geometry(&matching.status().revision,&[],&frozen,[4.,0.,0.]).ok);
    let combined = matching.export_fm();
    let data:Value = serde_json::from_slice(&combined).unwrap();
    assert_eq!(data["initial_figure"],source_id);
    let children = data["scene"]["groups"][1]["children"].as_array().unwrap();
    assert_eq!(children.len(),2);
    assert_eq!(children[1]["picture"],scene["scene"]["groups"][0]["picture"]);
    assert_ne!(children[1]["uid"],source_id);
    assert_eq!(Document::from_fm(&combined).unwrap().export_fm(),combined);
    let mut bad:Value = serde_json::from_slice(&bytes).unwrap();
    bad["initial_figure"] = bad["scene"]["groups"][1]["uid"].clone();
    assert!(Document::from_fm(&serde_json::to_vec(&bad).unwrap()).is_err());
}

#[test]
fn face_me_placement_is_a_single_upright_group_with_protected_pixels() {
    let mut d = Document::default();
    let steps = json!([{"op":"place_face_me_image","name":"Tree",
        "origin":[1000,2000,3000],"image":{"pixels":[2,1],"metres":[2,1],"rgba":"/wAA/wAA//8="}}]);
    let before = d.export_fm();
    apply(&mut d,steps.clone(),"preview",false,true);
    let mut bad = steps.clone();
    bad[0]["image"]["metres"] = json!([1,1]);
    apply(&mut d,bad,"apply",false,false);
    let result = apply(&mut d,steps.clone(),"apply",false,true);
    let id = &result["events"][0]["changes"]["created"][0];
    let bytes = d.export_fm();
    let fm: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(fm["igz_format"],39);
    let group = &fm["scene"]["groups"][0];
    assert_eq!(group["uid"],*id);
    assert_eq!(group["picture"]["face_me"],true);
    assert_eq!(group["picture"]["origin"],json!([-1.,0.,0.]));
    assert_eq!(group["picture"]["material"],"Tree");
    assert!(d.reference_images().is_empty());
    apply(&mut d,steps,"apply",false,false);
    apply(&mut d,json!([]),"undo",false,true);
    assert_eq!(d.export_fm(),before);
    apply(&mut d,json!([]),"redo",false,true);
    assert_eq!(d.export_fm(),bytes);
    let mut reopened = Document::from_fm(&bytes).unwrap();
    assert_eq!(reopened.export_fm(),bytes);
    apply(&mut reopened,json!([{"op":"ungroup_reference_image","id":id}]),"apply",true,false);
    for image in [Value::Null,json!({"pixels":[2,1],"metres":[2,1],"rgba":"AAAA/wAA//8="})] {
        apply(&mut reopened,json!([{"op":"set_material_texture","name":"Tree","image":image}]),"apply",true,false);
    }
    apply(&mut reopened,json!([{"op":"rotate","target":{"id":id},"axis":"x","degrees":90,"pivot":[0,0,0]}]),"apply",false,false);
    let base = reopened.status().revision;
    let clip = reopened.capture_geometry(&base, &[], vec![(id.as_str().unwrap().into(),vec![])]).unwrap();
    let copy = reopened.paste_geometry(&base,&[],&clip,[3.,0.,0.]);
    assert!(copy.ok && copy.events.len()==1,"{copy:?}");
    let copied = reopened.export_fm();
    assert_eq!(Document::from_fm(&copied).unwrap().export_fm(),copied);
    let model:Value = serde_json::from_slice(&copied).unwrap();
    assert_eq!(model["scene"]["groups"][1]["picture"],group["picture"]);
    assert_eq!(model["scene"]["material_images"],fm["scene"]["material_images"]);
    apply(&mut reopened,json!([]),"undo",false,true);
    assert_eq!(reopened.export_fm(),bytes);
    for version in [37,38] {
        let mut wrong = fm.clone();
        wrong["igz_format"] = json!(version);
        assert!(Document::from_fm(&serde_json::to_vec(&wrong).unwrap()).is_err());
    }
}

#[test]
fn reference_image_keeps_pixels_plane_and_layer_in_one_entry() {
    let mut d = Document::default();
    let steps = json!([{"op":"place_reference_image","name":"Survey",
        "origin":[1000,2000,3000],"u":[2000,0,0],"v":[0,0,1000],
        "image":{"pixels":[2,1],"metres":[2,1],"rgba":"/wAA/wAA//8="}}]);
    let before = d.export_fm();
    apply(&mut d, steps.clone(), "preview", false, true);
    for (k, v) in [("v",json!([1,0,0])), ("u",json!([0,0,0])), ("u",json!([3000,0,0]))] {
        let mut bad = steps.clone();
        bad[0][k] = v;
        apply(&mut d, bad, "apply", false, false);
    }
    let response = apply(&mut d, steps.clone(), "apply", false, true);
    assert_eq!(response["events"][0]["changes"]["reference_images_changed"], true);
    let bytes = d.export_fm();
    let fm: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(fm["igz_format"],32);
    assert_eq!(fm["scene"]["reference_images"][0]["origin"],json!([1.,2.,3.]));
    assert_eq!(fm["scene"]["material_images"][0][1]["rgba"],"/wAA/wAA//8=");
    assert_eq!(Document::from_fm(&bytes).unwrap().export_fm(),bytes);
    for key in ["material", "layer", "v"] {
        let mut bad = fm.clone();
        bad["scene"]["reference_images"][0][key] = if key == "v" {json!([2.,0.,0.])} else {json!("Missing")};
        assert!(Document::from_fm(&serde_json::to_vec(&bad).unwrap()).is_err());
    }
    let mut bad = fm.clone();
    bad["igz_format"] = json!(11);
    bad.as_object_mut().unwrap().remove("scene_format");
    assert!(Document::from_fm(&serde_json::to_vec(&bad).unwrap()).is_err());
    apply(&mut d, steps.clone(), "apply", false, false);
    apply(&mut d,json!([{"op":"set_material_texture","name":"Survey","image":null}]),"apply",true,false);
    apply(&mut d,json!([{"op":"rename_material","name":"Survey","new_name":"Sheet"}]),"apply",false,true);
    let renamed: Value = serde_json::from_slice(&d.export_fm()).unwrap();
    assert_eq!(renamed["scene"]["reference_images"][0]["material"],"Sheet");
    apply(&mut d,json!([]),"undo",false,true);
    assert_eq!(d.export_fm(),bytes);
    apply(&mut d,json!([]),"undo",false,true);
    assert_eq!(d.export_fm(),before);
    apply(&mut d,json!([]),"redo",false,true);
    assert_eq!(d.export_fm(),bytes);
}

#[test]
fn reference_sample_multiplies_source_alpha_and_reuses_only_exact_paint() {
    let mut d = Document::default();
    let ids = apply(&mut d, json!([
        {"op":"rectangle","size":[1000,1000]},
        {"op":"rectangle","size":[2000,1000]},
        {"op":"define_material","name":"Scan · 40%","rgb":[1,2,3]}
    ]),"apply",false,true)["events"][0]["changes"]["created"].clone();
    apply(&mut d,json!([{"op":"place_reference_image","name":"Scan",
        "origin":[0,0,0],"u":[1000,0,0],"v":[0,1000,0],
        "image":{"pixels":[2,1],"metres":[1,1],"rgba":"/wAAfwAA/wA="}}]),"apply",false,true);
    let opacity = |p| json!([{"op":"set_reference_opacity","material":"Scan","percent":p}]);
    apply(&mut d,opacity(40),"apply",false,true);
    let before = d.export_fm();
    let sample = |doc: &mut Document, i:usize, back:bool| {
        let mut op = position(doc,&ids[i],back,Value::Null)[0].clone();
        op["edit"] = json!({"kind":"paint_sample","material":"Scan","reference_opacity":40,
            "back":back,"placements":[[0,[1.,0.,0.,0.,0.,1.,0.,0.]]]});
        op
    };
    let pair = json!([sample(&mut d,0,false), sample(&mut d,1,true)]);
    let mut invalid = pair.clone();
    invalid[1]["edit"]["placements"][0][0] = json!(5);
    apply(&mut d,invalid,"apply",false,false);
    let mut stale = pair.clone();
    stale[0]["edit"]["reference_opacity"] = json!(55);
    apply(&mut d,stale,"apply",false,false);
    apply(&mut d,pair.clone(),"preview",false,true);
    let reply = apply(&mut d,pair,"apply",false,true);
    let key = "Scan · 40% (2)";
    assert_eq!(reply["events"][0]["changes"]["materials_added"],json!([key]));
    assert_eq!(&*d.textures().get(key).unwrap().rgba, &[255,0,0,51,0,0,255,0]);
    assert_eq!(&*d.textures().get("Scan").unwrap().rgba, &[255,0,0,127,0,0,255,0]);
    let painted = d.export_fm();
    apply(&mut d,json!([]),"undo",false,true);
    assert_eq!(d.export_fm(),before);
    apply(&mut d,json!([]),"redo",false,true);
    assert_eq!(d.export_fm(),painted);
    let mut d = Document::from_fm(&painted).unwrap();
    let reuse = json!([sample(&mut d,0,true)]);
    apply(&mut d,reuse,"apply",false,true);
    assert_eq!(d.textures().iter().count(),2);
    apply(&mut d,opacity(80),"apply",false,true);
    let old_sample = json!([sample(&mut d,1,false)]);
    apply(&mut d,old_sample,"apply",false,false);
    let saved = d.export_fm();
    let reopened = Document::from_fm(&saved).unwrap();
    assert_eq!(reopened.export_fm(),saved);
    assert_eq!(&*reopened.textures().get(key).unwrap().rgba, &[255,0,0,51,0,0,255,0]);
}

#[test]
fn reference_rotation_orbits_origin_turns_axes_and_preserves_shared_paint() {
    let mut d = Document::default();
    apply(&mut d,json!([{"op":"define_layer","name":"Survey"},{"op":"activate_layer","name":"Survey"}]),"apply",false,true);
    for name in ["Other", "Plan"] {
        apply(&mut d,json!([{"op":"place_reference_image","name":name,
            "origin":[1000,2000,3000],"u":[1000,0,0],"v":[0,500,0],
            "image":{"pixels":[2,1],"metres":[1,0.5],"rgba":"/wAA/wAA//8="}}]),"apply",false,true);
    }
    apply(&mut d,json!([{"op":"resize_reference_image","material":"Plan","width":1500}]),"apply",false,true);
    apply(&mut d,json!([{"op":"set_reference_opacity","material":"Plan","percent":45}]),"apply",false,true);
    let turn = |axis:[f64;3], degrees:f64| json!({"op":"rotate_reference_image","material":"Plan",
        "pivot":[500,1500,1000],"axis":axis,"degrees":degrees});
    let axis = [1.,0.,0.];
    let command = turn(axis,90.);
    let steps = json!([command]);
    let before = d.export_fm();
    for bad in [json!([turn(axis,360.)]),json!([turn(axis,0.)]),json!([turn([0.;3],30.)]),
        json!([turn(axis,1e14)]),json!([command,command]),
        json!([{"op":"rotate_reference_image","material":"Plan","axis":"z","pivot":[1e14,0,0],"degrees":15}]),
        json!([{"op":"rotate_reference_image","material":"Gone","axis":"z","pivot":[0,0,0],"degrees":90}])] {
        apply(&mut d,bad,"apply",false,false);
    }
    for (entry,resources,base) in [
        (EventEntry::Cli,true,d.status().revision),
        (EventEntry::Workbench,false,d.status().revision),
        (EventEntry::Workbench,true,"obsolete".into()),
    ] {
        let req = serde_json::from_value(json!({
            "version":1,"action":"apply","base":base,"steps":steps,"unit":"mm"
        })).unwrap();
        let reply = d.execute_from(Access { resources, ..Access::OWNER },req,
            &RequestControl::default(), &EventSource { entry, ..Default::default() });
        assert!(!reply.ok && reply.events.is_empty());
        assert_eq!(d.export_fm(),before);
    }
    for state in [json!({"locked":true}),json!({"visible":false})] {
        let mut op = json!({"op":"set_layer_state","name":"Survey"});
        op.as_object_mut().unwrap().extend(state.as_object().unwrap().clone());
        apply(&mut d,json!([op]),"apply",false,true);
        apply(&mut d,steps.clone(),"apply",false,false);
        apply(&mut d,json!([]),"undo",false,true);
    }
    apply(&mut d,steps.clone(),"preview",false,true);
    let reply = apply(&mut d,steps,"apply",false,true);
    assert_eq!(reply["events"][0]["changes"]["reference_images_changed"],true);
    let after = d.export_fm();
    let mut expected: Value = serde_json::from_slice(&before).unwrap();
    expected["scene"]["reference_images"][1]["origin"] = json!([1.,-0.5,1.5]);
    expected["scene"]["reference_images"][1]["v"] = json!([0.,0.,0.75]);
    assert_eq!(serde_json::from_slice::<Value>(&after).unwrap(),expected);
    apply(&mut d,json!([]),"undo",false,true);
    assert_eq!(d.export_fm(),before);
    apply(&mut d,json!([]),"redo",false,true);
    assert_eq!(d.export_fm(),after);
    let mut d = Document::from_fm(&after).unwrap();
    apply(&mut d,json!([turn([-2.,0.,0.],90.)]),"apply",false,true);
    assert_eq!(serde_json::from_slice::<Value>(&d.export_fm()).unwrap(),serde_json::from_slice::<Value>(&before).unwrap());
    let oblique = [1.,-2.,0.125];
    apply(&mut d,json!([turn(oblique,-32.75)]),"apply",false,true);
    let mut d = Document::from_fm(&d.export_fm()).unwrap();
    let tilted = &d.reference_images()[1];
    assert!(tilted.u[2].abs()>0.1);
    for (x,y) in tilted.size().into_iter().zip([1.5,0.75]) { assert!((x-y).abs()<1e-12); }
    apply(&mut d,json!([turn(oblique,32.75)]),"apply",false,true);
    let row = &d.reference_images()[1];
    for (x,y) in [row.origin,row.u,row.v].into_iter().flatten().zip([1.,2.,3.,1.5,0.,0.,0.,0.75,0.]) {
        assert!((x-y).abs()<1e-12);
    }
}

#[test]
fn reference_multi_turn_scale_share_world_pivot_and_reject_partial_distortion() {
    let mut d = Document::default();
    for (name,x,z) in [("West",0,0),("Other",1500,0),("East",3000,1000)] {
        apply(&mut d,json!([{"op":"place_reference_image","name":name,
            "origin":[x,0,z],"u":[1000,0,0],"v":[0,500,0],
            "image":{"pixels":[2,1],"metres":[1,0.5],"rgba":"/wAAfwAA/wA="}}]),"apply",false,true);
    }
    apply(&mut d,json!([{"op":"set_reference_opacity","material":"West","percent":35}]),"apply",false,true);
    let before = d.export_fm();
    let turn = json!({"op":"rotate_reference_images","materials":["East","West"],
        "pivot":[1000,0,0],"axis":[0,0,-1],"degrees":-90});
    let scale = json!({"op":"scale_reference_images","materials":["West","East"],
        "anchor":[0.5,0.,1.],"factors":[-2.,1.,3.]});
    for step in [&turn,&scale] {
        apply(&mut d,json!([step]),"preview",false,true);
        for names in [json!(["West","West"]),json!(["West","missing"]),json!([])] {
            let mut bad = step.clone();
            bad["materials"] = names;
            apply(&mut d,json!([bad]),"apply",false,false);
        }
        apply(&mut d,json!([{"op":"set_reference_lock","material":"East","locked":true}]),"apply",false,true);
        apply(&mut d,json!([step]),"apply",false,false);
        apply(&mut d,json!([]),"undo",false,true);
        assert_eq!(d.export_fm(),before);
        let result = apply(&mut d,json!([step]),"apply",false,true);
        assert_eq!(result["events"][0]["changes"]["reference_images_changed"],true);
        let mut expected:Value = serde_json::from_slice(&before).unwrap();
        if step == &scale { expected["igz_format"] = json!(35); }
        let rows = &mut expected["scene"]["reference_images"];
        for i in [0usize,2] {
            if step == &turn {
                rows[i]["origin"] = if i==0 {json!([1.,-1.,0.])} else {json!([1.,2.,1.])};
                rows[i]["u"] = json!([0.,1.,0.]);
                rows[i]["v"] = json!([-0.5,0.,0.]);
            } else {
                rows[i]["origin"] = if i==0 {json!([6.,0.,-2.])} else {json!([0.,0.,1.])};
                rows[i]["u"] = json!([-2.,0.,0.]);
            }
        }
        let after = d.export_fm();
        assert_eq!(serde_json::from_slice::<Value>(&after).unwrap(),expected);
        apply(&mut d,json!([]),"undo",false,true);
        assert_eq!(d.export_fm(),before);
        apply(&mut d,json!([]),"redo",false,true);
        assert_eq!(d.export_fm(),after);
        let mut reopened = Document::from_fm(&after).unwrap();
        apply(&mut reopened,json!([turn]),"apply",false,true);
        apply(&mut d,json!([]),"undo",false,true);
    }
    apply(&mut d,json!([{"op":"rotate_reference_image","material":"East","pivot":[3000,0,1000],
        "axis":[0,0,1],"degrees":45}]),"apply",false,true);
    apply(&mut d,json!([scale]),"apply",false,false);
    let mut proportional = scale.clone();
    proportional["factors"] = json!([2.,2.,2.]);
    apply(&mut d,json!([proportional]),"apply",false,true);
}

#[test]
fn reference_multi_scale_retype_binds_every_material_and_original_cage() {
    use formo_core::model::ProfileValue;
    let mut d = Document::default();
    for (name,z) in [("Top",1000),("Floor",0)] {
        apply(&mut d,json!([{"op":"place_reference_image","name":name,
            "origin":[0,0,z],"u":[1000,0,0],"v":[0,500,0],
            "image":{"pixels":[2,1],"metres":[1,0.5],"rgba":"/wAAfwAA/wA="}}]),"apply",false,true);
    }
    let before = d.export_fm();
    let base = d.status().revision;
    let req = serde_json::from_value(json!({"version":1,"action":"apply","unit":"m","base":base,
        "steps":[{"op":"scale_reference_images","materials":["Top","Floor"],
            "anchor":[0.5,0.5,0.],"factors":[1.,1.,2.]}]})).unwrap();
    let first = d.execute_gesture(req);
    assert!(first.ok && first.events.len()==1);
    let scaled = d.export_fm();
    let edit = |names: &[&str], z| ProfileValue::ScaleReferences {
        materials:names.iter().map(|s| s.to_string()).collect(), factors:[1.,1.,z],
    };
    let names = ["Top","Floor"];
    for (rev,value) in [
        (&base,edit(&names,3.)),
        (&first.revision,edit(&["Top"],3.)),
        (&first.revision,edit(&["Top","Other"],3.)),
        (&first.revision,edit(&names,0.)),
        (&first.revision,edit(&names,2.)),
        (&first.revision,edit(&names,1.)),
    ] {
        let rejected = d.revise_profile(rev,&[],value);
        assert!(!rejected.ok && rejected.events.is_empty());
        assert_eq!(d.status().revision,first.revision);
        assert_eq!(d.export_fm(),scaled);
    }
    let revised = d.revise_profile(&first.revision,&[],edit(&names,-0.75));
    assert!(revised.ok && revised.events.len()==1);
    assert_eq!(d.reference_images()[0].origin,[0.,0.,-0.75]);
    assert_eq!(d.reference_images()[1].origin,[0.,0.,0.]);
    apply(&mut d,json!([]),"undo",false,true);
    assert_eq!(d.export_fm(),before);
}

#[test]
fn reference_multi_move_is_atomic_and_keeps_order_paint_and_other_placements() {
    let mut d = Document::default();
    apply(&mut d,json!([{"op":"rectangle","size":[1500,1000]},{"op":"define_layer","name":"Plans"}]),"apply",false,true);
    for (name,x) in [("North",0),("Other",1500),("East",3000)] {
        if name=="East" {
            apply(&mut d,json!([{"op":"activate_layer","name":"Plans"}]),"apply",false,true);
        }
        apply(&mut d,json!([{"op":"place_reference_image","name":name,
            "origin":[x,0,0],"u":[1000,0,0],"v":[0,500,0],
            "image":{"pixels":[2,1],"metres":[1,0.5],"rgba":"/wAAfwAA/wA="}}]),"apply",false,true);
    }
    apply(&mut d,json!([{"op":"activate_layer","name":"Layer 0"}]),"apply",false,true);
    apply(&mut d,json!([{"op":"set_reference_opacity","material":"North","percent":35}]),"apply",false,true);
    let before = d.export_fm();
    let step = json!({"op":"move_reference_images","materials":["East","North"],"delta":[-250,125,500]});
    apply(&mut d,json!([step]),"preview",false,true);
    for names in [json!([]),json!(["East","East"]),json!(["North","Gone"])] {
        let mut bad = step.clone();
        bad["materials"] = names;
        apply(&mut d,json!([bad]),"apply",false,false);
    }
    // At 2046 m the requested offset fits. The picture 3 m farther out
    // crosses the f32 step at 2048 m and must reject the whole move.
    apply(&mut d,json!([{"op":"move_reference_image","material":"North","delta":[2046000.121,0,0]}]),"preview",false,true);
    for delta in [json!([0,0,0]),json!([2046000.121,0,0])] {
        let mut bad = step.clone();
        bad["materials"] = json!(["North","East"]);
        bad["delta"] = delta;
        apply(&mut d,json!([bad]),"apply",false,false);
    }
    apply(&mut d,json!([step,step]),"apply",false,false);
    for guard in [
        json!({"op":"set_reference_lock","material":"East","locked":true}),
        json!({"op":"set_layer_state","name":"Plans","locked":true}),
        json!({"op":"set_layer_state","name":"Plans","visible":false}),
    ] {
        apply(&mut d,json!([guard]),"apply",false,true);
        apply(&mut d,json!([step]),"apply",false,false);
        apply(&mut d,json!([]),"undo",false,true);
        assert_eq!(d.export_fm(),before);
    }
    let reply = apply(&mut d,json!([step]),"apply",false,true);
    assert_eq!(reply["events"][0]["changes"]["reference_images_changed"],true);
    let after = d.export_fm();
    let mut expected:Value = serde_json::from_slice(&before).unwrap();
    expected["scene"]["reference_images"][0]["origin"] = json!([-0.25,0.125,0.5]);
    expected["scene"]["reference_images"][2]["origin"] = json!([2.75,0.125,0.5]);
    assert_eq!(serde_json::from_slice::<Value>(&after).unwrap(),expected);
    apply(&mut d,json!([]),"undo",false,true);
    assert_eq!(d.export_fm(),before);
    apply(&mut d,json!([]),"redo",false,true);
    assert_eq!(d.export_fm(),after);
    let mut opened = Document::from_fm(&after).unwrap();
    apply(&mut opened,json!([step]),"apply",false,true);
    assert_eq!(opened.reference_images()[2].origin,[2.5,0.25,1.]);
}

#[test]
fn reference_multi_group_releases_each_instance_in_stack_order_and_respects_layers() {
    for shared in [false,true] {
        let mut d = Document::default();
        apply(&mut d,json!([{"op":"define_layer","name":"Photos"}]),"apply",false,true);
        for (key,x) in [("West",500),("Loose",2000),("East",3500)] {
            if key == "East" {
                apply(&mut d,json!([{"op":"activate_layer","name":"Photos"}]),"apply",false,true);
            }
            apply(&mut d,json!([{"op":"place_reference_image","name":key,
                "origin":[x,0,0],"u":[1000,0,0],"v":[0,500,0],
                "image":{"pixels":[2,1],"metres":[1,0.5],"rgba":"/wAAfwAA/wA="}}]),"apply",false,true);
        }
        apply(&mut d,json!([{"op":"activate_layer","name":"Layer 0"}]),"apply",false,true);
        apply(&mut d,json!([{"op":"set_reference_opacity","material":"East","percent":40}]),"apply",false,true);
        let before = d.export_fm();
        let mut group = json!({"op":"group_reference_images","materials":["East","West"]});
        if shared { group["component"]=json!("Elevation"); }
        for names in [json!([]),json!(["East","East"]),json!(["East","Missing"])] {
            let mut bad = group.clone();
            bad["materials"] = names;
            apply(&mut d,json!([bad]),"apply",false,false);
        }
        apply(&mut d,json!([group]),"preview",false,true);
        let reply = apply(&mut d,json!([group]),"apply",false,true);
        let id = &reply["events"][0]["changes"]["created"][0];
        let bytes = d.export_fm();
        let file:Value = serde_json::from_slice(&bytes).unwrap();
        let row = &file["scene"]["groups"][0];
        assert_eq!(file["igz_format"],38);
        let mut small = Document::from_fm(&bytes).unwrap();
        let limit = formo_core::model::display::DrawingLimits { placements: 10, triangles: 3, edges: 16 };
        assert_eq!(small.bind_drawing(limit).unwrap_err().code, "display_limit");
        assert_eq!(small.export_fm(), bytes);
        assert_eq!(row["pictures"][0]["material"],"West");
        assert_eq!(row["pictures"][1]["material"],"East");
        assert_eq!(row["pictures"][1]["origin"],json!([3.,0.,0.]));
        assert!(row["layer"].is_null() && row["picture"].is_null());
        assert_eq!(row["component"],shared);
        assert_eq!(d.reference_images().len(),1);
        assert_eq!(d.reference_images()[0].material,"Loose");
        for case in 0..3 {
            let mut bad = file.clone();
            match case {
                0 => bad["igz_format"]=json!(37),
                1 => bad["scene"]["groups"][0]["pictures"][1]["material"]=json!("West"),
                _ => bad["scene"]["groups"][0]["picture"]=row["pictures"][0].clone(),
            }
            assert!(Document::from_fm(&serde_json::to_vec(&bad).unwrap()).is_err());
        }
        apply(&mut d,json!([]),"undo",false,true);
        assert_eq!(d.export_fm(),before);
        apply(&mut d,json!([]),"redo",false,false);
        apply(&mut d,json!([]),"redo",true,true);
        assert_eq!(d.export_fm(),bytes);
        let mut d = Document::from_fm(&bytes).unwrap();
        apply(&mut d,json!([{"op":"rename_layer","name":"Photos","new_name":"Plans"}]),"apply",false,true);
        apply(&mut d,json!([{"op":"rename_material","name":"East","new_name":"South"}]),"apply",false,true);
        let release = json!({"op":"ungroup_reference_image","id":id});
        apply(&mut d,json!([{"op":"set_layer_state","name":"Plans","locked":true}]),"apply",false,true);
        apply(&mut d,json!([release]),"apply",true,false);
        apply(&mut d,json!([{"op":"translate","target":{"id":id},"delta":[250,0,0]}]),"apply",false,false);
        apply(&mut d,json!([]),"undo",false,true);
        if shared {
            let copy = apply(&mut d,json!([{"op":"instance","target":{"id":id},"origin":[500,1000,0]}]),"apply",false,true);
            let other = &copy["events"][0]["changes"]["created"][0];
            let saved = d.export_fm();
            d = Document::from_fm(&saved).unwrap();
            assert_eq!(d.export_fm(),saved);
            apply(&mut d,json!([{"op":"ungroup_reference_image","id":other}]),"apply",true,true);
            assert_eq!(d.reference_images()[2].origin,[3.5,1.,0.]);
        }
        let start = d.export_fm();
        apply(&mut d,json!([release]),"preview",true,true);
        apply(&mut d,json!([release]),"apply",true,true);
        let rows = d.reference_images();
        let last = rows.len()-1;
        assert_eq!(last,if shared {4} else {2});
        assert_eq!(rows[last-1].material,if shared {"West (2)"} else {"West"});
        assert_eq!(rows[last].material,if shared {"South (2)"} else {"South"});
        assert_eq!(rows[last].origin,[3.5,0.,0.]);
        assert_eq!(rows[last].layer,"Plans");
        assert_eq!(rows[last].opacity,40);
        let end = d.export_fm();
        assert_eq!(Document::from_fm(&end).unwrap().export_fm(),end);
        apply(&mut d,json!([]),"undo",false,true);
        assert_eq!(d.export_fm(),start);
        apply(&mut d,json!([]),"redo",true,true);
        assert_eq!(d.export_fm(),end);
    }
}

#[test]
fn reference_group_and_named_component_keep_images_without_geometry() {
    for component in [false,true] {
        let mut d = Document::default();
        apply(&mut d,json!([{"op":"rectangle","size":[2000,1000]},
            {"op":"define_layer","name":"Plans"},{"op":"activate_layer","name":"Plans"}]),"apply",false,true);
        apply(&mut d,json!([{"op":"place_reference_image","name":"Survey",
            "origin":[1500,0,0],"u":[1000,0,0],"v":[0,500,0],
            "image":{"pixels":[2,1],"metres":[1,0.5],"rgba":"/wAAfwAA/wA="}}]),"apply",false,true);
        apply(&mut d,json!([{"op":"set_reference_opacity","material":"Survey","percent":40}]),"apply",false,true);
        apply(&mut d,json!([{"op":"activate_layer","name":"Layer 0"}]),"apply",false,true);
        let mut group = json!([{"op":"group_reference_image","material":"Survey"}]);
        if component { group[0]["component"] = json!("Facade"); }
        let before = d.export_fm();
        let mut blocked = Document::from_fm(&before).unwrap();
        apply(&mut blocked,json!([{"op":"set_reference_lock","material":"Survey","locked":true}]),"apply",false,true);
        apply(&mut blocked,group.clone(),"apply",false,false);
        apply(&mut d,group.clone(),"preview",false,true);
        let result = apply(&mut d,group.clone(),"apply",false,true);
        let change = &result["events"][0]["changes"];
        let id = &change["created"][0];
        assert_eq!(change["reference_images_changed"],true);
        assert!(d.reference_images().is_empty());
        let saved = d.export_fm();
        let fm:Value = serde_json::from_slice(&saved).unwrap();
        let scene = &fm["scene"];
        assert_eq!(fm["igz_format"],37);
        let holder = &scene["groups"][1];
        assert_eq!(holder["uid"],*id);
        assert_eq!(holder["component"],component);
        assert_eq!(holder["name"],if component {"Facade"} else {"Survey"});
        assert_eq!(holder["layer"],"Plans");
        assert_eq!(holder["picture"]["material"],"Survey");
        assert_eq!(holder["picture"]["opacity"],40);
        assert_eq!(scene["protos"][1],json!({"edges":[],"faces":[]}));
        let old:Value = serde_json::from_slice(&before).unwrap();
        for key in ["protos","groups"] { assert_eq!(scene[key][0],old["scene"][key][0]); }
        assert_eq!(scene["material_images"],old["scene"]["material_images"]);
        apply(&mut d,json!([]),"undo",false,true);
        assert_eq!(d.export_fm(),before);
        apply(&mut d,json!([]),"redo",true,true);
        assert_eq!(d.export_fm(),saved);
        let mut d = Document::from_fm(&saved).unwrap();
        assert_eq!(d.export_fm(),saved);
        let base = d.status().revision;
        let clip = d.capture_geometry(&base, &[], vec![(id.as_str().unwrap().to_owned(), vec![])]).unwrap();
        let empty = Document::default();
        if component {
            assert!(empty.import_component_clip(&d, &clip).is_err());
        } else {
            assert!(empty.import_geometry_clip(&d, &clip).is_err());
        }
        let copy = d.paste_geometry(&base, &[], &clip, [3., 0., 0.]);
        assert!(copy.ok && copy.events.len() == 1, "{copy:?}");
        let copied = d.export_fm();
        let duplicate: Value = serde_json::from_slice(&copied).unwrap();
        let rows = &duplicate["scene"]["groups"];
        assert_eq!(rows[1]["proto"] == rows[2]["proto"], component);
        assert_eq!(rows[2]["picture"].is_null(), component);
        assert_eq!(Document::from_fm(&copied).unwrap().export_fm(), copied);
        apply(&mut d,json!([]),"undo",false,true);
        assert_eq!(d.export_fm(),saved);
        for key in ["material","layer","u"] {
            let mut bad = fm.clone();
            bad["scene"]["groups"][1]["picture"][key] = if key=="u" { json!([0.,0.,0.]) } else {json!("missing")};
            assert!(Document::from_fm(&serde_json::to_vec(&bad).unwrap()).is_err());
        }
        let mut old_version = fm.clone();
        old_version["igz_format"] = json!(32);
        assert!(Document::from_fm(&serde_json::to_vec(&old_version).unwrap()).is_err());
        apply(&mut d,json!([{"op":"set_material_texture","name":"Survey","image":null}]),"apply",true,false);
        apply(&mut d,json!([{"op":"extrude","target":{"id":id},"height":1000}]),"apply",false,false);
        apply(&mut d,json!([{"op":"rename_material","name":"Survey","new_name":"Sheet"}]),"apply",false,true);
        apply(&mut d,json!([{"op":"rename_layer","name":"Plans","new_name":"Drawings"}]),"apply",false,true);
        let released = if component {
            let instance = apply(&mut d,json!([{"op":"instance","target":{"id":id},"origin":[3500,0,0]}]),"apply",false,true);
            instance["events"][0]["changes"]["created"][0].clone()
        } else { id.clone() };
        apply(&mut d,json!([{"op":"rotate","target":{"id":released},"axis":"z","degrees":90,"pivot":[0,0,0]}]),"apply",false,true);
        let moved = d.export_fm();
        let mut d = Document::from_fm(&moved).unwrap();
        assert_eq!(d.export_fm(),moved);
        let release = json!([{"op":"ungroup_reference_image","id":released}]);
        let mut blocked = Document::from_fm(&moved).unwrap();
        apply(&mut blocked,release.clone(),"apply",false,false);
        apply(&mut blocked,json!([{"op":"set_layer_state","name":"Drawings","locked":true}]),"apply",false,true);
        apply(&mut blocked,release.clone(),"apply",true,false);
        apply(&mut d,release.clone(),"preview",false,true);
        apply(&mut d,release.clone(),"apply",false,false);
        apply(&mut d,release,"apply",true,true);
        let image = &d.reference_images()[0];
        assert_eq!(image.material,"Sheet");
        assert_eq!(image.layer,"Drawings");
        assert_eq!(image.opacity,40);
        assert_eq!(image.origin,[0.,if component {3.5} else {1.5},0.]);
        assert_eq!(image.u,[0.,1.,0.]);
        assert_eq!(image.v,[-0.5,0.,0.]);
        let detached = d.export_fm();
        let file:Value = serde_json::from_slice(&detached).unwrap();
        assert_eq!(file["scene"]["groups"].as_array().unwrap().len(),if component {2} else {1});
        assert_eq!(Document::from_fm(&detached).unwrap().export_fm(),detached);
        apply(&mut d,json!([]),"undo",false,true);
        assert_eq!(d.export_fm(),moved);
        apply(&mut d,json!([]),"redo",true,true);
        assert_eq!(d.export_fm(),detached);
        if component {
            let second = json!([{"op":"ungroup_reference_image","id":id}]);
            apply(&mut d, second, "apply", true, true);
            let both = d.export_fm();
            let reopened = Document::from_fm(&both).unwrap();
            assert_eq!(reopened.export_fm(), both);
            let images = reopened.reference_images();
            assert_eq!(images.len(), 2);
            assert_eq!(images[0].material, "Sheet");
            assert_eq!(images[1].material, "Sheet (2)");
            assert_eq!(images[1].origin, [1.5,0.,0.]);
            assert_eq!(images[0].opacity, images[1].opacity);
            apply(&mut d,json!([]),"undo",false,true);
            assert_eq!(d.export_fm(),detached);
        }
    }
}

#[test]
fn reference_removal_confirms_the_exact_lock_state_preserves_stack_and_paint() {
    let mut d = Document::default();
    let id = apply(&mut d,json!([{"op":"rectangle","size":[2000,1000]},
        {"op":"define_layer","name":"Scans"},{"op":"activate_layer","name":"Scans"}]),
        "apply",false,true)["events"][0]["changes"]["created"][0].clone();
    for name in ["Below","Plan","Above"] {
        apply(&mut d,json!([{"op":"place_reference_image","name":name,
            "origin":[0,0,0],"u":[1000,0,0],"v":[0,500,0],
            "image":{"pixels":[2,1],"metres":[1,0.5],"rgba":"/wAAfwAA/wA="}}]),"apply",false,true);
    }
    apply(&mut d,json!([{"op":"activate_layer","name":"Layer 0"}]),"apply",false,true);
    apply(&mut d,json!([{"op":"set_reference_opacity","material":"Plan","percent":40}]),"apply",false,true);
    for back in [false,true] {
        let mut op = position(&mut d,&id,back,Value::Null)[0].clone();
        op["edit"] = json!({"kind":"paint_sample","material":"Plan","back":back,
            "placements":[[0,[1.,0.,0.,0.,0.,2.,0.,0.]]]});
        if back { op["edit"]["reference_opacity"] = json!(40); }
        apply(&mut d,json!([op]),"apply",false,true);
    }
    let op = json!([{"op":"remove_reference_image","material":"Plan"}]);
    let locked = json!([{"op":"remove_reference_image","material":"Plan","unlock":true}]);
    let before = d.export_fm();
    for (entry,resources,base) in [
        (EventEntry::Cli,true,d.status().revision),
        (EventEntry::Workbench,false,d.status().revision),
        (EventEntry::Workbench,true,"obsolete".into()),
    ] {
        let req = serde_json::from_value(json!({
            "version":1,"action":"apply","base":base,"steps":op,"unit":"mm"
        })).unwrap();
        let r = d.execute_from(Access { remove:true, resources, ..Access::OWNER },req,
            &RequestControl::default(), &EventSource { entry, ..Default::default() });
        assert!(!r.ok && r.events.is_empty());
        assert_eq!(d.export_fm(),before);
    }
    apply(&mut d,op.clone(),"apply",false,false);
    apply(&mut d,locked.clone(),"apply",true,false);
    apply(&mut d,json!([op[0],{"op":"remove_reference_image","material":"Above"}]),"apply",true,false);
    apply(&mut d,op.clone(),"preview",false,true);
    let reply = apply(&mut d,op.clone(),"apply",true,true);
    assert_eq!(reply["events"][0]["changes"]["reference_images_changed"],true);
    let after = d.export_fm();
    let mut expected: Value = serde_json::from_slice(&before).unwrap();
    expected["scene"]["reference_images"].as_array_mut().unwrap().remove(1);
    expected["igz_format"] = json!(32);
    assert_eq!(serde_json::from_slice::<Value>(&after).unwrap(),expected);
    apply(&mut d,op.clone(),"apply",true,false);
    apply(&mut d,json!([]),"undo",false,true);
    assert_eq!(d.export_fm(),before);
    apply(&mut d,json!([]),"redo",false,false);
    apply(&mut d,json!([]),"redo",true,true);
    assert_eq!(d.export_fm(),after);
    assert_eq!(Document::from_fm(&after).unwrap().export_fm(),after);
    apply(&mut d,json!([]),"undo",false,true);
    apply(&mut d,json!([{"op":"set_reference_lock","material":"Plan","locked":true}]),"apply",false,true);
    let protected = d.export_fm();
    let mut d = Document::from_fm(&protected).unwrap();
    apply(&mut d,op,"apply",true,false);
    apply(&mut d,locked.clone(),"apply",false,false);
    for state in [json!({"locked":true}),json!({"visible":false})] {
        let mut layer = json!({"op":"set_layer_state","name":"Scans"});
        layer.as_object_mut().unwrap().extend(state.as_object().unwrap().clone());
        apply(&mut d,json!([layer]),"apply",false,true);
        apply(&mut d,locked.clone(),"apply",true,false);
        apply(&mut d,json!([]),"undo",false,true);
    }
    apply(&mut d,locked,"apply",true,true);
    assert_eq!(d.export_fm(),after);
    apply(&mut d,json!([]),"undo",false,true);
    assert_eq!(d.export_fm(),protected);
}

fn layered_references() -> (Document, Value) {
    let mut d = Document::default();
    let made = apply(&mut d,json!([{"op":"rectangle","size":[1000,500]},
        {"op":"define_layer","name":"Plans"}]),"apply",false,true);
    for (name,x,opacity) in [("West",0,40),("Keep",1250,100),("East",2500,60)] {
        if name=="East" {
            apply(&mut d,json!([{"op":"activate_layer","name":"Plans"}]),"apply",false,true);
        }
        apply(&mut d,json!([{"op":"place_reference_image","name":name,
            "origin":[x,0,0],"u":[1000,0,0],"v":[0,500,0],
            "image":{"pixels":[2,1],"metres":[1,0.5],"rgba":"/wAAfwAA/wA="}}]),"apply",false,true);
        if opacity != 100 {
            apply(&mut d,json!([{"op":"set_reference_opacity","material":name,"percent":opacity}]),"apply",false,true);
        }
    }
    apply(&mut d,json!([{"op":"activate_layer","name":"Layer 0"}]),"apply",false,true);
    apply(&mut d,json!([{"op":"scale_reference_image","material":"East","anchor":[0.5,0.5],
        "factors":[-1.,1.]}]),"apply",false,true);
    (d, made["events"][0]["changes"]["created"][0].clone())
}

#[test]
fn reference_layer_keeps_order_shared_paint_and_history_after_reopening() {
    use formo_api::EventTopic;
    let (mut d, id) = layered_references();
    for back in [false, true] {
        let mut op = position(&mut d, &id, back, Value::Null)[0].clone();
        op["edit"] = json!({"kind":"paint_sample","material":"West","back":back,
            "placements":[[0,[1.,0.,0.,0.,0.,2.,0.,0.]]]});
        if back {
            op["edit"]["reference_opacity"] = json!(40);
        }
        apply(&mut d, json!([op]), "apply", false, true);
    }
    let before = d.export_fm();
    let selected = vec!["East".to_owned(), "West".to_owned()];
    let check = |doc: &Document, e: &formo_api::Event| {
        assert!(e.changes.reference_images_changed);
        assert!(e.changes.topics.contains(&EventTopic::Layers));
        assert!(e.changes.topics.contains(&EventTopic::DocumentData));
        assert_eq!(doc.reference_layer_materials(e, &[]).unwrap(), selected);
        assert!(doc
            .reference_layer_materials(e, &[id.as_str().unwrap().to_owned()])
            .is_none());
        let foreign = serde_json::from_value(json!(e)).unwrap();
        assert!(doc.reference_layer_materials(&foreign, &[]).is_none());
    };
    let result = d.assign_reference_layer(&d.status().revision, selected.clone(), "Overlay", true);
    assert!(result.ok && result.events.len() == 1, "{result:?}");
    let event = &result.events[0];
    assert_eq!(event.changes.layers_added, ["Overlay"]);
    check(&d, event);
    let after = d.export_fm();
    // Construct the expected layer record through the ordinary resource command.
    // Only the two material-keyed rows may differ from that snapshot.
    let mut layer_only = Document::from_fm(&before).unwrap();
    apply(
        &mut layer_only,
        json!([{"op":"define_layer","name":"Overlay"}]),
        "apply",
        false,
        true,
    );
    let mut expected: Value = serde_json::from_slice(&layer_only.export_fm()).unwrap();
    let compare = |doc: &Document, expected: &Value| {
        assert_eq!(
            &serde_json::from_slice::<Value>(&doc.export_fm()).unwrap(),
            expected
        );
    };
    for i in [0usize, 2] {
        expected["scene"]["reference_images"][i]["layer"] = json!("Overlay");
    }
    compare(&d, &expected);
    let history = |doc: &mut Document, action: &str, resources: bool| {
        let request = serde_json::from_value(json!({
            "version":1,"action":action,"base":doc.status().revision,"steps":[]
        }))
        .unwrap();
        doc.execute_from(
            Access {
                resources,
                ..Access::OWNER
            },
            request,
            &RequestControl::default(),
            &EventSource {
                entry: EventEntry::Workbench,
                ..Default::default()
            },
        )
    };
    for (action, snapshot) in [("undo", &before), ("redo", &after)] {
        let status = d.status();
        let bytes = d.export_fm();
        let blocked = history(&mut d, action, false);
        assert!(
            !blocked.ok && blocked.events.is_empty() && blocked.results.is_empty(),
            "{blocked:?}"
        );
        assert_eq!(d.status(), status);
        assert_eq!(d.export_fm(), bytes);
        let done = history(&mut d, action, true);
        assert!(done.ok && done.events.len() == 1, "{done:?}");
        check(&d, &done.events[0]);
        assert!(d.reference_layer_materials(event, &[]).is_none());
        assert_eq!(&d.export_fm(), snapshot);
    }
    let mut opened = Document::from_fm(&after).unwrap();
    assert_eq!(opened.export_fm(), after);
    assert!(opened.reference_layer_materials(event, &[]).is_none());
    let only = opened.assign_reference_layer(&opened.status().revision, vec!["West".into()], "Layer 0", false);
    assert!(only.ok && only.events.len() == 1, "{only:?}");
    let single = &only.events[0];
    assert_eq!(opened.reference_layer_materials(single, &[]).unwrap(), ["West"]);
    expected["scene"]["reference_images"][0]["layer"] = json!("Layer 0");
    compare(&opened, &expected);
    let status = opened.status();
    let denied = history(&mut opened, "undo", false);
    assert!(!denied.ok && denied.events.is_empty());
    assert_eq!(opened.status(), status);
    compare(&opened, &expected);
    let single_bytes = opened.export_fm();
    // West is already on Layer 0. It still belongs to this selection.
    let assign = |doc: &mut Document| {
        doc.assign_reference_layer(&doc.status().revision, selected.clone(), "Layer 0", false)
    };
    let mixed = assign(&mut opened);
    assert!(mixed.ok && mixed.events.len() == 1, "{mixed:?}");
    assert!(mixed.events[0].changes.layers_added.is_empty());
    check(&opened, &mixed.events[0]);
    expected["scene"]["reference_images"][2]["layer"] = json!("Layer 0");
    compare(&opened, &expected);
    let status = opened.status();
    let skip = assign(&mut opened);
    assert!(
        skip.ok && skip.events.is_empty() && skip.results.is_empty(),
        "{skip:?}"
    );
    assert_eq!(opened.status(), status);
    check(&opened, &mixed.events[0]);
    compare(&opened, &expected);
    let undo = history(&mut opened, "undo", true);
    check(&opened, &undo.events[0]);
    assert_eq!(opened.export_fm(), single_bytes);
    let redo = history(&mut opened, "redo", true);
    check(&opened, &redo.events[0]);
    compare(&opened, &expected);
    let reset = opened.export_fm();
    let mut moved = Document::from_fm(&reset).unwrap();
    apply(
        &mut moved,
        json!([{"op":"move_reference_image","material":"West","delta":[250,0,0]}]),
        "apply",
        false,
        true,
    );

    expected["scene"]["reference_images"][0]["origin"] = json!([0.25, 0., 0.]);
    compare(&moved, &expected);
    let restored = history(&mut moved, "undo", true);
    assert!(moved
        .reference_layer_materials(&restored.events[0], &[])
        .is_none());
    assert_eq!(moved.export_fm(), reset);
}

#[test]
fn reference_layer_rejects_invalid_keys_locked_pictures_and_blocked_layers_atomically() {
    let (mut d, id) = layered_references();
    let stale = d.status().revision;
    apply(
        &mut d,
        json!([{"op":"define_material","name":"Ink","rgb":[50,100,150]}]),
        "apply",
        false,
        true,
    );
    let before = d.export_fm();
    let reject = |doc: &mut Document, keys: &[&str], layer: &str, create, stale_request| {
        let status = doc.status();
        let bytes = doc.export_fm();
        let base = if stale_request { &stale } else { &status.revision };
        let result = doc.assign_reference_layer(
            base,
            keys.iter().map(|s| (*s).to_owned()).collect(),
            layer,
            create,
        );
        assert!(
            !result.ok && result.results.is_empty() && result.events.is_empty(),
            "{result:?}"
        );
        assert_eq!(doc.status(), status);
        assert_eq!(doc.export_fm(), bytes);
    };
    let pair = &["West", "East"][..];
    reject(&mut d, pair, "Overlay", true, true);
    for keys in [
        &[][..],
        &[""][..],
        &["East", "East"][..],
        &["West", "missing"][..],
        &["West", "Ink"][..],
        &["West", id.as_str().unwrap()][..],
    ] {
        reject(&mut d, keys, "Overlay", true, false);
    }
    for (name, create) in [("Plans", true), ("Missing", false), (" ", true)] {
        reject(&mut d, pair, name, create, false);
    }
    for block in [
        json!({"op":"set_reference_lock","material":"East","locked":true}),
        json!({"op":"set_layer_state","name":"Plans","visible":false}),
        json!({"op":"set_layer_state","name":"Plans","locked":true}),
        json!({"op":"group_reference_image","material":"East"}),
    ] {
        apply(&mut d, json!([block]), "apply", false, true);
        reject(&mut d, pair, "Overlay", true, false);
        reject(&mut d, pair, "Plans", false, false);
        reject(&mut d, &["East"], "Plans", false, false);
        if block["op"] == "set_layer_state" {
            reject(&mut d, &["West"], "Plans", false, false);
        }
        apply(&mut d, json!([]), "undo", false, true);
        assert_eq!(d.export_fm(), before);
    }
}

#[test]
fn reference_multi_review_preserves_order_paint_and_history_and_rejects_stale_or_locked_rows() {
    for explode in [false,true] {
        let (mut d, _) = layered_references();
        let before = d.export_fm();
        let old:Value = serde_json::from_slice(&before).unwrap();
        let lock = json!([{"op":"lock_reference_images","materials":["East","West"]}]);
        apply(&mut d,lock.clone(),"preview",false,true);
        apply(&mut d,lock.clone(),"apply",false,true);
        assert_eq!(d.reference_images().iter().map(|r|r.locked).collect::<Vec<_>>(),[true,false,true]);
        apply(&mut d,lock.clone(),"apply",false,false);
        apply(&mut d,json!([]),"undo",false,true);
        assert_eq!(d.export_fm(),before);
        let op = if explode { "explode_reference_images" } else { "remove_reference_images" };
        let step = json!({"op":op,"materials":["East","West"]});
        for bad in [json!([]),json!(["West"]),json!(["West","West"]),json!(["West","missing"])] {
            apply(&mut d,json!([{"op":op,"materials":bad}]),"apply",true,false);
        }
        for gate in [
            json!({"op":"set_reference_lock","material":"East","locked":true}),
            json!({"op":"set_layer_state","name":"Plans","locked":true}),
            json!({"op":"set_layer_state","name":"Plans","visible":false}),
        ] {
            apply(&mut d,json!([gate]),"apply",false,true);
            apply(&mut d,lock.clone(),"apply",false,false);
            apply(&mut d,json!([step]),"apply",true,false);
            apply(&mut d,json!([]),"undo",false,true);
        }
        for (entry,resources,base) in [
            (EventEntry::Cli,true,d.status().revision),
            (EventEntry::Workbench,false,d.status().revision),
            (EventEntry::Workbench,true,"obsolete".into()),
        ] {
            let req = serde_json::from_value(json!({"version":1,"action":"apply","base":base,"steps":[step]})).unwrap();
            let r = d.execute_from(Access { remove:true, resources, ..Access::OWNER },req,
                &RequestControl::default(), &EventSource { entry, ..Default::default() });
            assert!(!r.ok && r.events.is_empty());
            assert_eq!(d.export_fm(),before);
        }
        apply(&mut d,json!([step]),"apply",false,false);
        apply(&mut d,json!([step,step]),"apply",true,false);
        apply(&mut d,json!([step]),"preview",false,true);
        let result = apply(&mut d,json!([step]),"apply",true,true);
        let changes = &result["events"][0]["changes"];
        assert_eq!(changes["reference_images_changed"],true);
        let after = d.export_fm();
        let file: Value = serde_json::from_slice(&after).unwrap();
        let scene = &file["scene"];
        assert_eq!(scene["reference_images"],json!([old["scene"]["reference_images"][1]]));
        if explode {
            assert_eq!(changes["created"].as_array().unwrap().len(),2);
            for key in ["groups","protos"] { assert_eq!(scene[key][0],old["scene"][key][0]); }
            for (i,name,paint,alpha,sign) in [(1,"West","West · 40%",51,1.),(2,"East","East · 60%",76,-1.)] {
                let g = &scene["groups"][i];
                assert_eq!(g["name"],name);
                let proto = g["children"][0]["proto"].as_u64().unwrap() as usize;
                let f = &scene["protos"][proto]["faces"][0];
                assert_eq!(f["mat"],paint);
                assert_eq!(f["back"]["mat"],paint);
                assert_eq!(f["front_uv"][0],sign);
                assert_eq!(f["back_uv"],f["front_uv"]);
                assert_eq!(d.textures().get(paint).unwrap().rgba[3],alpha);
                assert_eq!(d.textures().get(name).unwrap().rgba[3],127);
            }
            assert_eq!(scene["groups"][2]["layer"],"Plans");
        } else {
            let mut expected = old["scene"].clone();
            expected["reference_images"] = scene["reference_images"].clone();
            assert_eq!(scene,&expected);
        }
        apply(&mut d,json!([]),"undo",false,true);
        assert_eq!(d.export_fm(),before);
        apply(&mut d,json!([]),"redo",false,false);
        apply(&mut d,json!([]),"redo",true,true);
        assert_eq!(d.export_fm(),after);
        assert_eq!(Document::from_fm(&after).unwrap().export_fm(),after);
    }
}

#[test]
fn reference_multi_explode_charges_all_new_tiles_and_reuses_existing_samples() {
    let mut d = Document::default();
    for name in ["A","B"] {
        apply(&mut d,json!([{"op":"place_reference_image","name":name,
            "origin":[0,0,0],"u":[1000,0,0],"v":[0,500,0],
            "image":{"pixels":[2,1],"metres":[1,0.5],"rgba":"/wAA/wAA//8="}}]),"apply",false,true);
        apply(&mut d,json!([{"op":"set_reference_opacity","material":name,"percent":40}]),"apply",false,true);
    }
    for i in 2..255 {
        let name = format!("Spare {i}");
        apply(&mut d,json!([{"op":"define_material","name":name,"rgb":[255,255,255]},
            image(&name,RED_BLUE)]),"apply",false,true);
    }
    let mut d = Document::from_fm(&d.export_fm()).unwrap();
    let steps = json!([{"op":"explode_reference_images","materials":["A","B"]}]);
    for action in ["preview","apply"] {
        let err = apply(&mut d,steps.clone(),action,true,false);
        assert_eq!(err["error"]["code"],"limit");
        assert_eq!(d.textures().iter().count(),255);
    }
    // A reusable faded sample leaves one slot for the other picture.
    apply(&mut d,json!([{"op":"set_material_texture","name":"Spare 254","image":null}]),"apply",true,true);
    apply(&mut d,json!([{"op":"define_material","name":"A · 40%","rgb":[255,255,255]},
        {"op":"set_material_texture","name":"A · 40%","image":{"pixels":[2,1],"metres":[1,0.5],
            "rgba":"/wAAZgAA/2Y="}}]),"apply",false,true);
    let before = d.export_fm();
    apply(&mut d,steps,"apply",true,true);
    assert_eq!(d.textures().iter().count(),256);
    for name in ["A · 40%","B · 40%"] { assert_eq!(d.textures().get(name).unwrap().rgba[3],102); }
    apply(&mut d,json!([]),"undo",false,true);
    assert_eq!(d.export_fm(),before);
}

#[test]
fn reference_multi_explode_last_failure_rolls_back_earlier_group_and_pixels() {
    let mut d = Document::default();
    for (name,x) in [("Near",0.),("Far",4096000.2)] {
        apply(&mut d,json!([{"op":"place_reference_image","name":name,
            "origin":[x,0,0],"u":[8000,0,0],"v":[0,4000,0],
            "image":{"pixels":[2,1],"metres":[8,4],"rgba":"/wAA/wAA//8="}}]),"apply",false,true);
        apply(&mut d,json!([{"op":"set_reference_opacity","material":name,"percent":60}]),"apply",false,true);
    }
    for action in ["preview","apply"] {
        let err = apply(&mut d,json!([{"op":"explode_reference_images","materials":["Near","Far"]}]),action,true,false);
        assert_eq!(err["error"]["code"],"precision");
        assert_eq!(d.textures().iter().count(),2);
    }
}

#[test]
fn reference_explode_refuses_lossy_origin_without_leaking_faded_material() {
    let mut d = Document::default();
    apply(&mut d,json!([{"op":"place_reference_image","name":"Far",
        "origin":[4096000.2,0,0],"u":[8000,0,0],"v":[0,4000,0],
        "image":{"pixels":[2,1],"metres":[8,4],"rgba":"/wAA/wAA//8="}}]),"apply",false,true);
    apply(&mut d,json!([{"op":"set_reference_opacity","material":"Far","percent":60}]),"apply",false,true);
    let op = json!([{"op":"explode_reference_image","material":"Far"}]);
    for action in ["preview","apply"] {
        let err = apply(&mut d,op.clone(),action,true,false);
        assert_eq!(err["error"]["code"],"precision");
        assert_eq!(d.textures().iter().count(),1);
    }
}

#[test]
fn reference_explode_preserves_mirrored_uv_opacity_and_other_placements() {
    let mut d = Document::default();
    apply(&mut d,json!([{"op":"rectangle","size":[1000,500]},
        {"op":"define_layer","name":"Scans"},{"op":"activate_layer","name":"Scans"}]),"apply",false,true);
    for name in ["Plan","Other"] {
        apply(&mut d,json!([{"op":"place_reference_image","name":name,
            "origin":[0,0,0],"u":[1000,0,0],"v":[0,500,0],
            "image":{"pixels":[2,1],"metres":[1,0.5],"rgba":"/wAAfwAA/wA="}}]),"apply",false,true);
    }
    apply(&mut d,json!([{"op":"activate_layer","name":"Layer 0"}]),"apply",false,true);
    apply(&mut d,json!([{"op":"scale_reference_image","material":"Plan","anchor":[0.5,0.5],"factors":[-1.,2.]}]),"apply",false,true);
    apply(&mut d,json!([{"op":"set_reference_opacity","material":"Plan","percent":40}]),"apply",false,true);
    let op = json!([{"op":"explode_reference_image","material":"Plan"}]);
    let before = d.export_fm();
    let old: Value = serde_json::from_slice(&before).unwrap();
    apply(&mut d,op.clone(),"apply",false,false);
    apply(&mut d,json!([op[0],op[0]]),"apply",true,false);
    for state in [json!({"locked":true}),json!({"visible":false})] {
        let mut layer = json!({"op":"set_layer_state","name":"Scans"});
        layer.as_object_mut().unwrap().extend(state.as_object().unwrap().clone());
        apply(&mut d,json!([layer]),"apply",false,true);
        apply(&mut d,op.clone(),"apply",true,false);
        apply(&mut d,json!([]),"undo",false,true);
    }
    apply(&mut d,json!([{"op":"set_reference_lock","material":"Plan","locked":true}]),"apply",false,true);
    apply(&mut d,op.clone(),"apply",true,false);
    apply(&mut d,json!([]),"undo",false,true);
    for (entry,resources,base) in [
        (EventEntry::Cli,true,d.status().revision),
        (EventEntry::Workbench,false,d.status().revision),
        (EventEntry::Workbench,true,"obsolete".into()),
    ] {
        let req = serde_json::from_value(json!({
            "version":1,"action":"apply","base":base,"steps":op,"unit":"mm"
        })).unwrap();
        let r = d.execute_from(Access { remove:true, resources, ..Access::OWNER },req,
            &RequestControl::default(), &EventSource { entry, ..Default::default() });
        assert!(!r.ok && r.events.is_empty());
        assert_eq!(d.export_fm(),before);
    }
    apply(&mut d,op.clone(),"preview",false,true);
    let reply = apply(&mut d,op.clone(),"apply",true,true);
    let changes = &reply["events"][0]["changes"];
    assert_eq!(changes["reference_images_changed"],true);
    assert_eq!(changes["created"].as_array().unwrap().len(),1);
    let after = d.export_fm();
    let doc: Value = serde_json::from_slice(&after).unwrap();
    let scene = &doc["scene"];
    assert_eq!(scene["reference_images"],json!([old["scene"]["reference_images"][1]]));
    for key in ["protos","groups"] {
        assert_eq!(scene[key][0],old["scene"][key][0]);
    }
    let g = &scene["groups"][1];
    assert_eq!(g["name"],"Plan");
    assert_eq!(g["layer"],"Scans");
    assert_eq!(g["children"].as_array().unwrap().len(),1);
    let proto = g["children"][0]["proto"].as_u64().unwrap() as usize;
    let f = &scene["protos"][proto]["faces"][0];
    assert_eq!(f["mat"],"Plan · 40%");
    assert_eq!(f["back"]["mat"],f["mat"],"{f}");
    assert_eq!(f["front_uv"],json!([-1.,0.,0.,0.,0.,1.,0.,0.]));
    assert_eq!(f["back_uv"],f["front_uv"]);
    assert_eq!(f["vertices"],json!([[0.,0.,0.],[-1.,0.,0.],[-1.,1.,0.],[0.,1.,0.]]));
    assert_eq!(&*d.textures().get("Plan · 40%").unwrap().rgba,&[255,0,0,51,0,0,255,0]);
    assert_eq!(&*d.textures().get("Plan").unwrap().rgba,&[255,0,0,127,0,0,255,0]);
    apply(&mut d,op,"apply",true,false);
    apply(&mut d,json!([]),"undo",false,true);
    assert_eq!(d.export_fm(),before);
    apply(&mut d,json!([]),"redo",false,false);
    apply(&mut d,json!([]),"redo",true,true);
    assert_eq!(d.export_fm(),after);
    let mut d = Document::from_fm(&after).unwrap();
    assert_eq!(d.export_fm(),after);
    apply(&mut d,json!([{"op":"rotate_reference_image","material":"Other",
        "axis":[1.,1.,0.],"pivot":[0,0,0],"degrees":31.}]),"apply",false,true);
    apply(&mut d,json!([{"op":"explode_reference_image","material":"Other"}]),"apply",true,true);
    assert!(d.reference_images().is_empty());
    assert_eq!(d.textures().iter().count(),3);
    let saved = d.export_fm();
    assert_eq!(Document::from_fm(&saved).unwrap().export_fm(),saved);
}

#[test]
fn reference_lock_is_per_picture_persistent_and_separate_from_layer_permissions() {
    let mut d = Document::default();
    apply(&mut d,json!([{"op":"define_layer","name":"Survey"},{"op":"activate_layer","name":"Survey"}]),"apply",false,true);
    for name in ["Plan", "Other"] {
        apply(&mut d,json!([{"op":"place_reference_image","name":name,
            "origin":[0,0,1000],"u":[1000,0,0],"v":[0,500,0],
            "image":{"pixels":[2,1],"metres":[1,0.5],"rgba":"/wAA/wAA//8="}}]),"apply",false,true);
    }
    apply(&mut d,json!([{"op":"scale_reference_image","material":"Plan","anchor":[0.5,0.5],"factors":[-1.5,1.]}]),"apply",false,true);
    let lock = |locked| json!([{"op":"set_reference_lock","material":"Plan","locked":locked}]);
    let before = d.export_fm();
    let mut expected: Value = serde_json::from_slice(&before).unwrap();
    assert_eq!(expected["igz_format"],35);
    apply(&mut d,lock(false),"apply",false,false);
    apply(&mut d,lock(true),"preview",false,true);
    let reply = apply(&mut d,lock(true),"apply",false,true);
    assert_eq!(reply["events"][0]["changes"]["reference_images_changed"],true);
    let after = d.export_fm();
    expected["igz_format"] = json!(36);
    expected["scene"]["reference_images"][0]["locked"] = json!(true);
    assert_eq!(serde_json::from_slice::<Value>(&after).unwrap(),expected);
    for version in 32..=35 {
        expected["igz_format"] = json!(version);
        assert!(Document::from_fm(&serde_json::to_vec(&expected).unwrap()).is_err());
    }
    expected["igz_format"] = json!(36);
    expected["scene"]["reference_images"][0]["locked"] = json!(false);
    assert!(Document::from_fm(&serde_json::to_vec(&expected).unwrap()).is_err());
    apply(&mut d,json!([]),"undo",false,true);
    assert_eq!(d.export_fm(),before);
    apply(&mut d,json!([]),"redo",false,true);
    assert_eq!(d.export_fm(),after);
    let mut d = Document::from_fm(&after).unwrap();
    for bad in [
        lock(true),
        json!([{"op":"move_reference_image","material":"Plan","delta":[100,0,0]}]),
        json!([{"op":"rotate_reference_image","material":"Plan","pivot":[0,0,0],"axis":"z","degrees":45}]),
        json!([{"op":"resize_reference_image","material":"Plan","width":1500}]),
        json!([{"op":"scale_reference_image","material":"Plan","anchor":[0.,0.],"factors":[2.,1.]}]),
        json!([{"op":"set_reference_opacity","material":"Plan","percent":75}]),
        json!([lock(false)[0],lock(true)[0]]),
    ] {
        apply(&mut d,bad,"apply",false,false);
    }
    apply(&mut d,json!([{"op":"move_reference_image","material":"Other","delta":[100,0,0]}]),"apply",false,true);
    assert_eq!(d.reference_images()[1].origin,[0.1,0.,1.]);
    apply(&mut d,json!([]),"undo",false,true);
    for state in [json!({"locked":true}),json!({"visible":false})] {
        let mut op = json!({"op":"set_layer_state","name":"Survey"});
        op.as_object_mut().unwrap().extend(state.as_object().unwrap().clone());
        apply(&mut d,json!([op]),"apply",false,true);
        apply(&mut d,lock(false),"apply",false,false);
        apply(&mut d,json!([]),"undo",false,true);
    }
    for (entry,resources,base) in [
        (EventEntry::Cli,true,d.status().revision),
        (EventEntry::Workbench,false,d.status().revision),
        (EventEntry::Workbench,true,"obsolete".into()),
    ] {
        let req = serde_json::from_value(json!({
            "version":1,"action":"apply","base":base,"steps":lock(false),"unit":"mm"
        })).unwrap();
        let r = d.execute_from(Access { resources, ..Access::OWNER },req,
            &RequestControl::default(), &EventSource { entry, ..Default::default() });
        assert!(!r.ok && r.events.is_empty());
        assert_eq!(d.export_fm(),after);
    }
    apply(&mut d,lock(false),"apply",false,true);
    assert_eq!(d.export_fm(),before);
}

#[test]
fn reference_grip_retype_checks_the_head_and_restores_failed_replans() {
    use formo_core::model::ProfileValue;
    let mut d = Document::default();
    apply(&mut d,json!([{"op":"place_reference_image","name":"Plan",
        "origin":[0,0,0],"u":[1000,0,0],"v":[0,500,0],
        "image":{"pixels":[2,1],"metres":[1,0.5],"rgba":"/wAA/wAA//8="}}]),"apply",false,true);
    let before = d.export_fm();
    let initial = d.status().revision;
    let request = serde_json::from_value(json!({"version":1,"action":"apply","unit":"m","base":initial,
        "steps":[{"op":"scale_reference_image","material":"Plan","anchor":[0.5,0.5],"factors":[2.,1.]}]})).unwrap();
    let first = d.execute_gesture(request);
    assert!(first.ok && first.events.len()==1);
    let original = d.export_fm();
    let selected = |m:&str, f| ProfileValue::ScaleReference { material:m.into(), factors:[f,1.] };
    for (base,path,edit) in [
        (&initial,vec![],selected("Plan",3.)),
        (&first.revision,vec!["child".into()],selected("Plan",3.)),
        (&first.revision,vec![],selected("Other",3.)),
        (&first.revision,vec![],selected("Plan",2.)),
        (&first.revision,vec![],selected("Plan",0.)),
        (&first.revision,vec![],selected("Plan",1e8)),
    ] {
        let r = d.revise_profile(base,&path,edit);
        assert!(!r.ok && r.events.is_empty());
        assert_eq!(d.export_fm(),original);
        assert_eq!(d.status().revision,first.revision);
    }
    let result = d.revise_profile(&first.revision,&[],selected("Plan",-0.5));
    assert!(result.ok && result.events.len()==1 && result.events[0].changes.reference_images_changed);
    assert_eq!(d.reference_images()[0].origin,[0.75,0.,0.]);
    assert_eq!(d.reference_images()[0].u,[-0.5,0.,0.]);
    let after = d.export_fm();
    apply(&mut d,json!([]),"undo",false,true);
    assert_eq!(d.export_fm(),before);
    apply(&mut d,json!([]),"redo",false,true);
    assert_eq!(d.export_fm(),after);
}

#[test]
fn reference_grip_scale_mirrors_local_axes_preserves_paint_and_checks_format() {
    let mut d = Document::default();
    apply(&mut d,json!([{"op":"place_reference_image","name":"Plan",
        "origin":[1000,2000,3000],"u":[0,1000,0],"v":[0,0,500],
        "image":{"pixels":[2,1],"metres":[1,0.5],"rgba":"/wAA/wAA//8="}}]),"apply",false,true);
    let before = d.export_fm();
    let scale = |anchor:[f64;2],factors:[f64;2]| json!([{"op":"scale_reference_image",
        "material":"Plan","anchor":anchor,"factors":factors}]);
    for bad in [scale([0.,0.],[0.,1.]),scale([2.,0.],[1.,2.]),scale([0.,0.],[1.,1.]),
        scale([0.,0.],[1.,1e8]),scale([0.,0.],[1e-6,1.]),scale([0.,0.],[1.000000001,1.])] {
        apply(&mut d,bad,"apply",false,false);
        assert_eq!(before,d.export_fm());
    }
    let stretch = scale([0.5,1.],[-2.,1.5]);
    apply(&mut d,stretch.clone(),"preview",false,true);
    assert_eq!(before,d.export_fm());
    let r = apply(&mut d,stretch,"apply",false,true);
    assert_eq!(r["events"][0]["changes"]["reference_images_changed"],true);
    let after = d.export_fm();
    let mut expected: Value = serde_json::from_slice(&before).unwrap();
    expected["igz_format"] = json!(35);
    let row = &mut expected["scene"]["reference_images"][0];
    row["origin"] = json!([1.,3.5,2.75]);
    row["u"] = json!([0.,-2.,0.]);
    row["v"] = json!([0.,0.,0.75]);
    assert_eq!(serde_json::from_slice::<Value>(&after).unwrap(),expected);
    for v in [32,33,34] {
        expected["igz_format"] = json!(v);
        assert!(Document::from_fm(&serde_json::to_vec(&expected).unwrap()).is_err());
    }
    expected["igz_format"] = json!(35);
    expected["scene"]["reference_images"][0]["v"] = json!([0.,0.01,0.75]);
    assert!(Document::from_fm(&serde_json::to_vec(&expected).unwrap()).is_err());
    apply(&mut d,json!([]),"undo",false,true);
    assert_eq!(d.export_fm(),before);
    apply(&mut d,json!([]),"redo",false,true);
    assert_eq!(d.export_fm(),after);
    let mut d = Document::from_fm(&after).unwrap();
    apply(&mut d,json!([{"op":"rotate_reference_image","material":"Plan","pivot":[0,0,0],
        "axis":"y","degrees":90}]),"apply",false,true);
    apply(&mut d,scale([0.5,1.],[-0.5,2./3.]),"apply",false,true);
    assert_eq!(serde_json::from_slice::<Value>(&d.export_fm()).unwrap()["igz_format"],32);
    apply(&mut d,scale([1.,0.],[2.,2.]),"apply",false,true);
    assert_eq!(serde_json::from_slice::<Value>(&d.export_fm()).unwrap()["igz_format"],34);
}

#[test]
fn reference_width_format_tracks_the_plane_not_the_command() {
    let mut d = Document::default();
    apply(&mut d,json!([{"op":"place_reference_image","name":"Plan",
        "origin":[2000000,0,0],"u":[1000,0,0],"v":[0,500,0],
        "image":{"pixels":[2,1],"metres":[1,0.5],"rgba":"/wAA/wAA//8="}}]),"apply",false,true);
    let original = d.export_fm();
    let mut bad: Value = serde_json::from_slice(&original).unwrap();
    bad["igz_format"] = json!(34);
    assert!(Document::from_fm(&serde_json::to_vec(&bad).unwrap()).is_err());
    let fit = |width:f64| json!([{"op":"resize_reference_image","material":"Plan","width":width}]);
    // At x = 2000 m, a 0.06 mm change can disappear in the viewport.
    apply(&mut d,fit(1500.06),"apply",false,false);
    apply(&mut d,fit(1500.),"apply",false,true);
    let mut bad: Value = serde_json::from_slice(&d.export_fm()).unwrap();
    bad["scene"]["reference_images"][0]["u"] = json!([1.50006,0.,0.]);
    bad["scene"]["reference_images"][0]["v"] = json!([0.,0.75003,0.]);
    assert!(Document::from_fm(&serde_json::to_vec(&bad).unwrap()).is_err());
    let fade = |p| json!([{"op":"set_reference_opacity","material":"Plan","percent":p}]);
    apply(&mut d,fade(40),"apply",false,true);
    let mut saved: Value = serde_json::from_slice(&d.export_fm()).unwrap();
    assert_eq!(saved["igz_format"],34);
    saved["igz_format"] = json!(33);
    assert!(Document::from_fm(&serde_json::to_vec(&saved).unwrap()).is_err());
    let mut d = Document::from_fm(&d.export_fm()).unwrap();
    apply(&mut d,fit(1000.),"apply",false,true);
    assert_eq!(serde_json::from_slice::<Value>(&d.export_fm()).unwrap()["igz_format"],33);
    apply(&mut d,fade(100),"apply",false,true);
    assert_eq!(d.export_fm(),original);
}

#[test]
fn reference_width_restores_pixels_keeps_tile_and_can_move_after_reopen() {
    let mut d = Document::default();
    apply(&mut d,json!([{"op":"define_layer","name":"Plans"},{"op":"activate_layer","name":"Plans"}]),"apply",false,true);
    // A stretched, tilted placement of a 2:1 image. Both references use the same pixels.
    for name in ["Keep","Plan"] {
        apply(&mut d,json!([{"op":"place_reference_image","name":name,
            "origin":[1000,2000,3000],"u":[1000,0,0],"v":[0,600,800],
            "image":{"pixels":[2,1],"metres":[1,1],"rgba":"/wAA/wAA//8="}}]),"apply",false,true);
    }
    let edit = |width:f64| json!({"op":"resize_reference_image","material":"Plan","width":width});
    let steps = json!([edit(1500.)]);
    let before = d.export_fm();
    for bad in [json!([edit(0.)]),json!([edit(-1.)]),json!([edit(0.15)]),json!([edit(1e12)]),
        json!([edit(1000.), edit(2000.)]),json!([{"op":"resize_reference_image","material":"Gone","width":1000}])] {
        apply(&mut d,bad,"apply",false,false);
    }
    for (entry,resources,base) in [
        (EventEntry::Cli,true,d.status().revision),
        (EventEntry::Workbench,false,d.status().revision),
        (EventEntry::Workbench,true,"obsolete".into()),
    ] {
        let req = serde_json::from_value(json!({
            "version":1,"action":"apply","base":base,"steps":steps,"unit":"mm"
        })).unwrap();
        let reply = d.execute_from(Access { resources, ..Access::OWNER },req,
            &RequestControl::default(), &EventSource { entry, ..Default::default() });
        assert!(!reply.ok && reply.events.is_empty());
        assert_eq!(d.export_fm(),before);
    }
    for state in [json!({"locked":true}),json!({"visible":false})] {
        let mut op = json!({"op":"set_layer_state","name":"Plans"});
        op.as_object_mut().unwrap().extend(state.as_object().unwrap().clone());
        apply(&mut d,json!([op]),"apply",false,true);
        apply(&mut d,steps.clone(),"apply",false,false);
        apply(&mut d,json!([]),"undo",false,true);
    }
    apply(&mut d,steps.clone(),"preview",false,true);
    let reply = apply(&mut d,steps.clone(),"apply",false,true);
    assert_eq!(reply["events"][0]["changes"]["reference_images_changed"],true);
    apply(&mut d,steps.clone(),"apply",false,false);
    let after = d.export_fm();
    let saved: Value = serde_json::from_slice(&after).unwrap();
    let mut expected: Value = serde_json::from_slice(&before).unwrap();
    assert_eq!(expected["igz_format"],32);
    expected["igz_format"] = json!(34);
    let changed = &saved["scene"]["reference_images"][1];
    assert_eq!(changed["u"],json!([1.5,0.,0.]));
    for (n,x) in changed["v"].as_array().unwrap().iter().zip([0.,0.45,0.6]) {
        assert!((n.as_f64().unwrap()-x).abs()<1e-12);
    }
    for key in ["u","v"] { expected["scene"]["reference_images"][1][key] = changed[key].clone(); }
    assert_eq!(saved,expected);
    for format in [32,33] {
        let mut bad = saved.clone();
        bad["igz_format"] = json!(format);
        assert!(Document::from_fm(&serde_json::to_vec(&bad).unwrap()).is_err());
    }
    for v in [json!([0.,0.6,0.8]),json!([0.75,0.,0.]),json!([0.,0.,0.])] {
        let mut bad = saved.clone();
        bad["scene"]["reference_images"][1]["v"] = v;
        assert!(Document::from_fm(&serde_json::to_vec(&bad).unwrap()).is_err());
    }
    apply(&mut d,json!([]),"undo",false,true);
    assert_eq!(d.export_fm(),before);
    apply(&mut d,json!([]),"redo",false,true);
    assert_eq!(d.export_fm(),after);
    let mut d = Document::from_fm(&after).unwrap();
    assert_eq!(d.export_fm(),after);
    apply(&mut d,json!([{"op":"move_reference_image","material":"Plan","delta":[250,0,0]}]),"apply",false,true);
    apply(&mut d,json!([{"op":"set_reference_opacity","material":"Plan","percent":45}]),"apply",false,true);
    apply(&mut d,json!([edit(1000.)]),"apply",false,true);
    let d = Document::from_fm(&d.export_fm()).unwrap();
    let row = &d.reference_images()[1];
    assert_eq!(row.origin,[1.25,2.,3.]);
    assert_eq!(row.opacity,45);
    assert_eq!(row.u,[1.,0.,0.]);
    assert!((row.v[2]-0.4).abs()<1e-12);
}

#[test]
fn reference_move_isolated_precise_and_reversible() {
    let mut d = Document::default();
    apply(&mut d,json!([{"op":"define_layer","name":"Overlay"},{"op":"activate_layer","name":"Overlay"}]),"apply",false,true);
    for name in ["Other", "Scan"] {
        apply(&mut d,json!([{"op":"place_reference_image","name":name,
            "origin":[0,0,0],"u":[1000,0,0],"v":[0,600,800],
            "image":{"pixels":[1,1],"metres":[1,1],"rgba":"/wAAfw=="}}]),"apply",false,true);
    }
    apply(&mut d,json!([{"op":"set_reference_opacity","material":"Scan","percent":35}]),"apply",false,true);
    let before = d.export_fm();
    let edit = |delta| json!({"op":"move_reference_image","material":"Scan","delta":delta});
    let step = edit([250.,-500.,125.]);
    let steps = json!([step]);
    for bad in [json!([edit([0.;3])]),json!([edit([0.001,0.,0.])]),json!([edit([1e14,0.,0.])]),
                json!([step, step]),json!([{"op":"move_reference_image","material":"Gone","delta":[250,0,0]}])] {
        apply(&mut d,bad,"apply",false,false);
    }
    for (entry,resources,base) in [
        (EventEntry::Cli,true,d.status().revision),
        (EventEntry::Workbench,false,d.status().revision),
        (EventEntry::Workbench,true,"obsolete".into()),
    ] {
        let req = serde_json::from_value(json!({
            "version":1,"action":"apply","base":base,"steps":steps,"unit":"mm"
        })).unwrap();
        let reply = d.execute_from(Access { resources, ..Access::OWNER },req,
            &RequestControl::default(), &EventSource { entry, ..Default::default() });
        assert!(!reply.ok && reply.events.is_empty());
        assert_eq!(d.export_fm(),before);
    }
    apply(&mut d,steps.clone(),"preview",false,true);
    let reply = apply(&mut d,steps.clone(),"apply",false,true);
    assert_eq!(reply["events"][0]["changes"]["reference_images_changed"],true);
    let after = d.export_fm();
    let mut expected: Value = serde_json::from_slice(&before).unwrap();
    expected["scene"]["reference_images"][1]["origin"] = json!([0.25,-0.5,0.125]);
    assert_eq!(serde_json::from_slice::<Value>(&after).unwrap(),expected);
    apply(&mut d,json!([]),"undo",false,true);
    assert_eq!(d.export_fm(),before);
    apply(&mut d,json!([]),"redo",false,true);
    assert_eq!(d.export_fm(),after);
    let mut d = Document::from_fm(&after).unwrap();
    assert_eq!(d.export_fm(),after);
    for state in [json!({"locked":true}),json!({"visible":false})] {
        let mut op = json!({"op":"set_layer_state","name":"Overlay"});
        op.as_object_mut().unwrap().extend(state.as_object().unwrap().clone());
        apply(&mut d,json!([op]),"apply",false,true);
        apply(&mut d,steps.clone(),"apply",false,false);
        apply(&mut d,json!([]),"undo",false,true);
    }
    apply(&mut d,json!([edit([-250.,500.,-125.])]),"apply",false,true);
    assert_eq!(d.export_fm(),before);
}

#[test]
fn reference_opacity_is_independent_checked_and_reversible() {
    let mut d = Document::default();
    apply(&mut d,json!([{"op":"define_layer","name":"Overlay"},{"op":"activate_layer","name":"Overlay"}]),"apply",false,true);
    let image = json!({"op":"place_reference_image","name":"Scan",
        "origin":[0,0,0],"u":[1000,0,0],"v":[0,1000,0],
        "image":{"pixels":[1,1],"metres":[1,1],"rgba":"/wAAfw=="}});
    apply(&mut d,json!([image]),"apply",false,true);
    let before = d.export_fm();
    let edit = |p| json!({"op":"set_reference_opacity","material":"Scan","percent":p});
    let fade = json!([edit(35)]);
    for p in [0,4,100,101] {
        apply(&mut d,json!([edit(p)]),"apply",false,false);
    }
    apply(&mut d,json!([edit(35),edit(50)]),"apply",false,false);
    for (entry,resources,base) in [
        (EventEntry::Cli,true,d.status().revision),
        (EventEntry::Workbench,false,d.status().revision),
        (EventEntry::Workbench,true,"obsolete".into()),
    ] {
        let request = serde_json::from_value(json!({
            "version":1,"action":"apply","base":base,"steps":fade
        })).unwrap();
        let reply = d.execute_from(Access { resources, ..Access::OWNER },request,
            &RequestControl::default(), &EventSource { entry, ..Default::default() });
        assert!(!reply.ok && reply.events.is_empty());
        assert_eq!(d.export_fm(),before);
    }
    apply(&mut d,fade.clone(),"preview",false,true);
    let reply = apply(&mut d,fade.clone(),"apply",false,true);
    assert_eq!(reply["events"][0]["changes"]["reference_images_changed"],true);
    let after = d.export_fm();
    let saved: Value = serde_json::from_slice(&after).unwrap();
    assert_eq!(saved["igz_format"],33);
    assert_eq!(saved["scene"]["reference_images"][0]["opacity"],35);
    assert_eq!(saved["scene"]["material_images"][0][1]["rgba"],"/wAAfw==");
    for p in [0,101,100] {
        let mut bad = saved.clone();
        bad["scene"]["reference_images"][0]["opacity"] = json!(p);
        assert!(Document::from_fm(&serde_json::to_vec(&bad).unwrap()).is_err());
    }
    let mut bad = saved;
    bad["igz_format"] = json!(32);
    assert!(Document::from_fm(&serde_json::to_vec(&bad).unwrap()).is_err());
    apply(&mut d,json!([]),"undo",false,true);
    assert_eq!(d.export_fm(),before);
    apply(&mut d,json!([]),"redo",false,true);
    assert_eq!(d.export_fm(),after);
    let mut d = Document::from_fm(&after).unwrap();
    assert_eq!(d.export_fm(),after);
    apply(&mut d,json!([edit(100)]),"apply",false,true);
    assert_eq!(d.export_fm(),before);
    for state in [json!({"locked":true}),json!({"visible":false})] {
        let mut op = json!({"op":"set_layer_state","name":"Overlay"});
        op.as_object_mut().unwrap().extend(state.as_object().unwrap().clone());
        apply(&mut d,json!([op]),"apply",false,true);
        apply(&mut d,fade.clone(),"apply",false,false);
        apply(&mut d,json!([]),"undo",false,true);
    }
}

#[test]
fn reference_image_access_active_layer_and_rename_follow_history() {
    let mut d = Document::default();
    apply(&mut d,json!([{"op":"define_layer","name":"Scan"},{"op":"activate_layer","name":"Scan"}]),"apply",false,true);
    let steps = json!([{"op":"place_reference_image","name":"Scan",
        "origin":[0,0,0],"u":[1000,0,0],"v":[0,1000,0],
        "image":{"pixels":[1,1],"metres":[1,1],"rgba":"/wAAfw=="}}]);
    let before = d.export_fm();
    let base = d.status().revision;
    for (entry,resources,base) in [
        (EventEntry::Cli, true, base.clone()),
        (EventEntry::Workbench, false, base.clone()),
        (EventEntry::Workbench, true, "obsolete".into()),
    ] {
        let request = serde_json::from_value(json!({
            "version":1,"action":"apply","base":base,"unit":"mm","steps":steps
        })).unwrap();
        let reply = d.execute_from(Access { resources, ..Access::OWNER },request,
            &RequestControl::default(), &EventSource { entry, ..Default::default() });
        assert!(!reply.ok && reply.events.is_empty());
        assert_eq!(d.export_fm(),before);
    }
    apply(&mut d,json!([steps[0],{"op":"rectangle","size":[100,100]}]),"apply",false,false);
    apply(&mut d,steps,"apply",false,true);
    let placed = d.export_fm();
    assert_eq!(d.reference_images()[0].layer, "Scan");
    let event = apply(&mut d,json!([{"op":"rename_layer","name":"Scan","new_name":"Overlay"}]),"apply",false,true);
    assert_eq!(event["events"][0]["changes"]["reference_images_changed"],true);
    assert_eq!(d.reference_images()[0].layer,"Overlay");
    assert_eq!(d.reference_images()[0].material,"Scan");
    assert_eq!(Document::from_fm(&d.export_fm()).unwrap().export_fm(),d.export_fm());
    apply(&mut d,json!([]),"undo",false,true);
    assert_eq!(d.export_fm(),placed);
    apply(&mut d,json!([]),"redo",false,true);
    apply(&mut d,json!([{"op":"set_layer_state","name":"Overlay","visible":false}]),"apply",false,true);
    let again = Document::from_fm(&d.export_fm()).unwrap();
    assert_eq!(again.reference_images()[0].layer,"Overlay");
    assert!(again.textures().get("Scan").unwrap().alpha);
}

fn position(doc: &mut Document, id: &Value, back: bool, uv: Value) -> Value {
    let req = serde_json::from_value(
        json!({"version":1,"action":"query","steps":[{"op":"read_meshes","targets":[{"id":id}]}]}),
    )
    .unwrap();
    let reply = doc.execute(Access::READ, req);
    let handle = json!(reply.results)[0]["instances"][0]["handle"].clone();
    assert!(!handle.is_null(), "{reply:?}");
    json!([{"op":"edit_topology","target":{"id":id},"expected":handle,"edit":{"kind":"position_texture","material":"Brick","face":0,"back":back,"uvw":uv}}])
}
#[test]
fn clipboard_component_updates_root_containers_with_local_geometry() {
    // Legacy files can carry a definition on a non-leaf root as well as
    // on a member. Both resolve through the same embedded handle.
    let mut seed = Document::default();
    let ids = apply(
        &mut seed,
        json!([
            {"op":"rectangle","as":"a","size":[1000,2000]},
            {"op":"make_component","target":{"ref":"a"}},
            {"op":"rectangle","size":[1000,1000]}
        ]),
        "apply",
        false,
        true,
    )["events"][0]["changes"]["created"]
        .clone();
    let group = apply(
        &mut seed,
        json!([{"op":"group_objects","ids":[ids[1]],"name":"Room"}]),
        "apply",
        false,
        true,
    )["events"][0]["changes"]["created"][0]
        .clone();
    let mut file: Value = serde_json::from_slice(&seed.export_fm()).unwrap();
    let roots = file["scene"]["groups"].as_array_mut().unwrap();
    let mut container = roots[0].clone();
    container["uid"] = json!("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    let mut child = roots[0].clone();
    child["uid"] = json!("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
    container["children"] = json!([child]);
    roots.push(container);
    let mut d = Document::from_fm(&serde_json::to_vec(&file).unwrap()).unwrap();
    let base = d.status().revision;
    let before = d.export_fm();
    let clip = d
        .capture_geometry(
            &base,
            &[],
            vec![(ids[0].as_str().unwrap().to_owned(), vec![])],
        )
        .unwrap();
    let reply = d.paste_geometry(
        &base,
        &[group.as_str().unwrap().to_owned()],
        &clip,
        [3., 0., 0.],
    );
    assert!(reply.ok, "{reply:?}");
    let after = d.export_fm();
    let result: Value = serde_json::from_slice(&after).unwrap();
    let groups = &result["scene"]["groups"];
    for row in [
        &groups[1]["children"][1],
        &groups[2],
        &groups[2]["children"][0],
    ] {
        assert_eq!(row["proto"], groups[0]["proto"]);
    }
    assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
    apply(&mut d, json!([]), "undo", false, true);
    assert_eq!(d.export_fm(), before);
    apply(&mut d, json!([]), "redo", true, true);
    assert_eq!(d.export_fm(), after);
}

#[test]
fn clipboard_component_promotes_first_nested_user_in_same_tree_through_relayout() {
    let mut d = Document::default();
    let ids = apply(
        &mut d,
        json!([
            {"op":"rectangle","as":"a","size":[1000,2000]},
            {"op":"make_component","target":{"ref":"a"}},
            {"op":"rectangle","as":"b","size":[1000,1000]},
            {"op":"make_component","target":{"ref":"b"}},
            {"op":"place_assembly","name":"Room","children":[
                {"op":"group","name":"Wall","children":[{"op":"instance","target":{"ref":"b"}}]},
                {"op":"instance","target":{"ref":"a"},"origin":[2000,0,0]}]}
        ]),
        "apply",
        false,
        true,
    )["events"][0]["changes"]["created"]
        .clone();
    let before = d.export_fm();
    let saved: Value = serde_json::from_slice(&before).unwrap();
    let parent = ids[2].as_str().unwrap().to_owned();
    let children = &saved["scene"]["groups"][2]["children"];
    let path = [
        parent.clone(),
        children[0]["uid"].as_str().unwrap().to_owned(),
    ];
    apply(
        &mut d,
        json!([{"op":"add_dimension","target":{"root_id":parent,"path":[children[1]["uid"]]},
            "binding":{"kind":"span","axis":"x"},"offset":[0,100,0]}]),
        "apply",
        false,
        true,
    );
    let before = d.export_fm();
    let bound: Value = serde_json::from_slice(&before).unwrap();
    let dimensions = &bound["scene"]["dimensions"];
    assert_eq!(
        dimensions[0]["anchors"]["a"]["path"],
        json!([parent, children[1]["uid"]])
    );
    let clip = d
        .capture_geometry(
            &d.status().revision,
            &[parent],
            vec![(children[1]["uid"].as_str().unwrap().to_owned(), vec![])],
        )
        .unwrap();
    let paste = d.paste_geometry_array(
        &d.status().revision,
        &path,
        &clip,
        &[[2., 0., 0.], [4., 0., 0.]],
    );
    assert!(paste.ok, "{paste:?}");
    let array = d.export_fm();
    let inspect = |bytes: &[u8], n: usize| {
        let image: Value = serde_json::from_slice(bytes).unwrap();
        assert_eq!(&image["scene"]["dimensions"], dimensions);
        let roots = &image["scene"]["groups"];
        let children = &roots[2]["children"];
        let nested = children[0]["children"].as_array().unwrap();
        assert_eq!(nested.len(), n + 1);
        assert_eq!(nested[0]["proto"], roots[1]["proto"]);
        assert_eq!(children[1]["proto"], roots[0]["proto"]);
        assert!(nested[1..].iter().all(|c| c["proto"] == roots[0]["proto"]));
        assert_eq!(Document::from_fm(bytes).unwrap().export_fm(), bytes);
    };
    inspect(&array, 2);
    let replace = |d: &mut Document, remove, delta| {
        d.replace_paste_array(
            Access {
                remove,
                ..Access::OWNER
            },
            &paste.revision,
            2,
            &d.status().revision,
            &path,
            &clip,
            &[delta],
        )
    };
    for refused in [
        replace(&mut d, false, [1., 0., 0.]),
        replace(&mut d, true, [1e100, 0., 0.]),
    ] {
        assert!(!refused.ok && refused.events.is_empty());
        assert_eq!(d.export_fm(), array);
        assert_eq!(d.status().revision, paste.revision);
    }
    let accepted = replace(&mut d, true, [2., 0., 0.]);
    assert!(accepted.ok, "{accepted:?}");
    assert_eq!(accepted.events[0].changes.definitions.len(), 1);
    assert!(accepted.events[0].changes.definitions[0].membership);
    let short = d.export_fm();
    inspect(&short, 1);
    apply(&mut d, json!([]), "undo", false, true);
    assert_eq!(d.export_fm(), array);
    apply(&mut d, json!([]), "undo", false, true);
    assert_eq!(d.export_fm(), before);
    apply(&mut d, json!([]), "redo", true, true);
    assert_eq!(d.export_fm(), array);
    apply(&mut d, json!([]), "redo", true, true);
    assert_eq!(d.export_fm(), short);
}

#[test]
fn clipboard_component_rechecks_the_owner_and_axes_before_any_placement() {
    let mut d = Document::default();
    let ids = apply(
        &mut d,
        json!([
            {"op":"rectangle","size":[2000,1000],"as":"panel"},
            {"op":"make_component","target":{"ref":"panel"}},
            {"op":"instance","target":{"ref":"panel"},"origin":[4000,0,0]},
            {"op":"rectangle","origin":[8000,0,0],"size":[1000,1000]}
        ]),
        "apply",
        false,
        true,
    )["events"][0]["changes"]["created"]
        .clone();
    let source = ids[1].as_str().unwrap().to_owned();
    let clip = d
        .capture_geometry(
            &d.status().revision,
            &[],
            vec![
                (ids[2].as_str().unwrap().to_owned(), vec![]),
                (source.clone(), vec![]),
            ],
        )
        .unwrap();
    assert!(d
        .capture_geometry(
            &d.status().revision,
            &[],
            vec![(
                source.clone(),
                vec![formo_api::Element {
                    kind: formo_api::ElementKind::Edge,
                    index: 0
                }]
            )]
        )
        .is_err());
    let mut dest = Document::default();
    assert!(d.prepare_component_cut(&clip).is_err());
    assert!(dest.import_geometry_clip(&d, &clip).is_err());
    let mixed = dest.import_component_clip(&d, &clip).unwrap();
    assert!(mixed.includes_group() && !mixed.groups_only());
    assert!(mixed.permits_path(&["group".into()]));
    let first = dest.paste_geometry(&dest.status().revision, &[], &mixed, [0., 2., 0.]);
    assert!(first.ok, "{first:?}");
    assert_eq!(first.events[0].changes.created.len(), 2);
    let more = dest.paste_geometry(&dest.status().revision, &[], &mixed, [0., 4., 0.]);
    assert!(more.ok, "{more:?}");
    let file: Value = serde_json::from_slice(&dest.export_fm()).unwrap();
    let groups = &file["scene"]["groups"];
    assert_eq!(groups[1]["component"], true);
    assert_eq!(groups[1]["proto"], groups[3]["proto"]);
    assert_ne!(groups[0]["proto"], groups[2]["proto"]);
    let leaf = d
        .capture_geometry(&d.status().revision, &[], vec![(source, vec![])])
        .unwrap();
    assert!(dest.import_component_clip(&d, &leaf).is_ok());
    let parent = apply(
        &mut d,
        json!([
            {"op":"group_objects","ids":[ids[2]],"name":"Target"}
        ]),
        "apply",
        false,
        true,
    )["events"][0]["changes"]["created"][0]
        .as_str()
        .unwrap()
        .to_owned();
    for change in [
        json!({"op":"make_unique","target":{"id":ids[0]}}),
        json!({"op":"edit_objects","targets":[{"id":ids[0]}],"edit":{"op":"set_locked","locked":true}}),
        json!({"op":"change_axes","target":{"id":ids[0]},"instances":2,"origin":[1000,500,0],"red":[1000,1000,0],"green":[0,1500,0]}),
    ] {
        apply(&mut d, json!([change]), "apply", false, true);
        let before = d.export_fm();
        let status = d.status();
        let turn = d.paste_rotation_array(
            &status.revision,
            std::slice::from_ref(&parent),
            &leaf,
            [0., 0., 1.],
            [0.; 3],
            &[90.],
            None,
        );
        assert!(!turn.ok && turn.events.is_empty(), "{change}");
        assert!(dest.import_component_clip(&d, &leaf).is_err(), "{change}");
        assert!(dest.import_component_clip(&d, &clip).is_err(), "{change}");
        let failed = d.paste_geometry(&status.revision, &[], &clip, [0., 2., 0.]);
        assert!(!failed.ok && failed.events.is_empty(), "{change}");
        assert_eq!(d.status(), status);
        assert_eq!(d.export_fm(), before);
        apply(&mut d, json!([]), "undo", false, true);
    }
    apply(&mut d, json!([]), "undo", false, true);
    let restored = d.paste_geometry(&d.status().revision, &[], &clip, [0., 2., 0.]);
    assert!(restored.ok, "{restored:?}");
    assert_eq!(restored.events[0].changes.created.len(), 2);
    let after = d.export_fm();
    assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
}

#[test]
fn clipboard_embedded_only_promotes_one_root_and_preserves_the_nested_anchor() {
    let mut doc = Document::default();
    let ids = apply(
        &mut doc,
        json!([
            {"op":"rectangle","as":"early","size":[500,500]},
            {"op":"rectangle","as":"panel","size":[1000,1000]},
            {"op":"make_component","target":{"ref":"panel"}},
            {"op":"place_assembly","name":"Room","children":[
                {"op":"instance","target":{"ref":"panel"},"origin":[2000,0,0]},
                {"op":"instance","target":{"ref":"panel"},"origin":[4000,0,0]}
            ]}
        ]),
        "apply",
        false,
        true,
    )["events"][0]["changes"]["created"]
        .clone();
    apply(
        &mut doc,
        json!([{"op":"make_unique","target":{"id":ids[1]}}]),
        "apply",
        false,
        true,
    );
    apply(
        &mut doc,
        json!([{"op":"group_objects","ids":[ids[0]],"name":"Early"}]),
        "apply",
        false,
        true,
    );
    let snapshot = doc.export_fm();
    let mut doc = Document::from_fm(&snapshot).unwrap();
    let file: Value = serde_json::from_slice(&snapshot).unwrap();
    let roots = &file["scene"]["groups"];
    let room = roots[2]["uid"].as_str().unwrap().to_owned();
    let member = roots[2]["children"][1]["uid"].as_str().unwrap().to_owned();
    let first = roots[0]["uid"].as_str().unwrap().to_owned();
    let dim = json!({"op":"add_dimension","target":{"root_id":room,"path":[member]},"binding":{"kind":"span","axis":"x"},"offset":[0,200,0]});
    apply(&mut doc, json!([dim]), "apply", false, true);
    let before = doc.export_fm();
    let clip = doc
        .capture_geometry(
            &doc.status().revision,
            &[room.clone()],
            vec![(member.clone(), vec![])],
        )
        .unwrap();
    let check = |doc: &Document, count: usize| {
        let out = doc.export_fm();
        let file: Value = serde_json::from_slice(&out).unwrap();
        let roots = file["scene"]["groups"].as_array().unwrap();
        let proto = &roots[2]["children"][0]["proto"];
        assert_ne!(*proto, roots[1]["proto"]);
        let rows = roots.iter().flat_map(|row| {
            std::iter::once(row).chain(row["children"].as_array().into_iter().flatten())
        });
        assert_eq!(rows.filter(|r| r["proto"] == *proto).count(), count);
        assert_eq!(
            file["scene"]["dimensions"][0]["anchors"]["a"]["path"],
            json!([room, member])
        );
        assert_eq!(Document::from_fm(&out).unwrap().export_fm(), out);
    };
    apply(
        &mut doc,
        json!([{"op":"edit_objects","targets":[{"id":room}],"edit":{"op":"set_locked","locked":true}}]),
        "apply",
        false,
        true,
    );
    let locked = doc.export_fm();
    let denied = doc.paste_geometry(&doc.status().revision, &[], &clip, [0., 3., 0.]);
    assert!(!denied.ok && denied.events.is_empty());
    assert_eq!(doc.export_fm(), locked);
    apply(&mut doc, json!([]), "undo", true, true);
    assert_eq!(doc.export_fm(), before);
    for path in [vec![], vec![first]] {
        let added = doc.paste_geometry_array(
            &doc.status().revision,
            &path,
            &clip,
            &[[2., 0., 0.], [4., 0., 0.]],
        );
        assert!(added.ok, "{added:?}");
        check(&doc, 4);
        let defs = &added.events[0].changes.definitions;
        if path.is_empty() {
            assert_eq!(defs.len(), 1);
            assert_eq!(defs[0].prototype_id, added.events[0].changes.created[0]);
        } else {
            assert!(defs.is_empty());
        }
        let saved = doc.export_fm();
        let refused = doc.replace_paste_array(
            Access {
                remove: true,
                ..Access::OWNER
            },
            &added.revision,
            2,
            &doc.status().revision,
            &path,
            &clip,
            &[[1e100, 0., 0.]],
        );
        assert!(!refused.ok && refused.events.is_empty());
        assert_eq!(doc.export_fm(), saved);
        let replaced = doc.replace_paste_array(
            Access {
                remove: true,
                ..Access::OWNER
            },
            &added.revision,
            2,
            &doc.status().revision,
            &path,
            &clip,
            &[[3., 0., 0.]],
        );
        assert!(replaced.ok, "{replaced:?}");
        check(&doc, 3);
        apply(&mut doc, json!([]), "undo", true, true);
        assert_eq!(doc.export_fm(), saved);
        apply(&mut doc, json!([]), "undo", true, true);
        assert_eq!(doc.export_fm(), before);
        apply(&mut doc, json!([]), "redo", true, true);
        assert_eq!(doc.export_fm(), saved);
        let extra = doc.paste_geometry(&doc.status().revision, &[], &clip, [6., 0., 0.]);
        assert!(extra.ok, "{extra:?}");
        check(&doc, 5);
        for _ in 0..2 {
            apply(&mut doc, json!([]), "undo", true, true);
        }
        assert_eq!(doc.export_fm(), before);
    }
    let copy = doc
        .capture_geometry(&doc.status().revision, &[], vec![(room.clone(), vec![])])
        .unwrap();
    let pasted = doc.paste_geometry(&doc.status().revision, &[], &copy, [0., 3., 0.]);
    assert!(pasted.ok, "{pasted:?}");
    check(&doc, 4);
}

#[test]
fn clipboard_component_placements_keep_one_definition_in_either_file_order() {
    for early in [false, true] {
        let mut d = Document::default();
        let add_group = |d: &mut Document| {
            let id = apply(d,json!([{"op":"rectangle","as":"floor","size":[1000,1000]},
                {"op":"add_dimension","target":{"ref":"floor"},"binding":{"kind":"span","axis":"x"},"offset":[100,100,0]}
            ]),"apply",false,true)["events"][0]["changes"]["created"][0].clone();
            apply(
                d,
                json!([{"op":"group_objects","ids":[id],"name":"Room"}]),
                "apply",
                false,
                true,
            )["events"][0]["changes"]["created"][0]
                .as_str()
                .unwrap()
                .to_owned()
        };
        let mut early_group = early.then(|| add_group(&mut d));
        let ids = apply(
            &mut d,
            json!([
                {"op":"define_layer","name":"Tiles"},
                {"op":"define_material","name":"Stone","rgb":[10,20,30]},
                {"op":"rectangle","as":"a","size":[2000,1000]},
                {"op":"make_component","target":{"ref":"a"}},
                {"op":"activate_layer","name":"Tiles"},
                {"op":"instance","as":"b","target":{"ref":"a"},"origin":[4000,0,0]},
                {"op":"paint","target":{"ref":"b"},"material":"Stone"},
                {"op":"rotate","target":{"ref":"b"},"axis":"z","degrees":90,"pivot":[4000,0,0]},
                {"op":"activate_layer","name":"Layer 0"}
            ]),
            "apply",
            false,
            true,
        )["events"][0]["changes"]["created"]
            .clone();
        let group = early_group.take().unwrap_or_else(|| add_group(&mut d));
        let late = add_group(&mut d);
        let id = ids[1].as_str().unwrap().to_owned();
        let path = [group.clone()];
        apply(
            &mut d,
            json!([{"op":"rotate","target":{"id":group},"axis":"z","degrees":90,"pivot":[0,0,0]}]),
            "apply",
            false,
            true,
        );
        let clip = d
            .capture_geometry(&d.status().revision, &[], vec![(id.clone(), vec![])])
            .unwrap();
        let before = d.export_fm();
        let original: Value = serde_json::from_slice(&before).unwrap();
        let verify = |doc: &Document, n: usize| {
            let bytes = doc.export_fm();
            let data: Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(data["scene"]["dimensions"], original["scene"]["dimensions"]);
            let roots = data["scene"]["groups"].as_array().unwrap();
            let first = roots.iter().find(|r| r["uid"] == ids[0]).unwrap();
            let matches = roots
                .iter()
                .flat_map(|r| {
                    std::iter::once(r).chain(r["children"].as_array().into_iter().flatten())
                })
                .filter(|r| r["proto"] == first["proto"])
                .collect::<Vec<_>>();
            assert_eq!(matches.len(), n, "{roots:?}");
            assert_eq!(
                matches
                    .iter()
                    .map(|r| r["uid"].as_str().unwrap())
                    .collect::<std::collections::HashSet<_>>()
                    .len(),
                n
            );
            for row in matches.iter().filter(|r| r["uid"] != ids[0]) {
                assert_eq!(row["layer"], "Tiles");
                assert_eq!(row["material"]["mat"], "Stone");
            }
            assert_eq!(Document::from_fm(&bytes).unwrap().export_fm(), bytes);
            data["scene"]["groups"].clone()
        };
        let turns = d.paste_rotation_array(
            &d.status().revision,
            &path,
            &clip,
            [0., 0., 1.],
            [1., 0., 0.],
            &[90., -90.],
            None,
        );
        assert!(turns.ok, "{turns:?}");
        assert_eq!(turns.events.len(), 1);
        verify(&d, 4);
        apply(&mut d, json!([]), "undo", false, true);
        assert_eq!(d.export_fm(), before);
        let placed = d.paste_geometry(&d.status().revision, &[late], &clip, [0.; 3]);
        assert!(placed.ok, "{placed:?}");
        let one = d.export_fm();
        verify(&d, 3);
        let pasted =
            d.paste_geometry_array(&d.status().revision, &path, &clip, &[[0.; 3], [3., 0., 0.]]);
        assert!(pasted.ok, "{pasted:?}");
        assert_eq!(pasted.events.len(), 1);
        let membership = |reply: &formo_api::Reply| {
            let changes = &reply.events[0].changes.definitions;
            assert_eq!(changes.len(), 1);
            assert_eq!(changes[0].prototype_id, ids[0].as_str().unwrap());
            assert!(changes[0].membership && !changes[0].geometry && !changes[0].placement);
        };
        membership(&placed);
        membership(&pasted);
        let created = &pasted.events[0].changes.members.as_ref().unwrap().created;
        assert_eq!(created.len(), 2);
        verify(&d, 5);
        let after = d.export_fm();
        apply(&mut d, json!([]), "undo", false, true);
        assert_eq!(d.export_fm(), one);
        apply(&mut d, json!([]), "redo", true, true);
        assert_eq!(d.export_fm(), after);
        let mut opened = Document::from_fm(&after).unwrap();
        for doc in [&mut d, &mut opened] {
            let out = doc
                .capture_geometry(
                    &doc.status().revision,
                    &path,
                    vec![(created[0].clone(), vec![])],
                )
                .unwrap();
            let back = doc.paste_geometry(&doc.status().revision, &[], &out, [0.; 3]);
            assert!(back.ok, "{back:?}");
            let roots = verify(doc, 6);
            let original = roots
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["uid"] == id)
                .unwrap();
            assert_eq!(
                roots.as_array().unwrap().last().unwrap()["xform"],
                original["xform"]
            );
            let copied = doc
                .capture_geometry(&doc.status().revision, &[], vec![(group.clone(), vec![])])
                .unwrap();
            let reply = doc.paste_geometry(&doc.status().revision, &[], &copied, [0., 5., 0.]);
            assert!(reply.ok, "{reply:?}");
            membership(&reply);
            verify(doc, 8);
            for _ in 0..2 {
                apply(doc, json!([]), "undo", false, true);
            }
            assert_eq!(doc.export_fm(), after);
        }
        for _ in 0..2 {
            apply(&mut d, json!([]), "undo", false, true);
        }
        assert_eq!(d.export_fm(), before);
    }
}

#[test]
fn clipboard_component_face_uses_rotated_instance_paint_and_checks_the_family() {
    let mut d = Document::default();
    let made = apply(
        &mut d,
        json!([
            {"op":"define_layer","name":"Tiles"},
            {"op":"define_material","name":"Stone","rgb":[10,20,30]},
            {"op":"rectangle","as":"a","size":[2000,1000]},
            {"op":"make_component","target":{"ref":"a"}},
            {"op":"activate_layer","name":"Tiles"},
            {"op":"instance","as":"b","target":{"ref":"a"},"origin":[4000,0,0]},
            {"op":"paint","target":{"ref":"b"},"material":"Stone"},
            {"op":"rotate","target":{"ref":"b"},"axis":"z","degrees":90,"pivot":[4000,0,0]},
            {"op":"activate_layer","name":"Layer 0"}
        ]),
        "apply",
        false,
        true,
    );
    let ids = &made["events"][0]["changes"]["created"];
    let second = ids[1].as_str().unwrap();
    let base = d.status().revision;
    let before = d.export_fm();
    let face = [formo_api::Element {
        kind: formo_api::ElementKind::Face,
        index: 0,
    }];
    assert!(d
        .capture_component_geometry(&base, second, 1, &face)
        .is_err());
    assert!(d.capture_component_geometry(&base, second, 2, &[]).is_err());
    assert!(d
        .capture_component_geometry(
            &base,
            second,
            2,
            &[formo_api::Element {
                kind: formo_api::ElementKind::Edge,
                index: 4
            }]
        )
        .is_err());
    let clip = d
        .capture_component_geometry(&base, second, 2, &face)
        .unwrap();
    assert_eq!(d.export_fm(), before);
    assert_eq!(d.status().revision, base);
    let path = [second.to_owned()];
    let reject = |d: &mut Document, revision: &str, count, offsets: &[[f64; 3]]| {
        let bytes = d.export_fm();
        let revision_before = d.status().revision;
        let result = d.paste_family_array(revision, &path, count, &clip, offsets, None);
        assert!(!result.ok && result.events.is_empty(), "{result:?}");
        assert_eq!(d.status().revision, revision_before);
        assert_eq!(d.export_fm(), bytes);
    };
    let next = [[-1., 0., 0.]];
    reject(&mut d, &base, 1, &next);
    reject(&mut d, &base, 2, &[next[0], [0.; 3]]);
    let placed = d.paste_geometry(&base, &[], &clip, [0.; 3]);
    assert!(placed.ok, "{placed:?}");
    assert_eq!(placed.events.len(), 1);
    assert!(placed.events[0].changes.updated.is_empty());
    let after = d.export_fm();
    let rows = &serde_json::from_slice::<Value>(&after).unwrap()["scene"]["groups"];
    assert_eq!(rows[2]["xform"], rows[1]["xform"]);
    assert_eq!(rows[2]["material"]["mat"], "Stone");
    assert_eq!(rows[2]["layer"], "Tiles");
    assert_ne!(rows[2]["proto"], rows[1]["proto"]);
    assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
    apply(&mut d, json!([]), "undo", false, true);
    assert_eq!(d.export_fm(), before);
    reject(&mut d, &base, 2, &next);
    let added = d.paste_family_array(&d.status().revision, &path, 2, &clip, &next, None);
    assert!(added.ok && added.events.len() == 1, "{added:?}");
    assert_eq!(added.events[0].changes.updated.len(), 2);
    assert!(added.events[0].changes.created.is_empty());
    let combined = d.export_fm();
    let fm: Value = serde_json::from_slice(&combined).unwrap();
    let proto = &fm["scene"]["protos"][0];
    assert_eq!(proto["edges"].as_array().unwrap().len(), 7);
    assert!(proto["faces"][0]["mat"].is_null());
    assert_eq!(proto["faces"][1]["mat"], "Stone");
    assert_eq!(Document::from_fm(&combined).unwrap().export_fm(), combined);
    apply(&mut d, json!([]), "undo", false, true);
    assert_eq!(d.export_fm(), before);
    assert!(d
        .capture_component_geometry(&base, second, 2, &face)
        .is_err());
    apply(
        &mut d,
        json!([{"op":"edit_objects","targets":[{"id":ids[0]}],"edit":{"op":"set_locked","locked":true}}]),
        "apply",
        false,
        true,
    );
    let current = d.status().revision;
    reject(&mut d, &current, 2, &next);
    assert!(d
        .capture_component_geometry(&d.status().revision, second, 2, &face)
        .is_err());
    apply(&mut d, json!([]), "undo", false, true);
    apply(
        &mut d,
        json!([{"op":"place_assembly","name":"hall","children":[{"op":"instance","target":{"id":ids[0]}}]}]),
        "apply",
        false,
        true,
    );
    let current = d.status().revision;
    reject(&mut d,&current,2,&next);
    assert!(d
        .capture_component_geometry(&d.status().revision, second, 2, &face)
        .is_err());
}

#[test]
fn clipboard_rotated_parent_welds_only_the_touching_leaf_and_replays_both_slots() {
    let mut d = Document::default();
    let ids=apply(&mut d,json!([
        {"op":"rectangle","as":"floor","size":[1000,1000]},
        {"op":"add_dimension","target":{"ref":"floor"},"binding":{"kind":"span","axis":"x"},"offset":[100,100,0]},
        {"op":"rectangle","origin":[0,0,0],"size":[1000,1000]},
        {"op":"define_layer","name":"Tiles"},
        {"op":"activate_layer","name":"Tiles"},
        {"op":"define_material","name":"Stone","rgb":[10,20,30]},
        {"op":"rectangle","as":"slab","origin":[3000,0,0],"size":[1000,1000]},
        {"op":"paint","target":{"ref":"slab"},"material":"Stone"},
        {"op":"activate_layer","name":"Layer 0"}
    ]),"apply",false,true)["events"][0]["changes"]["created"].clone();
    let parent = apply(
        &mut d,
        json!([{"op":"group_objects","ids":[ids[0]],"name":"Floor"}]),
        "apply",
        false,
        true,
    )["events"][0]["changes"]["created"][0]
        .clone();
    apply(
        &mut d,
        json!([{"op":"rotate","target":{"id":parent},"axis":"z","degrees":90,"pivot":[0,0,0]}]),
        "apply",
        false,
        true,
    );
    let path = [parent.as_str().unwrap().to_owned()];
    let base = d.status().revision;
    let before = d.export_fm();
    for order in [[1, 2], [2, 1]] {
        let source = order
            .map(|i| (ids[i as usize].as_str().unwrap().to_owned(), Vec::new()))
            .to_vec();
        let clip = d
            .capture_geometry(&d.status().revision, &[], source)
            .unwrap();
        let reply = d.paste_geometry(&d.status().revision, &path, &clip, [0.; 3]);
        assert!(reply.ok, "{reply:?}");
        assert_eq!(reply.events.len(), 1);
        let topics = &reply.events[0].changes.topics;
        assert!(
            topics.contains(&formo_api::EventTopic::Layers),
            "{topics:?}"
        );
        assert!(
            topics.contains(&formo_api::EventTopic::Materials),
            "{topics:?}"
        );
        let changes = reply.events[0].changes.members.as_ref().unwrap();
        assert_eq!(changes.created.len(), 1);
        assert_eq!(json!(changes.updated), json!([ids[0]]));
        assert!(changes.removed.is_empty());
        let after = d.export_fm();
        let scene: Value = serde_json::from_slice(&after).unwrap();
        let original: Value = serde_json::from_slice(&before).unwrap();
        assert_eq!(
            scene["scene"]["dimensions"],
            original["scene"]["dimensions"]
        );
        assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
        apply(&mut d, json!([]), "undo", false, true);
        assert_eq!(d.export_fm(), before);
        apply(&mut d, json!([]), "redo", true, true);
        assert_eq!(d.export_fm(), after);
        apply(&mut d, json!([]), "undo", false, true);
        assert_eq!(d.export_fm(), before);
        assert_ne!(d.status().revision, base);
    }
}

#[test]
fn clipboard_mixed_cut_checks_live_owners_and_imports_two_distinct_families() {
    let mut source = Document::default();
    let ids = apply(
        &mut source,
        json!([
            {"op":"define_layer","name":"Stone"},
            {"op":"activate_layer","name":"Stone"},
            {"op":"rectangle","as":"p","size":[1000,1000]},
            {"op":"make_component","target":{"ref":"p"}},
            {"op":"instance","target":{"ref":"p"},"origin":[2000,0,0]},
            {"op":"rectangle","as":"q","size":[1000,1000],"origin":[4000,0,0]},
            {"op":"make_component","target":{"ref":"q"}},
            {"op":"instance","target":{"ref":"q"},"origin":[6000,0,0]},
            {"op":"instance","target":{"ref":"q"},"origin":[8000,0,0]}
        ]),
        "apply",
        false,
        true,
    )["events"][0]["changes"]["created"]
        .clone();
    let id = |i: usize| ids[i].as_str().unwrap().to_owned();
    let base = source.status().revision;
    let selected = vec![id(2), id(0), id(1)];
    let clip = source
        .capture_geometry(
            &base,
            &[],
            selected.iter().map(|id| (id.clone(), vec![])).collect(),
        )
        .unwrap();
    assert!(source.prepare_component_cut(&clip).is_err());
    let mixed = source.prepare_root_cut(&clip).unwrap();
    assert!(mixed.creates_definitions() && mixed.component_selection());
    assert!(source.prepare_root_cut(&mixed).is_err());
    assert!(source.prepare_component_cut(&mixed).is_err());
    let grant = Access {
        remove: true,
        ..Access::OWNER
    };
    let removed = source.remove_reviewed_groups(grant, base, selected, &[]);
    assert!(removed.ok && removed.events.len() == 1, "{removed:?}");
    assert!(source.prepare_root_cut(&clip).is_err());
    let mut target = Document::default();
    for edit in [
        json!({"op":"make_unique","target":{"id":id(3)}}),
        json!({"op":"edit_objects","targets":[{"id":id(3)}],"edit":{"op":"set_locked","locked":true}}),
    ] {
        apply(&mut source, json!([edit]), "apply", false, true);
        let before = source.export_fm();
        let denied = source.paste_geometry(&source.status().revision, &[], &mixed, [0.; 3]);
        assert!(!denied.ok && denied.events.is_empty());
        assert_eq!(source.export_fm(), before);
        assert!(target.import_component_clip(&source, &mixed).is_err());
        apply(&mut source, json!([]), "undo", false, true);
    }
    let local = target.import_component_clip(&source, &mixed).unwrap();
    assert!(local.creates_definitions() && !local.component_selection());
    assert!(source.import_component_clip(&target, &local).is_err());
    let before = target.export_fm();
    let denied = target.paste_geometry(&target.status().revision, &[], &local, [0.; 3]);
    assert!(!denied.ok && denied.events.is_empty());
    assert_eq!(target.export_fm(), before);
    apply(
        &mut target,
        json!([{"op":"define_layer","name":"Stone"}]),
        "apply",
        false,
        true,
    );
    let initial = target.export_fm();
    for y in [0., 2.] {
        let pasted = target.paste_geometry(&target.status().revision, &[], &local, [0., y, 0.]);
        assert!(pasted.ok && pasted.events.len() == 1, "{pasted:?}");
    }
    let saved = target.export_fm();
    let data: Value = serde_json::from_slice(&saved).unwrap();
    let rows = data["scene"]["groups"].as_array().unwrap();
    assert_eq!(rows.len(), 6);
    assert_ne!(rows[0]["proto"], rows[1]["proto"]);
    for (i, row) in rows.iter().enumerate() {
        assert_eq!(row["component"], true);
        assert_eq!(row["layer"], "Stone");
        assert_eq!(row["proto"], rows[usize::from(i % 3 != 0)]["proto"]);
    }
    for _ in 0..2 {
        apply(&mut target, json!([]), "undo", false, true);
    }
    assert_eq!(target.export_fm(), initial);
    for _ in 0..2 {
        apply(&mut target, json!([]), "redo", false, true);
    }
    assert_eq!(target.export_fm(), saved);
    assert_eq!(Document::from_fm(&saved).unwrap().export_fm(), saved);
}

#[test]
fn clipboard_curves_enter_group_before_other_definitions_without_renumbering() {
    use std::collections::BTreeSet;
    let mut source = Document::default();
    let ids = apply(
        &mut source,
        json!([
            {"op":"define_layer","name":"Tiles"},
            {"op":"define_material","name":"Stone","rgb":[10,20,30]},
            {"op":"activate_layer","name":"Tiles"},
            {"op":"cylinder","radius":200,"height":2000,"segments":48,"as":"post"},
            {"op":"make_component","target":{"ref":"post"}},
            {"op":"instance","as":"other","target":{"ref":"post"},"origin":[2000,0,0]},
            {"op":"paint","target":{"ref":"other"},"material":"Stone"}
        ]),
        "apply",
        false,
        true,
    )["events"][0]["changes"]["created"]
        .clone();
    let before = source.export_fm();
    let clip = source
        .capture_geometry(
            &source.status().revision,
            &[],
            ids.as_array()
                .unwrap()
                .iter()
                .map(|v| (v.as_str().unwrap().to_owned(), vec![]))
                .collect(),
        )
        .unwrap();
    let mut dest = Document::default();
    let leaf = apply(
        &mut dest,
        json!([{"op":"rectangle","size":[500,500]}]),
        "apply",
        false,
        true,
    )["events"][0]["changes"]["created"][0]
        .clone();
    let group = apply(
        &mut dest,
        json!([{"op":"group_objects","ids":[leaf],"name":"Room"}]),
        "apply",
        false,
        true,
    )["events"][0]["changes"]["created"][0]
        .as_str()
        .unwrap()
        .to_owned();
    apply(
        &mut dest,
        json!([
            {"op":"rotate","target":{"id":group},"axis":"z","degrees":90,"pivot":[0,0,0]},
            {"op":"translate","target":{"id":group},"delta":[0,1000,0]},
            {"op":"define_layer","name":"Tiles"},
            {"op":"define_material","name":"Stone","rgb":[10,20,30]},
            {"op":"cylinder","as":"existing","radius":300,"height":1800,"segments":24},
            {"op":"add_dimension","target":{"ref":"existing"},"binding":{"kind":"span","axis":"z"},"offset":[0,100,0]}
        ]),
        "apply",
        false,
        true,
    );
    let path = [group];
    let local = dest.import_component_clip(&source, &clip).unwrap();
    assert!(clip.permits_transfer(&path) && local.permits_path(&path));
    let initial = dest.export_fm();
    let original: Value = serde_json::from_slice(&initial).unwrap();
    let base = dest.status().revision;
    let bad = dest.paste_geometry_array(&base, &path, &local, &[[0., 2., 0.], [0., f64::NAN, 0.]]);
    assert!(!bad.ok && bad.events.is_empty());
    assert_eq!(dest.export_fm(), initial);
    let curves = |proto: &Value| -> BTreeSet<u64> {
        proto["edges"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|e| e["curve"].as_u64())
            .collect()
    };
    let old = &original["scene"]["protos"][2];
    assert_eq!(curves(old).len(), 2);
    let mut expected_dim = original["scene"]["dimensions"].clone();
    for end in ["a", "b"] {
        let anchor = &mut expected_dim[0]["anchors"][end];
        assert_eq!(anchor["proto"], 2);
        anchor["proto"] = json!(3);
        anchor.as_object_mut().unwrap().remove("proof");
    }
    let check_dim = |scene: &Value| {
        let mut dims = scene["dimensions"].clone();
        for end in ["a", "b"] {
            assert!(dims[0]["anchors"][end]
                .as_object_mut()
                .unwrap()
                .remove("proof")
                .is_some());
        }
        assert_eq!(dims, expected_dim);
    };
    let mut first = None;
    for (i, y) in [2., 4.].into_iter().enumerate() {
        let r = dest.paste_geometry(&dest.status().revision, &path, &local, [0., y, 0.]);
        assert!(r.ok && r.events.len() == 1, "{r:?}");
        first.get_or_insert(r.revision);
        let saved = dest.export_fm();
        let file: Value = serde_json::from_slice(&saved).unwrap();
        let scene = &file["scene"];
        let members = scene["groups"][0]["children"].as_array().unwrap();
        assert_eq!(members.len(), 3 + i * 2);
        let proto = &members[1]["proto"];
        assert!(members[1..]
            .iter()
            .all(|m| m["component"] == true && m["proto"] == *proto));
        assert_eq!(members[1]["xform"][12], 1.);
        assert_eq!(members[2]["xform"][13], -2.);
        assert_eq!(members[2]["layer"], "Tiles");
        assert_eq!(members[2]["material"]["mat"], "Stone");
        check_dim(scene);
        for key in ["layers", "materials"] {
            assert_eq!(scene[key], original["scene"][key]);
        }
        let new = &scene["protos"][proto.as_u64().unwrap() as usize];
        assert_eq!(curves(new).len(), 2);
        assert!(curves(old).is_disjoint(&curves(new)));
        assert_eq!(scene["protos"][3], *old);
        assert_eq!(Document::from_fm(&saved).unwrap().export_fm(), saved);
    }
    let saved = dest.export_fm();
    let shrink = dest.replace_paste_array(
        Access {
            remove: true,
            ..Access::OWNER
        },
        &first.unwrap(),
        2,
        &dest.status().revision,
        &path,
        &local,
        &[[0., 2., 0.]],
    );
    assert!(shrink.ok && shrink.events.len() == 1, "{shrink:?}");
    let reduced = dest.export_fm();
    let file: Value = serde_json::from_slice(&reduced).unwrap();
    assert_eq!(
        file["scene"]["groups"][0]["children"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert_eq!(file["scene"]["protos"][3], *old);
    check_dim(&file["scene"]);
    assert_eq!(Document::from_fm(&reduced).unwrap().export_fm(), reduced);
    apply(&mut dest, json!([]), "undo", true, true);
    assert_eq!(dest.export_fm(), saved);
    for _ in 0..2 {
        apply(&mut dest, json!([]), "undo", true, true);
    }
    assert_eq!(dest.export_fm(), initial);
    for _ in 0..2 {
        apply(&mut dest, json!([]), "redo", false, true);
    }
    assert_eq!(dest.export_fm(), saved);
    apply(&mut dest, json!([]), "redo", true, true);
    assert_eq!(dest.export_fm(), reduced);
    assert_eq!(source.export_fm(), before);
}

#[test]
fn clipboard_curved_cut_separates_new_and_still_linked_families() {
    let mut source = Document::default();
    let created = apply(
        &mut source,
        json!([
            {"op":"rectangle","size":[500,500],"origin":[8000,0,0],"as":"base"},
            {"op":"make_component","target":{"ref":"base"}},
            {"op":"place_assembly","name":"Porch","children":[
                {"op":"instance","target":{"ref":"base"},"origin":[10000,0,0]}]},
            {"op":"cylinder","radius":200,"height":1700,"segments":24,"as":"p"},
            {"op":"make_component","target":{"ref":"p"}},
            {"op":"instance","target":{"ref":"p"},"origin":[2000,0,0]},
            {"op":"cylinder","radius":250,"height":2100,"segments":32,"origin":[4000,0,0],"as":"q"},
            {"op":"make_component","target":{"ref":"q"}},
            {"op":"instance","target":{"ref":"q"},"origin":[6000,0,0]}
        ]),
        "apply",
        false,
        true,
    );
    let ids = &created["events"][0]["changes"]["created"];
    let id = |i: usize| ids[i].as_str().unwrap().to_owned();
    let base = source.status().revision;
    let before = source.export_fm();
    let mut destination = Document::from_fm(&before).unwrap();
    let selection = vec![id(5), id(2), id(3)];
    let path = [id(1)];
    let captured = source
        .capture_geometry(
            &base,
            &[],
            selection.iter().map(|id| (id.clone(), vec![])).collect(),
        )
        .unwrap();
    let clip = source.prepare_root_cut(&captured).unwrap();
    assert!(clip.permits_path(&path));
    assert!(clip.permits_path(&[]) && clip.permits_transfer(&path));
    let grant = Access {
        remove: true,
        ..Access::OWNER
    };
    let removed = source.remove_confirmed_objects(grant, base, selection);
    assert!(removed.ok && removed.events.len() == 1, "{removed:?}");
    let cut = source.export_fm();
    let local = source.paste_geometry_array(
        &removed.revision,
        &path,
        &clip,
        &[[0., 2., 0.], [0., 4., 0.]],
    );
    assert!(local.ok && local.events.len() == 1, "{local:?}");
    let placed = source.export_fm();
    let original: Value = serde_json::from_slice(&before).unwrap();
    let nested: Value = serde_json::from_slice(&placed).unwrap();
    let nested = &nested["scene"];
    let live = &nested["groups"][2]["proto"];
    let children = &nested["groups"][1]["children"];
    assert_eq!(children.as_array().unwrap().len(), 7);
    for i in [1usize, 4] {
        assert_eq!(&children[i]["proto"], live);
    }
    for i in [2usize, 3, 5, 6] {
        assert_ne!(&children[i]["proto"], live);
        assert_eq!(children[i]["proto"], children[2]["proto"]);
    }
    let old = original["scene"]["groups"][4]["proto"].as_u64().unwrap() as usize;
    assert_eq!(
        nested["protos"][live.as_u64().unwrap() as usize],
        original["scene"]["protos"][old]
    );
    assert_eq!(Document::from_fm(&placed).unwrap().export_fm(), placed);
    apply(&mut source, json!([]), "undo", true, true);
    assert_eq!(source.export_fm(), cut);
    apply(&mut source, json!([]), "redo", true, true);
    assert_eq!(source.export_fm(), placed);
    apply(&mut source, json!([]), "undo", true, true);
    assert_eq!(source.export_fm(), cut);
    let imported = destination.import_component_clip(&source, &clip).unwrap();
    assert!(imported.permits_path(&path));
    let pasted = destination.paste_geometry_array(
        &destination.status().revision,
        &path,
        &imported,
        &[[0., 2., 0.], [0., 4., 0.]],
    );
    assert!(pasted.ok && pasted.events.len() == 1, "{pasted:?}");
    let saved = destination.export_fm();
    let s: Value = serde_json::from_slice(&saved).unwrap();
    let s = &s["scene"];
    let roots = &s["groups"];
    let members = roots[1]["children"].as_array().unwrap();
    assert_eq!(members.len(), 7);
    assert_eq!(members[1]["proto"], members[4]["proto"]);
    for i in [3, 5, 6] {
        assert_eq!(members[i]["proto"], members[2]["proto"]);
    }
    assert_ne!(members[1]["proto"], members[2]["proto"]);
    for row in &members[1..] {
        for i in [2, 4] {
            assert_ne!(row["proto"], roots[i]["proto"]);
        }
    }
    let mut rims = std::collections::BTreeMap::new();
    for proto in s["protos"].as_array().unwrap() {
        for id in proto["edges"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|e| e["curve"].as_u64())
        {
            *rims.entry(id).or_insert(0) += 1;
        }
    }
    let mut counts = rims.into_values().collect::<Vec<_>>();
    counts.sort();
    assert_eq!(counts, [24, 24, 24, 24, 32, 32, 32, 32]);
    assert_eq!(Document::from_fm(&saved).unwrap().export_fm(), saved);
    apply(&mut destination, json!([]), "undo", false, true);
    assert_eq!(destination.export_fm(), before);
    apply(&mut destination, json!([]), "redo", false, true);
    assert_eq!(destination.export_fm(), saved);
    assert_eq!(source.export_fm(), cut);
    let paired = source.paste_geometry(&source.status().revision, &[], &clip, [0., 2., 0.]);
    assert!(paired.ok && paired.events.len() == 1, "{paired:?}");
    let file = source.export_fm();
    let data: Value = serde_json::from_slice(&file).unwrap();
    let roots = &data["scene"]["groups"];
    assert_eq!(roots[2]["proto"], roots[3]["proto"]);
    assert_eq!(roots[4]["proto"], roots[5]["proto"]);
    assert_ne!(roots[3]["proto"], roots[4]["proto"]);
    assert_eq!(Document::from_fm(&file).unwrap().export_fm(), file);
    apply(&mut source, json!([]), "undo", true, true);
    assert_eq!(source.export_fm(), cut);
    apply(&mut source, json!([]), "undo", true, true);
    assert_eq!(source.export_fm(), before);
}

#[test]
fn clipboard_cut_rebases_plates_and_whole_curved_families_in_a_rotated_parent() {
    let mut d = Document::default();
    let ids = apply(
        &mut d,
        json!([
            // The target has the same IDs. A pasted family must still be independent.
            {"op":"cylinder","radius":200,"height":2000,"segments":48,"as":"post"},
            {"op":"make_component","target":{"ref":"post"}},
            {"op":"rectangle","size":[1000,1000],"origin":[2000,0,0],"as":"panel"},
            {"op":"make_component","target":{"ref":"panel"}},
            {"op":"rectangle","size":[1000,1000]}
        ]),
        "apply",
        false,
        true,
    )["events"][0]["changes"]["created"]
        .clone();
    let group = apply(
        &mut d,
        json!([
            {"op":"group_objects","ids":[ids[2]],"name":"Room"}
        ]),
        "apply",
        false,
        true,
    )["events"][0]["changes"]["created"][0]
        .as_str()
        .unwrap()
        .to_owned();
    apply(
        &mut d,
        json!([
            {"op":"rotate","target":{"id":group},"axis":"z","degrees":90,"pivot":[0,0,0]},
            {"op":"translate","target":{"id":group},"delta":[0,1000,0]}
        ]),
        "apply",
        false,
        true,
    );
    let base = d.status().revision;
    let capture = |n: usize| {
        let clip = d
            .capture_geometry(
                &base,
                &[],
                vec![(ids[n].as_str().unwrap().to_owned(), vec![])],
            )
            .unwrap();
        d.prepare_root_cut(&clip).unwrap()
    };
    let panel = capture(1);
    let post = capture(0);
    let path = [group];
    assert!(panel.permits_path(&path));
    assert!(post.permits_path(&path));
    let mut dest = Document::from_fm(&d.export_fm()).unwrap();
    let imported = dest.import_component_clip(&d, &panel).unwrap();
    assert!(imported.permits_path(&path));
    assert!(!imported.permits_transfer(&path));
    assert!(post.permits_transfer(&path));
    let curved = dest.import_component_clip(&d, &post).unwrap();
    assert!(curved.permits_path(&path));
    assert!(!curved.permits_transfer(&path));
    let initial = dest.export_fm();
    let revision = dest.status().revision;
    for denied in [&post, &panel] {
        let r = dest.paste_geometry(&revision, &path, denied, [0.; 3]);
        assert!(!r.ok && r.events.is_empty());
        assert_eq!(dest.export_fm(), initial);
    }
    let columns =
        dest.paste_geometry_array(&revision, &path, &curved, &[[0., 2., 0.], [0., 4., 0.]]);
    assert!(columns.ok && columns.events.len() == 1, "{columns:?}");
    let pairs = dest.export_fm();
    let data: Value = serde_json::from_slice(&pairs).unwrap();
    let posts = &data["scene"]["groups"][2]["children"];
    assert_eq!(posts[1]["proto"], posts[2]["proto"]);
    assert_ne!(posts[1]["proto"], data["scene"]["groups"][0]["proto"]);
    assert_eq!(posts[1]["xform"][12], 1.);
    assert_eq!(posts[2]["xform"][12], 3.);
    assert_eq!(Document::from_fm(&pairs).unwrap().export_fm(), pairs);
    apply(&mut dest, json!([]), "undo", false, true);
    assert_eq!(dest.export_fm(), initial);
    let pasted = dest.paste_geometry_array(
        &dest.status().revision,
        &path,
        &imported,
        &[[0., 2., 0.], [0., 4., 0.]],
    );
    assert!(pasted.ok && pasted.events.len() == 1, "{pasted:?}");
    let saved = dest.export_fm();
    let data: Value = serde_json::from_slice(&saved).unwrap();
    let roots = &data["scene"]["groups"];
    let children = &roots[2]["children"];
    assert_eq!(children[1]["component"], true);
    assert_eq!(children[1]["xform"][12], 1.);
    assert_eq!(children[1]["xform"][13], -2.);
    assert_eq!(children[2]["xform"][12], 3.);
    assert_eq!(children[1]["proto"], children[2]["proto"]);
    assert_ne!(children[1]["proto"], roots[1]["proto"]);
    assert_ne!(children[1]["uid"], roots[1]["uid"]);
    apply(&mut dest, json!([]), "undo", false, true);
    assert_eq!(dest.export_fm(), initial);
    apply(&mut dest, json!([]), "redo", false, true);
    assert_eq!(dest.export_fm(), saved);
    assert_eq!(Document::from_fm(&saved).unwrap().export_fm(), saved);
    let before = d.export_fm();
    let denied = d.remove_confirmed_objects(
        Access::OWNER,
        base.clone(),
        vec![ids[0].as_str().unwrap().to_owned()],
    );
    assert!(!denied.ok && denied.events.is_empty());
    assert_eq!(d.export_fm(), before);
    let removed = d.remove_confirmed_objects(
        Access {
            remove: true,
            ..Access::OWNER
        },
        base,
        vec![ids[1].as_str().unwrap().to_owned()],
    );
    assert!(removed.ok, "{removed:?}");
    let cut = d.export_fm();
    let r = d.paste_geometry(&d.status().revision, &path, &panel, [0.; 3]);
    assert!(r.ok && r.events.len() == 1, "{r:?}");
    let pasted = d.export_fm();
    let data: Value = serde_json::from_slice(&pasted).unwrap();
    let row = &data["scene"]["groups"][1]["children"][1];
    assert_eq!(row["component"], true);
    assert_eq!(row["xform"][12], -1.);
    assert_eq!(row["xform"][13], -2.);
    apply(&mut d, json!([]), "undo", false, true);
    assert_eq!(d.export_fm(), cut);
    apply(&mut d, json!([]), "redo", false, true);
    assert_eq!(d.export_fm(), pasted);
    assert_eq!(Document::from_fm(&pasted).unwrap().export_fm(), pasted);
}

#[test]
fn clipboard_transfer_preserves_layers_and_rejects_live_definitions() {
    let mut source = Document::default();
    let ids = apply(
        &mut source,
        json!([
            {"op":"define_layer","name":"Stone"},
            {"op":"activate_layer","name":"Stone"},
            {"op":"rectangle","size":[1000,1000]},
            {"op":"rectangle","as":"panel","size":[1000,1000],"origin":[2000,0,0]},
            {"op":"make_component","target":{"ref":"panel"}}
        ]),
        "apply",
        false,
        true,
    )["events"][0]["changes"]["created"]
        .clone();
    let capture = |n: usize| {
        source
            .capture_geometry(
                &source.status().revision,
                &[],
                vec![(ids[n].as_str().unwrap().to_owned(), vec![])],
            )
            .unwrap()
    };
    let frozen = capture(0);
    let linked = capture(1);
    assert!(frozen.independent() && !linked.independent());
    let mut dest = Document::default();
    assert!(dest.import_geometry_clip(&source, &linked).is_err());
    let local = dest.import_geometry_clip(&source, &frozen).unwrap();
    let family = dest.import_component_clip(&source, &linked).unwrap();
    assert!(!family.independent() && family.groups_only());
    let mut nested = Document::default();
    let panel = apply(
        &mut nested,
        json!([{"op":"rectangle","origin":[5000,0,0],"size":[500,500]}]),
        "apply",
        false,
        true,
    )["events"][0]["changes"]["created"]
        .clone();
    let root = apply(
        &mut nested,
        json!([{"op":"group_objects","name":"Room","ids":panel}]),
        "apply",
        false,
        true,
    )["events"][0]["changes"]["created"][0]
        .as_str()
        .unwrap()
        .to_owned();
    let path = [root];
    let nested_family = nested.import_component_clip(&source, &linked).unwrap();
    assert!(source.import_component_clip(&dest, &family).is_err());
    assert!(source.import_geometry_clip(&dest, &family).is_err());
    assert!(family.permits_path(&["parent".into()]));
    let staged = source.prepare_component_cut(&linked).unwrap();
    assert!(staged.creates_definitions() && staged.component_selection());
    assert!(source.prepare_component_cut(&staged).is_err());
    assert!(dest.prepare_component_cut(&linked).is_err());
    assert!(dest.import_component_clip(&dest, &staged).is_err());
    let series = dest.import_component_clip(&source, &staged).unwrap();
    assert!(series.creates_definitions() && !series.component_selection());
    assert!(source.import_component_clip(&dest, &series).is_err());
    for edit in [
        json!([]),
        json!([
            {"op":"define_layer","name":"Stone"},
            {"op":"set_layer_state","name":"Stone","locked":true}
        ]),
        json!([{"op":"set_layer_state","name":"Stone","visible":false,"locked":false}]),
    ] {
        if edit != json!([]) {
            apply(&mut dest, edit.clone(), "apply", false, true);
        }
        let before = dest.export_fm();
        let revision = dest.status().revision;
        if edit != json!([]) {
            apply(&mut nested, edit, "apply", false, true);
        }
        let start = nested.export_fm();
        let reply =
            nested.paste_geometry(&nested.status().revision, &path, &nested_family, [0.; 3]);
        assert!(!reply.ok && reply.events.is_empty());
        assert_eq!(nested.export_fm(), start);
        for snapshot in [&local, &family] {
            let reply = dest.paste_geometry(&revision, &[], snapshot, [0.; 3]);
            assert!(!reply.ok && reply.events.is_empty(), "{reply:?}");
        }
        assert_eq!(dest.status().revision, revision);
        assert_eq!(dest.export_fm(), before);
    }
    apply(
        &mut dest,
        json!([{"op":"set_layer_state","name":"Stone","visible":true}]),
        "apply",
        false,
        true,
    );
    let reply = dest.paste_geometry(&dest.status().revision, &[], &local, [0.; 3]);
    assert!(reply.ok, "{reply:?}");
    let data: Value = serde_json::from_slice(&dest.export_fm()).unwrap();
    assert_eq!(data["scene"]["groups"][0]["layer"], "Stone");
    assert_ne!(data["scene"]["groups"][0]["uid"], ids[0]);
    let reply = dest.paste_geometry_array(
        &dest.status().revision,
        &[],
        &family,
        &[[0.; 3], [0., 2., 0.]],
    );
    assert!(reply.ok && reply.events.len() == 1, "{reply:?}");
    let fm = dest.export_fm();
    let data: Value = serde_json::from_slice(&fm).unwrap();
    let rows = &data["scene"]["groups"];
    assert_eq!(rows[1]["layer"], "Stone");
    assert_eq!(rows[1]["proto"],rows[2]["proto"]);
    assert_ne!(rows[1]["uid"],ids[1]);
    assert_eq!(Document::from_fm(&fm).unwrap().export_fm(),fm);
}

#[test]
fn clipboard_keeps_both_sides_and_refuses_changed_resources_or_document() {
    let mut d = Document::default();
    apply(
        &mut d,
        json!([{"op":"define_material","name":"Brick","rgb":[34,45,56]},image("Brick",RED_BLUE)]),
        "apply",
        false,
        true,
    );
    let id=apply(&mut d,json!([{"op":"build_mesh","mesh":{
        "points":[[0,0,0],[2000,0,0],[2000,2000,0],[0,2000,0],[500,500,0],[1500,500,0],[1500,1500,0],[500,1500,0]],
        "faces":[[[0,1,2,3],[7,6,5,4]]]},
        "attributes":{"faces":[{"face":0,"material":"Brick","double_sided":true}]}}]),"apply",false,true)["events"][0]["changes"]["created"][0].clone();
    for (side, uv) in [
        (false, json!([1., 0.25, 0., 0.25, 0., 2., 0., -0.125])),
        (true, json!([0., 1., 0., 0.125, -1., 0., 0., 0.])),
    ] {
        let op = position(&mut d, &id, side, uv);
        apply(&mut d, op, "apply", false, true);
    }
    let before = d.export_fm();
    let base = d.status().revision;
    let face = serde_json::from_value(json!({"kind":"face","index":0})).unwrap();
    let clip = d
        .capture_geometry(&base, &[], vec![(id.as_str().unwrap().into(), vec![face])])
        .unwrap();
    let reject = |doc: &mut Document, revision: &str| {
        let prior = doc.export_fm();
        let state = doc.status();
        let reply = doc.paste_geometry(revision, &[], &clip, [4., 0., 0.]);
        assert!(!reply.ok && reply.events.is_empty(), "{reply:?}");
        assert_eq!(doc.export_fm(), prior);
        assert_eq!(doc.status(), state);
    };
    let mut other = Document::from_fm(&before).unwrap();
    let current = other.status().revision;
    reject(&mut other, &current);
    let blank = Document::default();
    assert!(other.import_geometry_clip(&blank, &clip).is_err());
    assert!(blank.import_geometry_clip(&d, &clip).is_err());
    let local = other.import_geometry_clip(&d, &clip).unwrap();
    assert_eq!(other.export_fm(), before);
    let placed = other.paste_geometry(&current, &[], &local, [4., 0., 0.]);
    assert!(placed.ok && placed.events.len() == 1);
    let transferred = other.export_fm();
    let data: Value = serde_json::from_slice(&transferred).unwrap();
    let faces = &data["scene"]["protos"];
    assert_eq!(faces[0]["faces"], faces[1]["faces"]);
    assert!(faces[1]["faces"][0]["back_uv"].is_array());
    assert_eq!(
        Document::from_fm(&transferred).unwrap().export_fm(),
        transferred
    );
    assert_eq!(d.export_fm(), before);
    apply(&mut other, json!([]), "undo", false, true);
    assert_eq!(other.export_fm(), before);
    apply(&mut other, json!([]), "redo", false, true);
    assert_eq!(other.export_fm(), transferred);
    for step in [
        image("Brick", "AAAAAAAAAAA="),
        json!({"op":"set_material_texture","name":"Brick","image":{"pixels":[2,1],"metres":[1.6,0.4],"rgba":RED_BLUE}}),
        json!({"op":"set_material_color","name":"Brick","rgb":[20,30,40]}),
    ] {
        apply(&mut d, json!([step]), "apply", false, true);
        let current = d.status().revision;
        assert!(d.import_geometry_clip(&other, &local).is_err());
        reject(&mut d, &current);
        apply(&mut d, json!([]), "undo", false, true);
        assert_eq!(d.export_fm(), before);
    }
    reject(&mut d, &base);
    let reply = d.paste_geometry(&d.status().revision, &[], &clip, [4., 0., 0.]);
    assert!(reply.ok, "{reply:?}");
    assert_eq!(reply.events.len(), 1);
    let changes = &reply.events[0].changes;
    assert_eq!(changes.created.len(), 1);
    assert!(changes.updated.is_empty() && changes.removed.is_empty());
    let after = d.export_fm();
    let scene: Value = serde_json::from_slice(&after).unwrap();
    let rows = &scene["scene"]["protos"];
    assert!(rows[0]["faces"][0]["back_uv"].is_array());
    assert_eq!(rows[0]["faces"], rows[1]["faces"]);
    assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
    apply(&mut d, json!([]), "undo", false, true);
    assert_eq!(d.export_fm(), before);
    apply(&mut d, json!([]), "redo", true, true);
    assert_eq!(d.export_fm(), after);
}

#[test]
fn island_rotation_carries_both_pinned_sides_only_on_the_moving_faces() {
    for hinge in [false, true] {
        let mut d = Document::default();
        apply(
            &mut d,
            json!([{"op":"define_material","name":"Brick","rgb":[34,45,56]},image("Brick",RED_BLUE)]),
            "apply",
            false,
            true,
        );
        let mesh = if hinge {
            // The stationary ring starts on the picked seam. Its first
            // vertex alone cannot decide whether its mapping should rotate.
            json!({"points":[[0,1000,0],[2000,1000,0],[2000,3000,0],[0,3000,0],
                        [500,1500,0],[1500,1500,0],[1500,2500,0],[500,2500,0],
                        [0,0,0],[2000,0,0]],
                 "faces":[[[0,1,2,3],[7,6,5,4]],[[1,0,8,9]]]})
        } else {
            json!({
            "points":[[0,0,0],[2000,0,0],[2000,2000,0],[0,2000,0],
                      [500,500,0],[1500,500,0],[1500,1500,0],[500,1500,0],
                      [6000,0,0],[7000,0,0],[7000,1000,0],[6000,1000,0]],
            "faces":[[[0,1,2,3],[7,6,5,4]],[[8,9,10,11]]]})
        };
        let id = apply(&mut d,json!([
        {"op":"build_mesh","mesh":mesh,
         "attributes":{"faces":[{"face":0,"material":"Brick","double_sided":true},{"face":1,"material":"Brick","double_sided":true}]}}
    ]),"apply",false,true)["events"][0]["changes"]["created"][0].clone();
        let front = json!([1., 0.25, 0., 0.25, 0., 2., 0., -0.125]);
        let back = json!([0., 1., 0., 0.125, -1., 0., 0., 0.]);
        for (reverse, uv) in [(false, &front), (true, &back)] {
            for i in 0..2 {
                let mut op = position(&mut d, &id, reverse, uv.clone());
                op[0]["edit"]["face"] = json!(i);
                apply(&mut d, op, "apply", false, true);
            }
        }
        let before = d.export_fm();
        let mut turn = position(&mut d, &id, false, Value::Null);
        turn[0]["edit"] = json!({"kind":"rotate_elements","elements":[{"kind":"face","index":0}],"pivot":[0,1000,0],"axis":"x","degrees":-90});
        apply(&mut d, turn.clone(), "preview", false, true);
        apply(&mut d, turn, "apply", false, true);
        let after = d.export_fm();
        let stored: Value = serde_json::from_slice(&after).unwrap();
        let faces = &stored["scene"]["protos"][0]["faces"];
        assert_eq!(
            faces[0]["front_uv"],
            json!([1., 0., -0.25, 0.5, 0., 0., -2., 1.875])
        );
        assert_eq!(
            faces[0]["back_uv"],
            json!([0., 0., -1., 1.125, -1., 0., 0., 0.])
        );
        assert_eq!(faces[1]["front_uv"], front);
        assert_eq!(faces[1]["back_uv"], back);
        assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
        apply(&mut d, json!([]), "undo", false, true);
        assert_eq!(d.export_fm(), before);
        apply(&mut d, json!([]), "redo", true, true);
        assert_eq!(d.export_fm(), after);
        if hinge {
            let sample = |uv: &Value, point: &Value, row: usize| {
                let mut coord = uv[row + 3].as_f64().unwrap();
                for k in 0..3 {
                    coord += uv[row + k].as_f64().unwrap() * point[k].as_f64().unwrap();
                }
                coord
            };
            for degrees in [31, -31] {
                d = Document::from_fm(&d.export_fm()).unwrap();
                let mut next = position(&mut d, &id, false, Value::Null);
                next[0]["edit"] = json!({"kind":"rotate_elements","elements":[{"kind":"face","index":0}],"pivot":[0,1000,0],"axis":"x","degrees":degrees});
                apply(&mut d, next, "apply", false, true);
                let scene: Value = serde_json::from_slice(&d.export_fm()).unwrap();
                let current = &scene["scene"]["protos"][0]["faces"];
                assert_eq!(current[1], faces[1]);
                for side in ["front_uv", "back_uv"] {
                    for ring in ["/vertices", "/holes/0"] {
                        let old = faces[0].pointer(ring).unwrap().as_array().unwrap();
                        let new = current[0].pointer(ring).unwrap().as_array().unwrap();
                        assert_eq!(old.len(), 4);
                        assert_eq!(old.len(), new.len());
                        for (a, b) in old.iter().zip(new) {
                            for row in [0, 4] {
                                let expected = sample(&faces[0][side], a, row);
                                let actual = sample(&current[0][side], b, row);
                                assert!(
                                    (actual - expected).abs() < 1e-6,
                                    "{side} {ring} {actual} vs {expected}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn arc_partition_inherits_both_positioned_maps_without_changing_the_palette() {
    let mut d = Document::default();
    apply(
        &mut d,
        json!([
            {"op":"define_material","name":"Brick","rgb":[34,45,56]},image("Brick",RED_BLUE)
        ]),
        "apply",
        false,
        true,
    );
    let id = apply(&mut d,json!([{"op":"build_mesh",
        "mesh":{"points":[[0,0,0],[2000,0,0],[2000,2000,0],[0,2000,0]],"edges":[[0,1],[1,2],[2,3],[3,0]],"faces":[[[0,1,2,3]]]},
        "attributes":{"faces":[{"face":0,"material":"Brick","double_sided":true}]}}]),
        "apply",false,true)["events"][0]["changes"]["created"][0].clone();
    let front = json!([1., 0., 0., 0.25, 0., 2., 0., -0.1]);
    let back = json!([0., 1., 0., 0.1, -1., 0., 0., 0.]);
    for (rear, uv) in [(false, &front), (true, &back)] {
        let op = position(&mut d, &id, rear, uv.clone());
        apply(&mut d, op, "apply", false, true);
    }
    let before = d.export_fm();
    let mut trimmed = Document::from_fm(&before).unwrap();
    let mut op = position(&mut trimmed, &id, false, front.clone());
    op[0]["edit"] = json!({"kind":"round_corner","edges":[0,1],"distance":500,"segments":8});
    apply(&mut trimmed, op, "apply", false, true);
    let bytes = trimmed.export_fm();
    assert_eq!(Document::from_fm(&bytes).unwrap().export_fm(), bytes);
    let data: Value = serde_json::from_slice(&bytes).unwrap();
    let face = &data["scene"]["protos"][0]["faces"][0];
    assert_eq!(face["front_uv"], front);
    assert_eq!(face["back_uv"], back);
    let req = serde_json::from_value(
        json!({"version":1,"action":"apply","unit":"mm","base":d.status().revision,"steps":[
            {"op":"get","target":{"id":id}},
            {"op":"draw_curve","points":[[1000,0,0],[1750,250,0],[2000,1000,0]]}
        ]}),
    )
    .unwrap();
    let result = d.execute_gesture(req);
    assert!(result.ok, "{:?}", result.error);
    let after = d.export_fm();
    let saved: Value = serde_json::from_slice(&after).unwrap();
    let original: Value = serde_json::from_slice(&before).unwrap();
    for key in ["material_images", "materials", "layers"] {
        assert_eq!(saved["scene"][key], original["scene"][key]);
    }
    let faces = saved["scene"]["protos"][0]["faces"].as_array().unwrap();
    assert_eq!(faces.len(), 2);
    for face in faces {
        assert_eq!(face["front_uv"], front);
        assert_eq!(face["back_uv"], back);
    }
    assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
    for (action, expected) in [("undo", before), ("redo", after)] {
        apply(&mut d, json!([]), action, false, true);
        assert_eq!(d.export_fm(), expected);
    }
}

#[test]
fn erasing_positioned_seams_requires_identical_sides_and_keeps_both_maps() {
    for inset in [false, true] {
        let mut d = Document::default();
        let mesh = if inset {
            json!({"points":[[0,0,0],[4000,0,0],[4000,4000,0],[0,4000,0],[1000,1000,0],[3000,1000,0],[3000,3000,0],[1000,3000,0]],
                "edges":[[4,5]],"faces":[[[4,5,6,7]],[[0,1,2,3],[7,6,5,4]]]})
        } else {
            json!({"points":[[0,0,0],[1000,0,0],[2000,0,0],[0,1000,0],[1000,1000,0],[2000,1000,0]],
                "edges":[[1,4]],"faces":[[[0,1,4,3]],[[1,2,5,4]]]})
        };
        apply(
            &mut d,
            json!([
                {"op":"define_material","name":"Brick","rgb":[34,45,56]}, image("Brick",RED_BLUE)
            ]),
            "apply",
            false,
            true,
        );
        let id = apply(&mut d,json!([
            {"op":"build_mesh","mesh":mesh,"attributes":{"faces":[{"face":0,"material":"Brick","double_sided":true},{"face":1,"material":"Brick","double_sided":true}]}}
        ]),"apply",false,true)["events"][0]["changes"]["created"][0].clone();
        let erase = |d: &mut Document| {
            let mut op = position(d, &id, false, Value::Null);
            op[0]["edit"] = json!({"kind":"erase_elements","elements":[{"kind":"edge","index":0}],"keep_shared":false});
            op
        };
        let u = json!([1., 0., 0., 0.25, 0., 2., 0., -0.1]);
        let v = json!([0., 1., 0., 0.1, -1., 0., 0., 0.]);
        for (back, uv) in [(false, &u), (true, &v)] {
            for i in 0..2 {
                let mut op = position(&mut d, &id, back, uv.clone());
                op[0]["edit"]["face"] = json!(i);
                apply(&mut d, op, "apply", false, true);
                if i == 0 {
                    let op = erase(&mut d);
                    let fail = apply(&mut d, op, "apply", true, false);
                    assert_eq!(fail["error"]["code"], "attribute_conflict");
                }
            }
        }
        let before = d.export_fm();
        let op = erase(&mut d);
        apply(&mut d, op.clone(), "apply", false, false);
        apply(&mut d, op.clone(), "preview", true, true);
        apply(&mut d, op, "apply", true, true);
        let after = d.export_fm();
        let stored: Value = serde_json::from_slice(&after).unwrap();
        let faces = &stored["scene"]["protos"][0]["faces"];
        assert_eq!(faces.as_array().unwrap().len(), 1);
        assert_eq!(faces[0]["front_uv"], u);
        assert_eq!(faces[0]["back_uv"], v);
        assert_eq!(Document::from_fm(&after).unwrap().export_fm(), after);
        apply(&mut d, json!([]), "undo", false, true);
        assert_eq!(d.export_fm(), before);
        apply(&mut d, json!([]), "redo", true, true);
        assert_eq!(d.export_fm(), after);
    }
}

#[test]
fn material_rename_keeps_nested_instances_editable_as_one_definition() {
    let mut doc = Document::default();
    let created = apply(
        &mut doc,
        json!([
            {"op":"define_material","name":"Brick","rgb":[160,70,30]},
            {"op":"define_material","name":"Trim","rgb":[210,200,190]},
            {"op":"build_mesh","as":"panel","attributes":{
                "faces":[{"face":0,"material":"Trim","back_material":"Brick"}],
                "edges":[{"edge":0,"material":"Brick"}]},
                "mesh":{"points":[[0,0,0],[2000,0,0],[2000,2000,0],[0,2000,0]],"faces":[[[0,1,2,3]]]}} ,
            {"op":"make_component","target":{"ref":"panel"}},
            {"op":"paint","target":{"ref":"panel"},"material":"Brick"},
            {"op":"place_assembly","name":"Room","children":[
                {"op":"instance","target":{"ref":"panel"},"origin":[3000,0,0]},
                {"op":"instance","target":{"ref":"panel"},"origin":[6000,0,0]}]}
        ]),
        "apply", false, true,
    );
    let ids = &created["events"][0]["changes"]["created"];
    let before = doc.export_fm();
    let file: Value = serde_json::from_slice(&before).unwrap();
    let child = &file["scene"]["groups"][1]["children"][0]["uid"];
    let path = [ids[1].as_str().unwrap().to_owned(), child.as_str().unwrap().to_owned()];
    let shared = |d: &Document| {
        d.capture_family_geometry(
            &d.status().revision,
            &path,
            3,
            &[formo_api::Element { kind: formo_api::ElementKind::Face, index: 0 }],
        ).unwrap();
    };
    let rename = json!([{"op":"rename_material","name":"Brick","new_name":"Clay"}]);
    apply(&mut doc, rename.clone(), "preview", false, true);
    shared(&doc);
    let reply = apply(&mut doc, rename, "apply", false, true);
    let changes = &reply["events"][0]["changes"];
    for id in ids.as_array().unwrap() {
        assert!(changes["updated"].as_array().unwrap().contains(id));
    }
    assert_eq!(changes["definitions"].as_array().unwrap().len(), 2);
    shared(&doc);
    let after = doc.export_fm();
    assert_eq!(String::from_utf8_lossy(&before).replace("\"Brick\"", "\"Clay\"").as_bytes(), after);
    apply(&mut doc, json!([]), "undo", false, true);
    assert_eq!(doc.export_fm(), before);
    shared(&doc);
    apply(&mut doc, json!([]), "redo", false, true);
    assert_eq!(doc.export_fm(), after);
    let mut reopened = Document::from_fm(&after).unwrap();
    shared(&reopened);
    let target = json!({"root_id":ids[1],"path":[child]});
    let read = serde_json::from_value(json!({"version":1,"action":"query",
        "steps":[{"op":"read_meshes","targets":[target]}]})).unwrap();
    let result = reopened.execute(Access::READ, read);
    assert!(result.ok, "{result:?}");
    let handle = &json!(result.results)[0]["instances"][0]["handle"];
    let edit = serde_json::from_value(json!({"version":1,"action":"apply",
        "base":reopened.status().revision,"steps":[{
            "op":"edit_topology","target":target,"expected":handle,
            "scope":{"kind":"definition","expected":3},
            "edit":{"kind":"set_attributes","attributes":{
                "faces":[{"face":0,"material":"Clay","back_material":"Trim"}]}}
        }]})).unwrap();
    let r = reopened.execute_family_gesture(Access::OWNER, &path, edit);
    assert!(r.ok, "{r:?}");
    shared(&reopened);
    let edited = reopened.export_fm();
    let file: Value = serde_json::from_slice(&edited).unwrap();
    assert_eq!(file["scene"]["protos"][0]["faces"][0]["mat"], "Clay");
    assert_eq!(Document::from_fm(&edited).unwrap().export_fm(), edited);
    apply(&mut reopened, json!([]), "undo", false, true);
    assert_eq!(reopened.export_fm(), after);
}

#[test]
fn renaming_a_textured_material_changes_only_its_key_across_history() {
    let mut d = Document::default();
    apply(
        &mut d,
        json!([
            {"op":"define_material","name":"Brick","rgb":[34,45,56]},
            {"op":"define_material","name":"Trim","rgb":[56,34,45]},
            image("Brick", RED_BLUE)
        ]),
        "apply", false, true,
    );
    let id = apply(&mut d, json!([{"op":"build_mesh","mesh":{
        "points":[[0,0,0],[1000,0,0],[2000,0,0],[0,1000,0],[1000,1000,0],[2000,1000,0]],
        "faces":[[[0,1,4,3]],[[1,2,5,4]]]},
        "attributes":{"edges":[{"edge":0,"material":"Brick"}],
            "faces":[{"face":0,"material":"Brick","double_sided":true},
                     {"face":1,"material":"Trim","back_material":"Brick"}]}}]),
        "apply", false, true)["events"][0]["changes"]["created"][0].clone();
    apply(&mut d, json!([{"op":"paint","target":{"id":id},"material":"Brick"}]),
        "apply", false, true);
    let u = json!([1., 0., 0., 0.25, 0., 2., 0., -0.1]);
    let v = json!([0., 1., 0., 0.1, -1., 0., 0., 0.]);
    for (back, uv) in [(false, u.clone()), (true, v.clone())] {
        let step = position(&mut d, &id, back, uv);
        apply(&mut d, step, "apply", false, true);
    }
    let old = d.export_fm();
    let tile = d.textures().get("Brick").unwrap().id.clone();
    let rename = json!({"op":"rename_material","name":"Brick","new_name":"Slate"});
    let denied = serde_json::from_value(json!({"version":1,"action":"apply",
        "base":d.status().revision,"steps":[rename]})).unwrap();
    let result = d.execute(Access { resources: false, ..Access::OWNER }, denied);
    assert_eq!(result.error.unwrap().code, "permission");
    for bad in [
        json!([{"op":"rename_material","name":"Brick","new_name":"Trim"}]),
        json!([{"op":"rename_material","name":"Brick","new_name":" "}]),
        json!([{"op":"rename_material","name":"Missing","new_name":"Slate"}]),
        json!([rename, {"op":"set_material_color","name":"Trim","rgb":[1,2,3]}]),
    ] {
        apply(&mut d, bad, "apply", false, false);
    }
    apply(&mut d, json!([rename]), "preview", false, true);
    let res = apply(&mut d, json!([rename]), "apply", false, true);
    let changes = &res["events"][0]["changes"];
    assert_eq!(changes["materials_removed"], json!(["Brick"]));
    assert_eq!(changes["materials_added"], json!(["Slate"]));
    assert_eq!(changes["updated"], json!([id]));
    assert_eq!(d.textures().get("Slate").unwrap().id, tile);
    let after = d.export_fm();
    assert_eq!(String::from_utf8_lossy(&old).replace("\"Brick\"", "\"Slate\"").as_bytes(), after);
    let undo = apply(&mut d, json!([]), "undo", false, true);
    assert_eq!(undo["events"][0]["changes"]["materials_added"], json!(["Brick"]));
    assert_eq!(d.export_fm(), old);
    apply(&mut d, json!([]), "redo", false, true);
    assert_eq!(d.export_fm(), after);
    let mut d = Document::from_fm(&after).unwrap();
    assert_eq!(d.export_fm(), after);
    apply(&mut d, json!([{"op":"set_material_color","name":"Slate","rgb":[0,1,2]}]),
        "apply", false, true);
    let tinted = d.export_fm();
    let file: Value = serde_json::from_slice(&tinted).unwrap();
    let face = &file["scene"]["protos"][0]["faces"][0];
    assert_eq!(face["front_uv"], u);
    assert_eq!(face["back_uv"], v);
    assert_eq!(d.textures().get("Slate").unwrap().metres, [0.8, 0.4]);
    assert_eq!(Document::from_fm(&tinted).unwrap().export_fm(), tinted);
}

#[test]
fn positioned_faces_are_revision_bound_protected_and_side_specific() {
    let mut d = Document::default();
    apply(
        &mut d,
        json!([{"op":"define_material","name":"Brick","rgb":[34,45,56]},image("Brick",RED_BLUE)]),
        "apply",
        false,
        true,
    );
    let id=apply(&mut d,json!([{"op":"build_mesh","mesh":{"points":[[0,0,0],[1000,0,0],[2000,0,0],[0,1000,0],[1000,1000,0],[2000,1000,0]],
        "faces":[[[0,1,4,3]],[[1,2,5,4]]]},"attributes":{"faces":[{"face":0,"material":"Brick","double_sided":true},{"face":1,"material":"Brick"}]}}]),"apply",false,true)["events"][0]["changes"]["created"][0].clone();
    let old = d.export_fm();
    let u = json!([1., 0., 0., 0.25, 0., 2., 0., -0.1]);
    let v = json!([0., 1., 0., 0.1, -1., 0., 0., 0.]);
    for bad in [
        json!([1., 0., 0., 0., 2., 0., 0., 0.]),
        json!([1., 0., 0., 0., 0., 0., 1., 0.]),
    ] {
        let op = position(&mut d, &id, false, bad);
        apply(&mut d, op, "apply", false, false);
    }
    let mut sample = position(&mut d, &id, false, u.clone());
    for invalid in [
        json!([[0, u], [0, v]]),
        json!([[0, u], [1, [1., 0., 0., 0., 0., 0., 1., 0.]]]),
        json!([[0, u], [2, v]]),
    ] {
        sample[0]["edit"] =
            json!({"kind":"paint_sample","material":"Brick","back":true,"placements":invalid});
        apply(&mut d, sample.clone(), "apply", false, false);
    }
    sample[0]["edit"] =
        json!({"kind":"paint_sample","material":"Brick","back":true,"placements":[[0,u],[1,v]]});
    let req = serde_json::from_value(
        json!({"version":1,"action":"apply","base":d.status().revision,"steps":sample}),
    )
    .unwrap();
    assert!(!d.execute(Access::OWNER, req).ok);
    apply(&mut d, sample, "apply", false, true);
    let sampled: Value = serde_json::from_slice(&d.export_fm()).unwrap();
    assert_eq!(sampled["scene"]["protos"][0]["faces"][1]["back_uv"], v);
    apply(&mut d, json!([]), "undo", false, true);
    assert_eq!(d.export_fm(), old);
    let op = position(&mut d, &id, false, u.clone());
    apply(&mut d, op.clone(), "preview", false, true);
    apply(&mut d, op.clone(), "apply", false, true);
    let front = d.export_fm();
    apply(&mut d, op, "apply", false, false);
    apply(&mut d, json!([]), "undo", false, true);
    assert_eq!(d.export_fm(), old);
    apply(&mut d, json!([]), "redo", false, true);
    assert_eq!(d.export_fm(), front);
    let mut d = Document::from_fm(&front).unwrap();
    let op = position(&mut d, &id, true, v.clone());
    apply(&mut d, op, "apply", false, true);
    let bytes = d.export_fm();
    let file: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(file["igz_format"], 12);
    let faces = &file["scene"]["protos"][0]["faces"];
    assert_eq!(faces[0]["front_uv"], u);
    assert_eq!(faces[0]["back_uv"], v);
    assert!(faces[1].get("front_uv").is_none());
    assert_eq!(Document::from_fm(&bytes).unwrap().export_fm(), bytes);
    // Re-encoding via Value reorders front_uv and back_uv, which alone
    // makes the native snapshot invalid. Change one field at a time.
    let raw = std::str::from_utf8(&bytes).unwrap();
    let stale = raw.replacen(r#""igz_format":12"#, r#""igz_format":11"#, 1);
    assert_ne!(stale, raw);
    assert!(Document::from_fm(stale.as_bytes()).is_err());
    let invalid = raw.replacen(
        &format!(r#""back_uv":{v}"#),
        r#""back_uv":[0.0,0.0,1.0,0.0,0.0,1.0,0.0,0.0]"#,
        1,
    );
    assert_ne!(invalid, raw);
    assert!(Document::from_fm(invalid.as_bytes()).is_err());
    let remove = json!([{"op":"set_material_texture","name":"Brick","image":null}]);
    apply(&mut d, remove.clone(), "apply", true, false);
    for back in [true, false] {
        let reset = position(&mut d, &id, back, Value::Null);
        apply(&mut d, reset, "apply", false, true);
    }
    apply(&mut d, remove, "apply", true, true);
    assert!(d.textures().is_empty());
}

fn image(name: &str, rgba: &str) -> Value {
    json!({"op":"set_material_texture","name":name,"image":{"pixels":[2,1],"metres":[0.8,0.4],"rgba":rgba}})
}
const RED_BLUE: &str = "/wAA/wAA//8=";

#[test]
fn image_transaction_history_and_fm_are_lossless() {
    let mut d = Document::default();
    let old = d.export_fm();
    let steps =
        json!([{"op":"define_material","name":"Brick","rgb":[34,45,56]},image("Brick",RED_BLUE)]);
    apply(&mut d, steps.clone(), "preview", false, true);
    let res = apply(&mut d, steps, "apply", false, true);
    assert_eq!(
        res["events"][0]["changes"]["materials_added"],
        json!(["Brick"])
    );
    let tex = d.textures().get("Brick").unwrap();
    assert_eq!(&*tex.rgba, &[255, 0, 0, 255, 0, 0, 255, 255]);
    assert!(!tex.alpha);
    let id = tex.id.clone();
    let painted = d.export_fm();
    apply(&mut d, json!([]), "undo", false, true);
    assert_eq!(old, d.export_fm());
    apply(&mut d, json!([]), "redo", false, true);
    assert_eq!(painted, d.export_fm());
    assert_eq!(id, d.textures().get("Brick").unwrap().id);
    let res = apply(
        &mut d,
        json!([image("Brick", "AAAAAAAAAAA=")]),
        "apply",
        false,
        true,
    );
    assert_eq!(
        res["events"][0]["changes"]["materials_updated"],
        json!(["Brick"])
    );
    let tex = d.textures().get("Brick").unwrap();
    assert!(tex.alpha && tex.id != id);
    apply(&mut d, json!([]), "undo", false, true);
    assert_eq!(d.export_fm(), painted);
    let mut d = Document::from_fm(&painted).unwrap();
    assert_eq!(painted, d.export_fm());
    let remove = json!([{"op":"set_material_texture","name":"Brick","image":null}]);
    apply(&mut d, remove.clone(), "apply", false, false);
    apply(&mut d, remove, "apply", true, true);
    assert!(d.textures().is_empty());
    apply(&mut d, json!([]), "undo", false, true);
    assert_eq!(d.export_fm(), painted);
    apply(&mut d, json!([]), "redo", false, false);
    let mut file: Value = serde_json::from_slice(&painted).unwrap();
    assert_eq!(file["igz_format"], 11);
    file["igz_format"] = json!(10);
    assert!(Document::from_fm(&serde_json::to_vec(&file).unwrap()).is_err());
    file["igz_format"] = json!(11);
    file["scene"]["material_images"][0][0] = json!("missing");
    assert!(Document::from_fm(&serde_json::to_vec(&file).unwrap()).is_err());
}

#[test]
fn malformed_or_untrusted_pixels_never_publish_a_palette_entry() {
    let mut d = Document::default();
    let add = json!({"op":"define_material","name":"Brick","rgb":[14,5,8]});
    let mut huge = image("Brick", RED_BLUE);
    huge["image"]["pixels"] = json!([u32::MAX, 0]);
    let mut zero = image("Brick", RED_BLUE);
    zero["image"]["metres"] = json!([0., 1.]);
    for invalid in [
        huge,
        zero,
        image("Brick", "@@@@@@======"),
        image("Brick", "AA=="),
        image("missing", RED_BLUE),
    ] {
        apply(&mut d, json!([add, invalid]), "apply", false, false);
    }
    let request=serde_json::from_value(json!({"version":1,"action":"apply","base":d.status().revision,"steps":[add,image("Brick",RED_BLUE)]})).unwrap();
    assert!(!d.execute(Access::OWNER, request).ok);
    assert!(d.textures().is_empty());
}
