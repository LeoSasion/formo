// SPDX-License-Identifier: GPL-3.0-or-later
//! Merge a validated layer template in one native resource transaction.
use super::{fail, layer_folders, Batch, Failure, Host, Layer, Outcome, Result, DEFAULT_LAYER};
use crate::model::{layer_template::parse, lin};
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

impl<H: Host> Batch<'_, H> {
    pub(super) fn import_layer_template(&mut self, text: &str) -> Result<Outcome> {
        let host = self.host;
        let (Some((folders, layers)), Some((lines, _))) = (host.layer_tree(), host.line_types())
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

        // Index only the bounded template. A new built-in colour also
        // affects layers which already use that type without an override.
        let mut matches: HashMap<_, Option<&Layer>> = template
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
            if let Some(slot) = target {
                *slot = Some(layer);
            }
        }
        let mut updated = 0;
        for row in &template.layers {
            self.control.check()?;
            if let Some(before) = matches[row.name.as_str()] {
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
