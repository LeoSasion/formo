// SPDX-License-Identifier: GPL-3.0-or-later
//! Count by occurrence path in document order, independent of tree filters.
use super::{Tool, Workbench};
use crate::api::{OutlinerGroup, Update};
use eframe::egui::Context;
use std::collections::{HashMap, HashSet};

struct Matches {
    parent: Vec<String>,
    rows: Vec<String>,
    elsewhere: usize,
}

// Ties prefer the current parent, then the first matching occurrence.
// Count all peers before filtering visibility, as in the component tray.
fn matches(groups: &[OutlinerGroup], seeds: &HashSet<&str>, here: &[String]) -> Option<Matches> {
    let mut definitions = HashSet::new();
    let mut seen = HashSet::new();
    for row in groups {
        if seeds.contains(row.id.as_str()) {
            if !seen.insert(&row.id) {
                return None;
            }
            if let Some(definition) = row.definition {
                definitions.insert(definition);
            }
        }
    }
    if definitions.is_empty() {
        return None;
    }
    let mut parents = Vec::new();
    let mut by_parent = HashMap::<Vec<&str>, usize>::new();
    let mut buckets: Vec<Vec<&str>> = Vec::new();
    let mut total = 0;
    for row in groups {
        parents.truncate(row.depth);
        if parents.len() != row.depth || parents.last().copied() != row.parent.as_deref() {
            return None;
        }
        if row.definition.is_some_and(|d| definitions.contains(&d)) {
            let index = if let Some(&i) = by_parent.get(&parents) {
                i
            } else {
                let i = buckets.len();
                by_parent.insert(parents.clone(), i);
                buckets.push(vec![]);
                i
            };
            buckets[index].push(&row.id);
            total += 1;
        }
        parents.push(&row.id);
    }
    let (parent, index) = by_parent.into_iter().max_by_key(|(path, i)| {
        (
            buckets[*i].len(),
            path.as_slice() == here,
            std::cmp::Reverse(*i),
        )
    })?;
    let rows = buckets.swap_remove(index);
    if rows.iter().collect::<HashSet<_>>().len() != rows.len() {
        return None;
    }
    Some(Matches {
        parent: parent.into_iter().map(str::to_owned).collect(),
        elsewhere: total - rows.len(),
        rows: rows.into_iter().map(str::to_owned).collect(),
    })
}

impl Workbench {
    pub(super) fn select_instances(&mut self, ctx: &Context, row: Option<&str>) {
        if self.busy || self.edit_instances.is_some() {
            return;
        }
        let seeds: HashSet<_> = if let Some(id) = row {
            HashSet::from([id])
        } else if let Some(part) = self.part_selection.as_ref().filter(|p| p.partial()) {
            part.parts()
                .filter(|p| p.closed())
                .map(|p| p.id.as_str())
                .collect()
        } else {
            self.selected.iter().map(String::as_str).collect()
        };
        let here = &self.python_console.edit_ids;
        let Some(target) = matches(&self.outliner_groups, &seeds, here) else {
            self.error = Some(
                self.t(
                    "Select an unambiguous component instance.",
                    "请选择能唯一定位的组件实例。",
                )
                .into(),
            );
            return;
        };
        if target.parent == *here {
            let visible: HashSet<_> = self
                .objects
                .iter()
                .filter(|o| o.editable && !o.hidden && !o.locked)
                .map(|o| &o.id)
                .collect();
            let selected: Vec<_> = target
                .rows
                .iter()
                .filter(|id| visible.contains(id))
                .cloned()
                .collect();
            let skipped = target.rows.len() - selected.len();
            self.begin_selection_change();
            self.set_tool(Tool::Select);
            self.hidden_selection.clear();
            self.selected = selected;
            self.show_instance_counts(ctx, target.elsewhere, skipped);
        } else if let (Some(session), Some(base)) = (self.session.clone(), self.modeling.revision())
        {
            self.native_snapshot(
                ctx,
                crate::native::Job::SelectInstances {
                    session,
                    base: base.to_owned(),
                    from: here.clone(),
                    to: target.parent,
                    ids: target.rows,
                    elsewhere: target.elsewhere,
                    chinese: self.chinese,
                },
                Update::Selection,
            );
        }
    }

    pub(super) fn show_instance_counts(&mut self, ctx: &Context, elsewhere: usize, skipped: usize) {
        let n = self.selected.len();
        let mut text = if self.chinese {
            format!("已选 {n} 个实例")
        } else if n == 1 {
            "1 instance selected".into()
        } else {
            format!("{n} instances selected")
        };
        if elsewhere > 0 {
            text.push_str(&if self.chinese {
                format!("，另有 {elsewhere} 个在其他编辑范围")
            } else {
                format!(", {elsewhere} in other contexts")
            });
        }
        if skipped > 0 {
            text.push_str(&if self.chinese {
                format!("，跳过 {skipped} 个不可编辑实例")
            } else {
                format!(", {skipped} unavailable")
            });
        }
        self.command_notice = Some((ctx.input(|i| i.time) + 4., text));
        ctx.request_repaint_after(std::time::Duration::from_secs(4));
    }
}
