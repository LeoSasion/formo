// SPDX-License-Identifier: GPL-3.0-or-later
//! The first click identifies a possible host. Only the final width determines
//! whether the panel is on that face or standing away from it.
use super::*;
use crate::app::actions::RowTargets;
use crate::viewport::{PartitionTarget, PlaneAnchor};

pub(in crate::app) struct RotatedStart {
    inward: Option<glam::Vec3>,
    rows: RowTargets,
    target: Option<(String, usize)>,
    support: [f64; 3],
    pub(super) anchor: PlaneAnchor,
    instances: Option<usize>,
}

impl RotatedStart {
    #[cfg(feature = "qa-benchmark")]
    pub(in crate::app) fn replay_border(&self) -> Option<(&str, usize)> {
        self.inward?;
        self.target.as_ref().map(|(id, face)| (id.as_str(), *face))
    }

    pub(super) fn capture(
        app: &Workbench,
        anchor: PlaneAnchor,
        surface: Option<[f64; 3]>,
        pick: PartitionTarget,
    ) -> Option<Box<Self>> {
        let (target, support, inward) = match pick {
            PartitionTarget::Face { id, face, support } => (Some((id, face)), support, None),
            PartitionTarget::Border { owner, support, inward } => (owner, support, Some(inward)),
            // Defer the refusal until the second dial. A locked plane or
            // upright panel can still use the same point as a reference.
            PartitionTarget::Blocked => (None, surface.unwrap_or(anchor.normal), None),
            PartitionTarget::Free => return None,
        };
        Some(Box::new(Self {
            rows: RowTargets::capture(app),
            target,
            support,
            inward,
            anchor,
            instances: app.edit_instances,
        }))
    }
}

impl Workbench {
    pub(super) fn rotated_command(
        &self,
        points: &[[f32; 3]],
        normal: [f32; 3],
        typed: [Option<f64>; 2],
        tilt: Option<f64>,
    ) -> Result<Value, String> {
        let separate = || {
            json!({
                "op":"rotated_rectangle", "points":points, "typed":typed, "normal":normal
            })
        };
        let Some(pick) = &self.plane.rotated_start else {
            return Ok(separate());
        };
        if !pick.rows.same_drawing_selection(self)
            || pick.instances != self.edit_instances
            || pick.anchor.normal.map(|v| v as f32) != normal
        {
            return Err(self
                .t(
                    "The model, selection or drawing plane changed. Pick the first corner again.",
                    "模型、选区或绘图平面已改变，请重新点取第一个角。",
                )
                .into());
        }
        let corners: [[f32; 3]; 4] = points
            .try_into()
            .map_err(|_| self.t("Pick four valid corners.", "请选择有效的矩形角点。"))?;
        let preview = corners.map(|p| p.map(f64::from));
        let inset = formo_core::model::display::rotated_rectangle_inset(
            preview,
            typed,
            pick.anchor.normal,
            pick.anchor.position,
            pick.support,
        )
        .map_err(|error| {
            if error.code == "coincident_plane" {
                self.t(
                    "The rectangle overlaps the original face. Change the tilt or unlock the drawing plane and start again.",
                    "矩形与原面重合。请更改宽度倾角，或解锁工作面后重画。",
                )
            } else {
                self.t(
                    "Check the drawing plane and the precision of all four corners.",
                    "请检查绘图平面和矩形四角的精度。",
                )
            }
        })?;
        let Some(corners) = inset else {
            return Ok(separate());
        };
        // A tilted width can round back onto the host at a large elevation.
        // Creating a separate flat face there would leave coincident sheets.
        if tilt.is_some_and(|angle| angle % 180. != 0.) {
            return Err(self.t(
                "The tilt is too small to distinguish from the original face. Increase it or enter a flat angle.",
                "当前精度下无法区分倾角和原面。请增大倾角或输入平放角度。",
            ).into());
        }
        if let Some(inward) = pick.inward {
            // Even an outward panel can weld to this rim. Do not authorize
            // that weld if display rounding erased a typed base component.
            if self.plane.rotated_bearing.is_some_and(|axis| {
                (0..3).any(|k| axis[k] != 0. && preview[1][k] == preview[0][k])
            }) {
                return Err(self.t(
                    "The base angle would be lost on this edge. Use an exact angle or move closer to the origin.",
                    "在此边上会丢失底边角度。请指定与边对齐的角度，或移近原点再画。",
                ).into());
            }
            let origin = glam::DVec3::from(pick.anchor.position);
            let offsets = corners.map(|p| (glam::DVec3::from(p) - origin).dot(inward.as_dvec3()));
            // Only a wholly exterior panel may use the ordinary outward weld.
            if offsets.iter().all(|&d| d <= 0.) && offsets.iter().any(|&d| d < -0.0001) {
                return Ok(separate());
            }
        }
        if let Some((id, face)) = &pick.target
            && self.edit_instances.is_none()
            && self.objects.iter().any(|object| {
                object.id == *id
                    && object.editable
                    && !object.hidden
                    && !object.locked
                    && object.placement.is_some()
            })
            && let Some(source) = self.viewport.copy_source(id)
        {
            match source.rotated_border(*face, corners, preview, self.plane.rotated_bearing) {
                Ok(Some(rim)) if self.viewport.visible_rotated_border(id, *face, rim, 0) => {
                    // Keep the unrounded request. The edit rechecks the same
                    // contact chain and every margin at storage precision.
                    return Ok(json!({"op":"inset_rectangle","id":id,"face":face,"corners":corners}));
                }
                Ok(None) if pick.inward.is_none()
                    && self.viewport.visible_rotated_inset(id, *face, corners) =>
                {
                    return Ok(json!({"op":"inset_loop","id":id,"face":face,"points":corners}));
                }
                _ => {}
            }
        }
        Err(self
            .t(
                "Keep the rectangle inside one visible, editable face outside a shared definition.",
                "请将矩形完整画在同一可见、可编辑的面内，避开共享定义。",
            )
            .into())
    }
}
