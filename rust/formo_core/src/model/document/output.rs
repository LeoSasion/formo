// SPDX-License-Identifier: GPL-3.0-or-later
//! One encoded size limit for the open proof, CLI, MCP and desktop files.
use super::{
    display::{FileView, DESKTOP_VIEW_RESERVE},
    Document, Patch,
};
use crate::model::{data, fm_input::unsupported, hierarchy, Mesh, MAX_NATIVE_FILE_BYTES};
use std::io::{self, BufWriter, Write};

#[derive(Clone, Copy)]
pub(super) enum Encoding {
    Open { repeated_history: bool },
    Current,
    Pending,
}

pub(super) fn too_large() -> formo_api::Failure {
    formo_api::Failure::new("fm_size", "The encoded native document exceeds 64 MiB.")
}

struct Limited<W> {
    inner: W,
    limit: usize,
    written: usize,
}

impl<W: Write> Write for Limited<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.len() > self.limit - self.written {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        let n = self.inner.write(buf)?;
        self.written += n;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

/// Compare canonical native output against the unread input, one buffered
/// block at a time. Keep counting after a mismatch so the size limit wins.
struct NativeProof<'a>(Option<&'a [u8]>);

impl Write for NativeProof<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0 = self.0.and_then(|rest| rest.strip_prefix(buf));
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Patch {
    // A dry run exposes readable preview:N identities. Only their persisted
    // locations grow to a 32-byte simple UUID. Never inspect user payloads,
    // names or labels for lookalikes. Proofs and topology stamps are fixed width.
    pub(super) fn preview_id_growth(&self, curve_table: bool) -> usize {
        fn growth(id: &str) -> usize {
            if id.starts_with("preview:") {
                32usize.saturating_sub(id.len())
            } else {
                0
            }
        }
        let groups = hierarchy::walk(&self.created)
            .map(|row| {
                let extra = curve_table && row.mesh.as_ref().is_some_and(|m| m.has_rims());
                growth(&row.object.id) * (1 + usize::from(extra))
            })
            .sum::<usize>();
        let anchors = self
            .dimensions
            .iter()
            .flat_map(|row| row.path_ids())
            .map(|id| growth(id))
            .sum::<usize>();
        // Only Target::Ref can address an earlier creation in a schema.
        // Resolving it stores Target::Id. Member paths use existing IDs.
        let links = self
            .plugin_data
            .iter()
            .filter(|(key, _)| key.ends_with(data::SCHEMA_SUFFIX))
            .filter_map(|(_, value)| value.as_ref()?.get("objects")?.as_array())
            .flatten()
            .filter_map(|link| link.get("id")?.as_str())
            .map(growth)
            .sum::<usize>();
        groups + anchors + links
    }
}

impl Document {
    pub(super) fn verify_open(
        &self,
        bytes: &[u8],
        repeated_history: bool,
        limit: usize,
    ) -> crate::model::Result<usize> {
        let encode = |writer: &mut dyn Write| {
            self.write_bounded_snapshot(
                writer,
                Encoding::Open { repeated_history },
                &self.view,
                limit,
            )
            .map_err(|error| match error.kind() {
                io::ErrorKind::FileTooLarge => too_large(),
                _ => unsupported(),
            })
        };
        if self.workbench.is_some() {
            // Only Qt files may use equivalent numbers or a different key order.
            let mut encoded = Vec::with_capacity(bytes.len());
            let size = encode(&mut encoded)?;
            if encoded != bytes && !crate::jsondoc::proof::equivalent(bytes, &encoded) {
                return Err(unsupported());
            }
            Ok(size)
        } else {
            let mut proof = NativeProof(Some(bytes));
            let size = encode(&mut proof)?;
            if !matches!(proof.0, Some([])) {
                return Err(unsupported());
            }
            Ok(size)
        }
    }

    /// Hosts may request a smaller budget, never a file larger than the
    /// native reader accepts. Only publish the staged destination on success.
    pub fn write_fm_limited(&self, writer: impl Write, limit: usize) -> io::Result<usize> {
        self.write_bounded_snapshot(writer, Encoding::Current, &self.view, limit)
    }

    pub(super) fn write_bounded_snapshot(
        &self,
        writer: impl Write,
        mode: Encoding,
        view: &FileView,
        limit: usize,
    ) -> io::Result<usize> {
        let sink = Limited {
            inner: writer,
            limit: limit.min(MAX_NATIVE_FILE_BYTES),
            written: 0,
        };
        // Apply the cap to buffered blocks and large single strings. A
        // failed snapshot never needs to allocate the full oversized file.
        let mut writer = BufWriter::with_capacity(128 * 1024, sink);
        self.write_snapshot(&mut writer, mode, view)?;
        writer.flush()?;
        Ok(writer.get_ref().written)
    }

    // Editing a palette entry expands every copy of its three channels.
    // Reserve 3 * 24 bytes per possible stamp once per measured snapshot.
    // A group can also use a material without having its own local mesh.
    pub(super) fn reserve_stamps(&self, bytes: usize) -> usize {
        let mut stamps = self.materials.len();
        if stamps != 0 {
            for row in hierarchy::walk(&self.objects).chain(&self.kept) {
                stamps += usize::from(row.object.material.is_some());
                if let Some(attrs) = row.mesh.as_ref().and_then(Mesh::attributes) {
                    stamps += attrs.edges.len() + 2 * attrs.faces.len();
                }
            }
        }
        // Only coordinates, indices and proofs of existing dimensions can
        // change. Text, layers and the occurrence paths keep their lengths.
        bytes
            .saturating_add(stamps.saturating_mul(72))
            .saturating_add(self.dimensions.len().saturating_mul(1024))
    }

    /// Ordinary edits charge just the changed records. An overestimate can
    /// only trigger a count, never reject a transaction. Reordering the file
    /// definition table or reparenting a member can resize unrelated rows.
    pub(super) fn next_fm_bound(&self, patch: &Patch) -> usize {
        // A longer name may occur on every edge of every definition.
        // Appending a live definition can also widen every stored proto index.
        // Releasing a picture can grow the file even when the only object
        // change is a removal (a shared texture may need a new loose key).
        if self.curve_changes(patch) || patch.resource_rename.is_some()
            || patch.reference_images.is_some()
            || !self.kept.is_empty() && !patch.created.is_empty()
        {
            return usize::MAX;
        }
        // A whole removal may also discard guides but cannot reparent a
        // survivor or transfer a shared definition. Remaining proto numbers
        // can only decrease, proofs are fixed width, and planning protects
        // surviving curve IDs. The previous bound still covers the file.
        if patch.lines.is_some()
            || patch.bricks.is_some()
            || patch.patterns.is_some()
            || patch.removal.as_ref().is_some_and(|r| r.transfers_links())
        {
            return usize::MAX;
        }
        // Solid tools also remove operands, but their replacement groups can
        // be larger than all of the inputs combined.
        if patch.removal.is_some() && patch.created.is_empty() && !patch.erased_elements {
            return self.fm_bound;
        }
        if patch.member_property.is_some() || !patch.scene_visibility.roots.is_empty() || patch.scenes.is_some() || !patch.texture_changes.is_empty() || patch.site.is_some() || patch.replaced_group.is_some() || patch.member_edit.is_some() || patch.regroup.is_some() || patch.relocation.is_some() || patch.replacement.is_some() || patch.placed_template.is_some() || patch.piece_swap.is_some()
            || !patch.forks.is_empty()
            // A new extension or topology reference on a shared mesh
            // can also change the records of every untouched placement.
            || !patch.definitions.is_empty()
            || !patch.member_paths.is_empty()
            || !patch.mounts.is_empty()
            || patch.created.iter().any(|c| c.container.is_some())
            || (!patch.plugin_data.is_empty() && self.workbench.as_ref().is_some_and(|m| m.plain))
        {
            return usize::MAX;
        }
        // A top-level group has at most three printable 120-character
        // names, placement, identifiers and signature fields. Allow for
        // pretty printing and full-length colors even when currently short.
        let mut bound = self.fm_bound;
        let mut add = |count: usize, each: usize| {
            bound = bound.saturating_add(count.saturating_mul(each));
        };
        add(patch.created.len() + patch.edited.len(), 4096);
        if let Some(folders) = &patch.layer_folders {
            // A rename can change each direct child's parent spelling.
            add(folders.len() + 1, 2048);
        }
        add(
            patch.materials.len()
                + patch.layers.len()
                + patch.layer_changes.len()
                + usize::from(patch.north_deg.is_some())
                + usize::from(patch.active_layer.is_some()),
            2048,
        );
        add(
            patch.plugin_data.len(),
            formo_api::MAX_DOCUMENT_DATA_BYTES + 1024,
        );
        // Includes escaped label text, both anchor paths and future room
        // for moving the endpoints. Opaque imported labels are never rebuilt.
        if let Some(change) = &patch.leader {
            add(1, change.growth_bound());
        }
        if let Some(rows) = &patch.sections {
            add(rows.len() + 1, 4096);
        }
        add(patch.guides.len() + patch.guide_moves.len(), 2048);
        if let Some(edit) = &patch.dimension_edit {
            add(1, edit.growth_bound());
        }
        add(patch.dimensions.len(), 64 * 1024);
        for mesh in patch
            .created
            .iter()
            .filter_map(|c| c.mesh.as_ref())
            .chain(patch.geometry.values().map(|c| &c.after))
        {
            let local = mesh.local();
            // A regular primitive uses each edge in at most two rings.
            // Explicit graphs may be non-manifold, so count their corners.
            let corners = if mesh.is_explicit() {
                let wire = mesh.wire();
                wire.faces
                    .iter()
                    .chain(wire.holes.iter().flatten())
                    .map(Vec::len)
                    .sum()
            } else {
                local.edges * 2
            };
            add(local.edges + local.faces, 512);
            add(corners, 256);
            if let Some(rows) = mesh.attributes() {
                add(rows.edges.len() + rows.faces.len(), 3072);
            }
            if let Some(history) = mesh.history() {
                add(history.len(), 2048);
                for change in history.iter() {
                    add(change.relations.len(), 1024);
                    for relation in &change.relations {
                        add(relation.targets.len(), 128);
                    }
                }
            }
        }
        bound
    }

    pub(super) fn fm_budget(&self) -> usize {
        if self.window.is_some() {
            MAX_NATIVE_FILE_BYTES - DESKTOP_VIEW_RESERVE
        } else {
            MAX_NATIVE_FILE_BYTES
        }
    }

    pub(super) fn admit_fm(
        &self,
        bound: usize,
        budget: usize,
        growth: usize,
    ) -> crate::model::Result<usize> {
        if bound <= budget {
            return Ok(bound);
        }
        // In desktop sessions charge the model alone, including when
        // reopening a file that already contains the saved pane records.
        let blank = FileView::default();
        let desktop = budget < MAX_NATIVE_FILE_BYTES;
        let view = if desktop { &blank } else { &self.view };
        let bytes = self
            .write_bounded_snapshot(
                io::sink(),
                Encoding::Pending,
                view,
                budget.saturating_sub(growth),
            )
            .map_err(|error| match error.kind() {
                io::ErrorKind::FileTooLarge if desktop => formo_api::Failure::new(
                    "fm_view_size",
                    "Reserve 16 KiB of the 64 MiB native file for desktop cameras and panes.",
                ),
                io::ErrorKind::FileTooLarge => too_large(),
                _ => formo_api::Failure::new("document", "Cannot encode this document."),
            })?;
        Ok(self.reserve_stamps(bytes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_size_error_takes_priority_over_an_earlier_mismatch() {
        let mut doc = Document::default();
        for i in 0..3 {
            doc.plugin_data.insert(
                format!("formo.plugin.v1/test.p{i}"),
                serde_json::Value::String("x".repeat(48 * 1024)),
            );
        }
        let mut bytes = doc.export_fm();
        let size = bytes.len();
        assert!(size > 128 * 1024);
        assert_eq!(doc.verify_open(&bytes, false, size).unwrap(), size);
        let short = doc.verify_open(&bytes[..size - 1], false, size).unwrap_err();
        assert_eq!(short.code, "unsupported_document");
        bytes[0] = b' ';
        let error = doc.verify_open(&bytes, false, size - 1).unwrap_err();
        assert_eq!(error.code, "fm_size");
        let error = doc.verify_open(&bytes, false, size).unwrap_err();
        assert_eq!(error.code, "unsupported_document");
    }

    #[test]
    fn split_solids_charges_replacements_after_reopen() {
        use crate::model::Access;
        use serde_json::{Value, json};

        let apply = |doc: &mut Document, steps: Value| {
            let request = json!({"version":1,"action":"apply","unit":"mm",
                "base":doc.status().revision,"steps":steps});
            let reply = doc.execute_json(
                Access { remove: true, ..Access::OWNER },
                &serde_json::to_vec(&request).unwrap(),
            );
            assert!(reply.ok, "{:?}", reply.error);
            reply.events[0].changes.created.clone()
        };
        let mut doc = Document::default();
        let boxes = apply(
            &mut doc,
            json!([
                {"op":"box","size":[2000,2000,2000]},
                {"op":"box","size":[2000,2000,2000],"origin":[1000,1000,1000]}
            ]),
        );
        let mut ids = Vec::new();
        for id in boxes {
            ids.extend(apply(
                &mut doc,
                json!([{"op":"group_objects","ids":[id],"name":"Solid"}]),
            ));
        }
        let mut doc = Document::from_fm(&doc.export_fm()).unwrap();
        let before = doc.fm_bound;
        apply(
            &mut doc,
            json!([{"op":"solid_tools","operation":"split","ids":ids}]),
        );
        let size = doc.export_fm().len();
        assert!(size > before);
        assert!(doc.fm_bound >= size);
    }

    #[test]
    fn view_and_model_are_charged_to_one_snapshot() {
        let doc = Document::default();
        let view: FileView = serde_json::from_value(serde_json::json!({
            "views":{"layout":"single","columns":0.5,"rows":[0.5,0.5],"panes":[null,
                {"locked":true,"camera":{"target":[7.125,4.0,3.],
                    "distance":8.0,"yaw":1.5,"pitch":0.625,
                    "fov_deg":48.0,"perspective":false}},null,null]}
        }))
        .unwrap();
        let mut bytes = Vec::new();
        doc.write_fm_with_view(&mut bytes, &view).unwrap();
        let size = bytes.len();
        assert!(size > doc.export_fm().len());
        let mut limited = Vec::new();
        let error = doc
            .write_bounded_snapshot(&mut limited, Encoding::Current, &view, size - 1)
            .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::FileTooLarge);
        assert!(limited.len() < size);
        assert_eq!(
            doc.write_bounded_snapshot(io::sink(), Encoding::Current, &view, size)
                .unwrap(),
            size
        );
        assert_eq!(Document::from_fm(&bytes).unwrap().export_fm(), bytes);
    }
}
