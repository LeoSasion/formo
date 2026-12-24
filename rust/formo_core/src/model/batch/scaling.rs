// SPDX-License-Identifier: GPL-3.0-or-later
//! Absolute factors describe geometry already stored in the model. A group
//! changes all its independent descendants in one isolated transaction.
use super::super::{
    geometry::{self, precise_point},
    hierarchy::{self, Pose},
};
use super::{
    fail, Batch, Creation, GeometryEdit, Host, Object, Outcome, Point, Result, ScalePivot, Target,
};
use formo_api::{Frame, Placement};
use std::array::from_fn;

fn product(p: Point, factors: Point) -> Point {
    from_fn(|i| p[i] * factors[i])
}

fn valid(factors: Point) -> Result<()> {
    if factors.iter().all(|x| x.is_finite() && *x > 0.) {
        Ok(())
    } else {
        fail("scale", "Supply three positive, finite scale factors.")
    }
}

fn current(object: &Object) -> Point {
    object.scale_factors.as_deref().copied().unwrap_or([1.; 3])
}

// A child direction can span several axes only when those axes receive
// exactly the same factor. Never discard the small component of a tilt.
pub(in crate::model) fn in_child(frame: Frame, factors: Point) -> Result<Point> {
    let mut out = [0.; 3];
    for (j, column) in frame.transposed().0.iter().enumerate() {
        for i in 0..3 {
            if column[i] != 0. {
                if out[j] != 0. && out[j] != factors[i] {
                    return fail(
                        "shear",
                        "Use equal factors along the axes mixed by this rotation.",
                    );
                }
                out[j] = factors[i];
            }
        }
    }
    Ok(out)
}

pub(super) fn reframe(object: &mut Object, axes: Frame) -> Result<()> {
    if let Some(scale) = object.instance_scale.as_deref() {
        in_child(axes,*scale)?;
    }
    if let Some(factors) = object.scale_factors.as_deref_mut() {
        let local = match &object.drawing_axes {
            Some(a) => in_child(a.frame.transposed(), *factors)?,
            None => *factors,
        };
        *factors = in_child(axes, local)?;
    }
    Ok(())
}

fn scale_origin(object: &mut Object, factors: Point) -> Result<()> {
    if let Some(axes) = &mut object.drawing_axes {
        axes.origin = product(axes.origin, factors);
        precise_point(axes.origin, "The scaled drawing origin loses precision.")?;
    }
    Ok(())
}

pub(super) fn record(object: &mut Object, applied: Point, absolute: Option<Point>) -> Result<()> {
    scale_origin(object, applied)?;
    let old = current(object);
    let mut next = product(old, applied);
    if let Some(target) = absolute {
        for i in 0..3 {
            if applied[i] != 1. {
                next[i] = target[i];
            }
        }
    }
    valid(next)?;
    object.scale_factors = (next != [1.; 3]).then(|| Box::new(next));
    Ok(())
}

fn absolute_factors(object: &mut Object, ratio: Point, factors: Point) {
    let old = current(object);
    let absolute: Point = from_fn(|i| if ratio[i] == 1. { old[i] } else { factors[i] });
    object.scale_factors = (absolute != [1.; 3]).then(|| Box::new(absolute));
}

fn at([lo, hi]: [Point; 2], anchor: Point) -> Point {
    from_fn(|i| lo[i] + anchor[i] * (hi[i] - lo[i]))
}

type Coordinate = [u32; 3];
type Controls = std::collections::HashMap<Coordinate, Coordinate>;

struct Resize {
    frame: Placement,
    pivot: Point,
    factors: Point,
    original: Controls,
    stored: Controls,
}

impl Resize {
    // Each mesh checks its own topology. Also prove the correspondence of
    // coincident vertices across members at file/display precision.
    fn verify_point(&mut self, original: Point, stored: Point) -> Result<()> {
        let expected = self.map(original);
        let shown = geometry::point(stored)?;
        let key = |p: Point| p.map(|x| if x == 0. { 0 } else { (x as f32).to_bits() });
        let (src, dst) = (key(original), key(shown));
        if (0..3).any(|i| (expected[i] - shown[i]).abs() >= geometry::DISPLAY_TOLERANCE_M)
            || self.original.insert(src, dst).is_some_and(|v| v != dst)
            || self.stored.insert(dst, src).is_some_and(|v| v != src)
        {
            return fail(
                "precision",
                "Cannot preserve the group member positions at file precision.",
            );
        }
        Ok(())
    }

    fn map(&self, point: Point) -> Point {
        let relative = self
            .frame
            .frame
            .transposed()
            .apply(from_fn(|i| point[i] - self.pivot[i]));
        let scaled = self.frame.frame.apply(product(relative, self.factors));
        from_fn(|i| self.pivot[i] + scaled[i])
    }
}

impl<H: Host> Batch<'_, H> {
    pub(super) fn scale_exact(
        &mut self,
        target: Target,
        factors: Point,
        anchor: Option<Point>,
        pivot: Option<Point>,
    ) -> Result<Outcome> {
        valid(factors)?;
        if pivot.is_some() && anchor.is_some()
            || anchor.is_some_and(|a| a.iter().any(|v| !(0.0..=1.0).contains(v)))
        {
            return fail(
                "scale",
                "Use either one world pivot or local bounds fractions in [0, 1].",
            );
        }
        let object = self.writable(target.clone())?;
        let old = current(&object);
        let mut ratio = from_fn(|i| factors[i] / old[i]);
        valid(ratio)?;
        if let Some(owner) = object.prototype_id.as_deref() {
            if object.child_count != 0 {
                return fail("shared_geometry", "Select a leaf component.");
            }
            let mut shared = owner != object.id
                || object.instance_scale.is_some()
                || self.host.has_nested_instances(owner)
                || self.patch.created.iter().any(|c| {
                    c.object.id != owner && c.object.prototype_id.as_deref() == Some(owner)
                });
            if !shared {
                let filter = formo_api::ObjectFilter {
                    instances_of: Some(target.clone()),
                    ..Default::default()
                };
                let count = self.host.scan(self.scan_budget, &filter, 0, |row| {
                    shared |= row.id != owner && row.prototype_id == Some(owner);
                    Ok(())
                })?;
                self.scan_budget -= count;
            }
            if shared {
                return self.scale_instance(object, factors, anchor, pivot);
            }
            self.writable_family(target, 1)?;
            let row = self.host.scale_group(owner)?;
            let mut mesh = row.mesh.clone().ok_or_else(hierarchy::missing)?;
            self.check_mesh_labels(&mesh)?;
            let vertices = mesh.local().vertices;
            if vertices > self.segments_left as usize {
                return fail("limit", super::GEOMETRY_LIMIT);
            }
            self.segments_left -= vertices as u32;
            let pose = Placement::from(row.pose());
            let mut local = ratio;
            let mut fixed = ScalePivot::LocalOrigin;
            if let Some(axes) = object.drawing_axes.as_deref() {
                local = in_child(axes.frame.transposed(), ratio)?;
                fixed = ScalePivot::World(pose.transform_point(axes.origin));
            }
            if let Some(p) = pivot {
                fixed = ScalePivot::World(p);
            }
            if let Some(a) = anchor {
                if let Some(axes) = object.drawing_axes.as_deref() {
                    let mut bounds = [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]];
                    for &p in mesh.wire().points.iter() {
                        geometry::extend_scale_bounds(&mut bounds, axes.local_point(p));
                    }
                    fixed = ScalePivot::World(
                        pose.transform_point(axes.transform_point(at(bounds, a))),
                    );
                } else {
                    fixed = ScalePivot::Anchor(a);
                }
            }
            let (origin, applied) = mesh.scale_local(
                (&self.host.context().namespace, &object),
                local,
                fixed,
                (&mut self.topology_left, &mut self.attribute_bytes),
            )?;
            let mut after = object.clone();
            after.translation = Some(origin);
            let effective = match after.drawing_axes.as_deref() {
                Some(a) => in_child(a.frame, applied)?,
                None => applied,
            };
            scale_origin(&mut after, applied)?;
            absolute_factors(&mut after, effective, factors);
            self.replace_definition(vec![object.clone()], mesh)?;
            self.update(object, after.clone(), false);
            return Ok(Outcome::Object { object: after });
        }
        let anchor = anchor.unwrap_or([0.5; 3]);
        if object.child_count == 0 {
            let fixed = pivot.map_or(ScalePivot::Anchor(anchor), ScalePivot::World);
            return self.edit_geometry(target, GeometryEdit::Scale(ratio, fixed, Some(factors)));
        }

        let root = self.host.scale_group(&object.id)?;
        if root.source_id().is_some() || root.mesh.is_some() {
            return fail(
                "placement",
                "Choose an independent group without its own mesh.",
            );
        }
        let pose = root.pose();
        let frame = object.drawing_axes.as_deref().map_or_else(
            || pose.into(),
            |a| hierarchy::drawing_frame(&pose.into(), a),
        );
        let mut bounds = [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]];
        self.measure_group(root, pose, &frame, &mut bounds)?;
        let [lo, hi] = bounds;
        for i in 0..3 {
            if hi[i] == lo[i] {
                ratio[i] = 1.;
            }
        }
        if ratio == [1.; 3] {
            return fail("unchanged", "Scale a nonzero extent.");
        }
        let pivot = pivot.unwrap_or_else(|| frame.transform_point(at(bounds, anchor)));
        precise_point(pivot, "Choose a pivot that can be displayed precisely.")?;
        let mut change = Resize {
            frame,
            pivot,
            factors: ratio,
            original: Controls::new(),
            stored: Controls::new(),
        };
        let local = match object.drawing_axes.as_deref() {
            None => ratio,
            Some(a) => in_child(a.frame.transposed(), ratio)?,
        };
        let mut after = object.clone();
        let origin = precise_point(
            change.map(pose.origin),
            "Cannot preserve the group's fixed point.",
        )?;
        after.translation = Some(origin);
        let next = Pose { origin, ..pose };
        let mut container = root.container.clone().ok_or_else(hierarchy::missing)?;
        for child in &mut container.children {
            self.resize_member(child, pose, next, local, &mut change)?;
        }
        scale_origin(&mut after, local)?;
        absolute_factors(&mut after, ratio, factors);
        self.patch.replaced_group = Some(container);
        self.update(object, after.clone(), false);
        Ok(Outcome::Object { object: after })
    }

    // A component can appear in several places. Change just this occurrence;
    // never rewrite the prototype to simulate a placement transform.
    fn scale_instance(
        &mut self,
        object: Object,
        factors: Point,
        anchor: Option<Point>,
        pivot: Option<Point>,
    ) -> Result<Outcome> {
        self.reserve_edits(1)?;
        let owner = object
            .prototype_id
            .as_ref()
            .ok_or_else(hierarchy::missing)?;
        let source = self.patch.forks.sources.get(owner).unwrap_or(owner);
        let mesh = match self
            .patch
            .definitions
            .get(owner)
            .or_else(|| self.staged_mesh(source))
        {
            Some(mesh) => mesh.clone(),
            None => self
                .host
                .scale_group(source)?
                .mesh
                .clone()
                .ok_or_else(hierarchy::missing)?,
        };
        self.check_mesh_labels(&mesh)?;
        let n = mesh.local().vertices;
        if n > self.segments_left as usize {
            return fail("limit", super::GEOMETRY_LIMIT);
        }
        self.segments_left -= n as u32;
        let base = current(&object);
        let requested = from_fn(|i| factors[i] / base[i]);
        let axes = object.drawing_axes.as_deref();
        let mut scale = match axes {
            Some(a) => in_child(a.frame.transposed(), requested)?,
            None => requested,
        };
        let old = object.instance_scale.as_deref().copied().unwrap_or([1.; 3]);
        let wire = mesh.wire();
        for i in 0..3 {
            if wire.bounds[0][i] == wire.bounds[1][i] {
                scale[i] = old[i];
            }
        }
        if let Some(a) = axes {
            in_child(a.frame, scale)?;
        }
        if scale == old {
            return fail("unchanged", "Scale a nonzero extent.");
        }
        if !scale.iter().all(|v| (1e-9..=1e7).contains(v)) {
            return fail("scale", "Use positive component factors in range.");
        }
        let ratio = from_fn(|i| scale[i] / old[i]);
        let pose = Placement {
            frame: geometry::Orientation::from(&object).rows(),
            origin: object.translation.ok_or_else(hierarchy::missing)?,
        };
        let fixed = if let Some(p) = pivot {
            precise_point(p, "Choose a pivot that can be displayed precisely.")?;
            pose.local_point(p)
        } else if let Some(a) = anchor {
            if let Some(axes) = axes {
                let mut bounds = [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]];
                for &p in &wire.points {
                    geometry::extend_scale_bounds(&mut bounds, axes.local_point(product(p, old)));
                }
                axes.transform_point(at(bounds, a))
            } else {
                product(at(wire.bounds, a), old)
            }
        } else {
            axes.map_or([0.; 3], |a| product(a.origin, old))
        };
        let mut after = object.clone();
        let exact = pose.transform_point(from_fn(|i| fixed[i] * (1. - ratio[i])));
        let origin = precise_point(exact, "Cannot keep the component pivot at this scale.")?;
        after.translation = Some(origin);
        after.instance_scale = (scale != [1.; 3]).then(|| Box::new(scale));
        let orientation = geometry::Orientation::from(&after);
        Pose {
            origin,
            orientation,
            exact_origin: Some(exact),
        }
        .placed(mesh.extent())?;
        let mut change = Resize {
            pivot: pose.transform_point(fixed),
            frame: pose.clone(),
            factors: ratio,
            original: Controls::new(),
            stored: Controls::new(),
        };
        let next = Placement {
            origin,
            frame: orientation.linear(),
        };
        for &p in &wire.points {
            change.verify_point(
                pose.transform_point(product(p, old)),
                next.transform_point(p),
            )?;
        }
        self.update(object, after.clone(), false);
        Ok(Outcome::Object { object: after })
    }

    fn measure_group(
        &mut self,
        row: &Creation,
        pose: Pose,
        frame: &Placement,
        bounds: &mut [Point; 2],
    ) -> Result<()> {
        self.control.check()?;
        self.reserve_edits(1)?;
        if row.source_id().is_some() || row.mesh.is_some() && row.container.is_some() {
            return fail(
                "shared_geometry",
                "Keep shared definitions and mixed containers unchanged.",
            );
        }
        if !self.allowed(&(&row.object).into()) {
            return fail("locked", "The group contains a locked or hidden member.");
        }
        if let Some(mesh) = &row.mesh {
            self.check_mesh_labels(mesh)?;
            let count = mesh.local().vertices;
            if count > self.segments_left as usize {
                return fail("limit", super::GEOMETRY_LIMIT);
            }
            self.segments_left -= count as u32;
            let world = Placement::from(pose);
            for &p in &mesh.wire().points {
                let local = frame.local_point(world.transform_point(p));
                geometry::extend_scale_bounds(bounds, local);
            }
        } else if row.children().is_empty() {
            return Err(hierarchy::missing());
        }
        for child in row.children() {
            self.measure_group(child, pose.child(child.pose())?, frame, bounds)?;
        }
        Ok(())
    }

    fn resize_member(
        &mut self,
        row: &mut Creation,
        old_parent: Pose,
        new_parent: Pose,
        factors: Point,
        change: &mut Resize,
    ) -> Result<()> {
        self.control.check()?;
        let pose = row.pose();
        let old = old_parent.child(pose)?;
        let local = in_child(pose.orientation.rows(), factors)?;
        // A flat leaf has no extent to stretch on its normal. If the plane
        // is offset from its local zero, that offset must still follow the
        // group, so carry its change in the placement.
        let mut offset = [0.; 3];
        if let Some(mesh) = &row.mesh {
            let [lo, hi] = mesh.wire().bounds;
            for i in 0..3 {
                if lo[i] == hi[i] {
                    offset[i] = lo[i] * (local[i] - 1.);
                }
            }
        }
        let delta = pose.orientation.apply(offset);
        let origin = precise_point(
            from_fn(|i| pose.origin[i] * factors[i] + delta[i]),
            "Cannot keep this member's origin.",
        )?;
        let next = new_parent.child(Pose { origin, ..pose })?;
        if let Some(mesh) = &mut row.mesh {
            let before = mesh.shared_wire();
            if (0..3).any(|i| local[i] != 1. && before.bounds[0][i] != before.bounds[1][i]) {
                mesh.scale_local(
                    (&self.host.context().namespace, &row.object),
                    local,
                    ScalePivot::LocalOrigin,
                    (&mut self.topology_left, &mut self.attribute_bytes),
                )?;
            }
            next.placed(mesh.extent())?;
            let source = Placement::from(old);
            let dest = Placement::from(next);
            for (&a, &b) in before.points.iter().zip(mesh.wire().points.iter()) {
                change.verify_point(source.transform_point(a), dest.transform_point(b))?;
            }
        }
        if let Some(group) = &mut row.container {
            for child in &mut group.children {
                self.resize_member(child, old, next, local, change)?;
            }
        }
        scale_origin(&mut row.object, local)?;
        if let Some(axes) = &mut row.object.drawing_axes {
            axes.origin = from_fn(|i| axes.origin[i] - offset[i]);
            precise_point(
                axes.origin,
                "The drawing origin cannot be stored precisely.",
            )?;
        }
        row.object.translation = Some(origin);
        Ok(())
    }
}
