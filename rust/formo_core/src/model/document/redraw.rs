// SPDX-License-Identifier: GPL-3.0-or-later
//! Revise the last interactive drawing against its original surroundings.
//! Reuse the complete original selection and command. No recipe can request
//! an ID or rewind the document, and no intermediate state is published.
mod motion;

use super::{fail, Document, Result};
use crate::model::{dispatch_with, Access, GestureMode, RequestControl};
use formo_api::{
    Action, Changes, EventEntry, EventOrigin, EventSource, Failure, Reply, Request, Step, Unit,
};

#[derive(Clone, Debug)]
pub enum ProfileValue {
    /// Replacement terrain grid spacing in metres. Zero restores automatic spacing.
    ContourCell(f64),
    /// Longest exposed survey edge in plan, in metres. Zero removes the limit.
    SurveyRim(f64),
    /// Total travel in metres from the original pick, along its original direction.
    Move {
        id: String,
        distance: f64,
    },
    /// Replacement world displacement for the exact original free-move selection.
    MoveVector {
        ids: Vec<String>,
        delta: [f64; 3],
    },
    /// Total degrees relative to the side of the initial turn.
    Turn {
        id: String,
        angle: f64,
    },
    MoveSelection {
        ids: Vec<String>,
        distance: f64,
    },
    TurnSelection {
        ids: Vec<String>,
        angle: f64,
    },
    ScaleReference { material: String, factors: [f64; 2] },
    ScaleReferences { materials: Vec<String>, factors: [f64; 3] },
    /// Replacement factors in the original scale command's local frame.
    Scale {
        id: String,
        factors: [f64; 3],
    },
    /// Signed total travel from the originally picked face in metres.
    Pull(f64),
    /// Ordered faces observed on the original, unsplit sheet.
    Division {
        faces: Vec<usize>,
        ends: [([f64; 3], formo_api::SnapFeature); 2],
    },
    Line {
        origin: [f64; 3],
        start: [f64; 3],
        end: [f64; 3],
        eye: [f64; 3],
    },
    Rectangle {
        origin: [f64; 3],
        size: [f64; 2],
    },
    Inset(Box<formo_api::TopologyEdit>),
    Radius(f64),
    Sides(u32),
    /// Resampled in the same workbench gesture that supplied the original stroke.
    OpenCurve(Vec<[f64; 3]>),
}

// The original geometry and guide picks are already part of the drawing.
pub(super) struct RotationPick {
    dimensions: Box<[usize]>,
    labels: Box<[usize]>,
    // Redraw publishes the change from the preceding angle. The undo
    // receipt instead holds the change from the original geometry.
    correction: std::sync::Weak<Changes>,
}

#[derive(Clone)]
pub(super) enum Drawing {
    ScaleReferences { materials: Vec<String>, anchor: [f64; 3], factors: [f64; 3] },
    Terrain(std::sync::Arc<formo_api::TerrainEdit>),
    Scale {
        id: String,
        anchor: [f64; 3],
        exact: bool,
    },
    Extrude {
        path: Vec<String>,
    },
    Fillet {
        handle: formo_api::MeshHandle,
        edges: [usize; 2],
        distance: f64,
    },
    PullFace {
        handle: formo_api::MeshHandle,
        face: usize,
        keep_base: bool,
    },
    Segment {
        start: [f64; 3],
    },
    Path {
        handle: formo_api::MeshHandle,
    },
    Motion(std::sync::Arc<motion::Selection>),
    BoundEdit {
        handle: formo_api::MeshHandle,
        original: Box<formo_api::TopologyEdit>,
        family: Option<usize>,
    },
    JoinedLoop {
        path: Vec<String>,
        origin: [f64; 3],
        points: std::sync::Arc<[[f64; 3]]>,
        eye: Option<[f64; 3]>,
    },
    Rectangle {
        plane: Option<formo_api::WorkPlane>,
    },
    Inset {
        handle: formo_api::MeshHandle,
        face: usize,
    },
    Radial {
        origin: [f64; 3],
        radius: f64,
        sides: u32,
        smooth: bool,
        plane: Option<formo_api::WorkPlane>,
    },
    Curve {
        first: [f64; 3],
        last: [f64; 3],
    },
}

// Capture definition edits only through the desktop's validated family
// entry. A regular recipe cannot grant itself interactive correction.
pub(super) fn family_profile(request: &Request) -> Option<Box<Drawing>> {
    if request.action != Action::Apply || request.unit != Unit::M || request.operation_id.is_some()
    {
        return None;
    }
    let [Step::EditTopology {
        scope: Some(formo_api::ComponentScope::Definition { expected }),
        expected: Some(handle),
        edit,
        ..
    }] = request.steps.as_slice()
    else {
        return None;
    };
    if !revisable_edit(edit) {
        return None;
    }
    Some(Box::new(Drawing::BoundEdit {
        handle: handle.clone(),
        original: Box::new(edit.clone()),
        family: Some(*expected),
    }))
}

pub(super) fn original(request: &Request) -> Option<Box<Drawing>> {
    if request.action != Action::Apply || request.unit != Unit::M || request.operation_id.is_some()
    {
        return None;
    }
    // A loop attached to an existing mesh is drawn as a separate path
    // and welded in the same transaction. Keep the pre-weld input so a
    // retype can close it again without guessing from the resulting faces.
    if let [Step::Get { target }, Step::Linework {
        alias: Some(alias),
        name: None,
        origin,
        points,
        edges: None,
    }, Step::EditTopology {
        target: formo_api::Target::Ref { alias: edited },
        scope: None,
        expected: None,
        edit: formo_api::TopologyEdit::ClosePath { eye },
    }, tail @ ..] = request.steps.as_slice()
    {
        if alias != edited
            || !(3..=crate::model::linework::MAX_ITEMS).contains(&points.len())
            || points[0] != [0.; 3]
        {
            return None;
        }
        let path = match (target, tail) {
            (formo_api::Target::Id { id }, []) => vec![id.clone()],
            (formo_api::Target::Member { root_id, path }, [Step::PlaceMember { path: scope }]) => {
                let full: Vec<_> = std::iter::once(root_id.clone())
                    .chain(path.iter().cloned())
                    .collect();
                if path.is_empty() || &full[..full.len() - 1] != scope {
                    return None;
                }
                full
            }
            _ => return None,
        };
        return Some(Box::new(Drawing::JoinedLoop {
            path,
            origin: *origin,
            points: points.as_slice().into(),
            eye: *eye,
        }));
    }
    if let Some(selection) = motion::Selection::capture(&request.steps) {
        return Some(Box::new(Drawing::Motion(std::sync::Arc::new(selection))));
    }
    let step = match request.steps.as_slice() {
        [step] | [step, Step::PlaceMember { .. }] => step,
        [Step::Get { .. }, step @ Step::DrawCurve { .. }]
        | [Step::Get { .. }, step @ Step::Linework { .. }]
        | [Step::Get { .. }, step @ (Step::Linework { .. } | Step::DrawCurve { .. }), Step::PlaceMember { .. }] => {
            step
        }
        _ => return None,
    };
    let drawing = match *step {
        Step::Terrain { ref edit }
            if request.steps.len() == 1
                && matches!(
                    edit,
                    formo_api::TerrainEdit::Contours { .. }
                        | formo_api::TerrainEdit::Points { .. }
                        | formo_api::TerrainEdit::PointsWithRim { .. }
                ) => Drawing::Terrain(std::sync::Arc::new(edit.clone())),
        Step::ScaleReferenceImage { ref material, anchor, factors } if request.steps.len() == 1 =>
            Drawing::ScaleReferences { materials: vec![material.clone()],
                anchor: [anchor[0], anchor[1], 0.], factors: [factors[0], factors[1], 1.] },
        Step::ScaleReferenceImages { ref materials, anchor, factors } if request.steps.len() == 1 =>
            Drawing::ScaleReferences { materials: materials.clone(), anchor, factors },
        Step::Scale {
            target: formo_api::Target::Id { ref id },
            anchor,
            ..
        }
        | Step::ScaleExact {
            target: formo_api::Target::Id { ref id },
            anchor: Some(anchor),
            pivot: None,
            ..
        } if request.steps.len() == 1 => Drawing::Scale {
            id: id.clone(),
            anchor,
            exact: matches!(step, Step::ScaleExact { .. }),
        },
        Step::EditTopology {
            scope: None,
            expected: Some(ref handle),
            ref edit,
            ..
        } if request.steps.len() == 1 && revisable_edit(edit) => Drawing::BoundEdit {
            handle: handle.clone(),
            original: Box::new(edit.clone()),
            family: None,
        },
        Step::Extrude { ref target, .. } if request.steps.len() == 1 => Drawing::Extrude {
            path: match target {
                formo_api::Target::Id { id } => vec![id.clone()],
                formo_api::Target::Member { root_id, path } => std::iter::once(root_id.clone())
                    .chain(path.iter().cloned())
                    .collect(),
                formo_api::Target::Ref { .. } => return None,
            },
        },
        Step::EditTopology {
            scope: None,
            expected: Some(ref handle),
            edit:
                formo_api::TopologyEdit::RoundCorner {
                    edges, distance, ..
                },
            ..
        } if request.steps.len() == 1 => Drawing::Fillet {
            handle: handle.clone(),
            edges,
            distance,
        },
        Step::EditTopology {
            scope: None,
            expected: Some(ref handle),
            edit:
                formo_api::TopologyEdit::PullFace {
                    face, keep_base, ..
                },
            ..
        } if request.steps.len() == 1 => Drawing::PullFace {
            handle: handle.clone(),
            face,
            keep_base,
        },
        Step::Linework {
            origin,
            ref points,
            edges: None,
            name: None,
            ..
        } if points.len() == 2 && points[0] == [0.; 3] => Drawing::Segment { start: origin },
        Step::EditTopology {
            scope: None,
            expected: Some(ref handle),
            edit:
                formo_api::TopologyEdit::ExtendPath { .. } | formo_api::TopologyEdit::ClosePath { .. },
            ..
        } => Drawing::Path {
            handle: handle.clone(),
        },
        Step::Rectangle {
            name: None, plane, ..
        } => Drawing::Rectangle { plane },
        Step::EditTopology {
            scope: None,
            expected: Some(ref handle),
            ref edit,
            ..
        } => Drawing::Inset {
            handle: handle.clone(),
            face: inset_face(edit)?,
        },
        Step::RadialProfile {
            name: None,
            alias: None,
            origin,
            radius,
            sides,
            smooth,
            plane,
        } => Drawing::Radial {
            origin,
            radius,
            sides,
            smooth,
            plane,
        },
        Step::DrawCurve {
            name: None,
            alias: None,
            center: None,
            ref points,
        } if points.len() >= 3 && points.first() != points.last() => Drawing::Curve {
            first: *points.first()?,
            last: *points.last()?,
        },
        _ => return None,
    };
    Some(Box::new(drawing))
}

fn offset(origin: [f64; 3], point: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| point[i] - origin[i])
}

fn segment_offset(origin: [f64; 3], end: [f64; 3]) -> Result<[f64; 3]> {
    let delta = offset(origin, end);
    if !(0..3).all(|i| crate::model::display::placement_fits(origin[i], delta[i])) {
        return fail(
            "precision",
            "The endpoint cannot be stored at the requested precision.",
        );
    }
    Ok(delta)
}

fn passes_origin(tail: [f64; 3], point: [f64; 3]) -> bool {
    let dot = |a: [f64; 3], b: [f64; 3]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
    let factor = dot(tail, point) / dot(tail, tail);
    factor < 0. && (0..3).all(|i| (point[i] - tail[i] * factor).abs() < 1e-10)
}

fn inset_face(edit: &formo_api::TopologyEdit) -> Option<usize> {
    use formo_api::TopologyEdit::*;
    match edit {
        InsetRectangle {
            face,
            join_boundary: true,
            ..
        } => Some(*face),
        InsetLoop {
            face,
            points,
            join_crossings: true,
        } if points.len() == 4 => Some(*face),
        _ => None,
    }
}

fn conflict() -> Failure {
    Failure::new(
        "conflict",
        "The last drawing is no longer current in this context.",
    )
}

pub(in crate::model) fn created(changes: &Changes) -> Option<(&str, &[String])> {
    if !changes.removed.is_empty() {
        return None;
    }
    match (
        &changes.members,
        changes.created.as_slice(),
        changes.updated.as_slice(),
    ) {
        (None, [id], []) => Some((id, &[])),
        (Some(m), [], [root])
            if m.path.first() == Some(root) && m.removed.is_empty() && m.updated.is_empty() =>
        {
            match m.created.as_slice() {
                [id] => Some((id, &m.path)),
                _ => None,
            }
        }
        _ => None,
    }
}

fn modified(changes: &Changes) -> Option<(&str, &[String])> {
    let ([id], path) = modified_set(changes)? else {
        return None;
    };
    Some((id, path))
}

fn modified_set(changes: &Changes) -> Option<(&[String], &[String])> {
    if !changes.created.is_empty() || changes.updated.is_empty() {
        return None;
    }
    if let Some(m) = &changes.members {
        let [root] = changes.updated.as_slice() else {
            return None;
        };
        if m.path.first() != Some(root) || !m.created.is_empty() || !changes.removed.is_empty() {
            return None;
        }
        Some((&m.updated, &m.path))
    } else {
        Some((&changes.updated, &[]))
    }
}

pub(super) fn absorbed(changes: &Changes) -> bool {
    !changes.removed.is_empty()
        || changes
            .members
            .as_ref()
            .is_some_and(|m| !m.removed.is_empty())
}

pub(super) fn motion_mode(previous: &std::sync::Arc<Changes>) -> GestureMode<'_> {
    if absorbed(previous) {
        GestureMode::RedrawWeld(previous)
    } else {
        GestureMode::RedrawMotion(previous)
    }
}

// Only the original leaf can own the result. An open group with no weld
// reports just its root, so also check the edited path before publication.
fn welded_motion(drawing: &Drawing, changes: &Changes) -> bool {
    let Drawing::BoundEdit {
        handle,
        family: None,
        original,
    } = drawing
    else {
        return false;
    };
    let Some((id, parent)) = modified(changes) else {
        return false;
    };
    division_start(original).is_none()
        && absorbed(changes)
        && handle
            .path
            .split_last()
            .is_some_and(|(leaf, path)| leaf == id && path == parent)
}

fn same_ids(left: &[String], right: &[String]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    if left == right {
        return true;
    }
    fn sorted(ids: &[String]) -> Vec<&String> {
        let mut ids: Vec<_> = ids.iter().collect();
        ids.sort_unstable();
        ids
    }
    sorted(left) == sorted(right)
}

// History uses the new stroke from its original starting point. Observers
// see the difference from the last accepted value, including restored IDs.
pub(in crate::model) fn weld_event(
    changes: &Changes,
    prior: &std::sync::Arc<Changes>,
) -> Result<Changes> {
    // A separated group edit reports only its root. If a weld remains,
    // the member list can reorder as the touching pairs change.
    let (original, parent) = modified_set(prior).ok_or_else(conflict)?;
    let (updated, path) = modified_set(changes).ok_or_else(conflict)?;
    if changes.updated != prior.updated
        || changes.guides_changed != prior.guides_changed
        || changes.definitions != prior.definitions
        || changes.members.is_some() && (parent != path || !same_ids(original, updated))
    {
        return Err(conflict());
    }
    let transition = super::array::transition(std::slice::from_ref(prior), changes)?;
    if absorbed(&transition) {
        return fail("contact", "The correction would merge another object.");
    }
    Ok(transition)
}

// Observers see the same object updated. Undo/redo instead cover the
// complete drawing since the first click, using the creation receipt.
pub(in crate::model) fn update_event(changes: &Changes, prior: &Changes) -> Result<Changes> {
    if let Some(owner) = modified(prior) {
        if modified(changes) != Some(owner)
            || changes.removed != prior.removed
            || changes.members.as_ref().map(|m| &m.removed)
                != prior.members.as_ref().map(|m| &m.removed)
        {
            return Err(conflict());
        }
        // Observers saw the prior result, whereas undo starts at the base.
        // A reverse extrusion followed by a positive one restores the original
        // frame, so the new base-to-result patch alone misses that change.
        let mut transition = changes.clone();
        // Undo restores all pre-stroke owners. An observer revising the
        // same bridge already saw the absorbed owners leave the model.
        transition.removed.clear();
        if let Some(m) = &mut transition.members {
            m.removed.clear();
        }
        for &topic in &prior.topics {
            if !transition.topics.contains(&topic) {
                transition.topics.push(topic);
            }
        }
        return Ok(transition);
    }
    if created(changes).is_none() || created(changes) != created(prior) {
        return Err(conflict());
    }
    let mut update = changes.clone();
    if let Some(m) = &mut update.members {
        m.updated = std::mem::take(&mut m.created);
    } else {
        update.updated = std::mem::take(&mut update.created);
    }
    Ok(update)
}

fn revisable_edit(edit: &formo_api::TopologyEdit) -> bool {
    use formo_api::TopologyEdit::*;
    matches!(
        edit,
        MoveElement { .. }
            | MoveConnected { .. }
            | MoveElements { .. }
            | MoveWithFolds { .. }
            | MovePartitionEdge { .. }
            | MoveOpeningEdge { .. }
            | RotateElements { .. } | RotateWithFolds { .. }
    ) || division_start(edit).is_some()
}

// Keep the command's original vector in its own coordinate frame. A
// second correction must never normalize the last, possibly reversed, one.
fn revised_delta(delta: [f64; 3], distance: f64) -> Result<[f64; 3]> {
    let length = delta[0].hypot(delta[1]).hypot(delta[2]);
    if !distance.is_finite() || distance.abs() < 0.0001 || !length.is_finite() || length == 0. {
        return Err(conflict());
    }
    Ok(delta.map(|v| v / length * distance))
}

fn validate_motion_vector(delta: [f64; 3]) -> Result<f64> {
    let length = delta[0].hypot(delta[1]).hypot(delta[2]);
    if !length.is_finite() || length < 0.0001 {
        return Err(conflict());
    }
    Ok(length)
}

fn motion_orientation(
    doc: &Document,
    handle: &formo_api::MeshHandle,
    budget: &mut usize,
) -> Result<crate::model::geometry::Orientation> {
    let (root, children) = handle.path.split_first().ok_or_else(conflict)?;
    let row = &doc.objects[*doc.index.get(root).ok_or_else(conflict)?];
    Ok(crate::model::hierarchy::resolve(
        row,
        &row.object,
        children,
        budget,
        |_| Ok(()),
        crate::model::hierarchy::child,
    )?
    .world
    .orientation)
}

fn revised_turn(original: f64, degrees: f64) -> Result<f64> {
    if !degrees.is_finite() || degrees == 0. {
        return Err(conflict());
    }
    Ok(original.signum() * degrees)
}

fn division_start(edit: &formo_api::TopologyEdit) -> Option<(usize, formo_api::BoundaryPoint)> {
    use formo_api::TopologyEdit::*;
    match edit {
        CutFace {
            face,
            ends,
            join_crossings: true,
        } => Some((*face, ends[0])),
        CutAcross {
            faces,
            ends,
            join_crossings: true,
        } if faces.len() <= 64 => Some((*faces.first()?, ends[0])),
        _ => None,
    }
}

impl Document {
    /// Resolve the same observed occurrence for an initial stroke or for
    /// a correction against its privately restored pre-stroke geometry.
    pub fn resolve_division(
        &mut self,
        base: &str,
        target: formo_api::Target,
        faces: &[usize],
        ends: [([f64; 3], formo_api::SnapFeature); 2],
    ) -> Result<(formo_api::MeshHandle, formo_api::TopologyEdit)> {
        use formo_api::{BoundaryPair, BoundaryPoint};
        let mut read = |steps| {
            let mut query = Request::new(Action::Query);
            query.base = Some(base.to_owned());
            query.steps = steps;
            let reply = self.execute(Access::READ, query);
            match reply.error {
                Some(error) => Err(error),
                None => Ok(reply.results),
            }
        };
        let hits = read(BoundaryPoint::snap_steps(
            target,
            ends.map(|(p, kind)| (p, Some(kind))),
        ))?;
        let pair = BoundaryPair::from_snaps(&hits)?;
        let uses = read(vec![pair.adjacency()?])?;
        let (_, edit) = pair.stroke(&uses, faces, true)?;
        Ok((pair.handle().clone(), edit))
    }

    /// A welded local edit can restore the original neighbours.
    pub fn can_revise_motion(&self) -> bool {
        let Some(prior) = self.undo.back() else {
            return false;
        };
        let changes = &prior.receipt.forward;
        if prior.receipt.applied != self.ctx.revision()
            || !self.redo.is_empty()
            || !changes.created.is_empty()
            || changes
                .members
                .as_ref()
                .is_some_and(|m| !m.created.is_empty())
        {
            return false;
        }
        if absorbed(changes) {
            return prior
                .drawing
                .as_deref()
                .is_some_and(|d| match d {
                    Drawing::Motion(selection) => selection.owns_weld(changes),
                    _ => welded_motion(d, changes),
                });
        }
        match prior.drawing.as_deref() {
            Some(Drawing::Motion(_)) => true,
            Some(Drawing::BoundEdit {
                original, family, ..
            }) => {
                division_start(original).is_none()
                    && (family.is_some() || modified(changes).is_some())
            }
            _ => false,
        }
    }

    /// Trusted desktop input. A revision and path can only address the most
    /// recent interactive profile, never a file, recipe or older history row.
    pub fn revise_profile(&mut self, base: &str, path: &[String], value: ProfileValue) -> Reply {
        self.revise_drawing(base, path, None, value)
            .unwrap_or_else(|e| self.ctx.reply().failed(e))
    }

    pub fn revise_family_division(
        &mut self,
        base: &str,
        path: &[String],
        expected: usize,
        value: ProfileValue,
    ) -> Reply {
        if !matches!(value, ProfileValue::Division { .. }) {
            return self.ctx.reply().failed(conflict());
        }
        self.revise_family_profile(base, path, expected, value)
    }

    /// The active instance path and count must still match the observed
    /// definition edit. Recheck every use in the original transaction mode.
    pub fn revise_family_profile(
        &mut self,
        base: &str,
        path: &[String],
        expected: usize,
        value: ProfileValue,
    ) -> Reply {
        self.revise_drawing(base, path, Some(expected), value)
            .unwrap_or_else(|e| self.ctx.reply().failed(e))
    }

    fn revise_drawing(
        &mut self,
        base: &str,
        path: &[String],
        family: Option<usize>,
        value: ProfileValue,
    ) -> Result<Reply> {
        let prior = self.undo.back().ok_or_else(conflict)?;
        if base != self.ctx.revision() || prior.receipt.applied != base || !self.redo.is_empty() {
            return Err(conflict());
        }
        let previous = std::sync::Arc::clone(&prior.receipt.forward);
        let mut drawing = prior.drawing.as_deref().ok_or_else(conflict)?.clone();
        let reply = self.apply_revision(base, path, family, value, &mut drawing, previous)?;
        if !reply.events.is_empty() {
            self.undo.back_mut().expect("committed profile").drawing = Some(Box::new(drawing));
        }
        Ok(reply)
    }

    fn apply_revision(
        &mut self,
        base: &str,
        path: &[String],
        family: Option<usize>,
        value: ProfileValue,
        drawing: &mut Drawing,
        previous: std::sync::Arc<Changes>,
    ) -> Result<Reply> {
        if let Drawing::ScaleReferences { materials, anchor, factors } = drawing {
            let (selected, next) = match value {
                ProfileValue::ScaleReference { material, factors: [x,y] } => (vec![material], [x,y,1.]),
                ProfileValue::ScaleReferences { materials, factors } if materials.len() >= 2 => (materials, factors),
                _ => return Err(conflict()),
            };
            if family.is_some() || !path.is_empty() || !previous.reference_images_changed
                || *materials != selected || *factors == next
            {
                return Err(conflict());
            }
            let mut request = Request::new(Action::Apply);
            request.unit = Unit::M;
            request.base = Some(base.to_owned());
            request.steps.push(if let [material] = selected.as_slice() {
                Step::ScaleReferenceImage {
                    material: material.clone(), anchor: [anchor[0], anchor[1]], factors: [next[0], next[1]],
                }
            } else {
                Step::ScaleReferenceImages { materials: selected, anchor: *anchor, factors: next }
            });
            *factors = next;
            return self.on_original(|doc| Ok(doc.dispatch_gesture(request, Some(&previous))));
        }
        if let Drawing::Motion(selection) = &*drawing {
            if family.is_some() || selection.parent != path || !self.can_revise_motion() {
                return Err(conflict());
            }
            return self.on_original(|doc| {
                let mut request = Request::new(Action::Apply);
                request.base = Some(base.to_owned());
                request.steps = selection.revised(doc, value)?;
                Ok(doc.dispatch_gesture(request, Some(&previous)))
            });
        }
        let (id, scope) = match (&*drawing, family) {
            (
                Drawing::BoundEdit {
                    handle,
                    family: Some(count),
                    ..
                },
                Some(active),
            ) if *count == active && handle.path == path && previous.created.is_empty() => {
                let (leaf, parent) = path.split_last().ok_or_else(conflict)?;
                (leaf.as_str(), parent)
            }
            (
                Drawing::BoundEdit {
                    family: Some(_), ..
                },
                _,
            )
            | (_, Some(_)) => return Err(conflict()),
            _ => created(&previous)
                .or_else(|| modified(&previous))
                .ok_or_else(conflict)?,
        };
        // An open curve revision fixes both endpoints. Require the same
        // owner and the same retired rows in update_event before commit.
        let weld = welded_motion(drawing, &previous);
        if absorbed(&previous) && !weld && !matches!(drawing, Drawing::Curve { .. })
        {
            return Err(conflict());
        }
        // A topology edit inside a group invalidates the root. Bind the
        // individual member using the original observed handle as well.
        let observed = match &*drawing {
            Drawing::Inset { handle, .. }
            | Drawing::BoundEdit { handle, .. }
            | Drawing::Path { handle }
            | Drawing::Fillet { handle, .. }
            | Drawing::PullFace { handle, .. } => Some(&handle.path),
            Drawing::Extrude { path } | Drawing::JoinedLoop { path, .. } => Some(path),
            _ => None,
        };
        if family.is_none() {
            if let Some(original) = observed {
                let (leaf, parent) = original.split_last().ok_or_else(conflict)?;
                if parent != path
                    || if previous.members.is_some() {
                        leaf != id || parent != scope
                    } else {
                        original[0] != id
                    }
                {
                    return Err(conflict());
                }
            } else if scope != path {
                return Err(conflict());
            }
        }
        let partition = matches!(drawing, Drawing::Inset { .. })
            || matches!(&*drawing, Drawing::BoundEdit { original, .. } if division_start(original).is_some());
        let mut division = None;
        let mut bound = None;
        let mut profile_check = None;
        let mut request = Request::new(Action::Apply);
        request.base = Some(base.to_owned());
        let mut close_loop = None;
        let mut terrain_child = None;
        let step = match drawing {
            Drawing::Terrain(original) => {
                use formo_api::TerrainEdit::{Contours, Points, PointsWithRim};
                if !path.is_empty() || created(&previous).is_none() {
                    return Err(conflict());
                }
                let root = &self.objects[*self.index.get(id).ok_or_else(conflict)?];
                let group = root.container.as_ref().filter(|g| g.terrain.is_some()).ok_or_else(conflict)?;
                let [surface] = group.children.as_slice() else {
                    return Err(conflict());
                };
                terrain_child = Some(surface.object.id.clone());
                let edit = match (original.as_ref(), value) {
                    (Contours { sources, .. }, ProfileValue::ContourCell(cell))
                        if cell.is_finite() && cell >= 0. => Contours { sources: sources.clone(), cell },
                    (Points { sources, guides } | PointsWithRim { sources, guides, .. },
                        ProfileValue::SurveyRim(max_side)) if max_side.is_finite() && max_side >= 0. =>
                        PointsWithRim { sources: sources.clone(), guides: guides.clone(), max_side },
                    _ => return Err(conflict()),
                };
                Step::Terrain { edit }
            }
            Drawing::Scale {
                id: original,
                anchor,
                exact,
            } => {
                let ProfileValue::Scale {
                    id: selected,
                    factors,
                } = value
                else {
                    return Err(conflict());
                };
                if !path.is_empty()
                    || id != original
                    || selected != *original
                    || modified(&previous).is_none()
                {
                    return Err(conflict());
                }
                let target = formo_api::Target::Id { id: selected };
                if *exact {
                    Step::ScaleExact {
                        target,
                        factors,
                        anchor: Some(*anchor),
                        pivot: None,
                    }
                } else {
                    Step::Scale {
                        target,
                        factors,
                        anchor: *anchor,
                    }
                }
            }
            Drawing::ScaleReferences { .. } | Drawing::Motion(_) => unreachable!("motion replay handled above"),
            Drawing::BoundEdit {
                handle, original, ..
            } => {
                use formo_api::TopologyEdit::*;
                let mut edit = *original.clone();
                match (&mut edit, value) {
                    (
                        MoveElement { delta, .. }
                        | MoveConnected { delta, .. }
                        | MoveElements { delta, .. }
                        | MoveWithFolds { delta, .. },
                        ProfileValue::Move {
                            id: picked,
                            distance,
                        },
                    ) if handle.path.last() == Some(&picked) => {
                        // Distances entered after placement use the picked
                        // occurrence. The stored delta is in definition metres.
                        let frame = motion_orientation(self, handle, &mut 65536)?;
                        *delta = if let Some(scale) = frame.stretch {
                            let scale = scale.map(f64::from_bits);
                            let world = revised_delta(
                                std::array::from_fn(|i| delta[i] * scale[i]),
                                distance,
                            )?;
                            std::array::from_fn(|i| world[i] / scale[i])
                        } else {
                            revised_delta(*delta, distance)?
                        };
                    }
                    (
                        MoveElement { delta, .. }
                        | MoveConnected { delta, .. }
                        | MoveElements { delta, .. }
                        | MoveWithFolds { delta, .. },
                        ProfileValue::MoveVector { ids, delta: world },
                    ) if ids.len() == 1 && handle.path.last() == ids.first() => {
                        validate_motion_vector(world)?;
                        *delta = motion_orientation(self, handle, &mut 65536)?
                            .linear()
                            .inverse_axes()
                            .apply(world);
                    }
                    (
                        MovePartitionEdge { distance, .. } | MoveOpeningEdge { distance, .. },
                        ProfileValue::Move {
                            id: picked,
                            distance: d,
                        },
                    ) if handle.path.last() == Some(&picked)
                        && d.is_finite()
                        && d.abs() >= 0.0001 =>
                    {
                        // Boundary grips already define a signed positive axis.
                        *distance = d;
                    }
                    (RotateElements { degrees, .. } | RotateWithFolds { degrees, .. }, ProfileValue::Turn { id: picked, angle })
                        if handle.path.last() == Some(&picked) =>
                    {
                        *degrees = revised_turn(*degrees, angle)?;
                    }
                    (_, ProfileValue::Division { faces, ends })
                        if division_start(original).is_some() =>
                    {
                        division = Some((faces, ends));
                    }
                    _ => return Err(conflict()),
                }
                Step::EditTopology {
                    target: handle.target()?,
                    expected: Some(handle.clone()),
                    scope: family
                        .map(|expected| formo_api::ComponentScope::Definition { expected }),
                    edit,
                }
            }
            Drawing::Extrude { path } => {
                let ProfileValue::Pull(height) = value else {
                    return Err(conflict());
                };
                let (root, members) = path.split_first().ok_or_else(conflict)?;
                let target = if members.is_empty() {
                    formo_api::Target::Id { id: root.clone() }
                } else {
                    formo_api::Target::Member {
                        root_id: root.clone(),
                        path: members.to_vec(),
                    }
                };
                profile_check = Some((root, members, height));
                Step::Extrude {
                    target,
                    height: height.abs(),
                    reverse: height < 0.,
                }
            }
            Drawing::Fillet {
                handle,
                edges,
                distance,
            } => {
                let ProfileValue::Sides(n) = value else {
                    return Err(conflict());
                };
                Step::EditTopology {
                    target: handle.target()?,
                    expected: Some(handle.clone()),
                    scope: None,
                    edit: formo_api::TopologyEdit::RoundCorner {
                        edges: *edges,
                        distance: *distance,
                        segments: n as usize,
                    },
                }
            }
            Drawing::PullFace {
                handle,
                face,
                keep_base,
            } => {
                let ProfileValue::Pull(distance) = value else {
                    return Err(conflict());
                };
                Step::EditTopology {
                    target: handle.target()?,
                    expected: Some(handle.clone()),
                    scope: None,
                    edit: formo_api::TopologyEdit::PullFace {
                        face: *face,
                        distance,
                        keep_base: *keep_base,
                    },
                }
            }
            Drawing::Segment { start } => {
                let ProfileValue::Line { start: a, end, .. } = value else {
                    return Err(conflict());
                };
                if *start != a {
                    return Err(conflict());
                }
                if modified(&previous).is_some() {
                    bound = Some(id);
                }
                Step::Linework {
                    alias: None,
                    name: None,
                    origin: a,
                    points: vec![[0.; 3], segment_offset(a, end)?],
                    edges: None,
                }
            }
            Drawing::JoinedLoop {
                origin,
                points,
                eye,
                ..
            } => {
                let ProfileValue::Line {
                    origin: first,
                    start,
                    end,
                    ..
                } = value
                else {
                    return Err(conflict());
                };
                if *origin != first
                    || points.last() != Some(&offset(first, start))
                    || modified(&previous).is_none()
                {
                    return Err(conflict());
                }
                bound = Some(id);
                let point = segment_offset(first, end)?;
                if point.iter().map(|v| v * v).sum::<f64>() < 1e-8 {
                    // Replay the original owner lookup, including the member route
                    // required by the grouped-stroke transaction.
                    let target = if let Some((root, rest)) = path.split_first() {
                        formo_api::Target::Member {
                            root_id: root.clone(),
                            path: rest.iter().cloned().chain([id.to_owned()]).collect(),
                        }
                    } else {
                        formo_api::Target::Id { id: id.to_owned() }
                    };
                    request.steps.push(Step::Get { target });
                    let alias = "stroke".to_owned();
                    close_loop = Some(Step::EditTopology {
                        target: formo_api::Target::Ref {
                            alias: alias.clone(),
                        },
                        scope: None,
                        expected: None,
                        edit: formo_api::TopologyEdit::ClosePath { eye: *eye },
                    });
                    Step::Linework {
                        alias: Some(alias),
                        name: None,
                        origin: first,
                        points: points.to_vec(),
                        edges: None,
                    }
                } else {
                    let mut interval = vec![[0.; 3]];
                    if passes_origin(offset(first, start), point) {
                        interval.push(segment_offset(start, first)?);
                    }
                    interval.push(segment_offset(start, end)?);
                    Step::Linework {
                        alias: None,
                        name: None,
                        origin: start,
                        points: interval,
                        edges: None,
                    }
                }
            }
            Drawing::Path { handle } => {
                let ProfileValue::Line {
                    origin,
                    start,
                    end,
                    eye,
                } = value
                else {
                    return Err(conflict());
                };
                let point = segment_offset(origin, end)?;
                let tail = offset(origin, start);
                let dot =
                    |a: [f64; 3], b: [f64; 3]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
                // Extending a closing stroke beyond the first vertex must
                // keep that junction. Feed both intervals to the normal weld.
                if passes_origin(tail, point) {
                    bound = handle.path.last().map(String::as_str);
                    Step::Linework {
                        alias: None,
                        name: None,
                        origin: start,
                        points: vec![
                            [0.; 3],
                            segment_offset(start, origin)?,
                            segment_offset(start, end)?,
                        ],
                        edges: None,
                    }
                } else {
                    let edit = if dot(point, point) < 1e-8 {
                        formo_api::TopologyEdit::ClosePath {
                            eye: Some(offset(origin, eye)),
                        }
                    } else {
                        formo_api::TopologyEdit::ExtendPath { point }
                    };
                    Step::EditTopology {
                        target: handle.target()?,
                        expected: Some(handle.clone()),
                        scope: None,
                        edit,
                    }
                }
            }
            Drawing::Rectangle { plane } => {
                let ProfileValue::Rectangle { origin, size } = value else {
                    return Err(conflict());
                };
                Step::Rectangle {
                    name: None,
                    alias: None,
                    origin,
                    size,
                    plane: *plane,
                }
            }
            Drawing::Inset { handle, face } => {
                let ProfileValue::Inset(edit) = value else {
                    return Err(conflict());
                };
                if inset_face(&edit) != Some(*face) {
                    return Err(conflict());
                }
                Step::EditTopology {
                    target: handle.target()?,
                    expected: Some(handle.clone()),
                    scope: None,
                    edit: *edit,
                }
            }
            Drawing::Radial {
                origin,
                radius,
                sides,
                smooth,
                plane,
            } => {
                match value {
                    ProfileValue::Sides(n) => *sides = n,
                    ProfileValue::Radius(r) => *radius = r,
                    _ => return Err(conflict()),
                }
                Step::RadialProfile {
                    alias: None,
                    name: None,
                    origin: *origin,
                    radius: *radius,
                    sides: *sides,
                    smooth: *smooth,
                    plane: *plane,
                }
            }
            Drawing::Curve { first, last } => {
                let ProfileValue::OpenCurve(points) = value else {
                    return Err(conflict());
                };
                if !(3..=721).contains(&points.len())
                    || points.first() != Some(first)
                    || points.last() != Some(last)
                {
                    return Err(conflict());
                }
                if modified(&previous).is_some() {
                    bound = Some(id);
                }
                Step::DrawCurve {
                    alias: None,
                    name: None,
                    center: None,
                    points,
                }
            }
        };
        let existing = matches!(step, Step::EditTopology { .. } | Step::Extrude { .. });
        request.steps.push(step);
        let draw_wire = bound.is_some() && close_loop.is_none();
        request.steps.extend(close_loop);
        if !path.is_empty() && !existing {
            request.steps.push(Step::PlaceMember {
                path: path.to_vec(),
            });
        }

        self.on_original(|doc| {
            // Snap only after restoring the original graph. A failed read must
            // go through the same rollback as a failed topology transaction.
            if let Some((faces, ends)) = division {
                let [Step::EditTopology {
                    target,
                    expected,
                    edit,
                    ..
                }] = request.steps.as_mut_slice()
                else {
                    unreachable!("one verified division step");
                };
                doc.resolve_division(base, target.clone(), &faces, ends)
                    .and_then(|(handle, next)| {
                        if expected.as_ref() != Some(&handle)
                            || division_start(edit) != division_start(&next)
                        {
                            return Err(conflict());
                        }
                        *edit = next;
                        Ok(())
                    })?;
            }
            let mode = if family.is_some() {
                GestureMode::RedrawDefinition {
                    previous: &previous,
                    embedded: matches!(doc.family_mode(&request.steps), GestureMode::Family),
                }
            } else if weld {
                GestureMode::RedrawWeld(&previous)
            } else {
                GestureMode::Redraw(&previous)
            };
            dispatch_with(
                doc,
                Access::OWNER,
                request,
                EventOrigin::Model,
                &RequestControl::default(),
                &EventSource {
                    entry: EventEntry::Workbench,
                    plugin_command: None,
                },
                mode,
                |doc, patch, results| {
                    // The redraw already reuses the root. Keep its single surface's
                    // identity too, before validation and publication of the patch.
                    if let Some(child_id) = terrain_child {
                        let [root] = patch.created.as_mut_slice() else { return Err(conflict()); };
                        if root.object.id != id {
                            return Err(conflict());
                        }
                        let group = root.container.as_mut().filter(|g| g.terrain.is_some()).ok_or_else(conflict)?;
                        let [surface] = group.children.as_mut_slice() else { return Err(conflict()); };
                        surface.object.id = child_id;
                        return Ok(true);
                    }
                    // The submitted profile is now a prism in the viewport.
                    // Check the original flat bounds and frame before publishing.
                    if let Some((root, members, height)) = profile_check {
                        use crate::model::hierarchy;
                        let row = &doc.objects[*doc.index.get(root).ok_or_else(conflict)?];
                        let mut budget = 65536;
                        let flat = hierarchy::resolve(
                            row,
                            &row.object,
                            members,
                            &mut budget,
                            |_| Ok(()),
                            hierarchy::child,
                        )?;
                        let mesh = flat.node.mesh.as_ref().ok_or_else(conflict)?;
                        let bounds = flat.world.placed(mesh.extent())?.bounds;
                        let axis = flat.world.orientation.apply([0., 0., 1.]);
                        if !super::display::extrusion_fits(bounds, axis, height) {
                            return fail(
                                "precision",
                                "The requested pull exceeds placement precision.",
                            );
                        }
                    }
                    if weld && !path.is_empty() {
                        let edited = patch.member_paths.get(id).ok_or_else(conflict)?;
                        if patch.member_paths.len() != 1
                            || !edited.split_last().is_some_and(|(leaf, parent)| leaf == id && parent == path)
                        {
                            return Err(conflict());
                        }
                    }
                    let joined = if partition || family.is_some() {
                        false
                    } else if !patch.member_paths.is_empty() {
                        doc.join_edited_members(patch, results, false)?
                    } else {
                        doc.join_drawing(patch, results, bound, draw_wire)?
                    };
                    if joined && created(&previous).is_some() {
                        return fail(
                            "contact",
                            "The new outline would change neighboring geometry.",
                        );
                    }
                    Ok(true)
                },
            )
        })
    }

    fn on_original(&mut self, apply: impl FnOnce(&mut Self) -> Result<Reply>) -> Result<Reply> {
        // Pop before committing so even a one-slot history keeps its exact
        // limit. Roll back the private exchange on every rejected replan.
        let mut old = self.undo.pop_back().expect("verified history head");
        self.backward(&mut old.patch, old.receipt.forward.created.len());
        std::mem::swap(&mut self.history_state, &mut old.alternate_state);
        std::mem::swap(&mut self.fm_bound, &mut old.alternate_bound);
        let result = apply(self);
        if !result.as_ref().is_ok_and(|reply| !reply.events.is_empty()) {
            self.forward(&mut old.patch);
            std::mem::swap(&mut self.history_state, &mut old.alternate_state);
            std::mem::swap(&mut self.fm_bound, &mut old.alternate_bound);
            self.undo.push_back(old);
        } else if let (Some(mut pick), Ok(reply)) = (old.rotation_pick, &result) {
            // A corrected angle replaces the same gesture on the original graph.
            if let [event] = reply.events.as_slice() {
                pick.correction = std::sync::Arc::downgrade(&event.changes);
                self.undo.back_mut().expect("committed rotation").rotation_pick = Some(pick);
            }
        }
        result
    }
}
