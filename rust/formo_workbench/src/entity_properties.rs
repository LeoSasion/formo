use std::sync::mpsc::{self, Receiver, Sender};

use eframe::egui::{self, Context, Modifiers, RichText, Ui};
use serde::Deserialize;
use serde_json::json;

use super::{Workbench, drafting::committed_field, inspector::field_row};
use crate::{
    api,
    chrome,
};

#[derive(Default, Deserialize)]
struct Details {
    curve: Option<Curve>,
    soften: bool,
    harden: bool,
    opening: Option<Opening>,
}

#[derive(Clone, Deserialize)]
struct Curve {
    segments: u16,
    minimum: u16,
    maximum: u16,
    closed: bool,
    flat: bool,
    radius: f32,
    layers: Vec<String>,
}

#[derive(Clone, Copy, Deserialize)]
struct Opening {
    all: bool,
    any: bool,
    cut: usize,
}

type Reply = (u64, Option<Details>);

pub(super) struct EntityProperties {
    revision: Option<String>,
    selection: Vec<String>,
    sequence: u64,
    details: Option<Details>,
    reply: (Sender<Reply>, Receiver<Reply>),
}

impl Default for EntityProperties {
    fn default() -> Self {
        Self {
            revision: None,
            selection: Vec::new(),
            sequence: 0,
            details: None,
            reply: mpsc::channel(),
        }
    }
}

impl Workbench {
    pub(super) fn select_picked_entity(&mut self, id: Option<String>, modifiers: Modifiers) {
        if let Some(curve) = id
            .as_deref()
            .and_then(|id| self.viewport.edge_curve_selection(id))
        {
            self.select(curve, modifiers);
        } else {
            self.select(id, modifiers);
        }
    }

    fn entity_details(&self) -> Option<&Details> {
        let properties = &self.entity_properties;
        if properties.revision.as_deref() == self.modeling.revision()
            && properties.selection == self.selected
        {
            properties.details.as_ref()
        } else {
            None
        }
    }

    pub(super) fn poll_entity_properties(&mut self, ctx: &Context) {
        let url = self.session_url("entity-properties");
        let properties = &mut self.entity_properties;
        let revision = self.modeling.revision();
        if !self.busy
            && (properties.revision.as_deref() != revision || properties.selection != self.selected)
        {
            properties.revision = revision.map(str::to_owned);
            properties.selection.clone_from(&self.selected);
            properties.details = None;
            properties.sequence += 1;
            if let Some(url) = url.filter(|_| !self.selected.is_empty()) {
                let sequence = properties.sequence;
                let tx = properties.reply.0.clone();
                let ctx = ctx.clone();
                let request = api::json_request(url, json!({"ids":self.selected}));
                api::fetch(request, move |answer| {
                    let details = answer
                        .ok()
                        .and_then(|bytes| serde_json::from_slice(&bytes).ok());
                    let _ = tx.send((sequence, details));
                    ctx.request_repaint();
                });
            }
        }
        for (sequence, details) in properties.reply.1.try_iter() {
            if properties.sequence == sequence {
                properties.details = details;
            }
        }
    }

    pub(super) fn can_adjust_edges(&self, soften: bool) -> bool {
        self.entity_details().is_some_and(|details| {
            if soften {
                details.soften
            } else {
                details.harden
            }
        })
    }

    pub(super) fn has_curve_properties(&self) -> bool {
        self.entity_details()
            .is_some_and(|details| details.curve.is_some())
    }

    pub(super) fn curve_properties(&mut self, ui: &mut Ui) {
        let Some(curve) = self
            .entity_details()
            .and_then(|details| details.curve.clone())
        else {
            return;
        };
        let en = if curve.closed {
            "Circle or polygon"
        } else {
            "Circular arc"
        };
        let zh = if curve.closed {
            "圆或正多边形"
        } else {
            "圆弧"
        };
        ui.label(RichText::new(self.t("Geometry", "几何属性")).font(chrome::medium(16.0)));
        field_row(ui, self.t("Type", "类型"), |ui| {
            ui.label(self.t(en, zh));
        });
        let label = if curve.closed {
            self.t("Sides", "边数")
        } else {
            self.t("Segments", "分段数")
        };
        field_row(ui, label, |ui| {
            if !curve.flat {
                ui.label(curve.segments.to_string()).on_hover_text(self.t(
                    "The curve also bounds faces outside its plane.",
                    "这条曲线还围成不在其平面内的面。",
                ));
                return;
            }
            ui.add_enabled_ui(!self.busy, |ui| {
                let key = self
                    .selected
                    .first()
                    .map(String::as_str)
                    .unwrap_or_default();
                if let Some(text) = committed_field(
                    ui,
                    (key, "curve-segments"),
                    curve.segments.to_string(),
                    "",
                    "",
                ) {
                    if let Ok(count) = text.parse::<u16>()
                        && (curve.minimum..=curve.maximum).contains(&count)
                    {
                        if count != curve.segments {
                            self.edit(
                                ui.ctx(),
                                json!({"op":"curve_segments", "ids":self.selected, "count":count}),
                            );
                        }
                    } else {
                        self.error = Some(if self.chinese {
                            format!("请输入 {} 至 {} 的整数。", curve.minimum, curve.maximum)
                        } else {
                            format!(
                                "Enter a whole number from {} to {}.",
                                curve.minimum, curve.maximum
                            )
                        });
                    }
                }
            });
        });
        field_row(ui, self.t("Radius", "半径"), |ui| {
            ui.label(self.units.length(curve.radius));
        });
        ui.separator();
        ui.label(RichText::new(self.t("Assignment", "归属")).font(chrome::medium(16.0)));
        let mut layer = if curve.layers.len() == 1 {
            Some(curve.layers[0].as_str())
        } else {
            None
        };
        let previous = layer;
        field_row(ui, self.t("Layer", "图层"), |ui| {
            ui.add_enabled_ui(!self.busy, |ui| {
                chrome::combo_box("curve-layer")
                    .width(ui.available_width())
                    .truncate()
                    .selected_text(layer.unwrap_or(self.t("Mixed", "混合")))
                    .show_ui(ui, |ui| {
                        for option in &self.layers {
                            if chrome::combo_option(
                                ui,
                                &mut layer,
                                Some(option.name.as_str()),
                                &option.name,
                            )
                            .clicked()
                            {
                                ui.close();
                            }
                        }
                    });
            });
        });
        if layer != previous
            && let Some(layer) = layer
        {
            self.edit(
                ui.ctx(),
                json!({"op":"object_layer", "ids":self.selected, "layer":layer}),
            );
        }
        ui.add_space(6.0);
        ui.label(
            RichText::new(self.t(
                "Changing the segment count rebuilds the curve in a single undo step.",
                "修改分段数会重建该曲线，可一步撤销。",
            ))
            .color(chrome::colors(ui).muted),
        );
    }

    pub(super) fn opening_property(&mut self, ui: &mut Ui) {
        let Some(opening) = self.entity_details().and_then(|details| details.opening) else {
            return;
        };
        let mut enabled = opening.all;
        let response = ui.add_enabled(
            !self.busy,
            egui::Checkbox::new(&mut enabled, self.t("Cut opening", "开洞"))
                .indeterminate(opening.any && !opening.all),
        );
        if response.changed() {
            self.edit(
                ui.ctx(),
                json!({"op":"cut_opening", "ids":self.selected, "enabled":enabled}),
            );
        }
        if opening.all && opening.cut == 0 {
            ui.label(
                RichText::new(self.t(
                    "Place it against a face to cut an opening.",
                    "贴靠一个面即可切出开洞。",
                ))
                .color(chrome::colors(ui).muted),
            );
        }
    }
}
