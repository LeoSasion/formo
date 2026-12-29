// SPDX-License-Identifier: GPL-3.0-or-later
//! Nested placements keep local geometry and explicit ownership. The public
//! object owns the pose. Container geometry is always measured in full,
//! and leaf-only mesh operations still require a leaf.
use super::geometry::{self, Orientation, Point};
use super::{Creation, Result};

pub(super) use crate::jsondoc::MAX_DEPTH;

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Pose {
    pub orientation: Orientation,
    pub origin: Point,
    // Transient only. Track unsnapped positions through an oblique
    // hierarchy, even when two opposite turns cancel the final tilt.
    pub exact_origin: Option<Point>,
}

impl Pose {
    pub fn read(matrix: &[f64; 16]) -> Result<Self> {
        Ok(Self {
            orientation: Orientation::read(matrix).ok_or_else(super::fm_input::unsupported)?,
            origin: geometry::point([matrix[12], matrix[13], matrix[14]])?,
            exact_origin: None,
        })
    }

    /// Compose from the root down, rounding at every level as in the workbench.
    pub fn child(self, local: Self) -> Result<Self> {
        let delta = self.orientation.apply(local.origin);
        let origin = geometry::translate_checked(
            self.origin,
            delta,
            self.orientation.offset_roundoff(local.origin),
        )?;
        let exact_origin = (self.exact_origin.is_some()
            || !self.orientation.aligned()
            || !local.orientation.aligned())
        .then(|| {
            let base = self.exact_origin.unwrap_or(self.origin);
            std::array::from_fn(|i| base[i] + delta[i])
        });
        if exact_origin.is_some_and(|expected| {
            (0..3).any(|i| (origin[i] - expected[i]).abs() >= geometry::DISPLAY_TOLERANCE_M)
        }) {
            return super::fail(
                "precision",
                "Use a local origin to preserve nested placements.",
            );
        }
        Ok(Self {
            orientation: self.orientation.after(local.orientation),
            origin,
            exact_origin,
        })
    }
}

#[derive(Clone, Debug)]
pub(super) struct Container {
    pub text: Option<super::text3d::Record>,
    pub terrain: Option<super::terrain::Display>,
    // Unlike a leaf's public prototype_id, this reference describes only
    // the mesh held directly by this container. It may be an empty mesh.
    pub source: Option<String>,
    pub children: Vec<Creation>,
}

/// A homogeneous group of siblings may travel as one placement record
/// and a sequence of IDs and local positions. Check all independent flags.
pub(super) fn uniform_series(rows: &[Creation]) -> Option<&formo_api::Object> {
    let first = &rows.first()?.object;
    first.prototype_id.as_ref()?;
    rows.iter()
        .all(|row| {
            let item = &row.object;
            row.mesh.is_none()
                && row.container.is_none()
                && item.translation.is_some()
                && item.material.is_none()
                && !item.hidden
                && !item.locked
                && item.prototype_id == first.prototype_id
                && item.name == first.name
                && item.layer == first.layer
                && item.rotation_z == first.rotation_z
                && item.mirrored == first.mirrored
                && item.instance_scale.is_none()
                && item.scale_factors.is_none()
                && item.drawing_axes.is_none()
                && item.frame == first.frame
        })
        .then_some(first)
}

/// Borrow the checked positions directly instead of building another
/// list of IDs and coordinates for each floor.
struct LocalPlacements<'a>(&'a [Creation]);

impl serde::Serialize for LocalPlacements<'_> {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        serializer.collect_seq(self.0.iter().map(|c| {
            (
                &c.object.id,
                c.object.translation.expect("checked placement"),
            )
        }))
    }
}

// This internal patch goes to the existing live group constructor only.
// FM and the public API have independent, unchanged representations.
impl serde::Serialize for Container {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut result = serializer.serialize_map(Some(1))?;
        if let Some(first) = uniform_series(&self.children).filter(|_| self.children.len() >= 8) {
            let positions = LocalPlacements(&self.children);
            result.serialize_entry(
                "placements",
                &(
                    &first.prototype_id,
                    &first.name,
                    &first.layer,
                    first.rotation_z,
                    first.mirrored,
                    first.frame,
                    positions,
                ),
            )?;
        } else {
            result.serialize_entry("children", &self.children)?;
        }
        result.end()
    }
}

impl Creation {
    pub(super) fn pose(&self) -> Pose {
        Pose {
            orientation: Orientation::from(&self.object),
            origin: self.object.translation.unwrap_or_default(),
            exact_origin: None,
        }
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

/// Same pre-order as walk. Only visit trusted placement trees which
/// already passed the depth and row limits at capture or construction.
pub(super) fn visit_mut(
    rows: &mut [Creation],
    root: bool,
    f: &mut impl FnMut(&mut Creation, bool) -> Result<()>,
) -> Result<()> {
    for row in rows {
        f(row, root)?;
        if let Some(tree) = &mut row.container {
            visit_mut(&mut tree.children, false, f)?;
        }
    }
    Ok(())
}

/// Local axes affect the drawing plane and inference only. Never replace
/// a placement used for mesh queries, child transforms or dimensions.
pub(super) fn drawing_frame(
    world: &formo_api::Placement,
    axes: &formo_api::Placement,
) -> formo_api::Placement {
    let basis = Orientation::from_rows(world.frame);
    let local = Orientation::from_rows(axes.frame);
    formo_api::Placement {
        origin: world.transform_point(axes.origin),
        frame: basis.after(local).rows(),
    }
}

impl From<Pose> for formo_api::Placement {
    fn from(pose: Pose) -> Self {
        Self {
            origin: pose.origin,
            frame: pose.orientation.linear(),
        }
    }
}

/// Borrow one level at a time. Navigating a path only needs sibling IDs.
/// Full metadata and transformation are read for the returned page alone.
pub(super) trait Node: Sized {
    fn labels(&self) -> Result<(Option<String>, Option<String>)>;
    fn uid(&self) -> Result<std::borrow::Cow<'_, str>>;
    fn transform(&self) -> Result<Pose>;
    fn count(&self) -> Result<usize>;
    fn at(&self, index: usize) -> Result<Self>;
    fn describe(&self, local: Pose, world: Pose) -> Result<formo_api::Child>;
}

impl Node for &Creation {
    fn labels(&self) -> Result<(Option<String>, Option<String>)> {
        Ok((self.object.layer.clone(), self.object.material.clone()))
    }

    fn uid(&self) -> Result<std::borrow::Cow<'_, str>> {
        Ok(self.object.id.as_str().into())
    }

    fn transform(&self) -> Result<Pose> {
        Ok(self.pose())
    }

    fn count(&self) -> Result<usize> {
        Ok(self.children().len())
    }

    fn at(&self, index: usize) -> Result<Self> {
        (*self).children().get(index).ok_or_else(missing)
    }

    fn describe(&self, local: Pose, world: Pose) -> Result<formo_api::Child> {
        let item = &self.object;
        Ok(formo_api::Child {
            id: item.id.clone(),
            name: item.name.clone(),
            component: self.source_id().is_some(),
            child_count: self.children().len(),
            layer: item.layer.clone(),
            material: item.material.clone(),
            hidden: item.hidden,
            locked: item.locked,
            scale_factors: item.scale_factors.clone(),
            instance_scale: item.instance_scale.clone(),
            drawing_axes: item.drawing_axes.clone(),
            local: local.into(),
            world: world.into(),
        })
    }
}

pub(super) fn missing() -> formo_api::Failure {
    formo_api::Failure::new("not_found", "No child with this ID at the requested level.")
}

pub(super) fn ambiguous() -> formo_api::Failure {
    formo_api::Failure::new(
        "ambiguous",
        "A child ID occurs more than once at this level.",
    )
}

pub(super) fn child<N: Node>(parent: &N, key: &str, count: usize) -> Result<N> {
    let mut found = None;
    for index in 0..count {
        let candidate = parent.at(index)?;
        if candidate.uid()? == key {
            if found.is_some() {
                return Err(ambiguous());
            }
            found = Some(candidate);
        }
    }
    found.ok_or_else(missing)
}

/// A resolved address borrows one host node. Every operation uses the
/// current root pose, even after an earlier edit in this recipe.
pub(super) struct Resolved<N> {
    pub node: N,
    pub local: Pose,
    pub world: Pose,
}

pub(super) fn resolve<N: Node>(
    mut parent: N,
    root: &formo_api::Object,
    path: &[String],
    budget: &mut usize,
    mut check: impl FnMut(&N) -> Result<()>,
    find: impl Fn(&N, &str, usize) -> Result<N>,
) -> Result<Resolved<N>> {
    let mut local = Pose::default();
    check(&parent)?;
    let mut world = match root.translation {
        Some(origin) => Pose {
            origin: geometry::point(origin)?,
            orientation: root.into(),
            exact_origin: None,
        },
        None => parent.transform()?,
    };
    for key in path {
        let count = super::batch::check_count(parent.count()?, *budget)?;
        *budget -= count;
        parent = find(&parent, key, count)?;
        check(&parent)?;
        local = parent.transform()?;
        world = world.child(local)?;
    }
    Ok(Resolved {
        node: parent,
        local,
        world,
    })
}

pub(super) fn page<N: Node>(
    parent: N,
    root: &formo_api::Object,
    path: &[String],
    offset: usize,
    limit: usize,
    budget: &mut usize,
) -> Result<(usize, Vec<formo_api::Child>)> {
    let Resolved {
        node: parent,
        world,
        ..
    } = resolve(parent, root, path, budget, |_| Ok(()), child)?;
    let total = parent.count()?;
    if path.len() == MAX_DEPTH && total != 0 {
        return super::fail("limit", "This group exceeds the supported nesting depth.");
    }
    let end = total.min(offset + limit);
    let mut items = Vec::with_capacity(end.saturating_sub(offset));
    for index in offset..end {
        let child = parent.at(index)?;
        let local = child.transform()?;
        let item = child.describe(local, world.child(local)?)?;
        let preview = root.id.starts_with("preview:") && item.id.starts_with("preview:child:");
        if !preview && !super::batch::valid_id(&item.id) {
            return super::fail("id", "A child has an unsupported object ID.");
        }
        items.push(item);
    }
    Ok((total, items))
}

/// A definition can have both a top-level editing handle and an embedded
/// use. The latter stays in the tree when the former is made unique.
#[derive(Clone, Debug)]
pub(super) struct Embedded {
    pub id: String,
    // Root positions can change when an unrelated placement is removed.
    pub root: String,
    pub original: String,
}

pub(super) type Shared = std::collections::HashMap<String, Embedded>;

/// A clip names a stable placement even if insertion changed the first
/// embedded occurrence. Keep the verified alias only during planning.
#[derive(Clone, Debug)]
pub(super) struct CopyLink {
    pub anchor: Embedded,
    pub visible: Option<String>,
    pub source: formo_api::Object,
    pub mesh: super::Mesh,
}

/// New shared definitions keep a second immutable handle in the first
/// embedded use so a later split never requires rewriting the subtree.
#[derive(Clone, Debug)]
pub(super) enum MountKind {
    // Add a root handle for a definition which already exists in a group.
    Expose(String),
    // The first nested occurrence can have a root peer or live entirely in groups.
    Create(Option<String>),
}

#[derive(Clone, Debug)]
pub(super) struct Mount {
    pub kind: MountKind,
    pub embedded: Embedded,
    pub mesh: super::Mesh,
}

/// Immutable definition handle, plus its current top-level editing
/// handle if one exists. Its mesh remains usable after an owner split.
#[derive(Clone, Debug)]
pub(super) struct Nested {
    pub mesh: super::Mesh,
    pub visible: Option<String>,
}

pub(super) type NestedMeshes = std::collections::HashMap<String, Nested>;

#[derive(Clone, Debug)]
pub(super) struct MemberFork {
    pub embedded: String,
    pub visible: Option<String>,
}

/// The shell holds no geometry. Its source lives on the container rather
/// than in the leaf mesh table. Retain only the UIDs whose source changes.
#[derive(Clone, Debug)]
pub(super) struct ContainerFork {
    pub target: String,
    pub before: String,
    pub reassigned: Vec<String>,
}

impl ContainerFork {
    pub(super) fn edits(first: bool, roots: usize, leaves: usize) -> usize {
        // Promoting the next owner changes every other link in the family.
        let affected = if first { roots } else { 1 };
        affected.saturating_mul(leaves.saturating_add(1))
    }
}

pub(super) struct MemberSource {
    pub embedded: String,
    pub visible: Option<String>,
    // The live host borrows its own indexed data when a projection is needed.
    pub mesh: Option<super::Mesh>,
}

/// Splitting the first top-level user transfers any link to the first
/// remaining peer, even if that peer is also split later in this batch.
#[derive(Clone, Debug)]
pub(super) struct Handoff {
    previous: String,
    next: Option<String>,
    detached: Option<Embedded>,
}

impl Handoff {
    pub fn new(previous: String, next: Option<String>) -> Self {
        Self {
            previous,
            next,
            detached: None,
        }
    }

    /// Look up an existing embedded use under its owner before staged
    /// splits. Only examine changed ownership, never copy the full registry.
    pub fn prior_owner<'a>(changes: &'a [Self], mut id: &'a str) -> Option<&'a str> {
        for change in changes.iter().rev() {
            if change.previous == id {
                return None;
            }
            if change.next.as_deref() == Some(id) {
                id = &change.previous;
            }
        }
        Some(id)
    }

    pub fn current_owner(changes: &[Self], mut owner: Option<String>) -> Option<String> {
        for change in changes {
            if owner.as_ref() == Some(&change.previous) {
                owner.clone_from(&change.next);
            }
        }
        owner
    }

    // A committed split can leave the original definition entirely inside
    // groups. Only apply() has verified and recorded that remaining handle.
    pub fn surviving_definition<'a>(&'a self, id: &'a str) -> Option<&'a str> {
        if self.previous != id {
            return Some(id);
        }
        self.next
            .as_deref()
            .or_else(|| self.detached.as_ref().map(|e| e.id.as_str()))
    }

    pub fn apply(&mut self, shared: &mut Shared, nested: &mut NestedMeshes) {
        if let Some(link) = shared.remove(&self.previous) {
            nested
                .get_mut(&link.id)
                .expect("embedded source")
                .visible
                .clone_from(&self.next);
            if let Some(next) = &self.next {
                shared.insert(next.clone(), link);
            } else {
                self.detached = Some(link);
            }
        }
    }

    pub fn undo(&mut self, shared: &mut Shared, nested: &mut NestedMeshes) {
        let link = match &self.next {
            Some(next) => shared.remove(next),
            None => self.detached.take(),
        };
        if let Some(link) = link {
            nested.get_mut(&link.id).expect("embedded source").visible =
                Some(self.previous.clone());
            shared.insert(self.previous.clone(), link);
        }
    }
}

/// FM declares the prototype at whichever handle is encountered first
/// in saved order. The regular placement API always uses the first
/// addressable leaf, independently of that order.
pub(super) struct FileTree<'a> {
    pub roots: &'a [Creation],
    /// Only for the input proof of older files with repeated, identical histories.
    pub repeated_history: bool,
    aliases: std::collections::HashMap<&'a str, &'a str>,
    curves: std::collections::HashMap<&'a str, &'a str>,
}

impl<'a> FileTree<'a> {
    pub fn new(
        roots: &'a [Creation],
        index: &std::collections::HashMap<String, usize>,
        shared: &'a Shared,
    ) -> Self {
        let mut aliases = std::collections::HashMap::with_capacity(shared.len());
        let mut curves = std::collections::HashMap::with_capacity(shared.len());
        for (visible, child) in shared {
            let (first, later) = if index[visible] < index[&child.root] {
                (visible, &child.id)
            } else {
                (&child.id, visible)
            };
            aliases.insert(later.as_str(), first.as_str());
            curves.insert(first.as_str(), child.original.as_str());
        }
        Self {
            roots,
            repeated_history: false,
            aliases,
            curves,
        }
    }

    pub fn owner(&self, id: &'a str) -> &'a str {
        self.aliases.get(id).copied().unwrap_or(id)
    }

    pub fn defines(&self, c: &Creation) -> bool {
        c.defines_mesh() && !self.aliases.contains_key(c.object.id.as_str())
    }

    pub fn curve_source(&self, id: &'a str) -> &'a str {
        self.curves.get(id).copied().unwrap_or(id)
    }
}

/// Visit every placement, including a container's own mesh. A local AABB
/// transformed once at the end would skip the workbench's per-level rounding.
pub(super) fn measure<N: Node>(
    root: N,
    mut pose: Pose,
    depth: usize,
    budget: &std::cell::Cell<usize>,
    mut local: impl FnMut(&N, Pose) -> Result<Option<geometry::Extent>>,
) -> Result<formo_api::Measurement> {
    fn visit<N: Node>(
        current: N,
        world: Pose,
        depth: usize,
        left: &std::cell::Cell<usize>,
        local: &mut impl FnMut(&N, Pose) -> Result<Option<geometry::Extent>>,
        total: &mut formo_api::Measurement,
    ) -> Result<()> {
        if depth > MAX_DEPTH || left.get() == 0 {
            return super::fail(
                "limit",
                "Measure up to 65536 placements and 32 child levels per batch.",
            );
        }
        left.set(left.get() - 1);
        let count = current.count()?;
        if let Some(bounds) = local(&current, world)? {
            let placed = world.placed(bounds)?;
            geometry::accumulate(total, placed)?;
        } else if count == 0 {
            return super::fail("geometry", "Every leaf must contain measurable geometry.");
        }
        for index in 0..count {
            let next = current.at(index)?;
            let pose = world.child(next.transform()?)?;
            visit(next, pose, depth + 1, left, local, total)?;
        }
        Ok(())
    }
    pose.origin = geometry::point(pose.origin)?;
    let mut total = geometry::empty_measurement();
    visit(root, pose, depth, budget, &mut local, &mut total)?;
    Ok(total)
}
