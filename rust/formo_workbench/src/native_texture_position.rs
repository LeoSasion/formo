// SPDX-License-Identifier: GPL-3.0-or-later
//! Native fixed pins. The overlay lives in world space, FM stores definition metres.
use super::*;
use formo_api::{Action, Placement, Request, Step, Target, TopologyEdit};
use glam::DVec3;

pub(super) struct Binding {
    session: String,
    path: Vec<String>,
    pub(super) face: usize,
    pub(super) loops: Vec<Vec<Vec3>>,
    place: Placement,
    pub(super) custom: bool,
}

impl Workbench {
    pub(super) fn native_texture_side(&self) -> Option<(&Object, usize, bool, &str, &str)> {
        let [id] = self.selected.as_slice() else {
            return None;
        };
        let part = self.part_selection.as_ref()?;
        let [face] = part.faces.as_slice() else {
            return None;
        };
        if part.whole || !part.matches(&self.selected) || !self.hidden_selection.is_empty() {
            return None;
        }
        let object = self.objects.iter().find(|o| o.id == *id && o.editable)?;
        let row = self.viewport.painted_face(id, *face)?;
        let paints = row.paints(None);
        let context = self
            .texture_position
            .context
            .as_ref()
            .filter(|c| c.id == *id && c.face == Some(*face));
        let material = |back: bool| {
            let name = paints[usize::from(back)]?;
            let entry = self.materials.iter().find(|m| m.name == *name)?;
            Some((
                object,
                *face,
                back,
                entry.name.as_str(),
                entry.texture.as_deref()?,
            ))
        };
        if let Some(at) = context {
            material(at.back)
        } else {
            material(false).or_else(|| material(true))
        }
    }

    pub(super) fn native_texture_draft(&self) -> Option<Draft> {
        let (object, face, back, material, asset) = self.native_texture_side()?;
        let session = self.session.as_ref()?;
        let tile = self.native.as_ref()?.material_image(session, asset)?;
        let source = self.viewport.copy_source(&object.id)?;
        let (place, normal, rings) = source.texture_frame(face)?;
        let position = source.face_attributes(face).and_then(|a| {
            if back {
                a.back_texture.as_ref()
            } else {
                a.texture.as_ref()
            }
        });
        let [a, b, c, s, d, e, f, t] = tile.mapping(normal, position);
        let (u, v, n) = (
            DVec3::new(a, b, c),
            DVec3::new(d, e, f),
            DVec3::from_array(normal),
        );
        // Invert only on the original plane, even for a mirrored occurrence.
        let det = u.dot(v.cross(n));
        let (du, dv) = (v.cross(n) / det, n.cross(u) / det);
        let outer = rings.first()?;
        let world = self
            .texture_position
            .context
            .as_ref()
            .filter(|at| at.id == object.id && at.face == Some(face))
            .map(|at| at.point.map(f64::from))
            .unwrap_or_else(|| {
                (outer.iter().map(|&p| DVec3::from_array(p)).sum::<DVec3>() / outer.len() as f64)
                    .to_array()
            });
        let p = DVec3::from_array(place.local_point(world));
        let origin = DVec3::from_array(place.local_point(outer[0]));
        let p = p - n * n.dot(p - origin);
        let (x, y) = (u.dot(p) + s, v.dot(p) + t);
        let anchor = p + du * (x.floor() - x) + dv * (y.floor() - y);
        let axis = |v: DVec3| place.frame.apply(v.to_array()).map(|q| q as f32);
        let map = TileMap {
            anchor: place.transform_point(anchor.to_array()).map(|q| q as f32),
            uv: [x.floor() as f32, y.floor() as f32],
            u: axis(du),
            v: axis(dv),
        };
        if !map.uvw()?.into_iter().flatten().all(f32::is_finite) {
            return None;
        }
        let mut draft = Draft::new(Loaded {
            id: object.id.clone(),
            side: if back { "back" } else { "front" }.into(),
            map,
            normal: axis(n),
            material: Some(material.into()),
            revision: self.modeling.revision()?.into(),
        });
        draft.native = Some(Binding {
            session: session.clone(),
            path: self.python_console.edit_ids.clone(),
            face,
            loops: rings
                .into_iter()
                .map(|ring| {
                    ring.into_iter()
                        .map(|p| DVec3::from_array(p).as_vec3())
                        .collect()
                })
                .collect(),
            place,
            custom: position.is_some(),
        });
        Some(draft)
    }

    pub(super) fn apply_native_position(&mut self, ctx: &Context, draft: Draft, restore: bool) {
        self.texture_position.close();
        let Some(binding) = draft.native else {
            return;
        };
        if self.session.as_ref() != Some(&binding.session)
            || binding.path != self.python_console.edit_ids
            || self.modeling.revision() != Some(draft.revision.as_str())
        {
            self.error = Some(
                self.t("The face changed. Pick it again.", "面已变化，请重新拾取。")
                    .into(),
            );
            return;
        }
        let uvw = if restore {
            None
        } else {
            let Some(rows) = draft.work.map.uvw() else {
                return;
            };
            let p = binding.place;
            let [[a, b, c, s], [d, e, f, t]] = rows.map(|row| {
                let [x, y, z, w] = row.map(f64::from);
                let [a, b, c] = p.frame.transposed().apply([x, y, z]);
                [
                    a,
                    b,
                    c,
                    w + DVec3::new(x, y, z).dot(DVec3::from_array(p.origin)),
                ]
            });
            Some([a, b, c, s, d, e, f, t])
        };
        let mut request = Request::new(Action::Apply);
        request.base = Some(draft.revision);
        request.steps.push(Step::EditTopology {
            target: Target::Id { id: draft.id },
            expected: None,
            scope: None,
            edit: TopologyEdit::PositionTexture {
                face: binding.face,
                back: draft.back,
                material: draft.material.unwrap_or_default(),
                uvw,
            },
        });
        self.submit_native(
            ctx,
            request,
            api::Update::Edited {
                select_result: false,
                line: false,
            },
        );
    }
}
