// SPDX-License-Identifier: GPL-3.0-or-later
//! Numeric entry inside the existing Structure inspector. All buttons submit
//! one revision-bound recipe, just like the viewport tools.
use super::Workbench;
use crate::{
    api::Update,
    chrome,
    native::building::{Draft, Part, Side},
};
use eframe::egui::{self, Ui};

pub(super) struct Inputs {
    parts: [Draft; 3],
    page: usize,
    created_from_form: bool,
    edit: Option<EditInput>,
    dimension_gap: f64,
}

// A document revision includes its session. Never submit text left by
// another selection, tab, undo, or a reopened file with the same object ID.
struct EditInput {
    id: String,
    revision: String,
    height: f64,
    wall: Option<crate::native::building::Wall>,
}

impl Inputs {
    fn new(chinese: bool) -> Self {
        Self {
            parts: [Part::Slab, Part::Wall, Part::Columns].map(|p| Draft::new(p, chinese)),
            page: 0,
            created_from_form: false,
            edit: None,
            dimension_gap: 450.,
        }
    }
}

const ROW: f32 = 32.;
const GAP: f32 = 8.;
const GROUP_GAP: f32 = 16.;
const LABEL_HEIGHT: f32 = 23.;

fn next_group(ui: &mut Ui) {
    ui.add_space(GROUP_GAP - ui.spacing().item_spacing.y);
}

// Allocate the whole row once. Captions and input text must never determine
// where the next control starts, including while a DragValue is being edited.
fn field_area(ui: &mut Ui, label: &str, headings: bool) -> (egui::Rect, egui::Id) {
    let top = if headings { LABEL_HEIGHT } else { 0. };
    let (_, mut row) = ui.allocate_space(egui::vec2(ui.available_width(), ROW + top));
    row.min.y += top;
    let indent = (row.width() * 0.24).clamp(74., 86.).min(row.width() * 0.4);
    let mut title = row;
    title.max.x = row.left() + (indent - GAP).max(0.);
    let mut caption = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(title)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    let text = egui::RichText::new(label).color(chrome::colors(ui).muted);
    let id = caption.add(egui::Label::new(text).truncate()).id;
    row.min.x += indent;
    (row, id)
}

fn millimetres(value: &mut f64) -> (f64, egui::DragValue<'_>) {
    (
        *value,
        egui::DragValue::new(value).speed(1.).max_decimals(4),
    )
}

fn numbers<const N: usize>(
    ui: &mut Ui,
    caption: &str,
    labels: [&str; N],
    widgets: [(f64, egui::DragValue<'_>); N],
) {
    let (area, caption_id) = field_area(ui, caption, N > 1);
    let stride = (area.width() + GAP) / N as f32;
    let colors = chrome::colors(ui);
    for (i, (label, (value, widget))) in labels.into_iter().zip(widgets).enumerate() {
        let cell = egui::Rect::from_min_size(
            area.min + egui::vec2(i as f32 * stride, 0.),
            egui::vec2((stride - GAP).max(1.), ROW),
        );
        let label_id = if N == 1 {
            caption_id
        } else {
            let mut header = cell;
            header.min.y = cell.top() - LABEL_HEIGHT;
            header.max.y = cell.top() - 4.;
            let tag = egui::RichText::new(label).size(13.).color(colors.muted);
            ui.place(header, egui::Label::new(tag).truncate()).id
        };
        let mut input = ui.new_child(egui::UiBuilder::new().max_rect(cell).layout(
            egui::Layout::centered_and_justified(egui::Direction::TopDown),
        ));
        input.shrink_clip_rect(cell);
        input.spacing_mut().button_padding = egui::vec2(3., 2.);
        input.spacing_mut().interact_size = cell.size();
        let inactive = &mut input.visuals_mut().widgets.inactive;
        inactive.bg_fill = colors.field;
        inactive.weak_bg_fill = colors.field;
        // A long value should never displace another field or be rounded
        // merely to fit. Keep its full-precision value available on hover.
        input.style_mut().explanation_tooltips = false;
        // DragValue in egui 0.33 expands its editor. Only the text caret may
        // scroll here. Pointer drags still edit the value and the wheel moves
        // the inspector.
        egui::ScrollArea::horizontal()
            .id_salt(label_id)
            .min_scrolled_width(0.)
            .auto_shrink([false, false])
            .animated(false)
            .scroll_source(egui::scroll_area::ScrollSource::NONE)
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show_viewport(&mut input, |ui, viewport| {
                // ScrollArea snaps each box to pixels separately. Preserve
                // the shared column edges at fractional display scales.
                let slot = cell.translate(-viewport.min.to_vec2());
                ui.put(slot, widget)
                    .labelled_by(label_id)
                    .on_hover_ui(|ui| {
                        ui.label(format!("{label}   {value}"));
                    });
            });
    }
}

fn field(ui: &mut Ui, label: &str, text: &mut String) {
    let (area, id) = field_area(ui, label, false);
    ui.place(
        area,
        egui::TextEdit::singleline(text)
            .min_size(area.size())
            .vertical_align(egui::Align::Center)
            .margin(egui::Margin::symmetric(8, 2))
            .char_limit(96),
    )
    .labelled_by(id);
}

fn opening(ui: &mut Ui, hole: &mut [f64; 4], door: bool, cn: bool) {
    let [start, sill, width, height] = hole;
    if door {
        numbers(
            ui,
            if cn { "门洞起距" } else { "Start" },
            [""],
            [millimetres(start)],
        );
    } else {
        numbers(
            ui,
            if cn { "定位" } else { "Offset" },
            if cn {
                ["起距", "底高"]
            } else {
                ["Start", "Sill"]
            },
            [millimetres(start), millimetres(sill)],
        );
    }
    numbers(
        ui,
        if cn { "净空" } else { "Clear" },
        if cn {
            ["净宽", "净高"]
        } else {
            ["Width", "Height"]
        },
        [millimetres(width), millimetres(height)],
    );
}

impl Workbench {
    pub(super) fn native_building(&mut self, ui: &mut Ui) {
        let cn = self.chinese;
        let t = |en: &'static str, zh: &'static str| if cn { zh } else { en };
        let wall_dimensions = [t("Length", "长"), t("Thick.", "厚"), t("Height", "高")];
        let local = self.local_selection();
        let state = self.construction.get_or_insert_with(|| Inputs::new(cn));
        // Open the form for a new document and successive creations. With
        // no document, keep the inactive form out of the way. Remember an
        // explicit disclosure choice separately in each context.
        let paint = self.tool == super::Tool::Paint;
        let inside = !self.edit_path.is_empty();
        let starter = self.session.is_some()
            && !paint
            && !inside
            && (self.objects.is_empty() || state.created_from_form);
        let section = egui::Id::new(("native construction", &self.session, starter, inside, paint));
        let mut submit = None;
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(GAP, 10.);
            ui.spacing_mut().interact_size.y = ROW;
            chrome::section_at_height(
                ui,
                section,
                t("Building · mm", "建筑构件 · 毫米"),
                starter,
                ROW,
                |ui| {
                    ui.horizontal(|ui| {
                        let labels = [
                            t("Slab", "楼板"),
                            t("Wall", "墙体"),
                            if ui.available_width() < 290. {
                                t("Cols.", "柱列")
                            } else {
                                t("Columns", "柱列")
                            },
                            t("Edit", "编辑"),
                        ];
                        let gap = ui.spacing().item_spacing.x;
                        for (index, label) in labels.into_iter().enumerate() {
                            let width =
                                (ui.available_width() + gap) / (labels.len() - index) as f32 - gap;
                            let size = egui::vec2(width, ROW);
                            if chrome::text_tab(ui, label, state.page == index, size).clicked() {
                                state.page = index;
                            }
                        }
                    });
                    next_group(ui);
                    if state.page == 3 {
                        if local {
                            ui.weak(t(
                                "Select the whole object to edit building dimensions.",
                                "请选中整个对象再修改构件尺寸或添加标注。",
                            ));
                            return;
                        }
                        let [id] = self.selected.as_slice() else {
                            ui.label(t("Select one element to edit.", "请先选择一个构件。"));
                            return;
                        };
                        let Some(object) = self.objects.iter().find(|o| o.id == *id && o.editable)
                        else {
                            return;
                        };
                        ui.label(&object.name);
                        let component = self
                            .outliner_groups
                            .iter()
                            .any(|g| g.id == *id && g.component);
                        let Some(revision) = self.modeling.revision() else {
                            return;
                        };
                        if state
                            .edit
                            .as_ref()
                            .is_none_or(|e| e.id != *id || e.revision != revision)
                        {
                            state.edit = Some(EditInput {
                                id: id.clone(),
                                revision: revision.to_owned(),
                                height: object.local_height_mm.unwrap_or(3600.),
                                wall: object.wall.as_deref().copied(),
                            });
                        }
                        let edit = state.edit.as_mut().unwrap();
                        ui.push_id((id, revision), |ui| {
                            if let (Some(wall), Some(working)) =
                                (object.wall.as_deref(), edit.wall.as_mut())
                            {
                                numbers(
                                    ui,
                                    t("Size", "尺寸"),
                                    wall_dimensions,
                                    working.size.each_mut().map(millimetres),
                                );
                                if let Some(hole) = working.aperture.as_mut() {
                                    let door = wall.aperture.is_some_and(|a| a[1] == 0.);
                                    next_group(ui);
                                    opening(ui, hole, door, cn);
                                }
                                next_group(ui);
                                if ui
                                    .add_enabled(
                                        !self.busy && working.changed_from(wall),
                                        chrome::dialog_primary(t("Update wall", "修改墙体"))
                                            .min_size(egui::vec2(104., ROW)),
                                    )
                                    .clicked()
                                {
                                    submit = Some(working.request(id, revision));
                                }
                                ui.weak(t(
                                    "Keep the original base and opening type.",
                                    "保留原基面和洞口类型。",
                                ));
                            } else if object.can_extrude() || object.local_height_mm.is_some() {
                                numbers(
                                    ui,
                                    t("Local Z", "局部 Z"),
                                    [""],
                                    [millimetres(&mut edit.height)],
                                );
                                let action = if object.can_extrude() {
                                    t("Extrude", "拉伸轮廓")
                                } else if component {
                                    t("Make unique and resize", "独立此实例并改高")
                                } else {
                                    t("Set local height", "修改局部高度")
                                };
                                let changed = object.local_height_mm.is_none_or(|old| {
                                    let scale = formo_api::Unit::Mm.metres();
                                    (old * scale) as f32 != (edit.height * scale) as f32
                                });
                                if ui
                                    .add_enabled(
                                        !self.busy && changed,
                                        chrome::dialog_primary(action)
                                            .min_size(egui::vec2(104., ROW)),
                                    )
                                    .clicked()
                                {
                                    let mut request = crate::native::building::resize(
                                        object,
                                        component,
                                        edit.height,
                                    );
                                    request.base = Some(revision.to_owned());
                                    submit = Some(Ok(request));
                                }
                            } else {
                                ui.weak(t(
                                    "No editable extrusion on this object.",
                                    "此对象没有可修改的拉伸尺寸。",
                                ));
                            }
                        });
                        ui.separator();
                        numbers(
                            ui,
                            t("Dim. gap", "标注偏距"),
                            [""],
                            [millimetres(&mut state.dimension_gap)],
                        );
                        ui.horizontal_wrapped(|ui| {
                            use formo_api::Axis;
                            for (axis, label) in [
                                (Axis::X, t("Dim X", "标注 X")),
                                (Axis::Y, t("Dim Y", "标注 Y")),
                                (Axis::Z, t("Dim Z", "标注 Z")),
                            ] {
                                if ui
                                    .add_enabled(!self.busy, egui::Button::new(label))
                                    .clicked()
                                {
                                    submit = Some(Ok(crate::native::building::dimension(
                                        id,
                                        axis,
                                        state.dimension_gap,
                                    )));
                                }
                            }
                        });
                        ui.weak(t(
                            "World axis · negative gap flips sides.",
                            "沿世界轴标注，负偏距可换边。",
                        ));
                        return;
                    }
                    let draft = &mut state.parts[state.page];
                    ui.push_id(state.page, |ui| {
                        if draft.part == Part::Wall
                            && let [id] = self.selected.as_slice()
                            && let Some(bounds) = self
                                .objects
                                .iter()
                                .find(|o| &o.id == id && o.editable)
                                .and_then(|o| o.bounds)
                        {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(t("Top bounds", "按选中件顶面"));
                                for (side, label) in [
                                    (Side::North, t("N", "北")),
                                    (Side::South, t("S", "南")),
                                    (Side::West, t("W", "西")),
                                    (Side::East, t("E", "东")),
                                ] {
                                    if ui.button(label).clicked()
                                        && let Err(error) = draft.along_top(bounds, side, cn)
                                    {
                                        self.error = Some(error);
                                    }
                                }
                            });
                            ui.weak(t(
                                "East and west inset by one wall thickness at each end.",
                                "东西墙两端各退一个墙厚。",
                            ));
                        }
                        field(ui, t("Name", "名称"), &mut draft.name);
                        next_group(ui);
                        numbers(
                            ui,
                            t("Position", "位置"),
                            ["X", "Y", "Z"],
                            draft.origin.each_mut().map(millimetres),
                        );
                        let dimensions = match draft.part {
                            Part::Slab => [t("Length", "长"), t("Width", "宽"), t("Thick.", "厚")],
                            Part::Wall => wall_dimensions,
                            Part::Columns => [
                                t("Width X", "宽 X"),
                                t("Depth Y", "深 Y"),
                                t("Height", "高"),
                            ],
                        };
                        numbers(
                            ui,
                            t("Size", "尺寸"),
                            dimensions,
                            draft.size.each_mut().map(millimetres),
                        );
                        if draft.part != Part::Slab {
                            next_group(ui);
                            let (area, _) = field_area(ui, t("Axis", "方向"), false);
                            let mut direction = ui.new_child(
                                egui::UiBuilder::new()
                                    .max_rect(area)
                                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
                            );
                            for (y, label) in [(false, "+X"), (true, "+Y")] {
                                let width = if y {
                                    direction.available_width()
                                } else {
                                    (area.width() - GAP) / 2.
                                };
                                let size = egui::vec2(width, ROW);
                                if chrome::text_tab(&mut direction, label, draft.along_y == y, size)
                                    .clicked()
                                {
                                    draft.along_y = y;
                                }
                            }
                        }
                        if draft.part == Part::Wall {
                            ui.horizontal_wrapped(|ui| {
                                ui.checkbox(&mut draft.opening, t("Opening", "洞口"));
                                if ui.button(t("Center door", "居中门洞")).clicked() {
                                    draft.centre_opening(true);
                                }
                                if ui.button(t("Center window", "居中窗洞")).clicked() {
                                    draft.centre_opening(false);
                                }
                            });
                            if draft.opening {
                                opening(ui, &mut draft.aperture, false, cn);
                            }
                        }
                        if draft.part == Part::Columns {
                            numbers(
                                ui,
                                t("Array", "阵列"),
                                [t("Count", "数量"), t("Pitch", "间距")],
                                [
                                    (
                                        f64::from(draft.count),
                                        egui::DragValue::new(&mut draft.count).range(1..=64),
                                    ),
                                    (
                                        draft.spacing,
                                        egui::DragValue::new(&mut draft.spacing).speed(1.),
                                    ),
                                ],
                            );
                        }
                        next_group(ui);
                        field(ui, t("Layer", "图层"), &mut draft.layer);
                        field(ui, t("Paint", "材质"), &mut draft.material);
                        next_group(ui);
                        ui.horizontal(|ui| {
                            if let Some(material) = self
                                .materials
                                .iter()
                                .find(|m| m.name == draft.material.trim())
                            {
                                let [r, g, b, _] = material.color;
                                ui.colored_label(egui::Color32::from_rgb(r, g, b), "■");
                                ui.label(t("In model", "已有材质"));
                            } else if !draft.material.trim().is_empty() {
                                ui.color_edit_button_srgb(&mut draft.rgb);
                                ui.label(t("New paint", "新材质"));
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui
                                        .add_enabled(
                                            !self.busy && self.session.is_some(),
                                            chrome::dialog_primary(t("Create", "创建"))
                                                .min_size(egui::vec2(76., ROW)),
                                        )
                                        .clicked()
                                    {
                                        submit = Some(draft.request(&self.layers, &self.materials));
                                    }
                                },
                            );
                        });
                        ui.weak(t(
                            "Uses the named layer as active.",
                            "创建时将指定图层设为活动层。",
                        ));
                    });
                },
            );
            next_group(ui);
        });
        if let Some(result) = submit {
            match result {
                Err(error) => self.error = Some(error),
                Ok(request) => {
                    state.created_from_form |= starter;
                    self.set_tool(super::Tool::Select);
                    self.submit_native(
                        ui.ctx(),
                        request,
                        Update::Edited {
                            select_result: true,
                            line: false,
                        },
                    );
                }
            }
        }
    }
}

#[test]
fn building_form_defaults_to_open_only_after_starting_a_document() {
    let ctx = egui::Context::default();
    let cc = eframe::CreationContext::_new_kittest(ctx.clone());
    let mut app = Workbench::build(&cc, "native:".into()).unwrap();
    app.chinese = false;
    for open in [false, true, false] {
        app.session = open.then(|| "new-document".into());
        let frame = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.set_width(317.);
                app.native_building(ui);
            });
        });
        let visible = |label: &str| {
            frame.shapes.iter().any(|entry| {
                matches!(&entry.shape, egui::Shape::Text(t) if t.galley.text() == label)
            })
        };
        assert!(visible("Building · mm"));
        assert_eq!(visible("Create"), open);
    }
}

#[test]
fn building_form_keeps_the_inspector_width_for_every_page() {
    let ctx = egui::Context::default();
    let cc = eframe::CreationContext::_new_kittest(ctx.clone());
    let mut app = Workbench::build(&cc, "native:".into()).unwrap();
    app.session = Some("building-test".into());
    for (scale, width) in [
        (0.875, 317.),
        (0.875, 361.),
        (0.875, 271.),
        (1., 361.),
        (1.125, 361.),
        (1.125, 260.),
        (1.25, 350.),
    ] {
        ctx.set_pixels_per_point(scale);
        for cn in [false, true] {
            app.chinese = cn;
            app.construction = Some(Inputs::new(cn));
            for page in 0..4 {
                app.construction.as_mut().unwrap().page = page;
                let _ = ctx.run(egui::RawInput::default(), |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.allocate_ui(egui::vec2(width, 600.), |ui| {
                            let before = ui.available_width();
                            assert!((before - width).abs() < 0.1);
                            app.native_building(ui);
                            let after = ui.available_width();
                            assert_eq!(after, before, "scale {scale}, page {page}, Chinese {cn}");
                        });
                    });
                });
            }
        }
    }
}

#[test]
fn building_form_keeps_a_long_edit_inside_one_cell() {
    use egui::{Event, Modifiers, PointerButton, RawInput, Shape};
    let ctx = egui::Context::default();
    chrome::setup(&ctx);
    let mut values = [123., 456., 789.];
    let mut draw = |events| {
        let input = RawInput {
            events,
            ..Default::default()
        };
        ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.set_width(260.);
                numbers(
                    ui,
                    "Position",
                    ["X", "Y", "Z"],
                    values.each_mut().map(millimetres),
                );
            });
        })
    };
    let field = |frame: &egui::FullOutput, prefix: &str| {
        frame
            .shapes
            .iter()
            .find_map(|entry| match &entry.shape {
                Shape::Text(t) if t.galley.text().starts_with(prefix) => Some(entry.clip_rect),
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing value {prefix}"))
    };
    let initial = draw(vec![]);
    let target = field(&initial, "456");
    let point = target.center();
    let button = |pressed| Event::PointerButton {
        pos: point,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    draw(vec![Event::PointerMoved(point), button(true)]);
    draw(vec![button(false)]);
    draw(vec![]);
    let input = "-123456.7891";
    let active = draw(vec![Event::Text(input.into())]);
    let text = field(&active, input);
    assert!(target.expand(1.).contains_rect(text));
    assert_eq!(field(&initial, "789"), field(&active, "789"));
    let settled = draw(vec![]);
    let typed = settled
        .shapes
        .iter()
        .find(|s| matches!(&s.shape, Shape::Text(t) if t.galley.text() == input))
        .unwrap();
    let bounds = typed.shape.visual_bounding_rect();
    assert!(
        bounds.right() <= target.right() + 1.,
        "{bounds:?} outside {target:?}"
    );
    assert_eq!(values, [123., -123456.7891, 789.]);
}

#[test]
fn building_form_aligns_painted_values_and_text_fields() {
    let ctx = egui::Context::default();
    let cc = eframe::CreationContext::_new_kittest(ctx.clone());
    let mut app = Workbench::build(&cc, "native:".into()).unwrap();
    app.session = Some("building-test".into());
    for (scale, width) in [(0.875, 260.), (0.875, 317.), (1., 350.), (1.125, 271.), (1.25, 361.)] {
        ctx.set_pixels_per_point(scale);
        for cn in [false, true] {
            app.chinese = cn;
            for page in 0..3 {
                let mut inputs = Inputs::new(cn);
                inputs.page = page;
                let draft = &mut inputs.parts[page];
                draft.origin = [101.5, 202.5, 303.5];
                draft.size = [4000.5, 5000.5, 6000.5];
                draft.name = "A101".into();
                draft.layer = "B202".into();
                draft.material = "C303".into();
                app.construction = Some(inputs);
                let frame = ctx.run(egui::RawInput::default(), |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.allocate_ui(egui::vec2(width, 960.), |ui| {
                            assert!((ui.available_width() - width).abs() < 0.1);
                            app.native_building(ui);
                        });
                    });
                });
                // Find actual frames around the rendered text, not ideal layout slots.
                let field = |value: &str| {
                    let text = frame
                        .shapes
                        .iter()
                        .find_map(|entry| match &entry.shape {
                            egui::Shape::Text(t) if t.galley.text() == value => Some(t),
                            _ => None,
                        })
                        .unwrap_or_else(|| {
                            panic!(
                                "missing {value} on page {page}, {width}pt, {scale}, Chinese {cn}"
                            )
                        });
                    let center = text.pos + text.galley.size() * 0.5;
                    let rect = frame
                        .shapes
                        .iter()
                        .find_map(|entry| match &entry.shape {
                            egui::Shape::Rect(r)
                                if r.rect.contains(center)
                                    && (r.rect.height() - ROW).abs() < 0.1 =>
                            {
                                Some(r.rect)
                            }
                            _ => None,
                        })
                        .unwrap_or_else(|| panic!("missing input frame around {value}"));
                    (rect, text.pos.y)
                };
                let first = ["101.5", "202.5", "303.5"].map(field);
                let second = ["4000.5", "5000.5", "6000.5"].map(field);
                let near = |a: f32, b: f32| {
                    assert!(
                        (a - b).abs() < 0.1,
                        "{a} vs {b} on page {page}, {width}pt, {scale}, Chinese {cn}"
                    )
                };
                for cells in [first, second] {
                    for (i, (rect, y)) in cells.into_iter().enumerate() {
                        near(rect.top(), cells[0].0.top());
                        near(rect.bottom(), cells[0].0.bottom());
                        near(rect.width(), first[0].0.width());
                        near(rect.left(), first[i].0.left());
                        near(rect.right(), first[i].0.right());
                        near(y, cells[0].1);
                        if i > 0 {
                            near(rect.left() - cells[i - 1].0.right(), GAP);
                        }
                    }
                }
                for (rect, _) in ["A101", "B202", "C303"].map(field) {
                    near(rect.left(), first[0].0.left());
                    near(rect.right(), first[2].0.right());
                }
                assert!(second[0].0.top() - first[0].0.bottom() >= GROUP_GAP);
            }
        }
    }
}
