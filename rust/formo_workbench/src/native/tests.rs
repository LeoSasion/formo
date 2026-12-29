// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;
use crate::api::{Event, ModelReply, ModelingApi, Update};
use formo_api::{Action, Step, Target};
use std::{sync::mpsc, time::Duration};

#[path = "tests/rotation.rs"]
mod rotation;
#[path = "tests/loose.rs"]
mod loose;

fn job(snapshot: &Snapshot, mut request: Request) -> Job {
    request.base = snapshot.revision.clone();
    Job::Command {
        session: snapshot.session.clone(),
        request,
    }
}

#[test]
fn layer_template_rechecks_closed_and_stale_exports_and_imports_before_writing() {
    let host = Projects::default();
    let old = host.run(Job::New).unwrap();
    let base = old.revision.as_deref().unwrap();
    let import = |chinese| Job::ImportLayerTemplate {
        session: old.session.clone(),
        base: base.to_owned(),
        text: serde_json::json!({"ingetrazo_layers":1,"layers":[{"name":"Art"}]}).to_string(),
        chinese,
    };
    let original = host.export_layer_template(&old.session, base).unwrap();
    let changed = host.run(import(true)).unwrap();
    assert_eq!(changed.layer_template_import, Some((1, 0)));
    let after = save(&host, &changed).unwrap();
    assert!(host.export_layer_template(&old.session, base).is_err());
    for session in [old.session.as_str(), "closed-session"] {
        assert!(host.with_current_layer_template(session, base, || panic!("stale export")).is_err());
    }
    assert!(host.run(import(true)).err().unwrap().starts_with("图层模板未导入"));
    assert!(host.run(import(false)).err().unwrap().starts_with("Layer template not imported"));
    assert_eq!(save(&host, &changed).unwrap(), after);
    let current = changed.revision.as_deref().unwrap();
    let mut published = false;
    host.with_current_layer_template(&old.session, current, || {
        published = true;
        Ok(())
    }).unwrap();
    assert!(published);
    let updated = host.export_layer_template(&old.session, current).unwrap();
    assert_ne!(original, updated);
    assert_eq!(save(&host, &changed).unwrap(), after);
}

fn save(projects: &Projects, snapshot: &Snapshot) -> Result<Vec<u8>, String> {
    projects.save(
        &snapshot.session,
        snapshot.revision.as_deref().unwrap(),
        None,
    )
}

#[test]
fn model_insert_preview_decodes_one_unmarked_image_without_writing() {
    let host = Projects::default();
    let target = host.run(Job::New).unwrap();
    let before = save(&host, &target).unwrap();
    let file = crate::api::PickedFile {
        name: "qt-insert-picture.igz".into(),
        bytes: include_bytes!("../../../formo_core/tests/fixtures/qt-insert-picture.igz").to_vec(),
        path: None,
    };
    let preview = host.file_insert_preview(
        &target.session, target.revision.as_deref().unwrap(), file, false,
    ).unwrap();
    assert!(preview.mesh.is_empty() && preview.live.is_none());
    assert_eq!(preview.figures.len(), 1);
    let figure = &preview.figures[0];
    assert_eq!(figure.base, [0.; 3]);
    assert_eq!(figure.size, [1.; 2]);
    assert_eq!(figure.tile.pixels, [128; 2]);
    assert_eq!(figure.tile.rgba.len(), 128 * 128 * 4);
    assert_eq!(save(&host, &target).unwrap(), before);
}

fn revise_pull(
    host: &Projects,
    snapshot: &Snapshot,
    path: &[String],
    distance: f64,
) -> Result<Snapshot, String> {
    host.run(Job::ReviseProfile {
        session: snapshot.session.clone(),
        base: snapshot.revision.clone().unwrap(),
        path: path.to_vec(),
        value: formo_core::model::ProfileValue::Pull(distance),
    })
}

fn id(snapshot: &Snapshot) -> String {
    snapshot.objects.as_ref().unwrap()[0].id.clone()
}

#[test]
fn native_scale_figure_defaults_never_change_open_files_or_history() {
    let projects = Projects::default();
    let blank = projects.run(Job::New).unwrap();
    let original = save(&projects,&blank).unwrap();
    let mut figure = projects.figure();
    assert!(!figure.enabled);
    figure.enabled = true;
    projects.set_figure(figure.clone());
    projects.set_new_document_units(Some(serde_json::from_value(serde_json::json!({
        "length":"mm","precision":1
    })).unwrap()));
    let new = projects.run(Job::New).unwrap();
    assert_eq!(new.history_state,0);
    assert!(!new.can_undo && !new.can_redo);
    assert_eq!(new.units.length.format(1.),"1000.0 mm");
    let saved = save(&projects,&new).unwrap();
    let model:serde_json::Value = serde_json::from_slice(&saved).unwrap();
    let group = &model["scene"]["groups"][0];
    assert_eq!(group["name"],"Engineer");
    assert_eq!(group["picture"]["face_me"], true);
    assert_eq!(group["picture"]["v"][2],1.70);
    assert!((group["xform"][12].as_f64().unwrap()+0.65).abs()<1e-6);
    assert!((group["xform"][13].as_f64().unwrap()+0.60).abs()<1e-6);
    assert_eq!(save(&projects,&blank).unwrap(),original);
    let existing = projects.run(Job::Open{name:"Blank.fm".into(),bytes:original.clone()}).unwrap();
    assert_eq!(save(&projects,&existing).unwrap(),original);
    figure.enabled = false;
    projects.set_figure(figure);
    let restored = projects.run(Job::Open{name:"Template.fm".into(),bytes:saved.clone()}).unwrap();
    assert_eq!(save(&projects,&restored).unwrap(),saved);
    assert!(projects.run(Job::New).unwrap().objects.unwrap().is_empty());
}

#[test]
fn native_document_units_defaults_are_initial_state_and_do_not_override_open_files() {
    let projects = Projects::default();
    let old = projects.run(Job::New).unwrap();
    let original = save(&projects, &old).unwrap();
    projects.set_new_document_units(Some(
        serde_json::from_value(serde_json::json!({"length":"mm","precision":1})).unwrap(),
    ));
    let new = projects.run(Job::New).unwrap();
    assert_eq!(new.history_state, 0);
    assert!(!new.can_undo && !new.can_redo);
    assert_eq!(new.units.length.format(1.), "1000.0 mm");
    let opened = projects
        .run(Job::Open {
            name: "metres.fm".into(),
            bytes: original.clone(),
        })
        .unwrap();
    assert_eq!(opened.units.length.format(1.), "1.00 m");
    assert_eq!(save(&projects, &old).unwrap(), original);
    projects.set_new_document_units(None);
    let restored = projects
        .run(Job::Open {
            name: "mm.fm".into(),
            bytes: save(&projects, &new).unwrap(),
        })
        .unwrap();
    assert_eq!(restored.units.length.format(1.), "1000.0 mm");
}

#[test]
fn undo_depth_is_shared_by_open_and_future_projects_without_sharing_history() {
    let projects = Projects::default();
    let edit = |snapshot: &Snapshot, x: usize| {
        let request = serde_json::from_value(serde_json::json!({
            "version":1,"action":"apply","unit":"m",
            "steps":[{"op":"add_guide","point":[x,0,0]}]
        }))
        .unwrap();
        projects.run(job(snapshot, request)).unwrap()
    };
    let make = |job| {
        let blank = projects.run(job).unwrap();
        let a = edit(&blank, 1);
        let b = edit(&a, 2);
        (a, b)
    };
    let (a, b) = make(Job::New);
    let (c, d) = make(Job::New);
    let bytes = save(&projects, &b).unwrap();
    projects.set_undo_steps(1).unwrap();
    assert_eq!(save(&projects, &b).unwrap(), bytes);
    let (e, f) = make(Job::Open {
        name: "copy.fm".into(),
        bytes,
    });
    let (g, h) = make(Job::New);
    for (start, end) in [(c, d), (e, f), (a, b), (g, h)] {
        let saved = save(&projects, &end).unwrap();
        let undo = projects.run(job(&end, Request::new(Action::Undo))).unwrap();
        assert!(!undo.can_undo && undo.can_redo);
        assert_eq!(undo.history_state, start.history_state);
        let redo = projects
            .run(job(&undo, Request::new(Action::Redo)))
            .unwrap();
        assert_eq!(redo.history_state, end.history_state);
        assert_eq!(save(&projects, &redo).unwrap(), saved);
    }
}

#[test]
fn blank_edit_rollback_history_save_close_reopen_and_continue() {
    let projects = Projects::default();
    let blank = projects.run(Job::New).unwrap();
    assert_eq!(blank.history_state, 0);
    assert!(!blank.can_undo && !blank.can_redo);
    assert!(blank.objects.as_ref().unwrap().is_empty());
    let recipe: Request =
        serde_json::from_str(include_str!("../../../../examples/model/courtyard.json")).unwrap();
    let floor = projects.run(job(&blank, recipe)).unwrap();
    assert_eq!(floor.selection, vec![id(&floor)]);
    assert_ne!(floor.history_state, 0);
    assert!(floor.can_undo && !floor.can_redo);
    assert_eq!(floor.mesh.as_ref().unwrap().edges.len(), 42);
    assert_eq!(
        floor.objects.as_ref().unwrap()[0].bounds,
        Some([[1., -2., 3.], [9., 4., 3.25]])
    );
    assert!(save(&projects, &blank).is_err());
    let expected = save(&projects, &floor).unwrap();
    let target = Target::Id { id: id(&floor) };
    let mut edit = Request::new(Action::Apply);
    edit.steps = vec![Step::Translate {
        target: target.clone(),
        delta: [0., 1., 0.],
    }];
    assert!(projects.run(job(&blank, edit.clone())).is_err());
    let mut invalid = edit.clone();
    invalid.steps.push(Step::AssignLayer {
        target,
        layer: "无此图层".into(),
    });
    assert!(projects.run(job(&floor, invalid)).is_err());
    assert_eq!(expected, save(&projects, &floor).unwrap());
    let undo = projects
        .run(job(&floor, Request::new(Action::Undo)))
        .unwrap();
    assert!(undo.objects.as_ref().unwrap().is_empty());
    assert_eq!(undo.history_state, blank.history_state);
    let redo = projects
        .run(job(&undo, Request::new(Action::Redo)))
        .unwrap();
    assert_eq!(redo.history_state, floor.history_state);
    assert_eq!(expected, save(&projects, &redo).unwrap());
    projects.close(&redo.session);
    assert!(projects.run(job(&redo, edit.clone())).is_err());
    let reopened = projects
        .run(Job::Open {
            name: "示例.fm".into(),
            bytes: expected,
        })
        .unwrap();
    assert_eq!(id(&reopened), id(&floor));
    assert_ne!(reopened.document_id, floor.document_id);
    assert!(!reopened.can_undo);
    let moved = projects.run(job(&reopened, edit)).unwrap();
    assert_eq!(
        moved.objects.as_ref().unwrap()[0].bounds,
        Some([[1., -1., 3.], [9., 5., 3.25]])
    );
    assert_eq!(id(&moved), id(&floor));
}

#[test]
fn tabs_have_separate_edits_and_a_rejected_open_installs_nothing() {
    let projects = Projects::default();
    let doc = projects.run(Job::New).unwrap();
    let recipe = serde_json::from_str(include_str!(
        "../../../../examples/model/place-assembly.json"
    ))
    .unwrap();
    let assembly = projects.run(job(&doc, recipe)).unwrap();
    assert_eq!(assembly.active_layer, "主体");
    let roots = assembly.objects.as_ref().unwrap();
    assert_eq!(roots.len(), 2);
    let groups = assembly.outliner_groups.as_ref().unwrap();
    assert_eq!(groups.len(), 7);
    assert_eq!(groups[3].parent.as_deref(), Some(groups[2].id.as_str()));
    let mesh = assembly.mesh.as_ref().unwrap();
    assert_eq!(mesh.triangles.len(), 48);
    assert_eq!(mesh.edges.len(), 48);
    assert!(
        mesh.triangles[12..]
            .iter()
            .all(|t| t.object.as_deref() == Some(roots[1].id.as_str()))
    );
    let b = projects.run(Job::New).unwrap();
    assert_ne!(doc.session, b.session);
    assert!(
        projects
            .run(Job::Open {
                name: "bad.fm".into(),
                bytes: vec![0, 1]
            })
            .is_err()
    );
    assert_eq!(projects.lock().unwrap().len(), 2);
    let a = projects
        .run(Job::Refresh(assembly.session.clone()))
        .unwrap();
    assert_eq!(a.history_state, assembly.history_state);
    assert_eq!(a.objects.as_ref().unwrap().len(), 2);
    assert!(!projects.run(Job::Refresh(b.session)).unwrap().can_undo);
}

#[test]
fn native_completion_uses_the_workbench_sequence_and_source() {
    let mut api = ModelingApi::default();
    let projects = Projects::default();
    let (tx, rx) = mpsc::channel();
    let ui = eframe::egui::Context::default();
    api.native_snapshot(
        projects.clone(),
        Job::New,
        None,
        crate::app::PRIMARY_PANE,
        Update::Replaced,
        tx.clone(),
        ui.clone(),
    );
    let Event::Snapshot(seq, Ok(ModelReply::Full(blank)), Update::Replaced) =
        rx.recv_timeout(Duration::from_secs(5)).unwrap()
    else {
        panic!("missing native project")
    };
    assert!(api.accepts(seq));
    api.applied(blank.revision.clone(), blank.document_id.clone());
    assert!(!api.accepts(seq));
    let recipe: Request =
        serde_json::from_str(include_str!("../../../../examples/model/courtyard.json")).unwrap();
    api.native_snapshot(
        projects.clone(),
        job(&blank, recipe),
        None,
        crate::app::PRIMARY_PANE,
        Update::OutlinerHistory,
        tx,
        ui,
    );
    let Event::Snapshot(seq, Ok(ModelReply::Full(snapshot)), _) =
        rx.recv_timeout(Duration::from_secs(5)).unwrap()
    else {
        panic!("missing native result")
    };
    assert!(api.accepts(seq));
    assert_eq!(id(&snapshot), snapshot.selected.unwrap());
    let mut lock = projects.lock().unwrap();
    let doc = &mut lock.get_mut(&snapshot.session).unwrap().document;
    let reply = doc.execute_json(
        Access::OWNER,
        &serde_json::to_vec(&serde_json::json!({
            "version":1,"action":"query","steps":[{"op":"changes_since","since":blank.revision}]
        }))
        .unwrap(),
    );
    assert!(reply.ok, "{:?}", reply.error);
    let formo_api::Outcome::Changes { items, .. } = &reply.results[0] else {
        panic!("missing journal")
    };
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].source.entry, EventEntry::Workbench);
}

fn ui_command(
    host: &Projects,
    snapshot: &Snapshot,
    payload: serde_json::Value,
) -> Result<Snapshot, String> {
    let request = command(&payload, snapshot.objects.as_deref().unwrap())?;
    host.run(job(snapshot, request))
}

fn layer_transfer(snapshot: &Snapshot, name: &str, into: &str, redo: bool) -> Job {
    Job::ConfirmedLayerRemoval {
        session: snapshot.session.clone(),
        document: snapshot.document_id.clone().unwrap(),
        base: snapshot.revision.clone().unwrap(),
        name: name.into(),
        into: into.into(),
        redo,
        chinese: false,
    }
}

#[test]
fn layer_merge_review_rejects_unbound_writes_and_rechecks_the_redo_pair() {
    use serde_json::json;
    let host = Projects::default();
    let blank = host.run(Job::New).unwrap();
    let src = ui_command(&host, &blank, json!({"op":"layer_add","name":"Roof"})).unwrap();
    let pair = ui_command(&host, &src, json!({"op":"layer_add","name":"Grid"})).unwrap();
    let prior = save(&host, &pair).unwrap();
    let payload = json!({"op":"remove_layer","name":"Roof","into":"Grid"});
    assert!(command(&payload, &[]).is_err());
    let mut direct = Request::new(Action::Apply);
    direct.base = pair.revision.clone();
    direct.steps.push(serde_json::from_value(payload).unwrap());
    let guest = |req: Request| {
        for command in [None, Some("example.layers")] {
            let result = host.execute(&pair.session, req.clone(), command, &RequestControl::default(),
                || Ok((Access { remove: true, ..Access::OWNER }, ())));
            assert!(result.is_err());
        }
    };
    guest(direct.clone());
    assert!(host.run(job(&pair, direct)).is_err());
    assert!(host.run(layer_transfer(&src, "Roof", "Grid", false)).is_err());
    let mut wrong = layer_transfer(&pair, "Roof", "Grid", false);
    if let Job::ConfirmedLayerRemoval { document, .. } = &mut wrong {
        *document = host.run(Job::New).unwrap().session;
    }
    assert!(host.run(wrong).is_err());
    assert!(host.run(layer_transfer(&pair, "Roof", "Grid", true)).is_err());
    assert_eq!(save(&host, &pair).unwrap(), prior);
    let after = host.run(layer_transfer(&pair, "Roof", "Grid", false)).unwrap();
    assert_eq!(after.layers.len(), pair.layers.len() - 1);
    assert!(after.pending_layer_removal.is_none());
    let merged = save(&host, &after).unwrap();
    let undo = host.run(job(&after, Request::new(Action::Undo))).unwrap();
    assert_eq!(save(&host, &undo).unwrap(), prior);
    assert_eq!(undo.pending_layer_removal, Some(("Roof".into(), "Grid".into())));
    let mut redo = Request::new(Action::Redo);
    redo.base = undo.revision.clone();
    guest(redo.clone());
    assert!(host.run(job(&undo, redo)).is_err());
    assert!(host.run(layer_transfer(&undo, "Roof", formo_api::DEFAULT_LAYER, true)).is_err());
    assert!(host.run(layer_transfer(&undo, "Grid", "Roof", true)).is_err());
    assert!(host.run(layer_transfer(&pair, "Roof", "Grid", true)).is_err());
    assert_eq!(save(&host, &undo).unwrap(), prior);
    let again = host.run(layer_transfer(&undo, "Roof", "Grid", true)).unwrap();
    assert_eq!(save(&host, &again).unwrap(), merged);
    assert!(again.pending_layer_removal.is_none());
    assert!(!again.can_redo);
}

#[test]
fn layer_merge_review_expires_when_entering_a_group_without_a_revision_change() {
    use serde_json::json;
    let host = Projects::default();
    let blank = host.run(Job::New).unwrap();
    let layer = ui_command(&host, &blank, json!({"op":"layer_add","name":"Roof"})).unwrap();
    let sheet = ui_command(&host, &layer, json!({
        "op":"rectangle","start":[0,0,0],"end":[2,3,0],"normal":[0,0,1]
    })).unwrap();
    let group = ui_command(&host, &sheet, json!({
        "op":"make_group","ids":[id(&sheet)],"name":"Assembly"
    })).unwrap();
    let request = layer_transfer(&group, "Roof", formo_api::DEFAULT_LAYER, false);
    let prior = save(&host, &group).unwrap();
    let scoped = host.run(Job::ChangeScope {
        session: group.session.clone(),
        base: group.revision.clone().unwrap(),
        from: vec![],
        to: vec![id(&group)],
    }).unwrap();
    assert_eq!(scoped.revision, group.revision);
    assert!(host.run(request).is_err());
    assert_eq!(save(&host, &scoped).unwrap(), prior);
}

#[test]
fn layer_folder_delete_needs_review_and_is_bound_to_the_observed_document() {
    use serde_json::json;
    let host = Projects::default();
    let blank = host.run(Job::New).unwrap();
    let folder = ui_command(&host, &blank, json!({
        "op":"edit_layer_folder","edit":{"kind":"create","name":"Structure"}
    })).unwrap();
    let layer = ui_command(&host, &folder, json!({
        "op":"layer_add","name":"Structure","folder":"Structure"
    })).unwrap();
    assert_eq!(layer.layers.last().unwrap().folder.as_deref(), Some("Structure"));
    let original = save(&host, &layer).unwrap();
    let raw = json!({"op":"edit_layer_folder","edit":{"kind":"remove","name":"Structure"}});
    assert!(command(&raw, &[]).is_err());
    let mut request = Request::new(Action::Apply);
    request.steps.push(serde_json::from_value(raw).unwrap());
    assert!(host.run(job(&layer, request)).is_err());
    let stale = Job::ConfirmedLayerFolder {
        session: folder.session.clone(),
        base: folder.revision.unwrap(),
        name: "Structure".to_owned(),
    };
    assert!(host.run(stale).is_err());
    assert_eq!(save(&host, &layer).unwrap(), original);
}

#[test]
fn rectangles_extrude_in_both_directions_on_each_principal_plane() {
    use serde_json::json;
    for i in 0..3 {
        for sign in [-1., 1.] {
            for height in [-0.25, 0.25] {
                let host = Projects::default();
                let blank = host.run(Job::New).unwrap();
                let mut normal = [0.; 3];
                normal[i] = sign;
                let mut end = [2., 3., 4.];
                end[i] = 6.;
                let profile = ui_command(
                    &host,
                    &blank,
                    json!({"op":"rectangle","start":[6.,6.,6.],"end":end,"normal":normal}),
                )
                .unwrap();
                let object = &profile.objects.as_ref().unwrap()[0];
                assert!(object.can_extrude());
                assert_eq!(object.profile_axis, Some(normal));
                let wall = ui_command(
                    &host,
                    &profile,
                    json!({"op":"push_pull","id":object.id,"height":height,"keep_base":false}),
                )
                .unwrap();
                assert_eq!(id(&wall), id(&profile));
                let object = &wall.objects.as_ref().unwrap()[0];
                assert!(!object.can_extrude());
                let mut lo = end.map(|x| x as f32);
                let mut hi = [6.; 3];
                let d = (sign * height) as f32;
                lo[i] += d.min(0.);
                hi[i] += d.max(0.);
                assert_eq!(object.bounds, Some([lo, hi]));
                let bytes = save(&host, &wall).unwrap();
                let opened = host
                    .run(Job::Open {
                        name: "轴向.fm".into(),
                        bytes: bytes.clone(),
                    })
                    .unwrap();
                assert_eq!(opened.objects.unwrap()[0].bounds, Some([lo, hi]));
                let undo = ui_command(&host, &wall, json!({"op":"undo"})).unwrap();
                assert_eq!(profile.history_state, undo.history_state);
                assert!(undo.objects.as_ref().unwrap()[0].can_extrude());
                let kept = ui_command(
                    &host,
                    &undo,
                    json!({"op":"push_pull","id":object.id,"height":height,"keep_base":true}),
                )
                .unwrap();
                assert!(save(&host, &wall).is_err());
                assert_eq!(kept.objects.as_ref().unwrap()[0].bounds, Some([lo, hi]));
                assert_eq!(save(&host, &kept).unwrap(), bytes);
            }
        }
    }
}

#[test]
fn pull_a_box_by_its_visible_faces_then_reopen_and_continue() {
    use serde_json::json;
    let host = Projects::default();
    let blank = host.run(Job::New).unwrap();
    let sheet = ui_command(
        &host,
        &blank,
        json!({"op":"rectangle","start":[0.,0.,0.],"end":[4.,3.,0.],"normal":[0.,0.,1.]}),
    )
    .unwrap();
    let uid = id(&sheet);
    let block = ui_command(
        &host,
        &sheet,
        json!({"op":"push_pull","id":uid,"height":2.}),
    )
    .unwrap();
    let pull = |s: &Snapshot, axis: usize, coordinate: f32, height: f64| {
        let doc = Document::from_fm(&save(&host, s).unwrap()).unwrap();
        let drawing = doc.drawing(&mut Default::default()).unwrap();
        let mesh = &drawing.definitions[0];
        let controls = mesh.edit_controls();
        assert_eq!(controls.pulls.len(), 6);
        let face = controls
            .pulls
            .into_iter()
            .find(|&i| {
                mesh.face_loops(i)
                    .flatten()
                    .all(|&v| mesh.points()[v][axis] == f64::from(coordinate))
            })
            .unwrap();
        let probe = host
            .pull_probe(&s.session, s.revision.as_deref().unwrap(), &uid, face)
            .unwrap();
        assert_eq!(probe.normal[axis], if coordinate == 0. { -1. } else { 1. });
        assert!(probe.stop.is_none() && probe.levels.is_empty());
        json!({"op":"push_pull","id":uid,"height":height,"region":face,"keep_base":false})
    };
    let initial = save(&host, &block).unwrap();
    let top = pull(&block, 2, 2., 0.5);
    let taller = ui_command(&host, &block, top.clone()).unwrap();
    assert_eq!(
        taller.objects.as_ref().unwrap()[0].bounds,
        Some([[0.; 3], [4., 3., 2.5]])
    );
    assert!(ui_command(&host, &block, top).is_err());
    let raised = save(&host, &taller).unwrap();
    let undo = ui_command(&host, &taller, json!({"op":"undo"})).unwrap();
    assert_eq!(save(&host, &undo).unwrap(), initial);
    let redo = ui_command(&host, &undo, json!({"op":"redo"})).unwrap();
    assert_eq!(save(&host, &redo).unwrap(), raised);
    host.close(&redo.session);
    let loaded = host
        .run(Job::Open {
            name: "box.fm".into(),
            bytes: raised.clone(),
        })
        .unwrap();
    for distance in [-3., -4.] {
        let collapse = pull(&loaded, 1, 0., distance);
        assert!(ui_command(&host, &loaded, collapse).is_err());
        assert_eq!(save(&host, &loaded).unwrap(), raised);
    }
    let side = ui_command(&host, &loaded, pull(&loaded, 1, 0., -0.25)).unwrap();
    let wider = ui_command(&host, &side, pull(&side, 0, 4., 1.)).unwrap();
    assert_eq!(id(&wider), uid);
    assert_eq!(
        wider.objects.as_ref().unwrap()[0].bounds,
        Some([[0., 0.25, 0.], [5., 3., 2.5]])
    );
    let scene = wider.mesh.as_ref().unwrap();
    assert_eq!((scene.edges.len(), scene.triangles.len()), (12, 12));
    let deeper = ui_command(&host, &wider, pull(&wider, 2, 0., 0.1)).unwrap();
    assert_eq!(
        deeper.objects.as_ref().unwrap()[0].bounds,
        Some([[0., 0.25, -0.1], [5., 3., 2.5]])
    );
}

#[test]
fn native_layer_face_opacity_does_not_rewrite_palette_and_rechecks_stale_or_locked_batches() {
    use serde_json::json;
    let host = Projects::default();
    let blank = host.run(Job::New).unwrap();
    let added = ui_command(&host, &blank, json!({"op":"layer_add","name":"Survey"})).unwrap();
    let original = save(&host, &added).unwrap();
    let face = |opacity: f64| json!({"op":"layer_face_opacity","layer":"Survey","opacity":opacity});
    for opacity in [0., 0.099, 1.01] {
        assert!(ui_command(&host, &added, face(opacity)).is_err());
    }
    assert_eq!(save(&host, &added).unwrap(), original);
    let changed = ui_command(&host, &added, face(0.75)).unwrap();
    assert!(changed.preserves_parts && changed.layer_controls_only);
    assert_eq!(changed.layers[1].opacity, 0.75);
    assert!(!changed.layers[1].custom_color);
    assert_eq!(changed.layers[1].rgba, added.layers[1].rgba);
    assert!(ui_command(&host, &added, face(0.25)).is_err());
    let same = ui_command(&host, &changed, face(0.75)).unwrap();
    assert!(same.preserves_parts && same.layer_controls_only);
    let color = ui_command(
        &host,
        &same,
        json!({"op":"layer_opacity","layer":"Survey","alpha":64,"fallback_rgb":[42,53,67]}),
    )
    .unwrap();
    assert_eq!(color.layers[1].opacity, 0.75);
    assert_eq!(color.layers[1].rgba, Some([42, 53, 67, 64]));
    let reset = ui_command(
        &host,
        &color,
        json!({"op":"layer_color","layer":"Survey","rgba":null}),
    )
    .unwrap();
    assert_eq!(reset.layers[1].opacity, 0.75);
    assert!(!reset.layers[1].custom_color);
    let locked = ui_command(
        &host,
        &reset,
        json!({"op":"layer_lock","layer":"Survey","locked":true}),
    )
    .unwrap();
    let protected = save(&host, &locked).unwrap();
    let mut batch = Request::new(Action::Apply);
    for layer in ["Layer 0", "Survey"] {
        batch.steps.push(formo_api::Step::SetLayerFaceOpacity {
            name: layer.into(),
            opacity: 0.25,
        });
    }
    assert!(host.run(job(&locked, batch)).is_err());
    assert_eq!(save(&host, &locked).unwrap(), protected);
}

#[test]
fn native_layer_pen_requires_explicit_reset_and_refuses_stale_or_mixed_locked_writes() {
    use serde_json::json;
    let host = Projects::default();
    let blank = host.run(Job::New).unwrap();
    let added = ui_command(&host, &blank, json!({"op":"layer_add","name":"Survey"})).unwrap();
    let pen = |width: f64| json!({"op":"layer_pen","layer":"Survey","pen":"normal","mm":width});
    let edited = ui_command(&host, &added, pen(0.375)).unwrap();
    assert!(edited.preserves_parts && edited.layer_controls_only);
    assert_eq!(edited.layers[1].drafting.lineweight, Some(0.375));
    let saved = save(&host, &edited).unwrap();
    for invalid in [
        json!({"op":"layer_pen","layer":"Survey","pen":"normal"}),
        json!({"op":"layer_pen","layer":"Survey","pen":"bad","mm":null}),
        pen(0.049),
        pen(5.001),
        pen(0.3751),
    ] {
        assert!(ui_command(&host, &edited, invalid).is_err());
    }
    assert!(ui_command(&host, &added, pen(0.25)).is_err());
    assert_eq!(save(&host, &edited).unwrap(), saved);
    let same = ui_command(&host, &edited, pen(0.375)).unwrap();
    assert!(same.preserves_parts && same.layer_controls_only);
    let cut = ui_command(
        &host,
        &same,
        json!({"op":"layer_pen","layer":"Survey","pen":"cut","mm":0.05}),
    )
    .unwrap();
    let reset = ui_command(
        &host,
        &cut,
        json!({"op":"layer_pen","layer":"Survey","pen":"normal","mm":null}),
    )
    .unwrap();
    assert_eq!(reset.layers[1].drafting.lineweight, None);
    assert_eq!(reset.layers[1].drafting.cut_weight, Some(0.05));
    let locked = ui_command(
        &host,
        &reset,
        json!({"op":"layer_lock","layer":"Survey","locked":true}),
    )
    .unwrap();
    let before = save(&host, &locked).unwrap();
    let mut batch = Request::new(Action::Apply);
    for layer in ["Layer 0", "Survey"] {
        batch.steps.push(Step::SetLayerPen {
            name: layer.into(),
            pen: formo_api::LayerPen::Cut,
            mm: Some(0.5),
        });
    }
    assert!(host.run(job(&locked, batch)).is_err());
    assert_eq!(save(&host, &locked).unwrap(), before);
}

#[test]
fn native_layer_color_alpha_history_and_locked_resources() {
    use serde_json::json;
    let host = Projects::default();
    let blank = host.run(Job::New).unwrap();
    let original = ui_command(
        &host,
        &blank,
        json!({"op":"rectangle","start":[0,0,0],"end":[1,1,0],"normal":[0,0,1]}),
    )
    .unwrap();
    let palette = |visible| json!({"op":"modeling_aids","aids":{"color_by_layer":visible}});
    let change = json!({"op":"layer_color","layer":"Layer 0","rgba":[17,103,254,102]});
    let reset = json!({"op":"layer_color","layer":"Layer 0","rgba":null});
    let face = |s: &Snapshot| s.mesh.as_ref().unwrap().triangles[0].color;
    let base = ui_command(&host, &original, change.clone()).unwrap();
    assert_eq!(face(&base), face(&original));
    let on = ui_command(&host, &base, palette(true)).unwrap();
    assert_eq!(face(&on), [17, 103, 254, 102]);
    let bytes = save(&host, &on).unwrap();
    let reopened = host
        .run(Job::Open {
            name: "color.fm".into(),
            bytes: bytes.clone(),
        })
        .unwrap();
    assert_eq!(face(&reopened), face(&on));
    assert!(reopened.layers[0].custom_color);
    let auto = ui_command(&host, &reopened, reset.clone()).unwrap();
    assert!(!auto.layers[0].custom_color);
    assert_eq!(face(&auto), original.layers[0].rgba.unwrap());
    let back = ui_command(&host, &auto, json!({"op":"undo"})).unwrap();
    assert_eq!(save(&host, &back).unwrap(), bytes);
    let locked = ui_command(
        &host,
        &back,
        json!({"op":"layer_lock","layer":"Layer 0","locked":true}),
    )
    .unwrap();
    let protected = save(&host, &locked).unwrap();
    for cmd in [
        reset,
        change,
        json!({"op":"layer_hatch","layer":"Layer 0","hatch":{"pattern":"dots"}}),
    ] {
        assert!(ui_command(&host, &locked, cmd).is_err());
        assert_eq!(save(&host, &locked).unwrap(), protected);
    }
}

#[test]
fn layer_controls_affect_new_geometry_only_and_keep_the_original_pick_ids() {
    use serde_json::json;
    let host = Projects::default();
    let blank = host.run(Job::New).unwrap();
    let line = ui_command(
        &host,
        &blank,
        json!({"op":"line","start":[1,1,0],"end":[3,2,0]}),
    )
    .unwrap();
    let layer = ui_command(&host, &line, json!({"op":"layer_add","name":"外围护"})).unwrap();
    let active = ui_command(&host, &layer, json!({"op":"layer_active","layer":"外围护"})).unwrap();
    let roof = ui_command(
        &host,
        &active,
        json!({"op":"rectangle","start":[-1,-1,2],"end":[9,6,2],"normal":[0,0,1]}),
    )
    .unwrap();
    let objects = roof.objects.as_ref().unwrap();
    assert_eq!(objects[0].id, id(&line));
    assert_eq!(objects[0].layer, DEFAULT_LAYER);
    assert_eq!(objects[1].layer, "外围护");
    let moved = ui_command(
        &host,
        &roof,
        json!({"op":"move","ids":[objects[1].id],"copy":false,"delta":[0,0,1]}),
    )
    .unwrap();
    assert_eq!(
        moved.objects.as_ref().unwrap()[1].bounds,
        Some([[-1., -1., 3.], [9., 6., 3.]])
    );
    let hidden = ui_command(
        &host,
        &moved,
        json!({"op":"layer_visible","layer":"外围护","visible":false}),
    )
    .unwrap();
    let mesh = hidden.mesh.as_ref().unwrap();
    assert_eq!(mesh.edges.len(), 1);
    assert_eq!(mesh.edges[0].object.as_deref(), Some(id(&line).as_str()));
    assert!(mesh.triangles.is_empty());
    assert_eq!(hidden.active_layer, DEFAULT_LAYER);
    let before = save(&host, &hidden).unwrap();
    assert!(
        ui_command(
            &host,
            &hidden,
            json!({"op":"object_lock","ids":[id(&line),"missing"]})
        )
        .is_err()
    );
    let turn = json!({"op":"rotate","ids":[id(&line)],"axis":[0,0,1],"center":[0,0,0],"angle_deg":32.});
    let mut mixed = turn.clone();
    mixed["ids"] = json!([id(&line), objects[1].id]);
    assert!(ui_command(&host, &hidden, mixed).is_err());
    assert_eq!(before, save(&host, &hidden).unwrap());
    let rotated = ui_command(&host, &hidden, turn).unwrap();
    let shown = rotated.mesh.as_ref().unwrap();
    assert_eq!(shown.edges.len(), 1);
    assert_eq!(shown.edges[0].object.as_deref(), Some(id(&line).as_str()));
    assert_ne!(mesh.edges[0].points, shown.edges[0].points);
    let undo = ui_command(&host, &rotated, json!({"op":"undo"})).unwrap();
    assert_eq!(before, save(&host, &undo).unwrap());
}

fn build(
    host: &Projects,
    snapshot: &Snapshot,
    draft: &super::building::Draft,
) -> Result<Snapshot, String> {
    let request = draft.request(&snapshot.layers, &snapshot.materials)?;
    host.run(job(snapshot, request))
}

fn opening(host: &Projects, snapshot: &Snapshot, y: bool, heights: &[f64]) -> Vec<bool> {
    use serde_json::json;
    let mut sessions = host.lock().unwrap();
    let doc = &mut sessions.get_mut(&snapshot.session).unwrap().document;
    let rays: Vec<_> = heights
        .iter()
        .map(|&h| {
            let (origin, direction) = if y {
                ([-1., 4., h], [1., 0., 0.])
            } else {
                ([4., -1., h], [0., 1., 0.])
            };
            json!({"origin":origin,"direction":direction})
        })
        .collect();
    let request: Request = serde_json::from_value(json!({"version":1,"action":"query",
        "base":snapshot.revision,"steps":[{"op":"cast_rays","rays":rays,"targets":[
        {"id":snapshot.objects.as_ref().unwrap().iter().find(|o|o.name=="墙体").unwrap().id}]}]}))
    .unwrap();
    let reply = doc.execute(Access::OWNER, request);
    assert!(reply.ok, "{:?}", reply.error);
    let formo_api::Outcome::RayHits { items, .. } = &reply.results[0] else {
        panic!("missing rays")
    };
    items.iter().map(Option::is_some).collect()
}

#[test]
fn building_controls_use_real_openings_and_component_edits_after_reopening() {
    use super::building::{Draft, Part, resize};
    let host = Projects::default();
    let blank = host.run(Job::New).unwrap();
    let slab = build(&host, &blank, &Draft::new(Part::Slab, true)).unwrap();
    let wall = build(&host, &slab, &Draft::new(Part::Wall, true)).unwrap();
    assert_eq!(
        opening(&host, &wall, false, &[0.1, 1.5, 3.1]),
        [true, false, true]
    );
    let building = build(&host, &wall, &Draft::new(Part::Columns, true)).unwrap();
    let objects = building.objects.as_ref().unwrap();
    assert_eq!(objects.len(), 5);
    assert_eq!(building.materials.len(), 2);
    assert_eq!(building.layers.len(), 3);
    assert_eq!(objects[1].bounds, Some([[0., 5.8, 0.], [8., 6., 3.2]]));
    for (index, post) in objects[2..].iter().enumerate() {
        let [lo, hi] = post.bounds.unwrap();
        let x = 0.7 + index as f32 * 3.3;
        assert!(((lo[0] + hi[0]) * 0.5 - x).abs() < 1e-6);
        assert!(((lo[1] + hi[1]) * 0.5 - 3.).abs() < 1e-6);
        assert_eq!([lo[2], hi[2]], [0., 3.2]);
    }
    assert!(
        objects[2..]
            .iter()
            .all(|o| o.material.as_deref() == Some("混凝土") && o.layer == "结构")
    );
    assert_eq!(building.selection.len(), 3);
    let mark = |doc, index: usize, axis| {
        let recipe = super::building::dimension(&objects[index].id, axis, 450.);
        host.run(job(doc, recipe)).unwrap()
    };
    let length = mark(&building, 0, formo_api::Axis::X);
    let width = mark(&length, 0, formo_api::Axis::Y);
    let measured = mark(&width, 3, formo_api::Axis::Z);
    let file = save(&host, &measured).unwrap();
    host.close(&building.session);
    let reopened = host
        .run(Job::Open {
            name: "小楼.fm".into(),
            bytes: file.clone(),
        })
        .unwrap();
    assert_eq!(
        opening(&host, &reopened, false, &[0.1, 1.5, 3.1]),
        [true, false, true]
    );
    let reopened_objects = reopened.objects.as_ref().unwrap();
    assert!(
        objects
            .iter()
            .zip(reopened_objects)
            .all(|(a, b)| a.id == b.id && a.layer == b.layer && a.material == b.material)
    );
    let invalid = resize(&reopened_objects[3], true, -500.);
    assert!(host.run(job(&reopened, invalid)).is_err());
    assert_eq!(save(&host, &reopened).unwrap(), file);
    let taller = host
        .run(job(&reopened, resize(&reopened_objects[3], true, 3600.)))
        .unwrap();
    let columns = taller.objects.as_ref().unwrap();
    let heights: Vec<_> = columns[2..]
        .iter()
        .map(|o| o.bounds.unwrap()[1][2])
        .collect();
    assert_eq!(heights, [3.2, 3.6, 3.2]);
    {
        let lock = host.lock().unwrap();
        let drawing = lock[&taller.session].document.window_drawing().unwrap();
        assert_eq!(drawing.items[2].definition, drawing.items[4].definition);
        assert_ne!(drawing.items[2].definition, drawing.items[3].definition);
        let sizes: Vec<_> = drawing
            .dimensions
            .iter()
            .map(|d| d.layout().1 as f32)
            .collect();
        assert_eq!(sizes, [8., 6., 3.6]);
    }
    let after = save(&host, &taller).unwrap();
    let undo = host.run(job(&taller, Request::new(Action::Undo))).unwrap();
    assert_eq!(save(&host, &undo).unwrap(), file);
    let redo = host.run(job(&undo, Request::new(Action::Redo))).unwrap();
    assert_eq!(save(&host, &redo).unwrap(), after);
    let reopened = host
        .run(Job::Open {
            name: "小楼修订.fm".into(),
            bytes: after,
        })
        .unwrap();
    assert_eq!(reopened.objects.unwrap()[3].bounds, columns[3].bounds);
    let saved: serde_json::Value = serde_json::from_slice(&save(&host, &redo).unwrap()).unwrap();
    assert_eq!(
        saved["scene"]["dimensions"][2]["anchors"]["a"]["path"][0],
        columns[3].id
    );
}

#[test]
fn doors_touch_the_floor_and_side_wall_faces_do_not_cover_the_opening() {
    use super::building::{Draft, Part};
    let host = Projects::default();
    for y in [false, true] {
        let blank = host.run(Job::New).unwrap();
        let mut draft = Draft::new(Part::Wall, true);
        draft.origin = [0.; 3];
        draft.along_y = y;
        draft.aperture = [3400., 0., 1200., 2100.];
        let door = build(&host, &blank, &draft).unwrap();
        assert_eq!(
            opening(&host, &door, y, &[0.01, 1.5, 3.1]),
            [false, false, true]
        );
        draft.aperture[0] = 0.;
        assert!(build(&host, &door, &draft).is_err());
        assert_eq!(
            door.history_state,
            host.run(Job::Refresh(door.session)).unwrap().history_state
        );
    }
}

#[test]
fn construction_checks_the_actual_world_endpoints_and_all_aperture_corners() {
    use super::building::{Draft, Part};
    let mut wall = Draft::new(Part::Wall, true);
    for along_y in [false, true] {
        wall.along_y = along_y;
        wall.origin = [0.; 3];
        assert!(wall.request(&[], &[]).is_ok());
        wall.origin[usize::from(!along_y)] = 4_000_000_000.;
        assert!(wall.request(&[], &[]).is_err());
        wall.origin = [0., 0., 4_000_000_000.];
        wall.size[2] = 4000.;
        assert!(wall.request(&[], &[]).is_err());
    }
    let mut posts = Draft::new(Part::Columns, true);
    posts.spacing = 4_000_000_000.;
    assert!(posts.request(&[], &[]).is_err());
}

#[test]
fn fitting_four_walls_on_a_slab_matches_the_shared_cli_and_mcp_example() {
    use super::building::{Draft, Part, Side};
    use formo_api::Axis;
    let host = Projects::default();
    let empty = host.run(Job::New).unwrap();
    let mut scene = build(&host, &empty, &Draft::new(Part::Slab, true)).unwrap();
    let bounds = scene.objects.as_ref().unwrap()[0].bounds.unwrap();
    let mut wall = Draft::new(Part::Wall, true);
    for side in [Side::North, Side::South, Side::West, Side::East] {
        wall.along_top(bounds, side, true).unwrap();
        match side {
            Side::North => wall.centre_opening(false),
            Side::South => wall.centre_opening(true),
            _ => wall.opening = false,
        }
        scene = build(&host, &scene, &wall).unwrap();
    }
    scene = build(&host, &scene, &Draft::new(Part::Columns, true)).unwrap();
    for (index, axis) in [(0, Axis::X), (0, Axis::Y), (6, Axis::Z)] {
        let request =
            super::building::dimension(&scene.objects.as_ref().unwrap()[index].id, axis, 450.);
        scene = host.run(job(&scene, request)).unwrap();
    }
    let recipe: Request = serde_json::from_str(include_str!(
        "../../../../examples/model/standalone-building.json"
    ))
    .unwrap();
    let empty = host.run(Job::New).unwrap();
    let scripted = host.run(job(&empty, recipe)).unwrap();
    let compare = |snapshot: &Snapshot| {
        let data = save(&host, snapshot).unwrap();
        let original = Document::from_fm(&data).unwrap();
        assert_eq!(data, original.export_fm());
        let mut file: serde_json::Value = serde_json::from_slice(&data).unwrap();
        let model = &mut file["scene"];
        model.as_object_mut().unwrap().remove("ifc_namespace");
        let ids: Vec<_> = model["groups"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .map(|g| g["uid"].take())
            .collect();
        assert_eq!(ids.len(), 8);
        for (dim, index) in model["dimensions"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .zip([0, 0, 6])
        {
            for side in ["a", "b"] {
                let anchor = &mut dim["anchors"][side];
                assert_eq!(anchor["path"].take(), serde_json::json!([ids[index]]));
                assert!(
                    anchor["proof"]
                        .take()
                        .as_str()
                        .is_some_and(|s| !s.is_empty())
                );
            }
        }
        file
    };
    let desktop = compare(&scene);
    let headless = compare(&scripted);
    assert_eq!(desktop, headless);
    let before = wall.origin;
    assert!(
        wall.along_top([[0.; 3], [0.2; 3]], Side::West, true)
            .is_err()
    );
    assert_eq!(wall.origin, before);
}

#[test]
fn a_distant_face_rejects_unrepresentable_push_pull_and_move_distances() {
    use serde_json::json;
    let host = Projects::default();
    let blank = host.run(Job::New).unwrap();
    let profile = ui_command(
        &host,
        &blank,
        json!({"op":"rectangle","start":[8192.,0.,0.],
        "end":[8192.,3.,2.],"normal":[1.,0.,0.]}),
    )
    .unwrap();
    let uid = id(&profile);
    let before = save(&host, &profile).unwrap();
    for edit in [
        json!({"op":"push_pull","id":uid,"height":0.2}),
        json!({"op":"move","ids":[uid],"delta":[-0.2,0.,0.]}),
    ] {
        assert!(ui_command(&host, &profile, edit).is_err());
        assert_eq!(save(&host, &profile).unwrap(), before);
    }
    let wall = ui_command(
        &host,
        &profile,
        json!({"op":"push_pull","id":uid,"height":0.25}),
    )
    .unwrap();
    let saved = save(&host, &wall).unwrap();
    assert!(revise_pull(&host, &wall, &[], 0.2).is_err());
    assert_eq!(save(&host, &wall).unwrap(), saved);
    let revised = revise_pull(&host, &wall, &[], 0.5).unwrap();
    let back = ui_command(&host, &revised, json!({"op":"undo"})).unwrap();
    assert_eq!(save(&host, &back).unwrap(), before);
}

#[test]
fn copied_move_and_rotation_return_only_the_new_selection_and_share_history() {
    use serde_json::json;
    let host = Projects::default();
    let blank = host.run(Job::New).unwrap();
    let profile = ui_command(
        &host,
        &blank,
        json!({"op":"rectangle","start":[0,0,0],"end":[2,1,0],"normal":[0,0,1]}),
    )
    .unwrap();
    let original = id(&profile);
    let moved = ui_command(
        &host,
        &profile,
        json!({"op":"move","ids":[original],"delta":[3,0,0],"copy":true}),
    )
    .unwrap();
    let pair = moved.objects.as_ref().unwrap();
    assert_eq!(pair.len(), 2);
    assert_eq!(pair[0].id, original);
    assert_eq!(pair[0].bounds, Some([[0., 0., 0.], [2., 1., 0.]]));
    assert_eq!(pair[1].bounds, Some([[3., 0., 0.], [5., 1., 0.]]));
    assert_eq!(moved.selection, [pair[1].id.clone()]);
    let ids = [&pair[0].id, &pair[1].id];
    let before = save(&host, &moved).unwrap();
    // At the origin the first rotated copy shares a full interval with
    // its source. The other one remains an independent new selection.
    let mut turn=json!({"op":"rotate","ids":ids,"copy":true,"angle_deg":90,"axis":[0,0,1],"center":[0,0,0]});
    let joined=ui_command(&host,&moved,turn.clone()).unwrap();
    let three=joined.objects.as_ref().unwrap();
    assert_eq!(three.len(),3);
    assert_eq!(three[0].id,original);
    assert_eq!(three[0].bounds,Some([[-1.,0.,0.],[2.,2.,0.]]));
    assert_eq!(joined.selection,[three[2].id.clone()]);
    let restored=ui_command(&host,&joined,json!({"op":"undo"})).unwrap();
    assert_eq!(save(&host,&restored).unwrap(),before);
    // A pivot below the source leaves a gap. Both new IDs must be selected.
    turn["center"]=json!([0,-1,0]);
    let rotated = ui_command(&host, &restored, turn.clone()).unwrap();
    let four = rotated.objects.as_ref().unwrap();
    assert_eq!(four.len(), 4);
    assert_eq!(rotated.selection, [four[2].id.clone(), four[3].id.clone()]);
    assert_eq!(four[2].bounds, Some([[-2., -1., 0.], [-1., 1., 0.]]));
    assert_eq!(four[3].bounds, Some([[-2., 2., 0.], [-1., 4., 0.]]));
    let after = save(&host, &rotated).unwrap();
    let undo = ui_command(&host, &rotated, json!({"op":"undo"})).unwrap();
    assert_eq!(before, save(&host, &undo).unwrap());
    let mut late = turn.clone();
    late["ids"][1] = json!("absent");
    assert!(ui_command(&host, &undo, late).is_err());
    assert!(ui_command(&host, &moved, turn).is_err());
    assert_eq!(before, save(&host, &undo).unwrap());
    let redo = ui_command(&host, &undo, json!({"op":"redo"})).unwrap();
    assert_eq!(after, save(&host, &redo).unwrap());
    let opened = host
        .run(Job::Open {
            name: "复制.fm".into(),
            bytes: after,
        })
        .unwrap();
    let ids = |s: &Snapshot| {
        s.objects
            .as_ref()
            .unwrap()
            .iter()
            .map(|o| o.id.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(&opened), ids(&rotated));
}

#[test]
fn copy_rejects_unrepresentable_rotations_and_repeated_ids() {
    use serde_json::json;
    let host = Projects::default();
    let blank = host.run(Job::New).unwrap();
    let item = ui_command(
        &host,
        &blank,
        json!({"op":"rectangle","start":[0,0,0],"end":[1,0.2,0],"normal":[0,0,1]}),
    )
    .unwrap();
    let source = id(&item);
    let before = save(&host, &item).unwrap();
    for copy in [false, true] {
        let turn = json!({"op":"rotate","copy":copy,"ids":[source],"angle_deg":90,"axis":[0,0,1],"center":[8192,0,0]});
        assert!(ui_command(&host, &item, turn).is_err());
    }
    let repeated = json!({"op":"move","copy":true,"ids":[source,source],"delta":[1,0,0]});
    assert!(ui_command(&host, &item, repeated).is_err());
    assert_eq!(before, save(&host, &item).unwrap());
}

#[test]
fn camera_reserve_is_usable_after_an_edit_and_never_charged_again_on_reopen() {
    use formo_core::model::{MAX_NATIVE_FILE_BYTES, display::DESKTOP_VIEW_RESERVE};
    use serde_json::json;

    // A real indented workbench file. Fill a private inert record, not a
    // geometry array, so only the file quota can block the transaction.
    let mut seed: serde_json::Value =
        serde_json::from_slice(include_bytes!("../../../../examples/model/measured.fm")).unwrap();
    seed["layout"] = json!("plain-json");
    seed["scene"]["plugin_data"] = json!({"legacy": "_PAD_"});
    let bytes = Document::from_fm(&serde_json::to_vec(&seed).unwrap())
        .unwrap()
        .export_fm();
    let start = bytes.windows(5).position(|w| w == b"_PAD_").unwrap();
    let open = |size: usize| {
        let mut out = Vec::with_capacity(size);
        out.extend_from_slice(&bytes[..start]);
        out.resize(size - (bytes.len() - start - 5), b'x');
        out.extend_from_slice(&bytes[start + 5..]);
        Job::Open {
            name: "测量.fm".to_owned(),
            bytes: out,
        }
    };
    let host = Projects::default();
    let budget = MAX_NATIVE_FILE_BYTES - DESKTOP_VIEW_RESERVE;
    let error = host.run(open(MAX_NATIVE_FILE_BYTES)).err().unwrap();
    assert!(error.contains("16 KiB"), "{error}");
    assert!(host.lock().unwrap().is_empty());
    let first = host.run(open(budget)).unwrap();
    let rename = |name: &str| {
        let mut edit = Request::new(Action::Apply);
        edit.steps = vec![Step::Rename {
            target: Target::Id { id: id(&first) },
            name: name.into(),
        }];
        job(&first, edit)
    };
    let error = host.run(rename("ABCD")).err().unwrap();
    assert!(error.contains("16 KiB"), "{error}");
    let changed = host.run(rename("ABC")).unwrap();
    assert!(changed.can_undo);
    let pose = json!({
        "target":[3.1234567, 4.2345678, -0.000012345678], "distance":23.456789,
        "yaw":1.2345678, "pitch":0.62233445,"fov_deg":52.345678, "perspective":true,
        "two_point":true, "shift_x":-0.12345678, "shift_y":0.21234567,
        "pan_shift_x":-0.12345678, "pan_shift_y":0.21234567, "roll_deg":-2.234567,
        "clip_near":0.01234567, "clip_far":5555.123456, "frame_aspect":1.456789,
        "sensor":[24.1234567,36.1234567], "composition_guide":"golden_triangle", "composition_turn":3
    });
    let pane = json!({"camera":pose, "locked":true});
    let capture = Capture {
        camera: serde_json::from_value(pose).unwrap(),
        layout: Some(
            json!({"layout":"four", "columns":0.34567891,"rows":[0.45678912,0.56789123],
            "panes":[pane,pane,pane,pane]}),
        ),
    };
    let saved = host
        .save(
            &changed.session,
            changed.revision.as_deref().unwrap(),
            Some(&capture),
        )
        .unwrap();
    assert!(saved.len() > budget && saved.len() < MAX_NATIVE_FILE_BYTES);
    host.close(&changed.session);
    let reopened = host
        .run(Job::Open {
            name: "带分屏.fm".into(),
            bytes: saved,
        })
        .unwrap();
    assert_eq!(reopened.views_home["layout"], "four");
    assert_eq!(reopened.objects.as_ref().unwrap()[0].name, "ABC");
    assert_eq!(id(&reopened), id(&first));
    assert_eq!(
        reopened.mesh.as_ref().unwrap().camera_home,
        Some(capture.camera)
    );
}

#[test]
fn wall_controls_read_existing_profiles_and_commit_with_the_observed_revision() {
    use super::building::{Draft, Part};
    let host = Projects::default();
    for along_y in [false, true] {
        for sill in [None, Some(0.), Some(900.)] {
            let mut part = Draft::new(Part::Wall, true);
            part.along_y = along_y;
            if along_y {
                part.origin = [0., 0., 0.];
            }
            part.opening = sill.is_some();
            part.aperture[1] = sill.unwrap_or_default();
            let blank = host.run(Job::New).unwrap();
            let current = build(&host, &blank, &part).unwrap();
            let original = save(&host, &current).unwrap();
            let opened = host
                .run(Job::Open {
                    name: "复测.fm".into(),
                    bytes: original.clone(),
                })
                .unwrap();
            let obj = &opened.objects.as_ref().unwrap()[0];
            let mut wall = **obj.wall.as_ref().expect("wall controls");
            let mut typed = wall;
            typed.size = part.size;
            typed.aperture = part.opening.then_some(part.aperture);
            assert!(!typed.changed_from(&wall));
            for (old, want) in wall.size.into_iter().zip(part.size) {
                assert!((old - want).abs() < 0.0005);
            }
            assert_eq!(wall.aperture.is_some(), sill.is_some());
            let revision = opened.revision.as_ref().unwrap();
            if let Some(aperture) = wall.aperture.as_mut() {
                assert!((aperture[1] - sill.unwrap()).abs() < 0.0005);
                *aperture = [
                    3100.,
                    if sill == Some(0.) { 0. } else { 550. },
                    2100.,
                    2050.,
                ];
            }
            wall.size = [8600., 320., 3600.];
            assert!(wall.changed_from(&typed));
            let edit = wall.request(&obj.id, revision).unwrap();
            let apply = || Job::Command {
                session: opened.session.clone(),
                request: edit.clone(),
            };
            let done = host.run(apply()).unwrap();
            assert!(host.run(apply()).is_err());
            assert_eq!(id(&done), obj.id);
            assert_eq!(
                opening(&host, &done, along_y, &[0.25, 0.65, 2.3, 3.4, 3.8]),
                match sill {
                    None => [true, true, true, true, false],
                    Some(0.) => [false, false, true, true, false],
                    _ => [true, false, false, true, false],
                }
            );
            let saved = save(&host, &done).unwrap();
            let undo = host.run(job(&done, Request::new(Action::Undo))).unwrap();
            assert_eq!(save(&host, &undo).unwrap(), original);
            assert!(undo.can_redo);
            assert!(
                !typed.changed_from(undo.objects.as_ref().unwrap()[0].wall.as_deref().unwrap())
            );
            let redo = host.run(job(&undo, Request::new(Action::Redo))).unwrap();
            assert_eq!(save(&host, &redo).unwrap(), saved);
            host.close(&opened.session);
            let reopened = host
                .run(Job::Open {
                    name: "改后.fm".into(),
                    bytes: saved,
                })
                .unwrap();
            let read = reopened.objects.as_ref().unwrap()[0]
                .wall
                .as_deref()
                .unwrap();
            for (a, b) in read.size.iter().zip(wall.size) {
                assert!((a - b).abs() < 0.0005);
            }
            if let Some(mut invalid) = read.aperture {
                invalid[0] = 7000.;
                let mut broken = *read;
                broken.aperture = Some(invalid);
                assert!(broken.request(&obj.id, revision).is_err());
            }
            host.close(&reopened.session);
            host.close(&current.session);
        }
    }
}

#[test]
fn existing_height_is_local_and_does_not_turn_slabs_and_columns_into_walls() {
    let host = Projects::default();
    let doc = host
        .run(Job::Open {
            name: "厚度.fm".into(),
            bytes: include_bytes!("../../../../tests/data/standalone/courtyard.fm").to_vec(),
        })
        .unwrap();
    let slab = &doc.objects.as_ref().unwrap()[0];
    assert!(slab.wall.is_none());
    assert!((slab.local_height_mm.unwrap() - 325.).abs() < 0.0005);
    let empty = host.run(Job::New).unwrap();
    let recipe: Request = serde_json::from_str(include_str!(
        "../../../../examples/model/standalone-building.json"
    ))
    .unwrap();
    let built = host.run(job(&empty, recipe)).unwrap();
    let groups = built.objects.as_ref().unwrap();
    assert_eq!(groups.iter().filter(|o| o.wall.is_some()).count(), 4);
    assert!(
        groups[5..]
            .iter()
            .all(|p| p.wall.is_none() && (p.local_height_mm.unwrap() - 3200.).abs() < 0.0005)
    );
}

#[test]
fn duplicate_group_ids_cannot_replace_a_project_or_redirect_a_coincident_dimension() {
    use serde_json::{Value, json};

    // The first two occurrences share a definition and a placement. Only
    // the second is measured. Re-encode the control just like the bad file.
    let host = Projects::default();
    let mut file: Value =
        serde_json::from_slice(include_bytes!("../../../../examples/model/measured.fm")).unwrap();
    let open = |data: &Value| {
        host.run(Job::Open {
            name: "measured.fm".into(),
            bytes: serde_json::to_vec(data).unwrap(),
        })
    };
    let initial = open(&file).unwrap();
    let original = save(&host, &initial).unwrap();
    let groups = &mut file["scene"]["groups"];
    assert_eq!(groups[0]["xform"], groups[1]["xform"]);
    assert_eq!(groups[0]["proto"], groups[1]["proto"]);
    let measured = groups[1]["uid"].as_str().unwrap().to_owned();
    let mut edit = Request::new(Action::Apply);
    edit.steps.push(Step::Rename {
        target: Target::Id { id: id(&initial) },
        name: "Peer".into(),
    });
    let renamed = host.run(job(&initial, edit)).unwrap();
    let changed = save(&host, &renamed).unwrap();
    let undone = host.run(job(&renamed, Request::new(Action::Undo))).unwrap();

    // Preserve the valid endpoint proofs. A duplicate owner alone must
    // prevent installation, even when both candidate vertices coincide.
    groups[0]["uid"] = json!(measured);
    assert!(matches!(open(&file), Err(e) if e.contains("ID 重复")));
    assert_eq!(host.lock().unwrap().len(), 1);
    let remove = |s: &Snapshot| Job::ConfirmedRemoval {
        session: s.session.clone(),
        base: s.revision.clone().unwrap(),
        ids: vec![measured.clone()],
        instances: vec![],
    };
    assert!(matches!(host.run(remove(&undone)), Err(e) if e.contains("引用")));
    assert_eq!(save(&host, &undone).unwrap(), original);
    let redone = host.run(job(&undone, Request::new(Action::Redo))).unwrap();
    assert_eq!(save(&host, &redone).unwrap(), changed);
    host.close(&redone.session);
    let saved: Value = serde_json::from_slice(&changed).unwrap();
    assert_eq!(saved["scene"]["groups"][0]["name"], "Peer");
    assert_eq!(saved["scene"]["groups"][1]["name"], "Box");
    assert_eq!(saved["scene"]["dimensions"], file["scene"]["dimensions"]);
    let reopened = open(&saved).unwrap();
    assert!(matches!(host.run(remove(&reopened)), Err(e) if e.contains("引用")));
    assert_eq!(save(&host, &reopened).unwrap(), changed);
}

#[test]
fn removal_requires_a_current_confirmation_and_retains_the_projects_other_edits() {
    let projects = Projects::default();
    let initial = projects
        .run(Job::Open {
            name: "门窗.fm".into(),
            bytes: include_bytes!("../../../../tests/data/standalone/revised-building.fm").to_vec(),
        })
        .unwrap();
    let objects = initial.objects.as_ref().unwrap();
    let ids = vec![objects[3].id.clone(), objects[7].id.clone()];
    let confirmed = |s: &Snapshot, ids: Vec<String>| Job::ConfirmedRemoval {
        instances: vec![],
        session: s.session.clone(),
        base: s.revision.clone().unwrap(),
        ids,
    };
    let mut raw = Request::new(Action::Apply);
    raw.steps.push(Step::RemoveObjects { ids: ids.clone() });
    let original = save(&projects, &initial).unwrap();
    assert!(matches!(projects.run(job(&initial,raw)),Err(e) if e.contains("permission")));
    assert!(
        matches!(projects.run(confirmed(&initial,vec![ids[0].clone(),objects[6].id.clone()])),Err(e) if e.contains("引用"))
    );
    assert_eq!(save(&projects, &initial).unwrap(), original);
    let mut move_other = Request::new(Action::Apply);
    move_other.steps.push(Step::Translate {
        target: Target::Id {
            id: objects[6].id.clone(),
        },
        delta: [0.2, 0., 0.],
    });
    let later = projects.run(job(&initial, move_other)).unwrap();
    let prior = save(&projects, &later).unwrap();
    assert_ne!(prior, original);
    assert!(matches!(projects.run(confirmed(&initial,ids.clone())),Err(e) if e.contains("更改")));
    assert_eq!(save(&projects, &later).unwrap(), prior);
    let after = projects.run(confirmed(&later, ids.clone())).unwrap();
    assert!(after.selection.is_empty());
    assert!(after.can_undo && !after.can_redo);
    let kept = after.objects.as_ref().unwrap();
    assert_eq!(kept.len(), objects.len() - 2);
    assert!(kept.iter().all(|obj| !ids.contains(&obj.id)));
    let done = save(&projects, &after).unwrap();
    let back = projects
        .run(job(&after, Request::new(Action::Undo)))
        .unwrap();
    assert_eq!(save(&projects, &back).unwrap(), prior);
    let redo = projects
        .run(job(&back, Request::new(Action::Redo)))
        .unwrap();
    assert_eq!(save(&projects, &redo).unwrap(), done);
    projects.close(&initial.session);
    let new = projects
        .run(Job::Open {
            name: "保留后续变更.fm".into(),
            bytes: done.clone(),
        })
        .unwrap();
    assert!(projects.run(confirmed(&later, ids)).is_err());
    assert_eq!(save(&projects, &new).unwrap(), done);
}

#[test]
fn regroup_selects_the_new_root_then_the_lifted_walls_and_restores_history_selection() {
    use serde_json::json;
    let host = Projects::default();
    let before = host
        .run(Job::Open {
            name: "改墙.fm".into(),
            bytes: include_bytes!("../../../../tests/data/standalone/revised-building.fm").to_vec(),
        })
        .unwrap();
    let rows = before.objects.as_ref().unwrap();
    let a = &rows[1].id;
    let b = &rows[2].id;
    let make = |ids| json!({"op":"make_group","ids":ids,"name":"南北墙"});
    let original = save(&host, &before).unwrap();
    let partial = ui_command(&host, &before, make(json!([a, rows[6].id]))).unwrap();
    let restored = ui_command(&host, &partial, json!({"op":"undo"})).unwrap();
    assert_eq!(save(&host, &restored).unwrap(), original);
    let joined = ui_command(&host, &restored, make(json!([b, a]))).unwrap();
    let root = &joined.selection[0];
    let group = joined
        .objects
        .as_ref()
        .unwrap()
        .iter()
        .find(|o| o.id == *root)
        .unwrap();
    assert!(group.wall.is_none());
    assert_eq!(group.name, "南北墙");
    let members: Vec<_> = joined
        .outliner_groups
        .as_ref()
        .unwrap()
        .iter()
        .filter(|g| g.parent.as_ref() == Some(root))
        .map(|g| &g.id)
        .collect();
    assert_eq!(members, vec![a, b]);
    assert_eq!(joined.objects.as_ref().unwrap().len(), 7);
    let grouped = save(&host, &joined).unwrap();
    let back = ui_command(&host, &joined, json!({"op":"undo"})).unwrap();
    assert_eq!(back.outliner_selection, Some(vec![a.clone(), b.clone()]));
    assert_eq!(save(&host, &back).unwrap(), original);
    let redo = ui_command(&host, &back, json!({"op":"redo"})).unwrap();
    assert_eq!(redo.outliner_selection, Some(vec![root.clone()]));
    assert_eq!(save(&host, &redo).unwrap(), grouped);
    let opened = host
        .run(Job::Open {
            name: "同组.fm".into(),
            bytes: grouped,
        })
        .unwrap();
    let flat = ui_command(&host, &opened, json!({"op":"explode","ids":[root]})).unwrap();
    assert_eq!(flat.selection, vec![a.clone(), b.clone()]);
    assert_eq!(save(&host, &flat).unwrap(), original);
    assert_eq!(
        flat.objects
            .as_ref()
            .unwrap()
            .iter()
            .filter(|o| o.wall.is_some())
            .count(),
        4
    );
}

fn member_component_pick(host: &Projects) -> (Snapshot, Request) {
    use serde_json::json;
    let blank = host.run(Job::New).unwrap();
    let mesh = serde_json::from_value(json!({
        "version":1, "action":"apply", "unit":"m",
        "steps":[{"op":"build_mesh","mesh":{
            "points":[[0,0,0],[1,0,0],[2,0,0],[0,1,0],[1,1,0],[2,1,0]],
            "edges":[[1,4]], "faces":[[[0,1,4,3]],[[1,2,5,4]]]
        }}]
    })).unwrap();
    let panel = host.run(job(&blank, mesh)).unwrap();
    let group = ui_command(host, &panel, json!({
        "op":"make_group", "name":"Wall", "ids":[id(&panel)]
    })).unwrap();
    let opened = host.run(Job::ChangeScope {
        session: group.session.clone(),
        base: group.revision.clone().unwrap(),
        from: vec![],
        to: vec![id(&group)],
    }).unwrap();
    let mut pick = command(&json!({
        "op":"component_make", "name":"Brick",
        "parts":{(id(&opened)):[{"kind":"face","index":0}]}
    }), opened.objects.as_deref().unwrap()).unwrap();
    pick.base = opened.revision.clone();
    (opened, pick)
}

fn bind_member_component(host: &Projects, s: &Snapshot, mut pick: Request) -> Request {
    let mut lock = host.lock().unwrap();
    let project = lock.get_mut(&s.session).unwrap();
    assert!(project.bind_scoped(&mut pick, false).unwrap());
    let [Step::ComponentMembers { path, name, selections }] = pick.steps.as_slice() else {
        panic!("missing scoped component step")
    };
    assert_eq!(path, &s.edit_ids);
    assert_eq!(name, "Brick");
    let [part] = selections.as_slice() else { panic!("expected one direct mesh") };
    assert_eq!(part.id, id(s));
    assert_eq!(part.expected.as_ref().unwrap().path, [path[0].clone(), id(s)]);
    assert_eq!(part.elements, [formo_api::Element { kind: formo_api::ElementKind::Face, index: 0 }]);
    pick
}

#[test]
fn member_component_entry_recipe_plugin_and_root_command_reject_bound_and_mixed_steps() {
    let host = Projects::default();
    let (opened, pick) = member_component_pick(&host);
    let bound = bind_member_component(&host, &opened, pick);
    assert_bound_member_rejected_at_root(&host, &opened, bound);
}

fn assert_bound_member_rejected_at_root(host: &Projects, opened: &Snapshot, bound: Request) {
    // Exit without changing the revision. Even a real current handle does
    // not entitle a document recipe or plugin to perform an editor gesture.
    let root = host.run(Job::ChangeScope {
        session: opened.session.clone(),
        base: opened.revision.clone().unwrap(),
        from: opened.edit_ids.clone(),
        to: vec![],
    }).unwrap();
    assert_eq!(root.revision, bound.base);
    let before = save(host, &root).unwrap();
    let mut mixed = bound.clone();
    mixed.steps.insert(0, Step::Rename {
        target: Target::Id { id: id(&root) },
        name: "Must not commit".into(),
    });
    for request in [bound, mixed] {
        for command in [None, Some("example.component")] {
            let mut authorized = false;
            let result = host.execute(&root.session, request.clone(), command,
                &RequestControl::default(), || {
                    authorized = true;
                    Ok((Access::OWNER, ()))
                });
            assert!(!authorized, "{command:?}");
            assert_eq!(result.err().unwrap().code, "permission");
        }
        assert!(host.run(job(&root, request)).is_err());
        let fresh = host.run(Job::Refresh(root.session.clone())).unwrap();
        assert_eq!(fresh.revision, root.revision);
        assert_eq!(fresh.history_state, root.history_state);
        assert_eq!((fresh.can_undo, fresh.can_redo), (root.can_undo, root.can_redo));
        assert_eq!(fresh.edit_ids, root.edit_ids);
        assert_eq!(fresh.selection, root.selection);
        assert_eq!(save(host, &fresh).unwrap(), before);
    }
}

#[test]
fn member_component_entry_scope_binds_once_and_rejection_preserves_the_undo_pick() {
    let host = Projects::default();
    let (opened, mut pick) = member_component_pick(&host);
    let before = save(&host, &opened).unwrap();
    let scoped = |s: &Snapshot, mut request: Request| {
        request.base = s.revision.clone();
        host.run(Job::ScopedCommand {
            session: s.session.clone(),
            path: s.edit_ids.clone(),
            request,
        })
    };
    let made = scoped(&opened, pick.clone()).unwrap();
    let child = made.outliner_groups.as_ref().unwrap().iter().find(|g| {
        g.component && g.name == "Brick" && g.parent.as_ref() == opened.edit_ids.last()
    }).unwrap();
    assert_ne!(child.id, id(&opened));
    assert_eq!(made.selection, [child.id.clone()]);
    let after = save(&host, &made).unwrap();
    let undo = scoped(&made, Request::new(Action::Undo)).unwrap();
    assert_eq!(undo.history_state, opened.history_state);
    assert!(undo.can_redo);
    assert_eq!(save(&host, &undo).unwrap(), before);
    let original = &undo.history_selection.as_ref().unwrap().geometry;
    assert!(original.whole.is_empty());
    assert_eq!(original.parts.len(), 1);
    assert_eq!(original.parts[&id(&opened)], [formo_api::Element {
        kind: formo_api::ElementKind::Face, index: 0,
    }]);

    pick.base = undo.revision.clone();
    let bound = bind_member_component(&host, &undo, pick.clone());
    assert!(scoped(&undo, bound.clone()).is_err());
    let [Step::ComponentElements { selections, .. }] = pick.steps.as_mut_slice() else {
        panic!("unexpected editor payload")
    };
    let [Step::ComponentMembers { selections: issued, .. }] = bound.steps.as_slice() else {
        unreachable!()
    };
    selections[0].expected = issued[0].expected.clone();
    assert!(scoped(&undo, pick).is_err());
    assert!(host.run(Job::ConfirmedArray {
        session: undo.session.clone(),
        path: undo.edit_ids.clone(),
        first: made.revision.clone().unwrap(),
        count: 1,
        request: bound,
    }).is_err());
    let fresh = host.run(Job::Refresh(undo.session.clone())).unwrap();
    assert_eq!(fresh.edit_ids, opened.edit_ids);
    assert_eq!(fresh.revision, undo.revision);
    assert_eq!(fresh.history_state, undo.history_state);
    assert!(fresh.can_undo && fresh.can_redo);
    assert_eq!(save(&host, &fresh).unwrap(), before);

    // Refresh does not own the user's pick. Resolve the live Undo event
    // again and check the original face rows against the same open parent.
    {
        let mut lock = host.lock().unwrap();
        let doc = &mut lock.get_mut(&undo.session).unwrap().document;
        let mut query = Request::new(Action::Query);
        query.steps.push(Step::ChangesSince {
            since: made.revision.clone().unwrap(), filter: None, limit: 2,
        });
        let reply = doc.execute(Access::READ, query);
        let [formo_api::Outcome::Changes { items, more: false, .. }] = reply.results.as_slice() else {
            panic!("missing undo journal")
        };
        let [event] = items.as_slice() else { panic!("expected only one undo") };
        assert_eq!(event.action, Action::Undo);
        let (current, ..) = doc.regroup_rows_with_annotations(event, &fresh.edit_ids).unwrap();
        assert_eq!(current.parts, original.parts);
        assert_eq!(current.whole, original.whole);
    }
    let redo = scoped(&fresh, Request::new(Action::Redo)).unwrap();
    assert_eq!(redo.history_state, made.history_state);
    assert_eq!(redo.history_selection.as_ref().unwrap().geometry.whole, made.selection);
    assert_eq!(save(&host, &redo).unwrap(), after);
}

fn member_unique_pair(host: &Projects) -> (Snapshot, Request) {
    use serde_json::json;
    let blank = host.run(Job::New).unwrap();
    let panel = ui_command(host, &blank, json!({
        "op":"rectangle", "start":[0,0,0], "end":[2,1,0], "normal":[0,0,1]
    })).unwrap();
    let owner = id(&panel);
    let component = ui_command(host, &panel, json!({
        "op":"component_make", "ids":[owner], "name":"Panel"
    })).unwrap();
    let pair = ui_command(host, &component, json!({
        "op":"move", "ids":[owner], "copy":true, "delta":[3,0,0]
    })).unwrap();
    let peer = &pair.selection[0];
    let group = ui_command(host, &pair, json!({
        "op":"make_group", "ids":[owner,peer], "name":"Wall"
    })).unwrap();
    let opened = host.run(Job::ChangeScope {
        session: group.session.clone(),
        base: group.revision.clone().unwrap(),
        from: vec![],
        to: vec![id(&group)],
    }).unwrap();
    assert_eq!(id(&opened), owner);
    let mut pick = command(&json!({
        "op":"component_unique", "ids":[peer]
    }), opened.objects.as_deref().unwrap()).unwrap();
    pick.base = opened.revision.clone();
    (opened, pick)
}

#[test]
fn member_unique_entry_only_scope_can_issue_the_bound_step() {
    let host = Projects::default();
    let (opened, pick) = member_unique_pair(&host);
    let mut bound = pick.clone();
    let before = save(&host, &opened).unwrap();
    {
        let mut lock = host.lock().unwrap();
        let project = lock.get_mut(&opened.session).unwrap();
        assert!(project.bind_scoped(&mut bound, false).unwrap());
    }
    let [Step::MakeUniqueMember { path, id, expected, name: None }] = bound.steps.as_slice() else {
        panic!("expected one bound detach without a rename")
    };
    assert_eq!(path, &opened.edit_ids);
    assert_eq!(id, &opened.objects.as_ref().unwrap()[1].id);
    assert_eq!(expected.path, [path[0].clone(), id.clone()]);
    assert!(host.run(Job::ScopedCommand {
        session: opened.session.clone(),
        path: path.clone(),
        request: bound.clone(),
    }).is_err());
    assert_eq!(save(&host, &opened).unwrap(), before);
    assert_bound_member_rejected_at_root(&host, &opened, bound);
    // The helper returned to the root without advancing the revision.
    // The old ordinary menu request no longer has the right parent.
    assert!(host.run(Job::ScopedCommand {
        session: opened.session.clone(),
        path: opened.edit_ids.clone(),
        request: pick,
    }).is_err());
    assert_eq!(save(&host, &opened).unwrap(), before);
}

#[test]
fn member_unique_entry_rejects_other_targets_and_stale_menu_without_losing_redo() {
    use formo_api::{EditTargets, ObjectEdit};
    let host = Projects::default();
    let (opened, pick) = member_unique_pair(&host);
    let before = save(&host, &opened).unwrap();
    let scoped = |request| host.run(Job::ScopedCommand {
        session: opened.session.clone(),
        path: opened.edit_ids.clone(),
        request,
    });
    let owner = Target::Id { id: id(&opened) };
    let peer = &opened.objects.as_ref().unwrap()[1].id;
    let target = Target::Id { id: peer.clone() };
    let rename = |targets, names| Step::EditObjects {
        targets: EditTargets::Items(targets),
        edit: ObjectEdit::Rename { names },
    };
    let names = vec!["Panel #2".to_owned()];
    for extra in [
        Step::MakeUnique { target: owner.clone() },
        Step::Rename { target: owner.clone(), name: "Wrong row".into() },
        rename(vec![owner.clone()], names.clone()),
        rename(vec![target.clone(), owner], vec!["Panel #2".into(), "Wrong row".into()]),
        rename(vec![target.clone()], vec!["Panel #2".into(), "Extra".into()]),
    ] {
        let mut mixed = pick.clone();
        mixed.steps.push(extra);
        assert!(scoped(mixed).is_err());
    }
    let unchanged = host.run(Job::Refresh(opened.session.clone())).unwrap();
    assert_eq!(unchanged.revision, opened.revision);
    assert_eq!(unchanged.history_state, opened.history_state);
    assert_eq!(save(&host, &unchanged).unwrap(), before);
    let mut menu = pick;
    menu.steps.push(rename(vec![target], names));
    let detached = scoped(menu.clone()).unwrap();
    assert_eq!(detached.selection, [peer.clone()]);
    assert_eq!(detached.objects.as_ref().unwrap()[1].name, "Panel #2");
    let after = save(&host, &detached).unwrap();
    let mut undo = Request::new(Action::Undo);
    undo.base = detached.revision.clone();
    let restored = scoped(undo).unwrap();
    assert_eq!(restored.history_state, opened.history_state);
    assert_eq!(restored.history_selection.as_ref().unwrap().geometry.whole, [peer.clone()]);
    assert_eq!(save(&host, &restored).unwrap(), before);
    // Same pair, parent and names, but a menu opened before Undo is stale.
    assert_ne!(restored.revision, menu.base);
    assert!(scoped(menu).is_err());
    let fresh = host.run(Job::Refresh(opened.session.clone())).unwrap();
    assert_eq!(fresh.edit_ids, opened.edit_ids);
    assert_eq!(fresh.revision, restored.revision);
    assert_eq!(fresh.history_state, restored.history_state);
    assert!(fresh.can_redo);
    let mut redo = Request::new(Action::Redo);
    redo.base = fresh.revision;
    let repeated = scoped(redo).unwrap();
    assert_eq!(repeated.history_state, detached.history_state);
    assert_eq!(repeated.history_selection.as_ref().unwrap().geometry.whole, [peer.clone()]);
    assert_eq!(save(&host, &repeated).unwrap(), after);
}

#[test]
fn member_unique_mixed_job_cannot_switch_scope_reuse_a_bound_step_or_consume_redo() {
    let host = Projects::default();
    let (opened, pick) = member_unique_pair(&host);
    let peer = opened.objects.as_ref().unwrap()[1].id.clone();
    let before = save(&host, &opened).unwrap();
    let mut bound = pick.clone();
    {
        let mut lock = host.lock().unwrap();
        let project = lock.get_mut(&opened.session).unwrap();
        assert!(project.bind_scoped(&mut bound, false).unwrap());
    }
    let scoped = |request| host.run(Job::ScopedCommand {
        session: opened.session.clone(),
        path: opened.edit_ids.clone(),
        request,
    });
    let mixed = |path, request| host.run(Job::EditWithRetainedRows {
        session: opened.session.clone(),
        request,
        rows: RetainedRows::UniqueMember {
            path,
            geometry: formo_core::model::CopiedSelection {
                whole: vec![peer.clone(), id(&opened)],
                ..Default::default()
            },
        },
    });
    // All selected components must be named targets. A partial request or
    // a pre-bound step cannot enter the selection-aware route.
    assert!(mixed(opened.edit_ids.clone(), pick.clone()).is_err());
    assert!(mixed(opened.edit_ids.clone(), bound).is_err());
    assert!(mixed(vec![], pick.clone()).is_err());
    assert!(mixed(vec![peer.clone()], pick.clone()).is_err());
    assert_eq!(save(&host, &opened).unwrap(), before);
    let detached = scoped(pick.clone()).unwrap();
    let after = save(&host, &detached).unwrap();
    let mut undo = Request::new(Action::Undo);
    undo.base = detached.revision;
    let restored = scoped(undo).unwrap();
    assert_ne!(restored.revision, pick.base);
    assert!(mixed(opened.edit_ids.clone(), pick).is_err());
    // A history request must not slip through the retained rows route.
    let mut redo = Request::new(Action::Redo);
    redo.base = restored.revision.clone();
    assert!(mixed(opened.edit_ids.clone(), redo.clone()).is_err());
    let fresh = host.run(Job::Refresh(opened.session.clone())).unwrap();
    assert!(fresh.can_redo);
    assert_eq!(fresh.revision, restored.revision);
    assert_eq!(fresh.history_state, opened.history_state);
    assert_eq!(fresh.edit_ids, opened.edit_ids);
    assert_eq!(save(&host, &fresh).unwrap(), before);
    let repeated = scoped(redo).unwrap();
    assert_eq!(save(&host, &repeated).unwrap(), after);
}

#[test]
fn member_unique_many_worker_preserves_pick_order_but_binds_only_model_order() {
    use formo_api::{EditTargets, ObjectEdit};
    let host = Projects::default();
    let (opened, mut batch) = member_unique_pair(&host);
    let original = id(&opened);
    let peer = opened.objects.as_ref().unwrap()[1].id.clone();
    let in_model_order = vec![original.clone(), peer.clone()];
    let reversed = vec![peer.clone(), original.clone()];
    let before = save(&host, &opened).unwrap();
    let target = |id: &String| Target::Id { id: id.clone() };
    batch.steps.insert(0, Step::MakeUnique { target: target(&original) });
    let retained = |request, whole| host.run(Job::EditWithRetainedRows {
        session: opened.session.clone(),
        request,
        rows: RetainedRows::UniqueMember {
            path: opened.edit_ids.clone(),
            geometry: formo_core::model::CopiedSelection { whole, ..Default::default() },
        },
    });
    let scoped = |request| host.run(Job::ScopedCommand {
        session: opened.session.clone(),
        path: opened.edit_ids.clone(),
        request,
    });
    let rename = |ids: &[String]| Step::EditObjects {
        targets: EditTargets::Items(ids.iter().map(target).collect()),
        edit: ObjectEdit::Rename {
            names: (2..).zip(ids).map(|(n, _)| format!("Panel #{n}")).collect(),
        },
    };
    assert!(scoped(batch.clone()).is_err());
    let mut wrong_order = batch.clone();
    wrong_order.steps.reverse();
    assert!(retained(wrong_order, reversed.clone()).is_err());
    assert!(retained(batch.clone(), vec![original.clone()]).is_err());
    for invalid in [&reversed[..], &[peer.clone(), peer.clone()], &opened.edit_ids[..]] {
        let mut wrong = batch.clone();
        wrong.steps.push(rename(invalid));
        assert!(retained(wrong, reversed.clone()).is_err());
    }
    let unchanged = host.run(Job::Refresh(opened.session.clone())).unwrap();
    assert_eq!(unchanged.revision, opened.revision);
    assert_eq!(save(&host, &unchanged).unwrap(), before);
    batch.steps.push(rename(&in_model_order[..1]));
    let detached = retained(batch.clone(), reversed.clone()).unwrap();
    assert_eq!(detached.selection, in_model_order);
    assert_eq!(detached.history_selection.as_ref().unwrap().geometry.whole, reversed);
    assert_eq!(detached.objects.as_ref().unwrap()[0].name, "Panel #2");
    let after = save(&host, &detached).unwrap();
    assert_ne!(before, after);
    let mut undo = Request::new(Action::Undo);
    undo.base = detached.revision;
    let restored = scoped(undo).unwrap();
    assert_eq!(restored.history_selection.as_ref().unwrap().geometry.whole, reversed);
    assert_eq!(save(&host, &restored).unwrap(), before);
    assert!(retained(batch, reversed.clone()).is_err());
    let mut redo = Request::new(Action::Redo);
    redo.base = restored.revision;
    let again = scoped(redo).unwrap();
    assert_eq!(again.history_selection.as_ref().unwrap().geometry.whole, reversed);
    assert_eq!(save(&host, &again).unwrap(), after);
}

#[test]
fn scope_input_preserves_measured_and_painted_profile_inside_group() {
    use serde_json::json;
    let host = Projects::default();
    let profile = host
        .run(Job::Open {
            name: "profile.fm".into(),
            bytes: include_bytes!("../../../../tests/data/standalone/painted-profile.fm").to_vec(),
        })
        .unwrap();
    let member = id(&profile);
    let group = ui_command(
        &host,
        &profile,
        json!({"op":"make_group","name":"Courtyard","ids":[member]}),
    )
    .unwrap();
    let path = vec![id(&group).to_owned()];
    let entered = host
        .run(Job::ChangeScope {
            session: group.session.clone(),
            base: group.revision.clone().unwrap(),
            from: vec![],
            to: path.clone(),
        })
        .unwrap();
    let before = save(&host, &entered).unwrap();
    let scoped = |scene: &Snapshot, payload: serde_json::Value| {
        let mut request = command(&payload, scene.objects.as_deref().unwrap()).unwrap();
        request.base = scene.revision.clone();
        host.run(Job::ScopedCommand {
            session: scene.session.clone(),
            path: path.clone(),
            request,
        })
    };
    let mut all = vec![json!({"kind":"face","index":0})];
    all.extend((0..14).map(|i| json!({"kind":"edge","index":i})));
    let nested = scoped(
        &entered,
        json!({"op":"make_group","id":member,"name":"Nested","elements":all}),
    )
    .unwrap();
    let bytes = save(&host, &nested).unwrap();
    let nested_scene =
        serde_json::from_slice::<serde_json::Value>(&bytes).unwrap()["scene"].clone();
    let parent = &nested_scene["groups"][0]["children"][0];
    assert_eq!(
        nested_scene["dimensions"][0]["anchors"]["a"]["path"],
        json!([path[0], parent["uid"], member])
    );
    let original = serde_json::from_slice::<serde_json::Value>(&before).unwrap()["scene"].clone();
    for key in ["materials", "layers"] {
        assert_eq!(nested_scene[key], original[key]);
    }
    assert_eq!(
        original["protos"][1]["faces"],
        nested_scene["protos"][2]["faces"]
    );
    let unwrapped = scoped(&nested, json!({"op":"undo"})).unwrap();
    assert_eq!(save(&host, &unwrapped).unwrap(), before);
    let copied = scoped(
        &unwrapped,
        json!({"op":"move","ids":[member],"copy":true,"delta":[12,0,0],
        "elements":[{"kind":"face","index":0}]}),
    )
    .unwrap();
    let copy_bytes = save(&host, &copied).unwrap();
    let scene =
        |bytes: &[u8]| serde_json::from_slice::<serde_json::Value>(bytes).unwrap()["scene"].clone();
    let a = scene(&before);
    let mut b = scene(&copy_bytes);
    let ext = b["groups"][0]["children"][0]
        .as_object_mut()
        .unwrap()
        .remove("ext")
        .unwrap();
    assert_eq!(ext["formo.topology.v1"].as_array().unwrap().len(), 1);
    for key in ["dimensions", "materials", "layers", "groups"] {
        assert_eq!(a[key], b[key], "{key}");
    }
    let faces = b["protos"][1]["faces"].as_array().unwrap();
    assert_eq!(faces.len(), 2);
    for key in ["color", "mat", "back", "layer"] {
        assert!(!faces[0][key].is_null());
        assert_eq!(faces[0][key], a["protos"][1]["faces"][0][key]);
        assert_eq!(faces[0][key], faces[1][key]);
    }
    let copy_opened = host
        .run(Job::Open {
            name: "copy.fm".into(),
            bytes: copy_bytes.clone(),
        })
        .unwrap();
    assert_eq!(save(&host, &copy_opened).unwrap(), copy_bytes);
    let restored = scoped(&copied, json!({"op":"undo"})).unwrap();
    assert_eq!(save(&host, &restored).unwrap(), before);
    let raised = scoped(
        &restored,
        json!({"op":"push_pull","id":member,"region":0,"height":0.25,"keep_base":false}),
    )
    .unwrap();
    let after = save(&host, &raised).unwrap();
    assert!(revise_pull(&host, &raised, &[], 0.375).is_err());
    let revised = revise_pull(&host, &raised, &path, 0.375).unwrap();
    assert_ne!(save(&host, &revised).unwrap(), after);
    let raised = revise_pull(&host, &revised, &path, 0.25).unwrap();
    assert_eq!(save(&host, &raised).unwrap(), after);
    let undo = scoped(&raised, json!({"op":"undo"})).unwrap();
    assert_eq!(save(&host, &undo).unwrap(), before);
    let redo = scoped(&undo, json!({"op":"redo"})).unwrap();
    assert_eq!(save(&host, &redo).unwrap(), after);
    let reopened = host
        .run(Job::Open {
            name: "courtyard.fm".into(),
            bytes: after.clone(),
        })
        .unwrap();
    let scene =
        |bytes: &[u8]| serde_json::from_slice::<serde_json::Value>(bytes).unwrap()["scene"].clone();
    let old = scene(&before);
    let new = scene(&after);
    for key in ["dimensions", "materials", "layers"] {
        assert_eq!(new[key], old[key], "{key}");
    }
    assert_eq!(
        new["dimensions"][0]["anchors"]["a"]["path"],
        json!([path[0], member])
    );
    for snapshot in [&raised, &reopened] {
        let mesh = snapshot.mesh.as_ref().unwrap();
        assert_eq!(mesh.edges.len(), 42);
        for tri in &mesh.triangles {
            let base = tri.points.iter().all(|p| p[2] == 3.);
            assert_eq!(
                tri.color,
                if base {
                    [51, 102, 32, 255]
                } else {
                    [76, 128, 178, 255]
                }
            );
        }
    }
}

#[test]
fn pulling_a_two_sided_measured_profile_in_either_direction_is_one_edit() {
    use serde_json::json;
    for height in [-0.25, 0.25] {
        let host = Projects::default();
        let profile = host
            .run(Job::Open {
                name: "双天井.fm".into(),
                bytes: include_bytes!("../../../../tests/data/standalone/painted-profile.fm")
                    .to_vec(),
            })
            .unwrap();
        let object = &profile.objects.as_ref().unwrap()[0];
        assert!(object.can_extrude());
        let source = save(&host, &profile).unwrap();
        let raised = ui_command(
            &host,
            &profile,
            json!({"op":"push_pull","id":object.id,"height":height,"keep_base":false}),
        )
        .unwrap();
        assert_eq!(id(&raised), object.id);
        let direct = save(&host, &raised).unwrap();
        let reverse = revise_pull(&host, &raised, &[], -0.5).unwrap();
        assert!(revise_pull(&host, &raised, &[], 0.75).is_err());
        let raised = revise_pull(&host, &reverse, &[], f64::from(height)).unwrap();
        let model = save(&host, &raised).unwrap();
        assert_eq!(model, direct);
        let reopened = host
            .run(Job::Open {
                name: "实体.fm".into(),
                bytes: model.clone(),
            })
            .unwrap();
        for snapshot in [&raised, &reopened] {
            let view = snapshot.mesh.as_ref().unwrap();
            assert_eq!(view.edges.len(), 42);
            let mut counts = [0; 3];
            for tri in &view.triangles {
                let [a, b, c] = tri.points;
                let fixed = tri.points.iter().all(|p| p[2] == 3.);
                let moved = tri.points.iter().all(|p| p[2] == 3. + height);
                let expected = if fixed && height > 0. {
                    [51, 102, 32, 255]
                } else {
                    [76, 128, 178, 255]
                };
                assert_eq!(tri.color, expected);
                assert_eq!(tri.object.as_ref(), Some(&object.id));
                if moved || fixed {
                    let normal_z = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
                    assert_eq!(normal_z * height > 0., moved);
                }
                counts[if fixed {
                    0
                } else if moved {
                    1
                } else {
                    2
                }] += 1;
            }
            assert_eq!(counts, [16, 16, 28]);
            let data: serde_json::Value =
                serde_json::from_slice(&save(&host, snapshot).unwrap()).unwrap();
            let dim = &data["scene"]["dimensions"][0];
            assert_eq!(dim["a"], json!([1., -2., 3.]));
            assert_eq!(dim["b"], json!([9., -2., 3.]));
            for key in ["a", "b"] {
                assert_eq!(dim["anchors"][key]["path"], json!([object.id]));
            }
        }
        let undo = ui_command(&host, &raised, json!({"op":"undo"})).unwrap();
        assert!(!undo.can_undo && undo.can_redo);
        assert_eq!(save(&host, &undo).unwrap(), source);
        let redo = ui_command(&host, &undo, json!({"op":"redo"})).unwrap();
        assert_eq!(save(&host, &redo).unwrap(), model);
    }
}

#[test]
fn offset_and_pull_use_the_picked_face_and_the_observed_revision() {
    use serde_json::json;
    for (distance, band) in [(0.2, 0), (-0.2, 1)] {
        let host = Projects::default();
        let blank = host.run(Job::New).unwrap();
        let slab = ui_command(
            &host,
            &blank,
            json!({"op":"rectangle","start":[0.,0.,0.],"end":[8.,6.,0.],"normal":[0.,0.,1.]}),
        )
        .unwrap();
        let uid = id(&slab);
        let offset = json!({"op":"offset","id":uid,"distance":distance});
        let original = save(&host, &slab).unwrap();
        assert!(ui_command(&host, &slab, json!({"op":"offset","id":uid,"distance":3.})).is_err());
        assert_eq!(save(&host, &slab).unwrap(), original);
        let banded = ui_command(&host, &slab, offset.clone()).unwrap();
        assert_eq!(banded.selection, std::slice::from_ref(&uid));
        assert_eq!(banded.mesh.as_ref().unwrap().edges.len(), 8);
        assert!(ui_command(&host, &slab, offset).is_err());
        let file = save(&host, &banded).unwrap();
        assert_eq!(file, save(&host, &banded).unwrap());
        let flat = ui_command(&host, &banded, json!({"op":"undo"})).unwrap();
        assert_eq!(save(&host, &flat).unwrap(), original);
        let redo = ui_command(&host, &flat, json!({"op":"redo"})).unwrap();
        assert_eq!(save(&host, &redo).unwrap(), file);
        host.close(&redo.session);
        let loaded = host
            .run(Job::Open {
                name: "墙带.fm".into(),
                bytes: file.clone(),
            })
            .unwrap();
        assert!(!loaded.objects.as_ref().unwrap()[0].can_extrude());
        for (face, keep, edges) in [
            (band, false, 24),
            (1 - band, false, 16),
            (1 - band, true, 16),
        ] {
            let start = host.run(Job::Refresh(loaded.session.clone())).unwrap();
            let pull =
                json!({"op":"push_pull","id":uid,"region":face,"height":3.,"keep_base":keep});
            let raised = ui_command(&host, &start, pull.clone()).unwrap();
            assert_eq!(id(&raised), uid);
            assert_eq!(raised.selection, std::slice::from_ref(&uid));
            assert_eq!(raised.mesh.as_ref().unwrap().edges.len(), edges);
            assert!(ui_command(&host, &start, pull).is_err());
            let result = save(&host, &raised).unwrap();
            let changed = revise_pull(&host, &raised, &[], 1.5).unwrap();
            assert_ne!(save(&host, &changed).unwrap(), result);
            let raised = revise_pull(&host, &changed, &[], 3.).unwrap();
            assert_eq!(save(&host, &raised).unwrap(), result);
            let undo = ui_command(&host, &raised, json!({"op":"undo"})).unwrap();
            assert_eq!(save(&host, &undo).unwrap(), file);
            let redo = ui_command(&host, &undo, json!({"op":"redo"})).unwrap();
            assert_eq!(save(&host, &redo).unwrap(), result);
            ui_command(&host, &redo, json!({"op":"undo"})).unwrap();
        }
    }
}

#[test]
fn reopen_an_explicit_sloped_face_and_offset_in_its_own_plane() {
    let host = Projects::default();
    let empty = host.run(Job::New).unwrap();
    let request = serde_json::from_value(serde_json::json!({
    "version":1,"action":"apply","unit":"mm","steps":[
      {"op":"define_material","name":"陶土","rgb":[188,75,35]},
      {"op":"build_mesh","mesh":{"points":[[0,0,0],[5000,12000,0],[5000,12000,3000],[0,0,3000]],
         "faces":[[[0,1,2,3]]]},"attributes":{"faces":[{"face":0,"material":"陶土"}]}}
    ]}))
    .unwrap();
    let saved = host.run(job(&empty, request)).unwrap();
    let bytes = save(&host, &saved).unwrap();
    host.close(&saved.session);
    let panel = host
        .run(Job::Open {
            name: "斜墙.fm".into(),
            bytes: bytes.clone(),
        })
        .unwrap();
    assert!(!panel.objects.as_ref().unwrap()[0].can_extrude());
    let uid = id(&panel);
    let split = ui_command(
        &host,
        &panel,
        serde_json::json!({"op":"offset","id":uid,"distance":0.2}),
    )
    .unwrap();
    assert_eq!(split.mesh.as_ref().unwrap().edges.len(), 8);
    let raised = ui_command(
        &host,
        &split,
        serde_json::json!({
        "op":"push_pull","id":uid,"region":0,"keep_base":false,"height":1.3}),
    )
    .unwrap();
    let render = raised.mesh.as_ref().unwrap();
    assert_eq!(render.edges.len(), 24);
    assert!(
        render
            .triangles
            .iter()
            .all(|tri| tri.color == [188, 75, 35, 255])
    );
    let flat = ui_command(&host, &raised, serde_json::json!({"op":"undo"})).unwrap();
    let original = ui_command(&host, &flat, serde_json::json!({"op":"undo"})).unwrap();
    assert_eq!(save(&host, &original).unwrap(), bytes);
}

#[test]
fn perimeter_recipe_and_the_window_build_the_same_shared_graph() {
    let host = Projects::default();
    let empty = host.run(Job::New).unwrap();
    let request = serde_json::from_str(include_str!(
        "../../../../examples/model/perimeter-walls.json"
    ))
    .unwrap();
    let model = host.run(job(&empty, request)).unwrap();
    assert_eq!(model.mesh.as_ref().unwrap().edges.len(), 24);
    let saved = save(&host, &model).unwrap();
    let reopened = host
        .run(Job::Open {
            name: "墙与地面.fm".into(),
            bytes: saved.clone(),
        })
        .unwrap();
    assert_eq!(save(&host, &reopened).unwrap(), saved);
    assert_eq!(
        reopened.objects.as_ref().unwrap()[0].bounds,
        Some([[0., 0., 0.], [8., 6., 3.]])
    );
    let undo = host.run(job(&model, Request::new(Action::Undo))).unwrap();
    assert!(undo.objects.as_ref().unwrap().is_empty());
    let base = ui_command(
        &host,
        &undo,
        serde_json::json!({
        "op":"rectangle","start":[0.,0.,0.],"end":[8.,6.,0.],"normal":[0.,0.,1.]}),
    )
    .unwrap();
    let uid = id(&base);
    let band = ui_command(
        &host,
        &base,
        serde_json::json!({"op":"offset","id":uid,"distance":0.2}),
    )
    .unwrap();
    let hand = ui_command(
        &host,
        &band,
        serde_json::json!({
        "op":"push_pull","id":uid,"region":0,"height":3.,"keep_base":false}),
    )
    .unwrap();
    let a = hand.mesh.unwrap();
    let b = reopened.mesh.unwrap();
    assert!(
        a.edges
            .iter()
            .map(|e| e.points)
            .eq(b.edges.iter().map(|e| e.points))
    );
    assert!(
        a.triangles
            .iter()
            .map(|t| t.points)
            .eq(b.triangles.iter().map(|t| t.points))
    );
}

#[test]
fn drawn_gable_matches_the_recipe_and_uses_local_eye_and_revision() {
    use serde_json::json;
    let host = Projects::default();
    let blank = host.run(Job::New).unwrap();
    let request =
        serde_json::from_str(include_str!("../../../../examples/model/drawn-gable.json")).unwrap();
    let expected = host.run(job(&blank, request)).unwrap().mesh.unwrap();
    let zero = host.run(Job::New).unwrap();
    let origin = [0., 10., 0.];
    let first = ui_command(
        &host,
        &zero,
        json!({"op":"line","start":origin,"end":[8,10,0]}),
    )
    .unwrap();
    let uid = id(&first);
    let add =
        |point: [f64; 3]| json!({"op":"line","id":uid,"origin":origin,"end":point,"close":false});
    let corner = ui_command(&host, &first, add([8., 10., 3.])).unwrap();
    let saved = save(&host, &corner).unwrap();
    assert!(ui_command(&host, &first, add([4., 10., 4.6])).is_err());
    assert!(ui_command(&host, &corner, add([8., 10., 0.])).is_err());
    assert_eq!(save(&host, &corner).unwrap(), saved);
    host.close(&corner.session);
    let opened = host
        .run(Job::Open {
            name: "折线.fm".into(),
            bytes: saved,
        })
        .unwrap();
    let peak = ui_command(&host, &opened, add([4., 10., 4.6])).unwrap();
    let last = ui_command(&host, &peak, add([0., 10., 3.])).unwrap();
    let closed = ui_command(
        &host,
        &last,
        json!({
            "op":"line","id":uid,"origin":origin,"eye":[4,5,1.5],"close":true
        }),
    )
    .unwrap();
    assert_eq!(closed.selection, std::slice::from_ref(&uid));
    let gable = ui_command(
        &host,
        &closed,
        json!({
            "op":"push_pull","id":uid,"region":0,"height":-0.2,"keep_base":false
        }),
    )
    .unwrap();
    assert_eq!(id(&gable), uid);
    let before = save(&host, &gable).unwrap();
    let back = ui_command(&host, &gable, json!({"op":"undo"})).unwrap();
    assert_eq!(back.mesh.as_ref().unwrap().edges.len(), 5);
    let redo = ui_command(&host, &back, json!({"op":"redo"})).unwrap();
    assert_eq!(save(&host, &redo).unwrap(), before);
    let actual = redo.mesh.unwrap();
    assert!(
        actual
            .edges
            .iter()
            .map(|e| e.points)
            .eq(expected.edges.iter().map(|e| e.points))
    );
    assert!(
        actual
            .triangles
            .iter()
            .map(|t| t.points)
            .eq(expected.triangles.iter().map(|t| t.points))
    );
}

#[test]
fn drawn_endpoints_require_accurate_world_and_local_positions() {
    use serde_json::json;
    let host = Projects::default();
    let blank = host.run(Job::New).unwrap();
    let origin = [-2048., 0., 0.];
    let first = |y: f64, x: f64| json!({"op":"line","start":origin,"end":[x,y,0]});
    let original = save(&host, &blank).unwrap();
    let fails = |state, op| matches!(ui_command(&host,state,op), Err(e) if e.contains("精度"));
    assert!(fails(&blank, first(0., 0.00011)));
    assert_eq!(save(&host, &blank).unwrap(), original);
    let step = ui_command(&host, &blank, first(1., -2048.)).unwrap();
    let once = save(&host, &step).unwrap();
    assert!(fails(
        &step,
        json!({
            "op":"line","id":id(&step),"origin":origin,"end":[0.00011,2.,0.],"close":false
        })
    ));
    assert_eq!(save(&host, &step).unwrap(), once);
    assert!(
        ui_command(&host, &step, json!({"op":"undo"}))
            .unwrap()
            .objects
            .unwrap()
            .is_empty()
    );
}

#[test]
fn drawing_beyond_the_lineage_window_retains_every_edge_and_can_reopen() {
    use serde_json::json;
    const N: usize = 96;
    let host = Projects::default();
    let blank = host.run(Job::New).unwrap();
    let origin = [0., 0., 0.];
    let vertex = |i: usize| {
        let (y, x) = (std::f64::consts::TAU * (i as f64 / N as f64)).sin_cos();
        [4. * (x - 1.), 4. * y, 0.]
    };
    #[cfg(feature = "qa-benchmark")]
    let start = std::time::Instant::now();
    let mut state = ui_command(
        &host,
        &blank,
        json!({"op":"line","start":origin,"end":vertex(1)}),
    )
    .unwrap();
    let uid = id(&state);
    for i in 2..N {
        state = ui_command(
            &host,
            &state,
            json!({
                "op":"line","id":uid,"origin":origin,"end":vertex(i),"close":false
            }),
        )
        .unwrap();
    }
    let face = ui_command(
        &host,
        &state,
        json!({
            "op":"line","id":uid,"origin":origin,"close":true,"eye":[0,0,5]
        }),
    )
    .unwrap();
    let saved = save(&host, &face).unwrap();
    #[cfg(feature = "qa-benchmark")]
    let ns = start.elapsed().as_nanos();
    let reopened = host
        .run(Job::Open {
            name: "长轮廓.fm".into(),
            bytes: saved.clone(),
        })
        .unwrap();
    let mesh = reopened.mesh.as_ref().unwrap();
    assert_eq!(mesh.edges.len(), N);
    assert_eq!(mesh.triangles.len(), N - 2);
    assert_eq!(id(&reopened), uid);
    assert_eq!(save(&host, &reopened).unwrap(), saved);
    #[cfg(feature = "qa-benchmark")]
    eprintln!("native_draw_96_and_encode_ns={ns}");
}

#[test]
fn an_editor_path_handle_cannot_authorize_a_recipe_or_survive_a_history_change() {
    use serde_json::json;
    let host = Projects::default();
    let blank = host.run(Job::New).unwrap();
    let segment = ui_command(
        &host,
        &blank,
        json!({"op":"line","start":[0,0,0],"end":[1,0,0]}),
    )
    .unwrap();
    let uid = id(&segment);
    let next = ui_command(
        &host,
        &segment,
        json!({
            "op":"line","id":uid,"origin":[0,0,0],"close":false,"end":[1,1,0]
        }),
    )
    .unwrap();
    let latest = || host.lock().unwrap()[&next.session].last_edit.clone();
    let (revision, handle) = latest().unwrap();
    assert_eq!(Some(&revision), next.revision.as_ref());
    assert_eq!(handle.path, std::slice::from_ref(&uid));
    let close = json!({"op":"line","id":uid,"origin":[0,0,0],"close":true,"eye":[1,1,1]});
    let mut missing = command(&close, next.objects.as_deref().unwrap()).unwrap();
    missing.base = next.revision.clone();
    let submit = |request, access| {
        host.execute(
            &next.session,
            request,
            None,
            &RequestControl::default(),
            || Ok((access, ())),
        )
        .unwrap()
    };
    let denied = submit(missing.clone(), Access::READ);
    assert_eq!(denied.error.unwrap().code, "permission");
    let unbound = submit(missing, Access::OWNER);
    assert_eq!(unbound.error.unwrap().code, "conflict");
    assert_eq!(unbound.revision, revision);
    assert!(unbound.events.is_empty() && latest().is_some());
    let mut undo = Request::new(Action::Undo);
    undo.base = Some(revision);
    assert!(submit(undo, Access::OWNER).ok);
    assert!(latest().is_none());
    assert!(ui_command(&host, &next, close).is_err());
    let refreshed = host.run(Job::Refresh(next.session.clone())).unwrap();
    assert_eq!(refreshed.mesh.unwrap().edges.len(), 1);
}

#[test]
fn cut_uses_original_directed_edges_from_one_observed_drawing() {
    use formo_api::SnapFeature::{Edge, Midpoint, Vertex};
    use serde_json::json;
    for (ends, n) in [
        ([([2., 0., 0.], Midpoint), ([2., 2., 0.], Midpoint)], 7),
        ([([0., 0., 0.], Vertex), ([2., 2., 0.], Midpoint)], 6),
        ([([3., 2., 0.], Edge), ([0., 2., 0.], Vertex)], 0),
        ([([3., 2., 0.], Edge), ([4., 0., 0.], Vertex)], 6),
        ([([2., 2., 0.], Vertex), ([4., 0., 0.], Vertex)], 0),
        ([([2., 1.999, 0.], Edge), ([4., 0., 0.], Vertex)], 0),
        ([([0., 0., 0.], Vertex), ([4., 2., 0.], Vertex)], 5),
    ] {
        let host = Projects::default();
        let blank = host.run(Job::New).unwrap();
        let panel = ui_command(
            &host,
            &blank,
            json!({"op":"rectangle","start":[0.,0.,0.],"end":[4.,2.,0.],"normal":[0.,0.,1.]}),
        )
        .unwrap();
        let uid = id(&panel);
        let old = save(&host, &panel).unwrap();
        let cut = || Job::CutFace {
            path:vec![],
            session: panel.session.clone(),
            base: panel.revision.clone().unwrap(),
            id: uid.clone(),
            faces: vec![0],
            ends,
        };
        let result = host.run(cut());
        if n == 0 {
            assert!(result.is_err());
            assert_eq!(save(&host, &panel).unwrap(), old);
            continue;
        }
        let split = result.unwrap();
        assert_eq!(split.selection, std::slice::from_ref(&uid));
        assert_eq!(split.mesh.as_ref().unwrap().edges.len(), n);
        let file = save(&host, &split).unwrap();
        assert!(host.run(cut()).is_err());
        let undone = ui_command(&host, &split, json!({"op":"undo"})).unwrap();
        assert_eq!(save(&host, &undone).unwrap(), old);
        // Undo revives the same graph, not the cancelled interaction.
        assert!(host.run(cut()).is_err());
        let redo = ui_command(&host, &undone, json!({"op":"redo"})).unwrap();
        assert_eq!(save(&host, &redo).unwrap(), file);
        host.close(&redo.session);
        let reopened = host
            .run(Job::Open {
                name: "分割.fm".into(),
                bytes: file.clone(),
            })
            .unwrap();
        assert_eq!(save(&host, &reopened).unwrap(), file);
        assert_eq!(reopened.mesh.as_ref().unwrap().edges.len(), n);
        assert!(host.run(cut()).is_err());
    }
}

#[test]
fn cut_prepared_before_an_intervening_edit_cannot_commit() {
    use formo_api::SnapFeature::Midpoint;
    use serde_json::json;
    let host = Projects::default();
    let blank = host.run(Job::New).unwrap();
    let panel = ui_command(
        &host,
        &blank,
        json!({"op":"rectangle","start":[0.,0.,0.],"end":[4.,2.,0.],"normal":[0.,0.,1.]}),
    )
    .unwrap();
    let request = commands::cut_request(
        &host,
        &panel.session,
        &[],
        panel.revision.clone().unwrap(),
        id(&panel),
        &[0],
        [([2., 0., 0.], Midpoint), ([2., 2., 0.], Midpoint)],
    )
    .unwrap();
    let moved = ui_command(
        &host,
        &panel,
        json!({"op":"offset","id":id(&panel),"distance":0.2}),
    )
    .unwrap();
    let before = save(&host, &moved).unwrap();
    assert!(
        host.run(Job::Command {
            session: panel.session.clone(),
            request
        })
        .is_err()
    );
    assert_eq!(save(&host, &moved).unwrap(), before);
}

#[test]
fn opening_uses_the_exact_rotated_or_reflected_placement_and_rejects_old_picks() {
    use serde_json::json;
    for mirror in [true, false] {
        let host = Projects::default();
        let blank = host.run(Job::New).unwrap();
        let mut steps = vec![
            json!({"op":"rectangle","size":[4.,0.2],"as":"foot"}),
            json!({"op":"extrude","target":{"ref":"foot"},"height":3.}),
            json!({"op":"rotate","axis":"z","degrees":90,"target":{"ref":"foot"}}),
        ];
        if mirror {
            steps.push(json!({"op":"mirror","axis":"y","target":{"ref":"foot"},"at":0.}));
        }
        steps.push(json!({"op":"translate","target":{"ref":"foot"},"delta":[3.,-1.,1.]}));
        let request =
            serde_json::from_value(json!({"version":1,"unit":"m","action":"apply","steps":steps}))
                .unwrap();
        let block = host.run(job(&blank, request)).unwrap();
        let uid = id(&block);
        let sign = if mirror { -1. } else { 1. };
        let inset = json!({"op":"inset_rectangle","id":uid,"face":2,
            "corners":[[3.,-1.+sign*1.4,1.9],[3.,-1.+sign*2.6,1.9],
                [3.,-1.+sign*2.6,3.4],[3.,-1.+sign*1.4,3.4]]});
        let panel = ui_command(&host, &block, inset.clone()).unwrap();
        let reopen = |current: &Snapshot| {
            let bytes = save(&host, current).unwrap();
            host.close(&current.session);
            let restored = host
                .run(Job::Open {
                    name: "洞口.fm".into(),
                    bytes: bytes.clone(),
                })
                .unwrap();
            assert!(!restored.can_undo);
            assert_eq!(id(&restored), uid);
            assert_eq!(save(&host, &restored).unwrap(), bytes);
            restored
        };
        let panel = reopen(&panel);
        let pull = json!({"op":"push_pull","id":uid,"region":6,"height":-0.2,"keep_base":false});
        let mut short = pull.clone();
        // A recess is valid now, but a remaining 0.06 mm sliver is not.
        short["height"] = json!(-0.19994);
        let original = save(&host, &panel).unwrap();
        assert!(ui_command(&host, &panel, short).is_err());
        assert_eq!(save(&host, &panel).unwrap(), original);
        short = pull.clone();
        short["height"] = json!(-0.19);
        let recessed = reopen(&ui_command(&host, &panel, short).unwrap());
        let mut finish = pull.clone();
        finish["height"] = json!(-0.01);
        let pierced = ui_command(&host, &recessed, finish.clone()).unwrap();
        assert!(ui_command(&host, &recessed, finish).is_err());
        let pierced = reopen(&pierced);
        let initial = save(&host, &pierced).unwrap();
        assert!(ui_command(&host, &pierced, inset).is_err());
        assert_eq!(save(&host, &pierced).unwrap(), initial);
        let move_edge = json!({"op":"move_opening_edge","id":uid,"edge":13,"distance":0.3});
        let moved = ui_command(&host, &pierced, move_edge.clone()).unwrap();
        assert_eq!(moved.selection, std::slice::from_ref(&uid));
        let check = save(&host, &moved).unwrap();
        let undo = ui_command(&host, &moved, json!({"op":"undo"})).unwrap();
        assert_eq!(save(&host, &undo).unwrap(), initial);
        assert!(ui_command(&host, &pierced, move_edge).is_err());
        let redo = ui_command(&host, &undo, json!({"op":"redo"})).unwrap();
        assert_eq!(save(&host, &redo).unwrap(), check);
        let again = reopen(&redo);
        let scene = again.mesh.unwrap();
        assert_eq!(scene.edges.len(), 24);
        for x in [3., 2.8] {
            for z in [1.9, 3.4] {
                let expected = [x, (-1. + sign * 2.9) as f32, z];
                assert!(
                    scene
                        .edges
                        .iter()
                        .flat_map(|e| e.points)
                        .any(|p| (0..3).all(|k| (p[k] - expected[k]).abs() < 0.00005)),
                    "missing {expected:?}"
                );
            }
        }
    }
}

#[test]
fn cut_nonzero_face_with_shared_edges_and_off_face_vertex_snaps() {
    use formo_api::SnapFeature::{Midpoint, Vertex};
    let fixture = include_str!("../../../../tests/data/standalone/sloped-section.json");
    for (ends, counts) in [
        (
            [([0., 0., 0.], Vertex), ([4., 1.5, 0.75], Midpoint)],
            [8, 10, 3],
        ),
        (
            [([2., 0., 0.], Midpoint), ([2., 3., 1.5], Midpoint)],
            [9, 11, 3],
        ),
    ] {
        let projects = Projects::default();
        let blank = projects.run(Job::New).unwrap();
        let before = projects
            .run(job(&blank, serde_json::from_str(fixture).unwrap()))
            .unwrap();
        let original = save(&projects, &before).unwrap();
        let uid = id(&before);
        let cut = |faces| Job::CutFace {
            path:vec![],
            session: before.session.clone(),
            base: before.revision.clone().unwrap(),
            id: uid.clone(),
            faces,
            ends,
        };
        assert!(projects.run(cut(vec![0])).is_err());
        assert_eq!(save(&projects, &before).unwrap(), original);
        assert!(projects.run(cut(vec![0, 1])).is_err());
        let after = projects.run(cut(vec![1])).unwrap();
        assert_eq!(after.selection, std::slice::from_ref(&uid));
        let bytes = save(&projects, &after).unwrap();
        let doc = Document::from_fm(&bytes).unwrap();
        let drawing = doc
            .drawing(&mut formo_core::model::display::DrawingCache::default())
            .unwrap();
        let mesh = &drawing.definitions[0];
        assert_eq!(
            [mesh.points().len(), mesh.edges().len(), mesh.face_count()],
            counts
        );
        assert_eq!(
            mesh.face_loops(0).next().unwrap().len(),
            if ends[0].1 == Vertex { 4 } else { 5 }
        );
        assert!(projects.run(cut(vec![1])).is_err());
        let undo = ui_command(&projects, &after, serde_json::json!({"op":"undo"})).unwrap();
        assert_eq!(save(&projects, &undo).unwrap(), original);
        let redo = ui_command(&projects, &undo, serde_json::json!({"op":"redo"})).unwrap();
        assert_eq!(save(&projects, &redo).unwrap(), bytes);
        projects.close(&redo.session);
        let next = projects
            .run(Job::Open {
                name: "斜面分割.fm".into(),
                bytes: bytes.clone(),
            })
            .unwrap();
        assert_eq!(save(&projects, &next).unwrap(), bytes);
    }
}

#[test]
fn cut_joins_loose_wires_in_one_scope_using_the_same_issued_request() {
    use formo_api::SnapFeature::Midpoint;
    let projects = Projects::default();
    let blank = projects.run(Job::New).unwrap();
    let fixture = include_str!("../../../../examples/model/join-wires.json");
    let before = projects
        .run(job(&blank, serde_json::from_str(fixture).unwrap()))
        .unwrap();
    let original = save(&projects, &before).unwrap();
    let uid = id(&before);
    let after = projects
        .run(Job::CutFace {
            path:vec![],
            session: before.session.clone(),
            base: before.revision.clone().unwrap(),
            id: uid.clone(),
            faces: vec![1],
            ends: [([2., 0., 0.], Midpoint), ([2., 3., 1.5], Midpoint)],
        })
        .unwrap();
    assert_eq!(after.selection, std::slice::from_ref(&uid));
    let bytes = save(&projects, &after).unwrap();
    let doc = Document::from_fm(&bytes).unwrap();
    let drawing = doc
        .drawing(&mut formo_core::model::display::DrawingCache::default())
        .unwrap();
    let mesh = &drawing.definitions[0];
    assert_eq!(
        [mesh.points().len(), mesh.edges().len(), mesh.face_count()],
        [16, 18, 3]
    );
    for (face, corners) in [(0, 5), (1, 8), (2, 8)] {
        assert_eq!(mesh.face_loops(face).next().unwrap().len(), corners);
    }
    let undo = ui_command(&projects, &after, serde_json::json!({"op":"undo"})).unwrap();
    assert_eq!(save(&projects, &undo).unwrap(), original);
    let redo = ui_command(&projects, &undo, serde_json::json!({"op":"redo"})).unwrap();
    assert_eq!(save(&projects, &redo).unwrap(), bytes);
}

#[test]
fn stroke_on_a_reopened_sloping_face_binds_locally_and_pulls_as_one_panel() {
    use serde_json::json;
    let host = Projects::default();
    let mut example: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../examples/model/raised-profile.json"
    ))
    .unwrap();
    let mut steps = std::mem::take(example["steps"].as_array_mut().unwrap());
    // Local X runs along world -Y after the rotation and reflection.
    let mut world = steps[1]["edit"]["points"].clone();
    for point in world.as_array_mut().unwrap() {
        let x = point[0].as_f64().unwrap() / 1000.;
        let y = point[1].as_f64().unwrap() / 1000.;
        let z = point[2].as_f64().unwrap() / 1000.;
        *point = json!([10. - y, 6. - x, z - 1.]);
    }
    example["steps"] = json!([
        steps.remove(0),
        {"op":"rotate","axis":"z","degrees":90,"target":{"ref":"panel"}},
        {"op":"mirror","axis":"y","target":{"ref":"panel"},"at":0.},
        {"op":"translate","target":{"ref":"panel"},"delta":[10000,6000,-1000]}
    ]);
    let scene = host
        .run(job(
            &host.run(Job::New).unwrap(),
            serde_json::from_value(example).unwrap(),
        ))
        .unwrap();
    let bytes = save(&host, &scene).unwrap();
    host.close(&scene.session);
    let original = host
        .run(Job::Open {
            name: "镜像斜板.fm".into(),
            bytes: bytes.clone(),
        })
        .unwrap();
    let uid = id(&original);
    let draw = json!({"op":"inset_loop","id":uid,"face":0,"points":world});
    let mut off_plane = draw.clone();
    off_plane["points"][3][2] = json!(0.001);
    assert!(ui_command(&host, &original, off_plane).is_err());
    assert_eq!(save(&host, &original).unwrap(), bytes);
    let divided = ui_command(&host, &original, draw.clone()).unwrap();
    assert_eq!(divided.selection, std::slice::from_ref(&uid));
    let mesh = divided.mesh.as_ref().unwrap();
    assert_eq!(mesh.edges.len(), 10);
    assert!(!mesh.triangles.is_empty());
    let split = save(&host, &divided).unwrap();
    let undo = ui_command(&host, &divided, json!({"op":"undo"})).unwrap();
    assert_eq!(save(&host, &undo).unwrap(), bytes);
    assert!(ui_command(&host, &original, draw).is_err());
    let redo = ui_command(&host, &undo, json!({"op":"redo"})).unwrap();
    assert_eq!(save(&host, &redo).unwrap(), split);
    let raised = ui_command(
        &host,
        &redo,
        json!({"op":"push_pull","id":uid,"region":1,"height":0.3,"keep_base":false}),
    )
    .unwrap();
    assert_eq!(raised.mesh.as_ref().unwrap().edges.len(), 22);
    let file = save(&host, &raised).unwrap();
    host.close(&raised.session);
    let reopened = host
        .run(Job::Open {
            name: "凹轮廓.fm".into(),
            bytes: file.clone(),
        })
        .unwrap();
    assert_eq!(id(&reopened), uid);
    assert_eq!(save(&host, &reopened).unwrap(), file);
}
