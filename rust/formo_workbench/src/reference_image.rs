//! Place a session-uploaded picture as a reference, never as an editable face.
use super::{Tool, Workbench};
use crate::{
    api,
    viewport::{ConstructionPoint, ViewportResponse, ViewportTool},
};
use eframe::egui::{Context, Ui};
use glam::Vec3;
use serde::Deserialize;
use serde_json::json;
use std::sync::mpsc;

#[derive(Deserialize)]
struct Upload {
    texture: String,
    width: u32,
    height: u32,
}

type Reply = Result<Option<(Upload, String)>, String>;

#[derive(Default)]
pub(super) struct ReferenceImage {
    request: Option<mpsc::Receiver<Reply>>,
    draft: Option<(Upload, String)>,
    corner: Option<ConstructionPoint>,
    hover: Option<Vec3>,
}

impl ReferenceImage {
    pub(super) fn active(&self) -> bool {
        self.draft.is_some()
    }

    pub(super) fn sizing(&self) -> bool {
        self.corner.is_some()
    }

    pub(super) fn viewport_tool(&self) -> Option<ViewportTool<'static>> {
        self.active()
            .then_some(ViewportTool::ReferenceImage(self.corner))
    }

    fn frame(&self, free: bool, size: &[f32]) -> Option<[Vec3; 3]> {
        let (image, _) = self.draft.as_ref()?;
        let start = self.corner?;
        let origin = Vec3::from(start.position);
        let n = Vec3::from(start.normal).try_normalize()?;
        let x = Vec3::X - n * n.x;
        let u = if x.length_squared() < 0.01 {
            Vec3::Y - n * n.y
        } else {
            x
        }
        .try_normalize()?;
        let v = n.cross(u);
        let delta = self.hover.unwrap_or(origin) - origin;
        let (dx, dy) = (delta.dot(u), delta.dot(v));
        let aspect = image.height as f32 / image.width as f32;
        let signed = |length: f32, component: f32| if component < 0.0 { -length } else { length };
        let (width, height) = match size {
            [] if free => (dx, dy),
            [] => (dx, signed(dx.abs() * aspect, dy)),
            [w] if *w > 0.0 => (signed(*w, dx), signed(*w * aspect, dy)),
            [w, h] if *w > 0.0 && *h > 0.0 => (signed(*w, dx), signed(*h, dy)),
            _ => return None,
        };
        (width.is_finite() && height.is_finite() && width.abs().min(height.abs()) >= 1e-4)
            .then_some([origin, u * width, v * height])
    }
}

impl Workbench {
    pub(super) fn choose_reference_image(&mut self, ctx: &Context) {
        let Some(url) = self.session_url("material-texture") else {
            return;
        };
        self.set_tool(Tool::Select);
        let (tx, rx) = mpsc::channel();
        self.reference_image.request = Some(rx);
        let ctx = ctx.clone();
        let label = self.t("Reference image", "参考图片");
        api::pick_bytes(label, &["png", "jpg", "jpeg"], move |file| {
            let receive = move |result| {
                let _ = tx.send(result);
                ctx.request_repaint();
            };
            match file {
                Ok(Some(file)) => {
                    let url = format!("{url}?name={}", urlencoding::encode(&file.name));
                    api::fetch(api::Request::upload(url, file.bytes), move |result| {
                        receive(
                            result
                                .and_then(super::delivery::decode)
                                .map(|upload| Some((upload, file.name))),
                        );
                    });
                }
                Ok(None) => receive(Ok(None)),
                Err(error) => receive(Err(error)),
            }
        });
    }

    pub(super) fn poll_reference_image(&mut self) {
        if let Some(rx) = &self.reference_image.request
            && let Ok(result) = rx.try_recv()
        {
            self.reference_image.request = None;
            match result {
                Ok(draft) => self.reference_image.draft = draft,
                Err(error) => self.error = Some(error),
            }
        }
    }

    pub(super) fn paint_reference_image(&mut self, ui: &Ui, response: &ViewportResponse) {
        if !self.reference_image.active() || self.busy {
            return;
        }
        let Some(point) = response.point else { return };
        self.reference_image.hover = Some(point.position.into());
        if let Some(frame) = self
            .reference_image
            .frame(ui.input(|i| i.modifiers.shift), &[])
        {
            self.viewport
                .draw_reference_image_frame(ui.painter(), frame);
        }
    }

    pub(super) fn accept_reference_image(&mut self, ctx: &Context, response: &ViewportResponse) {
        if !response.clicked {
            return;
        }
        if let Some(point) = response.point {
            if self.reference_image.sizing() {
                self.finish_reference_image(ctx, &[]);
            } else {
                self.reference_image.corner = Some(point);
            }
        }
    }

    pub(in crate::app) fn finish_reference_image(&mut self, ctx: &Context, sizes: &[f32]) -> bool {
        let Some([origin, u, v]) = self
            .reference_image
            .frame(ctx.input(|i| i.modifiers.shift), sizes)
        else {
            return false;
        };
        let Some((image, name)) = self.reference_image.draft.take() else {
            return false;
        };
        self.set_tool(Tool::Select);
        self.edit(
            ctx,
            json!({"op":"place_image", "texture":image.texture, "name":name,
            "origin":origin.to_array(), "u":u.to_array(), "v":v.to_array()}),
        );
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aspect_free_size_and_typed_width_stay_on_the_clicked_plane() {
        let image = ReferenceImage {
            draft: Some((
                Upload {
                    texture: "t".into(),
                    width: 200,
                    height: 100,
                },
                "photo".into(),
            )),
            corner: Some(ConstructionPoint {
                position: [1., 2., 3.],
                normal: Vec3::NEG_Y.into(),
            }),
            hover: Some(Vec3::new(-3., 2., 4.)),
            ..ReferenceImage::default()
        };
        let [o, u, v] = image.frame(false, &[]).unwrap();
        assert_eq!(o, Vec3::new(1., 2., 3.));
        assert_eq!(u, Vec3::NEG_X * 4.);
        assert_eq!(v, Vec3::Z * 2.);
        assert_eq!(image.frame(true, &[]).unwrap()[2], Vec3::Z);
        assert_eq!(
            image.frame(false, &[10.]).unwrap()[1..],
            [Vec3::NEG_X * 10., Vec3::Z * 5.]
        );
        assert_eq!(image.frame(false, &[10., 7.]).unwrap()[2], Vec3::Z * 7.);
        assert!(image.frame(false, &[0.]).is_none());
    }
}
