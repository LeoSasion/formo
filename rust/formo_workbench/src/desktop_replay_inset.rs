// SPDX-License-Identifier: GPL-3.0-or-later
//! Only the initial inclined sheet is prepared. Real input draws and
//! raises a concave outline on it, then exercises both history steps.
//! A second sheet is pulled into a slab and pierced using two different
//! contours, first with pointer inference and then a measured input.
use super::super::Action;
use super::*;
use formo_core::model::Access;

const NAME: &str = "inclined.fm";
const A: [f32; 3] = [0.5, 0.5, 0.25];
const B: [f32; 3] = [3.5, 0.5, 0.25];
const SMALL: [f32; 3] = [4.2, 2.85, 1.425];
const C: [f32; 3] = [3.75, 2.5, 1.25];
const INSIDE: [f32; 3] = [1.25, 1.25, 0.625];
#[derive(Clone, Copy, Debug)]
enum Input {
    NewSlab,
    NewGrid,
    NewWire,
    NewDiagonal,
    NewSlide,
    NewTerrace,
    NewLevel,
    NewRow,
    ThroughHint(f64, bool),
    Patch,
    OnRim,
    OnDivider,
    MouseCut,
    Open,
    Close,
    Fit,
    Top,
    Tap,
    Press(Key),
    Ctrl(Key),
    Shift(Key),
    Hover([f32; 3]),
    Pick([f32; 3]),
    Held([f32; 3]),
    Text(&'static str),
    Pending(usize),
    Check(usize),
    Release,
    Back,
}
use Input::*;
const INITIAL: &[Input] = &[
    Open,
    Top,
    Fit,
    Press(Key::Space),
    Pick(INSIDE),
    Press(Key::L),
    Held(A),
    Pending(1),
    Pick(B),
    Pending(2),
    Ctrl(Key::Z),
    Pending(1),
    Press(Key::Escape),
    Check(0),
    Tap,
    Pick(A),
    Pending(1),
    Press(Key::ArrowRight),
    Hover(B),
    Text("+3000mm"),
    Press(Key::Enter),
    Pending(2),
    Pick([3.5, 2., 1.]),
    Pick([2., 2., 1.]),
    Pick([2., 3., 1.5]),
    Pick([0.5, 3., 1.5]),
    Pending(6),
    Pick(A),
    Check(1),
    Ctrl(Key::Z),
    Check(0),
    Ctrl(Key::Y),
    Check(1),
    Press(Key::P),
    Pick(INSIDE),
    Text("+300mm"),
    Press(Key::Enter),
    Check(2),
    Ctrl(Key::Z),
    Check(1),
    Ctrl(Key::Y),
    Check(2),
    // Branch the history by drawing a second, disjoint loop. A new
    // triangle may not disable pulling the concave face or vice versa.
    Ctrl(Key::Z),
    Check(1),
    Press(Key::Space),
    Pick(SMALL),
    Press(Key::L),
    Tap,
    Pick(C),
    Pick([4.65, 2.5, 1.25]),
    Pick([4.2, 3.5, 1.75]),
    Pick(C),
    Check(3),
    Ctrl(Key::Z),
    Check(1),
    Ctrl(Key::Y),
    Check(3),
    Press(Key::P),
    Pick(INSIDE),
    Text("+300mm"),
    Press(Key::Enter),
    Check(4),
    Ctrl(Key::Z),
    Check(3),
    Ctrl(Key::Y),
    Check(4),
    Ctrl(Key::S),
    Close,
    Back,
    Open,
    Check(4),
    Top,
    Fit,
    Press(Key::P),
    Pick(SMALL),
    Text("-150mm"),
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
    Release,
    // Start with only the same inclined sheet. Draw the openings after
    // the real pointer and signed height input have formed the solid.
    NewSlab,
    Open,
    Check(0),
    Top,
    Fit,
    Press(Key::P),
    Pick(INSIDE),
    Text("+223.6068mm"),
    Press(Key::Enter),
    Check(1),
    Ctrl(Key::Z),
    Check(0),
    Ctrl(Key::Y),
    Check(1),
    Press(Key::Space),
    Pick([1., 0.9, 0.7]),
    Press(Key::L),
    Tap,
    Pick([0.5, 0.4, 0.45]),
    Pick([1.8, 0.4, 0.45]),
    Pick([1., 2.1, 1.3]),
    Pick([0.5, 0.4, 0.45]),
    Check(2),
    Press(Key::P),
    Pick([1., 0.9, 0.7]),
    ThroughHint(0., false),
    Press(Key::Escape),
    Check(2),
    Press(Key::P),
    Pick([1., 0.9, 0.7]),
    ThroughHint(0., false),
    // The click is near the projected endpoint. A raw drag to this
    // point is short of the rear surface. No distance is entered.
    Pick([1., 0.982, 0.5]),
    Check(3),
    Ctrl(Key::Z),
    Check(2),
    Ctrl(Key::Y),
    Check(3),
    Ctrl(Key::S),
    Close,
    Back,
    Open,
    Check(3),
    Top,
    Fit,
    Press(Key::Space),
    Pick([2.5, 1.8, 1.15]),
    Press(Key::L),
    Tap,
    Pick([2.2, 0.5, 0.5]),
    Pick([4.4, 0.5, 0.5]),
    Pick([4.4, 1.3, 0.9]),
    Pick([3.1, 1.3, 0.9]),
    Pick([3.1, 2.6, 1.55]),
    Pick([2.2, 2.6, 1.55]),
    Pick([2.2, 0.5, 0.5]),
    Check(4),
    Ctrl(Key::Z),
    Check(3),
    Ctrl(Key::Y),
    Check(4),
    Press(Key::P),
    Pick([2.5, 1.8, 1.15]),
    ThroughHint(0., false),
    Text("-100mm"),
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
    Top,
    Fit,
    // The picked face is now on an existing set of six side walls.
    Press(Key::P),
    Pick([2.5, 1.8, 1.0381966]),
    ThroughHint(0.1, false),
    Text("+40mm"),
    Press(Key::Enter),
    Check(6),
    Ctrl(Key::Z),
    Check(5),
    Ctrl(Key::Y),
    Check(6),
    Press(Key::P),
    Pick([2.5, 1.8, 1.082918]),
    ThroughHint(0.06, true),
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
    Top,
    Fit,
    Press(Key::M),
    Pick([1.05, 0.4, 0.45]),
    OnRim,
    Hover([1.05, 0.23, 0.365]),
    Press(Key::Escape),
    Check(7),
    Press(Key::M),
    Pick([1.05, 0.4, 0.45]),
    OnRim,
    Pick([1.05, 0.23, 0.365]),
    MouseCut,
    Ctrl(Key::Z),
    Check(7),
    Press(Key::M),
    Pick([1.05, 0.4, 0.45]),
    OnRim,
    Text("+190.06578mm"),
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
    Top,
    Fit,
    Press(Key::M),
    Pick([3.1, 1.8, 1.15]),
    OnRim,
    // Within snap range of the long edge midpoint at x=3.30.
    Pick([3.32, 1.8, 1.15]),
    Check(9),
    Ctrl(Key::Z),
    Check(8),
    Ctrl(Key::Y),
    Check(9),
    Ctrl(Key::S),
    Close,
    Back,
    Open,
    Check(9),
    Close,
    Back,
    NewGrid,
    Open,
    Check(0),
    Top,
    Fit,
    Press(Key::Space),
    Pick(INSIDE),
    Press(Key::L),
    Held([2.5, 0., 0.]),
    Pick([2.5, 4., 2.]),
    Check(1),
    Held([0., 2., 1.]),
    Hover([5., 2., 1.]),
    Press(Key::Escape),
    Check(1),
    Held([0., 2., 1.]),
    Press(Key::ArrowRight),
    Pick([5., 2., 1.]),
    Check(2),
    Ctrl(Key::Z),
    Check(1),
    Ctrl(Key::Y),
    Check(2),
    Held([1.25, 4., 2.]),
    Pick([1.25, 0., 0.]),
    Check(3),
    Ctrl(Key::Z),
    Check(2),
    Ctrl(Key::Y),
    Check(3),
    Ctrl(Key::S),
    Close,
    Back,
    Open,
    Check(3),
    Top,
    Fit,
    Press(Key::Space),
    Pick([3.75, 1., 0.5]),
    Press(Key::L),
    Held([5., 1., 0.5]),
    Pick([0., 1., 0.5]),
    Check(4),
    Ctrl(Key::Z),
    Check(3),
    Ctrl(Key::Y),
    Check(4),
    Ctrl(Key::S),
    Close,
    Back,
    Open,
    Check(4),
    Top,
    Fit,
    Press(Key::P),
    Pick([1.875, 1.5, 0.75]),
    Patch,
    Press(Key::Escape),
    Check(4),
    Press(Key::P),
    Pick([1.875, 1.5, 0.75]),
    Patch,
    Text("+223.6068mm"),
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
    Top,
    Fit,
    Press(Key::P),
    Pick([1.875, 1.4, 0.95]),
    Patch,
    Text("-111.8034mm"),
    Press(Key::Enter),
    Check(6),
    Ctrl(Key::Z),
    Check(5),
    Ctrl(Key::Y),
    Check(6),
    Ctrl(Key::S),
    Close,
    Back,
    Open,
    Check(6),
    Close,
    Back,
    Release,
    NewDiagonal,
    Open,
    Check(0),
    Top,
    Fit,
    Press(Key::Space),
    Pick([0.625, 0.5, 0.25]),
    Press(Key::L),
    Held([0., 0., 0.]),
    Pick([5., 4., 2.]),
    Check(1),
    Ctrl(Key::Z),
    Check(0),
    Ctrl(Key::Y),
    Check(1),
    Ctrl(Key::S),
    Close,
    Back,
    Open,
    Check(1),
    Top,
    Fit,
    Press(Key::P),
    Pick([2.1, 1.3, 0.65]),
    Patch,
    Text("+223.6068mm"),
    Press(Key::Enter),
    Check(2),
    Ctrl(Key::Z),
    Check(1),
    Ctrl(Key::Y),
    Check(2),
    Ctrl(Key::S),
    Close,
    Back,
    Open,
    Check(2),
    Close,
    Back,
    NewSlide,
    Open,
    Check(0),
    Top,
    Fit,
    Press(Key::M),
    Pick([2.5, 1.4, 0.7]),
    OnDivider,
    Hover([2.85, 1.4, 0.7]),
    Press(Key::Escape),
    Check(0),
    Press(Key::M),
    Pick([2.5, 1.4, 0.7]),
    OnDivider,
    Text("+350mm"),
    Press(Key::Enter),
    Check(1),
    Ctrl(Key::Z),
    Check(0),
    Ctrl(Key::Y),
    Check(1),
    Ctrl(Key::S),
    Close,
    Back,
    Open,
    Check(1),
    Top,
    Fit,
    Press(Key::M),
    Pick([2., 1., 0.5]),
    OnDivider,
    Text("+223.6068mm"),
    Press(Key::Enter),
    Check(2),
    Ctrl(Key::Z),
    Check(1),
    Ctrl(Key::Y),
    Check(2),
    Press(Key::P),
    Pick([2., 1.55, 0.775]),
    Patch,
    Text("+223.6068mm"),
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
    Check(3),
    Close,
    Back,
];

// Keep the parameter sequences separate from the common keyboard,
// history and save/reopen checks. Every hit uses the current camera.
fn neighboring_pulls(events: &mut Vec<Input>, sheet: Input, pulls: &[([f32; 3], &'static str)]) {
    events.extend([sheet, Open, Check(0), Top, Fit]);
    for (i, &(point, text)) in pulls.iter().enumerate() {
        events.extend([
            Press(Key::P),
            Pick(point),
            Patch,
            Text(text),
            Press(Key::Enter),
            Check(i + 1),
            Ctrl(Key::Z),
            Check(i),
            Ctrl(Key::Y),
            Check(i + 1),
        ]);
        if i + 1 == pulls.len() / 2 {
            events.extend([Ctrl(Key::S), Close, Back, Open, Check(i + 1), Top, Fit]);
        }
    }
    events.extend([
        Ctrl(Key::S),
        Close,
        Back,
        Open,
        Check(pulls.len()),
        Close,
        Back,
    ]);
}

static EVENTS: std::sync::LazyLock<Vec<Input>> = std::sync::LazyLock::new(|| {
    let mut events = INITIAL.to_vec();
    let center = [1.875, 1.5, 0.75];
    let right = [3.75, 1.5, 0.75];
    let raised = [3.75, 1.45, 0.975];
    let middle = [1.875, 1.45, 0.975];
    let up = "+223.6068mm";
    neighboring_pulls(
        &mut events,
        NewTerrace,
        &[
            (center, "+447.2136mm"),
            (right, up),
            ([1.875, 1.45, 1.225], "-111.8034mm"),
            (raised, "-55.9017mm"),
        ],
    );
    neighboring_pulls(
        &mut events,
        NewLevel,
        &[
            (center, up),
            (right, up),
            (middle, "-55.9017mm"),
            (raised, "+111.8034mm"),
        ],
    );
    // Raise the two end panels first. The center has to meet both
    // ledges in one operation and detach both when lowered on reopen.
    neighboring_pulls(
        &mut events,
        NewRow,
        &[
            ([0.625, 1.5, 0.75], up),
            (right, up),
            (center, up),
            (middle, "-55.9017mm"),
            (raised, "+111.8034mm"),
            ([0.625, 1.45, 0.975], "+55.9017mm"),
        ],
    );
    events.extend([
        NewWire,
        Open,
        Check(0),
        Top,
        Fit,
        Shift(Key::M),
        Pick([3., 1., 0.5]),
        Press(Key::ArrowRight),
        Text("250mm"),
        Press(Key::Enter),
        Release,
        Check(1),
        Ctrl(Key::Z),
        Check(0),
        Ctrl(Key::Y),
        Check(1),
        Ctrl(Key::S),
        Close,
        Back,
        Open,
        Check(1),
        Top,
        Fit,
        Pick([3.25, 1., 0.5]),
        Shift(Key::J),
        Check(2),
        Ctrl(Key::Z),
        Check(1),
        Ctrl(Key::Y),
        Check(2),
        Press(Key::P),
        Pick([0.5, 1., 0.5]),
        Text("+223.6068mm"),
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
        Check(3),
        Close,
        Back,
    ]);
    events.push(Release);
    events
});

#[derive(Clone, Copy, Default, PartialEq)]
enum Sheet {
    #[default]
    Profile,
    Slab,
    Grid,
    Diagonal,
    Slide,
    Terrace,
    Level,
    Row,
    Wire,
}

#[derive(Default)]
pub(super) struct Inset {
    sheet: Sheet,
    step: usize,
    button: usize,
    states: Vec<Vec<u8>>,
    owner: Option<String>,
}

impl Inset {
    fn name(&self) -> &'static str {
        match self.sheet {
            Sheet::Slab => "sloping-through.fm",
            Sheet::Profile => NAME,
            Sheet::Grid => "inclined-grid.fm",
            Sheet::Diagonal => "through-junctions.fm",
            Sheet::Slide => "sliding-seam.fm",
            Sheet::Terrace => "shared-wall.fm",
            Sheet::Level => "level-wall.fm",
            Sheet::Row => "connected-row.fm",
            Sheet::Wire => "inclined-wire.fm",
        }
    }

    pub(super) fn pending(&self) -> bool {
        self.step < EVENTS.len()
    }
}

fn check_cut_through(bytes: &[u8], id: &str, stage: usize) -> Result<(), String> {
    if stage == 0 {
        return Ok(());
    }
    let mut current = Document::from_fm(bytes).map_err(|e| e.message)?;
    let target = json!({"id":id});
    let rays = [
        [1000, 900],
        [2500, 1800],
        [3900, 1100],
        [4000, 2200],
        [2900, 3500],
        [1000, 380],
        [3250, 2000],
    ]
    .map(|[x, y]| {
        json!({
            "origin":[x,y,6000],"direction":[0,0,-1],"max_distance":9000
        })
    });
    let req = json!({"version":1,"base":current.status().revision,"unit":"mm","action":"query","steps":[
        {"op":"trace_rays","targets":[target],"rays":rays,"limit":8},
        {"op":"inspect","target":target}
    ]});
    let reply = current.execute_json(Access::OWNER, req.to_string().as_bytes());
    if let Some(error) = reply.error {
        return Err(error.message);
    }
    let hits = json!(reply.results[0])["items"].clone();
    let topo = json!(reply.results[1])["topology"].clone();
    for (i, n) in [
        if stage >= 3 { 0 } else { 2 },
        if stage >= 7 { 0 } else { 2 },
        if stage >= 7 { 0 } else { 2 },
        2,
        2,
        if stage >= 8 { 0 } else { 2 },
        if stage >= 9 { 0 } else { 2 },
    ]
    .into_iter()
    .enumerate()
    {
        check(
            hits[i]["total"] == n,
            &format!("unexpected surface count {stage} at {i}: {}", hits[i]),
        )?;
    }
    let first = if stage >= 8 {
        1.43 * 1.87 * 0.5
    } else if stage >= 3 {
        1.3 * 1.7 * 0.5
    } else {
        0.
    };
    let height = match stage {
        5 => 0.1 * 1.25_f64.sqrt(),
        6 => 0.06 * 1.25_f64.sqrt(),
        7.. => 0.25,
        _ => 0.,
    };
    let width = if stage >= 9 { 1.10 } else { 0.9 };
    let expected = (20. - first) * 0.25 - (2.2 * 0.8 + width * 1.3) * height;
    check(
        topo["watertight"] == true
            && topo["consistent_winding"] == true
            && (topo["volume_m3"].as_f64().unwrap_or_default() - expected).abs() < 0.0003,
        &format!("unexpected slab after {stage}: {topo}"),
    )?;
    Ok(())
}

impl Replay {
    fn check_inset(&mut self, stage: usize) -> Result<(), String> {
        let bytes = self.app.native.as_ref().unwrap().save(
            self.app.session.as_deref().unwrap(),
            self.app.modeling.revision().unwrap(),
            None,
        )?;
        let doc = Document::from_fm(&bytes).map_err(|e| e.message)?;
        let picture = doc
            .drawing(&mut DrawingCache::default())
            .map_err(|e| e.message)?;
        let [item] = picture.items.as_slice() else {
            return Err("profile changed object count".into());
        };
        let owner = self
            .inset
            .owner
            .get_or_insert_with(|| item.object.id.clone());
        let mesh = &picture.definitions[item.definition.unwrap()];
        let shape = [mesh.points().len(), mesh.edges().len(), mesh.face_count()];
        let diagonal = self.inset.sheet == Sheet::Diagonal;
        let sliding = self.inset.sheet == Sheet::Slide;
        let level = self.inset.sheet == Sheet::Level;
        let row = self.inset.sheet == Sheet::Row;
        let terrace = self.inset.sheet == Sheet::Terrace || level || row;
        let wire = self.inset.sheet == Sheet::Wire;
        let expected = if wire {
            [[8, 8, 0], [8, 8, 0], [8, 8, 1], [16, 24, 10]][stage]
        } else if row {
            [
                [16, 24, 9],
                [20, 32, 14],
                [24, 40, 19],
                [24, 42, 21],
                [28, 48, 23],
            ][stage.min(4)]
        } else if level && stage == 2 {
            [22, 37, 17]
        } else if terrace {
            [[16, 24, 9], [20, 32, 13], [24, 40, 18]][stage.min(2)]
        } else if sliding {
            if stage == 3 {
                [20, 32, 13]
            } else {
                [16, 24, 9]
            }
        } else if diagonal {
            [[16, 24, 9], [16, 27, 12], [19, 33, 15]][stage]
        } else if self.inset.sheet == Sheet::Grid {
            [
                [4, 4, 1],
                [6, 7, 2],
                [9, 12, 4],
                [12, 17, 6],
                [16, 24, 9],
                [20, 32, 13],
                [20, 32, 13],
            ][stage]
        } else if self.inset.sheet == Sheet::Slab {
            [
                [4, 4, 1],
                [8, 12, 6],
                [11, 15, 7],
                [14, 21, 9],
                [20, 27, 10],
                [26, 39, 16],
                [26, 39, 16],
                [26, 39, 15],
                [26, 39, 15],
                [26, 39, 15],
            ][stage]
        } else {
            [
                [4, 4, 1],
                [10, 10, 2],
                [16, 22, 8],
                [13, 13, 3],
                [19, 25, 9],
                [22, 31, 12],
            ][stage]
        };
        check(
            *owner == item.object.id && shape == expected,
            &format!("profile shape {shape:?} vs {expected:?}"),
        )?;
        if wire {
            let width = if stage == 0 { 3. } else { 3.25 };
            let n = mesh.points().iter().filter(|p| p[0] == width).count();
            check(
                n == if stage == 3 { 4 } else { 2 },
                "wrong inclined wire width",
            )?;
            let holes = (0..mesh.face_count())
                .filter(|&f| mesh.face_loops(f).count() == 2)
                .count();
            check(holes == stage.saturating_sub(1), "inclined wire hole lost")?;
            let lifted = mesh
                .points()
                .iter()
                .filter(|p| (2. * p[2] - p[1] - 0.5).abs() < 0.00005)
                .count();
            check(
                lifted == if stage == 3 { 8 } else { 0 },
                "wrong lifted points",
            )?;
        } else if terrace {
            // 2z-y is proportional to the real normal displacement.
            let x = [0., 1.25, 2.5, 5.];
            let h = if row {
                [
                    [0., 0., 0.],
                    [0.5, 0., 0.],
                    [0.5, 0., 0.5],
                    [0.5, 0.5, 0.5],
                    [0.5, 0.375, 0.5],
                    [0.5, 0.375, 0.75],
                    [0.625, 0.375, 0.75],
                ][stage]
            } else if level {
                [
                    0.,
                    [0., 0.5, 0.5, 0.375, 0.375][stage],
                    [0., 0., 0.5, 0.5, 0.75][stage],
                ]
            } else {
                [
                    0.,
                    [0., 1., 1., 0.75, 0.75][stage],
                    [0., 0., 0.5, 0.5, 0.375][stage],
                ]
            };
            let first = usize::from(!row);
            let controls = mesh.edit_controls().pulls;
            let close = |a: f64, b: f64| (a - b).abs() < 1e-6;
            for j in first..h.len() {
                let z = h[j];
                let caps: Vec<_> = (0..mesh.face_count())
                    .filter(|&i| {
                        let ring = mesh.face_loops(i).next().unwrap();
                        ring.len() == 4
                            && ring.iter().all(|&v| {
                                let [a, b, c] = mesh.points()[v];
                                (close(a, x[j]) || close(a, x[j + 1]))
                                    && close(2. * c - b, z)
                                    && (close(b + 0.2 * z, 1.) || close(b + 0.2 * z, 2.))
                            })
                    })
                    .collect();
                check(
                    caps.len() == 1 && controls.contains(&caps[0]),
                    "wrong adjacent cap or missing pull control",
                )?;
            }
            for j in first..h.len() - 1 {
                let seam_x = x[j + 1];
                let (left, right) = (h[j], h[j + 1]);
                let flush = left > 0. && close(left, right);
                let mut bands = Vec::new();
                for i in 0..mesh.face_count() {
                    let ring = mesh.face_loops(i).next().unwrap();
                    if ring.iter().all(|&v| close(mesh.points()[v][0], seam_x)) {
                        let mut heights: Vec<_> = ring
                            .iter()
                            .map(|&v| {
                                let [_, y, z] = mesh.points()[v];
                                2. * z - y
                            })
                            .collect();
                        heights.sort_by(f64::total_cmp);
                        check(
                            heights.len() == 4
                                && close(heights[0], heights[1])
                                && close(heights[2], heights[3]),
                            "warped shared wall",
                        )?;
                        bands.push([heights[0], heights[3]]);
                    }
                }
                bands.sort_by(|a, b| a[0].total_cmp(&b[0]));
                if flush {
                    let seam: Vec<_> = mesh
                        .edges()
                        .iter()
                        .filter(|e| {
                            e.iter().all(|&i| {
                                let [x, y, z] = mesh.points()[i];
                                close(x, seam_x) && close(2. * z - y, left)
                            })
                        })
                        .collect();
                    check(
                        seam.len() == 1
                            && (0..mesh.face_count())
                                .filter(|&i| {
                                    let ring = mesh.face_loops(i).next().unwrap();
                                    seam[0].iter().all(|v| ring.contains(v))
                                })
                                .count()
                                == 3,
                        "missing triple incidence on the retained ledge",
                    )?;
                }
                let levels = if left.max(right) == 0. {
                    vec![]
                } else if left.min(right) == 0. || flush {
                    vec![0., left.max(right)]
                } else {
                    vec![0., right.min(left), right.min(left), right.max(left)]
                };
                check(
                    bands.len() * 2 == levels.len()
                        && bands
                            .into_iter()
                            .flatten()
                            .zip(levels)
                            .all(|(a, b)| close(a, b)),
                    "missing or duplicated shared wall",
                )?;
            }
        } else if self.inset.sheet == Sheet::Grid || diagonal || sliding {
            let phase = if sliding {
                4
            } else if diagonal {
                4 + stage
            } else {
                stage
            };
            let right = if sliding && stage >= 1 { 2.85 } else { 2.5 };
            let near = if sliding && stage >= 2 { 1.2 } else { 1. };
            let close = |a: f64, b: f64| (a - b).abs() < 1e-6;
            if sliding {
                for x in [0., 1.25, right, 5.] {
                    for y in [0., near, 2., 4.] {
                        check(
                            mesh.points()
                                .iter()
                                .any(|q| close(q[0], x) && close(q[1], y) && close(q[2], y * 0.5)),
                            "wrong rail or crossing displacement",
                        )?;
                    }
                }
            }
            let mut joints = vec![];
            if phase >= 2 {
                joints.push([right, 2., 1.]);
            }
            if phase >= 3 {
                joints.push([1.25, 2., 1.]);
            }
            if phase >= 4 {
                joints.extend([[right, near, near * 0.5], [1.25, near, near * 0.5]]);
            }
            let raised = if sliding {
                stage == 3
            } else if diagonal {
                stage == 2
            } else {
                stage > 4
            };
            if raised {
                let step = if sliding || diagonal || stage == 5 {
                    1.
                } else {
                    0.5
                };
                let elevated = |q: &[f64; 3]| ((2. * q[2] - q[1]) - 0.5 * step).abs() < 1e-6;
                let moved = mesh.points().iter().filter(|p| elevated(p)).count();
                let mut cap = None;
                for f in 0..mesh.face_count() {
                    if mesh
                        .face_loops(f)
                        .next()
                        .unwrap()
                        .iter()
                        .all(|&v| elevated(&mesh.points()[v]))
                    {
                        check(cap.replace(f).is_none(), "multiple elevated faces")?;
                    }
                }
                let controls = mesh.edit_controls().pulls;
                check(
                    moved == (if diagonal { 3 } else { 4 })
                        && cap.is_some_and(|f| controls.contains(&f)),
                    "displaced the wrong panel or lost its pull control",
                )?;
                for &[x, y, z] in mesh.points().iter().filter(|p| elevated(p)) {
                    check(
                        (close(x, 1.25) || close(x, right))
                            && !(diagonal && x == 1.25 && y > 1.5)
                            && [near, 2.].iter().any(|&base| {
                                (y + 0.1 * step - base).abs() < 1e-6
                                    && (z - 0.2 * step - base * 0.5).abs() < 1e-6
                            }),
                        "moved a corner outside the selected region",
                    )?;
                }
            }
            for p in joints {
                let on_line = p == [1.25, 1., 0.5] || p == [2.5, 2., 1.];
                let degree = 4
                    + 2 * usize::from(diagonal && stage > 0 && on_line)
                    + usize::from(raised && (!diagonal || p != [1.25, 2., 1.]));
                let v = mesh
                    .points()
                    .iter()
                    .position(|q| (0..3).all(|i| close(q[i], p[i])))
                    .ok_or("missing shared crossing")?;
                check(
                    mesh.edges().iter().filter(|e| e.contains(&v)).count() == degree
                        && (0..mesh.face_count())
                            .filter(|&i| mesh.face_loops(i).next().unwrap().contains(&v))
                            .count()
                            == degree,
                    "partition crossing lost its original incidence or side wall",
                )?;
            }
            let mut triangles = 0;
            for f in 0..mesh.face_count() {
                match mesh.face_loops(f).next().unwrap().len() {
                    3 => triangles += 1,
                    4 => (),
                    _ => return Err("unexpected extra or missing partition point".into()),
                }
            }
            check(
                triangles == if diagonal && stage > 0 { 6 } else { 0 },
                "wrong partition triangles",
            )?;
        } else if self.inset.sheet == Sheet::Slab {
            check_cut_through(&bytes, owner, stage)?;
            if stage >= 7 {
                check(
                    mesh.opening().is_some_and(|o| o.rims.len() == 9),
                    "lost a polygon opening grip",
                )?;
            }
        } else {
            if stage > 0 {
                for p in [
                    A,
                    B,
                    [3.5, 2., 1.],
                    [2., 2., 1.],
                    [2., 3., 1.5],
                    [0.5, 3., 1.5],
                ] {
                    check(
                        mesh.points()
                            .iter()
                            .any(|v| (0..3).all(|i| (v[i] - f64::from(p[i])).abs() < 0.00005)),
                        &format!("missing stroke corner {p:?}"),
                    )?;
                }
            }
            let heights: Vec<_> = mesh
                .points()
                .iter()
                .map(|p| (p[2] - p[1] * 0.5) / 1.25_f64.sqrt())
                .collect();
            let count = |h: f64| heights.iter().filter(|&&v| (v - h).abs() < 0.00005).count();
            check(
                count(0.3) == if matches!(stage, 2 | 4 | 5) { 6 } else { 0 }
                    && count(-0.15) == if stage == 5 { 3 } else { 0 },
                "wrong cap heights on slope",
            )?;
            if stage >= 3 {
                let available = mesh.edit_controls().pulls;
                let mut corners: Vec<_> = available
                    .iter()
                    .map(|&face| mesh.face_loops(face).next().unwrap().len())
                    .collect();
                corners.sort_unstable();
                // The two caps stay editable before and after either lift.
                // Only the original sheet loses its flush seams.
                let expected: &[usize] = if stage == 3 { &[3, 4, 6] } else { &[3, 6] };
                check(
                    corners == expected,
                    &format!("unexpected pull regions {corners:?}"),
                )?;
            }
        }
        check(doc.export_fm() == bytes, "profile FM drift")?;
        if matches!(EVENTS[self.inset.step - 1], Open) {
            let file = std::fs::read(self.path.with_file_name(self.inset.name()))
                .map_err(|e| e.to_string())?;
            check(
                !self.app.can_undo && !self.app.dirty && bytes == file,
                "reopened stroke differs from disk",
            )?;
        }
        // Ctrl+S also records the active view. Compare history at a common view.
        let mut bytes = Vec::new();
        doc.write_fm_with_view(&mut bytes, &Default::default())
            .map_err(|e| e.to_string())?;
        if let Some(old) = self.inset.states.get(stage) {
            check(old == &bytes, "profile history drift")?;
        } else {
            check(stage == self.inset.states.len(), "profile history order")?;
            self.inset.states.push(bytes);
        }
        Ok(())
    }

    pub(super) fn inset_cycle(&mut self, ctx: &Context, raw: &mut RawInput) -> Result<(), String> {
        let step = self.inset.step;
        let event = EVENTS[step];
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let path = self.path.with_file_name(self.inset.name());
        if self.inset.button == 0 {
            eprintln!(
                "inset {step} {event:?} tool={:?} revision={:?}",
                self.app.tool,
                self.app.modeling.revision()
            );
        }
        match event {
            OnRim | OnDivider => check(
                matches!(self.app.gesture, Gesture::MoveBoundary { grip, .. } if grip.divider() == matches!(event,OnDivider)),
                "expected the selected kind of local edge grip",
            )?,
            MouseCut => {
                check(
                    matches!(self.app.gesture, Gesture::Idle),
                    "opening still active after click",
                )?;
                let bytes = self.app.native.as_ref().unwrap().save(
                    self.app.session.as_deref().unwrap(),
                    self.app.modeling.revision().unwrap(),
                    None,
                )?;
                check_cut_through(&bytes, self.inset.owner.as_ref().unwrap(), 8)?;
            }
            Patch => {
                let Gesture::Extrude {
                    region: Some(_),
                    anchor,
                    source: Some(_),
                    stop: None,
                    ..
                } = &self.app.gesture
                else {
                    return Err("expected a local partition with no opposite stop".into());
                };
                check(
                    anchor.normal[2] > 0.89 && anchor.normal[1] < -0.44,
                    "wrong inclined partition axis",
                )?;
            }
            ThroughHint(inset, enter) => {
                let Gesture::Extrude {
                    region: Some(face),
                    anchor,
                    stop: Some(end),
                    ..
                } = &self.app.gesture
                else {
                    return Err("missing inward target on inclined face".into());
                };
                check(
                    usize::from(*face) != end.opposite
                        && !end.through_only
                        && (end.depth_m + inset - 0.1 * 5_f64.sqrt()).abs() < 0.00005
                        && anchor.normal[2] > 0.,
                    &format!("wrong stop {end:?}"),
                )?;
                let tip = self
                    .app
                    .units
                    .document
                    .through_input(end.depth_m)
                    .ok_or("missing numeric input for inward stop")?;
                if enter {
                    raw.events.push(Event::Text(tip));
                }
            }
            NewSlab | NewGrid | NewDiagonal | NewSlide | NewTerrace | NewLevel | NewRow
            | NewWire => {
                self.inset.sheet = match event {
                    NewSlab => Sheet::Slab,
                    NewGrid => Sheet::Grid,
                    NewSlide => Sheet::Slide,
                    NewTerrace => Sheet::Terrace,
                    NewLevel => Sheet::Level,
                    NewRow => Sheet::Row,
                    NewWire => Sheet::Wire,
                    _ => Sheet::Diagonal,
                };
                self.inset.owner = None;
                self.inset.states.clear();
            }
            Open => {
                if self.inset.states.is_empty() {
                    let example = if self.inset.sheet == Sheet::Wire {
                        include_str!("../../../examples/model/inclined-wire.json")
                    } else if matches!(
                        self.inset.sheet,
                        Sheet::Diagonal | Sheet::Slide | Sheet::Terrace | Sheet::Level | Sheet::Row
                    ) {
                        include_str!("../../../examples/model/inclined-grid.json")
                    } else {
                        include_str!("../../../examples/model/raised-profile.json")
                    };
                    let mut body: Value = serde_json::from_str(example).unwrap();
                    body["steps"].as_array_mut().unwrap().truncate(1);
                    let mut doc = Document::default();
                    body["base"] = json!(doc.status().revision);
                    let result = doc.execute_json(Access::OWNER, body.to_string().as_bytes());
                    if let Some(err) = result.error {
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
                        name: self.inset.name().into(),
                        path: Some(path),
                        bytes,
                    },
                );
            }
            Close => {
                check(
                    !self.app.dirty && self.app.document_path.as_ref() == Some(&path),
                    "profile not saved",
                )?;
                self.app.run(ctx, Action::CloseProject);
            }
            Back => check(
                self.app.document_path.as_ref() == Some(&self.path) && self.app.objects.is_empty(),
                "profile did not close",
            )?,
            Top => key(raw, Key::Num1, ctrl),
            Fit => key(raw, Key::Z, Modifiers::SHIFT),
            Press(k) => key(raw, k, Modifiers::NONE),
            Ctrl(k) => key(raw, k, ctrl),
            Shift(k) => key(raw, k, Modifiers::SHIFT),
            Text(t) => raw.events.push(Event::Text(t.into())),
            Tap => crate::note_control_press(true),
            Hover(p) => self.pointer(raw, p, None)?,
            Pick(p) | Held(p) => {
                self.pointer(raw, p, [None, Some(true), Some(false)][self.inset.button])?;
                // Ctrl is down on primary press and released before mouse-up.
                // No intervening idle frame may turn the press into a tap.
                if matches!(event, Held(_)) && self.inset.button == 1 {
                    raw.modifiers = ctrl;
                    if let Some(Event::PointerButton { modifiers, .. }) = raw.events.last_mut() {
                        *modifiers = ctrl;
                    }
                }
                self.inset.button = (self.inset.button + 1) % 3;
            }
            Pending(count) => {
                check(
                    matches!(&self.app.gesture,Gesture::Inset{points,..} if points.len()==count),
                    &format!("stroke lost at {count} corners"),
                )?;
                check(
                    !self.app.dirty && !self.app.can_undo,
                    "preview changed document",
                )?;
                self.check_inset(0)?;
            }
            Check(stage) => {
                check(
                    matches!(self.app.gesture, Gesture::Idle) && !self.app.alternate_mode,
                    "profile tool still active",
                )?;
                self.check_inset(stage)?;
            }
            Release => key(raw, Key::Space, Modifiers::NONE),
        }
        if self.inset.button == 0 {
            self.inset.step += 1;
        }
        self.skip = 2;
        Ok(())
    }
}
