//! Native terrain palette. Hit testing and level changes stay local until the final click.
use super::*;
use crate::viewport::ConstructionPoint;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Grid,
    Deform,
    Stamp,
    Drape,
    Height,
}
use Kind::*;

pub(super) struct Sculpt {
    kind: Option<Kind>,
    hit: Option<[f32; 3]>,
    target: Option<String>,
    shape: Option<String>,
    cell: f32,
    relief: f32,
    radius: f32,
    slope: f32,
}

impl Default for Sculpt {
    fn default() -> Self {
        Self {
            kind: None,
            hit: None,
            target: None,
            shape: None,
            cell: 1.,
            relief: 0.,
            radius: 3.,
            slope: 1.,
        }
    }
}

impl Sculpt {
    pub(super) fn cancel(&mut self) -> bool {
        self.hit = None;
        self.target = None;
        self.shape = None;
        self.kind.take().is_some()
    }
    pub(super) fn active(&self) -> bool {
        self.kind.is_some()
    }
    pub(super) fn tool(&self) -> Option<ViewportTool<'static>> {
        Some(match (self.kind?, self.hit) {
            (Grid, Some(position)) => ViewportTool::TerrainGrid(position),
            (Grid, None) => ViewportTool::GuidePoint,
            (Height, None) => ViewportTool::TerrainHeight,
            (_, Some(p)) => ViewportTool::TerrainLift(p),
            _ => ViewportTool::Paint,
        })
    }
    pub(super) fn hint(&self, zh: bool) -> Option<&'static str> {
        let (en, cn) = match (self.kind?, self.hit) {
            (Grid, None) => (
                "Click a corner. Enter cell size or cell and relief.",
                "单击起点。可输入格距或格距和起伏。",
            ),
            (Grid, Some(_)) => (
                "Click the opposite corner or enter dimensions.",
                "单击对角或输入长宽。",
            ),
            (Stamp, _) if self.shape.is_none() => ("Pick the footprint face.", "单击独立轮廓面。"),
            (Height, None) => (
                "Click a contour line or guide point.",
                "单击等高线或辅助点。",
            ),
            (Drape, _) => (
                "Click the terrain under the selected edges.",
                "单击所选边下方的地形。",
            ),
            (_, None) => ("Click the ground to shape.", "单击要编辑的地面。"),
            (_, Some(_)) => (
                "Move vertically and click, or enter a height.",
                "上下移动后单击，或输入高度。",
            ),
        };
        Some(if zh { cn } else { en })
    }
}

impl Workbench {
    pub(in crate::app) fn terrain_cursor(&self) -> &'static str {
        match self.terrain.sculpt.kind {
            Some(Grid) => "terrain_grid",
            Some(Deform) => "terrain_deform",
            Some(Stamp) => "terrain_stamp",
            Some(Drape) => "terrain_drape",
            Some(Height) => "terrain_height",
            None => "geopath",
        }
    }

    pub(super) fn sculpt_palette(&mut self, ui: &mut Ui) {
        let current = self.terrain.sculpt.kind;
        chrome::combo_box("terrain-tools")
            .width(ui.available_width().min(224.0))
            .height(chrome::menu_list_height(312.0))
            .selected_text(match current {
                Some(Grid) => self.t("Grid", "网格地形"),
                Some(Deform) => self.t("Deform", "起伏"),
                Some(Stamp) => self.t("Stamp", "平台"),
                Some(Drape) => self.t("Drape", "投影"),
                Some(Height) => self.t("Set height", "设置高程"),
                None => self.t("Shape terrain…", "地形工具…"),
            })
            .show_ui(ui, |ui| {
                for (mode, en, zh) in [
                    (Grid, "Create grid", "创建网格"),
                    (Deform, "Deform ground", "调整起伏"),
                    (Stamp, "Stamp platform", "创建平台"),
                    (Drape, "Drape edges", "投影边线"),
                    (Height, "Set height", "设置高程"),
                ] {
                    if chrome::menu_row(ui, self.t(en, zh), "", current == Some(mode), true)
                        .clicked()
                    {
                        self.set_tool(crate::app::Tool::Select);
                        if current != Some(mode) {
                            self.terrain.sculpt.kind = Some(mode);
                        }
                        ui.close();
                    }
                }
                ui.separator();
                for (op, en, zh) in [
                    ("terrain_points", "From points", "从测量点生成"),
                    ("terrain_contours", "From contours", "从等高线生成"),
                ] {
                    if chrome::menu_row(ui, self.t(en, zh), "", false, true).clicked() {
                        self.set_tool(crate::app::Tool::Select);
                        self.edit(ui.ctx(), json!({"op":op,"ids":self.selected,"size":0}));
                        ui.close();
                    }
                }
            });
        ui.add_space(8.);
    }

    pub(in crate::app) fn sculpt_value(&self) -> Option<(&'static str, String)> {
        if self.panel != Panel::Terrain {
            return None;
        }
        let s = &self.terrain.sculpt;
        let (en, zh, value) = match (s.kind?, s.hit) {
            (Grid, None) => ("Cell", "格距", s.cell),
            (Grid, Some(_)) => ("Size", "尺寸", s.cell),
            (Deform, None) => ("Radius", "半径", s.radius),
            (Stamp, None) => ("Slope width", "坡宽", s.slope),
            (Height, None) | (Drape, _) => return None,
            _ => ("Height", "高度", 0.),
        };
        Some((self.t(en, zh), self.units.length(value)))
    }

    pub(in crate::app) fn finish_sculpt_value(&mut self, ctx: &Context, values: &[f32]) -> bool {
        let s = &mut self.terrain.sculpt;
        if !values.iter().all(|n| n.is_finite()) {
            return false;
        }
        let v = values[0];
        match (s.kind, s.hit, values) {
            (Some(Grid), None, [_] | [_, _])
                if v >= 0.001 && values.get(1).is_none_or(|h| *h >= 0.) =>
            {
                s.cell = v;
                s.relief = values.get(1).copied().unwrap_or(0.);
            }
            (Some(Deform), None, [_]) if v >= 0.001 => s.radius = v,
            (Some(Stamp), None, [_]) if v >= 0. => s.slope = v,
            (Some(Grid), Some([x, y, z]), [w, h]) if w.abs() > 1e-5 && h.abs() > 1e-5 => {
                self.finish_sculpt(ctx, [x + w, y + h, z])
            }
            (Some(Deform | Stamp | Height), Some([x, y, z]), [_]) => {
                let height = if s.kind == Some(Deform) { z + v } else { v };
                self.finish_sculpt(ctx, [x, y, height]);
            }
            _ => return false,
        }
        true
    }

    pub(super) fn sculpt_click(&mut self, ctx: &Context, response: &ViewportResponse) {
        let Some(point) = response.point.filter(|_| response.clicked) else {
            return;
        };
        let s = &mut self.terrain.sculpt;
        if s.hit.is_some() {
            self.finish_sculpt(ctx, point.position);
            return;
        }
        let Some(kind) = s.kind else { return };
        if kind == Grid {
            s.hit = Some(point.position);
            return;
        }
        let Some(id) = response.object.clone() else {
            return;
        };
        if kind == Stamp && s.shape.is_none() {
            if self.objects.iter().any(|o| o.id == id && o.kind == "face") {
                s.shape = Some(id);
            } else {
                self.error = Some(self.t("Choose a loose face.", "请选择一个独立面。").into());
            }
            return;
        }
        s.target = Some(id);
        s.hit = Some(point.position);
        if kind == Drape {
            self.finish_sculpt(ctx, point.position);
        }
    }

    fn finish_sculpt(&mut self, ctx: &Context, end: [f32; 3]) {
        let s = &self.terrain.sculpt;
        let (Some(kind), Some(start)) = (s.kind, s.hit) else {
            return;
        };
        let op = match kind {
            Grid => {
                json!({"op":"terrain_grid","start":start,"end":end,"cell":s.cell,"relief":s.relief})
            }
            Deform => {
                json!({"op":"terrain_deform","target":s.target,"start":start,"height":end[2]-start[2],"radius":s.radius})
            }
            Stamp => {
                json!({"op":"terrain_stamp","target":s.target,"footprint":s.shape,"height":end[2],"slope":s.slope})
            }
            Drape => json!({"op":"terrain_drape","target":s.target,"ids":self.selected}),
            Height => json!({"op":"terrain_height","id":s.target,"height":end[2]}),
        };
        self.cancel_terrain_placement();
        self.edit(ctx, op);
    }

    pub(super) fn paint_sculpt(&self, ui: &Ui, response: &ViewportResponse) {
        let s = &self.terrain.sculpt;
        let Some(ConstructionPoint { position, .. }) = response.point else {
            return;
        };
        self.viewport.terrain_preview(
            ui.painter(),
            self.terrain_cursor(),
            s.hit,
            position,
            if s.kind == Some(Grid) {
                s.cell
            } else {
                s.radius
            },
            s.shape.as_deref(),
        );
    }
}
