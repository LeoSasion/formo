// SPDX-License-Identifier: GPL-3.0-or-later
//! FM leader labels use a fixed world anchor and an independently movable
//! text offset. Indices only identify rows at the observed revision.
use super::{
    fail,
    geometry::{placement_fits, Point},
    Result,
};
use formo_api::{Failure, LeaderEdit, DEFAULT_LAYER};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Leader {
    pub anchor: Point,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layer: Option<String>,
    pub offset: Point,
    pub text: String,
}

impl Leader {
    pub fn position(&self) -> Point {
        std::array::from_fn(|i| self.anchor[i] + self.offset[i])
    }

    fn validate(&self) -> Result<()> {
        if self.text.trim().is_empty()
            || self.text.chars().count() > 2048
            || self
                .text
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\t' | '\r'))
        {
            return fail("label_text", "Enter up to 2,048 printable characters.");
        }
        if !(0..3).all(|i| placement_fits(self.anchor[i], self.offset[i])) {
            return fail(
                "precision",
                "Move the label or its anchor closer to the local origin.",
            );
        }
        Ok(())
    }
}
const MAX_BYTES: usize = 2 * 1024 * 1024;
pub(super) fn validate(rows: &[Leader], invalid_layer: impl Fn(&str) -> bool) -> Result<()> {
    if rows.len() > super::dimensions::MAX_ROWS
        || rows.iter().map(|r| r.text.len()).sum::<usize>() > MAX_BYTES
    {
        return fail("limit", "Too many leader labels.");
    }
    for row in rows {
        if row.layer.as_deref().is_some_and(&invalid_layer) {
            return fail("layer", "Unknown label layer.");
        }
        row.validate()?;
    }
    Ok(())
}

// The workbench appends dimension moves and label moves to the gesture.
// Confirmed dimension removals come first so all geometry checks see the
// surviving bindings. Dispatch checks the complete removal membership.
pub(super) fn selection_batch(host: &impl super::Host, steps: &[formo_api::Step]) -> bool {
    use formo_api::{DimensionEdit, EditTargets, ObjectEdit, Step, Target, TopologyEdit as E};
    if steps.len() == 1 {
        return true;
    }
    if matches!(
        steps.first(),
        Some(Step::EditDimension {
            edit: DimensionEdit::Remove { .. }
        })
    ) || matches!(
        steps.last(),
        Some(Step::EditLeader {
            edit: LeaderEdit::RemoveMany { .. }
        })
    ) {
        // Only a removal can enter this branch. The separate removal gate
        // accepts no other annotation steps in the remaining selection.
        return true;
    }
    let (prefix, labels) = match steps {
        [prefix @ .., Step::EditLeader {
            edit: LeaderEdit::MoveMany { delta, .. },
        }] => (prefix, Some(delta)),
        _ => (steps, None),
    };
    let (prefix, delta) = match prefix {
        [prefix @ .., Step::EditDimension {
            edit: DimensionEdit::Move { delta, .. },
        }] if labels.is_none_or(|d| d == delta) => (prefix, delta),
        _ => match labels {
            Some(d) => (prefix, d),
            None => return false,
        },
    };
    let n = prefix
        .iter()
        .position(|s| matches!(s, Step::TranslateGuide { .. }))
        .unwrap_or(prefix.len());
    let (geometry, guides) = prefix.split_at(n);
    let mut rows = std::collections::HashSet::new();
    for step in guides {
        let Step::TranslateGuide {
            index,
            delta: movement,
            copy: false,
        } = step
        else {
            return false;
        };
        if movement != delta || !rows.insert(index) {
            return false;
        }
    }
    match geometry {
        [] => true,
        [Step::EditObjects {
            targets: EditTargets::Items(items),
            edit: ObjectEdit::Translate { delta: d },
        }] => {
            d == delta && !items.is_empty() && items.iter().all(|t| matches!(t, Target::Id { .. }))
        }
        // A mixed M gesture moves loose rows first, then closed placements.
        // Only the loose rows use local axes. Require one common world
        // displacement and disjoint owners before the normal edit checks.
        _ => {
            let mut roots = std::collections::HashSet::new();
            let (local, mixed) = match geometry {
                [local @ .., Step::EditObjects {
                    targets: EditTargets::Items(items),
                    edit: ObjectEdit::Translate { delta: movement },
                }] => {
                    if movement != delta || items.is_empty()
                        || items.len() + local.len() > formo_api::MAX_OBJECT_EDITS
                        || !items.iter().all(|target| matches!(target,
                            Target::Id { id } if roots.insert(id)))
                    {
                        return false;
                    }
                    (local, true)
                }
                _ => (geometry, false),
            };
            local.iter().all(|step| {
                let Step::EditTopology {
                    target: Target::Id { id },
                    expected: Some(handle),
                    scope: None,
                    edit,
                } = step
                else {
                    return false;
                };
                if handle.path != std::slice::from_ref(id) || !roots.insert(id) {
                    return false;
                }
                match edit {
                    E::MoveElements { delta: motion, .. }
                    | E::MoveWithFolds { delta: motion, .. } => {
                        !mixed || host.object(id).is_ok_and(|row| row.is_some_and(|object| {
                            let frame = super::geometry::Orientation::from(&object);
                            frame.linear().inverse_axes().apply(*delta) == *motion
                        }))
                    }
                    E::MoveElement { .. }
                    | E::MoveConnected { .. }
                    | E::MoveOpeningEdge { .. }
                    | E::MovePartitionEdge { .. } => geometry.len() == 1,
                    _ => false,
                }
            })
        }
    }
}

// Keep only the changed rows, even when the drawing has thousands of labels.
#[derive(Clone, Debug)]
pub(super) enum Change {
    Insert(usize, Leader),
    Replace(usize, Leader),
    Layers(Vec<(usize, Option<String>)>),
    Remove(usize),
    Batch(Vec<Change>),
}

impl Change {
    pub(super) fn growth_bound(&self) -> usize {
        match self {
            // Batched edits can only remove rows or change three coordinates.
            Self::Batch(rows) => rows.len() * 256,
            Self::Layers(edits) => edits.len() * 2048,
            _ => 32 * 1024,
        }
    }

    pub(super) fn removing(&self) -> bool {
        match self {
            Self::Remove(_) => true,
            Self::Batch(changes) => changes.iter().any(Self::removing),
            _ => false,
        }
    }

    pub(super) fn toggle(&mut self, rows: &mut Vec<Leader>) {
        match self {
            Self::Batch(changes) => {
                for change in changes.iter_mut() {
                    change.toggle(rows);
                }
                changes.reverse();
            }
            Self::Replace(i, row) => std::mem::swap(&mut rows[*i], row),
            Self::Layers(edits) => {
                for (i, layer) in edits {
                    std::mem::swap(&mut rows[*i].layer, layer);
                }
            }
            Self::Remove(i) => *self = Self::Insert(*i, rows.remove(*i)),
            Self::Insert(i, _) => {
                let i = *i;
                let Self::Insert(_, row) = std::mem::replace(self, Self::Remove(i)) else {
                    unreachable!()
                };
                rows.insert(i, row);
            }
        }
    }
}

pub(super) fn edit(
    rows: &[Leader],
    edit: LeaderEdit,
    scale: f64,
    layer: &str,
    writable: impl Fn(&str) -> Result<()>,
) -> Result<(usize, Change)> {
    let existing = |index: usize| {
        let old = rows
            .get(index)
            .ok_or_else(|| Failure::new("not_found", "Choose an existing label."))?;
        writable(old.layer.as_deref().unwrap_or(DEFAULT_LAYER))?;
        Ok(old)
    };
    let (index, row) = match edit {
        LeaderEdit::Move { index, delta } => {
            return edit_many(vec![index], Some(delta), scale, rows.len(), existing);
        }
        LeaderEdit::Remove { index } => {
            return edit_many(vec![index], None, scale, rows.len(), existing);
        }
        LeaderEdit::MoveMany { indices, delta } => {
            return edit_many(indices, Some(delta), scale, rows.len(), existing);
        }
        LeaderEdit::RemoveMany { indices } => {
            return edit_many(indices, None, scale, rows.len(), existing);
        }
        LeaderEdit::Place { anchor, at, text } => {
            writable(layer)?;
            if rows.len() >= super::dimensions::MAX_ROWS {
                return fail("limit", "Too many leader labels.");
            }
            let anchor = anchor.map(|x| x * scale);
            let offset = std::array::from_fn(|i| at[i] * scale - anchor[i]);
            (
                rows.len(),
                Leader {
                    anchor,
                    offset,
                    text,
                    layer: super::batch::layer_label(layer),
                },
            )
        }
        LeaderEdit::Text { index, text } => {
            let old = existing(index)?;
            let mut row = old.clone();
            row.text = text;
            if row == *old {
                return fail("unchanged", "The label is unchanged.");
            }
            (index, row)
        }
    };
    row.validate()?;
    let used = rows.iter().map(|r| r.text.len()).sum::<usize>()
        - rows.get(index).map_or(0, |r| r.text.len());
    if used + row.text.len() > MAX_BYTES {
        return fail("limit", "Reduce the combined length of leader labels.");
    }
    let change = if index == rows.len() {
        Change::Insert(index, row)
    } else {
        Change::Replace(index, row)
    };
    Ok((index, change))
}

fn edit_many<'a>(
    mut indices: Vec<usize>,
    delta: Option<Point>,
    scale: f64,
    count: usize,
    existing: impl Fn(usize) -> Result<&'a Leader>,
) -> Result<(usize, Change)> {
    if indices.is_empty() || indices.len() > count {
        return fail("selection", "Select existing labels.");
    }
    let first = indices[0];
    indices.sort_unstable();
    if indices.windows(2).any(|w| w[0] == w[1]) {
        return fail("selection", "Select each label once.");
    }
    // Remove highest rows first. Undo inserts them in ascending order.
    let mut changes = Vec::with_capacity(indices.len());
    for index in indices.into_iter().rev() {
        let old = existing(index)?;
        let change = if let Some(delta) = delta {
            let mut row = old.clone();
            row.offset = std::array::from_fn(|i| old.offset[i] + delta[i] * scale);
            if row == *old {
                return fail("unchanged", "The label is unchanged.");
            }
            row.validate()?;
            Change::Replace(index, row)
        } else {
            Change::Remove(index)
        };
        changes.push(change);
    }
    Ok((first, Change::Batch(changes)))
}
