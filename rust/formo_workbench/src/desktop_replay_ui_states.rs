// SPDX-License-Identifier: GPL-3.0-or-later
//! Inspect transient workbench states without saving a model or a preference.
use super::{
    Context, Event, Key, Modifiers, RawInput, Replay, check, egui, key, preferences::click,
};
use crate::app::{Action, Dialog, Panel};
use crate::viewport::CubeFace;

pub(super) const START: u16 = 21613 + super::appearance::STEPS;
pub(super) const END: u16 = START + 82;
const FILE: &str = "ui-states.fm";

// File hover is a per-frame state. Keep it through the two idle frames used
// for screenshot readback. Never synthesize a drop or access a real file.
pub(super) fn hold_file_hover(raw: &mut RawInput, next_phase: u16) {
    let file = match next_phase.checked_sub(START) {
        Some(17) => "Plan.fm",
        Some(18) => "Plan.txt",
        _ => return,
    };
    raw.hovered_files.push(egui::HoveredFile {
        path: Some(file.into()),
        ..Default::default()
    });
}

// Use only visible labels from the last painted frame. A menu or dialog can
// obscure a control with the same name on the workbench behind it.
pub(super) fn observe(ctx: &Context) {
    let mut layers = ctx.memory(|m| m.layer_ids().collect::<Vec<_>>());
    // The drop overlay uses a foreground painter with no interactive egui Area.
    let drop_layer = egui::LayerId::new(egui::Order::Foreground, egui::Id::new("file-drop"));
    if !layers.contains(&drop_layer) {
        layers.push(drop_layer);
    }
    let labels = ctx.graphics(|g| {
        layers
            .iter()
            .filter_map(|layer| g.get(*layer))
            .flat_map(|list| list.all_entries())
            .filter_map(|entry| {
                let egui::Shape::Text(t) = &entry.shape else {
                    return None;
                };
                let center = t.pos + t.galley.size() * 0.5;
                entry
                    .clip_rect
                    .contains(center)
                    .then(|| (t.galley.text().to_owned(), center))
            })
            .collect::<Vec<_>>()
    });
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(FILE), labels));
}

impl Replay {
    pub(super) fn ui_states_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        let id = egui::Id::new(FILE);
        if n == 0 {
            let original = (
                self.app.panel,
                self.app.inspector_open,
                self.app.rail_tools.clone(),
            );
            ctx.data_mut(|d| d.insert_temp(id.with("original"), original));
            return self.child_values_cycle(ctx, raw, 0, FILE);
        }
        let revision = self
            .app
            .modeling
            .revision()
            .ok_or("missing revision")?
            .to_owned();
        if n == 1 {
            ctx.data_mut(|d| d.insert_temp(id.with("revision"), revision.clone()));
        }
        if n <= 80 {
            check(
                self.app.document_path.as_ref() == Some(&self.path.with_file_name(FILE))
                    && !self.app.dirty
                    && self.app.objects.is_empty()
                    && ctx.data(|d| d.get_temp::<String>(id.with("revision"))) == Some(revision),
                "transient UI changed the isolated document",
            )?;
        }
        let labels = ctx
            .data(|d| d.get_temp::<Vec<(String, egui::Pos2)>>(id))
            .unwrap_or_default();
        let find = |en: &str, zh: &str| {
            labels
                .iter()
                .rev()
                .find(|(s, _)| s == self.app.t(en, zh))
                .map(|(_, p)| *p)
                .ok_or_else(|| format!("ui-states {n}: missing {en} among {labels:?}"))
        };
        let press = |raw: &mut RawInput, first, en, zh| {
            let pos = find(en, zh)?;
            ctx.data_mut(|d| d.insert_temp(egui::Id::new("qa-ui-target"), pos));
            click(ctx, raw, n - first, "qa-ui-target")
        };
        let capture = |name: &str| {
            let path = self.path.with_file_name(format!("ui-states-{name}.png"));
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
        };
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        eprintln!("ui-states {n}");
        match n {
            1 => capture("home"),
            2..=4 => click(ctx, raw, n - 2, "qa-main-menu")?,
            5 => {
                find("Camera", "相机")?;
                capture("menu");
            }
            6 => raw
                .events
                .push(Event::PointerMoved(find("Camera", "相机")?)),
            10 => {
                find("Standard Views", "标准视图")?;
                find("Isometric", "等轴测")?;
                for side in CubeFace::ALL {
                    let (_, en, zh, _) = side.properties();
                    find(en, zh)?;
                }
                check(
                    self.app.viewport.standard_view() != Some(CubeFace::Top),
                    "start away from top",
                )?;
                capture("camera");
            }
            11..=13 => press(raw, 11, "Top", "顶部")?,
            15 => {
                check(
                    self.app.viewport.standard_view() == Some(CubeFace::Top)
                        && !egui::Popup::is_any_open(ctx),
                    "selecting Top sets the viewport and closes the camera menu",
                )?;
                capture("top");
            }
            16 => capture("hover"),
            17 => {
                find("Drop to open a model", "松开以打开模型")?;
                find("Plan.fm", "Plan.fm")?;
                capture("unsupported");
            }
            18 => {
                find("Unsupported file type", "格式不支持")?;
                find("Plan.txt", "Plan.txt")?;
                self.app.run(ctx, Action::CustomizeRail);
            }
            21 => {
                check(
                    matches!(self.app.dialog, Some(Dialog::Rail(_)))
                        && !labels
                            .iter()
                            .any(|(s, _)| s == "Plan.fm" || s == "Plan.txt"),
                    "toolbar editor after leaving the drop target",
                )?;
                capture("toolbar");
            }
            22 | 58 | 63 | 68 | 73 => key(raw, Key::Escape, Modifiers::NONE),
            23 => {
                check(self.app.dialog.is_none(), "cancel toolbar")?;
                self.app.run(ctx, Action::ShowPanel(Panel::Display));
            }
            26 => {
                check(
                    self.app.panel == Panel::Display && self.app.inspector_visible(ctx),
                    "display",
                )?;
                capture("display");
            }
            27 => self.app.run(ctx, Action::StyleLibrary),
            29..=31 => press(raw, 29, "Edit", "编辑")?,
            33 => {
                find("Edge settings", "边线设置")?;
                capture("styles");
            }
            34..=36 => press(raw, 34, "Edge settings", "边线设置")?,
            40..=42 => press(raw, 40, "Watermark settings", "水印设置")?,
            46 => {
                find("Display watermarks", "显示水印")?;
                capture("watermarks");
            }
            47 => self.app.run(ctx, Action::ShowPanel(Panel::Components)),
            49 => {
                check(
                    self.app.panel == Panel::Components && self.app.inspector_visible(ctx),
                    "components",
                )?;
                capture("components");
            }
            50 => self.app.run(ctx, Action::MaterialLibrary),
            52 => {
                check(self.app.materials_modal(), "material library")?;
                capture("materials");
            }
            53..=55 => press(raw, 53, "New Color", "新建纯色")?,
            56 => raw
                .events
                .push(Event::Text(self.app.t("Pale stone", "浅色石材").to_owned())),
            57 => {
                find("New material", "新建材质")?;
                find("Color", "颜色")?;
                find("Pale stone", "浅色石材")?;
                find("Choose…", "选择…")?;
                capture("new-color");
            }
            59 => {
                check(!self.app.materials_modal(), "cancel new material")?;
                self.app.run(ctx, Action::Shortcuts);
            }
            62 => {
                check(
                    matches!(self.app.dialog, Some(Dialog::Shortcuts)),
                    "shortcuts",
                )?;
                capture("shortcuts");
            }
            64 => {
                check(self.app.dialog.is_none(), "cancel shortcuts")?;
                key(raw, Key::U, ctrl);
            }
            67 => {
                check(self.app.units_modal(), "document units")?;
                capture("units");
            }
            69 => {
                check(!self.app.units_modal(), "cancel document units")?;
                key(raw, Key::Comma, ctrl);
            }
            72 => {
                check(self.app.import_modal(), "preferences")?;
                capture("preferences");
            }
            75 => {
                check(!self.app.import_modal(), "cancel preferences")?;
                self.app.run(ctx, Action::CameraSettings);
            }
            77..=79 => {
                if n == 77 {
                    check(self.app.camera_open, "open camera settings")?;
                    find("Camera Settings", "相机设置")?;
                    find("Reset lens", "重置镜头")?;
                    capture("lens");
                }
                press(raw, 77, "Close", "关闭")?;
            }
            80 => {
                let (panel, open, tools) = ctx
                    .data(|d| {
                        d.get_temp::<(Panel, Option<bool>, Vec<super::Tool>)>(id.with("original"))
                    })
                    .ok_or("missing original panel")?;
                check(
                    !self.app.camera_open && self.app.rail_tools == tools,
                    "close camera settings and retain tools",
                )?;
                self.app.panel = panel;
                self.app.inspector_open = open;
                self.app.run(ctx, Action::CloseProject);
            }
            81 => check(
                self.app.document_path.as_ref() == Some(&self.path),
                "return to seed project",
            )?,
            _ => {}
        }
        Ok(())
    }
}
