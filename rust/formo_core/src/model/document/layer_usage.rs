// SPDX-License-Identifier: GPL-3.0-or-later
use super::{Document, ResourceKind, DEFAULT_LAYER};
use crate::model::hierarchy;
use std::collections::HashSet;

/// Document-wide layer references, independent of visibility and edit scope.
#[derive(Debug, Default, Clone)]
pub struct LayerUsage {
    /// The default layer plus all layers carried by model entities.
    pub used: HashSet<String>,
    /// Layers explicitly hidden in a saved view. May overlap with `used`.
    pub held: HashSet<String>,
}

impl Document {
    /// Read the live document, including retained definitions with no instances.
    /// An empty drawing layer is not in use just because it is active or locked.
    pub fn layer_usage(&self) -> LayerUsage {
        let mut used = HashSet::from([DEFAULT_LAYER]);
        let mut attributes = HashSet::new();
        let mut pictures = HashSet::new();
        for row in hierarchy::walk(&self.objects).chain(&self.kept) {
            used.extend(row.object.layer.as_deref());
            let Some(mesh) = &row.mesh else { continue };
            // The nested and top-level handles can share immutable tables.
            // Their addresses are valid only for this borrow of the document.
            if let Some(table) = mesh
                .attributes()
                .filter(|a| attributes.insert(std::ptr::from_ref(*a)))
            {
                used.extend(ResourceKind::Layer.references(table).map(|(name, _)| name));
            }
            if let Some(images) = mesh
                .pictures()
                .filter(|p| pictures.insert(std::ptr::from_ref(*p)))
            {
                used.extend(images.iter().map(|image| image.layer.as_str()));
            }
        }
        used.extend(self.dimensions.iter().filter_map(|d| d.layer.as_deref()));
        used.extend(self.labels.iter().filter_map(|l| l.layer.as_deref()));
        used.extend(self.guides.iter().filter_map(|g| g.layer.as_deref()));
        used.extend(self.sections.iter().filter_map(|s| s.layer.as_deref()));
        used.extend(
            self.reference_images
                .iter()
                .map(|image| image.layer.as_str()),
        );

        let held: HashSet<_> = self
            .scenes
            .views
            .iter()
            .flat_map(|view| view.hidden_layers())
            .map(String::as_str)
            .collect();
        LayerUsage {
            used: used.into_iter().map(str::to_owned).collect(),
            held: held.into_iter().map(str::to_owned).collect(),
        }
    }
}
