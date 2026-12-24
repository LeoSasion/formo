// SPDX-License-Identifier: GPL-3.0-or-later
//! A quarter turn with pointer motion after release, then Q copy,
//! numeric turn and pull, and a further local cut after opening the FM.
use super::super::Action;
use super::*;
use formo_core::model::Access;

const SCALE: &str = "scale.fm";
const LEFT_EDGE: [f32; 3] = [2., 4.525, 2.3];
const RIGHT_FACE: [f32; 3] = [6., 4.125, 2.];
const PANEL: [f32; 3] = [3.2, 3.7, 2.];
const BOUNDARY: &str = "plane-boundary.fm";
const PLANE: &str = "work-plane.fm";
const SLOPE: &str = "slope.fm";
const NAME: &str = "oblique.fm";
const MID: [f32; 3] = [2., 0.866_025_4, 0.5];
const ORIGIN: [f32; 3] = [0.; 3];
const ARM: [f32; 3] = [4., 0., 0.];
const INSIDE: [f32; 3] = [-0.81, 4.4, 0.4];

#[derive(Clone, Copy, Debug)]
enum Input {
    Open,
    OpenSlope,
    OpenPlane,
    OpenBoundary,
    OpenScale,
    Hover([f32; 3]),
    Close,
    Back,
    Pick([f32; 3]),
    ReleaseThenMove([f32; 3]),
    Key(Key),
    Connected,
    Ctrl(Key),
    Seam(f64),
    Fit,
    TapCtrl,
    Text(&'static str),
    Check(usize),
}

use Input::{
    Back, Check, Close, Ctrl, Fit, Hover, Key as Press, Open, OpenBoundary, OpenPlane, OpenScale,
    OpenSlope, Pick, ReleaseThenMove, TapCtrl, Text,
};
const PLAN: &[Input] = &[
    Open,
    Ctrl(Key::Num1),
    Fit,
    Press(Key::Space),
    Pick([2., 1., 0.]),
    Input::Connected,
    Check(0),
    Press(Key::Q),
    Press(Key::ArrowUp),
    Pick(ORIGIN),
    ReleaseThenMove(ARM),
    ReleaseThenMove([0., 2., 0.]),
    Check(1),
    Ctrl(Key::Z),
    Check(0),
    Press(Key::Q),
    // Keep the copy clear of the source so the two placements remain independent.
    Pick([-0.25, 2., 0.]),
    Pick([4., 2., 0.]),
    TapCtrl,
    Text("127.125°"),
    Press(Key::Enter),
    Check(2),
    Ctrl(Key::Z),
    Check(0),
    Ctrl(Key::Y),
    Check(2),
    Fit,
    Press(Key::P),
    Pick([-0.81, 4.4, 0.]),
    Text("+400mm"),
    Press(Key::Enter),
    Check(3),
    Ctrl(Key::Z),
    Check(2),
    Ctrl(Key::Y),
    Check(3),
    Ctrl(Key::S),
    Close,
    Back,
    Open,
    Ctrl(Key::Num1),
    Fit,
    Check(3),
    Press(Key::Space),
    Pick(INSIDE),
    Press(Key::R),
    Pick([-1.26, 4.2, 0.4]),
    Pick([-0.36, 4.6, 0.4]),
    Check(4),
    Ctrl(Key::Z),
    Check(3),
    Ctrl(Key::Y),
    Check(4),
    Press(Key::P),
    Pick(INSIDE),
    Text("+150mm"),
    Press(Key::Enter),
    Check(5),
    Ctrl(Key::Z),
    Check(4),
    Ctrl(Key::Y),
    Check(5),
    Ctrl(Key::S),
    Close,
    Back,
    Open,
    Check(5),
    Close,
    Back,
    // A second document. Use the actual surface normal at an interior
    // point on a tilted sheet. Do not set a principal plane hint for Q.
    OpenSlope,
    Ctrl(Key::Num1),
    Fit,
    Press(Key::Space),
    Pick(MID),
    Input::Connected,
    Check(6),
    Press(Key::Q),
    Pick(MID),
    Pick([3.25, MID[1], MID[2]]),
    Text("37.125°"),
    Press(Key::Enter),
    Check(7),
    Ctrl(Key::Z),
    Check(6),
    Ctrl(Key::Y),
    Check(7),
    Ctrl(Key::S),
    Close,
    Back,
    Open,
    Check(7),
    Ctrl(Key::Num1),
    Fit,
    Press(Key::P),
    Pick(MID),
    Text("+400mm"),
    Press(Key::Enter),
    Check(8),
    Ctrl(Key::Z),
    Check(7),
    Ctrl(Key::Y),
    Check(8),
    Ctrl(Key::S),
    Close,
    Back,
    Open,
    Check(8),
    Close,
    Back,
    // Start blank. Turn a support about X, pick its plane, continue at a
    // shared corner without changing the reference object, then reopen.
    OpenPlane,
    Ctrl(Key::Num1),
    Fit,
    Press(Key::R),
    Pick(ORIGIN),
    Hover([0.5, 0.3, 0.]),
    Text("4000mm,2000mm"),
    Press(Key::Enter),
    Check(9),
    Fit,
    // Draw outward from the corner, then grab the one shared edge.
    Press(Key::R),
    Pick(ORIGIN),
    Hover([-0.25, 0.5, 0.]),
    Text("1250mm,2000mm"),
    Press(Key::Enter),
    Input::Seam(0.),
    Fit,
    Press(Key::Space),
    Pick([0., 1., 0.]),
    Press(Key::M),
    Text("250mm,0,0"),
    Press(Key::Enter),
    Input::Seam(0.25),
    Ctrl(Key::Z),
    Input::Seam(0.),
    Ctrl(Key::Y),
    Input::Seam(0.25),
    Ctrl(Key::Z),
    Ctrl(Key::Z),
    Check(9),
    Fit,
    Press(Key::Space),
    Pick([2., 1., 0.]),
    Input::Connected,
    Press(Key::Q),
    Press(Key::ArrowRight),
    Pick(ORIGIN),
    Pick([0., 2., 0.]),
    Text("30°"),
    Press(Key::Enter),
    Check(10),
    Ctrl(Key::Z),
    Check(9),
    Ctrl(Key::Y),
    Check(10),
    Fit,
    Press(Key::R),
    Hover(MID),
    Press(Key::ArrowDown),
    Pick(ORIGIN),
    Hover([-0.45, 0.433_012_7, 0.25]),
    Text("1250mm,1000mm"),
    Press(Key::Enter),
    Check(11),
    Ctrl(Key::Z),
    Check(10),
    Ctrl(Key::Y),
    Check(11),
    Ctrl(Key::S),
    Close,
    Back,
    Open,
    Check(11),
    Ctrl(Key::Num1),
    Fit,
    Press(Key::P),
    Pick([-0.625, 0.433_012_7, 0.25]),
    Text("+250mm"),
    Press(Key::Enter),
    Check(12),
    Ctrl(Key::Z),
    Check(11),
    Ctrl(Key::Y),
    Check(12),
    // A new plane through an interior pick must not cut the tilted sheet.
    Press(Key::R),
    Pick(MID),
    Press(Key::ArrowUp),
    TapCtrl,
    Hover([2.4, 1.3, 0.5]),
    Text("1000mm,500mm"),
    Press(Key::Enter),
    Check(13),
    Ctrl(Key::Z),
    Check(12),
    Ctrl(Key::Y),
    Check(13),
    Ctrl(Key::S),
    Close,
    Back,
    Open,
    Check(13),
    Close,
    Back,
    OpenBoundary,
    Check(14),
    Ctrl(Key::Num1),
    Fit,
    Press(Key::R),
    Press(Key::ArrowUp),
    Pick([2., 0., 0.]),
    Hover([3., 1., 0.]),
    Text("1000mm,1000mm"),
    Press(Key::Enter),
    Check(15),
    Press(Key::Space),
    Press(Key::R),
    Pick([1.01, -2., 0.]),
    Text("2000mm,1000mm"),
    Press(Key::Enter),
    Check(16),
    Ctrl(Key::Z),
    Check(15),
    Ctrl(Key::Z),
    Check(14),
    Ctrl(Key::Y),
    Check(15),
    Ctrl(Key::Y),
    Check(16),
    Ctrl(Key::S),
    Close,
    Back,
    Open,
    Check(16),
    Close,
    Back,
    OpenScale,
    Check(17),
    Ctrl(Key::Num1),
    Fit,
    Press(Key::Space),
    Pick(PANEL),
    Input::Connected,
    Press(Key::S),
    Pick(LEFT_EDGE),
    Hover([2.4, 4.1, 2.]),
    Press(Key::Escape),
    Check(17),
    Press(Key::S),
    Pick(LEFT_EDGE),
    Text("1.25,1.5,2"),
    Press(Key::Enter),
    Check(18),
    Ctrl(Key::Z),
    Check(17),
    Ctrl(Key::Y),
    Check(18),
    Ctrl(Key::S),
    Close,
    Back,
    Open,
    Check(18),
    Ctrl(Key::Num1),
    Fit,
    Press(Key::Space),
    Pick(PANEL),
    Input::Connected,
    Press(Key::S),
    Pick(RIGHT_FACE),
    TapCtrl,
    Text("0.8"),
    Press(Key::Enter),
    Check(19),
    Ctrl(Key::Z),
    Check(18),
    Ctrl(Key::Y),
    Check(19),
    Ctrl(Key::S),
    Close,
    Back,
    Open,
    Check(19),
    Close,
    Back,
];

#[derive(Default)]
pub(super) struct Rotation {
    file: Option<&'static str>,
    step: usize,
    button: usize,
    states: Vec<Vec<u8>>,
}

impl Rotation {
    pub(super) fn pending(&self) -> bool {
        self.step < PLAN.len()
    }
}

fn scale_example() -> Vec<Value> {
    let example: Value =
        serde_json::from_str(include_str!("../../../examples/model/scaled-profile.json")).unwrap();
    example["steps"].as_array().unwrap().clone()
}

fn verify_scale(doc: &Document, stage: usize) -> Result<(), String> {
    let mut source = Document::default();
    let mut steps = scale_example();
    steps.truncate(if stage == 17 { 2 } else { 3 });
    if stage == 19 {
        steps.push(
            json!({"op":"scale","target":{"ref":"panel"},"anchor":[0.5,0.5,0.5],
            "factors":[0.8,1.,1.]}),
        );
    }
    let cmd = json!({"version":1,"action":"apply","base":source.status().revision,
        "unit":"mm","steps":steps});
    if let Some(e) = source
        .execute_json(Access::OWNER, cmd.to_string().as_bytes())
        .error
    {
        return Err(e.message);
    }
    let vertices = |d: &Document| -> Result<Vec<[f64; 3]>, String> {
        let drawing = d
            .drawing(&mut DrawingCache::default())
            .map_err(|e| e.message)?;
        let [item] = drawing.items.as_slice() else {
            return Err("expected one scaled object".into());
        };
        let model = &drawing.definitions[item.definition.ok_or("missing scaled definition")?];
        Ok(model
            .points()
            .iter()
            .map(|&v| item.world.transform_point(v))
            .collect())
    };
    let expected = vertices(&source)?;
    let actual = vertices(doc)?;
    check(
        actual == expected && expected.len() == 8,
        &format!("stage {stage} scale vertices {actual:?}, expected {expected:?}"),
    )
}

fn verify_reference_picks(doc: &Document, stage: usize) -> Result<(), String> {
    use glam::DVec3;
    let drawing = doc
        .drawing(&mut DrawingCache::default())
        .map_err(|e| e.message)?;
    let rows: Vec<_> = drawing
        .items
        .iter()
        .map(|item| {
            let mesh = &drawing.definitions[item.definition.unwrap()];
            (
                mesh.face_count(),
                item.world.origin,
                item.world.frame.apply([0., 0., 1.]),
            )
        })
        .collect();
    check(
        rows.len() == 2
            && rows[0].0 == 1 + usize::from(stage >= 15)
            && rows[1].0 == usize::from(stage == 16),
        &format!("plane {stage} source was modified or an object missing {rows:?}"),
    )?;
    for (i, origin) in [[2., 0., 0.], [1.01, -2., 0.]]
        .iter()
        .enumerate()
        .take(stage - 14)
    {
        let item = &drawing.items[i];
        let mesh = &drawing.definitions[item.definition.unwrap()];
        let width = if i == 0 { 1. } else { 2. };
        let p = DVec3::from(*origin);
        let ring = mesh
            .face_loops(i.abs_diff(1))
            .next()
            .ok_or("missing joined ring")?;
        for corner in [
            p,
            p + DVec3::X * width,
            p + DVec3::Y,
            p + DVec3::X * width + DVec3::Y,
        ] {
            check(
                ring.iter().any(|&v| {
                    DVec3::from(item.world.transform_point(mesh.points()[v])).distance(corner)
                        < 0.00005
                }),
                &format!("plane {stage} missing corner {corner:?}"),
            )?;
        }
    }
    Ok(())
}

fn verify_work_plane(doc: &Document, stage: usize) -> Result<(), String> {
    use glam::DVec3;
    let drawing = doc
        .drawing(&mut DrawingCache::default())
        .map_err(|e| e.message)?;
    let count = if stage == 13 { 2 } else { 1 };
    check(
        drawing.items.len() == count,
        &format!("plane {stage} {} objects", drawing.items.len()),
    )?;
    let n = DVec3::new(0., -0.5, 3f64.sqrt() / 2.);
    let v = n.cross(DVec3::X);
    for (i, item) in drawing.items.iter().enumerate() {
        let mesh = &drawing.definitions[item.definition.ok_or("missing sheet")?];
        let normal = DVec3::from(item.world.frame.apply([0., 0., 1.]));
        let expected = if stage == 9 || i == 1 { DVec3::Z } else { n };
        check(
            normal.distance(expected) < 1e-12,
            &format!("plane {stage}/{i} normal {normal:?} wanted {expected:?}"),
        )?;
        let raised = i == 0 && stage >= 12;
        let faces = if i == 1 || stage < 11 {
            1
        } else if raised {
            7
        } else {
            2
        };
        check(
            mesh.face_count() == faces,
            &format!(
                "plane {stage} expected {faces} faces, got {}",
                mesh.face_count()
            ),
        )?;
        let points: Vec<_> = mesh
            .points()
            .iter()
            .map(|&p| DVec3::from(item.world.transform_point(p)))
            .collect();
        let (origin, along, across) = match i {
            0 => (
                DVec3::ZERO,
                DVec3::X * 4.,
                if stage == 9 { DVec3::Y * 2. } else { v * 2. },
            ),
            _ => {
                // Free pointer location is checked at screen tolerance. The
                // dimensions, horizontal constraint and center are exact.
                let center = points.iter().copied().sum::<DVec3>() / 4.;
                check(
                    center.distance(DVec3::from(MID.map(f64::from))) < 0.01
                        && n.dot(center).abs() < 0.00005,
                    &format!("center not on the support {center:?}"),
                )?;
                (center - DVec3::new(0.5, 0.25, 0.), DVec3::X, DVec3::Y * 0.5)
            }
        };
        for base in [
            origin,
            origin + along,
            origin + along + across,
            origin + across,
        ] {
            let actual = |p| points.iter().any(|q| q.distance(p) < 0.00005);
            let side = DVec3::new((base.x / 4. - 1.) * 1.25, 0., 0.) + v * (base.y / (2. * v.y));
            check(
                actual(base)
                    && (i != 0
                        || stage < 11
                        || (actual(side) && (!raised || actual(side + n * 0.25)))),
                &format!("plane {stage}/{i} corner {base:?}, got {points:?}"),
            )?;
        }
    }
    Ok(())
}

impl Replay {
    fn check_rotation(&mut self, stage: usize) -> Result<(), String> {
        let bytes = self.app.native.as_ref().unwrap().save(
            self.app.session.as_deref().unwrap(),
            self.app.modeling.revision().unwrap(),
            None,
        )?;
        let doc = Document::from_fm(&bytes).map_err(|e| e.message)?;
        if stage >= 17 {
            verify_scale(&doc, stage)?;
        } else if stage >= 14 {
            verify_reference_picks(&doc, stage)?;
        } else if stage >= 9 {
            verify_work_plane(&doc, stage)?;
        } else {
            let drawing = doc
                .drawing(&mut DrawingCache::default())
                .map_err(|e| e.message)?;
            let object = drawing.items.last().ok_or("missing panel")?;
            let count = if (2..=5).contains(&stage) { 2 } else { 1 };
            check(
                drawing.items.len() == count,
                "rotation changed the number of panels",
            )?;
            let angle = match stage {
                0 | 6 => 0_f64,
                1 => 90.,
                2..=5 => 127.125,
                _ => 37.125,
            };
            let (s, c) = angle.to_radians().sin_cos();
            let x = object.world.frame.apply([1., 0., 0.]);
            let mesh = &drawing.definitions[object.definition.ok_or("missing panel definition")?];
            if self.rotation.file == Some(SLOPE) {
                let z = object.world.frame.apply([0., 0., 1.]);
                let normal = glam::DVec3::new(0., -0.5, 3f64.sqrt() / 2.);
                let expected = glam::DVec3::new(c, s * normal.z, s * 0.5);
                check(
                    glam::DVec3::from(x).distance(expected) < 1e-6
                        && glam::DVec3::from(z).distance(normal) < 1e-6,
                    &format!("stage {stage} axes x {x:?}, z {z:?}, wanted {expected:?} {normal:?}"),
                )?;
                let vertices = mesh.points();
                let mut heights = Vec::new();
                for &p in vertices.iter() {
                    let q = glam::DVec3::from(object.world.transform_point(p));
                    heights.push(normal.dot(q));
                }
                let at = |h: f64| heights.iter().filter(|&&v| (v - h).abs() < 0.00005).count();
                check(
                    at(0.) == 4 && at(0.4) == if stage == 8 { 4 } else { 0 },
                    &format!("stage {stage} along original normal: {heights:?}"),
                )?;
            } else {
                check(
                    (x[0] - c).abs() < 1e-12 && (x[1] - s).abs() < 1e-12 && x[2] == 0.,
                    &format!("rotation {stage} got {x:?}, expected {angle} degrees"),
                )?;
            }
            let faces = [1, 1, 1, 6, 7, 11, 1, 1, 6][stage];
            check(
                mesh.face_count() == faces,
                &format!("stage {stage} got {} faces", mesh.face_count()),
            )?;
            if count == 2 {
                let old = &drawing.items[0];
                check(
                    old.world.frame.apply([1., 0., 0.]) == [1., 0., 0.]
                        && drawing.definitions[old.definition.unwrap()].face_count() == 1,
                    "source changed",
                )?;
            }
            if stage == 5 {
                let top: Vec<_> = mesh
                    .points()
                    .iter()
                    .map(|&p| object.world.transform_point(p))
                    .filter(|p| p[2] > 0.54)
                    .collect();
                check(
                    top.len() == 4 && top.iter().all(|p| (p[2] - 0.55).abs() < 0.00005),
                    "expected a four-corner cap at 550 mm",
                )?;
            }
        }
        check(doc.export_fm() == bytes, "rotated FM did not round-trip")?;
        if !self.app.can_undo && stage >= 3 {
            let disk = std::fs::read(self.path.with_file_name(self.rotation.file.unwrap_or(NAME)))
                .map_err(|e| e.to_string())?;
            check(
                !self.app.dirty && disk == bytes,
                "rotation file changed after open",
            )?;
        }
        // History compares geometry at a common view. Ctrl+S also saves the camera.
        let mut bytes = Vec::new();
        doc.write_fm_with_view(&mut bytes, &Default::default())
            .map_err(|e| e.to_string())?;
        if let Some(stored) = self.rotation.states.get(stage) {
            check(stored == &bytes, &format!("rotation state {stage} changed"))?;
        } else {
            check(self.rotation.states.len() == stage, "rotation state order")?;
            self.rotation.states.push(bytes);
        }
        Ok(())
    }

    pub(super) fn rotation_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
    ) -> Result<(), String> {
        let step = self.rotation.step;
        let event = PLAN[step];
        match event {
            OpenSlope => self.rotation.file = Some(SLOPE),
            OpenPlane => self.rotation.file = Some(PLANE),
            OpenBoundary => self.rotation.file = Some(BOUNDARY),
            OpenScale => self.rotation.file = Some(SCALE),
            _ => {}
        }
        let name = self.rotation.file.unwrap_or(NAME);
        let path = self.path.with_file_name(name);
        // Check the newly opened tab before any input can change its history.
        if step > 0
            && matches!(
                PLAN[step - 1],
                Open | OpenSlope | OpenPlane | OpenBoundary | OpenScale
            )
        {
            check(
                self.app.document_path.as_ref() == Some(&path)
                    && !self.app.can_undo
                    && !self.app.can_redo
                    && !self.app.dirty,
                "rotation file opened with stale tab or history",
            )?;
        }
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        if self.rotation.button == 0 {
            eprintln!(
                "rotate {step} {event:?} tool={:?} selected={} rev={:?}",
                self.app.tool,
                self.app.selected.len(),
                self.app.modeling.revision()
            );
        }
        match event {
            Hover(p) => self.pointer(raw, p, None)?,
            Open | OpenSlope | OpenPlane | OpenBoundary | OpenScale => {
                if matches!(event, OpenBoundary) {
                    let mut doc = Document::default();
                    let cmd = json!({"version":1,"action":"apply","unit":"mm","base":doc.status().revision,
                     "steps":[
                        {"op":"rectangle","size":[4000,3000],"plane":{"normal":[0.,-0.00002,1.]}},
                        {"op":"linework","origin":[1000,-2000,0],"points":[[10,0,0],[2000,0,0]]}
                    ]});
                    if let Some(err) = doc
                        .execute_json(Access::OWNER, cmd.to_string().as_bytes())
                        .error
                    {
                        return Err(err.message);
                    }
                    std::fs::File::create_new(&path)
                        .and_then(|mut f| f.write_all(&doc.export_fm()))
                        .map_err(|e| e.to_string())?;
                } else if matches!(event, OpenPlane) {
                    std::fs::File::create_new(&path)
                        .and_then(|mut f| f.write_all(&Document::default().export_fm()))
                        .map_err(|e| e.to_string())?;
                } else if step == 0 || matches!(event, OpenSlope | OpenScale) {
                    let mut doc = Document::default();
                    let sheet = json!({"op":"rectangle","as":"sheet","size":[4000,2000]});
                    let mut steps = vec![sheet];
                    if name == SCALE {
                        steps = scale_example().into_iter().take(2).collect();
                    } else if name == SLOPE {
                        steps.push(
                            json!({"op":"rotate","target":{"ref":"sheet"},"axis":"x","degrees":30}),
                        );
                    }
                    let cmd = json!({"version":1,"action":"apply","unit":"mm","base":doc.status().revision,
                        "steps":steps});
                    if let Some(err) = doc
                        .execute_json(Access::OWNER, cmd.to_string().as_bytes())
                        .error
                    {
                        return Err(err.message);
                    }
                    std::fs::File::create_new(&path)
                        .and_then(|mut f| f.write_all(&doc.export_fm()))
                        .map_err(|e| e.to_string())?;
                }
                let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
                self.app.open_picked_project(
                    ctx,
                    crate::api::PickedFile {
                        name: name.into(),
                        path: Some(path),
                        bytes,
                    },
                );
            }
            Close => {
                check(
                    !self.app.dirty && self.app.document_path.as_ref() == Some(&path),
                    "rotation not saved",
                )?;
                self.app.run(ctx, Action::CloseProject);
            }
            Back => check(
                self.app.document_path.as_ref() == Some(&self.path) && self.app.objects.is_empty(),
                "rotation tab did not close",
            )?,
            Check(i) => self.check_rotation(i)?,
            Input::Seam(x) => {
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                let doc = Document::from_fm(&bytes).map_err(|e| e.message)?;
                let drawing = doc
                    .drawing(&mut DrawingCache::default())
                    .map_err(|e| e.message)?;
                let [sheet] = drawing.items.as_slice() else {
                    return Err("the adjacent rectangles did not join".into());
                };
                let mesh = &drawing.definitions[sheet.definition.ok_or("missing sheet")?];
                let points: Vec<_> = mesh
                    .points()
                    .iter()
                    .map(|&p| sheet.world.transform_point(p))
                    .collect();
                check(
                    mesh.face_count() == 2
                        && points.len() == 6
                        && [0., 2.].iter().all(|&y| points.contains(&[x, y, 0.])),
                    &format!("expected one seam at {x}, got {points:?}"),
                )?;
            }
            Input::Connected => {
                self.app.run(ctx,Action::ExpandSelection(super::super::actions::SelectionExpansion::Connected));
                check(self.app.part_selection.as_ref().is_some_and(|p|p.whole),
                    "the picked profile must select its entire connected mesh")?;
            }
            Press(k) => key(raw, k, Modifiers::NONE),
            Ctrl(k) => key(raw, k, ctrl),
            Text(t) => raw.events.push(Event::Text(t.into())),
            Fit => key(raw, Key::Z, Modifiers::SHIFT),
            TapCtrl => {
                if !self.app.alternate_mode {
                    crate::note_control_press(true)
                }
            }
            Pick(p) | ReleaseThenMove(p) => {
                let button = self.rotation.button;
                self.pointer(raw, p, [None, Some(true), Some(false)][button])?;
                if matches!(event, ReleaseThenMove(_)) && button == 2 {
                    self.pointer(raw, [2., 2., 0.], None)?;
                }
                self.rotation.button = (button + 1) % 3;
            }
        }
        if self.rotation.button == 0 {
            self.rotation.step += 1;
        }
        self.skip = 2;
        Ok(())
    }
}
