// SPDX-License-Identifier: GPL-3.0-or-later
//! The guest decides how to collect a horizontal baseline and offset it.
//! The model kernel validates the polygon and performs the extrusion once.
use formo_plugin_api::{
    tool::{
        Feedback, Handle, InferenceKind, Point, PointerPhase, Tool, ToolContext, ToolEvent,
        ToolResult, Update,
    },
    Capability, Command, Entry, Failure, Recipe, Step, Target, Unit,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Wall {
    start_mm: Point,
    end_mm: Point,
    thickness_mm: f64,
    height_mm: f64,
    #[serde(default)]
    name: Option<String>,
}

impl Wall {
    fn profile(&self) -> Result<[[f64; 2]; 4], Failure> {
        let [dx, dy, dz]: Point = std::array::from_fn(|i| self.end_mm[i] - self.start_mm[i]);
        let length = dx.hypot(dy);
        if dz != 0.
            || ![length, self.thickness_mm, self.height_mm]
                .iter()
                .all(|n| n.is_finite() && *n > 0.)
        {
            return Err(Failure::new(
                "wall",
                "Use a nonzero horizontal segment and positive dimensions.",
            ));
        }
        let x = -dy / length * self.thickness_mm;
        let y = dx / length * self.thickness_mm;
        Ok([[0., 0.], [dx, dy], [dx + x, dy + y], [x, y]])
    }
}

pub struct DrawWall;

impl Command for DrawWall {
    type Arguments = Wall;
    const NAME: &'static str = "wall";
    const DESCRIPTION: &'static str =
        "Create a vertical wall to the left of a horizontal directed baseline in mm.";
    const ENTRIES: &'static [Entry] = &[Entry::Workbench, Entry::Cli, Entry::Mcp];
    const PERMISSIONS: &'static [Capability] = &[Capability::ModelRead, Capability::ModelWrite];

    fn plan(args: Wall) -> Result<Recipe, Failure> {
        let vertices = args.profile()?.to_vec();
        let target = Target::Ref {
            alias: "wall".into(),
        };
        Ok(Recipe {
            unit: Unit::Mm,
            steps: vec![
                Step::Polygon {
                    vertices,
                    holes: Vec::new(),
                    origin: args.start_mm,
                    alias: Some("wall".into()),
                    name: Some(args.name.unwrap_or_else(|| "Wall".into())),
                },
                Step::Extrude {
                    target: target.clone(),
                    height: args.height_mm,
                    reverse: false,
                },
                Step::Measure { target },
            ],
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Options {
    pub thickness_mm: f64,
    pub height_mm: f64,
    pub name: Option<String>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            thickness_mm: 200.,
            height_mm: 3000.,
            name: None,
        }
    }
}

#[derive(Default, Debug, Clone)]
pub struct State {
    options: Options,
    start: Option<Point>,
    cursor: Option<Point>,
    axis: Option<usize>,
    length_mm: Option<f64>,
    text: String,
    width_handle: bool,
    station: Option<String>,
}

impl State {
    fn length(&self) -> Option<f64> {
        if self.text.is_empty() {
            return self.length_mm;
        }
        let raw = self.text.trim();
        let (n, scale) = [("mm", 1.), ("cm", 10.), ("m", 1000.)]
            .into_iter()
            .find_map(|(suffix, k)| raw.strip_suffix(suffix).map(|n| (n.trim(), k)))
            .unwrap_or((raw, 1.));
        let mm = n.parse::<f64>().ok()? * scale;
        (mm > 0. && mm.is_finite() && mm <= 1e12).then_some(mm)
    }

    fn arguments(&self) -> Option<Wall> {
        let start = self.start?;
        let cursor = self.cursor.unwrap_or(start);
        let mut delta = [cursor[0] - start[0], cursor[1] - start[1]];
        if let Some(axis) = self.axis {
            delta[1 - axis] = 0.;
        }
        let mut width = self.options.thickness_mm;
        if self.width_handle {
            if let Some(n) = self.length() {
                width = n;
            }
        } else if let Some(n) = self.length() {
            let length = delta[0].hypot(delta[1]);
            if length <= f64::EPSILON {
                delta[self.axis.unwrap_or(0)] = n / 1000.;
            } else {
                delta = delta.map(|v| v / length * n / 1000.);
            }
        }
        if !self.text.is_empty() && self.length().is_none() {
            return None;
        }
        let start_mm = start.map(|x| x * 1000.);
        let end_mm = [
            start_mm[0] + delta[0] * 1000.,
            start_mm[1] + delta[1] * 1000.,
            start_mm[2],
        ];
        let result = Wall {
            start_mm,
            end_mm,
            thickness_mm: width,
            height_mm: self.options.height_mm,
            name: self.options.name.clone(),
        };
        result.profile().ok()?;
        Some(result)
    }

    fn feedback(&self) -> Feedback {
        let mut view = Feedback::default();
        let Some(start) = self.start else {
            view.prompt = "Pick wall start".into();
            return view;
        };
        view.handles.push(Handle {
            id: "start".into(),
            world: start,
        });
        for axis in 0..2 {
            let mut p = start;
            p[axis] += 1.;
            view.snaps.push(Handle {
                id: format!("metre-{axis}"),
                world: p,
            });
        }
        let field = if self.width_handle {
            "Thickness"
        } else {
            "Length"
        };
        let Some(args) = self.arguments() else {
            view.prompt = if self.text.is_empty() {
                "Pick wall end or enter length in mm".into()
            } else {
                format!("{field} • {} ?", self.text)
            };
            return view;
        };
        let ring = args.profile().expect("validated baseline");
        let base = ring.map(|[x, y]| [start[0] + x / 1000., start[1] + y / 1000., start[2]]);
        let top = base.map(|[x, y, z]| [x, y, z + args.height_mm / 1000.]);
        for i in 0..4 {
            let j = (i + 1) % 4;
            view.segments
                .extend([[base[i], base[j]], [top[i], top[j]], [base[i], top[i]]]);
        }
        view.handles.push(Handle {
            id: "thickness".into(),
            world: base[3],
        });
        let lock = match self.axis {
            Some(0) => " X",
            Some(1) => " Y",
            _ => "",
        };
        view.prompt = format!(
            "{field}{lock} • {:.3} mm  ×  {:.3} mm",
            ring[1][0].hypot(ring[1][1]),
            args.thickness_mm
        );
        view
    }

    fn preview(self) -> ToolResult<DrawWall> {
        let mut feedback = self.feedback();
        if let Some(station) = &self.station {
            feedback.prompt.push_str(" • ");
            feedback.prompt.push_str(station);
        }
        Ok(Update::Continue(self, feedback))
    }
}

impl Tool for DrawWall {
    const COALESCE_MOVES: bool = true;
    type Options = Options;
    type State = State;

    fn activate(_: &ToolContext, options: Options) -> ToolResult<Self> {
        if ![options.thickness_mm, options.height_mm]
            .iter()
            .all(|v| v.is_finite() && *v > 0. && *v <= 1e12)
        {
            return Err(Failure::new(
                "wall",
                "Use positive height and thickness in mm.",
            ));
        }
        State {
            options,
            ..Default::default()
        }
        .preview()
    }

    fn event(_: &ToolContext, mut s: State, event: ToolEvent) -> ToolResult<Self> {
        let mut finish = false;
        match event {
            ToolEvent::Cancel | ToolEvent::Deactivate => return Ok(Update::Cancel),
            ToolEvent::Pointer { phase, sample } => {
                let click = phase == PointerPhase::Click;
                s.station = sample
                    .custom_pick
                    .as_ref()
                    .filter(|_| sample.hit.is_none())
                    .map(|p| format!("{} / {}", p.provider, p.id));
                match sample.handle.as_deref() {
                    Some("start") if click => {
                        return State {
                            options: s.options,
                            ..Default::default()
                        }
                        .preview();
                    }
                    Some("thickness") if click => {
                        let Some(wall) = s.arguments() else {
                            return s.preview();
                        };
                        s.width_handle = true;
                        s.cursor = Some(wall.end_mm.map(|v| v / 1000.));
                        s.text.clear();
                        s.length_mm = None;
                    }
                    Some(_) => {}
                    None => {
                        // Preserve explicit tool snaps, object endpoints and
                        // intersections. An inference is independent of a pick.
                        let position = match &sample.point {
                            Some(p)
                                if !matches!(
                                    p.kind,
                                    InferenceKind::Plane | InferenceKind::Face
                                ) =>
                            {
                                Some(p.world)
                            }
                            other => sample
                                .custom_snap
                                .as_ref()
                                .map(|s| s.world)
                                .or_else(|| other.as_ref().map(|p| p.world)),
                        };
                        if let Some(p) = position {
                            if click && s.start.is_none() {
                                s.start = Some(p);
                                s.cursor = None;
                            } else if s.start.is_some() {
                                if !s.width_handle {
                                    s.cursor = Some(p);
                                }
                                finish = click;
                            }
                        }
                    }
                }
            }
            ToolEvent::Key {
                key, pressed: true, ..
            } => match key.as_str() {
                "X" | "Y" if !s.width_handle => {
                    let axis = usize::from(key == "Y");
                    s.axis = (s.axis != Some(axis)).then_some(axis);
                }
                "Backspace" => {
                    s.text.pop();
                    s.length_mm = None;
                }
                _ => {}
            },
            // The desktop also sends text for the X/Y key events above.
            ToolEvent::Text { text }
                if !s.width_handle && matches!(text.as_str(), "x" | "X" | "y" | "Y") => {}
            ToolEvent::Text { text } if s.start.is_some() && !text.is_empty() => {
                s.length_mm = None;
                // Never drop a sign or truncate a dimension into a different
                // valid number. Keep invalid input editable with Backspace.
                if s.text.len() + text.len() > 32 {
                    s.text = "?".into();
                } else {
                    s.text.extend(text.chars().map(|c| {
                        if c.is_ascii_digit() || ".cm ".contains(c) {
                            c
                        } else {
                            '?'
                        }
                    }));
                }
            }
            ToolEvent::Length { metres } => {
                let mm = metres * 1000.;
                if mm > 0. && mm <= 1e12 {
                    s.text.clear();
                    s.length_mm = Some(mm);
                } else {
                    s.text = "?".into();
                    s.length_mm = None;
                }
            }
            ToolEvent::Confirm => finish = true,
            _ => {}
        }
        if finish {
            if let Some(wall) = s.arguments() {
                return Ok(Update::Commit(wall));
            }
        }
        s.preview()
    }
}

formo_plugin_api::export_plugin!(
    "formo.tools",
    recipes = [],
    extensions = [],
    tools = [DrawWall]
);

#[cfg(test)]
mod tests {
    use super::*;
    use formo_plugin_api::{
        tool::{ToolInput, ToolOutput},
        Call, Response,
    };

    fn handle_in(doc: &str, input: ToolInput) -> Response {
        handle(Call::Tool {
            command: "wall".to_owned(),
            context: ToolContext {
                document_id: doc.to_owned(),
                revision: "r".to_owned(),
                path: Vec::new(),
            },
            input,
        })
    }

    #[test]
    fn each_callback_consumes_one_sequence_and_one_bound_state() {
        let start = || {
            handle_in(
                "a",
                ToolInput::Activate {
                    options: "{}".parse().unwrap(),
                },
            )
        };
        let input = |doc, sequence| {
            handle_in(
                doc,
                ToolInput::Event {
                    sequence,
                    event: ToolEvent::Text { text: "2".into() },
                },
            )
        };
        for (doc, n) in [("b", 2), ("a", 1), ("a", 3)] {
            assert!(matches!(
                start(),
                Response::Tool {
                    output: ToolOutput::Continue { sequence: 1, .. }
                }
            ));
            assert!(matches!(
                input("a", 1),
                Response::Tool {
                    output: ToolOutput::Continue { sequence: 2, .. }
                }
            ));
            assert!(matches!(input(doc,n),Response::Error{error} if error.code=="tool_closed"));
            assert!(matches!(input("a",2),Response::Error{error} if error.code=="tool_closed"));
        }
    }
}
