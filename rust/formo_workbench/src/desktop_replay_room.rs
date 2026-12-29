// SPDX-License-Identifier: GPL-3.0-or-later
//! Exercise two adjacent surfaces of the same offset band. Only the normal
//! keyboard, pointer and value box paths edit each fixture. The saved drawing
//! is read to check identity, adjacency, dimensions and exact history.
use super::super::Action;
use super::*;

const NAME: &str = "room.fm";
const DIVIDED: &str = "room-divided.fm";
const GUIDED: &str = "guide-room.fm";

// On a copy of the first run's saved window state, use the public API
// to prepare unequal subdivisions. All subsequent gestures use the same
// real desktop pointer and keyboard path as the blank-document run.
fn divided_seed(bytes: &[u8], id: &str) -> Result<Vec<u8>, String> {
    use formo_core::model::Access;
    let mut seed = Document::from_fm(bytes).map_err(|e| e.message)?;
    let target = json!({"id":id});
    let mut request = |action: &str, step: Value| -> Result<Value, String> {
        let wire = json!({"version":1,"base":seed.status().revision,"unit":"mm","action":action,"steps":[step]});
        let reply = seed.execute_json(Access::OWNER, wire.to_string().as_bytes());
        if let Some(err) = reply.error {
            return Err(err.message);
        }
        Ok(json!(reply.results[0]))
    };
    for (x, y) in [(8000, 1200), (7800, 2100), (7800, 1800), (7800, 1500)] {
        let snap = request(
            "query",
            json!({"op":"snap_points","targets":[target],"points":[[x,y,0]],
            "feature":"edge","tolerance":0.05,"with_handles":true}),
        )?;
        let hit = &snap["items"][0];
        request(
            "apply",
            json!({"op":"edit_topology","target":target,"expected":snap["targets"][0],
            "edit":{"kind":"split_edge","edge":hit["edge"],"parameter":hit["parameter"]}}),
        )?;
    }
    Ok(seed.export_fm())
}

#[derive(Default)]
pub(super) struct Room {
    divided: bool,
    guided: bool,
    sill: Option<formo_api::ConstructionGuide>,
    step: usize,
    button: usize,
    owner: Option<String>,
    states: Vec<(Shape, Vec<u8>)>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Shape {
    Footprint,
    Offset,
    Ring,
    WindowPanel,
    Window,
    BorderFromFace,
    Border,
    Open(u16, u16),
    Sectioned,
    Facade(usize),
    Relief([u16; 3], u16, u16),
    Linked(u8, [u16; 3], u16),
}
use Shape::*;
impl Shape {
    fn counts(self, divided: bool) -> [usize; 3] {
        let [p, e, f] = match self {
            Footprint => [4, 4, 1],
            Offset => [8, 8, 2],
            Ring => [16, 24, 11],
            WindowPanel => [20, 28, 12],
            Window => [24, 36, 15],
            Border | BorderFromFace => [28, 41, 16],
            Open(..) => [32, 49, 18],
            Sectioned => [34, 52, 19],
            Facade(n) if n <= 4 => [32 + 2 * n, 49 + 3 * n, 18 + n],
            Facade(n) => [40 + 5 * (n - 4), 61 + 9 * (n - 4), 22 + 4 * (n - 4)],
            Linked(_, [450, 250, 250 | 450], _) => [65, 109, 45],
            Linked(..) => [67, 112, 46],
            Relief(h, ..) => {
                let n = h.into_iter().filter(|&z| z > 0).count();
                [55 + 4 * n, 88 + 8 * n, 34 + 4 * n]
            }
        };
        let extra = if divided {
            match self {
                Window => 4,
                Border | BorderFromFace => 3,
                Open(..) | Sectioned | Facade(_) | Relief(..) | Linked(..) => 2,
                _ => 0,
            }
        } else {
            0
        };
        [p + extra, e + extra, f]
    }
}

#[derive(Debug, Clone, Copy)]
enum Input {
    OpenFile,
    Close,
    Back,
    KeyPress(Key),
    LinkedMode,
    Held(&'static str),
    Ctrl(Key),
    Fit,
    Point([f32; 3]),
    TapCtrl,
    CutMode(bool),
    CutFinished,
    StartCut([f32; 3]),
    BoundCut,
    Hover([f32; 3]),
    Text(&'static str),
    Enter,
    Inspect(Shape),
    TapeLine,
    SillSource,
    Sill,
    FaceBound,
    Depth(bool),
    Travel(i32),
    Rim,
    Refused,
}
use Input::*;

// The projection of each cursor is recalculated from the running viewport.
const FLOOR: [f32; 3] = [0.1, 3., 0.];
const WIN: [f32; 3] = [2., 0., 1.55];
const ENTRY: [f32; 3] = [8., 1.65, 1.05];
const START: &[Input] = &[
    OpenFile,
    KeyPress(Key::R),
    Point([0.; 3]),
    Hover([0.8, 0.6, 0.]),
    Text("8000mm × 6000mm"),
    Enter,
    Inspect(Footprint),
    Fit,
    KeyPress(Key::F),
    Point(FLOOR),
    Text("+200mm"),
    Enter,
    Inspect(Offset),
    Ctrl(Key::Z),
    Inspect(Footprint),
    Ctrl(Key::Y),
    Inspect(Offset),
    KeyPress(Key::P),
    Point(FLOOR),
    Text("+3000mm"),
    Enter,
    Inspect(Ring),
    Ctrl(Key::Z),
    Inspect(Offset),
    Ctrl(Key::Y),
    Inspect(Ring),
    Ctrl(Key::Num2),
    Fit,
];
const FREE_START: &[Input] = &[KeyPress(Key::R), Point([1.4, 0., 0.9])];
// Aim deliberately above the sill. A plain face hit must fail FaceBound.
const NEAR_SILL: [f32; 3] = [1.4, 0., 0.91];
const GUIDED_START: &[Input] = &[
    // Hover inside the face before T so no edge preview has started yet.
    Hover([2.25, 0., 1.4]),
    KeyPress(Key::T),
    TapeLine,
    Point([2.25, 0., 0.]),
    SillSource,
    Hover([2.25, 0., 0.65]),
    Text("900mm"),
    Enter,
    Sill,
    KeyPress(Key::R),
    Point(NEAR_SILL),
];
const MAKE_WINDOW: &[Input] = &[
    FaceBound,
    Point([2.6, 0., 2.4]),
    Inspect(WindowPanel),
    Ctrl(Key::Z),
    Inspect(Ring),
    Ctrl(Key::Y),
    Inspect(WindowPanel),
    KeyPress(Key::P),
    Point(WIN),
    Depth(false),
    Text("-200mm"),
    Enter,
    Inspect(Window),
    Ctrl(Key::Z),
    Inspect(WindowPanel),
    Ctrl(Key::Y),
    Inspect(Window),
];
const REUSE: &[Input] = &[OpenFile, Inspect(Window)];
const FINISH: &[Input] = &[
    Ctrl(Key::Num3),
    Fit,
    // Cancel a face start. Then complete the same opening in either order.
    KeyPress(Key::R),
    Point([8., 2.1, 2.1]),
    FaceBound,
    KeyPress(Key::Escape),
    Inspect(Window),
    KeyPress(Key::R),
    Point([8., 2.1, 2.1]),
    FaceBound,
    Point([8., 1.2, 0.01]),
    Inspect(BorderFromFace),
    Ctrl(Key::Z),
    Inspect(Window),
    Ctrl(Key::Y),
    Inspect(BorderFromFace),
    Ctrl(Key::Z),
    Inspect(Window),
    KeyPress(Key::R),
    Point([8., 1.2, 0.01]),
    FaceBound,
    Point([8., 2.1, 2.1]),
    Inspect(Border),
    Ctrl(Key::Z),
    Inspect(Window),
    Ctrl(Key::Y),
    Inspect(Border),
    KeyPress(Key::P),
    Point(ENTRY),
    Depth(true),
    Text("-100mm"),
    Enter,
    Refused,
    Inspect(Border),
    KeyPress(Key::P),
    Point(ENTRY),
    Depth(true),
    Text("-200mm"),
    Enter,
    Inspect(Open(1200, 900)),
    Ctrl(Key::Z),
    Inspect(Border),
    Ctrl(Key::Y),
    Inspect(Open(1200, 900)),
    Ctrl(Key::Num2),
    Fit,
    // Divide the existing outside face between its shared bottom and
    // top edges. Check the original window and passage before continuing.
    KeyPress(Key::Space),
    Point([4., 0., 1.5]),
    KeyPress(Key::L),
    StartCut([4., 0., 0.01]),
    BoundCut,
    KeyPress(Key::Escape),
    Inspect(Open(1200, 900)),
    KeyPress(Key::L),
    CutMode(false),
    TapCtrl,
    CutMode(true),
    KeyPress(Key::Escape),
    CutMode(false),
    TapCtrl,
    CutMode(true),
    TapCtrl,
    CutMode(false),
    TapCtrl,
    CutMode(true),
    Point([4., 0., 0.01]),
    BoundCut,
    Point([4., 0., 2.99]),
    Inspect(Sectioned),
    CutFinished,
    Ctrl(Key::Z),
    Inspect(Open(1200, 900)),
    Ctrl(Key::Y),
    Inspect(Sectioned),
    Ctrl(Key::Z),
    Inspect(Open(1200, 900)),
    KeyPress(Key::M),
    Point([2.6, 0., 1.65]),
    Rim,
    Text("+300mm"),
    Enter,
    Inspect(Open(1500, 900)),
    Ctrl(Key::Z),
    Inspect(Open(1200, 900)),
    Ctrl(Key::Y),
    Inspect(Open(1500, 900)),
    Ctrl(Key::Num3),
    Fit,
    KeyPress(Key::M),
    Point([8., 2.1, 1.25]),
    Rim,
    Text("+100mm"),
    Enter,
    Inspect(Open(1500, 1000)),
    Ctrl(Key::Z),
    Inspect(Open(1500, 900)),
    Ctrl(Key::Y),
    Inspect(Open(1500, 1000)),
    Ctrl(Key::S),
    Close,
    Back,
    OpenFile,
    Inspect(Open(1500, 1000)),
    Ctrl(Key::Num3),
    Fit,
    KeyPress(Key::M),
    Point([8., 2.2, 1.25]),
    Rim,
    Text("-50mm"),
    Enter,
    Inspect(Open(1500, 950)),
    Ctrl(Key::Z),
    Inspect(Open(1500, 1000)),
    Ctrl(Key::Y),
    Inspect(Open(1500, 950)),
    Ctrl(Key::Num2),
    Fit,
    KeyPress(Key::M),
    Point([2.9, 0., 1.65]),
    Rim,
    Text("-100mm"),
    Enter,
    Inspect(Open(1400, 950)),
    Ctrl(Key::Z),
    Inspect(Open(1500, 950)),
    Ctrl(Key::Y),
    Inspect(Open(1400, 950)),
    Ctrl(Key::S),
    Close,
    Back,
    // Keep working on this same wall, after both through edits, width
    // changes and a disk round trip. All seven L strokes use midpoints.
    OpenFile,
    Inspect(Open(1400, 950)),
    Ctrl(Key::Num2),
    Fit,
    KeyPress(Key::Space),
    Point([4., 0., 1.5]),
    KeyPress(Key::L),
    StartCut([4., 0., 0.01]),
    BoundCut,
    Point([4., 0., 2.99]),
    Inspect(Facade(1)),
    StartCut([6., 0., 0.01]),
    BoundCut,
    Point([6., 0., 2.99]),
    Inspect(Facade(2)),
    StartCut([5., 0., 0.01]),
    BoundCut,
    Point([5., 0., 2.99]),
    Inspect(Facade(3)),
    StartCut([7., 0., 0.01]),
    BoundCut,
    Point([7., 0., 2.99]),
    Inspect(Facade(4)),
    StartCut([4.01, 0., 1.5]),
    BoundCut,
    Point([7.99, 0., 1.5]),
    Inspect(Facade(5)),
    StartCut([4.01, 0., 0.75]),
    BoundCut,
    Point([7.99, 0., 0.75]),
    Inspect(Facade(6)),
    StartCut([4.01, 0., 2.25]),
    BoundCut,
    Point([7.99, 0., 2.25]),
    Inspect(Facade(7)),
    Ctrl(Key::Z),
    Inspect(Facade(6)),
    Ctrl(Key::Y),
    Inspect(Facade(7)),
    // Opposite sectors meet only at one original corner. The third
    // shares two walls and must split that common column just once.
    KeyPress(Key::P),
    Point([5.5, 0., 1.875]),
    Text("+400mm"),
    Enter,
    Inspect(Relief([400, 0, 0], 1400, 950)),
    Point([6.5, 0., 1.125]),
    Text("+250mm"),
    Enter,
    Inspect(Relief([400, 250, 0], 1400, 950)),
    Point([5.5, 0., 1.125]),
    Text("+200mm"),
    Enter,
    Inspect(Relief([400, 250, 200], 1400, 950)),
    Ctrl(Key::Z),
    Inspect(Relief([400, 250, 0], 1400, 950)),
    Ctrl(Key::Y),
    Inspect(Relief([400, 250, 200], 1400, 950)),
    Ctrl(Key::S),
    Close,
    Back,
    OpenFile,
    Inspect(Relief([400, 250, 200], 1400, 950)),
    Ctrl(Key::Num2),
    Fit,
    KeyPress(Key::P),
    Point([5.5, -0.4, 1.875]),
    Text("+50mm"),
    Enter,
    Inspect(Relief([450, 250, 200], 1400, 950)),
    Ctrl(Key::Z),
    Inspect(Relief([400, 250, 200], 1400, 950)),
    Ctrl(Key::Y),
    Inspect(Relief([450, 250, 200], 1400, 950)),
    KeyPress(Key::M),
    Point([2.8, 0., 1.65]),
    Rim,
    Text("+100mm"),
    Enter,
    Inspect(Relief([450, 250, 200], 1500, 950)),
    Ctrl(Key::Z),
    Inspect(Relief([450, 250, 200], 1400, 950)),
    Ctrl(Key::Y),
    Inspect(Relief([450, 250, 200], 1500, 950)),
    Ctrl(Key::Num3),
    Fit,
    KeyPress(Key::M),
    Point([8., 2.15, 1.25]),
    Rim,
    Text("+50mm"),
    Enter,
    Inspect(Relief([450, 250, 200], 1500, 1000)),
    Ctrl(Key::Z),
    Inspect(Relief([450, 250, 200], 1500, 950)),
    Ctrl(Key::Y),
    Inspect(Relief([450, 250, 200], 1500, 1000)),
    Ctrl(Key::S),
    Close,
    Back,
    OpenFile,
    Inspect(Relief([450, 250, 200], 1500, 1000)),
    Ctrl(Key::Num2),
    Fit,
    LinkedMode,
    Point([4., 0., 2.25]),
    Held("vertex"),
    Hover([4.5, 0., 2.3]),
    KeyPress(Key::Escape),
    Inspect(Relief([450, 250, 200], 1500, 1000)),
    LinkedMode,
    Point([4., 0., 2.25]),
    Held("vertex"),
    Text("50mm,0,0"),
    Enter,
    Inspect(Linked(1, [450, 250, 200], 1500)),
    Ctrl(Key::Z),
    Inspect(Relief([450, 250, 200], 1500, 1000)),
    Ctrl(Key::Y),
    Inspect(Linked(1, [450, 250, 200], 1500)),
    Point([7., 0., 2.625]),
    Held("edge"),
    KeyPress(Key::ArrowRight),
    Text("100mm"),
    Enter,
    Inspect(Linked(2, [450, 250, 200], 1500)),
    Ctrl(Key::Z),
    Inspect(Linked(1, [450, 250, 200], 1500)),
    Ctrl(Key::Y),
    Inspect(Linked(2, [450, 250, 200], 1500)),
    Ctrl(Key::S),
    Close,
    Back,
    OpenFile,
    Inspect(Linked(2, [450, 250, 200], 1500)),
    Ctrl(Key::Num2),
    Fit,
    LinkedMode,
    Point([5.5, -0.45, 1.875]),
    Held("face"),
    Text("0,-50mm,0"),
    Enter,
    Inspect(Linked(3, [500, 250, 200], 1500)),
    Ctrl(Key::Z),
    Inspect(Linked(2, [450, 250, 200], 1500)),
    Ctrl(Key::Y),
    Inspect(Linked(3, [500, 250, 200], 1500)),
    KeyPress(Key::P),
    Point([5.5, -0.5, 1.875]),
    Text("-50mm"),
    Enter,
    Inspect(Linked(3, [450, 250, 200], 1500)),
    KeyPress(Key::M),
    Point([2.9, 0., 1.65]),
    Rim,
    Text("+100mm"),
    Enter,
    Inspect(Linked(3, [450, 250, 200], 1600)),
    Ctrl(Key::Z),
    Inspect(Linked(3, [450, 250, 200], 1500)),
    Ctrl(Key::Y),
    Inspect(Linked(3, [450, 250, 200], 1600)),
    Ctrl(Key::S),
    Close,
    Back,
    OpenFile,
    Inspect(Linked(3, [450, 250, 200], 1600)),
    Ctrl(Key::Num2),
    Fit,
    KeyPress(Key::P),
    Point([5.5, -0.2, 1.125]),
    Hover([6.5, -0.25, 1.125]),
    Travel(50),
    KeyPress(Key::Escape),
    Inspect(Linked(3, [450, 250, 200], 1600)),
    KeyPress(Key::P),
    Point([5.5, -0.2, 1.125]),
    Point([6.5, -0.25, 1.125]),
    Inspect(Linked(3, [450, 250, 250], 1600)),
    Ctrl(Key::Z),
    Inspect(Linked(3, [450, 250, 200], 1600)),
    Ctrl(Key::Y),
    Inspect(Linked(3, [450, 250, 250], 1600)),
    Ctrl(Key::S),
    Close,
    Back,
    OpenFile,
    Inspect(Linked(3, [450, 250, 250], 1600)),
    Ctrl(Key::Num2),
    Fit,
    KeyPress(Key::P),
    Point([5.5, -0.25, 1.125]),
    Point([5.5, -0.45, 1.875]),
    Inspect(Linked(3, [450, 250, 450], 1600)),
    Point([5.5, -0.45, 1.125]),
    Hover([6.5, -0.25, 1.125]),
    Travel(-200),
    Text("+100mm"),
    Enter,
    Inspect(Linked(3, [450, 250, 550], 1600)),
    Point([5.5, -0.55, 1.125]),
    Text("-400mm"),
    Enter,
    Inspect(Linked(3, [450, 250, 150], 1600)),
    Ctrl(Key::Z),
    Inspect(Linked(3, [450, 250, 550], 1600)),
    Ctrl(Key::Y),
    Inspect(Linked(3, [450, 250, 150], 1600)),
    Ctrl(Key::S),
    Close,
    Back,
    OpenFile,
    Inspect(Linked(3, [450, 250, 150], 1600)),
    Close,
    Back,
];

impl Room {
    pub(super) fn guided() -> Self {
        Self {
            guided: true,
            ..Self::default()
        }
    }
    pub(super) fn is_guided(&self) -> bool {
        self.guided
    }
    fn event(&self, i: usize) -> Option<Input> {
        if self.divided {
            return REUSE.iter().chain(FINISH).nth(i).copied();
        }
        let window = if self.guided {
            GUIDED_START
        } else {
            FREE_START
        };
        START
            .iter()
            .chain(window)
            .chain(MAKE_WINDOW)
            .chain(FINISH)
            .nth(i)
            .copied()
    }
    fn name(&self) -> &'static str {
        if self.guided {
            GUIDED
        } else if self.divided {
            DIVIDED
        } else {
            NAME
        }
    }
    pub(super) fn pending(&self) -> bool {
        self.event(self.step).is_some()
    }
    pub(super) fn expects_rejection(&self) -> bool {
        matches!(self.event(self.step), Some(Refused))
    }
}

impl Replay {
    fn inspect_room(&mut self, shape: Shape) -> Result<(), String> {
        let bytes = self.app.native.as_ref().unwrap().save(
            self.app.session.as_deref().unwrap(),
            self.app.modeling.revision().unwrap(),
            None,
        )?;
        let file = Document::from_fm(&bytes).map_err(|e| e.message)?;
        let drawing = file
            .drawing(&mut DrawingCache::default())
            .map_err(|e| e.message)?;
        let [item] = drawing.items.as_slice() else {
            return Err(format!(
                "expected one connected object at {shape:?}, found {}",
                drawing.items.len()
            ));
        };
        let id = self
            .room
            .owner
            .get_or_insert_with(|| item.object.id.to_owned());
        check(item.object.id == *id, "room object identity changed")?;
        let mesh = &drawing.definitions[item.definition.unwrap()];
        let actual = [mesh.points().len(), mesh.edges().len(), mesh.face_count()];
        check(
            actual == shape.counts(self.room.divided),
            &format!("{shape:?} got {actual:?}"),
        )?;
        check(file.export_fm() == bytes, "room FM round trip")?;
        if matches!(self.room.event(self.room.step - 1), Some(OpenFile)) {
            let disk = std::fs::read(self.path.with_file_name(self.room.name()))
                .map_err(|e| e.to_string())?;
            check(
                !self.app.can_undo && !self.app.dirty && bytes == disk,
                "room reopen differs from disk",
            )?;
        }
        // Ctrl+S captures the actual camera independently of modeling
        // history. Use one view for the byte-for-byte model comparison.
        let mut bytes = Vec::new();
        file.write_fm_with_view(&mut bytes, &Default::default())
            .map_err(|e| e.to_string())?;
        if matches!(self.room.event(self.room.step), Some(Sill)) {
            let [guide] = drawing.guides else {
                return Err("T must create a single horizontal sill guide".into());
            };
            check(
                guide.direction.is_some_and(|[x, y, z]| {
                    (x.abs() - 1.).abs() < 1e-8 && y.abs() < 1e-8 && z.abs() < 1e-8
                }) && guide.point[1].abs() < 0.00005
                    && (guide.point[2] - 0.9).abs() < 0.00005,
                &format!("expected a 900 mm guide on the front wall, got {guide:?}"),
            )?;
            let (_, ring) = self
                .room
                .states
                .iter_mut()
                .find(|(s, _)| *s == Ring)
                .ok_or("missing original band")?;
            let old: Value = serde_json::from_slice(ring).map_err(|e| e.to_string())?;
            let mut next: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
            next["scene"]
                .as_object_mut()
                .ok_or("missing room scene")?
                .remove("guides");
            check(
                next["scene"] == old["scene"],
                "T may add only the sill, not change the room",
            )?;
            // Undo of the next R must restore the ring WITH the guide.
            *ring = bytes.clone();
            self.room.sill = Some(guide.clone());
        }
        if let Some(guide) = &self.room.sill {
            check(
                drawing.guides == std::slice::from_ref(guide),
                "preserve the original sill guide across history and reopen",
            )?;
        }
        if let Some((_, previous)) = self.room.states.iter().find(|(state, _)| *state == shape) {
            check(
                previous == &bytes,
                &format!("history mismatch at {shape:?}"),
            )?;
        } else {
            self.room.states.push((shape, bytes));
        }
        let at = |p: [f64; 3]| {
            mesh.points().iter().any(|&v| {
                item.world
                    .transform_point(v)
                    .into_iter()
                    .zip(p)
                    .all(|(a, b)| (a - b).abs() < 0.00005)
            })
        };
        for p in [[0., 0., 0.], [0., 6., 0.], [8., 0., 0.], [8., 6., 0.]] {
            check(at(p), &format!("footprint missing {p:?}"))?;
        }
        if !matches!(shape, Footprint | Offset) {
            for p in [[0.2, 0.2, 0.], [7.8, 5.8, 3.], [8., 6., 3.]] {
                check(at(p), &format!("band lost {p:?}"))?;
            }
        }
        if shape == Ring {
            // All four sides of the floor must share the actual endpoint IDs
            // and a single edge with the inner walls, not just coordinates.
            let mut corners = [0; 4];
            for (slot, [x, y]) in
                corners
                    .iter_mut()
                    .zip([[0.2, 0.2], [7.8, 0.2], [7.8, 5.8], [0.2, 5.8]])
            {
                let mut ids = mesh.points().iter().enumerate().filter_map(|(i, &point)| {
                    let [a, b, z] = item.world.transform_point(point);
                    ((a - x).abs() < 0.00005 && (b - y).abs() < 0.00005 && z.abs() < 0.00005)
                        .then_some(i)
                });
                *slot = ids.next().ok_or("missing floor corner")?;
                check(ids.next().is_none(), "duplicate floor corner")?;
            }
            for i in 0..4 {
                let a = corners[i];
                let b = corners[(i + 1) % 4];
                let shared = |u, v| [u, v] == [a, b] || [u, v] == [b, a];
                check(
                    mesh.edges().iter().filter(|&&[u, v]| shared(u, v)).count() == 1,
                    "missing or duplicate floor edge",
                )?;
                let mut floor = false;
                let mut wall = false;
                for f in 0..mesh.face_count() {
                    let Some(ring) = mesh.face_loops(f).next() else {
                        continue;
                    };
                    if ring
                        .iter()
                        .zip(ring.iter().cycle().skip(1))
                        .any(|(&u, &v)| shared(u, v))
                    {
                        floor |= ring.len() == 4 && corners.iter().all(|c| ring.contains(c));
                        wall |= ring.iter().any(|&j| {
                            (item.world.transform_point(mesh.points()[j])[2] - 3.).abs() < 0.00005
                        });
                    }
                }
                check(
                    floor && wall,
                    "the floor and inner wall must use the same original edge",
                )?;
            }
        }
        if self.room.divided {
            for y in [1.5, 1.8] {
                check(at([7.8, y, 0.]), "original floor split disappeared")?;
            }
        }
        if matches!(shape, Border | BorderFromFace) {
            for p in [[8., 1.2, 0.], [8., 2.1, 0.], [8., 1.2, 2.1], [8., 2.1, 2.1]] {
                check(at(p), &format!("border missing {p:?}"))?;
            }
        }
        if shape == Sectioned {
            check(
                at([4., 0., 0.]) && at([4., 0., 3.]),
                "missing divided wall edge",
            )?;
        }
        let levels = match shape {
            Relief(h, ..) => Some(h),
            Linked(count, h, _) => {
                let cap = h[0];
                check(
                    at([4.05, 0., 2.25]) && !at([4., 0., 2.25]),
                    "wrong linked vertex",
                )?;
                for z in [2.25, 3.] {
                    let x = if count < 2 { 7. } else { 7.1 };
                    check(at([x, 0., z]), "wrong linked edge")?;
                }
                check(at([7., 0., 1.5]), "neighbor moved with linked edge")?;
                for x in [5., 6.] {
                    for z in [1.5, 2.25] {
                        check(at([x, -f64::from(cap) / 1000., z]), "wrong linked face")?;
                    }
                }
                Some(h)
            }
            _ => None,
        };
        if let Some(heights) = levels {
            let mut stops = vec![0];
            for (i, mm) in heights.into_iter().enumerate() {
                let y = -f64::from(mm) / 1000.;
                let [x, z] = [[5., 2.25], [7., 0.75], [5., 0.75]][i];
                check(at([x, y, z]), &format!("facade corner at {x} {y} {z}"))?;
                if mm != 0 {
                    stops.push(mm);
                }
            }
            let stations: Vec<_> = mesh
                .points()
                .iter()
                .enumerate()
                .filter_map(|(i, &p)| {
                    let [x, y, z] = item.world.transform_point(p);
                    ((x - 6.).abs() < 0.00005 && (z - 1.5).abs() < 0.00005).then_some((i, -y))
                })
                .collect();
            stops.sort_unstable();
            stops.dedup();
            check(
                stations.len() == stops.len(),
                "coincident or missing shared stations",
            )?;
            let mut previous = None;
            for mm in stops {
                let &(id, _) = stations
                    .iter()
                    .find(|(_, y)| (y - f64::from(mm) / 1000.).abs() < 0.00005)
                    .ok_or("missing common station")?;
                if let Some(a) = previous {
                    check(
                        mesh.edges()
                            .iter()
                            .filter(|&&e| e == [a, id] || e == [id, a])
                            .count()
                            == 1,
                        "missing or doubled spine edge",
                    )?;
                }
                previous = Some(id);
            }
        }
        let dims = match shape {
            Open(w, d) | Relief(_, w, d) => Some((w, d)),
            Linked(_, _, w) => Some((w, 1000)),
            Facade(_) => Some((1400, 950)),
            Sectioned => Some((1200, 900)),
            _ => None,
        };
        if let Some((win, door)) = dims {
            let x = 1.4 + f64::from(win) / 1000.;
            let y = 1.2 + f64::from(door) / 1000.;
            for depth in [0., 0.2] {
                for p in [
                    [1.4, depth, 0.9],
                    [x, depth, 2.4],
                    [x, depth, 0.9],
                    [8. - depth, 1.2, 0.],
                    [8. - depth, y, 2.1],
                    [8. - depth, y, 0.],
                ] {
                    check(at(p), &format!("{shape:?} missing rim vertex {p:?}"))?;
                }
            }
        }
        if dims.is_some() {
            let opening = mesh.opening().ok_or("lost opening controls")?;
            check(
                opening.panel.is_none() && opening.rims.len() == 7,
                "duplicate or missing opening grips",
            )?;
        }
        Ok(())
    }

    pub(super) fn room_cycle(&mut self, ctx: &Context, raw: &mut RawInput) -> Result<(), String> {
        let event = self
            .room
            .event(self.room.step)
            .ok_or("room replay finished")?;
        let path = self.path.with_file_name(self.room.name());
        if self.room.button == 0 {
            eprintln!(
                "{} {} {event:?} tool={:?} value={:?} revision={:?}",
                if self.room.guided {
                    "guide-room"
                } else if self.room.divided {
                    "divided"
                } else {
                    "room"
                },
                self.room.step,
                self.app.tool,
                self.app.value_text,
                self.app.modeling.revision()
            );
        }
        match event {
            OpenFile => {
                if self.room.step == 0 && !self.room.divided {
                    std::fs::File::create_new(&path)
                        .and_then(|mut f| f.write_all(&Document::default().export_fm()))
                        .map_err(|e| e.to_string())?;
                }
                let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
                self.app.open_picked_project(
                    ctx,
                    crate::api::PickedFile {
                        name: self.room.name().into(),
                        path: Some(path),
                        bytes,
                    },
                );
            }
            Close => {
                check(
                    !self.app.dirty && self.app.document_path.as_ref() == Some(&path),
                    "room not saved",
                )?;
                self.app.run(ctx, Action::CloseProject);
            }
            Back => check(
                self.app.document_path.as_ref() == Some(&self.path) && self.app.objects.is_empty(),
                "room tab still open",
            )?,
            KeyPress(k) => key(raw, k, Modifiers::NONE),
            LinkedMode => key(raw, Key::M, Modifiers::SHIFT),
            Held(kind) => check(
                matches!(&self.app.gesture, Gesture::MoveLinked { grip, .. } if grip.kind == kind),
                &format!("missed linked {kind}"),
            )?,
            Ctrl(k) => key(raw, k, Modifiers::CTRL | Modifiers::COMMAND),
            Fit => key(raw, Key::Z, Modifiers::SHIFT),
            TapCtrl => crate::note_control_press(true),
            CutMode(armed) => check(
                matches!(self.app.gesture, Gesture::Idle)
                    && self.app.alternate_mode == armed
                    && self.app.selected.len() == 1,
                "one-shot cut mode on the selected object",
            )?,
            CutFinished => check(
                matches!(self.app.gesture, Gesture::Idle)
                    && !self.app.alternate_mode
                    && self.app.selected.is_empty()
                    && self.app.part_selection.is_none(),
                "a cut should clear the invalidated face without selecting its entire owner",
            )?,
            BoundCut => check(
                matches!(self.app.gesture, Gesture::Cut { .. }),
                "wall cut not bound",
            )?,
            StartCut(p) | Point(p) => {
                self.pointer(raw, p, [None, Some(true), Some(false)][self.room.button])?;
                if matches!(event, StartCut(_)) {
                    let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
                    raw.modifiers = ctrl;
                    if let Some(Event::PointerButton { modifiers, .. }) = raw.events.last_mut() {
                        *modifiers = ctrl;
                    }
                }
                self.room.button = (self.room.button + 1) % 3;
            }
            Hover(p) => self.pointer(raw, p, None)?,
            Text(v) => raw.events.push(Event::Text(v.into())),
            Enter => {
                check(!self.app.value_text.is_empty(), "room dimension box empty")?;
                key(raw, Key::Enter, Modifiers::NONE);
            }
            Inspect(shape) => self.inspect_room(shape)?,
            TapeLine => check(
                self.app.tool == Tool::Tape
                    && self.app.tape_mode == crate::app::TapeMode::Lines
                    && matches!(self.app.gesture, Gesture::Idle),
                "T starts in guide line mode away from the source edge",
            )?,
            SillSource => check(
                matches!(self.app.gesture,Gesture::TapeGuide {start,source}
                    if start[1].abs()<0.00005 && start[2].abs()<0.00005
                    && source.iter().all(|p|p[1].abs()<0.00005 && p[2].abs()<0.00005)
                    && (source[0][0]-source[1][0]).abs()>0.1),
                "T picks the horizontal edge at the foot of the visible front wall",
            )?,
            Sill => self.inspect_room(Ring)?,
            FaceBound => {
                let Gesture::Drawing(anchor, Some(_)) = &self.app.gesture else {
                    return Err("free rectangle instead of room face".into());
                };
                let Some(Point(mut expected)) = self.room.event(self.room.step - 1) else {
                    return Err("missing rectangle start".into());
                };
                let axis = usize::from(expected[1] == 0.);
                if expected[2] == 0.01 {
                    expected[2] = 0.;
                }
                if self.room.guided && expected == NEAR_SILL {
                    check(
                        self.room.sill.is_some(),
                        "missing T guide before starting R",
                    )?;
                    expected[2] = 0.9;
                }
                check(
                    anchor.normal[axis].abs() > 0.99999
                        && anchor
                            .position
                            .into_iter()
                            .zip(expected)
                            .all(|(v, w)| (v - f64::from(w)).abs() < 0.00005),
                    &format!("room start {:?} at {expected:?}", anchor),
                )?;
            }
            Travel(mm) => check(
                matches!(self.app.gesture, Gesture::Extrude { .. })
                    && (self.app.value_extrusion * 1000. - f64::from(mm)).abs() < 0.0001,
                &format!("inferred {} m, expected {mm} mm", self.app.value_extrusion),
            )?,
            Depth(touching) => {
                let Gesture::Extrude {
                    stop,
                    region: Some(_),
                    ..
                } = &self.app.gesture
                else {
                    return Err("missed local room panel".into());
                };
                let limit = stop.map(|value| (value.depth_m, value.through_only));
                check(
                    limit.is_some_and(|(depth, only)| {
                        let units = &self.app.units.document;
                        (depth - 0.2).abs() < 0.00005
                            && only == touching
                            && units
                                .through_input(depth)
                                .and_then(|tip| units.parse_native("length", &tip))
                                .is_some_and(|v| v as f32 == -0.2_f32)
                    }),
                    &format!("invalid P depth {limit:?}"),
                )?;
            }
            Rim => check(
                matches!(self.app.gesture, Gesture::MoveBoundary { .. }),
                "missed room grip",
            )?,
            Refused => check(
                self.app
                    .error
                    .take()
                    .is_some_and(|e| e.starts_with("贴边分区"))
                    && matches!(self.app.gesture, Gesture::Idle),
                "partial span not safely rejected",
            )?,
        }
        if self.room.button == 0 {
            self.room.step += 1;
            if !self.room.pending() && !self.room.divided && !self.room.guided {
                let (_, seed) = self
                    .room
                    .states
                    .iter()
                    .find(|(s, _)| *s == Window)
                    .ok_or("window state missing")?;
                let bytes =
                    divided_seed(seed, self.room.owner.as_deref().ok_or("missing room id")?)?;
                std::fs::File::create_new(self.path.with_file_name(DIVIDED))
                    .and_then(|mut f| f.write_all(&bytes))
                    .map_err(|e| e.to_string())?;
                self.room.states.clear();
                self.room.divided = true;
                self.room.step = 0;
            }
        }
        self.skip = 2;
        Ok(())
    }
}
