// SPDX-License-Identifier: GPL-3.0-or-later
//! Retain the exact ordered commands of one interactive selection. Only
//! displacements or angles may change. No targets come from the new input.
use super::{Document, ProfileValue, Result, conflict, revised_delta, revised_turn};
use super::{motion_orientation, validate_motion_vector};
use formo_api::{DimensionEdit, EditTargets, LeaderEdit, ObjectEdit, Step, Target, TopologyEdit};

pub(in crate::model::document) struct Selection {
    pub(super) parent: Vec<String>,
    ids: Vec<String>,
    steps: Vec<Step>,
}

impl Selection {
    pub(super) fn capture(steps: &[Step]) -> Option<Self> {
        // Only keep the exact annotation rows accepted with this gesture.
        // The workbench emits them after all geometry and placements.
        let split = steps
            .iter()
            .position(|s| {
                matches!(
                    s,
                    Step::TranslateGuide { .. }
                        | Step::RotateGuide { .. }
                        | Step::EditDimension { .. }
                        | Step::EditLeader { .. }
                )
            })
            .unwrap_or(steps.len());
        let (geometry, aids) = steps.split_at(split);
        if !aids.iter().all(|s| {
            matches!(
                s,
                Step::TranslateGuide { copy: false, .. }
                    | Step::RotateGuide { copy: false, .. }
                    | Step::EditDimension {
                        edit: DimensionEdit::Move { .. }
                    }
                    | Step::EditLeader {
                        edit: LeaderEdit::MoveMany { .. }
                    }
            )
        }) {
            return None;
        }
        let (local, placements) = match geometry {
            [
                local @ ..,
                Step::EditObjects {
                    targets: EditTargets::Items(items),
                    edit: ObjectEdit::Translate { .. } | ObjectEdit::Rotate { pivot: Some(_), .. },
                },
            ] if !items.is_empty() => (local, items.as_slice()),
            _ if !aids.is_empty() || geometry.len() > 1 => (geometry, &[][..]),
            _ => return None,
        };
        if local.len() + placements.len() + aids.len() > formo_api::MAX_STEPS {
            return None;
        }
        let mut parent = (!aids.is_empty()).then(Vec::new);
        let mut ids = Vec::new();
        let mut add = |target: &Target| {
            let (path, id) = match target {
                Target::Id { id } => (Vec::new(), id),
                Target::Member { root_id, path } => {
                    let (leaf, ancestors) = path.split_last()?;
                    (
                        std::iter::once(root_id).chain(ancestors).cloned().collect(),
                        leaf,
                    )
                }
                _ => return None,
            };
            if parent.get_or_insert_with(|| path.clone()) != &path {
                return None;
            }
            ids.push(id.clone());
            Some(())
        };
        for step in local {
            let Step::EditTopology {
                target,
                expected: Some(handle),
                scope: None,
                edit:
                    TopologyEdit::MoveElements { .. }
                    | TopologyEdit::MoveWithFolds { .. }
                    | TopologyEdit::RotateElements { .. } | TopologyEdit::RotateWithFolds { .. }
                    | TopologyEdit::MoveElement { .. }
                    | TopologyEdit::MoveConnected { .. }
                    | TopologyEdit::MovePartitionEdge { .. }
                    | TopologyEdit::MoveOpeningEdge { .. },
            } = step
            else {
                return None;
            };
            if handle.target().ok()?.ne(target) {
                return None;
            }
            add(target)?;
        }
        for target in placements {
            add(target)?;
        }
        ids.sort_unstable();
        if ids.windows(2).any(|pair| pair[0] == pair[1]) {
            return None;
        }
        Some(Self {
            parent: parent?,
            ids,
            steps: steps.to_vec(),
        })
    }

    // Capture binds every placement, element and auxiliary row to the
    // original gesture. Only a surviving owner may revise a join. A shared
    // instance can move, but its definition and membership must stay intact.
    pub(super) fn owns_weld(&self, changes: &formo_api::Changes) -> bool {
        let Some((updated, path)) = super::modified_set(changes) else {
            return false;
        };
        !self.ids.is_empty()
            && self.parent == path
            && super::same_ids(&self.ids, updated)
            && changes
                .definitions
                .iter()
                .all(|d| d.placement && !d.geometry && !d.membership)
    }

    pub(super) fn revised(&self, doc: &Document, value: ProfileValue) -> Result<Vec<Step>> {
        let mut steps = self.steps.clone();
        match value {
            ProfileValue::Move { id, distance }
                if self.ids.as_slice() == std::slice::from_ref(&id) =>
            {
                Self::translate(doc, &mut steps, distance, None)?;
            }
            ProfileValue::Turn { id, angle }
                if self.ids.as_slice() == std::slice::from_ref(&id) =>
            {
                Self::rotate(&mut steps, angle)?;
            }
            ProfileValue::MoveSelection { ids, distance } if ids == self.ids => {
                Self::translate(doc, &mut steps, distance, None)?;
            }
            ProfileValue::MoveVector { ids, delta } if ids == self.ids => {
                Self::translate(doc, &mut steps, validate_motion_vector(delta)?, Some(delta))?;
            }
            ProfileValue::TurnSelection { ids, angle } if ids == self.ids => {
                Self::rotate(&mut steps, angle)?;
            }
            _ => return Err(conflict()),
        }
        Ok(steps)
    }

    fn translate(
        doc: &Document,
        steps: &mut [Step],
        distance: f64,
        vector: Option<[f64; 3]>,
    ) -> Result<()> {
        // Boundary values are signed along a fixed grip axis, even when
        // the first move went in the negative direction.
        let stroke = match steps.first_mut() {
            Some(Step::EditTopology {
                edit:
                    TopologyEdit::MovePartitionEdge {
                        distance: initial, ..
                    }
                    | TopologyEdit::MoveOpeningEdge {
                        distance: initial, ..
                    },
                ..
            }) => {
                if vector.is_some() {
                    return Err(conflict());
                }
                let signed = initial.signum() * distance;
                *initial = distance;
                signed
            }
            _ => distance,
        };
        // All placement, guide, leader and dimension steps share the same
        // world displacement. Only the mesh steps use local coordinates.
        let mut world = None;
        for step in &mut *steps {
            match step {
                Step::EditObjects {
                    edit: ObjectEdit::Translate { delta },
                    ..
                }
                | Step::TranslateGuide {
                    delta, copy: false, ..
                }
                | Step::EditDimension {
                    edit: DimensionEdit::Move { delta, .. },
                }
                | Step::EditLeader {
                    edit: LeaderEdit::MoveMany { delta, .. },
                } => {
                    let (original, revised) = match world {
                        Some(pair) => pair,
                        None => (
                            *delta,
                            match vector {
                                Some(d) => d,
                                None => revised_delta(*delta, stroke)?,
                            },
                        ),
                    };
                    if *delta != original {
                        return Err(conflict());
                    }
                    *delta = revised;
                    world = Some((original, revised));
                }
                Step::EditTopology { .. } => {}
                _ => return Err(conflict()),
            }
        }
        let mut budget = 65536;
        for step in steps {
            match step {
                Step::EditTopology {
                    expected: Some(handle),
                    edit:
                        TopologyEdit::MoveElements { delta, .. }
                        | TopologyEdit::MoveWithFolds { delta, .. }
                        | TopologyEdit::MoveElement { delta, .. }
                        | TopologyEdit::MoveConnected { delta, .. },
                    ..
                } => {
                    *delta = if let Some((initial, revised)) = world {
                        let frame = motion_orientation(doc, handle, &mut budget)?
                            .linear()
                            .inverse_axes();
                        if frame.apply(initial) != *delta {
                            return Err(conflict());
                        }
                        frame.apply(revised)
                    } else if let Some(revised) = vector {
                        motion_orientation(doc, handle, &mut budget)?
                            .linear()
                            .inverse_axes()
                            .apply(revised)
                    } else {
                        revised_delta(*delta, distance)?
                    };
                }
                Step::EditTopology {
                    edit:
                        TopologyEdit::MovePartitionEdge { .. } | TopologyEdit::MoveOpeningEdge { .. },
                    ..
                } if world.is_some() && vector.is_none() => {}
                Step::EditTopology { .. } => return Err(conflict()),
                _ => {}
            }
        }
        Ok(())
    }

    fn rotate(steps: &mut [Step], angle: f64) -> Result<()> {
        let mut original = None;
        for step in steps {
            let (axis, pivot, degrees) = match step {
                Step::EditTopology {
                    edit:
                        TopologyEdit::RotateElements {
                            axis,
                            pivot,
                            degrees,
                            ..
                        } | TopologyEdit::RotateWithFolds {
                            axis,
                            pivot,
                            degrees,
                            ..
                        },
                    ..
                }
                | Step::EditObjects {
                    edit:
                        ObjectEdit::Rotate {
                            axis,
                            pivot: Some(pivot),
                            degrees,
                        },
                    ..
                }
                | Step::RotateGuide {
                    copy: false,
                    axis,
                    pivot,
                    degrees,
                    ..
                } => (*axis, *pivot, degrees),
                _ => return Err(conflict()),
            };
            let turn = (axis, pivot, *degrees);
            if *original.get_or_insert(turn) != turn {
                return Err(conflict());
            }
            *degrees = revised_turn(*degrees, angle)?;
        }
        Ok(())
    }
}
