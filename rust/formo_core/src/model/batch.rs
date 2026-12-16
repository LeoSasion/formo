// SPDX-License-Identifier: GPL-3.0-or-later
use super::geometry::{pivoted, placed, point, translate, Point};
use super::{fail, Creation, Edit, Host, Mesh, Patch, Result};
use formo_api::{
    ActiveLayerChange, Failure, Layer, Material, Measurement, Object, ObjectFilter, Outcome, Step,
    Target, DEFAULT_LAYER, MAX_PAGE,
};
use std::collections::HashMap;
use uuid::Uuid;

/// Borrowed filter inputs. Fields outside the filter may be absent.
pub(super) struct Candidate<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub layer: Option<&'a str>,
    pub material: Option<&'a str>,
    pub editable: bool,
    pub prototype_id: Option<&'a str>,
    pub complete: Option<&'a Object>,
}

impl<'a> From<&'a Object> for Candidate<'a> {
    fn from(o: &'a Object) -> Self {
        Self {
            id: &o.id,
            name: &o.name,
            layer: o.layer.as_deref(),
            material: o.material.as_deref(),
            editable: o.editable,
            prototype_id: o.prototype_id.as_deref(),
            complete: Some(o),
        }
    }
}

pub(super) fn check_count(count: usize, budget: usize) -> Result<usize> {
    if count > budget {
        return fail("limit", "Search at most 65536 group records per recipe.");
    }
    Ok(count)
}

/// Only touched records live in the overlay. Creation order is preserved
/// through pagination, file export, rollback and history replay.
pub(super) struct Batch<'a, H> {
    host: &'a H,
    scale: f64,
    dry_run: bool,
    aliases: HashMap<String, String>,
    patch: Patch,
    measurements: HashMap<String, Measurement>,
    page_budget: usize,
    scan_budget: usize,
    segments_left: u32,
    exported: bool,
    analysis: super::analysis::Cache,
}

pub(super) fn name(value: String) -> Result<String> {
    if value.trim().is_empty() || value.chars().count() > 120 || value.chars().any(char::is_control)
    {
        return fail(
            "name",
            "Use a nonempty name of at most 120 printable characters.",
        );
    }
    Ok(value)
}

pub(super) fn layer_label(name: &str) -> Option<String> {
    (name != DEFAULT_LAYER).then(|| name.to_owned())
}

fn merge_page<T>(
    offset: usize,
    limit: usize,
    (total, mut items): (usize, Vec<T>),
    added: usize,
    records: impl Iterator<Item = T>,
) -> (usize, Vec<T>) {
    items.extend(
        records
            .skip(offset.saturating_sub(total))
            .take(limit - items.len()),
    );
    (total + added, items)
}

impl<'a, H: Host> Batch<'a, H> {
    pub fn new(host: &'a H, scale: f64, dry_run: bool) -> Self {
        Self {
            host,
            scale,
            dry_run,
            aliases: HashMap::new(),
            patch: Patch::default(),
            measurements: HashMap::new(),
            page_budget: 1024,
            scan_budget: 65536,
            segments_left: 8192,
            exported: false,
            analysis: Default::default(),
        }
    }

    pub fn finish(self) -> Patch {
        self.patch
    }

    fn id(&self, target: Target) -> Result<String> {
        match target {
            Target::Id { id }
                if !id.is_empty() && id.len() <= 256 && !id.starts_with("preview:") =>
            {
                Ok(id)
            }
            Target::Id { .. } => fail("id", "Use an object ID from the current document."),
            Target::Ref { alias } => self.aliases.get(&alias).cloned().ok_or_else(|| {
                Failure::new(
                    "unknown_ref",
                    "Reference must name an earlier creation or unique lookup in this recipe.",
                )
            }),
        }
    }

    fn creation(&self, id: &str) -> Option<&Creation> {
        self.patch.created.iter().find(|c| c.object.id == id)
    }

    fn edited(&self, id: &str) -> Option<&Object> {
        self.patch
            .edited
            .iter()
            .find(|e| e.after.id == id)
            .map(|e| &e.after)
    }

    fn read(&self, target: Target) -> Result<Object> {
        self.by_id(&self.id(target)?)
    }

    fn by_id(&self, id: &str) -> Result<Object> {
        if let Some(record) = self.creation(id) {
            return Ok(record.object.clone());
        }
        if let Some(object) = self.edited(id) {
            return Ok(object.clone());
        }
        self.host
            .object(id)?
            .ok_or_else(|| Failure::new("not_found", "No such top-level group."))
    }

    fn writable(&self, target: Target) -> Result<Object> {
        let object = self.read(target)?;
        if !object.editable {
            return fail(
                "locked",
                "The group or its layer is hidden, locked or protected.",
            );
        }
        Ok(object)
    }

    fn update(&mut self, before: Object, after: Object, repaint: bool) -> Outcome {
        if let Some(record) = self
            .patch
            .created
            .iter_mut()
            .find(|c| c.object.id == after.id)
        {
            record.object = after.clone();
        } else if let Some(edit) = self
            .patch
            .edited
            .iter_mut()
            .find(|e| e.after.id == after.id)
        {
            edit.after = after.clone();
            edit.repaint |= repaint;
        } else {
            self.patch.edited.push(Edit {
                before,
                after: after.clone(),
                repaint,
            });
        }
        Outcome::Object { object: after }
    }

    fn bind(&mut self, alias: String, id: &str) -> Result<()> {
        if self.aliases.insert(name(alias)?, id.to_owned()).is_some() {
            return fail(
                "duplicate_ref",
                "Each alias must be unique within the recipe.",
            );
        }
        Ok(())
    }

    /// Search only object metadata, retaining at most one page. Always count
    /// matches outside the requested page before binding a stable reference.
    fn find(
        &mut self,
        filter: ObjectFilter,
        alias: Option<String>,
        offset: usize,
        limit: usize,
    ) -> Result<Outcome> {
        self.page(offset, limit)?;
        let prototype = filter
            .instances_of
            .clone()
            .map(|target| self.component(target))
            .transpose()?;
        if (prototype.is_none()
            && filter.name.is_none()
            && filter.layer.is_none()
            && filter.material.is_none()
            && filter.editable.is_none())
            || (alias.is_some() && offset != 0)
        {
            return fail(
                "invalid_filter",
                "Provide a search condition. A unique alias requires offset zero.",
            );
        }
        let edited: HashMap<_, _> = self
            .patch
            .edited
            .iter()
            .map(|e| (e.after.id.as_str(), &e.after))
            .collect();
        let mut items = Vec::new();
        let mut total = 0;
        let mut visit = |row: Candidate<'_>| {
            let item = match edited.get(row.id) {
                Some(&after) => Candidate::from(after),
                None => row,
            };
            if prototype
                .as_ref()
                .is_some_and(|p| item.prototype_id != p.prototype_id.as_deref())
                || filter.name.as_deref().is_some_and(|x| x != item.name)
                || filter
                    .layer
                    .as_deref()
                    .is_some_and(|x| x != item.layer.unwrap_or(DEFAULT_LAYER))
                || filter
                    .material
                    .as_deref()
                    .is_some_and(|x| Some(x) != item.material)
                || filter.editable.is_some_and(|x| x != item.editable)
            {
                return Ok(());
            }
            if total >= offset && items.len() < limit {
                items.push(match item.complete {
                    Some(record) => record.clone(),
                    None => self.by_id(item.id)?,
                });
            }
            total += 1;
            Ok(())
        };
        let added = check_count(self.patch.created.len(), self.scan_budget)?;
        let count = self
            .host
            .scan(self.scan_budget - added, &filter, limit, &mut visit)?;
        for c in &self.patch.created {
            visit((&c.object).into())?;
        }
        self.scan_budget -= count + added;
        if let Some(alias) = alias {
            match total {
                0 => return fail("not_found", "No group matches the filter."),
                1 => self.bind(alias, &items[0].id)?,
                _ => return fail(
                    "ambiguous",
                    "Multiple groups match. Query candidates without an alias and choose an ID.",
                ),
            }
        }
        Ok(Outcome::Objects { total, items })
    }

    fn component(&self, target: Target) -> Result<Object> {
        let object = self.read(target)?;
        if object.prototype_id.is_none() {
            return fail(
                "not_component",
                "Use a reusable component with a supported upright placement.",
            );
        }
        Ok(object)
    }

    fn create(
        &mut self,
        alias: Option<String>,
        label: Option<String>,
        origin: Point,
        mesh: Option<Mesh>,
        default: &str,
        prototype: Option<&Object>,
    ) -> Result<Outcome> {
        if self.patch.active_layer.is_none() && !self.host.context().can_draw {
            return fail("layer", "The active layer must be visible and unlocked.");
        }
        let id = if self.dry_run {
            format!("preview:{}", self.patch.created.len())
        } else {
            Uuid::new_v4().simple().to_string()
        };
        if let Some(alias) = alias {
            self.bind(alias, &id)?;
        }
        let translation = point(origin.map(|x| x * self.scale))?;
        let prototype_id = prototype.and_then(|placement| placement.prototype_id.clone());
        let rotation_z = prototype.map_or(0, |placement| placement.rotation_z);
        let local = match (&mesh, &prototype_id) {
            (Some(mesh), None) => mesh.local(),
            (None, Some(owner)) => self.local(owner)?,
            _ => return fail("document", "A placement must have one definition."),
        };
        placed(local, translation, rotation_z)?;
        let object = Object {
            id,
            prototype_id,
            name: name(label.unwrap_or_else(|| default.into()))?,
            layer: layer_label(self.active_layer()),
            material: None,
            translation: Some(translation),
            rotation_z,
            editable: true,
        };
        self.patch.created.push(Creation {
            object: object.clone(),
            mesh,
        });
        Ok(Outcome::Object { object })
    }

    fn active_layer(&self) -> &str {
        self.patch
            .active_layer
            .as_ref()
            .map(|change| change.after.as_str())
            .or(self.host.context().active_layer.as_deref())
            .unwrap_or(DEFAULT_LAYER)
    }

    fn layer(&self, name: &str) -> Result<Option<Layer>> {
        if let Some(item) = self.patch.layers.iter().find(|layer| layer.name == name) {
            return Ok(Some(item.clone()));
        }
        self.host.layer(name)
    }

    fn writable_layer(&self, key: &str) -> Result<Layer> {
        let Some(layer) = self.layer(key)? else {
            return fail("missing_layer", "Use an existing document layer.");
        };
        if !layer.visible || layer.locked {
            return fail(
                "layer",
                "The destination layer must be visible and unlocked.",
            );
        }
        Ok(layer)
    }

    fn material(&self, name: &str) -> Result<Option<Material>> {
        if let Some(m) = self.patch.materials.iter().find(|m| m.name == name) {
            return Ok(Some(m.clone()));
        }
        self.host.material(name)
    }

    fn local(&mut self, owner: &str) -> Result<Measurement> {
        if let Some(value) = self.measurements.get(owner) {
            return Ok(value.clone());
        }
        let value = if let Some(mesh) = self.creation(owner).and_then(|c| c.mesh.as_ref()) {
            let value = mesh.local();
            if mesh.source().is_none() {
                return Ok(value);
            }
            value
        } else {
            self.host.local_measurement(owner)?
        };
        self.measurements.insert(owner.to_owned(), value.clone());
        Ok(value)
    }

    fn measure(&mut self, object: &Object) -> Result<Measurement> {
        let local = self.local(object.prototype_id.as_ref().unwrap_or(&object.id))?;
        placed(
            local,
            object.translation.unwrap_or_default(),
            object.rotation_z,
        )
    }

    fn page(&mut self, offset: usize, limit: usize) -> Result<()> {
        if !(1..=MAX_PAGE).contains(&limit)
            || offset > i32::MAX as usize
            || limit > self.page_budget
        {
            return fail(
                "limit",
                "Use 1 to 100 rows per page and at most 1024 requested rows per recipe.",
            );
        }
        self.page_budget -= limit;
        Ok(())
    }

    fn locate(&mut self, target: Target) -> Result<super::analysis::Located> {
        let object = self.read(target)?;
        let owner = object.prototype_id.as_ref().unwrap_or(&object.id);
        let created = self.creation(owner).and_then(|c| c.mesh.clone());
        self.analysis.locate(self.host, object, created)
    }

    pub fn step(&mut self, step: Step) -> Result<Outcome> {
        let scale = self.scale;
        match step {
            Step::Rectangle {
                alias,
                name,
                origin,
                size: [x, y],
            } => self.create(
                alias,
                name,
                origin,
                Some(Mesh::rectangle(x * scale, y * scale)?),
                "Rectangle",
                None,
            ),
            Step::Box {
                alias,
                name,
                origin,
                size: [x, y, z],
            } => {
                let mesh = Mesh::cuboid(x * scale, y * scale, z * scale)?;
                self.create(alias, name, origin, Some(mesh), "Box", None)
            }
            Step::Cylinder {
                alias,
                name,
                origin,
                radius,
                height,
                segments,
            } => {
                if segments > self.segments_left {
                    return fail("limit", "Create at most 8192 cylinder segments per batch.");
                }
                let mesh = Mesh::cylinder(radius * scale, height * scale, segments)?;
                self.segments_left -= segments;
                self.create(alias, name, origin, Some(mesh), "Cylinder", None)
            }
            Step::Extrude { target, height } => {
                let id = self.id(target)?;
                let record = self
                    .patch
                    .created
                    .iter_mut()
                    .find(|c| c.object.id == id)
                    .ok_or_else(|| {
                        Failure::new(
                            "not_rectangle",
                            "Extrude a rectangle created earlier in this recipe.",
                        )
                    })?;
                if record.object.prototype_id.is_some() {
                    return fail(
                        "shared_geometry",
                        "Extrude the primitive before make_component.",
                    );
                }
                let mesh = record
                    .mesh
                    .as_mut()
                    .ok_or_else(|| Failure::new("document", "Missing primitive."))?;
                mesh.extrude(height * scale)?;
                self.analysis.invalidate(&id);
                placed(
                    mesh.local(),
                    record.object.translation.unwrap_or_default(),
                    record.object.rotation_z,
                )?;
                Ok(Outcome::Object {
                    object: record.object.clone(),
                })
            }
            Step::MakeComponent { target } => {
                let id = self.id(target)?;
                let record = self
                    .patch
                    .created
                    .iter_mut()
                    .find(|c| c.object.id == id)
                    .ok_or_else(|| {
                        Failure::new(
                            "not_primitive",
                            "Make a component from a primitive created earlier in this recipe.",
                        )
                    })?;
                if record.object.prototype_id.is_some() {
                    return fail(
                        "already_component",
                        "This placement is already a component.",
                    );
                }
                record.object.prototype_id = Some(id);
                Ok(Outcome::Object {
                    object: record.object.clone(),
                })
            }
            Step::Instance {
                target,
                alias,
                name,
                origin,
            } => {
                let item = self.component(target)?;
                if !item.editable {
                    return fail("locked", "The source component or its layer is protected.");
                }
                self.create(alias, name, origin, None, &item.name, Some(&item))
            }
            Step::Translate { target, delta } => {
                let before = self.writable(target)?;
                let old = before.translation.ok_or_else(|| {
                    Failure::new(
                        "placement",
                        "Only supported upright leaf placements can be moved.",
                    )
                })?;
                let mut after = before.clone();
                after.translation = Some(translate(old, delta.map(|v| v * scale))?);
                self.measure(&after)?;
                Ok(self.update(before, after, false))
            }
            Step::RotateZ {
                target,
                degrees,
                pivot,
            } => {
                let before = self.writable(target)?;
                let old = before.translation.ok_or_else(|| {
                    Failure::new(
                        "placement",
                        "Only supported upright leaf placements can be rotated.",
                    )
                })?;
                if degrees % 90 != 0 {
                    return fail("rotation", "Use an integral multiple of 90 degrees.");
                }
                let turn = degrees.rem_euclid(360) as u16;
                let mut after = before.clone();
                after.rotation_z = (before.rotation_z + turn) % 360;
                if let Some(center) = pivot {
                    after.translation = Some(pivoted(old, turn, center.map(|v| v * scale))?);
                }
                self.measure(&after)?;
                Ok(self.update(before, after, false))
            }
            Step::Rename {
                target,
                name: label,
            } => {
                let before = self.writable(target)?;
                let mut after = before.clone();
                after.name = name(label)?;
                Ok(self.update(before, after, false))
            }
            Step::DefineLayer { name: label } => {
                let key = name(label)?;
                if key == DEFAULT_LAYER || self.layer(&key)?.is_some() {
                    return fail(
                        "layer_exists",
                        "This document already has a layer with that name.",
                    );
                }
                let layer = Layer::new(key);
                self.patch.layers.push(layer.clone());
                Ok(Outcome::Layer {
                    layer,
                    active: false,
                })
            }
            Step::ActivateLayer { name } => {
                let layer = self.writable_layer(&name)?;
                let before = self
                    .host
                    .context()
                    .active_layer
                    .as_deref()
                    .unwrap_or(DEFAULT_LAYER);
                self.patch.active_layer = (name != before).then(|| ActiveLayerChange {
                    before: before.to_owned(),
                    after: name,
                });
                Ok(Outcome::Layer {
                    layer,
                    active: true,
                })
            }
            Step::AssignLayer { target, layer } => {
                let before = self.writable(target)?;
                self.writable_layer(&layer)?;
                let mut after = before.clone();
                after.layer = layer_label(&layer);
                Ok(self.update(before, after, false))
            }
            Step::DefineMaterial { name: label, rgb } => {
                let name = name(label)?;
                if self.material(&name)?.is_some() {
                    return fail(
                        "material_exists",
                        "This document already has a material with that name.",
                    );
                }
                let material = Material {
                    name,
                    rgb: Some(rgb),
                };
                self.patch.materials.push(material.clone());
                Ok(Outcome::Material { material })
            }
            Step::Paint { target, material } => {
                let before = self.writable(target)?;
                if self.material(&material)?.is_none() {
                    return fail("missing_material", "Use an existing document material.");
                }
                let mut after = before.clone();
                after.material = Some(material);
                Ok(self.update(before, after, true))
            }
            Step::Get { target } => Ok(Outcome::Object {
                object: self.read(target)?,
            }),
            Step::Measure { target } => {
                let object = self.read(target)?;
                let geometry = self.measure(&object)?;
                Ok(Outcome::Measurement {
                    id: object.id,
                    geometry,
                })
            }
            Step::Inspect { target } => Ok(self.locate(target)?.inspect()),
            Step::Features { target } => self.locate(target)?.features(),
            Step::Section { target, z } => self.locate(target)?.section(z * scale),
            Step::Clearance { a, b } => self.locate(a)?.clearance(self.locate(b)?),
            Step::SelectFaces {
                target,
                by,
                offset,
                limit,
            } => {
                self.page(offset, limit)?;
                self.locate(target)?.faces(by, offset, limit)
            }
            Step::ExportStep {
                target,
                representation,
            } => {
                if self.exported {
                    return fail("limit", "Export one STEP solid per batch.");
                }
                self.exported = true;
                self.locate(target)?.export_step(representation)
            }
            Step::Render { target, size } => {
                self.analysis.reserve_render(size)?;
                self.locate(target)?.render(size)
            }
            Step::FindObjects {
                filter,
                alias,
                offset,
                limit,
            } => self.find(filter, alias, offset, limit),
            Step::List { offset, limit } => {
                self.page(offset, limit)?;
                let (count, mut rows) = self.host.objects(offset, limit)?;
                for item in &mut rows {
                    if let Some(edited) = self.edited(&item.id) {
                        *item = edited.clone();
                    }
                }
                let added = &self.patch.created;
                let (total, items) = merge_page(
                    offset,
                    limit,
                    (count, rows),
                    added.len(),
                    added.iter().map(|c| c.object.clone()),
                );
                Ok(Outcome::Objects { total, items })
            }
            Step::Layers { offset, limit } => {
                self.page(offset, limit)?;
                let added = &self.patch.layers;
                let (total, items) = merge_page(
                    offset,
                    limit,
                    self.host.layers(offset, limit)?,
                    added.len(),
                    added.iter().cloned(),
                );
                Ok(Outcome::Layers {
                    total,
                    active: self.active_layer().to_owned(),
                    items,
                })
            }
            Step::Materials { offset, limit } => {
                self.page(offset, limit)?;
                let added = &self.patch.materials;
                let (total, items) = merge_page(
                    offset,
                    limit,
                    self.host.materials(offset, limit)?,
                    added.len(),
                    added.iter().cloned(),
                );
                Ok(Outcome::Materials { total, items })
            }
        }
    }
}
