// SPDX-License-Identifier: GPL-3.0-or-later
//! Nested placements keep local geometry and explicit ownership. The public
//! object of a container has no leaf transform: leaf operations cannot
//! accidentally drop its children or transform the parent's mesh alone.
use super::geometry::{self, Orientation, Point};
use super::{Creation, Result};

pub(super) const MAX_DEPTH: usize = 32;

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Pose {
    pub orientation: Orientation,
    pub origin: Point,
}

impl Pose {
    pub fn read(matrix: &[f64; 16]) -> Result<Self> {
        Ok(Self {
            orientation: Orientation::read(matrix).ok_or_else(super::fm_input::unsupported)?,
            origin: geometry::point([matrix[12], matrix[13], matrix[14]])?,
        })
    }

    /// Compose from the root down, rounding at every level as in the workbench.
    pub fn child(self, local: Self) -> Result<Self> {
        Ok(Self {
            orientation: self.orientation.after(local.orientation),
            origin: geometry::translate(self.origin, self.orientation.apply(local.origin))?,
        })
    }
}

#[derive(Clone, Debug)]
pub(super) struct Container {
    pub local: Pose,
    // Unlike a leaf's public prototype_id, this reference describes only
    // the mesh held directly by this container. It may be an empty mesh.
    pub source: Option<String>,
    pub children: Vec<Creation>,
}

impl Creation {
    pub(super) fn pose(&self) -> Pose {
        self.container.as_ref().map_or_else(
            || Pose {
                orientation: Orientation::from(&self.object),
                origin: self.object.translation.unwrap_or_default(),
            },
            |node| node.local,
        )
    }

    pub(super) fn source_id(&self) -> Option<&str> {
        match &self.container {
            Some(node) => node.source.as_deref(),
            None => self.object.prototype_id.as_deref(),
        }
    }

    pub(super) fn defines_mesh(&self) -> bool {
        self.mesh.is_some()
            || (self.container.is_some() && self.source_id().is_none_or(|id| id == self.object.id))
    }

    pub(super) fn children(&self) -> &[Self] {
        self.container.as_ref().map_or(&[], |node| &node.children)
    }
}

/// File definitions follow depth-first placement order. Never expand
/// instances into vertices or duplicate records just to serialize them.
pub(super) fn walk(roots: &[Creation]) -> impl Iterator<Item = &Creation> + Clone {
    let mut level = roots.iter();
    let mut parents = Vec::new();
    std::iter::from_fn(move || loop {
        if let Some(item) = level.next() {
            if let Some(node) = &item.container {
                parents.push(std::mem::replace(&mut level, node.children.iter()));
            }
            return Some(item);
        }
        level = parents.pop()?;
    })
}
