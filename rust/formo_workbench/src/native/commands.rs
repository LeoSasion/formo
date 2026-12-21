// SPDX-License-Identifier: GPL-3.0-or-later
//! Translate workbench gestures into typed model commands. In particular,
//! UI intent never becomes a second mesh, history, or resource implementation.
use crate::api::Object;
use formo_api::{
    Action, EditTargets, ObjectEdit, Request, RotationAxis, Step, Target, TopologyEdit, WorkPlane,
};
use formo_core::model::display::placement_fits;
use serde::de::DeserializeOwned;
use serde_json::Value;

type Point = [f64; 3];
const PRECISION: &str = "此位置无法保证 0.1 毫米精度。请使用较近的局部原点。";

fn read<T: DeserializeOwned>(body: &Value, field: &str) -> Result<T, String> {
    T::deserialize(&body[field]).map_err(|_| format!("无效的建模参数 · {field}"))
}

fn target(body: &Value) -> Result<Target, String> {
    Ok(Target::Id {
        id: read(body, "id")?,
    })
}

fn targets(body: &Value) -> Result<Vec<Target>, String> {
    if body.get("ids").is_none() {
        return Ok(vec![target(body)?]);
    }
    let ids: Vec<String> = read(body, "ids")?;
    if ids.is_empty() {
        return Err("请先选中对象。".into());
    }
    Ok(ids.into_iter().map(|id| Target::Id { id }).collect())
}

/// The input is the displayed diagonal, not a pre-rotated world box. Keep
/// the historical local Z-width convention on exact YZ work planes.
fn rectangle(start: Point, end: Point, normal: Point) -> Result<Step, String> {
    let mut plane = WorkPlane {
        normal,
        x_hint: None,
    };
    if normal[1] == 0. && normal[2] == 0. {
        plane.x_hint = Some([0., 0., -normal[0].signum()]);
    }
    let basis = formo_core::model::work_plane(plane).map_err(super::failure)?;
    let span = basis
        .transposed()
        .apply(std::array::from_fn(|i| end[i] - start[i]));
    if span[2].abs() > 0.0001 {
        return Err("请在同一工作平面上选择矩形对角。".into());
    }
    let offset = basis.apply([span[0].min(0.), span[1].min(0.), 0.]);
    Ok(Step::Rectangle {
        alias: Some("profile".into()),
        name: None,
        origin: std::array::from_fn(|i| start[i] + offset[i]),
        size: [span[0].abs(), span[1].abs()],
        plane: Some(plane),
    })
}

/// One copy per selected leaf, followed by one transform. References stay
/// inside this batch and the host selects the new IDs from the commit event.
fn transform(body: &Value, objects: &[Object], edit: ObjectEdit) -> Result<Vec<Step>, String> {
    let mut items = targets(body)?;
    let copying = body["copy"] == true;
    if copying && items.len() >= formo_api::MAX_STEPS {
        return Err("单次最多复制 255 个构件。".into());
    }
    let ids = items
        .iter()
        .filter_map(|target| match target {
            Target::Id { id } => Some(id.as_str()),
            _ => None,
        })
        .collect::<std::collections::HashSet<_>>();
    if ids.len() != items.len() {
        return Err("请勿重复选中同一对象。".into());
    }
    for bounds in objects
        .iter()
        .filter(|o| ids.contains(o.id.as_str()))
        .filter_map(|o| o.bounds)
    {
        let fits = match &edit {
            ObjectEdit::Translate { delta } => bounds
                .into_iter()
                .all(|end| (0..3).all(|i| placement_fits(f64::from(end[i]), delta[i]))),
            // Two corners only determine the new extrema for a signed
            // permutation. The staged drawing validates real vertices
            // for oblique rotations, including precision at the pivot.
            ObjectEdit::Rotate {
                axis,
                degrees,
                pivot: Some(pivot),
            } if degrees % 90. == 0. => axis.cardinal().is_none_or(|(coordinate, sign)| {
                formo_core::model::display::rotation_fits(
                    bounds,
                    coordinate,
                    *degrees * sign,
                    *pivot,
                )
            }),
            _ => true,
        };
        if !fits {
            return Err(PRECISION.into());
        }
    }
    let mut steps = Vec::new();
    if copying {
        for (index, item) in items.iter_mut().enumerate() {
            let alias = format!("copy_{index}");
            let target = std::mem::replace(
                item,
                Target::Ref {
                    alias: alias.clone(),
                },
            );
            steps.push(Step::Duplicate {
                target,
                alias: Some(alias),
                name: None,
            });
        }
    }
    steps.push(Step::EditObjects {
        targets: EditTargets::Items(items),
        edit,
    });
    Ok(steps)
}

/// Turn two viewport snaps into directed original edges. Never infer a mesh
/// index from a rendered edge, a triangle or the order of matching positions.
pub(super) fn cut_request(
    projects: &super::Projects,
    session: &str,
    base: String,
    id: String,
    faces: &[usize],
    ends: [([f32; 3], formo_api::SnapFeature); 2],
) -> Result<Request, String> {
    use formo_api::{BoundaryPair, BoundaryPoint};
    let target = Target::Id { id };
    let read = |steps| -> Result<_, String> {
        let mut query = Request::new(Action::Query);
        query.base = Some(base.clone());
        query.steps = steps;
        let reply = projects
            .execute(
                session,
                query,
                None,
                &super::RequestControl::default(),
                || Ok((super::Access::READ, ())),
            )
            .map_err(super::failure)?;
        if let Some(error) = reply.error {
            return Err(super::failure(error));
        }
        Ok(reply.results)
    };
    let hits = read(BoundaryPoint::snap_steps(
        target.clone(),
        ends.map(|(point, kind)| (point.map(f64::from), Some(kind))),
    ))?;
    let pair =
        BoundaryPair::from_snaps(&hits).map_err(|_| "边界点已失效或超出精度，请重新捕捉。")?;
    let uses = read(vec![pair.adjacency().map_err(super::failure)?])?;
    let (_, edit) = pair
        .stroke(&uses, faces, true)
        .map_err(|_| "请捕捉同一可见面或连续共面区域的两条外边。")?;
    let mut request = Request::new(Action::Apply);
    request.base = Some(base);
    request.steps.push(Step::EditTopology {
        target,
        expected: Some(pair.handle().clone()),
        scope: None,
        edit,
    });
    Ok(request)
}

/// Bind a private editor gesture to the exact revision used to pick the face or draw the last edge.
/// Read only the chosen occurrence, never on hover. Plugin and recipe
/// requests bypass this editor route and must supply their own handles.
pub(super) fn bind_local(
    project: &mut super::Project,
    request: &mut Request,
) -> Result<bool, String> {
    if matches!(
        request.steps.as_slice(),
        [Step::EditTopology {
            edit: TopologyEdit::CutFace { .. } | TopologyEdit::CutAcross { .. },
            expected: Some(_),
            ..
        }]
    ) {
        // The snaps already included the original handle.
        return Ok(true);
    }
    let [
        Step::EditTopology {
            target: target @ Target::Id { .. },
            expected,
            scope: None,
            edit:
                TopologyEdit::OffsetFace { .. }
                | TopologyEdit::InsetRectangle { .. }
                | TopologyEdit::InsetLoop { .. }
                | TopologyEdit::MoveOpeningEdge { .. }
                | TopologyEdit::MovePartitionEdge { .. }
                | TopologyEdit::MoveElement { .. }
                | TopologyEdit::FillLoops { .. }
                | TopologyEdit::PullFace { .. }
                | TopologyEdit::ExtendPath { .. }
                | TopologyEdit::ClosePath { .. },
        },
    ] = request.steps.as_mut_slice()
    else {
        return Ok(false);
    };
    if request.action != Action::Apply || expected.is_some() {
        return Ok(false);
    }
    let document = &mut project.document;
    if request.base.as_deref() != Some(document.status().revision.as_str()) {
        return Err("文档已更改，请重新选取要编辑的对象。".into());
    }
    // Continuing a path or pulling a just-edited face uses the exact handle
    // returned by the preceding commit. The kernel revalidates it on write.
    if let Some((revision, handle)) = &project.last_edit
        && request.base.as_ref() == Some(revision)
        && let Target::Id { id } = target
        && handle.path == std::slice::from_ref(id)
    {
        *expected = Some(handle.clone());
        return Ok(true);
    }
    let mut query = Request::new(Action::Query);
    query.base = request.base.clone();
    query.steps.push(Step::ReadMeshes {
        targets: formo_api::PreviewTargets::Items(vec![target.clone()]),
        with_attributes: false,
    });
    let reply = document.execute(super::Access::READ, query);
    if let Some(error) = reply.error {
        return Err(super::failure(error));
    }
    let [formo_api::Outcome::Meshes { instances, .. }] = reply.results.as_slice() else {
        return Err("无法核对当前几何。".into());
    };
    let [one] = instances.as_slice() else {
        return Err("请选择单独构件。".into());
    };
    *expected = Some(one.handle.clone());
    Ok(true)
}

fn path_offset(origin: Point, end: Point) -> Result<Point, String> {
    let delta = std::array::from_fn(|i| end[i] - origin[i]);
    if !(0..3).all(|i| placement_fits(origin[i], delta[i])) {
        return Err("该端点超出建模精度，请将起点移近轮廓。".into());
    }
    Ok(delta)
}

pub(crate) fn command(body: &Value, objects: &[Object]) -> Result<Request, String> {
    let op = body["op"].as_str().ok_or("缺少命令名称")?;
    let mut request = Request::new(Action::Apply);
    let edit = |edit| -> Result<Step, String> {
        Ok(Step::EditObjects {
            targets: EditTargets::Items(targets(body)?),
            edit,
        })
    };
    request.steps = match op {
        "undo" => return Ok(Request::new(Action::Undo)),
        "redo" => return Ok(Request::new(Action::Redo)),
        "line" if body.get("id").is_some() => {
            let id: String = read(body, "id")?;
            if !objects.iter().any(|o| o.id == id && o.editable) {
                return Err("折线已失效，请重新选定起点。".into());
            }
            let origin: Point = read(body, "origin")?;
            let edit = if read::<bool>(body, "close")? {
                let eye: Point = read(body, "eye")?;
                TopologyEdit::ClosePath {
                    eye: Some(std::array::from_fn(|i| eye[i] - origin[i])),
                }
            } else {
                TopologyEdit::ExtendPath {
                    point: path_offset(origin, read(body, "end")?)?,
                }
            };
            vec![Step::EditTopology {
                target: Target::Id { id },
                scope: None,
                expected: None,
                edit,
            }]
        }
        "line" => {
            let origin: Point = read(body, "start")?;
            let end: Point = read(body, "end")?;
            vec![Step::Linework {
                alias: None,
                name: None,
                origin,
                points: vec![[0.; 3], path_offset(origin, end)?],
                edges: None,
            }]
        }
        "inset_rectangle" | "inset_loop" | "move_opening_edge" | "move_partition_edge" | "move_element" | "fill_loops" => {
            let id: String = read(body, "id")?;
            let placement = objects
                .iter()
                .find(|o| o.id == id && o.editable && !o.hidden && !o.locked)
                .and_then(|o| o.placement.as_ref())
                .ok_or("请选择一个可编辑的独立对象。")?;
            let edit = if body["op"] == "inset_rectangle" {
                formo_core::model::display::rectangle_edit(
                    placement,
                    read(body, "face")?,
                    read(body, "corners")?,
                )
            } else if body["op"] == "inset_loop" {
                let world: Vec<Point> = read(body, "points")?;
                TopologyEdit::InsetLoop {
                    face: read(body, "face")?,
                    points: world
                        .into_iter()
                        .map(|p| placement.local_point(p))
                        .collect(),
                    join_crossings: true,
                }
            } else if body["op"] == "fill_loops" {
                TopologyEdit::FillLoops {
                    eye: Some(placement.local_point(read(body, "eye")?)),
                }
            } else if body["op"] == "move_element" {
                let world: Point = read(body, "delta")?;
                TopologyEdit::MoveElement {
                    element: read(body, "element")?,
                    delta: placement.frame.transposed().apply(world),
                }
            } else if body["op"] == "move_partition_edge" {
                TopologyEdit::MovePartitionEdge {
                    edge: read(body, "edge")?,
                    distance: read(body, "distance")?,
                }
            } else {
                TopologyEdit::MoveOpeningEdge {
                    edge: read(body, "edge")?,
                    distance: read(body, "distance")?,
                }
            };
            vec![Step::EditTopology {
                target: Target::Id { id },
                scope: None,
                expected: None,
                edit,
            }]
        }
        "rectangle" => vec![rectangle(
            read(body, "start")?,
            read(body, "end")?,
            read(body, "normal")?,
        )?],
        "offset" => {
            let id: String = read(body, "id")?;
            if !objects.iter().any(|o| o.id == id && o.editable) {
                return Err("请选择可独立编辑的平面轮廓。".into());
            }
            vec![Step::EditTopology {
                target: Target::Id { id },
                scope: None,
                expected: None,
                edit: TopologyEdit::OffsetFace {
                    face: 0,
                    distance: read(body, "distance")?,
                },
            }]
        }
        "push_pull" if !body["region"].is_null() => {
            let id: String = read(body, "id")?;
            if !objects.iter().any(|o| o.id == id && o.editable) {
                return Err("请选择可编辑的独立面、外围或中心面。".into());
            }
            vec![Step::EditTopology {
                target: Target::Id { id },
                scope: None,
                expected: None,
                edit: TopologyEdit::PullFace {
                    face: read(body, "region")?,
                    distance: read(body, "height")?,
                    keep_base: read(body, "keep_base")?,
                },
            }]
        }
        "push_pull" => {
            if body.get("keep_base").is_some_and(|v| !v.is_boolean()) {
                return Err("保留底面应为开关值。".into());
            }
            // Only an independent profile is eligible here. Both modes keep
            // exactly one base cap. No attached wall or stacked cap is edited.
            let id: String = read(body, "id")?;
            let object = objects
                .iter()
                .find(|o| o.id == id && o.can_extrude())
                .ok_or("请选择一个可编辑的独立轮廓。")?;
            let axis = object.profile_axis.ok_or("请选择一个可编辑的独立轮廓。")?;
            let target = Target::Id { id };
            let height: f64 = read(body, "height")?;
            if let Some(bounds) = object.bounds
                && (0..3).any(|i| {
                    !placement_fits(f64::from(bounds[0][i]), axis[i] * height)
                        || !placement_fits(f64::from(bounds[1][i]), axis[i] * height)
                })
            {
                return Err(PRECISION.into());
            }
            vec![Step::Extrude {
                target,
                height: height.abs(),
                reverse: height < 0.,
            }]
        }
        "move" => transform(
            body,
            objects,
            ObjectEdit::Translate {
                delta: read(body, "delta")?,
            },
        )?,
        "scale" => vec![Step::Scale {
            target: target(body)?,
            factors: read(body, "factors")?,
            anchor: read(body, "anchor")?,
        }],
        "rotate" => {
            let axis = RotationAxis::Direction(read(body, "axis")?);
            transform(
                body,
                objects,
                ObjectEdit::Rotate {
                    axis,
                    degrees: read(body, "angle_deg")?,
                    pivot: Some(read(body, "center")?),
                },
            )?
        }
        "object_rename" => vec![Step::Rename {
            target: target(body)?,
            name: read(body, "name")?,
        }],
        "object_batch_rename" => {
            let names = body["names"].as_object().ok_or("请输入名称。")?;
            let targets = names
                .keys()
                .map(|id| Target::Id { id: id.clone() })
                .collect();
            let names = names
                .values()
                .map(|v| v.as_str().map(str::to_owned).ok_or("无效名称"))
                .collect::<Result<_, _>>()?;
            vec![Step::EditObjects {
                targets: EditTargets::Items(targets),
                edit: ObjectEdit::Rename { names },
            }]
        }
        "object_hide" | "object_show" => vec![edit(ObjectEdit::SetHidden {
            hidden: op == "object_hide",
        })?],
        "object_lock" | "object_unlock" => vec![edit(ObjectEdit::SetLocked {
            locked: op == "object_lock",
        })?],
        "object_layer" => vec![edit(ObjectEdit::AssignLayer {
            layer: read(body, "layer")?,
        })?],
        "layer_add" => vec![Step::DefineLayer {
            name: read(body, "name")?,
        }],
        "layer_active" => vec![Step::ActivateLayer {
            name: read(body, "layer")?,
        }],
        "layer_visible" => vec![Step::SetLayerState {
            name: read(body, "layer")?,
            visible: Some(read(body, "visible")?),
            locked: None,
        }],
        "layer_lock" => vec![Step::SetLayerState {
            name: read(body, "layer")?,
            locked: Some(read(body, "locked")?),
            visible: None,
        }],
        "apply_material" => vec![edit(ObjectEdit::Paint {
            material: read(body, "material")?,
        })?],
        "make_group" => vec![Step::GroupObjects {
            ids: read(body, "ids")?,
            name: read(body, "name")?,
        }],
        "explode" => {
            let [id]: [String; 1] = read(body, "ids")?;
            vec![Step::Ungroup { id }]
        }
        "component_make" => {
            let mut selected = targets(body)?;
            if selected.len() != 1 {
                return Err("请选择一个独立构件。".into());
            }
            let target = selected.remove(0);
            vec![
                Step::Rename {
                    target: target.clone(),
                    name: read(body, "name")?,
                },
                Step::MakeComponent { target },
            ]
        }
        "component_unique" => targets(body)?
            .into_iter()
            .map(|target| Step::MakeUnique { target })
            .collect(),
        _ => return Err(format!("独立桌面版尚未支持此操作 · {op}")),
    };
    Ok(request)
}

/// Standalone numeric controls accept the model protocol's five length
/// units and explicitly marked angles. Bare values follow the document's
/// length or angle unit, independent of annotation display. Expressions
/// and ambiguous compound measurements are rejected.
pub(crate) fn measurement(kind: &str, text: &str, bare: f64, decimal_comma: bool) -> Option<f64> {
    use formo_api::Unit;
    if text.len() > 150 {
        return None;
    }
    let mut field = text.trim().to_ascii_lowercase();
    if decimal_comma {
        field = field.replace(',', ".");
    }
    let (number, factor) = match kind {
        "length" => [
            ("mm", Unit::Mm),
            ("cm", Unit::Cm),
            ("m", Unit::M),
            ("ft", Unit::Ft),
            ("in", Unit::In),
            ("'", Unit::Ft),
            ("\"", Unit::In),
        ]
        .into_iter()
        .find_map(|(suffix, unit)| field.strip_suffix(suffix).map(|n| (n, unit.metres())))
        .unwrap_or((&field, bare)),
        "angle" => {
            if let Some(n) = field.strip_suffix("grad") {
                (n, std::f64::consts::PI / 200.)
            } else if let Some(n) = field.strip_suffix("rad") {
                (n, 1.)
            } else if let Some(n) = field
                .strip_suffix("deg")
                .or_else(|| field.strip_suffix('°'))
            {
                (n, std::f64::consts::PI / 180.)
            } else {
                (field.as_str(), bare)
            }
        }
        _ => return None,
    };
    let value = number.trim().parse::<f64>().ok()? * factor;
    value.is_finite().then_some(value)
}
#[cfg(test)]
mod tests {
    fn measurement(kind: &str, text: &str) -> Option<f64> {
        crate::app::units::UnitsSnapshot::default().parse_native(kind, text)
    }
    #[test]
    fn standalone_tool_inputs_in_model_units() {
        for (s, m) in [
            ("1.5", 1.5),
            ("-3 M", -3.),
            ("250 mm", 0.25),
            ("5.25cm", 0.0525),
            ("1in", 0.0254),
            ("6'", 1.8288),
            ("12\"", 0.3048),
        ] {
            assert!((measurement("length", s).unwrap() - m).abs() < 1e-12);
        }
        for s in ["90", "90°", "90 DEG", "1.5707963267948966rad"] {
            assert_eq!(measurement("angle", s), Some(std::f64::consts::FRAC_PI_2));
        }
        for invalid in [
            "", "-", "nan", "2b", "1,000", "1e999", "5ft 3in", "9°", "3+2",
        ] {
            assert_eq!(measurement("length", invalid), None);
        }
    }
}
