// SPDX-License-Identifier: GPL-3.0-or-later
//! Parameter input for the standalone desktop. These are ordinary formo_api
//! recipes; topology, units, resource validation and history live in the engine.
use crate::api::{Layer, Material};
use formo_api::{Action, Axis, EditTargets, ObjectEdit, Request, Step, Target, Unit};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Part {
    Slab,
    Wall,
    Columns,
}

#[derive(Clone, Copy)]
pub(crate) enum Side {
    North,
    South,
    West,
    East,
}

#[derive(Clone)]
pub(crate) struct Draft {
    pub part: Part,
    pub origin: [f64; 3],
    pub size: [f64; 3],
    pub along_y: bool,
    pub opening: bool,
    /// Distance from the start, sill height, clear width, clear height.
    pub aperture: [f64; 4],
    pub count: u32,
    pub spacing: f64,
    pub name: String,
    pub layer: String,
    pub material: String,
    pub rgb: [u8; 3],
}

fn reference(name: &str) -> Target {
    Target::Ref {
        alias: name.to_owned(),
    }
}

fn check_span(base: f64, offset: f64) -> Result<(), String> {
    let m = Unit::Mm.metres();
    if formo_core::model::display::placement_fits(base * m, offset * m) {
        Ok(())
    } else {
        Err("此位置或尺寸无法保证 0.1 毫米精度。请使用靠近建筑的局部原点并检查尺寸。".into())
    }
}

impl Draft {
    /// Fill the ordinary wall controls from the selected world bounds. Long
    /// walls own the corners. Side walls fit between two equal end walls.
    pub(crate) fn along_top(
        &mut self,
        bounds: [[f32; 3]; 2],
        side: Side,
        chinese: bool,
    ) -> Result<(), String> {
        let [[x, y, _], [x1, y1, z]] = bounds.map(|p| p.map(|v| f64::from(v) / Unit::Mm.metres()));
        let t = self.size[1];
        if !(t > 0. && x1 - x > 2. * t && y1 - y > 2. * t) {
            return Err("请检查墙厚，选中构件的长宽都须大于两倍墙厚。".into());
        }
        let (origin, zh, en) = match side {
            Side::North => ([x, y1 - t, z], "北墙", "North wall"),
            Side::South => ([x, y, z], "南墙", "South wall"),
            Side::West => ([x, y + t, z], "西墙", "West wall"),
            Side::East => ([x1 - t, y + t, z], "东墙", "East wall"),
        };
        self.origin = origin;
        self.name = if chinese { zh } else { en }.into();
        self.along_y = matches!(side, Side::West | Side::East);
        self.size[0] = if self.along_y {
            y1 - y - 2. * t
        } else {
            x1 - x
        };
        Ok(())
    }

    pub(crate) fn centre_opening(&mut self, door: bool) {
        let (width, sill, clear) = if door {
            (1200., 0., 2100.)
        } else {
            (3000., 900., 1500.)
        };
        self.opening = true;
        self.aperture = [(self.size[0] - width) / 2., sill, width, clear];
    }

    pub(crate) fn new(part: Part, chinese: bool) -> Self {
        let (origin, size, en, zh) = match part {
            Part::Slab => ([0., 0., -200.], [8000., 6000., 200.], "Slab", "楼板"),
            Part::Wall => ([0., 5800., 0.], [8000., 200., 3200.], "Wall", "墙体"),
            // Center the line of posts inside the default slab. Keep the
            // approach to the south doorway clear.
            Part::Columns => ([550., 2850., 0.], [300., 300., 3200.], "Column", "柱"),
        };
        let wall = part == Part::Wall;
        let label = |en: &str, zh: &str| {
            if chinese {
                zh.to_owned()
            } else {
                en.to_owned()
            }
        };
        Self {
            part,
            origin,
            size,
            along_y: false,
            opening: true,
            aperture: [2500., 900., 3000., 1500.],
            count: 3,
            spacing: 3300.,
            name: label(en, zh),
            layer: if wall {
                label("Envelope", "围护")
            } else {
                label("Structure", "结构")
            },
            material: if wall {
                label("Clay", "陶土")
            } else {
                label("Concrete", "混凝土")
            },
            rgb: if wall {
                [201, 147, 108]
            } else {
                [174, 182, 191]
            },
        }
    }

    pub(crate) fn request(
        &self,
        layers: &[Layer],
        materials: &[Material],
    ) -> Result<Request, String> {
        let mut request = Request::new(Action::Apply);
        request.unit = Unit::Mm;
        let steps = &mut request.steps;
        let layer = self.layer.trim();
        if !layer.is_empty() {
            if !layers.iter().any(|l| l.name == layer) {
                steps.push(Step::DefineLayer {
                    name: layer.to_owned(),
                });
            }
            steps.push(Step::ActivateLayer {
                name: layer.to_owned(),
            });
        }
        let material = self.material.trim();
        if !material.is_empty() && !materials.iter().any(|m| m.name == material) {
            steps.push(Step::DefineMaterial {
                name: material.into(),
                rgb: self.rgb,
            });
        }
        let name = self.name.trim();
        let mut targets = vec![reference("part")];
        if self.part == Part::Wall {
            self.wall(steps, name)?;
        } else {
            for (base, offset) in self.origin.into_iter().zip(self.size) {
                check_span(base, offset)?;
            }
            steps.push(Step::Box {
                alias: Some("part".into()),
                name: Some(name.into()),
                origin: self.origin,
                size: self.size,
            });
        }
        if self.part == Part::Columns {
            if !(1..=64).contains(&self.count) || !(self.spacing > 0. && self.spacing.is_finite()) {
                return Err("请设置 1–64 根柱和正间距。".into());
            }
            steps.push(Step::MakeComponent {
                target: reference("part"),
            });
            for i in 1..self.count {
                let mut origin = self.origin;
                let axis = usize::from(self.along_y);
                origin[axis] += f64::from(i) * self.spacing;
                check_span(origin[axis], self.size[axis])?;
                let alias = format!("column_{i}");
                targets.push(reference(&alias));
                steps.push(Step::Instance {
                    target: reference("part"),
                    alias: Some(alias),
                    name: Some(format!("{name} {}", i + 1)),
                    origin,
                });
            }
        }
        if !material.is_empty() {
            steps.push(Step::EditObjects {
                targets: EditTargets::Items(targets),
                edit: ObjectEdit::Paint {
                    material: material.into(),
                },
            });
        }
        Ok(request)
    }

    fn wall(&self, steps: &mut Vec<Step>, name: &str) -> Result<(), String> {
        let thickness = self.size[1];
        let (vertices, holes) = wall_outline(self.size, self.opening.then_some(self.aperture))?;
        let mut origin = self.origin;
        if self.along_y {
            check_span(origin[0], thickness)?;
        } else {
            origin[1] += thickness;
            check_span(origin[1], -thickness)?;
        }
        for [along, up] in vertices.iter().chain(holes.iter().flatten()) {
            check_span(origin[usize::from(self.along_y)], *along)?;
            check_span(origin[2], *up)?;
        }
        steps.push(Step::Polygon {
            alias: Some("part".into()),
            name: Some(name.into()),
            origin,
            vertices,
            holes,
        });
        steps.push(Step::Extrude {
            target: reference("part"),
            height: thickness,
            reverse: false,
        });
        steps.push(Step::Rotate {
            target: reference("part"),
            axis: Axis::X.into(),
            degrees: 90.,
            pivot: None,
        });
        if self.along_y {
            steps.push(Step::Rotate {
                target: reference("part"),
                axis: Axis::Z.into(),
                degrees: 90.,
                pivot: None,
            });
        }
        Ok(())
    }
}

pub(crate) fn resize(object: &crate::api::Object, component: bool, height: f64) -> Request {
    let target = Target::Id {
        id: object.id.clone(),
    };
    let mut recipe = Request::new(Action::Apply);
    recipe.unit = Unit::Mm;
    if component {
        recipe.steps.push(Step::MakeUnique {
            target: target.clone(),
        });
        recipe.steps.push(Step::SetComponentHeight {
            target,
            expected: 1,
            height,
        });
    } else if object.can_extrude() {
        recipe.steps.push(Step::Extrude {
            target,
            height,
            reverse: false,
        });
    } else {
        recipe.steps.push(Step::SetHeight { target, height });
    }
    recipe
}

pub(crate) fn dimension(id: &str, axis: Axis, gap: f64) -> Request {
    let mut recipe = Request::new(Action::Apply);
    recipe.unit = Unit::Mm;
    recipe.steps.push(Step::AddDimension {
        target: Target::Id { id: id.to_owned() },
        binding: formo_api::DimensionBinding::Span { axis },
        offset: match axis {
            Axis::X => [0., -gap, 0.],
            Axis::Y => [-gap, 0., 0.],
            Axis::Z => [gap, 0., 0.],
        },
    });
    recipe
}

type Outline = (Vec<[f64; 2]>, Vec<Vec<[f64; 2]>>);

fn wall_outline(size: [f64; 3], aperture: Option<[f64; 4]>) -> Result<Outline, String> {
    let [length, thickness, height] = size;
    if !(length > 0. && thickness > 0. && height > 0.) {
        return Err("墙长、墙厚和墙高须为正值。".into());
    }
    let mut vertices = vec![[0., 0.]];
    let mut holes = Vec::new();
    if let Some([left, sill, width, clear]) = aperture {
        let right = left + width;
        let top = sill + clear;
        if !(left > 0. && sill >= 0. && width > 0. && clear > 0. && right < length && top < height)
        {
            return Err("洞口两侧和顶部须在墙内，底部可与地面齐平。".into());
        }
        // A door meets the floor and must be part of the outer ring.
        let corners = [[left, sill], [left, top], [right, top], [right, sill]];
        if sill == 0. {
            vertices.extend(corners);
        } else {
            holes.push(corners.to_vec());
        }
    }
    vertices.extend([[length, 0.], [length, height], [0., height]]);

    Ok((vertices, holes))
}

/// Only expose the controls for an independent, upright extrusion whose
/// actual ordered profile is one the wall builder can reproduce.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Wall {
    pub size: [f64; 3],
    pub aperture: Option<[f64; 4]>,
    // World origin expressed along each signed local axis, in millimetres.
    base: [f64; 3],
}

impl Wall {
    pub(super) fn read(
        definition: &formo_core::model::display::Definition<'_>,
        pose: &formo_api::Placement,
    ) -> Option<Self> {
        let outer = definition.prism_outer_len()?;
        let points = definition.points();
        if pose.frame.0[2] != [0., 1., 0.]
            || !matches!((outer, points.len()), (4, 8) | (4, 16) | (8, 16))
        {
            return None;
        }
        let mm = |v: f64| v / Unit::Mm.metres();
        let max = |i: usize| mm(points.iter().map(|p| p[i]).fold(0., f64::max));
        let size = [max(0), max(2), max(1)];
        let base = std::array::from_fn(|axis| {
            let v = pose
                .frame
                .0
                .iter()
                .zip(pose.origin)
                .map(|(row, t)| row[axis] * t)
                .sum();
            mm(v)
        });
        let aperture = if points.len() == 8 {
            // Compact boxes can have a different corner order.
            if points
                .iter()
                .any(|p| (p[0] != 0. && mm(p[0]) != size[0]) || (p[1] != 0. && mm(p[1]) != size[2]))
            {
                return None;
            }
            None
        } else {
            let start = if outer == 8 { 1 } else { 4 };
            let [a, b, _] = points[start];
            let [c, d, _] = points[start + 2];
            let opening = [mm(a), mm(b), mm(c) - mm(a), mm(d) - mm(b)];
            let (vertices, holes) = wall_outline(size, Some(opening)).ok()?;
            if vertices.len() != outer
                || !vertices
                    .into_iter()
                    .chain(holes.into_iter().flatten())
                    .eq(points[..8].iter().map(|p| [mm(p[0]), mm(p[1])]))
            {
                return None;
            }
            Some(opening)
        };
        Some(Self {
            size,
            aperture,
            base,
        })
    }

    // Judge a change at the actual storage precision. Entering e.g. 3200
    // for a displayed 3200 must not clear redo just because 3.2 is inexact.
    pub(crate) fn changed_from(&self, original: &Self) -> bool {
        let stored = |v: f64| (v * Unit::Mm.metres()) as f32;
        let corners = |[a, b, w, h]: [f64; 4]| [a, b, a + w, b + h].map(stored);
        self.size.map(stored) != original.size.map(stored)
            || self.aperture.map(corners) != original.aperture.map(corners)
    }

    pub(crate) fn request(self, id: &str, revision: &str) -> Result<Request, String> {
        let [length, thickness, height] = self.size;
        wall_outline(self.size, self.aperture)?;
        let (x, y) = match self.aperture {
            None => (vec![0., length], vec![0., height]),
            Some([start, sill, width, clear]) => (
                vec![0., start, start + width, length],
                if sill == 0. {
                    vec![0., clear, height]
                } else {
                    vec![0., sill, sill + clear, height]
                },
            ),
        };
        for &p in &x {
            check_span(self.base[0], p)?;
        }
        for &p in &y {
            check_span(self.base[1], p)?;
        }
        check_span(self.base[2], thickness)?;
        let mut request = Request::new(Action::Apply);
        request.base = Some(revision.to_owned());
        request.unit = Unit::Mm;
        request.steps.push(Step::ResizePrism {
            target: Target::Id { id: id.to_owned() },
            x,
            y,
            height: thickness,
        });
        Ok(request)
    }
}
