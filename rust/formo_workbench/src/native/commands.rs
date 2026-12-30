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

/// A single edit in metres at the observed revision. The caller supplies
/// the session, edit scope and grants separately when dispatching it.
pub(crate) fn single_step(base: String, step: Step) -> Request {
    Request {
        base: Some(base),
        steps: vec![step],
        ..Request::new(Action::Apply)
    }
}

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
pub(crate) fn rectangle(
    start: Point,
    end: Point,
    normal: Point,
    x_hint: Option<Point>,
) -> Result<Step, String> {
    let mut plane = WorkPlane { normal, x_hint };
    if x_hint.is_none() && normal[1] == 0. && normal[2] == 0. {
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

pub(crate) fn array_factors(body: &Value, cost: usize) -> Result<Vec<(u64, f64)>, String> {
    let Some(array) = body.get("array") else {
        return Ok(vec![(0, 1.)]);
    };
    let count = array.as_i64().ok_or("请输入阵列数量。")?;
    let total = count.unsigned_abs();
    if body["copy"] != true || !(2..=129).contains(&total) {
        return Err("阵列需要复制 2 至 129 份。".into());
    }
    let previous = match (body.get("array_from"), body["include_first"] == true) {
        (None, true) => 0,
        (None, false) => 1,
        (Some(value), false) => value
            .as_i64()
            .filter(|&old| {
                (2..total).contains(&old.unsigned_abs())
                    && old.signum() == count.signum()
                    && (count > 0 || count % old == 0)
            })
            .ok_or("请增加外排数量或按原等分数的整数倍细分。")?
            .unsigned_abs(),
        _ => return Err("阵列起点无效。".into()),
    };
    if cost.saturating_mul((total - previous) as usize) > formo_api::MAX_STEPS {
        return Err("请减小阵列数量，单次最多 256 步。".into());
    }
    // Internal positions use integer divisibility to skip every existing
    // interval boundary. Recompute the new points from the original stroke.
    Ok((0..total)
        .filter(|k| {
            if count > 0 || previous == 0 {
                *k >= previous
            } else {
                *k % (total / previous) != 0
            }
        })
        .map(|k| {
            (
                k,
                if count > 0 {
                    (k + 1) as f64
                } else if k == 0 {
                    1.
                } else {
                    k as f64 / (-count) as f64
                },
            )
        })
        .collect())
}

fn guide_indices(body: &Value, key: &str) -> Result<Vec<usize>, String> {
    let indices: Vec<usize> = read(body, key)?;
    if indices.is_empty()
        || indices.len() > formo_api::MAX_STEPS
        || indices.windows(2).any(|w| w[0] >= w[1])
    {
        return Err("请选择不同的辅助对象，单次最多 256 个。".into());
    }
    Ok(indices)
}

fn append_guides(
    steps: &mut Vec<Step>,
    indices: &[usize],
    edit: &ObjectEdit,
    copy: bool,
) -> Result<(), String> {
    if steps.len() + indices.len() > formo_api::MAX_STEPS {
        return Err("单次操作最多 256 步。".into());
    }
    for &index in indices {
        steps.push(match *edit {
            ObjectEdit::Translate { delta } => Step::TranslateGuide { index, copy, delta },
            ObjectEdit::Rotate {
                axis,
                degrees,
                pivot: Some(pivot),
            } => Step::RotateGuide {
                index,
                copy,
                axis,
                degrees,
                pivot,
            },
            _ => return Err("辅助对象仅支持移动和旋转。".into()),
        });
    }
    Ok(())
}

/// One copy per selected leaf, followed by one transform. References stay
/// inside this batch and the host selects the new IDs from the commit event.
fn transform(body: &Value, objects: &[Object], edit: ObjectEdit) -> Result<Vec<Step>, String> {
    let guides = if body.get("guide_indices").is_some() {
        guide_indices(body, "guide_indices")?
    } else {
        vec![]
    };
    if body.get("array").is_none() {
        return transform_at(body, objects, edit, 0, &guides);
    }
    let mut steps = Vec::new();
    for (k, factor) in array_factors(body, targets(body)?.len() + 1 + guides.len())? {
        // Always evaluate against the source placement, not the rounded last copy.
        let next = match &edit {
            ObjectEdit::Translate { delta } => ObjectEdit::Translate {
                delta: delta.map(|d| d * factor),
            },
            ObjectEdit::Rotate {
                axis,
                degrees,
                pivot,
            } => ObjectEdit::Rotate {
                axis: axis.clone(),
                degrees: degrees * factor,
                pivot: *pivot,
            },
            _ => return Err("只支持移动和旋转阵列。".into()),
        };
        steps.extend(transform_at(body, objects, next, k, &guides)?);
    }
    Ok(steps)
}

// A missing mesh row must never become permission to move its owner.
// Only explicit closed placements can accompany a partial selection.
fn closed_placements(
    body: &Value,
    objects: &[Object],
) -> Result<std::collections::BTreeSet<String>, String> {
    if body.get("placements").is_none() {
        return Ok(Default::default());
    }
    let ids: Vec<String> = read(body, "placements")?;
    let mut closed = std::collections::BTreeSet::new();
    for id in ids {
        if !objects
            .iter()
            .any(|o| o.id == id && o.editable && !o.hidden && !o.locked && o.placement.is_none())
            || !closed.insert(id)
        {
            return Err("请重新选择未锁定的完整组或组件。".into());
        }
    }
    Ok(closed)
}

fn transform_at(
    body: &Value,
    objects: &[Object],
    edit: ObjectEdit,
    ordinal: u64,
    guides: &[usize],
) -> Result<Vec<Step>, String> {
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
    let closed = closed_placements(body, objects)?;
    if !closed.is_empty()
        && (body["parts"]
            .as_object()
            .is_none_or(|map| map.is_empty() || map.len() + closed.len() != items.len())
            || !closed
                .iter()
                .all(|id| ids.contains(id.as_str()) && body["parts"].get(id).is_none()))
    {
        return Err("组和局部几何的选区已改变。".into());
    }
    if !copying && body.get("parts").is_some() {
        let ObjectEdit::Rotate {
            axis,
            degrees,
            pivot: Some(pivot),
        } = &edit
        else {
            return Err("请重新选取要旋转的局部几何。".into());
        };
        let mut parts: std::collections::BTreeMap<String, Vec<formo_api::Element>> =
            read(body, "parts")?;
        if parts.len() + closed.len() != items.len() || body.get("array").is_some() {
            return Err("请核对原始选区。旋转阵列需要先开启复制。".into());
        }
        for target in items {
            let Target::Id { ref id } = target else {
                return Err("请选择独立网格。".into());
            };
            if closed.contains(id) {
                continue;
            }
            let elements = parts.remove(id).ok_or("选区已改变，请重新选择。")?;
            steps.push(Step::EditTopology {
                target,
                scope: None,
                expected: None,
                edit: TopologyEdit::RotateWithFolds {
                    elements,
                    axis: *axis,
                    pivot: *pivot,
                    degrees: *degrees,
                },
            });
        }
        if !closed.is_empty() {
            steps.push(Step::EditObjects {
                targets: EditTargets::Items(
                    closed.into_iter().map(|id| Target::Id { id }).collect(),
                ),
                edit: edit.clone(),
            });
        }
        append_guides(&mut steps, guides, &edit, false)?;
        return Ok(steps);
    }
    if copying {
        let ids_count = items.len();
        for (index, item) in items.iter_mut().enumerate() {
            let alias = format!("copy_{ordinal}_{index}");
            let target = std::mem::replace(
                item,
                Target::Ref {
                    alias: alias.clone(),
                },
            );
            steps.push(if let Some(parts) = body.get("parts") {
                let Target::Id { id } = &target else {
                    return Err("请选择独立网格。".into());
                };
                if closed.contains(id) {
                    Step::Duplicate {
                        target,
                        alias: Some(alias),
                        name: None,
                    }
                } else {
                    let elements = read(parts, id)?;
                    Step::CopyElements {
                        target,
                        expected: None,
                        elements,
                        alias: Some(alias),
                    }
                }
            } else if let Some(parts) = body.get("elements") {
                if ids_count != 1 || parts.is_null() {
                    return Err("请在一个网格中选取边或面。".into());
                }
                Step::CopyElements {
                    target,
                    expected: None,
                    elements: read(body, "elements")?,
                    alias: Some(alias),
                }
            } else {
                Step::Duplicate {
                    target,
                    alias: Some(alias),
                    name: None,
                }
            });
        }
    }
    // Keep guide copies within their own array position. The final
    // transform consumes precisely the geometry aliases for this position.
    if copying {
        append_guides(&mut steps, guides, &edit, true)?;
    }
    steps.push(Step::EditObjects {
        targets: EditTargets::Items(items),
        edit: edit.clone(),
    });
    if !copying {
        append_guides(&mut steps, guides, &edit, false)?;
    }
    Ok(steps)
}

/// Turn two viewport snaps into directed original edges. Never infer a mesh
/// index from a rendered edge, a triangle or the order of matching positions.
pub(super) fn cut_request(
    projects: &super::Projects,
    session: &str,
    path: &[String],
    base: String,
    id: String,
    faces: &[usize],
    ends: [([f32; 3], formo_api::SnapFeature); 2],
) -> Result<Request, String> {
    let mut projects = projects.lock()?;
    let project = projects.get_mut(session).ok_or("文档已关闭")?;
    if project.scope.ids != path {
        return Err("编辑范围已改变，请重新选择。".into());
    }
    let target = project.scope.target(&id)?;
    let (handle, edit) = project
        .document
        .resolve_division(
            &base,
            target,
            faces,
            ends.map(|(point, kind)| (point.map(f64::from), kind)),
        )
        .map_err(|error| match error.code.as_str() {
            "snap" => "边界点已失效或超出精度，请重新捕捉。".to_owned(),
            "boundary" => "请捕捉同一可见面或连续共面区域的两条外边。".to_owned(),
            _ => super::failure(error),
        })?;
    let step = Step::EditTopology {
        target: Target::Id { id },
        expected: Some(handle),
        scope: None,
        edit,
    };
    Ok(single_step(base, step))
}

fn visibility_steps(
    parts: std::collections::BTreeMap<String, Vec<formo_api::Element>>,
    hidden: bool,
) -> Vec<Step> {
    parts
        .into_iter()
        .map(|(id, elements)| Step::EditTopology {
            target: Target::Id { id },
            scope: None,
            expected: None,
            edit: TopologyEdit::SetHidden { elements, hidden },
        })
        .collect()
}

// Re-read hidden elements in the active document. The normal binder adds
// current occurrence handles, and commit still checks the original base.
pub(super) fn prepare_visibility(
    project: &super::Project,
    request: &mut Request,
) -> Result<(), String> {
    if let [Step::UnhideObjects { last }] = request.steps.as_slice() {
        let last = *last;
        let path = &project.scope.ids;
        let selected = project
            .document
            .hidden_selection(path, last)
            .map_err(|e| e.message)?;
        if selected.is_empty() {
            return Err("当前范围内没有可恢复的隐藏内容。".into());
        }
        let mut steps = visibility_steps(selected.elements, false);
        if !selected.objects.is_empty() {
            steps.push(if path.is_empty() {
                Step::UnhideObjects { last }
            } else {
                Step::SetMemberVisibility {
                    path: path.clone(),
                    ids: selected.objects,
                    hidden: false,
                }
            });
        }
        request.steps = steps;
    } else if !project.scope.ids.is_empty()
        && let Some(
            step @ Step::EditObjects {
                edit: ObjectEdit::SetHidden { .. },
                ..
            },
        ) = request.steps.last_mut()
    {
        let Step::EditObjects {
            targets: EditTargets::Items(targets),
            edit: ObjectEdit::SetHidden { hidden },
        } = step
        else {
            return Err("请重新选择组内对象。".into());
        };
        let ids = targets
            .iter()
            .map(|t| match t {
                Target::Id { id } => Ok(id.clone()),
                _ => Err("请重新选择组内对象。"),
            })
            .collect::<Result<Vec<_>, _>>()?;
        *step = Step::SetMemberVisibility {
            path: project.scope.ids.clone(),
            ids,
            hidden: *hidden,
        };
    }
    Ok(())
}

/// Bind a private editor gesture to the exact revision used to pick the face or draw the last edge.
/// Read only the chosen occurrence, never on hover. Plugin and recipe
/// requests bypass this editor route and must supply their own handles.
pub(super) fn bind_local(
    project: &mut super::Project,
    request: &mut Request,
) -> Result<bool, String> {
    // A confirmed dimension removal is checked before resolving the
    // surviving geometry. Only mesh steps need occurrence handles.
    let steps = match request.steps.as_mut_slice() {
        [
            Step::EditDimension {
                edit: formo_api::DimensionEdit::Remove { .. },
            },
            rest @ ..,
        ] => rest,
        steps => steps,
    };
    let geometry_len = steps
        .iter()
        .position(|step| {
            matches!(
                step,
                Step::TranslateGuide { copy: false, .. }
                    | Step::RotateGuide { copy: false, .. }
                    | Step::RemoveGuides { .. }
                    | Step::EditLeader { .. }
                    | Step::EditDimension { .. }
            )
        })
        .unwrap_or(steps.len());
    if matches!(
        &*steps,
        [Step::EditTopology {
            edit: TopologyEdit::CutFace { .. } | TopologyEdit::CutAcross { .. },
            expected: Some(_),
            ..
        }]
    ) {
        // The snaps already included the original handle.
        return Ok(true);
    }
    let paints_faces = geometry_len > 1
        && steps[..geometry_len].iter().any(|s| {
            matches!(
                s,
                Step::EditTopology {
                    edit: TopologyEdit::SetAttributes { .. },
                    ..
                }
            )
        })
        && steps[..geometry_len].iter().all(|s| {
            matches!(
                s,
                Step::DefineMaterial { .. }
                    | Step::SetMaterialTexture { .. }
                    | Step::SetMaterialColor { .. }
                    | Step::EditTopology {
                        edit: TopologyEdit::SetAttributes { .. },
                        ..
                    }
            )
        });
    let mixed_move = matches!(&steps[..geometry_len],
        [local @ ..,Step::EditObjects{edit:ObjectEdit::Translate{..},..}]
        if !local.is_empty() && local.iter().all(|s| matches!(s,Step::EditTopology{edit:TopologyEdit::MoveElements{..}|TopologyEdit::MoveWithFolds{..},..})));
    if paints_faces
        || steps.iter().any(|step| {
            matches!(
                step,
                Step::EditTopology {
                    edit: TopologyEdit::SetHidden { .. },
                    ..
                }
            )
        })
        || mixed_move
        || matches!(&steps[..geometry_len],
        [local @ .., Step::EditObjects { edit: ObjectEdit::Rotate { .. }, .. }]
        if !local.is_empty() && local.iter().all(|s| matches!(s, Step::EditTopology {
            edit: TopologyEdit::RotateElements { .. } | TopologyEdit::RotateWithFolds { .. }, ..
        })))
        || matches!(
            steps.first(),
            Some(
                Step::CopyElements { .. }
                    | Step::GroupElements { .. }
                    | Step::ComponentElements { .. }
                    | Step::RemoveSelectedRoots { .. }
            )
        )
        || geometry_len > 1
            && steps[..geometry_len].iter().all(|s| {
                matches!(
                    s,
                    Step::EditTopology {
                        edit: TopologyEdit::MoveElements { .. } | TopologyEdit::MoveWithFolds { .. }
                            | TopologyEdit::RotateElements { .. } | TopologyEdit::RotateWithFolds { .. }
                            | TopologyEdit::EraseElements { .. }
                            | TopologyEdit::SetAttributes { .. }
                            | TopologyEdit::PaintSample { .. }
                            | TopologyEdit::Bevel { .. }
                            | TopologyEdit::ReverseFaces { .. }
                            | TopologyEdit::StyleEdges { .. },
                        ..
                    }
                )
            })
    {
        let mut handles = std::collections::HashMap::new();
        let mut bind =
            |id: &str, expected: &mut Option<formo_api::MeshHandle>| -> Result<(), String> {
                if expected.is_none() {
                    let handle = match handles.entry(id.to_owned()) {
                        std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
                        std::collections::hash_map::Entry::Vacant(e) => e.insert(observed_handle(
                            project,
                            request.base.as_deref(),
                            &Target::Id { id: id.to_owned() },
                        )?),
                    };
                    *expected = Some(handle.clone());
                }
                Ok(())
            };
        for step in steps.iter_mut() {
            match step {
                Step::CopyElements {
                    target: Target::Id { id },
                    expected,
                    ..
                }
                | Step::EditTopology {
                    target: Target::Id { id },
                    expected,
                    ..
                } => bind(id, expected)?,
                Step::GroupElements { selections, .. }
                | Step::ComponentElements { selections, .. } => {
                    for part in selections {
                        bind(&part.id, &mut part.expected)?
                    }
                }
                _ => {}
            }
        }
        return Ok(true);
    }
    let [
        Step::EditTopology {
            target: target @ Target::Id { .. },
            expected,
            scope: None,
            edit:
                TopologyEdit::Bevel { .. }
                | TopologyEdit::RoundCorner { .. }
                | TopologyEdit::FollowPath { .. }
                | TopologyEdit::Revolve { .. }
                | TopologyEdit::OffsetFace { .. }
                | TopologyEdit::InsetRectangle { .. }
                | TopologyEdit::InsetCircle { .. }
                | TopologyEdit::InsetLoop { .. }
                | TopologyEdit::MoveOpeningEdge { .. }
                | TopologyEdit::MovePartitionEdge { .. }
                | TopologyEdit::MoveElement { .. }
                | TopologyEdit::MoveConnected { .. }
                | TopologyEdit::MoveElements { .. } | TopologyEdit::MoveWithFolds { .. }
                | TopologyEdit::RotateElements { .. } | TopologyEdit::RotateWithFolds { .. }
                | TopologyEdit::EraseElements { .. }
                | TopologyEdit::ReverseFaces { .. }
                | TopologyEdit::StyleEdges { .. }
                | TopologyEdit::SetAttributes { .. }
                | TopologyEdit::PositionTexture { .. }
                | TopologyEdit::PaintSample { .. }
                | TopologyEdit::FillLoops { .. }
                | TopologyEdit::PullFace { .. }
                | TopologyEdit::ExtendPath { .. }
                | TopologyEdit::ClosePath { .. },
        },
    ] = &mut steps[..geometry_len]
    else {
        return Ok(false);
    };
    if request.action != Action::Apply || expected.is_some() {
        return Ok(false);
    }
    *expected = Some(observed_handle(project, request.base.as_deref(), target)?);
    Ok(true)
}

pub(super) fn observed_handle(
    project: &mut super::Project,
    base: Option<&str>,
    target: &Target,
) -> Result<formo_api::MeshHandle, String> {
    let document = &mut project.document;
    if base != Some(document.status().revision.as_str()) {
        return Err("文档已更改，请重新选取要编辑的对象。".into());
    }
    // Continuing a path or pulling a just-edited face uses the exact handle
    // returned by the preceding commit. The kernel revalidates it on write.
    if let Some((revision, handle)) = &project.last_edit
        && base == Some(revision.as_str())
        && let Target::Id { id } = target
        && handle.path == std::slice::from_ref(id)
    {
        return Ok(handle.clone());
    }
    let mut query = Request::new(Action::Query);
    query.base = base.map(str::to_owned);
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
    Ok(one.handle.clone())
}

fn path_offset(origin: Point, end: Point) -> Result<Point, String> {
    let delta = std::array::from_fn(|i| end[i] - origin[i]);
    if !(0..3).all(|i| placement_fits(origin[i], delta[i])) {
        return Err("该端点超出建模精度，请将起点移近轮廓。".into());
    }
    Ok(delta)
}

fn section_command(
    op: &str,
    body: &Value,
    objects: &[Object],
) -> Result<formo_api::SectionEdit, String> {
    use formo_api::SectionEdit as E;
    let key = || read::<u64>(body, "id");
    Ok(match op {
        "section_place" => E::Place {
            plane: formo_api::CutPlane {
                origin: read(body, "point")?,
                normal: read(body, "normal")?,
            },
        },
        "section_enable" => E::Activate {
            id: key()?,
            active: read(body, "enabled")?,
        },
        "section_motion" => match read::<E>(body, "edit")? {
            edit @ (E::Translate { .. } | E::Rotate { .. }) => edit,
            _ => return Err("请选择剖面移动或旋转操作。".into()),
        },
        "section_offset" => E::Offset {
            id: key()?,
            distance: read(body, "distance")?,
        },
        "section_reverse" => E::Reverse { id: key()? },
        "section_rename" => E::Rename {
            id: key()?,
            name: read(body, "name")?,
            symbol: read(body, "symbol")?,
        },
        "section_appearance" => E::Appearance {
            id: key()?,
            color: read(body, "color")?,
            spacing: read(body, "spacing")?,
        },
        "section_fill" => E::Fill {
            id: key()?,
            pattern: read(body, "pattern")?,
        },
        "section_frame" => E::Frame {
            id: key()?,
            shown: read(body, "shown")?,
        },
        "section_box_add" => {
            let ids: std::collections::HashSet<String> = read(body, "ids")?;
            let mut lo = [f64::INFINITY; 3];
            let mut hi = [f64::NEG_INFINITY; 3];
            let mut count = 0;
            for obj in objects
                .iter()
                .filter(|o| !o.hidden && (ids.is_empty() || ids.contains(&o.id)))
            {
                if let Some([a, b]) = obj.bounds {
                    count += 1;
                    for i in 0..3 {
                        lo[i] = lo[i].min(f64::from(a[i]));
                        hi[i] = hi[i].max(f64::from(b[i]));
                    }
                }
            }
            if count == 0 || count < ids.len() {
                return Err("请先创建或选中可见模型。".into());
            }
            let pad = (0..3).map(|i| (hi[i] - lo[i]) * 0.05).fold(0.01, f64::max);
            E::Box {
                lo: lo.map(|v| v - pad),
                hi: hi.map(|v| v + pad),
            }
        }
        "section_box_edit" if body.get("name").is_some() => E::RenameBox {
            id: key()?,
            name: read(body, "name")?,
        },
        "section_box_edit" if body.get("face").is_some() => E::Face {
            id: key()?,
            face: read(body, "face")?,
            value: read(body, "value")?,
        },
        "section_box_edit" if body.get("frame").is_some() => E::Frame {
            id: key()?,
            shown: read(body, "frame")?,
        },
        "section_box_edit" if body.get("active").is_some() => E::Activate {
            id: key()?,
            active: read(body, "active")?,
        },
        "section_box_edit" => E::Fill {
            id: key()?,
            pattern: read(body, "pattern")?,
        },
        _ => return Err("未知剖切操作。".into()),
    })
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
        "site_location" => {
            if !body["capture"].is_null() {
                return Err("Offline projects cannot fetch a map.".into());
            }
            vec![Step::Terrain {
                edit: formo_api::TerrainEdit::Locate {
                    position: read(body, "position")?,
                    move_existing: read(body, "move_existing")?,
                },
            }]
        }
        "site_point" => vec![Step::Terrain {
            edit: formo_api::TerrainEdit::SurveyPoint {
                position: read(body, "position")?,
                name: read(body, "name")?,
            },
        }],
        "site_path" => vec![Step::Terrain {
            edit: formo_api::TerrainEdit::Trace {
                points: read(body, "points")?,
                closed: read(body, "closed")?,
                name: body["name"].as_str().map(str::to_owned),
            },
        }],
        "site_path_move" => vec![Step::Terrain {
            edit: formo_api::TerrainEdit::MoveNode {
                id: read(body, "id")?,
                node: read(body, "node")?,
                xy: read(body, "xy")?,
            },
        }],
        "terrain_profile_add" => vec![Step::Terrain {
            edit: formo_api::TerrainEdit::AddProfile {
                target: read(body, "terrain_id")?,
                points: read(body, "points")?,
            },
        }],
        "terrain_grid" | "terrain_deform" | "terrain_points" | "terrain_contours"
        | "terrain_height" | "terrain_stamp" | "terrain_drape" | "terrain_settings" => {
            use formo_api::TerrainEdit::*;
            let fields = body.as_object().ok_or("无效的地形参数。")?;
            let edit = match op {
                "terrain_grid" => Grid {
                    start: read(body, "start")?,
                    end: read(body, "end")?,
                    cell: read(body, "cell")?,
                    relief: read(body, "relief")?,
                    seed: read(body, "seed")?,
                },
                "terrain_deform" => Deform {
                    target: read(body, "target")?,
                    start: read(body, "start")?,
                    radius: read(body, "radius")?,
                    height: read(body, "height")?,
                },
                "terrain_settings" => {
                    if fields.keys().any(|key| {
                        !matches!(key.as_str(), "op" | "terrain_id" | "show_contours" | "spacing")
                    }) {
                        return Err("地形显示设置不支持重建地形。".into());
                    }
                    Display {
                        target: read(body, "terrain_id")?,
                        show_contours: read(body, "show_contours")?,
                        spacing: read(body, "spacing")?,
                    }
                }
                "terrain_stamp" => Stamp {
                    target: read(body, "target")?,
                    footprint: read(body, "footprint")?,
                    height: read(body, "height")?,
                    slope: read(body, "slope")?,
                },
                "terrain_drape" => Drape {
                    target: read(body, "target")?,
                    sources: read(body, "sources")?,
                },
                "terrain_points" => {
                    // A legacy rim limit must not silently build the full survey hull.
                    if fields.keys().any(|key| {
                        !matches!(key.as_str(), "op" | "sources" | "guides")
                    }) {
                        return Err("从测量点生成地形不支持限制边长或替换原地形。".into());
                    }
                    Points {
                        sources: read(body, "sources")?,
                        guides: read(body, "guides")?,
                    }
                }
                "terrain_contours" => Contours {
                    sources: read(body, "sources")?,
                    cell: read(body, "size")?,
                },
                _ => {
                    let id: String = read(body, "id")?;
                    let height = read(body, "height")?;
                    if let Some(index) = id.strip_prefix("guide:").and_then(|s| s.parse().ok()) {
                        GuideHeight { index, height }
                    } else {
                        EdgeHeight {
                            target: id,
                            edge: read(body, "edge")?,
                            height,
                        }
                    }
                }
            };
            vec![Step::Terrain { edit }]
        }
        "dimension_edit" => {
            let index = body["id"]
                .as_str()
                .and_then(|s| s.strip_prefix("dimension:"))
                .and_then(|s| s.parse().ok())
                .ok_or("请重新选择尺寸。")?;
            vec![Step::EditDimension {
                edit: formo_api::DimensionEdit::Text {
                    index,
                    text: read(body, "text")?,
                },
            }]
        }
        "dimension_move" => vec![Step::EditDimension {
            edit: formo_api::DimensionEdit::Move {
                indices: read(body, "indices")?,
                delta: read(body, "delta")?,
            },
        }],
        "label_add" => vec![Step::EditLeader {
            edit: formo_api::LeaderEdit::Place {
                anchor: read(body, "anchor")?,
                at: read(body, "at")?,
                text: read(body, "text")?,
            },
        }],
        "label_move_many" => vec![Step::EditLeader {
            edit: formo_api::LeaderEdit::MoveMany {
                indices: read(body, "indices")?,
                delta: read(body, "delta")?,
            },
        }],
        "label_edit" | "label_move" => {
            let index = body["id"]
                .as_str()
                .and_then(|s| s.strip_prefix("label:"))
                .and_then(|s| s.parse().ok())
                .ok_or("请重新选择文字标注。")?;
            let edit = if op == "label_edit" {
                formo_api::LeaderEdit::Text {
                    index,
                    text: read(body, "text")?,
                }
            } else {
                formo_api::LeaderEdit::Move {
                    index,
                    delta: read(body, "delta")?,
                }
            };
            vec![Step::EditLeader { edit }]
        }
        "hide_elements" => {
            let mut parts: std::collections::BTreeMap<String, Vec<formo_api::Element>> =
                read(body, "parts")?;
            let ids: Option<Vec<String>> = read(body, "placements")?;
            for elements in parts.values_mut() {
                elements.retain(|e| e.kind != formo_api::ElementKind::Vertex);
                if elements.is_empty() {
                    return Err("请选择边、面或组。".into());
                }
            }
            let mut steps = visibility_steps(parts, true);
            if let Some(ids) = ids.filter(|ids| !ids.is_empty()) {
                steps.push(Step::EditObjects {
                    targets: EditTargets::Items(
                        ids.into_iter().map(|id| Target::Id { id }).collect(),
                    ),
                    edit: ObjectEdit::SetHidden { hidden: true },
                });
            }
            steps
        }
        "unhide_objects" => vec![Step::UnhideObjects {
            last: read(body, "last")?,
        }],
        "annotation_style" => {
            let mut fields = body.clone();
            fields
                .as_object_mut()
                .ok_or("Invalid dimension style.")?
                .remove("op");
            let changes = serde_json::from_value(fields).map_err(|_| "Invalid dimension style.")?;
            vec![Step::EditScene {
                edit: formo_api::SceneEdit::DimensionStyle { changes },
            }]
        }
        "units_set" => vec![Step::EditScene {
            edit: formo_api::SceneEdit::DocumentUnits {
                settings: read(body, "settings")?,
            },
        }],
        "animation_settings" => vec![Step::EditScene {
            edit: formo_api::SceneEdit::Animation {
                settings: formo_api::SceneAnimation {
                    enabled: read(body, "enabled")?,
                    transition: read(body, "transition")?,
                    pause: read(body, "pause")?,
                },
            },
        }],
        "modeling_aids" => vec![Step::EditScene {
            edit: formo_api::SceneEdit::ModelingAids {
                aids: read(body, "aids")?,
            },
        }],
        "scene_add"
        | "scene_update"
        | "scene_show"
        | "scene_rename"
        | "scene_tree_move"
        | "scene_folder_add"
        | "scene_folder_rename" => {
            use formo_api::SceneEdit::*;
            let edit = match op {
                "scene_add" => Add {
                    pane: read(body, "pane")?,
                    name: read(body, "name")?,
                    folder: read(body, "folder")?,
                    camera: read(body, "camera")?,
                    style: read(body, "style")?,
                },
                "scene_update" => Update {
                    pane: read(body, "pane")?,
                    id: read(body, "id")?,
                    camera: read(body, "camera")?,
                    style: read(body, "style")?,
                },
                "scene_show" => Show {
                    pane: read(body, "pane")?,
                    id: read(body, "id")?,
                },
                "scene_rename" => Rename {
                    id: read(body, "id")?,
                    name: read(body, "name")?,
                },
                "scene_folder_add" => AddFolder {
                    name: read(body, "name")?,
                    parent: read(body, "parent")?,
                },
                "scene_folder_rename" => RenameFolder {
                    folder: read(body, "folder")?,
                    name: read(body, "name")?,
                },
                _ if body["folder"].is_string() => MoveFolder {
                    folder: read(body, "folder")?,
                    parent: read(body, "parent")?,
                },
                _ => Move {
                    id: read(body, "id")?,
                    parent: read(body, "parent")?,
                    before: read(body, "before")?,
                },
            };
            vec![Step::EditScene { edit }]
        }
        "section_place" | "section_motion" | "section_offset" | "section_enable" | "section_reverse"
        | "section_rename" | "section_fill" | "section_appearance" | "section_frame" | "section_box_add"
        | "section_box_edit" => vec![Step::EditSection {
            edit: section_command(op, body, objects)?,
        }],
        "follow_me" => vec![Step::EditTopology {
            target: target(body)?,
            expected: None,
            scope: None,
            edit: if body["revolve"] == true {
                TopologyEdit::Revolve {
                    face: read(body, "face")?,
                    path: read(body, "path")?,
                }
            } else {
                TopologyEdit::FollowPath {
                    face: read(body, "face")?,
                    path: read(body, "path")?,
                    closed: read(body, "closed")?,
                }
            },
        }],
        "change_axes" => vec![Step::ChangeAxes {
            target: target(body)?,
            origin: read(body, "origin")?,
            red: read(body, "red")?,
            green: read(body, "green")?,
            instances: read(body, "instances")?,
        }],
        "undo" => return Ok(Request::new(Action::Undo)),
        "redo" => return Ok(Request::new(Action::Redo)),
        "line" if body["attached"] == true => {
            let owner = target(body)?;
            let close: bool = read(body, "close")?;
            let origin: Point = read(body, if close { "origin" } else { "start" })?;
            let path: Vec<Point> = if close {
                read(body, "path")?
            } else {
                vec![origin, read(body, "end")?]
            };
            let mut steps = vec![
                Step::Get { target: owner },
                Step::Linework {
                    alias: Some("stroke".into()),
                    name: None,
                    origin,
                    edges: None,
                    points: path
                        .into_iter()
                        .map(|p| path_offset(origin, p))
                        .collect::<Result<_, _>>()?,
                },
            ];
            if close {
                let eye: Point = read(body, "eye")?;
                steps.push(Step::EditTopology {
                    target: Target::Ref {
                        alias: "stroke".into(),
                    },
                    scope: None,
                    expected: None,
                    edit: TopologyEdit::ClosePath {
                        eye: Some(std::array::from_fn(|i| eye[i] - origin[i])),
                    },
                });
            }
            steps
        }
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
        "round_corner"
        | "inset_rectangle"
        | "inset_circle"
        | "inset_loop"
        | "move_opening_edge"
        | "move_partition_edge"
        | "move_element"
        | "fill_loops" => {
            let id: String = read(body, "id")?;
            let placement = objects
                .iter()
                .find(|o| o.id == id && o.editable && !o.hidden && !o.locked)
                .and_then(|o| o.placement.as_ref())
                .ok_or("请选择一个可编辑的独立对象。")?;
            let edit = if body["op"] == "round_corner" {
                TopologyEdit::RoundCorner {
                    edges: read(body, "edges")?,
                    distance: read(body, "distance")?,
                    segments: read(body, "segments")?,
                }
            } else if body["op"] == "inset_rectangle" {
                formo_core::model::display::rectangle_edit(
                    placement,
                    read(body, "face")?,
                    read(body, "corners")?,
                )
            } else if body["op"] == "inset_circle" {
                formo_core::model::display::circle_edit(
                    placement,
                    read(body, "face")?,
                    read(body, "center")?,
                    read(body, "normal")?,
                    read(body, "rim")?,
                    read(body, "radius")?,
                    read(body, "sides")?,
                )
                .map_err(super::failure)?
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
                let element = read(body, "element")?;
                let delta = placement.frame.inverse_axes().apply(world);
                if body["fold"] == true && (body.get("elements").is_some() || body["connected"] != true) {
                    TopologyEdit::MoveWithFolds {
                        elements: if body.get("elements").is_some() {
                            read(body, "elements")?
                        } else {
                            vec![element]
                        },
                        delta,
                    }
                } else if body.get("elements").is_some() {
                    TopologyEdit::MoveElements {
                        elements: read(body, "elements")?,
                        delta,
                    }
                } else if body["connected"] == true {
                    TopologyEdit::MoveConnected { element, delta }
                } else {
                    TopologyEdit::MoveElement { element, delta }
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
        "rotated_rectangle" => {
            let points = read(body, "points")?;
            let typed = read(body, "typed")?;
            let step = if body.get("normal").is_some() {
                formo_core::model::display::rotated_rectangle_facing(
                    points,
                    typed,
                    read(body, "normal")?,
                )
            } else {
                formo_core::model::display::rotated_rectangle(points, typed)
            };
            vec![step.map_err(super::failure)?]
        }
        "rectangle" => vec![rectangle(
            read(body, "start")?,
            read(body, "end")?,
            read(body, "normal")?,
            read(body, "x_hint")?,
        )?],
        "offset" => {
            let id: String = read(body, "id")?;
            if !objects.iter().any(|o| o.id == id && o.editable && !o.hidden && !o.locked) {
                return Err("请选择可编辑的可见面。".into());
            }
            vec![Step::EditTopology {
                target: Target::Id { id },
                scope: None,
                expected: None,
                edit: TopologyEdit::OffsetFace {
                    face: if body.get("face").is_some() { read(body, "face")? } else { 0 },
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
                && !formo_core::model::display::extrusion_fits(
                    bounds.map(|p| p.map(f64::from)),
                    axis,
                    height,
                )
            {
                return Err(PRECISION.into());
            }
            vec![Step::Extrude {
                target,
                height: height.abs(),
                reverse: height < 0.,
            }]
        }
        "move_parts" => {
            let world: Point = read(body, "delta")?;
            let parts: std::collections::BTreeMap<String, Vec<formo_api::Element>> =
                read(body, "parts")?;
            let closed = closed_placements(body, objects)?;
            if parts.is_empty()
                || !(2..=formo_api::MAX_STEPS).contains(&(parts.len() + closed.len()))
                || closed.iter().any(|id| parts.contains_key(id))
            {
                return Err("请选取 2 到 256 个不同的可编辑对象。".into());
            }
            let mut steps = Vec::with_capacity(parts.len() + 1);
            for (id, elements) in parts {
                let placement = objects
                    .iter()
                    .find(|o| o.id == id && o.editable && !o.hidden && !o.locked)
                    .and_then(|o| o.placement.as_ref())
                    .ok_or("请重新选取可编辑网格。")?;
                let delta = placement.frame.inverse_axes().apply(world);
                steps.push(Step::EditTopology {
                    target: Target::Id { id },
                    scope: None,
                    expected: None,
                    edit: if body["fold"] == true {
                        TopologyEdit::MoveWithFolds { elements, delta }
                    } else {
                        TopologyEdit::MoveElements { elements, delta }
                    },
                });
            }
            if !closed.is_empty() {
                steps.push(Step::EditObjects {
                    targets: EditTargets::Items(
                        closed.into_iter().map(|id| Target::Id { id }).collect(),
                    ),
                    edit: ObjectEdit::Translate { delta: world },
                });
            }
            steps
        }
        "move" => transform(
            body,
            objects,
            ObjectEdit::Translate {
                delta: read(body, "delta")?,
            },
        )?,
        "scale_exact" => vec![Step::ScaleExact {
            target: target(body)?,
            factors: read(body, "factors")?,
            anchor: read(body, "anchor")?,
            pivot: read(body, "pivot")?,
        }],
        "scale_about" => vec![Step::ScaleAbout {
            target: target(body)?,
            factors: read(body, "factors")?,
            pivot: read(body, "pivot")?,
        }],
        "scale" => vec![Step::Scale {
            target: target(body)?,
            factors: read(body, "factors")?,
            anchor: read(body, "anchor")?,
        }],
        "flip" => {
            let axis: formo_api::Axis = read(body, "axis")?;
            let center: Point = read(body, "center")?;
            transform(
                body,
                objects,
                ObjectEdit::Mirror {
                    axis,
                    at: Some(center[axis.index()]),
                },
            )?
        }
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
        "object_layer" => {
            let layer: String = read(body, "layer")?;
            let mut steps = Vec::new();
            if body["create"] == true {
                steps.push(Step::DefineLayer { name: layer.clone() });
            }
            steps.push(edit(ObjectEdit::AssignLayer { layer })?);
            steps
        }
        "layer_rename" => vec![Step::RenameLayer {
            name: read(body, "layer")?,
            new_name: read(body, "name")?,
        }],
        "edit_layer_folder" => {
            let edit = read(body, "edit")?;
            // A confirmed removal has its own job bound to this revision.
            if matches!(edit, formo_api::LayerFolderEdit::Remove { .. }) {
                return Err("请先确认要删除的图层文件夹。".into());
            }
            vec![Step::EditLayerFolder { edit }]
        }
        "layer_add" => {
            use formo_api::LayerFolderEdit;
            let name = read(body, "name")?;
            let folder = read(body, "folder")?;
            let hidden = body.get("hide_in_existing_scenes").is_some()
                && read::<bool>(body, "hide_in_existing_scenes")?;
            vec![match (hidden, folder) {
                (true, parent) => Step::EditLayerFolder {
                    edit: LayerFolderEdit::CreateLayerHiddenInScenes { name, parent },
                },
                (false, Some(parent)) => Step::EditLayerFolder {
                    edit: LayerFolderEdit::CreateLayer { name, parent },
                },
                (false, None) => Step::DefineLayer { name },
            }]
        }
        "draw_curve" => {
            let mut steps = Vec::new();
            if body.get("surface").is_some() {
                steps.push(Step::Get {
                    target: Target::Id {
                        id: read(body, "surface")?,
                    },
                });
            }
            steps.push(Step::DrawCurve {
                alias: None,
                name: None,
                points: read(body, "points")?,
                center: read(body, "center")?,
            });
            steps
        }
        "circle" | "polygon" => vec![
            formo_core::model::display::radial_profile(
                read(body, "center")?,
                read(body, "normal")?,
                read(body, "rim")?,
                read(body, "radius")?,
                read(body, "sides")?,
                op == "circle",
            )
            .map_err(super::failure)?,
        ],
        "move_guide" | "rotate_guide" => {
            let indices = guide_indices(body, "indices")?;
            let copy = read(body, "copy")?;
            let mut steps = Vec::new();
            let factors = array_factors(body, indices.len())?;
            if op == "rotate_guide" {
                let pivot = read(body, "center")?;
                let axis = RotationAxis::Direction(read(body, "axis")?);
                let degrees: f64 = read(body, "angle_deg")?;
                for (_, factor) in factors {
                    steps.extend(indices.iter().map(|&index| Step::RotateGuide {
                        index,
                        copy,
                        pivot,
                        axis,
                        degrees: degrees * factor,
                    }));
                }
            } else {
                let delta: Point = read(body, "delta")?;
                for (_, factor) in factors {
                    steps.extend(indices.iter().map(|&index| Step::TranslateGuide {
                        index,
                        copy,
                        delta: delta.map(|d| d * factor),
                    }));
                }
            }
            steps
        }
        "guide_circle" => vec![Step::AddGuideCircle {
            center: read(body, "center")?,
            normal: read(body, "normal")?,
            rim: read(body, "rim")?,
            radius: read(body, "radius")?,
        }],
        "guide_line" | "guide_point" => vec![Step::AddGuide {
            point: read(body, "point")?,
            origin: read(body, "origin")?,
            parallel_to: if op == "guide_line" {
                Some([read(body, "start")?, read(body, "end")?])
            } else {
                None
            },
            distance: read(body, "distance")?,
        }],
        "set_north" => vec![Step::SetNorth {
            degrees: read(body, "degrees")?,
        }],
        "line_type_color" => {
            let name = read(body, "layer")?;
            if body.get("rgb").is_some_and(Value::is_null) {
                vec![Step::ResetLineTypeColor { name }]
            } else {
                vec![Step::SetLineTypeColor {
                    name,
                    rgb: read(body, "rgb")?,
                }]
            }
        }
        "layer_rgb" => vec![Step::SetLayerRgb {
            name: read(body, "layer")?,
            rgb: read(body, "rgb")?,
        }],
        "layer_opacity" => vec![Step::SetLayerOpacity {
            name: read(body, "layer")?,
            alpha: read(body, "alpha")?,
            fallback_rgb: read(body, "fallback_rgb")?,
        }],
        "layer_face_opacity" => vec![Step::SetLayerFaceOpacity {
            name: read(body, "layer")?,
            opacity: read(body, "opacity")?,
        }],
        "layer_pen" => {
            // Missing is not a request to restore the sheet's default pen.
            if body.get("mm").is_none() {
                return Err("图层线宽缺少毫米值 · mm".into());
            }
            vec![Step::SetLayerPen {
                name: read(body, "layer")?,
                pen: read(body, "pen")?,
                mm: read(body, "mm")?,
            }]
        }
        "layer_color" => {
            let name = read(body, "layer")?;
            if body.get("rgba").is_some_and(Value::is_null) {
                vec![Step::ResetLayerColor { name }]
            } else {
                vec![Step::SetLayerColor {
                    name,
                    rgba: read(body, "rgba")?,
                }]
            }
        }
        "import_lin" => vec![Step::ImportLin {
            text: read(body, "text")?,
        }],
        "layer_drafting" if body["line_definition"].is_object() => {
            let definition = &body["line_definition"];
            let name: String = read(definition, "name")?;
            vec![
                Step::DefineLin {
                    name: name.clone(),
                    pieces: read(definition, "pieces")?,
                    lettering: read(definition, "lettering")?,
                },
                Step::SetLayerLin {
                    name: read(body, "layer")?,
                    lin: name,
                },
            ]
        }
        "layer_linetype"
            if body["linetype"]
                .as_str()
                .is_some_and(|key| key.starts_with("lin:")) =>
        {
            let key: String = read(body, "linetype")?;
            vec![Step::SetLayerLin {
                name: read(body, "layer")?,
                lin: key[4..].to_owned(),
            }]
        }
        "layer_linetype" => vec![Step::SetLayerLinetype {
            name: read(body, "layer")?,
            linetype: read(body, "linetype")?,
        }],
        "import_pat" => vec![Step::ImportPat {
            text: read(body, "text")?,
        }],
        "layer_hatch"
            if body["hatch"]["pattern"]
                .as_str()
                .is_some_and(|k| k.starts_with("pat:")) =>
        {
            let mut value = body["hatch"].clone();
            let key: String = read(&value, "pattern")?;
            value["pattern"] = Value::from("pat");
            vec![Step::SetLayerPat {
                name: read(body, "layer")?,
                pat: key[4..].to_owned(),
                hatch: serde_json::from_value(value).map_err(|e| e.to_string())?,
            }]
        }
        "set_project_brick" => vec![Step::SetProjectBrick {
            layer: read(body, "layer")?,
            size: read(body, "size")?,
        }],
        "layer_hatch" => vec![Step::SetLayerHatch {
            name: read(body, "layer")?,
            hatch: read(body, "hatch")?,
        }],
        "layer_active" => vec![Step::ActivateLayer {
            name: read(body, "layer")?,
        }],
        "layer_print" => vec![Step::SetLayerPrint {
            layers: read(body, "layers")?,
            printable: read(body, "printable")?,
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
        "reverse_faces" => {
            let sets: std::collections::BTreeMap<String, Vec<usize>> = read(body, "faces")?;
            sets.into_iter()
                .map(|(id, faces)| Step::EditTopology {
                    target: Target::Id { id },
                    expected: None,
                    scope: None,
                    edit: TopologyEdit::ReverseFaces { faces },
                })
                .collect()
        }
        "style_edges" => {
            let sets: std::collections::BTreeMap<String, Vec<usize>> = read(body, "edges")?;
            let style = read(body, "style")?;
            sets.into_iter()
                .map(|(id, edges)| Step::EditTopology {
                    target: Target::Id { id },
                    expected: None,
                    scope: None,
                    edit: if matches!(style, formo_api::EdgeStyle::Hide) {
                        TopologyEdit::SetHidden {
                            hidden: true,
                            elements: edges
                                .into_iter()
                                .map(|index| formo_api::Element {
                                    kind: formo_api::ElementKind::Edge,
                                    index,
                                })
                                .collect(),
                        }
                    } else {
                        TopologyEdit::StyleEdges { edges, style }
                    },
                })
                .collect()
        }
        "paint_elements" => {
            let changes: std::collections::BTreeMap<String, formo_api::MeshAttributes> =
                read(body, "changes")?;
            changes
                .into_iter()
                .map(|(id, attributes)| Step::EditTopology {
                    target: Target::Id { id },
                    scope: None,
                    expected: None,
                    edit: TopologyEdit::SetAttributes { attributes },
                })
                .collect()
        }
        "clear_material" => vec![edit(ObjectEdit::ClearPaint)?],
        "apply_material" => vec![edit(ObjectEdit::Paint {
            material: read(body, "material")?,
        })?],
        "make_group" if body.get("elements").is_some() || body.get("parts").is_some() => {
            let parts: std::collections::BTreeMap<String, Vec<formo_api::Element>> =
                if body.get("parts").is_some() {
                    read(body, "parts")?
                } else {
                    [(read(body, "id")?, read(body, "elements")?)].into()
                };
            let selections = parts
                .iter()
                .map(|(id, elements)| formo_api::ElementSelection {
                    id: id.clone(),
                    expected: None,
                    elements: elements.clone(),
                })
                .collect();
            let mut steps = vec![Step::GroupElements {
                whole: if body.get("whole").is_some() {
                    read(body, "whole")?
                } else {
                    Vec::new()
                },
                name: read(body, "name")?,
                selections,
            }];
            steps.extend(parts.into_iter().map(|(id, elements)| Step::EditTopology {
                target: Target::Id { id },
                expected: None,
                scope: None,
                edit: TopologyEdit::EraseElements {
                    elements,
                    keep_shared: true,
                },
            }));
            steps
        }
        "group_reparent" => vec![Step::ReparentObjects {
            path: read(body, "path")?,
            ids: read(body, "ids")?,
            destination: read(body, "destination")?,
        }],
        "make_group" => vec![Step::GroupObjects {
            ids: read(body, "ids")?,
            name: read(body, "name")?,
        }],
        "explode" => {
            let ids: Vec<String> = read(body, "ids")?;
            let mut seen = std::collections::HashSet::new();
            if !(1..=formo_api::MAX_GROUP_MEMBERS).contains(&ids.len())
                || ids.iter().any(|id| id.is_empty() || !seen.insert(id))
            {
                return Err("请重新选择要炸开的组。".into());
            }
            ids.into_iter().map(|id| Step::Ungroup { id }).collect()
        }
        "component_make" if body.get("parts").is_some() => {
            let parts: std::collections::BTreeMap<String, Vec<formo_api::Element>> =
                read(body, "parts")?;
            vec![Step::ComponentElements {
                name: read(body, "name")?,
                selections: parts
                    .into_iter()
                    .map(|(id, elements)| formo_api::ElementSelection {
                        id,
                        expected: None,
                        elements,
                    })
                    .collect(),
            }]
        }
        "component_make" if body.get("elements").is_some() => {
            let original = target(body)?;
            let elements: Vec<formo_api::Element> = read(body, "elements")?;
            let alias = "component".to_owned();
            let created = Target::Ref {
                alias: alias.clone(),
            };
            vec![
                Step::CopyElements {
                    target: original.clone(),
                    expected: None,
                    elements: elements.clone(),
                    alias: Some(alias),
                },
                Step::Rename {
                    target: created.clone(),
                    name: read(body, "name")?,
                },
                Step::MakeComponent { target: created },
                Step::EditTopology {
                    target: original,
                    expected: None,
                    scope: None,
                    edit: TopologyEdit::EraseElements {
                        elements,
                        keep_shared: true,
                    },
                },
            ]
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
    if body.get("guide_indices").is_some() && !matches!(op, "move" | "rotate" | "flip") {
        let indices = guide_indices(body, "guide_indices")?;
        let edit = match op {
            "move_element" | "move_parts" | "move_opening_edge" | "move_partition_edge" => {
                ObjectEdit::Translate {
                    delta: read(body, "delta")?,
                }
            }
            _ => return Err("辅助对象仅支持移动和旋转。".into()),
        };
        append_guides(&mut request.steps, &indices, &edit, false)?;
    }
    if body.get("label_indices").is_some() || body.get("dimension_indices").is_some() {
        if body["copy"] == true
            || body.get("array").is_some()
            || !matches!(
                op,
                "move"
                    | "move_parts"
                    | "move_element"
                    | "move_partition_edge"
                    | "move_opening_edge"
                    | "move_guide"
                    | "label_move_many"
                    | "dimension_move"
            )
        {
            return Err("请用移动工具一起移动尺寸、引线文字和选中的对象。".into());
        }
        if body.get("dimension_indices").is_some() {
            let dimension = Step::EditDimension {
                edit: formo_api::DimensionEdit::Move {
                    indices: read(body, "dimension_indices")?,
                    delta: read(body, "delta")?,
                },
            };
            if op == "label_move_many" {
                request.steps.insert(0, dimension);
            } else {
                request.steps.push(dimension);
            }
        }
        if body.get("label_indices").is_some() {
            request.steps.push(Step::EditLeader {
                edit: formo_api::LeaderEdit::MoveMany {
                    indices: read(body, "label_indices")?,
                    delta: read(body, "delta")?,
                },
            });
        }
    }
    if request.steps.len() > formo_api::MAX_STEPS {
        return Err("单次操作最多 256 步。".into());
    }
    Ok(request)
}

// Quantities such as 3/8 and 1 3/8 are single measurements, not expressions.
// Split off the sign once so -1 1/2 means -(1 + 1/2).
fn quantity(text: &str) -> Option<f64> {
    if !text.contains('/') {
        return text.parse().ok();
    }
    let (whole, numerator) = match text.split_once([' ', '-']) {
        Some((n, f)) => (f64::from(n.parse::<u32>().ok()?), f.trim_start()),
        None => (0., text),
    };
    let (n, d) = numerator.split_once('/')?;
    if [n, d]
        .iter()
        .any(|s| !s.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    let denominator = d.parse::<u32>().ok()?;
    if denominator == 0 {
        return None;
    }
    Some(whole + f64::from(n.parse::<u32>().ok()?) / f64::from(denominator))
}

fn length_metres(text: &str, bare: f64) -> Option<f64> {
    use formo_api::Unit;
    let sign = if text.starts_with('-') { -1. } else { 1. };
    let text = text.strip_prefix(['-', '+']).unwrap_or(text);
    if text.starts_with(['-', '+']) {
        return None;
    }
    let marked = text.split_once('\'').or_else(|| text.split_once("ft"));
    let imperial = bare == Unit::In.metres() || bare == Unit::Ft.metres();
    let shorthand = imperial
        .then(|| text.split_once('-'))
        .flatten()
        .filter(|(ft, inch)| {
            ft.bytes().all(|b| b.is_ascii_digit())
                && inch.starts_with(|c: char| c.is_ascii_digit())
                && !inch.contains(['"', '\''])
                && !inch.contains("in")
                && (!inch.contains('/') || inch.contains([' ', '-']))
        });
    if let Some((feet, inches)) = marked.or(shorthand) {
        let feet = quantity(feet.trim_end())?;
        if inches.trim().is_empty() && marked.is_some() {
            return Some(sign * feet * Unit::Ft.metres());
        }
        let inches = inches
            .trim()
            .strip_prefix('-')
            .unwrap_or(inches.trim())
            .trim();
        let inches = inches
            .strip_suffix('"')
            .or_else(|| inches.strip_suffix("in"))
            .unwrap_or(inches)
            .trim_end();
        if inches.starts_with(['+', '-']) {
            return None;
        }
        return Some(sign * (feet * Unit::Ft.metres() + quantity(inches)? * Unit::In.metres()));
    }
    if let Some((m, extra)) = text.split_once('m')
        && !extra.trim().is_empty()
        && extra.trim_start().starts_with(|c: char| c.is_ascii_digit())
    {
        // m2 and m3 are area and volume suffixes. Require a space
        // before a single ambiguous trailing centimetre digit.
        if matches!(extra, "2" | "3") {
            return None;
        }
        let (n, factor) = extra
            .strip_suffix("mm")
            .map(|v| (v, Unit::Mm))
            .unwrap_or((extra.strip_suffix("cm").unwrap_or(extra), Unit::Cm));
        return Some(sign * (quantity(m.trim_end())? + quantity(n.trim())? * factor.metres()));
    }
    let (number, factor) = [
        ("mm", Unit::Mm),
        ("cm", Unit::Cm),
        ("m", Unit::M),
        ("ft", Unit::Ft),
        ("in", Unit::In),
        ("'", Unit::Ft),
        ("\"", Unit::In),
    ]
    .into_iter()
    .find_map(|(suffix, unit)| text.strip_suffix(suffix).map(|n| (n, unit.metres())))
    .unwrap_or((text, bare));
    Some(sign * quantity(number.trim_end())? * factor)
}

pub(crate) fn measurement(kind: &str, text: &str, bare: f64, decimal_comma: bool) -> Option<f64> {
    super::calculation::parse(kind, text, bare, decimal_comma)
        .ok()
        .map(|v| v.number)
}

pub(super) fn literal(kind: &str, field: &str, bare: f64) -> Option<f64> {
    let (number, factor) = match kind {
        "length" => return length_metres(field, bare).filter(|v| v.is_finite()),
        "angle" | "angle_degrees" => {
            // The rectangle dials work in degrees. A trip through radians
            // can turn an exact half turn into an apparent off-plane width.
            let degrees = kind == "angle_degrees";
            if let Some(n) = field.strip_suffix("grad") {
                if degrees {
                    let grads = n.trim().parse::<f64>().ok()?;
                    let angle = grads * 0.9;
                    // A rounded quarter turn cannot stand in for a near miss.
                    return (angle.is_finite() && (angle % 90. != 0. || grads % 100. == 0.))
                        .then_some(angle);
                }
                (n, std::f64::consts::PI / 200.)
            } else if let Some(n) = field.strip_suffix("rad") {
                (n, if degrees { 1_f64.to_degrees() } else { 1. })
            } else if let Some(n) = field
                .strip_suffix("deg")
                .or_else(|| field.strip_suffix('°'))
            {
                (n, if degrees { 1. } else { std::f64::consts::PI / 180. })
            } else {
                (field, bare)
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
    fn layer_new_hidden_is_explicit_and_keeps_the_destination() {
        use formo_api::{LayerFolderEdit, Step};
        use serde_json::json;
        let mut body = json!({"op":"layer_add","name":"New"});
        let steps = |b: &serde_json::Value| super::command(b, &[]).unwrap().steps;
        assert!(matches!(steps(&body).as_slice(), [Step::DefineLayer { .. }]));
        body["hide_in_existing_scenes"] = json!(true);
        assert!(matches!(steps(&body).as_slice(), [Step::EditLayerFolder {
            edit: LayerFolderEdit::CreateLayerHiddenInScenes { name, parent: None }
        }] if name == "New"));
        body["folder"] = json!("Roof");
        assert!(matches!(steps(&body).as_slice(), [Step::EditLayerFolder {
            edit: LayerFolderEdit::CreateLayerHiddenInScenes { parent: Some(p), .. }
        }] if p == "Roof"));
        body["hide_in_existing_scenes"] = json!(false);
        assert!(matches!(steps(&body).as_slice(), [Step::EditLayerFolder {
            edit: LayerFolderEdit::CreateLayer { parent, .. }
        }] if parent == "Roof"));
        for bad in [json!("true"), json!(1), json!(null)] {
            body["hide_in_existing_scenes"] = bad;
            assert!(super::command(&body, &[]).is_err());
        }
    }

    #[test]
    fn array_extensions_skip_existing_positions_and_reject_replacement() {
        let steps = |from: i64, to: i64, cost| {
            super::array_factors(
                &serde_json::json!({"array_from":from,"array":to,"copy":true}),
                cost,
            )
        };
        assert_eq!(steps(3, 5, 2).unwrap(), [(3, 4.), (4, 5.)]);
        assert_eq!(steps(-2, -4, 2).unwrap(), [(1, 0.25), (3, 0.75)]);
        for (from, to) in [
            (3, 2),
            (2, -4),
            (-3, -4),
            (-2, 2),
            (0, 4),
            (2, 130),
            (i64::MIN, -3),
        ] {
            assert!(steps(from, to, 1).is_err());
        }
        assert!(steps(2, 129, 3).is_err());
        assert!(steps(127, 129, 3).is_ok());
    }

    #[test]
    fn calculation_units_precedence_and_compatibility() {
        for (field, m) in [
            ("=1.25*2+2.45/2", 3.725),
            ("=(3-0.15*2)/4", 0.675),
            ("=2+3*4", 14.),
            ("=1,25*2", 2.5),
            ("=--2", 2.),
            ("=-(2+1)", -3.),
            ("=1.20m+35cm", 1.55),
            ("=2*45cm", 0.9),
            ("=45cm*2", 0.9),
            ("=90cm/2", 0.45),
            ("=1+20cm", 1.2),
            ("=2m/50cm", 4.),
            ("=1m 20+1", 2.2),
            ("=3/4\"+1\"", 1.75 * 0.0254),
            ("=5'3\"+1\"", 64. * 0.0254),
            ("=1 1/2\"*2", 3. * 0.0254),
            ("5'3", 63. * 0.0254),
            ("5ft 3", 63. * 0.0254),
            ("5ft 3in", 63. * 0.0254),
            ("-3′ 6″", -42. * 0.0254),
            ("1m20cm", 1.2),
            ("1m 20", 1.2),
        ] {
            let got = measurement("length", field);
            assert!(
                got.is_some_and(|v| (v - m).abs() < 1e-10),
                "{field} {got:?}"
            );
        }
        for field in [
            "=",
            "=2+",
            "=*2",
            "=(1+2",
            "=1+2)",
            "=(2)3",
            "=1/(2-2)",
            "=2m*3m",
            "=2/3m*3m",
            "=2/(3m)",
            "=5 m2",
            "=2+3abc",
            "=2**3",
            "=1e3",
            "=999999999*999999999",
            "=2mm/0mm",
            "=3+4deg",
            "5-3",
            "5ft-",
            "1m-3cm",
            "2ft +3in",
            "=1=2",
        ] {
            assert_eq!(measurement("length", field), None, "{field}");
        }
        for (field, m) in [
            ("=1000+500", 1.5),
            ("=2*45cm", 0.9),
            ("=2+30cm", 0.302),
            ("=2m/50cm", 0.004),
        ] {
            assert!((super::measurement("length", field, 0.001, false).unwrap() - m).abs() < 1e-10);
        }
        for field in ["5-3 1/2", "5'3 1/2", "5ft 3 1/2in"] {
            assert!(
                (super::measurement("length", field, 0.0254, false).unwrap() - 63.5 * 0.0254).abs()
                    < 1e-10
            );
        }
        assert_eq!(measurement("angle", "=90-30"), measurement("angle", "60"));
        assert_eq!(
            measurement("angle", "=180deg/2"),
            measurement("angle", "90")
        );
        assert_eq!(measurement("angle", "=1m+90"), None);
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
        for (s, n) in [
            ("1 3/8\"", 1.375),
            ("1-9/16in", 1.5625),
            ("-1 1/2\"", -1.5),
            ("3/4\"", 0.75),
            ("1'2 1/2\"", 14.5),
            ("-1' 2 1/2\"", -14.5),
            ("1'-6\"", 18.),
        ] {
            assert!((measurement("length", s).unwrap() - n * 0.0254).abs() < 1e-12);
        }
        for bad in [
            "1/0", "1 2/0\"", "1/-2", "1/2/3", "--1", "3+1/2", "1' +2\"", "1'--2\"", "2ft 3cm",
            "3''", "nan/2",
        ] {
            assert_eq!(measurement("length", bad), None, "{bad}");
        }
        assert_eq!(measurement("angle", "1/2"), None);
        for s in ["90", "90°", "90 DEG", "1.5707963267948966rad"] {
            assert_eq!(measurement("angle", s), Some(std::f64::consts::FRAC_PI_2));
        }
        for invalid in [
            "", "-", "nan", "2b", "1,000", "1e999", "5ft 3in 4", "9°", "3+2",
        ] {
            assert_eq!(measurement("length", invalid), None);
        }
    }
}
