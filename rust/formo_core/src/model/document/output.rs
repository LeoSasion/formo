// SPDX-License-Identifier: GPL-3.0-or-later
//! One encoded size limit for the open proof, CLI, MCP and desktop files.
use super::{
    display::{FileView, DESKTOP_VIEW_RESERVE},
    Document, Patch,
};
use crate::model::{data, hierarchy, Mesh, MAX_NATIVE_FILE_BYTES};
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

impl Patch {
    // A dry run exposes readable preview:N identities. Only their persisted
    // locations grow to a 32-byte simple UUID. Never inspect user payloads,
    // names or labels for lookalikes. Proofs and topology stamps are fixed width.
    pub(super) fn preview_id_growth(&self) -> usize {
        fn growth(id: &str) -> usize {
            if id.starts_with("preview:") {
                32usize.saturating_sub(id.len())
            } else {
                0
            }
        }
        let groups = hierarchy::walk(&self.created)
            .map(|row| growth(&row.object.id))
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
            for row in hierarchy::walk(&self.objects) {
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
        // An explicit removal cannot mix with another edit, reparent a
        // survivor or transfer a shared definition. Remaining proto numbers
        // can only decrease, proofs are fixed width, and planning protects
        // surviving curve IDs. The previous bound still covers the file.
        if patch.removal.is_some() {
            return self.fm_bound;
        }
        if patch.regroup.is_some()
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
        add(
            patch.materials.len()
                + patch.layers.len()
                + patch.layer_changes.len()
                + usize::from(patch.active_layer.is_some()),
            2048,
        );
        add(
            patch.plugin_data.len(),
            formo_api::MAX_DOCUMENT_DATA_BYTES + 1024,
        );
        // Includes escaped label text, both anchor paths and future room
        // for moving the endpoints. Opaque imported labels are never rebuilt.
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
