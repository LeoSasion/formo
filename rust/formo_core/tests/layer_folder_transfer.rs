// SPDX-License-Identifier: GPL-3.0-or-later
//! Cross-project copies and native model inserts check the entire layer path.
use formo_api::{Action, LayerFolderEdit, Request, Step};
use formo_core::model::{Access, Document, GeometryClip};
use serde_json::{json, Value};

fn edit(doc: &mut Document, edit: LayerFolderEdit) {
    let mut request = Request::new(Action::Apply);
    request.base = Some(doc.status().revision);
    request.steps.push(Step::EditLayerFolder { edit });
    let reply = doc.execute_gesture(request);
    assert!(reply.ok, "{reply:?}");
    assert_eq!(reply.events.len(), 1);
}

fn apply(doc: &mut Document, steps: Value) {
    let mut request = Request::new(Action::Apply);
    request.base = Some(doc.status().revision);
    request.steps = serde_json::from_value(steps).unwrap();
    let reply = doc.execute(Access::OWNER, request);
    assert!(reply.ok, "{reply:?}");
    assert_eq!(reply.events.len(), 1);
}

fn branch(doc: &mut Document, path: &[&str]) {
    let mut parent = None;
    for &name in path {
        edit(
            doc,
            LayerFolderEdit::Create {
                name: name.into(),
                parent,
            },
        );
        parent = Some(name.to_owned());
    }
}

fn source() -> Document {
    let mut doc = Document::default();
    branch(&mut doc, &["Building", "Facade", "Frame"]);
    // Folders and layers have separate namespaces.
    edit(
        &mut doc,
        LayerFolderEdit::CreateLayer {
            name: "Frame".into(),
            parent: "Frame".into(),
        },
    );
    apply(
        &mut doc,
        json!([
            {"op":"define_material","name":"Bronze","rgb":[134,85,46]},
            {"op":"activate_layer","name":"Frame"},
            {"op":"rectangle","as":"panel","size":[1.25,1.5]},
            {"op":"make_component","target":{"ref":"panel"}},
            {"op":"instance","target":{"ref":"panel"},"as":"second","origin":[2.,0.,0.]},
            {"op":"paint","target":{"ref":"second"},"material":"Bronze"}
        ]),
    );
    Document::from_fm(&doc.export_fm()).unwrap()
}

fn target(path: &[&str]) -> Document {
    let mut doc = Document::default();
    apply(
        &mut doc,
        json!([
            {"op":"rectangle","origin":[10.,0.,0.],"size":[0.5,0.75]}
        ]),
    );
    branch(&mut doc, path);
    Document::from_fm(&doc.export_fm()).unwrap()
}

fn history(doc: &mut Document, action: Action, expected: &[u8]) {
    let mut request = Request::new(action);
    request.base = Some(doc.status().revision);
    let reply = doc.execute(Access::OWNER, request);
    assert!(reply.ok, "{reply:?}");
    assert_eq!(reply.events.len(), 1);
    assert_eq!(doc.export_fm(), expected);
}

#[test]
fn insertion_into_matching_layer_path_preserves_shared_geometry_and_paint() {
    let src = source();
    let original = src.export_fm();
    let mut dst = target(&["Building", "Facade", "Frame"]);
    let before = dst.export_fm();
    let base = dst.status().revision;
    let clip = dst
        .prepare_model_insert(&base, &src, &src.status().revision, "Panels".into())
        .unwrap();
    assert!(clip.creates_definitions());
    assert_eq!(dst.export_fm(), before);
    let reply = dst.paste_geometry(&base, &[], &clip, [0., 3., 0.]);
    assert!(reply.ok, "{reply:?}");
    assert_eq!(reply.events.len(), 1);
    let changes = &reply.events[0].changes;
    assert_eq!(changes.layers_added, ["Frame"]);
    assert_eq!(changes.materials_added, ["Bronze"]);
    assert!(changes.layer_folders_changed);

    let saved = dst.export_fm();
    let reopened = Document::from_fm(&saved).unwrap();
    assert_eq!(reopened.export_fm(), saved);
    assert_eq!(reopened.layer_folders(), src.layer_folders());
    let old: Value = serde_json::from_slice(&before).unwrap();
    let input: Value = serde_json::from_slice(&original).unwrap();
    let file: Value = serde_json::from_slice(&saved).unwrap();
    let scene = &file["scene"];
    assert_eq!(scene["groups"].as_array().unwrap().len(), 2);
    assert_eq!(scene["groups"][0], old["scene"]["groups"][0]);
    assert_eq!(scene["protos"][0], old["scene"]["protos"][0]);
    assert_eq!(scene["layers"][1]["name"], "Frame");
    assert_eq!(scene["layers"][1]["folder"], "Frame");
    let children = scene["groups"][1]["children"].as_array().unwrap();
    assert_eq!(children.len(), 2);
    assert_ne!(children[0]["uid"], children[1]["uid"]);
    assert_eq!(children[0]["proto"], children[1]["proto"]);
    assert_ne!(children[0]["proto"], scene["groups"][0]["proto"]);
    let proto = children[0]["proto"].as_u64().unwrap() as usize;
    assert_eq!(scene["protos"][proto], input["scene"]["protos"][0]);
    for child in children {
        assert_eq!(child["component"], true);
        assert_eq!(child["layer"], "Frame");
    }
    assert_eq!(children[1]["material"]["mat"], "Bronze");
    assert_eq!(
        children[1]["material"],
        input["scene"]["groups"][1]["material"]
    );
    history(&mut dst, Action::Undo, &before);
    history(&mut dst, Action::Redo, &saved);
    assert_eq!(src.export_fm(), original);
}

#[test]
fn insertion_rejects_missing_or_differently_rooted_layer_path_before_writing() {
    let src = source();
    let original = src.export_fm();
    let source_revision = src.status().revision;
    for path in [
        &[][..],
        &["Building", "Facade"],
        // Same leaf and immediate parent, different grandparent.
        &["Site", "Facade", "Frame"],
    ] {
        let mut dst = target(path);
        let before = dst.export_fm();
        edit(
            &mut dst,
            LayerFolderEdit::Create {
                name: "Spare".into(),
                parent: None,
            },
        );
        let redo = dst.export_fm();
        history(&mut dst, Action::Undo, &before);
        let base = dst.status().revision;
        let error = dst
            .prepare_model_insert(&base, &src, &source_revision, "Panels".into())
            .err()
            .expect("a missing or mismatched folder must block insertion");
        assert_eq!(error.code, "layer_folder", "{path:?}");
        assert_eq!(dst.status().revision, base);
        assert_eq!(dst.export_fm(), before);
        history(&mut dst, Action::Redo, &redo);
        assert_eq!(src.status().revision, source_revision);
        assert_eq!(src.export_fm(), original);
    }
}

fn with_layer(root: Option<&str>) -> Document {
    let mut doc = Document::default();
    if let Some(root) = root {
        branch(&mut doc, &[root, "Facade", "Frame"]);
        edit(
            &mut doc,
            LayerFolderEdit::CreateLayer {
                name: "Frame".into(),
                parent: "Frame".into(),
            },
        );
    } else {
        apply(&mut doc, json!([{"op":"define_layer","name":"Frame"}]));
    }
    doc
}

fn capture(src: &mut Document, component: bool) -> GeometryClip {
    apply(
        src,
        json!([
            {"op":"activate_layer","name":"Frame"},
            {"op":"rectangle","size":[1.,1.]}
        ]),
    );
    let file: Value = serde_json::from_slice(&src.export_fm()).unwrap();
    let id = file["scene"]["groups"][0]["uid"].as_str().unwrap();
    if component {
        apply(src, json!([{"op":"make_component","target":{"id":id}}]));
    }
    src.capture_geometry(&src.status().revision, &[], vec![(id.into(), vec![])])
        .unwrap()
}

fn import(
    dst: &Document,
    src: &Document,
    clip: &GeometryClip,
) -> Result<GeometryClip, formo_api::Failure> {
    if clip.component_selection() {
        dst.import_component_clip(src, clip)
    } else {
        dst.import_geometry_clip(src, clip)
    }
}

fn move_branch(doc: &mut Document) {
    edit(
        doc,
        LayerFolderEdit::Move {
            folders: vec!["Facade".into()],
            layers: vec![],
            parent: Some("Site".into()),
        },
    );
}

fn reject_stale_paste(doc: &mut Document, clip: &GeometryClip) {
    reject_placement(doc, clip, "layer_folder");
}

fn reject_placement(doc: &mut Document, clip: &GeometryClip, code: &str) {
    let base = doc.status().revision;
    let before = doc.export_fm();
    let reply = doc.paste_geometry(&base, &[], clip, [0., 6., 0.]);
    assert!(!reply.ok && reply.events.is_empty(), "{reply:?}");
    assert_eq!(reply.error.unwrap().code, code);
    assert_eq!(doc.status().revision, base);
    assert_eq!(doc.export_fm(), before);
}

#[test]
fn cross_project_layer_paths_are_checked_on_independent_and_component_copies() {
    for component in [false, true] {
        let mut src = with_layer(Some("Building"));
        let clip = capture(&mut src, component);
        assert_eq!(clip.component_selection(), component);
        for dst in [
            with_layer(Some("Site")),
            with_layer(None),
            Document::default(),
        ] {
            let original = dst.export_fm();
            let failure = import(&dst, &src, &clip).err().expect("folder mismatch");
            assert_eq!(failure.code, "layer_folder");
            assert_eq!(dst.export_fm(), original);
        }
        let mut dst = with_layer(Some("Building"));
        let local = import(&dst, &src, &clip).unwrap();
        // An unrelated new folder is not a reason to invalidate the clip.
        branch(&mut dst, &["Site"]);
        let before = dst.export_fm();
        move_branch(&mut dst);
        reject_stale_paste(&mut dst, &local);
        history(&mut dst, Action::Undo, &before);
        for y in [2., 4.] {
            let paste = dst.paste_geometry(&dst.status().revision, &[], &local, [0., y, 0.]);
            assert!(paste.ok, "{paste:?}");
        }
        let saved = dst.export_fm();
        assert_eq!(Document::from_fm(&saved).unwrap().export_fm(), saved);

        branch(&mut src, &["Site"]);
        move_branch(&mut src);
        // A stale source must not follow the new path into a different document.
        assert!(import(&with_layer(Some("Site")), &src, &clip).is_err());
        // The original document keeps the same layer and can still copy it.
        let same = src.paste_geometry(&src.status().revision, &[], &clip, [0., 2., 0.]);
        assert!(same.ok, "{same:?}");
    }
}

#[test]
fn unfiled_copies_do_not_acquire_a_foreign_folder() {
    let mut src = with_layer(None);
    let clip = capture(&mut src, false);
    assert!(import(&with_layer(Some("Building")), &src, &clip).is_err());
    let mut dst = with_layer(None);
    let local = import(&dst, &src, &clip).unwrap();
    let paste = dst.paste_geometry(&dst.status().revision, &[], &local, [0., 2., 0.]);
    assert!(paste.ok, "{paste:?}");
    branch(&mut dst, &["Later"]);
    edit(
        &mut dst,
        LayerFolderEdit::Move {
            folders: vec![],
            layers: vec!["Frame".into()],
            parent: Some("Later".into()),
        },
    );
    reject_stale_paste(&mut dst, &local);
}

#[test]
fn inserted_resource_rechecks_ancestors_before_repeated_placement() {
    let src = source();
    let mut dst = target(&["Building", "Facade", "Frame"]);
    branch(&mut dst, &["Site"]);
    let base = dst.status().revision;
    let clip = dst
        .prepare_model_insert(&base, &src, &src.status().revision, "Pair".into())
        .unwrap();
    let first = dst.paste_geometry(&base, &[], &clip, [0., 2., 0.]);
    assert!(first.ok, "{first:?}");
    let before = dst.export_fm();
    move_branch(&mut dst);
    reject_stale_paste(&mut dst, &clip);
    history(&mut dst, Action::Undo, &before);
    let more = dst.paste_geometry(&dst.status().revision, &[], &clip, [0., 4., 0.]);
    assert!(more.ok, "{more:?}");
    let saved = dst.export_fm();
    assert_eq!(Document::from_fm(&saved).unwrap().export_fm(), saved);
}

#[test]
fn cross_project_copy_checks_face_layer_even_when_owner_is_unfiled() {
    let mut src = with_layer(Some("Building"));
    apply(
        &mut src,
        json!([
            {"op":"rectangle","as":"p","size":[2.,1.]},
            {"op":"edit_topology","target":{"ref":"p"},"edit":{"kind":"set_attributes",
                "attributes":{"faces":[{"face":0,"layer":"Frame"}]}}}
        ]),
    );
    let file: Value = serde_json::from_slice(&src.export_fm()).unwrap();
    let row = &file["scene"]["groups"][0];
    assert!(row.get("layer").is_none());
    let id = row["uid"].as_str().unwrap();
    let clip = src
        .capture_geometry(&src.status().revision, &[], vec![(id.into(), vec![])])
        .unwrap();
    let other = with_layer(Some("Site"));
    let err = other
        .import_geometry_clip(&src, &clip)
        .err()
        .expect("face tag must be checked");
    assert_eq!(err.code, "layer_folder");
    assert!(with_layer(Some("Building"))
        .import_geometry_clip(&src, &clip)
        .is_ok());
}

#[test]
fn synthetic_wrapper_follows_the_destination_layer_at_binding_only() {
    let mut src = Document::default();
    apply(&mut src, json!([{"op":"rectangle","size":[2.,1.]}]));
    let mut dst = with_layer(Some("Building"));
    branch(&mut dst, &["Site"]);
    apply(&mut dst, json!([{"op":"activate_layer","name":"Frame"}]));
    let before = dst.export_fm();
    let clip = dst
        .prepare_model_insert(
            &dst.status().revision,
            &src,
            &src.status().revision,
            "Panel".into(),
        )
        .unwrap();
    move_branch(&mut dst);
    reject_stale_paste(&mut dst, &clip);
    history(&mut dst, Action::Undo, &before);
    let reply = dst.paste_geometry(&dst.status().revision, &[], &clip, [0.; 3]);
    assert!(reply.ok, "{reply:?}");
    let file: Value = serde_json::from_slice(&dst.export_fm()).unwrap();
    assert_eq!(file["scene"]["groups"][0]["layer"], "Frame");
}

fn set_print(doc: &mut Document, layer: &str, printable: bool) {
    let mut req = Request::new(Action::Apply);
    req.base = Some(doc.status().revision);
    req.steps.push(Step::SetLayerPrint {
        layers: vec![layer.into()],
        printable,
    });
    let reply = doc.execute_gesture(req);
    assert!(reply.ok && reply.events.len() == 1, "{reply:?}");
    assert!(reply.events[0].changes.layer_print_changed);
}

#[test]
fn layer_print_transfer_rechecks_bound_layers_and_untagged_geometry() {
    for component in [false, true] {
        for layer in ["Frame", "Layer 0"] {
            let mut src = with_layer(None);
            let clip = capture(&mut src, component);
            let mut dst = with_layer(None);
            let local = import(&dst, &src, &clip).unwrap();
            let before = dst.export_fm();
            // A named owner still has untagged edges and faces on Layer 0.
            set_print(&mut dst, layer, false);
            let mismatch = import(&dst, &src, &clip).err().expect("layer mismatch");
            assert_eq!(mismatch.code, "layer_print");
            reject_placement(&mut dst, &local, "layer_print");
            history(&mut dst, Action::Undo, &before);
            let placed = dst.paste_geometry(&dst.status().revision, &[], &local, [0., 2., 0.]);
            assert!(placed.ok, "{placed:?}");
            set_print(&mut dst, layer, false);
            reject_placement(&mut dst, &local, "layer_print");
            // Even if both projects now agree, a captured clip is stale.
            set_print(&mut src, layer, false);
            assert!(import(&dst, &src, &clip).is_err());
            let same = src.paste_geometry(&src.status().revision, &[], &clip, [0., 2., 0.]);
            assert!(same.ok, "{same:?}");
        }
    }
}

#[test]
fn layer_print_insert_preserves_new_layer_and_protects_repeated_placements() {
    let mut src = source();
    set_print(&mut src, "Frame", false);
    let source_bytes = src.export_fm();
    let mut dst = target(&["Building", "Facade", "Frame"]);
    let before = dst.export_fm();
    let base = dst.status().revision;
    let clip = dst
        .prepare_model_insert(&base, &src, &src.status().revision, "Panels".into())
        .unwrap();
    let reply = dst.paste_geometry(&base, &[], &clip, [0., 3., 0.]);
    assert!(reply.ok, "{reply:?}");
    let saved = dst.export_fm();
    let opened = Document::from_fm(&saved).unwrap();
    assert_eq!(opened.export_fm(), saved);
    let file: Value = serde_json::from_slice(&saved).unwrap();
    assert_eq!(file["scene"]["layers"][1]["printable"], false);
    let pair = &file["scene"]["groups"][1]["children"];
    assert_eq!(pair[0]["proto"], pair[1]["proto"]);
    assert_eq!(pair[1]["material"]["mat"], "Bronze");
    history(&mut dst, Action::Undo, &before);
    history(&mut dst, Action::Redo, &saved);
    set_print(&mut dst, "Frame", true);
    reject_placement(&mut dst, &clip, "layer_print");
    assert!(dst
        .prepare_model_insert(
            &dst.status().revision,
            &src,
            &src.status().revision,
            "Panels".into()
        )
        .is_err());
    history(&mut dst, Action::Undo, &saved);
    let repeat = dst.paste_geometry(&dst.status().revision, &[], &clip, [0., 6., 0.]);
    assert!(repeat.ok, "{repeat:?}");
    assert_eq!(src.export_fm(), source_bytes);
}

#[test]
fn layer_print_wrapper_only_uses_destination_default_for_fully_tagged_geometry() {
    let mut src = with_layer(None);
    apply(
        &mut src,
        json!([
            {"op":"activate_layer","name":"Frame"},
            {"op":"rectangle","as":"p","size":[2.,1.]},
            {"op":"edit_topology","target":{"ref":"p"},"edit":{"kind":"set_attributes",
                "attributes":{"faces":[{"face":0,"layer":"Frame"}],
                    "edges":[{"edge":0,"layer":"Frame"},{"edge":1,"layer":"Frame"},
                        {"edge":2,"layer":"Frame"},{"edge":3,"layer":"Frame"}]}}}
        ]),
    );
    let mut dst = with_layer(None);
    set_print(&mut dst, "Layer 0", false);
    let clip = dst
        .prepare_model_insert(
            &dst.status().revision,
            &src,
            &src.status().revision,
            "Panel".into(),
        )
        .unwrap();
    let saved = dst.export_fm();
    set_print(&mut dst, "Layer 0", true);
    reject_placement(&mut dst, &clip, "layer_print");
    history(&mut dst, Action::Undo, &saved);
    let paste = dst.paste_geometry(&dst.status().revision, &[], &clip, [0.; 3]);
    assert!(paste.ok, "{paste:?}");
}

// Keep identical layer rows while changing just the inherited bed/head size.
fn brick_standard(doc: &mut Document, layer: &str, head: f64) {
    brick_project(doc, json!({"name":layer,"hatch":"brick"}), head);
}

fn brick_project(doc: &mut Document, row: Value, head: f64) {
    let mut req = Request::new(Action::Apply);
    req.base = Some(doc.status().revision);
    req.steps.push(Step::ImportLayerTemplate {
        text: json!({
            "ingetrazo_layers":1,"layers":[row],
            "bricks":{"brick":[235.125,115.0,68.0,8.0,head]}
        })
        .to_string(),
    });
    let reply = doc.execute_gesture(req);
    assert!(reply.ok && reply.events.len() == 1, "{reply:?}");
    assert!(reply.events[0].changes.patterns_changed);
}

#[test]
fn layer_bricks_transfer_validates_bound_geometry_and_default_layer_at_each_paste() {
    for component in [false, true] {
        for layer in ["Frame", "Layer 0"] {
            let mut src = with_layer(None);
            brick_standard(&mut src, layer, 11.);
            // Frame owns the placement. Its untagged edges and face still use Layer 0.
            let clip = capture(&mut src, component);
            let mut dst = with_layer(None);
            brick_standard(&mut dst, layer, 11.);
            let local = import(&dst, &src, &clip).unwrap();
            let before = dst.export_fm();
            brick_standard(&mut dst, layer, 12.);
            let mismatch = import(&dst, &src, &clip).err().expect("head joint changed");
            assert_eq!(mismatch.code, "layer_bricks");
            reject_placement(&mut dst, &local, "layer_bricks");
            history(&mut dst, Action::Undo, &before);
            let first = dst.paste_geometry(&dst.status().revision, &[], &local, [0., 2., 0.]);
            assert!(first.ok, "{first:?}");
            brick_standard(&mut dst, layer, 12.);
            reject_placement(&mut dst, &local, "layer_bricks");
            // The original clip is stale for export, but same-project paste follows live layers.
            brick_standard(&mut src, layer, 12.);
            let stale = import(&dst, &src, &clip).err().expect("stale source");
            assert_eq!(stale.code, "layer_bricks");
            let paste = src.paste_geometry(&src.status().revision, &[], &clip, [0., 2., 0.]);
            assert!(paste.ok, "{paste:?}");
        }
    }
}

#[test]
fn layer_bricks_model_insert_resolves_existing_and_pending_layers_before_placement() {
    for (layer, pending) in [("Frame", false), ("Frame", true), ("Layer 0", false)] {
        let mut src = with_layer(None);
        brick_standard(&mut src, layer, 11.);
        capture(&mut src, false);
        let source = src.export_fm();
        let mut dst = if pending {
            Document::default()
        } else {
            with_layer(None)
        };
        // When Frame is pending, only the target project's size is available.
        let entry = if pending {
            json!({"name":"Layer 0"})
        } else {
            json!({"name":layer,"hatch":"brick"})
        };
        brick_project(&mut dst, entry.clone(), 12.);
        let before = (dst.status(), dst.export_fm());
        let bind = |dst: &Document| {
            dst.prepare_model_insert(
                &dst.status().revision,
                &src,
                &src.status().revision,
                "Panel".into(),
            )
        };
        let mismatch = bind(&dst).err().expect("source size cannot be preserved");
        assert_eq!(mismatch.code, "layer_bricks");
        assert_eq!((dst.status(), dst.export_fm()), before);
        brick_project(&mut dst, entry, 11.);
        let clip = bind(&dst).unwrap();
        let first = dst.paste_geometry(&dst.status().revision, &[], &clip, [0., 2., 0.]);
        assert!(first.ok, "{first:?}");
        let saved = dst.export_fm();
        assert_eq!(Document::from_fm(&saved).unwrap().export_fm(), saved);
        brick_standard(&mut dst, layer, 12.);
        reject_placement(&mut dst, &clip, "layer_bricks");
        history(&mut dst, Action::Undo, &saved);
        let repeat = dst.paste_geometry(&dst.status().revision, &[], &clip, [0., 6., 0.]);
        assert!(repeat.ok, "{repeat:?}");
        assert_eq!(src.export_fm(), source);
    }
}

#[test]
fn layer_bricks_copy_compares_effective_sizes_only_within_the_same_piece_kind() {
    let explicit = || {
        let mut doc = with_layer(None);
        apply(
            &mut doc,
            json!([{"op":"set_layer_hatch","name":"Frame","hatch":{
                "pattern":"brick_header","brick_mm":[235.125,115.0,68.0,8.0,11.0]
            }}]),
        );
        doc
    };
    for fixed_source in [false, true] {
        let mut inherited = with_layer(None);
        brick_standard(&mut inherited, "Frame", 11.);
        let (mut src, mut dst) = if fixed_source {
            (explicit(), inherited)
        } else {
            (inherited, explicit())
        };
        let clip = capture(&mut src, false);
        let local = import(&dst, &src, &clip).unwrap();
        let paste = dst.paste_geometry(&dst.status().revision, &[], &local, [0., 2., 0.]);
        assert!(paste.ok, "{paste:?}");
        if fixed_source {
            brick_standard(&mut dst, "Frame", 12.);
        } else {
            apply(
                &mut dst,
                json!([{"op":"set_layer_hatch","name":"Frame","hatch":{
                    "pattern":"brick_header","brick_mm":[235.125,115.0,68.0,8.0,12.0]
                }}]),
            );
        }
        let mismatch = import(&dst, &src, &clip)
            .err()
            .expect("effective sizes differ");
        assert_eq!(mismatch.code, "layer_bricks");
        reject_placement(&mut dst, &local, "layer_bricks");
        // Ordinary paste keeps the destination's different pattern and resources.
        apply(
            &mut dst,
            json!([{"op":"set_layer_hatch","name":"Frame","hatch":{"pattern":"block"}}]),
        );
        let local = import(&dst, &src, &clip).unwrap();
        let paste = dst.paste_geometry(&dst.status().revision, &[], &local, [0., 4., 0.]);
        assert!(paste.ok, "{paste:?}");
    }
}

#[test]
fn layer_bricks_fully_tagged_copy_ignores_unreferenced_default_project_sizes() {
    let mut src = with_layer(None);
    brick_standard(&mut src, "Layer 0", 11.);
    apply(
        &mut src,
        json!([
            {"op":"activate_layer","name":"Frame"},
            {"op":"rectangle","as":"p","size":[2.,1.]},
            {"op":"edit_topology","target":{"ref":"p"},"edit":{"kind":"set_attributes",
                "attributes":{"faces":[{"face":0,"layer":"Frame"}],
                    "edges":[{"edge":0,"layer":"Frame"},{"edge":1,"layer":"Frame"},
                        {"edge":2,"layer":"Frame"},{"edge":3,"layer":"Frame"}]}}}
        ]),
    );
    let file: Value = serde_json::from_slice(&src.export_fm()).unwrap();
    let id = file["scene"]["groups"][0]["uid"].as_str().unwrap();
    let clip = src
        .capture_geometry(&src.status().revision, &[], vec![(id.into(), vec![])])
        .unwrap();
    let mut dst = with_layer(None);
    brick_standard(&mut dst, "Layer 0", 12.);
    let local = import(&dst, &src, &clip).unwrap();
    brick_standard(&mut dst, "Layer 0", 13.);
    let paste = dst.paste_geometry(&dst.status().revision, &[], &local, [0., 4., 0.]);
    assert!(paste.ok, "{paste:?}");
}

#[test]
fn layer_bricks_insert_rechecks_destination_wrapper_even_when_source_uses_another_kind() {
    let mut src = Document::default();
    apply(
        &mut src,
        json!([
            {"op":"set_layer_hatch","name":"Layer 0","hatch":{"pattern":"block"}},
            {"op":"rectangle","size":[2.,1.]}
        ]),
    );
    let source = src.export_fm();
    // The wrapper owns a destination brick binding even when its layer name
    // collides with the source rectangle's unrelated block binding.
    for layer in ["Frame", "Layer 0"] {
        let mut dst = with_layer(None);
        brick_standard(&mut dst, layer, 11.);
        if layer == "Frame" {
            apply(&mut dst, json!([{"op":"activate_layer","name":"Frame"}]));
        }
        let clip = dst
            .prepare_model_insert(
                &dst.status().revision,
                &src,
                &src.status().revision,
                "Panel".into(),
            )
            .unwrap();
        let first = dst.paste_geometry(&dst.status().revision, &[], &clip, [0., 2., 0.]);
        assert!(first.ok, "{first:?}");
        let saved = dst.export_fm();
        let file: Value = serde_json::from_slice(&saved).unwrap();
        let wrapper = &file["scene"]["groups"][0];
        assert_eq!(wrapper["children"].as_array().unwrap().len(), 1);
        assert_eq!(wrapper["layer"].as_str().unwrap_or("Layer 0"), layer);
        brick_standard(&mut dst, layer, 12.);
        reject_placement(&mut dst, &clip, "layer_bricks");
        history(&mut dst, Action::Undo, &saved);
        let repeat = dst.paste_geometry(&dst.status().revision, &[], &clip, [0., 6., 0.]);
        assert!(repeat.ok, "{repeat:?}");
        assert_eq!(src.export_fm(), source);
    }
}

fn face_opacity(doc: &mut Document, opacity: f64) {
    apply(
        doc,
        json!([{"op":"set_layer_face_opacity","name":"Frame","opacity":opacity}]),
    );
}

fn bind_panels(dst: &Document, src: &Document) -> Result<GeometryClip, formo_api::Failure> {
    dst.prepare_model_insert(
        &dst.status().revision,
        src,
        &src.status().revision,
        "Panels".into(),
    )
}

#[test]
fn model_insert_checks_named_line_colors_on_bind_and_each_placement() {
    let mut src = source();
    let line = json!({"op":"set_layer_linetype","name":"Frame","linetype":"dashed"});
    let color = |name: &str, rgb: [f64; 3]| {
        json!({"op":"set_line_type_color","name":name,"rgb":rgb})
    };
    let red = [1., 0., 0.];
    let blue = [0., 0., 1.];
    apply(&mut src, json!([line, color("Frame", red)]));
    let mut dst = target(&["Building", "Facade", "Frame"]);
    // A missing named layer still resolves the target project's dashed pen.
    assert_eq!(bind_panels(&dst, &src).err().unwrap().code, "layer");
    apply(&mut dst, json!([
        {"op":"define_layer","name":"Sample"},
        {"op":"set_layer_linetype","name":"Sample","linetype":"dashed"},
        color("Sample", red)
    ]));
    let clip = bind_panels(&dst, &src).unwrap();
    let first = dst.paste_geometry(&dst.status().revision, &[], &clip, [0., 2., 0.]);
    assert!(first.ok, "{first:?}");
    let bound = bind_panels(&dst, &src).unwrap();
    apply(&mut dst, json!([color("Sample", blue)]));
    let before = (dst.status(), dst.export_fm());
    assert_eq!(bind_panels(&dst, &src).err().unwrap().code, "layer");
    for old in [&clip, &bound] {
        let r = dst.paste_geometry(&dst.status().revision, &[], old, [0., 4., 0.]);
        assert!(!r.ok && r.events.is_empty());
        assert_eq!(r.error.unwrap().code, "conflict");
        assert_eq!((dst.status(), dst.export_fm()), before);
    }
}

#[test]
fn layer_face_opacity_insert_keeps_shared_definition_and_full_new_layer_style() {
    let mut src = source();
    apply(
        &mut src,
        json!([
            {"op":"set_layer_face_opacity","name":"Frame","opacity":0.375},
            {"op":"set_layer_color","name":"Frame","rgba":[35,105,210,51]},
            {"op":"set_layer_linetype","name":"Frame","linetype":"dashed"},
            {"op":"set_layer_hatch","name":"Frame","hatch":{"pattern":"grid","angle":30.}}
        ]),
    );
    let original = src.export_fm();
    let input: Value = serde_json::from_slice(&original).unwrap();
    let mut dst = target(&["Building", "Facade", "Frame"]);
    let before = dst.export_fm();
    let clip = bind_panels(&dst, &src).unwrap();
    assert_eq!(dst.export_fm(), before);
    let r = dst.paste_geometry(&dst.status().revision, &[], &clip, [0., 3., 0.]);
    assert!(r.ok && r.events.len() == 1, "{r:?}");
    let c = &r.events[0].changes;
    assert_eq!(c.layers_added, ["Frame"]);
    assert_eq!(c.materials_added, ["Bronze"]);
    assert!(!c.layer_face_opacity_changed);
    let saved = dst.export_fm();
    let reopened = Document::from_fm(&saved).unwrap();
    assert_eq!(reopened.export_fm(), saved);
    let file: Value = serde_json::from_slice(&saved).unwrap();
    let scene = &file["scene"];
    let layer = &scene["layers"][1];
    assert_eq!(layer, &input["scene"]["layers"][1]);
    assert_eq!(layer["opacity"], 0.375);
    assert_eq!(layer["color"][3], 0.2);
    assert_eq!(layer["folder"], "Frame");
    assert_eq!(layer["linetype"], "dashed");
    assert_eq!(layer["hatch"], "grid");
    let pair = &scene["groups"][1]["children"];
    assert_eq!(pair[0]["layer"], "Frame");
    assert_eq!(pair[1]["layer"], "Frame");
    assert_eq!(pair[0]["proto"], pair[1]["proto"]);
    let index = pair[0]["proto"].as_u64().unwrap() as usize;
    assert_eq!(scene["protos"][index], input["scene"]["protos"][0]);
    assert_eq!(pair[1]["material"], input["scene"]["groups"][1]["material"]);
    history(&mut dst, Action::Undo, &before);
    history(&mut dst, Action::Redo, &saved);
    face_opacity(&mut dst, 0.625);
    reject_placement(&mut dst, &clip, "conflict");
    let changed = (dst.status(), dst.export_fm());
    let mismatch = bind_panels(&dst, &src)
        .err()
        .expect("layer opacity mismatch");
    assert_eq!(mismatch.code, "layer");
    assert_eq!((dst.status(), dst.export_fm()), changed);
    history(&mut dst, Action::Undo, &saved);
    let repeat = dst.paste_geometry(&dst.status().revision, &[], &clip, [0., 6., 0.]);
    assert!(repeat.ok, "{repeat:?}");
    assert_eq!(src.export_fm(), original);
}

#[test]
fn layer_face_opacity_existing_insert_rechecks_matching_layer_before_placement() {
    let mut src = with_layer(None);
    let mut dst = with_layer(None);
    face_opacity(&mut src, 0.375);
    face_opacity(&mut dst, 0.375);
    capture(&mut src, false);
    // No layer or material needs importing. The existing layer still carries
    // the source's appearance and must match when placement is confirmed.
    let clip = bind_panels(&dst, &src).unwrap();
    let before = dst.export_fm();
    face_opacity(&mut dst, 0.75);
    reject_placement(&mut dst, &clip, "conflict");
    history(&mut dst, Action::Undo, &before);
    let first = dst.paste_geometry(&dst.status().revision, &[], &clip, [0., 3., 0.]);
    assert!(first.ok, "{first:?}");
    assert!(first.events[0].changes.layers_added.is_empty());
    let saved = dst.export_fm();
    face_opacity(&mut dst, 0.625);
    reject_placement(&mut dst, &clip, "conflict");
    history(&mut dst, Action::Undo, &saved);
    let repeat = dst.paste_geometry(&dst.status().revision, &[], &clip, [0., 6., 0.]);
    assert!(repeat.ok, "{repeat:?}");
}

#[test]
fn layer_face_opacity_plain_copy_keeps_the_receiving_layer_style() {
    for component in [false, true] {
        let mut src = with_layer(None);
        apply(
            &mut src,
            json!([
                {"op":"set_layer_color","name":"Frame","rgba":[255,45,77,204]},
                {"op":"set_layer_face_opacity","name":"Frame","opacity":0.25}
            ]),
        );
        let clip = capture(&mut src, component);
        let original = src.export_fm();
        let mut dst = with_layer(None);
        apply(
            &mut dst,
            json!([
                {"op":"set_layer_color","name":"Frame","rgba":[15,92,75,102]},
                {"op":"set_layer_face_opacity","name":"Frame","opacity":0.75}
            ]),
        );
        let local = import(&dst, &src, &clip).unwrap();
        // Unlike model insertion, ordinary copies follow the current target style.
        face_opacity(&mut dst, 0.5);
        let before = dst.export_fm();
        let old: Value = serde_json::from_slice(&before).unwrap();
        let r = dst.paste_geometry(&dst.status().revision, &[], &local, [0., 2., 0.]);
        assert!(r.ok && r.events.len() == 1, "{r:?}");
        let c = &r.events[0].changes;
        assert!(c.layers_added.is_empty() && c.layers_updated.is_empty());
        assert!(!c.layer_face_opacity_changed);
        let saved = dst.export_fm();
        let after: Value = serde_json::from_slice(&saved).unwrap();
        assert_eq!(after["scene"]["layers"], old["scene"]["layers"]);
        assert_eq!(after["scene"]["layers"][1]["opacity"], 0.5);
        assert_eq!(after["scene"]["groups"][0]["layer"], "Frame");
        assert_eq!(Document::from_fm(&saved).unwrap().export_fm(), saved);
        history(&mut dst, Action::Undo, &before);
        history(&mut dst, Action::Redo, &saved);
        assert_eq!(src.export_fm(), original);
    }
}

#[test]
fn layer_face_opacity_insert_untagged_geometry_keeps_destination_default() {
    let mut src = Document::default();
    apply(
        &mut src,
        json!([
            {"op":"set_layer_face_opacity","name":"Layer 0","opacity":0.3},
            {"op":"rectangle","size":[2.,1.]}
        ]),
    );
    let original = src.export_fm();
    let src = Document::from_fm(&original).unwrap();
    let mut dst = Document::default();
    let before = dst.export_fm();
    let check = |doc: &Document, opacity: f64| {
        let drawing = doc.drawing(&mut Default::default()).unwrap();
        assert_eq!(drawing.layers.len(), 1);
        assert_eq!(drawing.layers[0].name, "Layer 0");
        assert_eq!(drawing.layers[0].opacity, opacity);
    };
    check(&src, 0.3);
    check(&dst, 1.);
    let clip = bind_panels(&dst, &src).unwrap();
    let r = dst.paste_geometry(&dst.status().revision, &[], &clip, [0., 3., 0.]);
    assert!(r.ok && r.events.len() == 1, "{r:?}");
    let c = &r.events[0].changes;
    assert!(c.layers_added.is_empty() && c.layers_updated.is_empty());
    check(&dst, 1.);
    let saved = dst.export_fm();
    let file: Value = serde_json::from_slice(&saved).unwrap();
    let wrapper = &file["scene"]["groups"][0];
    assert!(wrapper.get("layer").is_none());
    assert_eq!(wrapper["children"].as_array().unwrap().len(), 1);
    assert!(wrapper["children"][0].get("layer").is_none());
    let opened = Document::from_fm(&saved).unwrap();
    check(&opened, 1.);
    assert_eq!(opened.export_fm(), saved);
    history(&mut dst, Action::Undo, &before);
    history(&mut dst, Action::Redo, &saved);
    check(&src, 0.3);
    assert_eq!(src.export_fm(), original);
}

#[test]
fn layer_face_opacity_insert_rechecks_palette_but_plain_copy_follows_new_color() {
    let mut src = with_layer(None);
    let mut dst = with_layer(None);
    for doc in [&mut src, &mut dst] {
        apply(
            doc,
            json!([
                {"op":"set_layer_face_opacity","name":"Frame","opacity":0.625},
                {"op":"set_layer_color","name":"Frame","rgba":[30,60,90,204]}
            ]),
        );
    }
    let clip = capture(&mut src, false);
    let original = src.export_fm();
    let inserted = bind_panels(&dst, &src).unwrap();
    let copied = import(&dst, &src, &clip).unwrap();
    let matching = dst.export_fm();
    apply(
        &mut dst,
        json!([{"op":"set_layer_rgb","name":"Frame","rgb":[20,200,40]}]),
    );
    let recolored = dst.export_fm();
    reject_placement(&mut dst, &inserted, "conflict");
    let r = dst.paste_geometry(&dst.status().revision, &[], &copied, [0., 2., 0.]);
    assert!(r.ok, "{r:?}");
    let before: Value = serde_json::from_slice(&recolored).unwrap();
    let after: Value = serde_json::from_slice(&dst.export_fm()).unwrap();
    assert_eq!(after["scene"]["layers"], before["scene"]["layers"]);
    history(&mut dst, Action::Undo, &recolored);
    history(&mut dst, Action::Undo, &matching);
    let r = dst.paste_geometry(&dst.status().revision, &[], &inserted, [0., 3., 0.]);
    assert!(r.ok, "{r:?}");
    assert_eq!(src.export_fm(), original);
}
