// SPDX-License-Identifier: GPL-3.0-or-later
//! Merge layer templates and apply project-wide masonry sizes.
use super::{fail, layer_folders, Batch, Failure, Host, Layer, Outcome, Result, DEFAULT_LAYER};
use crate::model::{layer_template::parse, lin};
use formo_api::BrickLibrary;
use std::collections::HashMap;

// Shared definitions have no per-layer override. An existing resource can
// be reused by identity but never replaced behind its other users.
fn merge_lines(before: &lin::Styles, incoming: lin::Styles) -> Result<Option<lin::Styles>> {
    if incoming.custom.is_empty() && incoming.colors.is_empty() {
        return Ok(None);
    }
    if incoming
        .custom
        .iter()
        .any(|(key, value)| before.custom.get(key).is_some_and(|old| old != value))
        || incoming
            .colors
            .iter()
            .any(|(key, value)| before.colors.get(key).is_some_and(|old| old != value))
    {
        return fail(
            "layer_template",
            "Match the existing line types and their colours.",
        );
    }
    let mut next = before.clone();
    next.custom.extend(incoming.custom);
    next.colors.extend(incoming.colors);
    lin::validate(&next.custom)
        .map_err(|_| Failure::new("layer_template", "Check the combined line type library."))?;
    Ok((next != *before).then_some(next))
}

// An explicit project default equal to the built-in size is still stored,
// but it does not change the appearance of a layer inheriting that size.
fn inherited_change(layer: &Layer, before: &BrickLibrary, after: &BrickLibrary) -> bool {
    let Some(hatch) = layer.hatch else {
        return false;
    };
    let size = |table: &BrickLibrary| {
        table
            .resolve(hatch)
            .brick_mm
            .unwrap_or_else(|| hatch.pattern.default_brick_size())
    };
    size(before) != size(after)
}

impl<H: Host> Batch<'_, H> {
    /// The selected layer determines the kind. Unlike a template merge, this
    /// explicitly replaces every override of that kind, even one equal to the
    /// new project size. The other style fields belong to each individual layer.
    pub(super) fn set_project_brick(
        &mut self,
        name: &str,
        size: formo_api::BrickSize,
    ) -> Result<Outcome> {
        let host = self.host;
        let (Some((_, layers)), Some(bricks)) = (host.layer_tree(), host.project_bricks()) else {
            return fail(
                "unsupported",
                "Set a project brick size in a native document.",
            );
        };
        let mut source = self.writable_layer(name)?;
        let Some(pattern) = source.hatch.map(|h| h.pattern).filter(|p| p.is_brick()) else {
            return fail("layer_hatch", "Choose a layer with a masonry pattern.");
        };
        let Some(next) = bricks.with_size(pattern, size) else {
            return fail("layer_hatch", "Invalid brick dimensions or mortar joints.");
        };
        self.patch.bricks = (next != *bricks).then_some(next);
        for layer in layers {
            self.control.check()?;
            let Some(mut hatch) = layer.hatch.filter(|h| h.pattern.same_brick_kind(pattern)) else {
                continue;
            };
            let clear = hatch.brick_mm.is_some();
            if !clear && !inherited_change(layer, bricks, &next) {
                continue;
            }
            if !layer.writable() {
                return fail(
                    "project_brick_locked",
                    "Show and unlock the affected masonry layers first.",
                );
            }
            if clear {
                hatch.brick_mm = None;
                let mut after = layer.clone();
                after.hatch = Some(hatch);
                if layer.name == name {
                    source.hatch = after.hatch;
                }
                self.record_layer(layer.clone(), after)?;
            } else {
                self.patch.brick_users.push(layer.name.clone());
            }
        }
        Ok(Outcome::Layer {
            layer: source,
            active: self.active_layer() == name,
        })
    }

    pub(super) fn import_layer_template(&mut self, text: &str) -> Result<Outcome> {
        let host = self.host;
        let (Some((folders, layers)), Some((lines, _)), Some(bricks)) =
            (host.layer_tree(), host.line_types(), host.project_bricks())
        else {
            return fail(
                "unsupported",
                "Import layer templates in a native document.",
            );
        };
        let template = parse(text)?;
        self.control.check()?;
        let mut merged = folders.to_vec();
        for folder in template.folders {
            if let Some(old) = folders.iter().find(|f| f.name == folder.name) {
                // Every ancestor is also an explicit row in the decoded tree.
                if old.parent != folder.parent {
                    return fail(
                        "layer_template",
                        "Match existing folder paths before importing.",
                    );
                }
            } else {
                merged.push(folder);
            }
        }
        layer_folders::validate(&merged, &template.layers)
            .map_err(|_| Failure::new("layer_template", "Check the combined layer folder tree."))?;
        if merged.len() != folders.len() {
            self.patch.layer_folders = Some(merged);
        }
        self.patch.lines = merge_lines(lines, template.lines)?;
        let next = bricks.merged(&template.bricks);
        self.patch.bricks = (next != *bricks).then_some(next);

        // Index only the bounded template. Shared colours and sizes can
        // affect existing layers outside the explicit list.
        let mut matches: HashMap<_, Option<(&Layer, bool)>> = template
            .layers
            .iter()
            .map(|layer| (layer.name.as_str(), None))
            .collect();
        for layer in layers {
            self.control.check()?;
            let target = matches.get_mut(layer.name.as_str());
            if (layer.locked || target.is_none())
                && self
                    .patch
                    .lines
                    .as_ref()
                    .is_some_and(|next| next.color(layer) != lines.color(layer))
            {
                return fail(
                    "layer_template",
                    "A line colour would affect a locked or unrelated layer.",
                );
            }
            let resized = self
                .patch
                .bricks
                .as_ref()
                .is_some_and(|next| inherited_change(layer, bricks, next));
            if resized && (layer.locked || target.is_none()) {
                return fail(
                    "layer_template",
                    "A brick size would affect a locked or unrelated layer.",
                );
            }
            if let Some(slot) = target {
                *slot = Some((layer, resized));
            }
        }
        let mut updated = 0;
        for row in &template.layers {
            self.control.check()?;
            if let Some((before, resized)) = matches[row.name.as_str()] {
                // Existing visibility, lock and print settings belong to
                // this document. A hidden layer may receive template styling.
                let mut after = row.clone();
                after.visible = before.visible;
                after.locked = before.locked;
                after.printable = before.printable;
                if before.name == DEFAULT_LAYER {
                    after.folder = None;
                }
                if &after == before {
                    if resized {
                        self.patch.brick_users.push(row.name.clone());
                        updated += 1;
                    }
                    continue;
                }
                if before.locked {
                    return fail(
                        "layer_template",
                        "Unlock the layers whose styles would change.",
                    );
                }
                self.record_layer(before.clone(), after)?;
                updated += 1;
            } else if row.writable() {
                self.patch.layers.push(row.clone());
            } else {
                // As with DefineLayer + SetLayerState, publication updates
                // the edit guard and undo clears it before removing the row.
                let mut initial = row.clone();
                initial.visible = true;
                initial.locked = false;
                self.patch.layers.push(initial.clone());
                self.record_layer(initial, row.clone())?;
            }
        }
        Ok(Outcome::LayerTemplateImported {
            added: self.patch.layers.len(),
            updated,
        })
    }
}
