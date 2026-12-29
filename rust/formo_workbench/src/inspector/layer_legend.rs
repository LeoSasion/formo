// SPDX-License-Identifier: GPL-3.0-or-later
//! A read-only snapshot of printable layer styles in document order.
use super::{
    Align, Rect, RichText, Ui, Vec2, Workbench, chrome, egui, layer_folders::qa,
    row_text,
};
use crate::api::Layer;

const ROW_HEIGHT: f32 = 36.;
const SWATCH: Vec2 = Vec2::new(130., 24.);

impl Workbench {
    pub(super) fn layer_legend_preview(&self, button: &egui::Response, id: egui::Id) {
        let ctx = &button.ctx;
        if !button.enabled() {
            egui::Popup::close_id(ctx, id);
        }
        if egui::Popup::is_id_open(ctx, id) {
            let screen = ctx.content_rect();
            // Consume the dismissing click even when it lands on an eye,
            // pencil or layer name outside the popup.
            egui::Area::new(id.with("dismiss"))
                .fixed_pos(screen.min)
                .movable(false)
                .order(egui::Order::Middle)
                .sense(egui::Sense::click_and_drag())
                .show(ctx, |ui| ui.set_min_size(screen.size()));

            let width = (screen.width() - 48.).clamp(228., 376.);
            let space =
                (screen.bottom() - button.rect.bottom()).max(button.rect.top() - screen.top());
            let height = (space - 144.).clamp(2. * ROW_HEIGHT, 10. * ROW_HEIGHT);
            egui::Popup::from_response(button)
                .id(id)
                .open_memory(None)
                .align(egui::RectAlign::BOTTOM_END)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .style(chrome::menu_style)
                .width(width + 20.)
                .show(|ui| {
                    ui.set_width(width);
                    let layers = Layer::legend_rows(&self.layers);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(self.t("Layer legend preview", "图层图例预览"))
                                .font(chrome::medium(18.)),
                        );
                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                            let close =
                                self.icon_button(ui, "window_close", self.t("Close", "关闭"), true);
                            qa(ui, "qa-layer-legend-close", &close);
                            if close.clicked() {
                                ui.close();
                            }
                            ui.label(RichText::new(layers.len().to_string()).color(chrome::colors(ui).muted));
                        });
                    });
                    ui.add(
                        egui::Label::new(
                            RichText::new(if layers.is_empty() {
                                self.t(
                                    "No visible layers are marked printable.",
                                    "没有标记为可打印的可见图层。",
                                )
                            } else {
                                self.t(
                                    "Visible layers marked printable, in document order.",
                                    "按文档顺序列出可见且标记为可打印的图层。",
                                )
                            })
                            .color(chrome::colors(ui).muted),
                        )
                        .wrap(),
                    );
                    if !layers.is_empty() {
                        ui.separator();
                        self.legend_list(ui, &layers, height);
                    }
                    #[cfg(any(test, feature = "qa-benchmark"))]
                    ctx.data_mut(|d| {
                        let names = layers.iter().map(|l| l.name.clone()).collect::<Vec<_>>();
                        d.insert_temp(egui::Id::new("qa-layer-legend-rows"), names);
                        if layers.is_empty() {
                            d.insert_temp(
                                egui::Id::new("qa-layer-legend-visible"),
                                Vec::<String>::new(),
                            );
                            d.remove::<egui::Pos2>(egui::Id::new("qa-layer-legend-scroll"));
                        }
                    });
                });
        }
        #[cfg(any(test, feature = "qa-benchmark"))]
        {
            let open = egui::Popup::is_id_open(ctx, id);
            ctx.data_mut(|d| {
                d.insert_temp(egui::Id::new("qa-layer-legend-open"), open);
                if !open {
                    d.remove::<egui::Pos2>(egui::Id::new("qa-layer-legend-scroll"));
                    d.insert_temp(egui::Id::new("qa-layer-legend-rows"), Vec::<String>::new());
                    d.insert_temp(
                        egui::Id::new("qa-layer-legend-visible"),
                        Vec::<String>::new(),
                    );
                }
            });
        }
    }

    fn legend_list(&self, ui: &mut Ui, layers: &[&Layer], height: f32) {
        ui.spacing_mut().item_spacing.y = 0.;
        #[cfg(any(test, feature = "qa-benchmark"))]
        let mut visible = Vec::<String>::new();
        let scroll = egui::ScrollArea::vertical()
            .id_salt("layer legend rows")
            .max_height(height)
            .auto_shrink([false, true])
            .show_rows(ui, ROW_HEIGHT, layers.len(), |ui, rows| {
                for index in rows {
                    let layer = layers[index];
                    let (row, _) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), ROW_HEIGHT),
                        egui::Sense::hover(),
                    );
                    if !ui.is_rect_visible(row) {
                        continue;
                    }
                    let sample = Rect::from_min_size(
                        row.min + Vec2::new(2., (ROW_HEIGHT - SWATCH.y) * 0.5),
                        SWATCH,
                    );
                    let mut child = ui.new_child(
                        egui::UiBuilder::new()
                            .id_salt(index)
                            .max_rect(sample)
                            .layout(egui::Layout::left_to_right(Align::Center)),
                    );
                    child.shrink_clip_rect(sample);
                    self.layer_legend_swatch(&mut child, layer);
                    let label = row
                        .with_min_x(sample.right() + 12.)
                        .with_max_x(row.right() - 12.);
                    row_text(ui, label, &layer.name, 0., chrome::colors(ui).ink);
                    let target = ui.interact(
                        label,
                        ui.id().with(("layer name", index)),
                        egui::Sense::hover(),
                    );
                    #[cfg(any(test, feature = "qa-benchmark"))]
                    if ui.clip_rect().contains(label.center()) {
                        visible.push(layer.name.clone());
                        qa(ui, &format!("qa-layer-legend-row-{}", layer.name), &target);
                    }
                    target.on_hover_text(layer.name.as_str());
                }
            });
        #[cfg(any(test, feature = "qa-benchmark"))]
        ui.ctx().data_mut(|d| {
            d.insert_temp(egui::Id::new("qa-layer-legend-visible"), visible);
            d.insert_temp(
                egui::Id::new("qa-layer-legend-scroll"),
                scroll.inner_rect.center(),
            );
        });
        #[cfg(not(any(test, feature = "qa-benchmark")))]
        let _ = scroll;
    }
}
