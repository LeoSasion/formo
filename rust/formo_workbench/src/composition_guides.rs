use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Ui};
use serde::{Deserialize, Serialize};

use super::Workbench;
use crate::chrome;

const GOLDEN: f32 = 0.618_034;
const PHI: f32 = 1.0 + GOLDEN;
const FLIP_H: u8 = 1;
const FLIP_V: u8 = 2;
const TURN_90: u8 = 4;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CompositionGuide {
    Thirds,
    Golden,
    Grid,
    Diagonals,
    GoldenTriangle,
    Spiral,
    Centre,
}

impl CompositionGuide {
    fn labels(self) -> (&'static str, &'static str) {
        match self {
            Self::Thirds => ("Rule of thirds", "三分法"),
            Self::Golden => ("Golden ratio", "黄金分割"),
            Self::Grid => ("Grid", "方格"),
            Self::Diagonals => ("Diagonals", "对角线"),
            Self::GoldenTriangle => ("Golden triangle", "黄金三角"),
            Self::Spiral => ("Golden spiral", "黄金螺旋"),
            Self::Centre => ("Centre", "中心"),
        }
    }

    fn turn_mask(self) -> u8 {
        match self {
            Self::GoldenTriangle => FLIP_H | FLIP_V,
            Self::Spiral => FLIP_H | FLIP_V | TURN_90,
            _ => 0,
        }
    }
}

impl Workbench {
    pub(super) fn composition_menu(&mut self, ui: &mut Ui) {
        use CompositionGuide::*;
        ui.menu_button(self.t("Composition Guides", "构图辅助线"), |ui| {
            let (active, turn) = self.viewport.composition_guide();
            for guide in [
                None,
                Some(Thirds),
                Some(Golden),
                Some(Grid),
                Some(Diagonals),
                Some(GoldenTriangle),
                Some(Spiral),
                Some(Centre),
            ] {
                let (en, zh) = guide
                    .map(CompositionGuide::labels)
                    .unwrap_or(("No guides", "无辅助线"));
                if chrome::menu_row(ui, self.t(en, zh), "", active == guide, !self.busy).clicked() {
                    if self.viewport.set_composition_guide(guide, turn) {
                        self.mark_document_changed();
                    }
                    ui.close();
                }
            }
            if let Some(guide) = active {
                let allowed = guide.turn_mask();
                if allowed == 0 {
                    return;
                }
                ui.separator();
                for (part, en, zh) in [
                    (FLIP_H, "Flip horizontally", "水平翻转"),
                    (FLIP_V, "Flip vertically", "垂直翻转"),
                    (TURN_90, "Rotate 90°", "旋转 90°"),
                ] {
                    if allowed & part != 0
                        && chrome::menu_row(ui, self.t(en, zh), "", turn & part != 0, !self.busy)
                            .clicked()
                    {
                        if self
                            .viewport
                            .set_composition_guide(Some(guide), turn ^ part)
                        {
                            self.mark_document_changed();
                        }
                        ui.close();
                    }
                }
            }
        });
    }
}

pub(crate) fn paint(painter: &egui::Painter, frame: Rect, guide: CompositionGuide, turn: u8) {
    if !frame.is_positive() {
        return;
    }
    let paths = paths(frame, guide, turn);
    let painter = painter.with_clip_rect(frame.intersect(painter.clip_rect()));
    for stroke in [
        Stroke::new(2.2_f32, Color32::from_black_alpha(90)),
        Stroke::new(1.0_f32, Color32::from_white_alpha(200)),
    ] {
        for path in &paths {
            if let [a, b] = path.as_slice() {
                painter.line_segment([*a, *b], stroke);
            } else {
                painter.add(egui::Shape::line(path.clone(), stroke));
            }
        }
    }
}

fn paths(area: Rect, guide: CompositionGuide, turn: u8) -> Vec<Vec<Pos2>> {
    use CompositionGuide::*;
    let turn = turn & guide.turn_mask();
    let point = |x, y| {
        let x = if turn & FLIP_H != 0 { 1.0 - x } else { x };
        let y = if turn & FLIP_V != 0 { 1.0 - y } else { y };
        egui::pos2(
            area.left() + x * area.width(),
            area.top() + y * area.height(),
        )
    };
    let fractions: &[f32] = match guide {
        Thirds => &[1.0 / 3.0, 2.0 / 3.0],
        Golden => &[1.0 - GOLDEN, GOLDEN],
        Grid => &[0.25, 0.5, 0.75],
        Centre => &[0.5],
        Diagonals => {
            return vec![
                vec![point(0.0, 0.0), point(1.0, 1.0)],
                vec![point(0.0, 1.0), point(1.0, 0.0)],
            ];
        }
        GoldenTriangle => {
            let start = point(0.0, 0.0);
            let end = point(1.0, 1.0);
            let diagonal = end - start;
            let foot =
                |p: Pos2| start + diagonal * ((p - start).dot(diagonal) / diagonal.length_sq());
            let top = point(1.0, 0.0);
            let bottom = point(0.0, 1.0);
            return vec![
                vec![start, end],
                vec![top, foot(top)],
                vec![bottom, foot(bottom)],
            ];
        }
        Spiral => {
            let landscape = (area.width() >= area.height()) != (turn & TURN_90 != 0);
            return spiral(|x, y| {
                if landscape {
                    point(x / PHI, y)
                } else {
                    point(y, x / PHI)
                }
            });
        }
    };
    fractions
        .iter()
        .flat_map(|&f| {
            [
                vec![point(f, 0.0), point(f, 1.0)],
                vec![point(0.0, f), point(1.0, f)],
            ]
        })
        .collect()
}

fn spiral(point: impl Fn(f32, f32) -> Pos2) -> Vec<Vec<Pos2>> {
    let (mut x, mut y, mut width, mut height) = (0.0, 0.0, PHI, 1.0_f32);
    let mut paths = Vec::new();
    for step in 0..10 {
        let side = width.min(height);
        let (cx, cy, cut) = match step % 4 {
            0 => {
                let edge = x + side;
                x = edge;
                width -= side;
                (edge, y + side, [point(edge, y), point(edge, y + side)])
            }
            1 => {
                let edge = y + side;
                y = edge;
                height -= side;
                (x, edge, [point(x, edge), point(x + side, edge)])
            }
            2 => {
                width -= side;
                let edge = x + width;
                (edge, y, [point(edge, y), point(edge, y + side)])
            }
            _ => {
                height -= side;
                let edge = y + height;
                (x + side, edge, [point(x, edge), point(x + side, edge)])
            }
        };
        let start = 180.0 - 90.0 * step as f32;
        let arc = (0..=12)
            .map(|sample| {
                let angle = (start - 90.0 * sample as f32 / 12.0).to_radians();
                point(cx + side * angle.cos(), cy - side * angle.sin())
            })
            .collect();
        paths.push(arc);
        paths.push(cut.to_vec());
    }
    paths
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guide_paths_use_the_frame_and_keep_all_spiral_orientations_inside() {
        let area = Rect::from_min_max(egui::pos2(20.0, 40.0), egui::pos2(320.0, 190.0));
        let thirds = paths(area, CompositionGuide::Thirds, 0);
        assert_eq!(
            thirds[0],
            [egui::pos2(120.0, 40.0), egui::pos2(120.0, 190.0)]
        );
        assert_eq!(thirds.len(), 4);
        let golden = paths(area, CompositionGuide::Golden, 0);
        assert!((golden[2][0].x - (area.left() + GOLDEN * area.width())).abs() < 1e-4);
        for turn in 0..8 {
            let guide = paths(area, CompositionGuide::Spiral, turn);
            assert!(
                guide
                    .iter()
                    .flatten()
                    .all(|p| area.expand(0.001).contains(*p))
            );
        }
        assert_ne!(
            paths(area, CompositionGuide::Spiral, TURN_90),
            paths(area, CompositionGuide::Spiral, 0)
        );
    }
}
