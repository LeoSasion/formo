use eframe::egui::{self, Context, Key, Modifiers, RichText, Sense, Ui, Vec2};
use glam::Vec3;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Gesture, Panel, Tool, Workbench, drafting::committed_field};
use crate::{
    chrome,
    viewport::{BoxDrag, SectionBoxFrame, ViewportResponse, ViewportTool},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum AnnotationTool {
    Section,
    Dimension,
    Text,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub(crate) struct AnnotationSnapshot {
    sections: Vec<Section>,
    boxes: Vec<SectionBox>,
    dimensions: Vec<Dimension>,
    labels: Vec<Label>,
    style: Style,
}

#[cfg(not(target_arch = "wasm32"))]
impl AnnotationSnapshot {
    pub(crate) fn push_dimension(
        &mut self,
        id: &str,
        label: &str,
        measured: String,
        text: &str,
        layer: Option<String>,
        editable: bool,
    ) {
        self.dimensions.push(Dimension {
            layer,
            id: id.into(),
            label: label.into(),
            measured,
            text: text.into(),
            editable,
        });
    }
    pub(crate) fn push_leader(&mut self, index: usize, text: &str, layer: Option<String>, editable: bool) {
        self.labels.push(Label {
            layer,
            id: format!("label:{index}"),
            text: text.into(),
            editable,
        });
    }

    pub(crate) fn native(
        rows: &[formo_core::model::cuts::Section],
        drawing: &formo_core::model::display::Drawing<'_>,
    ) -> Self {
        use formo_core::model::cuts::Shape;
        let aids = drawing.aids;
        let default;
        let style = match drawing.dimension_style {
            Some(style) => style,
            None => {
                default = formo_core::model::display::DimensionStyle::initial(drawing.units);
                &default
            }
        };
        let mut data = Self {
            style: Style {
                length: style.units.clone(),
                precision: style.decimals,
                units: formo_api::DocumentUnits::LENGTHS
                    .iter()
                    .map(|s| s.to_string())
                    .collect(),
                font_size: style.font_size,
                ends: style.ends.clone(),
                show_unit: style.show_unit,
                color: style.color,
                base_step_mm: style.base_step_mm,
            },
            ..Self::default()
        };
        for s in rows {
            let uid = s.id;
            let name = s.name.clone();
            let active = s.active && aids.show_section_cuts;
            let frame = s.frame && aids.show_section_planes;
            let fill_pattern = json!(s.pattern).as_str().unwrap().to_owned();
            match &s.shape {
                Shape::Plane { plane, symbol } => {
                    // A named view can override the document's layer visibility.
                    // Hiding the frame alone never turns the cut off.
                    let layer = s.layer_name();
                    let shown = drawing.layers.iter().find(|l| l.name == layer && l.visible);
                    data.sections.push(Section {
                        uid,
                        name,
                        layer: layer.to_owned(),
                        active: active && shown.is_some(),
                        frame: frame && shown.is_some(),
                        fill_pattern,
                        style: CutStyle {
                            color: s.color,
                            spacing: s.spacing,
                        },
                        symbol: symbol.clone(),
                        point: plane.origin.map(|v| v as f32),
                        normal: plane.normal.map(|v| v as f32),
                        editable: shown.is_some_and(|l| !l.locked),
                    });
                }
                Shape::Box { lo, hi } => data.boxes.push(SectionBox {
                    precise: Some([*lo, *hi]),
                    cut_enabled: s.active,
                    geometry: SectionBoxFrame {
                        uid,
                        lo: lo.map(|v| v as f32),
                        hi: hi.map(|v| v as f32),
                    },
                    name,
                    active,
                    frame,
                    fill_pattern,
                    style: CutStyle {
                        color: s.color,
                        spacing: s.spacing,
                    },
                }),
            }
        }
        data
    }

    pub(crate) fn visible_plane(&self, id: u64) -> Option<(bool, bool)> {
        // Native cuts are in strictly increasing UID order, even after filtering boxes.
        let index = self.sections.binary_search_by_key(&id, |s| s.uid).ok()?;
        let plane = &self.sections[index];
        plane.frame.then_some((plane.active, plane.editable))
    }
}

#[derive(Clone, Deserialize)]
struct Section {
    uid: u64,
    name: String,
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    layer: String,
    symbol: String,
    point: [f32; 3],
    normal: [f32; 3],
    active: bool,
    frame: bool,
    editable: bool,
    fill_pattern: String,
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    style: CutStyle,
}

#[derive(Clone, Deserialize, PartialEq)]
struct SectionBox {
    #[serde(flatten)]
    geometry: SectionBoxFrame,
    #[serde(skip)]
    precise: Option<[[f64; 3]; 2]>,
    #[serde(skip)]
    cut_enabled: bool,
    name: String,
    active: bool,
    frame: bool,
    fill_pattern: String,
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    style: CutStyle,
}

#[derive(Clone, Deserialize)]
struct Dimension {
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    layer: Option<String>,
    id: String,
    label: String,
    #[serde(default)]
    measured: String,
    text: String,
    editable: bool,
}

#[derive(Clone, Deserialize)]
struct Label {
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    layer: Option<String>,
    id: String,
    text: String,
    editable: bool,
}

#[derive(Clone, Deserialize)]
#[serde(default)]
struct Style {
    ends: String,
    length: String,
    precision: u8,
    show_unit: bool,
    units: Vec<String>,
    font_size: u8,
    color: [u8; 3],
    base_step_mm: f64,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            ends: "arrow".into(),
            length: "m".into(),
            precision: 2,
            show_unit: true,
            units: vec!["m".into()],
            font_size: 9,
            color: [45, 55, 75],
            base_step_mm: 8.0,
        }
    }
}

struct BoxMotion {
    drag: BoxDrag,
    slot: usize,
    session: String,
    revision: String,
    #[cfg(not(target_arch = "wasm32"))]
    overlay: Option<crate::viewport::SectionOverlay>,
}

impl BoxMotion {
    fn matches(&self, app: &Workbench) -> bool {
        self.slot == app.viewport.slot()
            && app.session.as_ref() == Some(&self.session)
            && app.modeling.revision() == Some(self.revision.as_str())
    }
}

impl Annotations {
    pub(super) fn box_overlay(&self) -> Option<&crate::viewport::SectionOverlay> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.grip.as_ref()?.overlay.as_ref()
        }
        #[cfg(target_arch = "wasm32")]
        {
            None
        }
    }
}

#[derive(Default)]
pub(super) struct Annotations {
    snapshot: AnnotationSnapshot,
    section: Option<u64>,
    pub(super) selected_plane: Option<u64>,
    pub(super) plane_row: Option<egui::Id>,
    #[cfg(not(target_arch = "wasm32"))]
    plane_click: Option<(usize, egui::Pos2, f64)>,
    section_box: Option<u64>,
    box_edit: bool,
    #[cfg(not(target_arch = "wasm32"))]
    focus_box_name: Option<u64>,
    grip: Option<BoxMotion>,
    draft: Option<Draft>,
    #[cfg(not(target_arch = "wasm32"))]
    binding: Option<DimensionDraft>,
    dialog: Option<Dialog>,
    focus_leader_text: bool,
    pub(super) selected_dimensions: Vec<usize>,
    #[cfg(not(target_arch = "wasm32"))]
    last_dimension_click: Option<(usize, egui::Pos2, f64)>,
    pub(super) selected_labels: Vec<usize>,
    #[cfg(not(target_arch = "wasm32"))]
    last_label_click: Option<(usize, egui::Pos2, f64)>,
    #[cfg(not(target_arch = "wasm32"))]
    leader_start: Option<([f64; 3], String)>,
}

#[cfg(not(target_arch = "wasm32"))]
struct DimensionDraft {
    session: String,
    base: String,
    ends: DimensionEnds,
    pull: DimensionConstraint,
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Default)]
struct DimensionConstraint {
    axis: Option<formo_api::Axis>,
    shift: bool,
    previous: Option<formo_core::model::display::DimensionPull>,
}

#[cfg(not(target_arch = "wasm32"))]
impl DimensionConstraint {
    fn current(&self) -> formo_core::model::display::DimensionPull {
        use formo_core::model::display::DimensionPull;
        if let Some(axis) = self.axis {
            DimensionPull::Along(axis)
        } else if self.shift {
            self.previous.unwrap_or_default()
        } else {
            DimensionPull::Free
        }
    }

    fn keys(&mut self, input: &mut egui::InputState) {
        use formo_api::Axis;
        self.shift = input.focused && input.modifiers.shift;
        if !input.focused || input.modifiers.ctrl || input.modifiers.alt || input.modifiers.command
        {
            return;
        }
        input.events.retain(|event| {
            let egui::Event::Key {
                key,
                pressed: true,
                repeat,
                ..
            } = event
            else {
                return true;
            };
            let direction = match key {
                Key::ArrowUp => Some(Axis::Z),
                Key::ArrowRight => Some(Axis::X),
                Key::ArrowLeft => Some(Axis::Y),
                Key::ArrowDown => None,
                _ => return true,
            };
            if !repeat {
                self.axis =
                    direction.filter(|axis| Some(axis.index()) != self.axis.map(Axis::index));
                self.previous = None;
            }
            false
        });
    }
}

#[cfg(not(target_arch = "wasm32"))]
enum DimensionEnds {
    Attached {
        ids: [String; 2],
        vertices: [usize; 2],
    },
    Fixed([[f64; 3]; 2]),
}

#[derive(Clone, Copy)]
enum Draft {
    Section {
        axis: Option<[f32; 3]>,
    },
    Dimension {
        a: Option<[f32; 3]>,
        b: Option<[f32; 3]>,
    },
    Text {
        anchor: Option<[f32; 3]>,
    },
}

#[cfg(not(target_arch = "wasm32"))]
enum Removal {
    Profile(String),
    Path(String),
    Section(u64),
    Labels(Vec<usize>),
    Dimensions(Vec<usize>),
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Copy, Default, PartialEq)]
struct CutStyle {
    color: Option<[u8; 3]>,
    spacing: Option<f64>,
}

#[cfg(not(target_arch = "wasm32"))]
impl CutStyle {
    fn spacing_text(self) -> String {
        self.spacing.map(|v| format!("{v} m")).unwrap_or_default()
    }

    fn parse(self, app: &Workbench, spacing: &str, color: &str) -> Option<Self> {
        let spacing = if spacing.trim().is_empty() {
            None
        } else if spacing == self.spacing_text() {
            self.spacing
        } else {
            Some(
                app.units
                    .document
                    .parse_native("length", spacing)
                    .filter(|v| formo_core::model::cuts::valid_spacing(*v))?,
            )
        };
        let color = if color.trim().is_empty() {
            None
        } else {
            Some(chrome::parse_color_hex(color)?)
        };
        Some(Self { spacing, color })
    }

    fn command(self, id: u64) -> Value {
        json!({"op":"section_appearance","id":id,"color":self.color,"spacing":self.spacing})
    }
}

enum Dialog {
    #[cfg(not(target_arch = "wasm32"))]
    CutStyle {
        id: u64,
        original: CutStyle,
        color: String,
        spacing: String,
        focus: bool,
    },
    #[cfg(not(target_arch = "wasm32"))]
    RemoveAnnotation {
        session: String,
        base: String,
        target: Removal,
        name: String,
    },
    RenameSection {
        focus: bool,
        id: u64,
        name: String,
        symbol: String,
    },
    Text {
        update: Value,
        text: String,
        measured: Option<String>,
        automatic: bool,
        preedit: Option<String>,
    },
}

// egui inserts Preedit into the text and its undo history. Keep the candidate
// visual only. A single repaint may include multiple commits and the next
// composition, so feed confirmed text to TextEdit in event order.
pub(super) fn composed_text_input(
    ui: &mut Ui,
    id: egui::Id,
    field: egui::TextEdit<'_>,
    preedit: &mut Option<String>,
    uninterrupted: bool,
) -> (egui::Response, bool) {
    use egui::{Event, ImeEvent};
    let mut pending = !uninterrupted || preedit.is_some();
    // TextEdit can acquire focus inside show() and immediately process the
    // same frame's IME events. Use egui's hit target before filtering them.
    // Reading the response also releases this field on a click elsewhere.
    let pressed = ui.input(|i| i.pointer.any_pressed());
    let taking_focus = (pressed || ui.input(|i| i.pointer.any_click()))
        && ui.ctx().read_response(id).is_some_and(|r| {
            r.interact_pointer_pos().is_some()
                && (r.clicked_by(egui::PointerButton::Primary)
                    || pressed && r.sense.senses_drag() && r.hovered())
        });
    if taking_focus || ui.memory(|m| m.has_focus(id)) {
        ui.input_mut(|input| {
            pending |= input.events.iter().any(|e| {
                matches!(e, Event::Ime(ImeEvent::Preedit(_) | ImeEvent::Commit(_)))
            });
            input.events.retain_mut(|event| match event {
                Event::Ime(ImeEvent::Preedit(mark)) => {
                    *preedit = (!mark.is_empty()).then(|| std::mem::take(mark));
                    false
                }
                Event::Ime(ImeEvent::Commit(value)) => {
                    *preedit = None;
                    if !uninterrupted || value.is_empty() {
                        return false;
                    }
                    *event = Event::Text(std::mem::take(value));
                    true
                }
                Event::Ime(ImeEvent::Disabled) => {
                    *preedit = None;
                    false
                }
                Event::Ime(ImeEvent::Enabled) => false,
                Event::Key { key: Key::Escape, pressed: true, .. } if pending => {
                    *preedit = None;
                    false
                }
                // Enter/Escape may arrive on either side of the associated
                // commit. Editing keys belong to the candidate only while
                // it exists at this point in the event stream.
                Event::Key { key: Key::Enter | Key::Escape, .. } if pending => false,
                Event::Key { key: Key::Backspace | Key::ArrowUp | Key::ArrowDown |
                    Key::ArrowLeft | Key::ArrowRight, .. } if preedit.is_some() => false,
                _ => true,
            });
        });
    }
    let output = field.id(id).show(ui);
    // Keep Escape with the editor. Otherwise egui clears focus before the
    // workbench dispatches shortcuts and the viewport sees the key first.
    if output.response.has_focus() {
        ui.memory_mut(|m| m.set_focus_lock_filter(id, egui::EventFilter {
            horizontal_arrows: true,
            vertical_arrows: true,
            escape: true,
            ..Default::default()
        }));
    }
    if !uninterrupted || !output.response.has_focus() {
        *preedit = None;
    } else if let (Some(mark), Some(range)) = (preedit.as_ref(), output.cursor_range) {
        let cursor = output.galley.pos_from_cursor(range.sorted_cursors()[0]);
        let clip = output.text_clip_rect;
        let painter = ui.painter().with_clip_rect(clip);
        let color = chrome::colors(ui).ink;
        let galley = painter.layout_no_wrap(mark.clone(), egui::TextStyle::Body.resolve(ui.style()), color);
        let mut pos = output.galley_pos + cursor.min.to_vec2();
        pos.x = pos.x.min(clip.right() - galley.size().x).max(clip.left());
        let rect = egui::Rect::from_min_size(pos, galley.size());
        painter.rect_filled(rect, 0., chrome::colors(ui).active);
        painter.galley(pos, galley, color);
    }
    (output.response, pending)
}

impl Annotations {
    #[cfg(feature = "qa-benchmark")]
    pub(super) fn first_dimension_label(&self) -> Option<&str> {
        self.snapshot.dimensions.first().map(|d| d.label.as_str())
    }

    pub(super) fn selected_plane_info(&self) -> Option<(&str, &str, bool, bool)> {
        let id = self.selected_plane?;
        let plane = self.snapshot.sections.iter().find(|s| s.uid == id)?;
        Some((&plane.name, &plane.symbol, plane.active, plane.frame))
    }

    pub(super) fn apply(&mut self, next: AnnotationSnapshot, _native: bool, _keep_row: bool, _filing: bool) -> bool {
        let active = |snapshot: &AnnotationSnapshot| {
            snapshot
                .sections
                .iter()
                .filter(|section| section.active)
                .map(|section| (section.uid, section.normal, section.point))
                .collect::<Vec<_>>()
        };
        let cuts_changed = active(&self.snapshot) != active(&next)
            || self.snapshot.boxes != next.boxes;
        let new_box = next.boxes.iter().find(|section| {
            !self.snapshot.boxes.iter().any(|old| old.geometry.uid == section.geometry.uid)
        });
        if let Some(section) = new_box {
            self.section_box = Some(section.geometry.uid);
        } else if !next.boxes.iter().any(|section| Some(section.geometry.uid) == self.section_box) {
            self.section_box = next.boxes.iter().find(|section| section.active)
                .or_else(|| next.boxes.first()).map(|section| section.geometry.uid);
        }
        if let Some(active) = next.sections.iter().find(|section| section.active)
            && !self
                .snapshot
                .sections
                .iter()
                .any(|section| section.active && section.uid == active.uid)
        {
            self.section = Some(active.uid);
        } else if !next
            .sections
            .iter()
            .any(|section| Some(section.uid) == self.section)
        {
            self.section = next.sections.first().map(|section| section.uid);
        }
        if self.box_edit
            && !next
                .boxes
                .iter()
                .any(|s| Some(s.geometry.uid) == self.section_box && s.frame)
        {
            self.box_edit = false;
        }
        self.grip = None;
        #[cfg(not(target_arch = "wasm32"))]
        if _native {
            // Viewport picks have a UID but no outliner row. Layer-only edits
            // keep that identity, subject to the same editability check.
            if !_keep_row || (self.plane_row.is_none() && !_filing)
                || !next.sections.iter().any(|s|Some(s.uid)==self.selected_plane && s.editable) {
                self.selected_plane = None;
                self.plane_row = None;
            }
            self.selected_labels.clear();
            self.selected_dimensions.clear();
            self.end_selection_clicks();
            self.leader_start = None;
            if matches!(self.draft, Some(Draft::Text { .. })) {
                self.draft = None;
            }
            if matches!(
                self.dialog,
                Some(
                    Dialog::Text { .. }
                        | Dialog::RemoveAnnotation { .. }
                        | Dialog::RenameSection { .. }
                        | Dialog::CutStyle { .. }
                )
            ) {
                self.dialog = None;
            }
        }
        self.snapshot = next;
        cuts_changed
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Annotations {
    pub(super) fn end_selection_clicks(&mut self) {
        self.plane_click = None;
        self.last_dimension_click = None;
        self.last_label_click = None;
    }

    pub(super) fn selected_rows_editable(&self) -> bool {
        self.visit_selected_layers(|_| {})
    }

    pub(super) fn visit_selected_layers(&self, mut visit: impl FnMut(&str)) -> bool {
        // IDs keep document indices even when layers or section cuts filter the snapshot.
        fn matches<'a>(
            selected: &[usize],
            prefix: &str,
            rows: impl Iterator<Item = (&'a str, Option<&'a str>)>,
            visit: &mut impl FnMut(&str),
        ) -> bool {
            selected.is_empty() || rows
                .filter_map(|(id, layer)| {
                    let index = id.strip_prefix(prefix)?.parse::<usize>().ok()?;
                    selected.binary_search(&index).ok()?;
                    visit(layer.unwrap_or(formo_api::DEFAULT_LAYER));
                    Some(index)
                })
                .eq(selected.iter().copied())
        }
        matches(
            &self.selected_dimensions,
            "dimension:",
            self.snapshot.dimensions.iter().filter(|d| d.editable).map(|d| (d.id.as_str(), d.layer.as_deref())),
            &mut visit,
        ) && matches(
            &self.selected_labels,
            "label:",
            self.snapshot.labels.iter().filter(|l| l.editable).map(|l| (l.id.as_str(), l.layer.as_deref())),
            &mut visit,
        )
    }
}

pub(super) fn annotation_field(ui: &mut Ui, chinese: bool, label: &str, field: impl FnOnce(&mut Ui)) {
    let width = if chinese { 102.0 } else { 128.0 };
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = 12.;
        super::inspector::field_row_with_label_width(ui, label, width, |ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            let inactive = &mut ui.visuals_mut().widgets.inactive;
            inactive.weak_bg_fill = egui::Color32::TRANSPARENT;
            inactive.bg_stroke = egui::Stroke::NONE;
            field(ui);
        });
    });
}

fn annotation_buttons(ui: &mut Ui, actions: [(&str, bool); 2]) -> [bool; 2] {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 12.;
        let size = Vec2::new((ui.available_width() - 12.) * 0.5, 36.);
        actions.map(|(label, enabled)| {
            ui.add_enabled(enabled, egui::Button::new(label).min_size(size)).clicked()
        })
    }).inner
}

impl Workbench {
    pub(super) fn annotation_modal(&self) -> bool {
        self.annotations.dialog.is_some()
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn remove_dimensions(&mut self, mut indices: Vec<usize>) {
        let (Some(session), Some(base)) = (self.session.clone(), self.modeling.revision()) else {
            return;
        };
        if indices.is_empty() || !self.current_annotation(&session, base) {
            return;
        }
        indices.sort_unstable();
        indices.dedup();
        let Some(names) = self.dimension_names(&indices) else {
            return;
        };
        self.annotations.dialog = Some(Dialog::RemoveAnnotation {
            session,
            base: base.into(),
            target: Removal::Dimensions(indices),
            name: names.join("\n"),
        });
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn remove_labels(&mut self, mut indices: Vec<usize>) {
        let (Some(session), Some(base)) = (self.session.clone(), self.modeling.revision()) else {
            return;
        };
        if !self.current_annotation(&session, base) || indices.is_empty() {
            return;
        }
        indices.sort_unstable();
        indices.dedup();
        if let Some(names) = self.label_names(&indices) {
            self.annotations.dialog = Some(Dialog::RemoveAnnotation {
                session,
                base: base.into(),
                target: Removal::Labels(indices),
                name: names.join("\n"),
            });
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn dimension_names(&self, indices: &[usize]) -> Option<Vec<String>> {
        if indices.is_empty() {
            return Some(Vec::new());
        }
        let names = self
            .annotations
            .snapshot
            .dimensions
            .iter()
            .filter_map(|row| {
                let i = row.id.strip_prefix("dimension:")?.parse::<usize>().ok()?;
                (row.editable && indices.binary_search(&i).is_ok())
                    .then(|| format!("#{}  {}  ({})", i + 1, row.label, row.measured))
            })
            .collect::<Vec<_>>();
        (names.len() == indices.len()).then_some(names)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn label_names(&self, indices: &[usize]) -> Option<Vec<String>> {
        if indices.is_empty() {
            return Some(Vec::new());
        }
        let names = self
            .annotations
            .snapshot
            .labels
            .iter()
            .filter_map(|label| {
                let index = label.id.strip_prefix("label:")?.parse::<usize>().ok()?;
                (label.editable && indices.binary_search(&index).is_ok())
                    .then(|| format!("#{}  {}", index + 1, label.text))
            })
            .collect::<Vec<_>>();
        (names.len() == indices.len()).then_some(names)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn labels_only(&self) -> bool {
        !self.annotations.selected_labels.is_empty()
            && self.selected.is_empty()
            && self.hidden_selection.is_empty()
            && self.selected_guides.is_empty()
    }

    pub(super) fn combine_dimensions(&self, hits: &[usize], mods: Modifiers) -> Vec<usize> {
        Self::combine_annotations(&self.annotations.selected_dimensions, hits, mods)
    }
    pub(super) fn combine_labels(&self, hits: &[usize], mods: Modifiers) -> Vec<usize> {
        Self::combine_annotations(&self.annotations.selected_labels, hits, mods)
    }
    fn combine_annotations(previous: &[usize], hits: &[usize], mods: Modifiers) -> Vec<usize> {
        let mut labels = std::collections::BTreeSet::new();
        if mods.ctrl || mods.shift {
            labels.extend(previous.iter().copied());
        }
        for &index in hits {
            if mods.shift && (labels.remove(&index) || mods.ctrl) {
                continue;
            }
            labels.insert(index);
        }
        labels.into_iter().collect()
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn accept_leader(&mut self, ctx: &Context, response: &ViewportResponse) -> bool {
        use crate::viewport::LeaderAction;
        if !self.is_native() || !self.edit_path.is_empty() {
            return false;
        }
        if self.tool == Tool::Erase && response.erase_ids.iter().any(|id| id.starts_with("path:")) {
            if let [key] = response.erase_ids.as_slice()
                && response.boundary_pick.is_none()
                && let Some(id) = key.strip_prefix("path:")
                && let Some(path) = self
                    .site
                    .eraser_paths(self.modeling.revision())
                    .iter()
                    .find(|p| p.eraser_id.as_ref() == Some(key))
                && let (Some(session), Some(base)) =
                    (self.session.clone(), self.modeling.revision())
            {
                self.annotations.dialog = Some(Dialog::RemoveAnnotation {
                    session,
                    base: base.into(),
                    target: Removal::Path(id.into()),
                    name: path.name.clone(),
                });
            } else {
                self.error = Some(
                    self.t(
                        "Erase one geographic path separately.",
                        "请单独擦除一条地理路径。",
                    )
                    .into(),
                );
            }
            return true;
        }
        let mods = if self.tool == Tool::Select {
            response.selection_modifiers
        } else {
            Modifiers::NONE
        };
        let edit_click = response.selection_position.filter(|_| self.tool == Tool::Select && !mods.any());
        match &response.leader_action {
            Some(LeaderAction::SelectDimension(i))
                if matches!(self.tool, Tool::Select | Tool::Move) =>
            {
                let previous = self.annotations.last_dimension_click.take();
                let selected = self.annotations.selected_dimensions == [*i];
                let rows =
                    Self::combine_annotations(&self.annotations.selected_dimensions, &[*i], mods);
                if !mods.ctrl && !mods.shift {
                    self.select([], Modifiers::NONE);
                }
                self.annotations.selected_dimensions = rows;
                self.group_click = None;
                self.array_seed = None;
                self.error = None;
                if let Some(p) = edit_click {
                    let t = ctx.input(|i| i.time);
                    let double = selected
                        && previous.is_some_and(|(index, point, time)| {
                            *i == index
                                && ctx.options(|o| {
                                    t - time <= o.input_options.max_double_click_delay
                                        && p.distance(point) <= o.input_options.max_click_dist
                                })
                        });
                    if double {
                        let id = format!("dimension:{i}");
                        if let Some(row) = self
                            .annotations
                            .snapshot
                            .dimensions
                            .iter()
                            .find(|r| r.editable && r.id == id)
                        {
                            self.annotations.focus_leader_text = true;
                            self.annotations.dialog = Some(Dialog::Text {
                                update: json!({"op":"dimension_edit","id":id}),
                                text: row.text.clone(),
                                measured: Some(row.measured.clone()),
                                automatic: false,
                                preedit: None,
                            });
                        }
                    } else {
                        self.annotations.last_dimension_click = Some((*i, p, t));
                    }
                }
                true
            }
            Some(LeaderAction::MoveDimension(i, delta)) if self.tool == Tool::Move => {
                if self.alternate_mode {
                    self.error = Some(
                        self.t(
                            "Turn off Copy to move dimensions.",
                            "请关闭复制模式再移动尺寸。",
                        )
                        .into(),
                    );
                } else {
                    let indices = if self.annotations.selected_dimensions.is_empty() {
                        std::slice::from_ref(i)
                    } else {
                        self.annotations.selected_dimensions.as_slice()
                    };
                    let mut command =
                        json!({"op":"dimension_move","indices":indices,"delta":delta});
                    if !self.annotations.selected_labels.is_empty() {
                        command["label_indices"] = json!(self.annotations.selected_labels);
                    }
                    self.edit_gesture(ctx, command, Gesture::Idle);
                }
                true
            }
            Some(LeaderAction::Select(index)) if matches!(self.tool, Tool::Select | Tool::Move) => {
                let index = *index;
                let selected = self.annotations.selected_labels == [index];
                let previous = self.annotations.last_label_click.take();
                let labels = self.combine_labels(&[index], mods);
                if !mods.ctrl && !mods.shift {
                    self.select([], Modifiers::NONE);
                }
                self.group_click = None;
                self.array_seed = None;
                self.annotations.selected_labels = labels;
                self.error = None;
                let Some(point) = edit_click else {
                    return true;
                };
                let time = ctx.input(|i| i.time);
                let (delay, dist) = ctx.options(|o| {
                    (
                        o.input_options.max_double_click_delay,
                        o.input_options.max_click_dist,
                    )
                });
                if selected
                    && previous.is_some_and(|(last, p, t)| {
                        last == index && time - t <= delay && p.distance(point) <= dist
                    })
                {
                    let id = format!("label:{index}");
                    if let Some(row) = self
                        .annotations
                        .snapshot
                        .labels
                        .iter()
                        .find(|l| l.id == id && l.editable)
                    {
                        self.annotations.focus_leader_text = true;
                        self.annotations.dialog = Some(Dialog::Text {
                            update: json!({"op":"label_edit","id":id}),
                            text: row.text.clone(),
                            measured: None,
                            automatic: false,
                            preedit: None,
                        });
                    }
                } else {
                    self.annotations.last_label_click = Some((index, point, time));
                }
                true
            }
            Some(LeaderAction::Move(index, delta)) if self.tool == Tool::Move => {
                if self.alternate_mode {
                    self.error = Some(
                        self.t(
                            "Turn off Copy to move label text.",
                            "请先关闭复制模式，再移动文字。",
                        )
                        .into(),
                    );
                } else {
                    let indices = if self.annotations.selected_labels.is_empty() {
                        std::slice::from_ref(index)
                    } else {
                        self.annotations.selected_labels.as_slice()
                    };
                    let mut command =
                        json!({"op":"label_move_many","indices":indices,"delta":delta});
                    if !self.annotations.selected_dimensions.is_empty() {
                        command["dimension_indices"] = json!(self.annotations.selected_dimensions);
                    }
                    self.edit_gesture(ctx, command, Gesture::Idle);
                }
                true
            }
            Some(LeaderAction::Blocked) => true,
            _ => false,
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn selected_section_layer(&self) -> Option<(u64, String)> {
        if self.is_native() && self.edit_path.is_empty() {
            let id = self.annotations.selected_plane?;
            let section = self.annotations.snapshot.sections.iter().find(|s| s.uid == id && s.editable)?;
            return Some((id, section.layer.clone()));
        }
        None
    }

    pub(super) fn can_move_section(&self, id: u64) -> bool {
        self.annotations.snapshot.sections.iter().any(|s| s.uid == id && s.frame && s.editable)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn select_section_plane(&mut self, id: u64) {
        if self.busy || !self.edit_path.is_empty() {
            return;
        }
        if !self.annotations.snapshot.sections.iter().any(|s| s.uid == id && s.editable) {
            return;
        }
        self.set_tool(Tool::Select);
        self.select(None, Modifiers::NONE);
        // Opening the inspector here would shift the frame between clicks.
        self.annotations.plane_click = None;
        self.annotations.section = Some(id);
        self.annotations.selected_plane = Some(id);
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn click_plane_frame(&mut self, ctx: &Context, id: u64, point: Option<egui::Pos2>) {
        if self.busy {
            return;
        }
        if !self.can_move_section(id) {
            self.command_notice = Some((
                ctx.input(|i| i.time) + 4.,
                self.t("Unlock the section layer to edit this plane.", "请先解锁剖面所在图层。").into(),
            ));
            return;
        }
        let Some(point) = point else { return };
        let time = ctx.input(|i| i.time);
        let pane = self.viewport.slot();
        let double = self.annotations.selected_plane == Some(id)
            && self
                .annotations
                .plane_click
                .is_some_and(|(slot, at, when)| {
                    pane == slot
                        && ctx.options(|o| {
                            time - when <= o.input_options.max_double_click_delay
                                && at.distance(point) <= o.input_options.max_click_dist
                        })
                });
        self.select_section_plane(id);
        if self.annotations.selected_plane != Some(id) {
            return;
        }
        if double {
            if let Some(plane) = self
                .annotations
                .snapshot
                .sections
                .iter()
                .find(|s| s.uid == id && s.editable)
                .cloned()
            {
                self.toggle_plane_cut(ctx, &plane);
            }
        } else {
            self.annotations.plane_click = Some((pane, point, time));
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn toggle_plane_cut(&mut self, ctx: &Context, section: &Section) {
        self.edit(
            ctx,
            json!({"op":"section_enable","id":section.uid,"enabled":!section.active}),
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn toggle_plane_frame(&mut self, ctx: &Context, section: &Section) {
        self.edit(
            ctx,
            json!({"op":"section_frame","id":section.uid,"shown":!section.frame}),
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn plane_row_key(&mut self, ctx: &Context) -> bool {
        let Some(row) = self.annotations.plane_row else {
            return false;
        };
        if self.panel != Panel::Structure
            || !self.inspector_visible(ctx)
            || self.tool != Tool::Select
            || !self.edit_path.is_empty()
            || !self.is_native()
            || !ctx.input(|i| i.focused)
            || !ctx.memory(|m| m.has_focus(row))
        {
            self.annotations.plane_row = None;
            return false;
        }
        let Some(plane) = self
            .annotations
            .snapshot
            .sections
            .iter()
            .find(|s| Some(s.uid) == self.annotations.selected_plane && s.editable)
        else {
            return false;
        };
        let key = ctx.input_mut(|i| {
            if !i.modifiers.is_none() {
                return None;
            }
            [Key::Space, Key::Enter, Key::F2]
                .into_iter()
                .find(|&k| i.consume_key(Modifiers::NONE, k))
        });
        let Some(key) = key else { return false };
        let plane = plane.clone();
        match key {
            Key::Space => self.toggle_plane_frame(ctx, &plane),
            Key::Enter => self.toggle_plane_cut(ctx, &plane),
            _ => self.rename_section(&plane),
        }
        true
    }

    fn rename_section(&mut self, section: &Section) {
        self.annotations.dialog = Some(Dialog::RenameSection {
            focus: true,
            id: section.uid,
            name: section.name.clone(),
            symbol: section.symbol.clone(),
        });
    }

    fn align_to_section(&mut self, section: &Section) {
        if !self.viewport.locked {
            self.viewport.align_section(section.point, section.normal);
            self.current_view = None;
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn edit_cut_style(&mut self, id: u64) {
        let rows = &self.annotations.snapshot;
        let style = rows
            .sections
            .iter()
            .find(|s| s.uid == id && s.editable)
            .map(|s| s.style)
            .or_else(|| {
                rows.boxes
                    .iter()
                    .find(|b| b.geometry.uid == id)
                    .map(|b| b.style)
            });
        if let Some(original) = style {
            self.annotations.dialog = Some(Dialog::CutStyle {
                id,
                original,
                focus: true,
                spacing: original.spacing_text(),
                color: original.color.map(chrome::color_hex).unwrap_or_default(),
            });
        }
    }

    /// The layer editor previews the active plane, then the active box.
    /// Each cut still resolves its own section ink when both are visible.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn layer_cut_ink(&self) -> [f64; 3] {
        let snapshot = &self.annotations.snapshot;
        snapshot
            .sections
            .iter()
            .find(|s| s.active && s.fill_pattern == "layers")
            .map(|s| s.style.color)
            .or_else(|| {
                snapshot
                    .boxes
                    .iter()
                    .find(|s| s.active && s.fill_pattern == "layers")
                    .map(|s| s.style.color)
            })
            .flatten()
            .map(|rgb| rgb.map(|v| f64::from(v) / 255.))
            .unwrap_or_else(|| {
                self.viewport
                    .modeling_aids()
                    .section_fill_color
                    .map(f64::from)
            })
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn default_cut_color(&self) -> [u8; 3] {
        self.viewport
            .modeling_aids()
            .section_fill_color
            .map(|c| (c * 255.).round() as u8)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn cut_style_fields(&mut self, ui: &mut Ui, id: u64, style: CutStyle) {
        if !self.is_native() {
            return;
        }
        let title = self.t("Color and spacing…", "颜色与线距…");
        let mut inline = None;
        annotation_field(ui, self.chinese, self.t("Color", "颜色"), |ui| {
            // The swatch already reserves space after its last digit.
            ui.spacing_mut().item_spacing.x = 0.;
            let mut rgb = style.color.unwrap_or_else(|| self.default_cut_color());
            if chrome::color_edit(
                ui, &mut rgb, None, self.t("Section fill color", "剖切填充颜色"), self.chinese,
            ).changed() && Some(rgb) != style.color {
                self.edit(ui.ctx(), CutStyle { color: Some(rgb), ..style }.command(id));
            }
            // Keep the code and the spacing control together when both fit.
            let label = self.t("Spacing…", "线距…");
            let text = ui.painter().layout_no_wrap(
                label.into(), egui::TextStyle::Button.resolve(ui.style()), chrome::colors(ui).ink,
            );
            if text.size().x + 4. <= ui.available_width() {
                ui.spacing_mut().button_padding.x = 2.;
                inline = Some(ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add(egui::Button::new(text).frame_when_inactive(false))
                        .on_hover_text(title)
                }).inner);
            }
        });
        let more = inline.unwrap_or_else(|| {
            ui.add_sized([ui.available_width(), 32.], egui::Button::new(title).frame_when_inactive(false))
        });
        if more.clicked() {
            self.edit_cut_style(id);
        }
    }

    fn cut_pattern(&self, ui: &mut Ui, id: &str, pattern: &mut &str) {
        annotation_field(ui, self.chinese, self.t("Fill", "填充"), |ui| {
            chrome::combo_box(id)
                .width(ui.available_width())
                .truncate()
                .selected_text(self.fill_name(pattern))
                .show_ui(ui, |ui| {
                    for option in ["hatch", "cross", "solid", "layers", "none"] {
                        chrome::combo_option(ui, pattern, option, self.fill_name(option));
                    }
                });
        });
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn section_fill_menu(&mut self, ui: &mut Ui, id: u64, current_pattern: &str, op: &str) {
        ui.menu_button(self.t("Section fill", "剖切填充"), |ui| {
            for pattern in ["hatch", "cross", "solid", "layers", "none"] {
                let current = pattern == current_pattern;
                if chrome::menu_row(ui, self.fill_name(pattern), "", current, true).clicked() {
                    if !current {
                        self.edit(ui.ctx(), json!({"op":op,"id":id,"pattern":pattern}));
                    }
                    ui.close();
                }
            }
        });
        let settings = chrome::menu_row(
            ui,
            self.t("Color and spacing…", "颜色与线距…"),
            "",
            false,
            true,
        );
        #[cfg(feature = "qa-benchmark")]
        ui.ctx()
            .data_mut(|d| d.insert_temp(egui::Id::new("qa-cut-style"), settings.rect.center()));
        if settings.clicked() {
            self.edit_cut_style(id);
            ui.close();
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn plane_menu_items(&mut self, ui: &mut Ui, section: &Section) {
        let id = section.uid;
        ui.set_min_width(204.);
        let reverse = chrome::menu_row(ui, self.t("Reverse", "反向"), "", false, true);
        #[cfg(feature = "qa-benchmark")]
        ui.ctx().data_mut(|d| {
            d.insert_temp(egui::Id::new("qa-section-reverse"), reverse.rect.center())
        });
        if reverse.clicked() {
            self.edit(ui.ctx(), json!({"op":"section_reverse","id":id}));
            ui.close();
        }
        if chrome::menu_row(
            ui,
            self.t("Active Cut", "激活剖切"),
            "",
            section.active,
            true,
        )
        .clicked()
        {
            self.toggle_plane_cut(ui.ctx(), section);
            ui.close();
        }
        if chrome::menu_row(
            ui,
            self.t("Align View", "对齐视图"),
            "",
            false,
            !self.viewport.locked,
        )
        .clicked()
        {
            self.align_to_section(section);
            ui.close();
        }
        if chrome::menu_row(
            ui,
            self.t("Show plane", "显示剖面框"),
            "",
            section.frame,
            true,
        )
        .clicked()
        {
            self.toggle_plane_frame(ui.ctx(), section);
            ui.close();
        }
        self.section_fill_menu(ui, id, &section.fill_pattern, "section_fill");
        if self.annotations.selected_plane == Some(id) {
            self.menu_item(ui, super::Action::AssignLayer);
        }
        ui.separator();
        let rename = chrome::menu_row(
            ui,
            self.t("Name and symbol…", "名称和符号…"),
            "",
            false,
            true,
        );
        #[cfg(feature = "qa-benchmark")]
        ui.ctx()
            .data_mut(|d| d.insert_temp(egui::Id::new("qa-section-rename"), rename.rect.center()));
        if rename.clicked() {
            self.rename_section(section);
            ui.close();
        }
        if chrome::menu_row(
            ui,
            self.t("Delete Section Plane…", "删除剖面…"),
            "",
            false,
            true,
        )
        .clicked()
        {
            self.remove_section(ui.ctx(), id, &section.name, false);
            ui.close();
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn select_section_box(&mut self, id: u64) {
        if self.busy
            || !self.edit_path.is_empty()
            || !self
                .annotations
                .snapshot
                .boxes
                .iter()
                .any(|b| b.geometry.uid == id)
        {
            return;
        }
        self.set_tool(Tool::Select);
        self.select(None, Modifiers::NONE);
        self.annotations.selected_labels.clear();
        self.annotations.selected_dimensions.clear();
        self.panel = Panel::Annotations;
        self.inspector_open = Some(true);
        self.annotations.section_box = Some(id);
        self.annotations.box_edit = true;
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn section_menu(&mut self, response: &egui::Response, picked: Option<u64>) -> bool {
        type Target = (String, String, u64);
        let key = response.id.with("native_section_target");
        if response.secondary_clicked() {
            // The outliner and annotation panel can open the menu on an
            // unselected row. Bind the plane before capturing a layer target.
            if let Some(id) = picked
                && self.annotations.selected_plane != Some(id)
                && self.annotations.snapshot.sections.iter().any(|s| s.uid == id && s.editable)
            {
                self.select_section_plane(id);
            }
            let target = picked.and_then(|id| {
                Some((
                    self.session.clone()?,
                    self.modeling.revision()?.to_owned(),
                    id,
                ))
            });
            response.ctx.data_mut(|data| data.insert_temp(key, target));
        }
        let Some((session, base, id)) = response
            .ctx
            .data(|data| data.get_temp::<Option<Target>>(key))
            .flatten()
        else {
            return false;
        };
        let valid = self.current_annotation(&session, &base);
        chrome::context_menu(response).show(|ui| {
            if let Some(plane) = self
                .annotations
                .snapshot
                .sections
                .iter()
                .find(|s| s.uid == id && s.editable && valid)
                .cloned()
            {
                self.plane_menu_items(ui, &plane);
                return;
            }
            let Some(b) = self
                .annotations
                .snapshot
                .boxes
                .iter()
                .find(|b| b.geometry.uid == id)
                .filter(|_| valid)
                .cloned()
            else {
                ui.close();
                return;
            };
            ui.set_min_width(204.);
            let toggle = if b.active {
                self.t("Stop cutting with this box", "停用此剖切盒")
            } else {
                self.t("Cut with this box", "使用此盒剖切")
            };
            if chrome::menu_row(ui, toggle, "", false, true).clicked() {
                self.edit(
                    ui.ctx(),
                    json!({"op":"section_box_edit","id":id,"active":!b.active}),
                );
                ui.close();
            }
            if chrome::menu_row(
                ui,
                self.t("Edit Section Box", "编辑剖切盒"),
                "",
                false,
                true,
            )
            .clicked()
            {
                self.select_section_box(id);
                if !b.frame {
                    self.edit(
                        ui.ctx(),
                        json!({"op":"section_box_edit","id":id,"frame":true}),
                    );
                }
                ui.close();
            }
            if chrome::menu_row(ui, self.t("Show box frame", "显示盒框"), "", b.frame, true)
                .clicked()
            {
                self.edit(
                    ui.ctx(),
                    json!({"op":"section_box_edit","id":id,"frame":!b.frame}),
                );
                ui.close();
            }
            self.section_fill_menu(ui, id, &b.fill_pattern, "section_box_edit");
            ui.separator();
            if chrome::menu_row(ui, self.t("Rename…", "重命名…"), "", false, true).clicked()
            {
                self.select_section_box(id);
                self.annotations.box_edit = b.frame;
                self.annotations.focus_box_name = Some(id);
                ui.close();
            }
            if chrome::menu_row(
                ui,
                self.t("Delete Section Box…", "删除剖切盒…"),
                "",
                false,
                true,
            )
            .clicked()
            {
                self.remove_section(ui.ctx(), id, &b.name, true);
                ui.close();
            }
        });
        true
    }

    pub(super) fn active_section_box(&self) -> Option<(u64, &str)> {
        let b = self.annotations.snapshot.boxes.iter().find(|b| b.active)?;
        Some((b.geometry.uid, &b.name))
    }

    pub(super) fn can_toggle_section_box(&self) -> bool {
        !self.annotations.snapshot.boxes.is_empty() || !self.objects.is_empty()
    }

    pub(super) fn toggle_section_box(&mut self, ctx: &Context) {
        let rows = &self.annotations.snapshot.boxes;
        let active = self.active_section_box().map(|(id, _)| id);
        // The inspector has a default row even when the user never selected a box.
        // Prefer an explicit pick, then a cut masked by the global switch, then the newest box.
        let target = active.or_else(|| {
            rows.iter()
                .find(|b| {
                    self.annotations.box_edit
                        && self.annotations.section_box == Some(b.geometry.uid)
                })
                .or_else(|| rows.iter().find(|b| b.cut_enabled))
                .or_else(|| rows.last())
                .map(|b| b.geometry.uid)
        });
        let Some(id) = target else {
            self.add_section_box(ctx);
            return;
        };
        self.set_tool(Tool::Select);
        self.annotations.section_box = Some(id);
        self.edit(
            ctx,
            json!({"op":"section_box_edit","id":id,"active":active.is_none()}),
        );
    }

    pub(super) fn add_section_box(&mut self, ctx: &Context) {
        self.set_tool(Tool::Select);
        self.panel = Panel::Annotations;
        self.inspector_open = Some(true);
        self.annotations.box_edit = true;
        self.edit(ctx, json!({"op":"section_box_add","ids":self.selected}));
    }

    pub(super) fn start_annotation(&mut self, tool: AnnotationTool, _ctx: &Context) {
        if self.is_native() {
            self.set_tool(Tool::Select);
        }
        self.annotations.box_edit = false;
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.annotations.selected_labels.clear();
            self.annotations.selected_dimensions.clear();
        }
        self.cancel_component_placement();
        self.paste_pending = false;
        self.gesture = Gesture::Idle;
        self.error = None;
        self.annotations.dialog = None;
        self.annotations.draft = Some(match tool {
            AnnotationTool::Section => Draft::Section { axis: None },
            AnnotationTool::Dimension => Draft::Dimension { a: None, b: None },
            AnnotationTool::Text => Draft::Text { anchor: None },
        });
    }

    pub(super) fn cancel_box_grip(&mut self) {
        if self.annotations.grip.take().is_some() {
            self.value_text.clear();
            self.value_invalid = false;
        }
    }

    pub(super) fn check_box_grip(&mut self, active: bool) {
        if let Some(g) = &self.annotations.grip
            && (!active
                || self.busy
                || !self.editing_box_grips()
                || !g.matches(self)
                || self.annotations.section_box != Some(g.drag.initial.uid))
        {
            self.cancel_box_grip();
        }
    }

    fn accept_box_grip(&mut self, ctx: &Context, drag: BoxDrag) {
        let Some(session) = self.session.as_ref() else {
            return;
        };
        let Some(revision) = self.modeling.revision() else {
            return;
        };
        let id = drag.initial.uid;
        let face = drag.face;
        if self.annotations.section_box != Some(id)
            || self.annotations.grip.as_ref().is_some_and(|g| {
                !g.matches(self) || g.drag.initial != drag.initial || g.drag.face != face
            })
        {
            self.cancel_box_grip();
            return;
        }
        let changed = drag.displacement().abs() >= 0.0001;
        // The display uses f32. At the 10 mm stop, anchor the limit to
        // the opposite stored coordinate so rounding cannot cross it.
        let mut value = f64::from(drag.value);
        if let Some(bounds) = self
            .annotations
            .snapshot
            .boxes
            .iter()
            .find(|s| s.geometry.uid == id)
            .and_then(|s| s.precise)
        {
            value = if face % 2 == 0 {
                value.min(bounds[1][face / 2] - 0.01)
            } else {
                value.max(bounds[0][face / 2] + 0.01)
            };
        }
        if drag.complete() {
            self.cancel_box_grip();
            if changed {
                self.edit(
                    ctx,
                    json!({"op":"section_box_edit","id":id,"face":face,"value":value}),
                );
            }
            ctx.request_repaint();
            return;
        }
        if let Some(g) = self.annotations.grip.as_mut()
            && g.drag.value == drag.value
        {
            // A stationary release changes the phase, not the clipping.
            g.drag = drag;
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        let overlay = if changed && let Some(projects) = &self.native {
            let edit = formo_api::SectionEdit::Face { id, face, value };
            projects
                .section_preview(session, revision, edit)
                .ok()
                .map(|scene| self.viewport.section_overlay(scene))
        } else {
            None
        };
        self.annotations.grip = Some(BoxMotion {
            drag,
            slot: self.viewport.slot(),
            session: session.clone(),
            revision: revision.into(),
            #[cfg(not(target_arch = "wasm32"))]
            overlay,
        });
        ctx.request_repaint();
    }

    pub(super) fn cancel_annotation(&mut self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.annotations.leader_start = None;
            self.annotations.binding = None;
        }
        self.cancel_box_grip();
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.annotations.focus_box_name = None;
        }
        let placing = self.annotations.draft.take().is_some();
        let editing = self.annotations.dialog.take().is_some();
        let box_editing = std::mem::take(&mut self.annotations.box_edit);
        self.annotations.plane_row = None;
        let plane_selected = self.annotations.selected_plane.take().is_some();
        placing || editing || box_editing || plane_selected
    }

    fn editing_box_grips(&self) -> bool {
        self.annotations.box_edit
            && self.panel == Panel::Annotations
            && (!self.is_native()
                || self.edit_path.is_empty() && self.viewport.modeling_aids().show_section_planes)
    }

    pub(super) fn annotation_viewport_tool(&self) -> Option<ViewportTool<'static>> {
        if self.editing_box_grips() {
            return self
                .annotations
                .snapshot
                .boxes
                .iter()
                .find(|section| Some(section.geometry.uid) == self.annotations.section_box)
                .filter(|s| s.frame)
                .map(|section| ViewportTool::SectionBox(section.geometry, self.annotations.grip.as_ref()
                    .filter(|g| g.matches(self) && g.drag.initial == section.geometry)
                    .map(|g| g.drag)));
        }
        self.annotations.draft.map(|draft| match draft {
            Draft::Section { axis } => ViewportTool::Section { axis },
            Draft::Dimension { a, b } => ViewportTool::Dimension {
                a,
                b,
                #[cfg(not(target_arch = "wasm32"))]
                pull: self.annotations.binding.as_ref().map(|d| d.pull.current()),
                #[cfg(not(target_arch = "wasm32"))]
                fixed_start: self
                    .annotations
                    .binding
                    .as_ref()
                    .and_then(|d| match &d.ends {
                        DimensionEnds::Fixed(points) => Some(points[0]),
                        DimensionEnds::Attached { .. } => None,
                    }),
                #[cfg(not(target_arch = "wasm32"))]
                preview: None,
            },
            Draft::Text { anchor } => {
                let anchor = anchor.map(|point| point.map(f64::from));
                #[cfg(not(target_arch = "wasm32"))]
                let anchor = anchor.map(|pos| {
                    self.annotations
                        .leader_start
                        .as_ref()
                        .map_or(pos, |(p, _)| *p)
                });
                ViewportTool::TextLabel { anchor }
            }
        })
    }

    pub(super) fn annotation_hint(&self) -> Option<&'static str> {
        if self.annotations.selected_plane.is_some() {
            return Some(if self.annotations.plane_row.is_some() && self.panel==Panel::Structure {
                self.t("Space shows or hides the frame. Enter toggles the cut. F2 renames the plane.", "空格显隐剖面框，Enter 切换剖切，F2 修改名称和符号。")
            } else {
                self.t("Section plane selected. Right-click to edit. Esc clears the selection.", "已选剖面。右键编辑，Esc 取消选择。")
            });
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.copying_with_annotations() {
            if self.tool == Tool::Rotate {
                return Some(match self.gesture {
                    super::Gesture::Rotate { arm: Some(_), .. } => self.t(
                        "Set the copy angle. Dimensions and labels stay in place.",
                        "指定复制角度。尺寸和引线文字留在原位。",
                    ),
                    super::Gesture::Rotate { .. } => self.t(
                        "Pick a starting direction. Dimensions and labels stay in place.",
                        "指定基准方向。尺寸和引线文字留在原位。",
                    ),
                    _ => self.t(
                        "Pick the rotation center. Dimensions and labels stay in place.",
                        "指定旋转中心。尺寸和引线文字留在原位。",
                    ),
                });
            }
            return Some(self.t(
                "Pick a destination or type a distance. Dimensions and labels stay in place.",
                "选择落点或输入距离。尺寸和引线文字留在原位。",
            ));
        }
        #[cfg(not(target_arch = "wasm32"))]
        if !self.annotations.selected_dimensions.is_empty() && self.tool == Tool::Move {
            if self.alternate_mode {
                return Some(self.t(
                    "Turn off Copy to move dimensions.",
                    "请关闭复制模式再移动尺寸。",
                ));
            }
            if !self.selected.is_empty()
                || !self.selected_guides.is_empty()
                || !self.annotations.selected_labels.is_empty()
            {
                return Some(self.t(
                    "Move the selection. Attached endpoints follow their vertices.",
                    "移动选区。已绑定的尺寸端点跟随原顶点。",
                ));
            }
            return Some(self.t(
                "Move the dimension line or free endpoints. Attached endpoints stay fixed.",
                "移动尺寸线或自由端点，已绑定的端点保持不动。",
            ));
        }
        #[cfg(not(target_arch = "wasm32"))]
        if !self.annotations.selected_labels.is_empty() && self.tool == Tool::Move {
            if self.alternate_mode {
                return Some(self.t(
                    "Turn off Copy to move the selection with its text.",
                    "请关闭复制模式，将选区和引线文字一起移动。",
                ));
            }
            if !self.labels_only() {
                return Some(self.t(
                    "Move the selection and text ends together. Anchors stay fixed.",
                    "选区与文字端一起移动，锚点保持原位。",
                ));
            }
            return Some(self.t(
                "Click to place the text. The anchor stays fixed.",
                "单击放置文字，锚点保持原位。",
            ));
        }
        if self.editing_box_grips() {
            if self.is_native() {
                if let Some(g) = &self.annotations.grip {
                    if g.drag.displacement().abs() >= 0.0001 && self.annotations.box_overlay().is_none() {
                        return Some(self.t("Box preview unavailable. Adjust the distance or press Esc.", "无法预览剖切盒，请调整距离或按 Esc 取消。"));
                    }
                    return Some(self.t("Click to finish or type a distance. Negative reverses. Esc cancels.", "单击落位或输入距离，负值反向。Esc 取消。"));
                }
                return Some(self.t("Drag a grip or face, or click twice. Esc finishes editing.", "拖动手柄或盒面，或单击两次。Esc 结束编辑。"));
            }
            return Some(self.t("Drag a box face to move it along its axis. Esc finishes editing.",
                               "沿轴拖动剖切盒面。按 Esc 结束编辑。"));
        }
        Some(match self.annotations.draft? {
            Draft::Section { .. } => self.t(
                "Click to place a section plane. Arrow keys orient it.",
                "单击放置剖面。方向键调整剖面方向。",
            ),
            Draft::Dimension { a: None, .. } if self.is_native() => self.t(
                "Pick an endpoint or edge. Alt-click for a fixed dimension.",
                "选端点或边。Alt 单击第一点可放置固定尺寸。",
            ),
            #[cfg(not(target_arch = "wasm32"))]
            Draft::Dimension { b: None, .. }
                if self
                    .annotations
                    .binding
                    .as_ref()
                    .is_some_and(|d| matches!(d.ends, DimensionEnds::Fixed(_))) =>
            {
                self.t("Pick a second fixed point. Principal views measure in plane. Alt disables axis snapping.",
                    "单击第二个固定点。正视图按平面测量，按住 Alt 暂停轴吸附。")
            }
            Draft::Dimension { a: None, .. } => self.t(
                "Click the first endpoint or an edge.",
                "单击第一个端点或边线。",
            ),
            Draft::Dimension { b: None, .. } => {
                self.t("Click the second endpoint.", "单击第二个端点。")
            }
            Draft::Dimension { .. } if self.is_native()=>self.t(
                "Pull out the dimension. Shift holds the preview. → X, ← Y, ↑ Z, ↓ free. Click to place.",
                "拉出尺寸线，Shift 保持预览方向，→ X、← Y、↑ Z、↓ 解除，单击放置。"),
            Draft::Dimension { .. } => {
                self.t("Click to set the dimension line.", "单击放置尺寸线。")
            }
            Draft::Text { anchor: None } => {
                self.t("Click the anchor for the leader.", "单击标注的引线锚点。")
            }
            Draft::Text { .. } if self.is_native() => self.t(
                "Place the label. Hold Alt to suspend axis snapping.",
                "单击放置文字。按住 Alt 暂停轴吸附。"
            ),
            Draft::Text { .. } => self.t("Click where the text should appear.", "单击放置文字。"),
        })
    }

    pub(super) fn accept_annotation_placement(
        &mut self,
        ctx: &Context,
        response: &ViewportResponse,
    ) -> bool {
        if self.annotations.dialog.is_some() {
            return true;
        }
        if self.editing_box_grips() {
            if let Some(grip) = response.section_grip {
                self.accept_box_grip(ctx, grip);
            }
            return self.annotations.section_box.is_some();
        }
        let Some(draft) = self.annotations.draft else {
            return false;
        };
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(d) = self.annotations.binding.as_mut()
            && let Some(preview) = response.dimension_placement
            && d.pull.axis.is_none()
            && (!d.pull.shift || d.pull.previous.is_none())
        {
            d.pull.previous = Some(preview.hold());
        }
        let Some(point) = response.point.filter(|_| response.clicked) else {
            return true;
        };
        let picked = point.position;
        #[cfg(not(target_arch = "wasm32"))]
        if let Draft::Dimension { a, b } = draft
            && self.is_native()
        {
            self.place_dimension(ctx, response, a, b, picked);
            return true;
        }
        match draft {
            Draft::Section { axis } => {
                if self.is_native() {
                    self.panel = Panel::Annotations;
                    self.inspector_open = Some(true);
                }
                let mut normal = Vec3::from_array(axis.unwrap_or(point.normal));
                if normal.dot(Vec3::from_array(response.eye) - Vec3::from_array(picked)) < 0.0 {
                    normal = -normal;
                }
                self.annotations.draft = None;
                self.edit(
                    ctx,
                    json!({"op":"section_place", "point":picked, "normal":normal.to_array()}),
                );
            }
            Draft::Dimension { a: None, .. } => {
                self.annotations.draft = Some(if let Some([a, b]) = response.annotation_edge {
                    Draft::Dimension {
                        a: Some(a),
                        b: Some(b),
                    }
                } else {
                    Draft::Dimension {
                        a: Some(picked),
                        b: None,
                    }
                });
            }
            Draft::Dimension {
                a: Some(a),
                b: None,
            } => {
                if Vec3::from_array(a).distance(Vec3::from_array(picked)) > 1e-6 {
                    self.annotations.draft = Some(Draft::Dimension {
                        a: Some(a),
                        b: Some(picked),
                    });
                }
            }
            Draft::Dimension {
                a: Some(a),
                b: Some(b),
            } => {
                self.annotations.draft = Some(Draft::Dimension { a: None, b: None });
                self.edit(
                    ctx,
                    json!({"op":"dimension_add", "a":a, "b":b, "at":picked}),
                );
            }
            Draft::Text { anchor: None } => {
                #[cfg(not(target_arch = "wasm32"))]
                if self.is_native() {
                    let anchor = response
                        .anchor
                        .map_or_else(|| picked.map(f64::from), |p| p.position);
                    let units = &self.units.document;
                    let text = match response.leader_measure {
                        Some(crate::viewport::LeaderMeasure::Length(length)) => {
                            units.length.format(length)
                        }
                        Some(crate::viewport::LeaderMeasure::Area(area)) => units.label_area(area),
                        None => {
                            let [x, y, z] = anchor;
                            format!("({x:.2}, {y:.2}, {z:.2})")
                        }
                    };
                    self.annotations.leader_start = Some((anchor, text));
                }
                self.annotations.draft = Some(Draft::Text {
                    anchor: Some(picked),
                });
            }
            Draft::Text {
                anchor: Some(anchor),
            } => {
                self.annotations.draft = None;
                self.annotations.focus_leader_text = true;
                let (anchor, text) = (anchor.map(f64::from), String::new());
                #[cfg(not(target_arch = "wasm32"))]
                let (anchor, text) = self
                    .annotations
                    .leader_start
                    .take()
                    .unwrap_or((anchor, text));
                #[cfg(not(target_arch = "wasm32"))]
                let picked = response
                    .anchor
                    .map_or_else(|| picked.map(f64::from), |p| p.position);
                self.annotations.dialog = Some(Dialog::Text {
                    update: json!({"op":"label_add", "anchor":anchor, "at":picked}),
                    text,
                    measured: None,
                    automatic: false,
                    preedit: None,
                });
            }
        }
        true
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn place_dimension(
        &mut self,
        ctx: &Context,
        response: &ViewportResponse,
        a: Option<[f32; 3]>,
        b: Option<[f32; 3]>,
        point: [f32; 3],
    ) {
        let (Some(session), Some(base)) = (self.session.as_ref(), self.modeling.revision()) else {
            return;
        };
        if self.busy {
            return;
        }
        self.error = None;
        if self
            .annotations
            .binding
            .as_ref()
            .is_some_and(|d| &d.session != session || d.base != base)
        {
            self.cancel_annotation();
            self.error = Some(
                self.t(
                    "Model changed. Pick the endpoints again.",
                    "模型已更改，请重新选择标注端点。",
                )
                .into(),
            );
            return;
        }
        if a.is_some() && b.is_some() {
            let Some(placement) = response.dimension_placement else {
                self.error = Some(
                    self.t(
                        "Place the dimension away from the edge.",
                        "请将尺寸线放在边线以外。",
                    )
                    .into(),
                );
                return;
            };
            let Some(d) = self.annotations.binding.take() else {
                return;
            };
            self.annotations.draft = Some(Draft::Dimension { a: None, b: None });
            self.pending_gesture = Some(Gesture::Idle);
            let (axis, offset) = (placement.axis, placement.offset);
            let job = match d.ends {
                DimensionEnds::Attached { ids, vertices } => crate::native::Job::Dimension {
                    session: d.session,
                    base: d.base,
                    ids,
                    vertices,
                    axis,
                    offset,
                },
                DimensionEnds::Fixed(points) => crate::native::Job::Command {
                    session: d.session,
                    request: crate::native::single_step(
                        d.base,
                        formo_api::Step::AddFixedDimension {
                            points,
                            offset,
                            axis,
                        },
                    ),
                },
            };
            self.native_snapshot(
                ctx,
                job,
                crate::api::Update::Edited {
                    select_result: false,
                    line: false,
                },
            );
            return;
        }
        // Only an explicit first Alt-click creates a static measurement.
        // A failed binding must never silently lose its attachment.
        let exact = response
            .anchor
            .map_or_else(|| point.map(f64::from), |a| a.position);
        if a.is_none() && ctx.input(|i| i.modifiers.alt) {
            self.annotations.binding = Some(DimensionDraft {
                pull: Default::default(),
                session: session.clone(),
                base: base.into(),
                ends: DimensionEnds::Fixed([exact; 2]),
            });
            self.annotations.draft = Some(Draft::Dimension {
                a: Some(point),
                b: None,
            });
            return;
        }
        if let Some(DimensionDraft {
            ends: DimensionEnds::Fixed(points),
            ..
        }) = self.annotations.binding.as_mut()
        {
            if glam::DVec3::from(points[0]).distance(exact.into()) > 0.0001 {
                points[1] = exact;
                self.annotations.draft = Some(Draft::Dimension { a, b: Some(point) });
            }
            return;
        }
        let Some(hit) = response.dimension_pick.as_ref() else {
            self.error = Some(
                self.t(
                    "Pick an original endpoint or edge.",
                    "请选取可编辑网格的原始端点或边。",
                )
                .into(),
            );
            return;
        };
        let points = hit.points.map(|p| p.map(|x| x as f32));
        let edge = hit.vertices[0] != hit.vertices[1];
        if let Some(DimensionDraft {
            ends: DimensionEnds::Attached { ids, vertices },
            ..
        }) = self.annotations.binding.as_mut()
        {
            if edge || (hit.id == ids[0] && hit.vertices[0] == vertices[0]) {
                self.error = Some(
                    self.t("Pick another original endpoint.", "请选择另一个原始端点。")
                        .into(),
                );
                return;
            }
            ids[1] = hit.id.clone();
            vertices[1] = hit.vertices[0];
            self.annotations.draft = Some(Draft::Dimension {
                a,
                b: Some(points[0]),
            });
        } else {
            self.annotations.binding = Some(DimensionDraft {
                pull: Default::default(),
                session: session.clone(),
                base: base.into(),
                ends: DimensionEnds::Attached {
                    ids: [hit.id.clone(), hit.id.clone()],
                    vertices: hit.vertices,
                },
            });
            self.annotations.draft = Some(Draft::Dimension {
                a: Some(points[0]),
                b: edge.then_some(points[1]),
            });
        }
    }

    pub(super) fn annotation_axis_keys(&mut self, ctx: &Context) {
        #[cfg(not(target_arch = "wasm32"))]
        if matches!(
            self.annotations.draft,
            Some(Draft::Dimension { b: Some(_), .. })
        ) && let Some(d) = self.annotations.binding.as_mut()
        {
            ctx.input_mut(|input| d.pull.keys(input));
        }
        if let Some(Draft::Section { axis }) = &mut self.annotations.draft {
            ctx.input_mut(|input| {
                for (key, direction) in [
                    (Key::ArrowUp, Some(Vec3::Z)),
                    (Key::ArrowRight, Some(Vec3::X)),
                    (Key::ArrowLeft, Some(Vec3::Y)),
                    (Key::ArrowDown, None),
                ] {
                    if input.consume_key(Modifiers::NONE, key) {
                        *axis = direction.map(|normal| normal.to_array());
                    }
                }
            });
        }
    }

    pub(super) fn annotation_dialog(&mut self, ctx: &Context) {
        let Some(mut dialog) = self.annotations.dialog.take() else {
            return;
        };
        let mut cancel = false;
        let mut submit = false;
        let mut editing_candidate = false;
        let response = chrome::modal(ctx, "annotation-edit", |ui| {
            ui.set_width(chrome::dialog_width(ctx, 396.0));
            let mut shortcut = false;
            match &mut dialog {
                #[cfg(not(target_arch = "wasm32"))]
                Dialog::RemoveAnnotation { name, target, .. } => {
                    let title = match target {
                        Removal::Path(_) => {
                            self.t("Delete this geographic path?", "删除这条地理路径？")
                        }
                        Removal::Profile(_) => {
                            self.t("Delete this terrain profile?", "删除这条地形纵断面？")
                        }
                        Removal::Section(_) => self.t("Remove this section?", "删除这个剖切对象？"),
                        Removal::Dimensions(_) => {
                            self.t("Delete the selected dimensions?", "删除所列尺寸？")
                        }
                        Removal::Labels(indices) if indices.len() > 1 => {
                            self.t("Delete these labels?", "删除这些文字标注？")
                        }
                        Removal::Labels(_) => self.t("Delete this label?", "删除这条文字标注？"),
                    };
                    chrome::dialog_title(ui, title);
                    if let Removal::Labels(indices) | Removal::Dimensions(indices) = target {
                        ui.label(format!(
                            "{} {}",
                            indices.len(),
                            self.t("selected", "条已选标注")
                        ));
                        egui::ScrollArea::vertical()
                            .max_height(180.)
                            .show(ui, |ui| {
                                ui.label(name.as_str());
                            });
                    } else {
                        ui.label(name.as_str());
                    }
                    ui.label(self.t(
                        "The model geometry will stay intact.",
                        "保留模型中所有几何体。",
                    ));
                }
                #[cfg(not(target_arch = "wasm32"))]
                Dialog::CutStyle {
                    original,
                    color,
                    spacing,
                    focus,
                    ..
                } => {
                    chrome::dialog_title(ui, self.t("Section fill", "剖切填充"));
                    if !self.viewport.modeling_aids().show_section_fill {
                        ui.weak(self.t("Section fills are hidden. Turn on Show section fills to see the result.", "剖切填充已隐藏。勾选“显示剖切填充”后可查看效果。"));
                    }
                    ui.label(self.t("Hatch spacing", "填充线距"));
                    let line = ui.add(chrome::dialog_input(
                        egui::TextEdit::singleline(spacing)
                            .hint_text("80 mm")
                            .char_limit(64),
                    ));
                    if std::mem::take(focus) {
                        line.request_focus();
                    }
                    ui.label(self.t("Color (HEX)", "颜色 (HEX)"));
                    let ink = ui.add(chrome::dialog_input(
                        egui::TextEdit::singleline(color)
                            .hint_text(chrome::color_hex(self.default_cut_color()))
                            .char_limit(16),
                    ));
                    ui.horizontal(|ui| {
                        let rgb = chrome::parse_color_hex(color)
                            .unwrap_or_else(|| self.default_cut_color());
                        let swatch = ui.allocate_space(egui::vec2(32., 20.)).1;
                        egui::color_picker::show_color_at(
                            ui.painter(),
                            egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2]),
                            swatch,
                        );
                        let reset = ui.button(self.t("Restore defaults", "恢复默认"));
                        #[cfg(feature = "qa-benchmark")]
                        ui.ctx().data_mut(|d| {
                            d.insert_temp(egui::Id::new("qa-cut-default"), reset.rect.center())
                        });
                        if reset.clicked() {
                            spacing.clear();
                            color.clear();
                        }
                    });
                    if original.parse(self, spacing, color).is_some() {
                        ui.weak(self.t(
                            "Leave color blank to use the style. Spacing applies to line patterns.",
                            "颜色留空时跟随样式。线距只影响线条图案。",
                        ));
                    } else {
                        ui.colored_label(
                            chrome::colors(ui).error,
                            self.t(
                                "Use a length of at least 0.1 mm and six hex digits for the color.",
                                "请输入至少 0.1 毫米的长度和六位十六进制颜色。",
                            ),
                        );
                    }
                    shortcut = (line.lost_focus() || ink.lost_focus())
                        && ui.input(|i| i.key_pressed(Key::Enter));
                    cancel = ui.input(|i| i.key_pressed(Key::Escape));
                }
                Dialog::RenameSection {
                    name,
                    symbol,
                    focus,
                    ..
                } => {
                    chrome::dialog_title(ui, self.t("Rename section", "重命名剖面"));
                    ui.label(self.t("Name", "名称"));
                    let title = ui.add(chrome::dialog_input(
                        egui::TextEdit::singleline(name).char_limit(120),
                    ));
                    if std::mem::take(focus) {
                        title.request_focus();
                    }
                    ui.label(self.t("Symbol", "符号"));
                    let mark = ui.add(chrome::dialog_input(
                        egui::TextEdit::singleline(symbol).char_limit(120),
                    ));
                    shortcut = (title.lost_focus() || mark.lost_focus())
                        && ui.input(|i| i.key_pressed(Key::Enter));
                    cancel = ui.input(|i| i.key_pressed(Key::Escape));
                }
                Dialog::Text {
                    text,
                    measured,
                    automatic,
                    preedit,
                    ..
                } => {
                    chrome::dialog_title(
                        ui,
                        if measured.is_some() {
                            self.t("Dimension text", "尺寸文字")
                        } else {
                            self.t("Leader text", "引线文字")
                        },
                    );
                    if let Some(measured) = measured {
                        ui.checkbox(
                            automatic,
                            self.t("Automatically display measured value", "自动显示测量值"),
                        );
                        ui.label(RichText::new(format!("<> = {measured}")).color(chrome::colors(ui).muted));
                    }
                    if !*automatic {
                        let field = chrome::dialog_input(egui::TextEdit::multiline(text)
                            .desired_rows(3).hint_text(self.t("Enter text…", "输入文字…")))
                            .desired_width(ui.available_width());
                        let id = ui.make_persistent_id("annotation-text");
                        let (input, pending) = composed_text_input(
                            ui, id, field, preedit, ctx.input(|i| self.uninterrupted_input(i)),
                        );
                        editing_candidate = pending;
                        if std::mem::take(&mut self.annotations.focus_leader_text) {
                            input.request_focus();
                        }
                        shortcut = input.has_focus() && chrome::apply_multiline(ctx);
                        ui.label(
                            RichText::new(self.t(
                                "Enter for a new line · Ctrl+Enter to apply",
                                "Enter 换行 · Ctrl+Enter 应用",
                            ))
                            .color(chrome::colors(ui).muted),
                        );
                    }
                }
            }
            chrome::dialog_actions(ui, |ui| {
                let valid = match &dialog {
                    #[cfg(not(target_arch = "wasm32"))]
                    Dialog::RemoveAnnotation { session, base, .. } => {
                        self.current_annotation(session, base)
                    }
                    #[cfg(not(target_arch = "wasm32"))]
                    Dialog::CutStyle {
                        original,
                        color,
                        spacing,
                        ..
                    } => original
                        .parse(self, spacing, color)
                        .is_some_and(|s| s != *original),
                    Dialog::RenameSection { name, symbol, .. } => {
                        !name.trim().is_empty() && !symbol.trim().is_empty()
                    }
                    Dialog::Text {
                        text,
                        automatic,
                        measured,
                        ..
                    } => {
                        *automatic
                            || (measured.is_some() || !text.trim().is_empty())
                                && text.chars().count() <= 2048
                    }
                };
                let label = self.t("Apply", "应用");
                #[cfg(not(target_arch = "wasm32"))]
                let label = if matches!(&dialog, Dialog::RemoveAnnotation { .. }) {
                    self.t("Delete", "删除")
                } else {
                    label
                };
                let valid = valid && !editing_candidate;
                let apply = ui.add_enabled(valid, chrome::dialog_primary(label));
                #[cfg(all(feature = "qa-benchmark", not(target_arch = "wasm32")))]
                if matches!(&dialog, Dialog::CutStyle { .. }) {
                    ui.ctx().data_mut(|d| {
                        d.insert_temp(egui::Id::new("qa-cut-apply"), apply.rect.center())
                    });
                }
                submit = (valid && shortcut) || apply.clicked();
                cancel |= ui
                    .add(chrome::dialog_secondary(self.t("Cancel", "取消")))
                    .clicked();
            });
        });
        if submit {
            let update = match dialog {
                #[cfg(not(target_arch = "wasm32"))]
                Dialog::RemoveAnnotation {
                    session,
                    base,
                    target,
                    ..
                } => {
                    self.confirm_annotation(ctx, session, base, target);
                    return;
                }
                #[cfg(not(target_arch = "wasm32"))]
                Dialog::CutStyle {
                    id,
                    original,
                    color,
                    spacing,
                    ..
                } => {
                    let Some(next) = original.parse(self, &spacing, &color) else {
                        return;
                    };
                    next.command(id)
                }
                Dialog::RenameSection {
                    id, name, symbol, ..
                } => {
                    json!({"op":"section_rename", "id":id, "name":name, "symbol":symbol})
                }
                Dialog::Text {
                    mut update,
                    text,
                    automatic,
                    ..
                } => {
                    update["text"] = if automatic { "".into() } else { text.into() };
                    update
                }
            };
            if self.is_native()
                && update["op"] == "dimension_edit"
                && let Some(row) = self
                    .annotations
                    .snapshot
                    .dimensions
                    .iter()
                    .find(|r| update["id"] == r.id)
                && update["text"]
                    .as_str()
                    .is_some_and(|s| s == row.text || s.trim().is_empty() && row.text.is_empty())
            {
                return;
            }
            self.edit(ctx, update);
        } else if !cancel && !response.should_close() {
            self.annotations.dialog = Some(dialog);
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn current_annotation(&self, session: &str, base: &str) -> bool {
        self.is_native()
            && !self.busy
            && self.edit_path.is_empty()
            && self.session.as_deref() == Some(session)
            && self.modeling.revision() == Some(base)
    }
    #[cfg(not(target_arch = "wasm32"))]
    fn confirm_annotation(
        &mut self,
        ctx: &Context,
        session: String,
        base: String,
        target: Removal,
    ) {
        if self.current_annotation(&session, &base) {
            self.native_snapshot(
                ctx,
                match target {
                    Removal::Profile(id) => crate::native::Job::ConfirmedRoute {
                        session,
                        base,
                        id,
                        profile: true,
                    },
                    Removal::Path(id) => crate::native::Job::ConfirmedRoute {
                        session,
                        base,
                        id,
                        profile: false,
                    },
                    Removal::Section(id) => {
                        crate::native::Job::ConfirmedSection { session, base, id }
                    }
                    Removal::Dimensions(indices) => crate::native::Job::ConfirmedDimensions {
                        session,
                        base,
                        indices,
                    },
                    Removal::Labels(indices) => crate::native::Job::ConfirmedLabel {
                        session,
                        base,
                        indices,
                    },
                },
                super::Update::Edited {
                    select_result: false,
                    line: false,
                },
            );
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn request_section_removal(&mut self, ctx: &Context) -> bool {
        if let Some(id) = self.annotations.selected_plane {
            if let Some(section) = self.annotations.snapshot.sections.iter().find(|s| s.uid==id && s.editable) {
                self.remove_section(ctx,id,&section.name.clone(),false);
            }
            return true;
        }
        let Some(ViewportTool::SectionBox(frame, _)) = self.annotation_viewport_tool() else {
            return false;
        };
        if let Some(s) = self
            .annotations
            .snapshot
            .boxes
            .iter()
            .find(|s| s.geometry.uid == frame.uid)
        {
            self.remove_section(ctx, frame.uid, &s.name.clone(), true);
        }
        true
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn request_profile_removal(&mut self, id: String, name: String) {
        if let (Some(session), Some(base)) = (self.session.clone(), self.modeling.revision()) {
            self.annotations.dialog = Some(Dialog::RemoveAnnotation {
                session,
                base: base.into(),
                target: Removal::Profile(id),
                name,
            });
        }
    }

    fn remove_section(&mut self, ctx: &Context, id: u64, _name: &str, is_box: bool) {
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() {
            if let (Some(session), Some(base)) = (self.session.clone(), self.modeling.revision()) {
                self.annotations.dialog = Some(Dialog::RemoveAnnotation {
                    session,
                    base: base.into(),
                    target: Removal::Section(id),
                    name: _name.into(),
                });
            }
            return;
        }
        let op = if is_box {
            "section_box_delete"
        } else {
            "section_delete"
        };
        self.edit(ctx, json!({"op":op,"id":id}));
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn box_distance(&self) -> Option<(u64, usize, f64, f64)> {
        let ViewportTool::SectionBox(geometry, Some(grip)) = self.annotation_viewport_tool()? else {
            return None;
        };
        if !self.is_native() {return None;}
        let id = geometry.uid;
        let face = grip.face;
        let direction = if grip.displacement().abs() < 0.0001 {
            if face % 2 == 0 { -1. } else { 1. }
        } else {
            grip.displacement().signum()
        };
        let coordinate = self
            .annotations
            .snapshot
            .boxes
            .iter()
            .find(|s| s.geometry.uid == id)?
            .precise?[face % 2][face / 2];
        Some((id, face, coordinate, direction.into()))
    }

    fn box_value(&mut self, ctx: &Context, id: u64, face: usize, text: String) {
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() {
            if let Some(value) = self.units.document.parse_native("length", &text) {
                self.edit(
                    ctx,
                    json!({"op":"section_box_edit","id":id,"face":face,"value":value}),
                );
            } else {
                self.error = Some(self.t("Enter a length.", "请输入长度。").into());
            }
            return;
        }
        self.edit(
            ctx,
            json!({"op":"section_box_edit","id":id,"face":face,"value":text}),
        );
    }

    pub(super) fn annotations_panel(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = 0.;
        let (en, zh) = Panel::Annotations.label();
        self.panel_heading(ui, self.t(en, zh));
        let scoped = self.is_native() && !self.edit_path.is_empty();
        if scoped {
            ui.label(self.t(
                "Leave the group to edit sections and annotations.",
                "退出组编辑后可修改剖切和标注。",
            ));
        }
        ui.add_enabled_ui(self.session.is_some() && !self.busy && !scoped, |ui| {
            let [plane, new_box] = annotation_buttons(ui, [
                (self.t("Section Plane", "剖面"), true),
                (self.t("New Section Box", "新建剖切盒"), true),
            ]);
            if plane {
                self.start_annotation(AnnotationTool::Section, ui.ctx());
            }
            if new_box {
                self.add_section_box(ui.ctx());
            }
            ui.add_space(6.);
            let [dimension, text] = annotation_buttons(ui, [
                (self.t("Dimension", "尺寸"), true),
                (self.t("Leader Text", "文字标注"), true),
            ]);
            if dimension {
                self.start_annotation(AnnotationTool::Dimension, ui.ctx());
            }
            if text {
                self.start_annotation(AnnotationTool::Text, ui.ctx());
            }
            ui.add_space(12.0);
            if self.is_native() {
                let mut changes = serde_json::Map::new();
                self.section_fill_controls(ui, &mut changes);
                if !changes.is_empty() {
                    self.edit(ui.ctx(), json!({"op":"modeling_aids","aids":changes}));
                }
            }
            if !self.annotations.snapshot.sections.is_empty() {
                ui.add_space(12.);
            }
            for section in self.annotations.snapshot.sections.clone() {
                let selected = self.annotations.section == Some(section.uid);
                let enabled = !self.is_native() || section.editable;
                let sense = if enabled { Sense::click() } else { Sense::hover() };
                let (rect, response) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 36.), sense);
                if selected {
                    chrome::accent(ui.painter(), rect);
                }
                let text = if section.name.is_empty() {
                    &section.symbol
                } else {
                    &section.name
                };
                super::inspector::row_label(
                    ui, rect, text, 12.,
                    egui::FontId::proportional(15.),
                    if enabled { chrome::colors(ui).ink } else { chrome::colors(ui).muted },
                );
                response.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::WidgetType::SelectableLabel,
                        enabled,
                        selected,
                        text,
                    )
                });
                #[cfg(not(target_arch = "wasm32"))]
                if self.is_native() && self.edit_path.is_empty() {
                    if !enabled {
                        response.on_hover_text(format!(
                            "{} · {}", section.layer, self.t("Layer hidden or locked", "图层已隐藏或锁定"),
                        ));
                        continue;
                    }
                    let response = response.on_hover_text(text);
                    self.section_menu(&response, Some(section.uid));
                    if response.clicked() {
                        self.select_section_plane(section.uid);
                    }
                    continue;
                }
                if response.clicked() {
                    self.annotations.section = Some(section.uid);
                }
            }
            if let Some(section) = self
                .annotations
                .snapshot
                .sections
                .iter()
                .find(|section| Some(section.uid) == self.annotations.section)
                .cloned()
            {
                ui.add_space(8.);
                ui.scope(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(12., 6.);
                    self.section_properties(ui, &section);
                });
            }
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(12., 6.);
                self.section_box_panel(ui);
            });
            ui.add_space(12.0);
            ui.separator();
            self.annotation_style(ui);
            self.annotation_rows(ui);
        });
    }

    fn section_box_panel(&mut self, ui: &mut Ui) {
        let boxes = self.annotations.snapshot.boxes.clone();
        if boxes.is_empty() {
            return;
        }
        ui.add_space(12.0);
        ui.label(RichText::new(self.t("Section Boxes", "剖切盒")).font(chrome::medium(17.)));
        for section in &boxes {
            let id = section.geometry.uid;
            let selected = self.annotations.section_box == Some(id);
            let name = if section.name.is_empty() { self.t("Section Box", "剖切盒") } else { &section.name };
            let response=chrome::menu_row(ui,name,"",selected,true);
            #[cfg(not(target_arch="wasm32"))]
            if self.is_native(){self.section_menu(&response,Some(id));}
            if response.clicked() {
                #[cfg(not(target_arch = "wasm32"))]
                if self.is_native() {
                    self.select_section_box(id);
                    continue;
                }
                self.annotations.section_box = Some(id);
                self.annotations.box_edit = true;
            }
        }
        let Some(section) = boxes.iter().find(|section| Some(section.geometry.uid) == self.annotations.section_box) else {
            return;
        };
        let id = section.geometry.uid;
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() {
            annotation_field(ui, self.chinese, self.t("Name", "名称"), |ui| {
                let source = (
                    "box-name",
                    self.session.as_deref(),
                    self.modeling.revision(),
                    id,
                );
                if self.annotations.focus_box_name == Some(id) {
                    self.annotations.focus_box_name = None;
                    let field = ui.make_persistent_id(source);
                    ui.memory_mut(|m| m.request_focus(field));
                    ui.scroll_to_cursor(Some(egui::Align::Center));
                }
                if let Some(name) =
                    super::drafting::committed_name(ui, source, section.name.clone())
                {
                    self.edit(
                        ui.ctx(),
                        json!({"op":"section_box_edit","id":id,"name":name}),
                    );
                }
            });
        }
        let mut cut = section.active;
        let mut frame = section.frame;
        if ui.checkbox(&mut cut, self.t("Cut model", "切割模型")).changed() {
            self.edit(ui.ctx(), json!({"op":"section_box_edit","id":id,"active":cut}));
        }
        if ui.checkbox(&mut frame, self.t("Show box frame", "显示盒框")).changed() {
            self.edit(ui.ctx(), json!({"op":"section_box_edit","id":id,"frame":frame}));
        }
        let grips_label = self.t("Edit face grips", "编辑各面手柄");
        if ui
            .add_enabled(
                !self.is_native() || self.viewport.modeling_aids().show_section_planes,
                egui::Checkbox::new(&mut self.annotations.box_edit, grips_label),
            )
            .changed()
        {
            self.annotations.draft = None;
            if self.annotations.box_edit {
                self.annotations.selected_plane = None;
            }
        }
        let mut pattern = section.fill_pattern.as_str();
        self.cut_pattern(ui, "section-box-fill", &mut pattern);
        if pattern != section.fill_pattern {
            self.edit(ui.ctx(), json!({"op":"section_box_edit","id":id,"pattern":pattern}));
        }
        #[cfg(not(target_arch = "wasm32"))]
        self.cut_style_fields(ui, id, section.style);
        for (face, side) in ["X−", "X+", "Y−", "Y+", "Z−", "Z+"].into_iter().enumerate() {
            annotation_field(ui, self.chinese, side, |ui| {
                if let Some(g) = self.annotations.grip.as_ref()
                    && g.drag.initial.uid == id && g.drag.face == face
                {
                    // A preview coordinate must never be committed by a
                    // property field losing focus.
                    ui.label(RichText::new(self.units.length(g.drag.value)).color(chrome::colors(ui).marker));
                } else if let Some(value) = committed_field(ui, (id, face), self.units.length(section.geometry.value(face)), "", "") {
                    self.box_value(ui.ctx(),id,face,value);
                }
            });
        }
        ui.add_space(6.);
        let delete = egui::Button::new(self.t("Delete Section Box", "删除剖切盒"));
        if ui.add_sized([ui.available_width(), 36.], delete).clicked() {
            self.remove_section(ui.ctx(),id,&section.name,true);
        }
    }

    pub(super) fn outliner_sections(&mut self, ui: &mut Ui, search: &str) -> bool {
        let mut matched = false;
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() && self.edit_path.is_empty() {
            for section in self.annotations.snapshot.sections.clone() {
                if !self.outliner_filter.section(
                    search,
                    &section.name,
                    &section.symbol,
                    section.frame,
                    self.annotations.selected_plane == Some(section.uid),
                ) {
                    continue;
                }
                matched = true;
                ui.push_id(("section-plane", section.uid), |ui| {
                    let selected = self.annotations.selected_plane == Some(section.uid);
                    // Keep the focused row focusable while its edit is in flight. Disabling
                    // a button surrenders keyboard focus before the new snapshot arrives.
                    let response = chrome::menu_row(
                        ui,
                        &section.name,
                        &section.symbol,
                        selected,
                        section.editable && (!self.busy || selected),
                    );
                    #[cfg(feature = "qa-benchmark")]
                    if ui.is_rect_visible(response.rect) {
                        ui.ctx().data_mut(|d| {
                            d.insert_temp(
                                egui::Id::new("qa-section-outliner"),
                                response.rect.center(),
                            )
                        });
                    }
                    self.section_menu(&response, Some(section.uid));
                    if !self.busy && response.clicked() {
                        self.select_section_plane(section.uid);
                        self.annotations.plane_row = Some(response.id);
                        response.request_focus();
                        if response.double_clicked() {
                            self.toggle_plane_cut(ui.ctx(), &section);
                        }
                    }
                });
            }
        }
        for section in self.annotations.snapshot.boxes.clone() {
            let label = if section.name.is_empty() {
                self.t("Section Box", "剖切盒")
            } else {
                &section.name
            };
            let show = if self.is_native() {
                self.outliner_filter.section(
                    search, label, "", section.frame,
                    self.annotations.box_edit && self.annotations.section_box == Some(section.geometry.uid),
                )
            } else {
                search.is_empty() || label.to_lowercase().contains(search)
            };
            if !show {
                continue;
            }
            matched = true;
            let response = chrome::menu_row(ui, label, "", false, !self.busy);
            #[cfg(not(target_arch = "wasm32"))]
            if self.is_native() && self.edit_path.is_empty() {
                self.section_menu(&response, Some(section.geometry.uid));
                if response.clicked() {
                    self.select_section_box(section.geometry.uid);
                }
                continue;
            }
            if response.clicked() {
                self.annotations.section_box = Some(section.geometry.uid);
                self.annotations.box_edit = true;
                self.panel = Panel::Annotations;
            }
        }
        matched
    }

    fn section_properties(&mut self, ui: &mut Ui, section: &Section) {
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() {
            let target = ui.make_persistent_id((
                "section-layer", &self.session, self.modeling.revision(), section.uid,
            ));
            ui.push_id(target, |ui| {
                annotation_field(ui, self.chinese, self.t("Layer", "图层"), |ui| {
                    let action = super::Action::AssignLayer;
                    let button = ui.add_enabled(
                        section.editable,
                        egui::Button::new(&section.layer).truncate(),
                    ).on_hover_text(action.label(self));
                    #[cfg(feature = "qa-benchmark")]
                    if button.enabled() && ui.is_rect_visible(button.rect) {
                        ui.ctx().data_mut(|d| {
                            d.insert_temp(egui::Id::new("qa-section-layer"), button.rect.center())
                        });
                    }
                    if button.clicked() {
                        self.select_section_plane(section.uid);
                        if self.annotations.selected_plane == Some(section.uid) {
                            self.run(ui.ctx(), action);
                        }
                    }
                });
            });
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() && section.editable {
            annotation_field(ui, self.chinese, self.t("Offset", "沿法线偏移"), |ui| {
                if let Some(text) = committed_field(
                    ui,
                    ("normal-offset", &self.session, self.modeling.revision(), section.uid),
                    String::new(),
                    &self.units.length(0.),
                    "",
                ) {
                    if let Some(distance) = self.units.document.parse_native("length", &text) {
                        self.edit(
                            ui.ctx(),
                            json!({"op":"section_offset","id":section.uid,"distance":distance}),
                        );
                    } else {
                        self.error = Some(self.t("Enter a length.", "请输入长度。").into());
                    }
                }
            });
        }
        let mut enabled = section.active;
        let mut frame = section.frame;
        ui.add_enabled_ui(section.editable, |ui| {
            ui.columns(2, |cols| {
                if cols[0].checkbox(&mut enabled, self.t("Enabled", "已启用")).changed() {
                    self.edit(
                        cols[0].ctx(),
                        json!({"op":"section_enable", "id":section.uid, "enabled":enabled}),
                    );
                }
                if cols[1].checkbox(&mut frame, self.t("Show plane", "显示剖面框")).changed() {
                    self.edit(
                        cols[1].ctx(),
                        json!({"op":"section_frame", "id":section.uid, "shown":frame}),
                    );
                }
            });
            let [reverse, align] = annotation_buttons(ui, [
                (self.t("Reverse", "反向"), true),
                (self.t("Align View", "对齐视图"), !self.viewport.locked),
            ]);
            if reverse {
                self.edit(ui.ctx(), json!({"op":"section_reverse", "id":section.uid}));
            }
            if align {
                self.align_to_section(section);
            }
            ui.add_space(4.);
            let mut pattern = section.fill_pattern.as_str();
            self.cut_pattern(ui, "section-fill", &mut pattern);
            if pattern != section.fill_pattern {
                self.edit(
                    ui.ctx(),
                    json!({"op":"section_fill", "id":section.uid, "pattern":pattern}),
                );
            }
            #[cfg(not(target_arch = "wasm32"))]
            self.cut_style_fields(ui, section.uid, section.style);
            ui.add_space(8.);
            let [rename, remove] = annotation_buttons(ui, [
                (self.t("Rename", "重命名"), true),
                (self.t("Delete", "删除"), true),
            ]);
            if rename {
                self.rename_section(section);
            }
            if remove {
                self.remove_section(ui.ctx(), section.uid, &section.name, false);
            }
        });
    }

    fn fill_name(&self, pattern: &str) -> &'static str {
        match pattern {
            "hatch" => self.t("Hatch", "排线"),
            "cross" => self.t("Cross Hatch", "交叉排线"),
            "solid" => self.t("Solid", "实填"),
            "layers" => self.t("By Layer", "按图层"),
            _ => self.t("No Fill", "无填充"),
        }
    }

    fn annotation_style(&mut self, ui: &mut Ui) {
        ui.add_space(8.0);
        ui.label(RichText::new(self.t("Dimension Style", "尺寸样式")).font(chrome::medium(17.)));
        ui.add_space(8.);
        let gap = if ui.ctx().content_rect().height() < 780. { 2. } else { 6. };
        let style = self.annotations.snapshot.style.clone();
        let mut length = style.length.as_str();
        let mut precision = style.precision;
        let mut ends = style.ends.as_str();
        let mut show_unit = style.show_unit;
        let mut color = style.color;
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = gap;
            annotation_field(ui, self.chinese, self.t("Unit", "单位"), |ui| {
                let _length = chrome::combo_box("dimension-length")
                    .width(ui.available_width())
                    .truncate()
                    .selected_text(self.dimension_unit(length))
                    .show_ui(ui, |ui| {
                        ui.set_min_width(if self.chinese { 176. } else { 260. });
                        for option in &style.units {
                            let _choice = chrome::combo_option(
                                ui,
                                &mut length,
                                option.as_str(),
                                self.dimension_unit(option),
                            );
                            #[cfg(feature = "qa-benchmark")]
                            if option == "mm" {
                                ui.ctx().data_mut(|d| {
                                    d.insert_temp(egui::Id::new("qa-dim-mm"), _choice.rect.center())
                                });
                            }
                        }
                    });
                #[cfg(feature = "qa-benchmark")]
                ui.ctx().data_mut(|d| {
                    d.insert_temp(
                        egui::Id::new("qa-dim-length"),
                        _length.response.rect.center(),
                    )
                });
            });
            annotation_field(ui, self.chinese, self.t("Precision", "精度"), |ui| {
                let fractional = length.ends_with("-frac");
                let label = |digits: u8| {
                    if fractional {
                        super::units::FRACTIONS[usize::from(digits.min(4))].to_string()
                    } else {
                        digits.to_string()
                    }
                };
                chrome::combo_box("dimension-precision")
                    .width(ui.available_width())
                    .selected_text(label(precision))
                    .show_ui(ui, |ui| {
                        for value in 0..=if fractional { 4 } else { 6 } {
                            chrome::combo_option(ui, &mut precision, value, label(value));
                        }
                    });
            });
            annotation_field(ui, self.chinese, self.t("Ends", "端点"), |ui| {
                chrome::combo_box("dimension-ends")
                    .width(ui.available_width())
                    .selected_text(self.end_name(ends))
                    .show_ui(ui, |ui| {
                        ui.set_min_width(152.);
                        for value in ["arrow", "tick", "none"] {
                            chrome::combo_option(ui, &mut ends, value, self.end_name(value));
                        }
                    });
            });
            ui.spacing_mut().interact_size.y = 32.;
            let _suffix = ui
                .add_enabled(
                    !length.starts_with("ft-in"),
                    egui::Checkbox::new(&mut show_unit, self.t("Show unit", "显示单位")),
                )
                .on_disabled_hover_text(self.t(
                    "Combined feet and inches always keep both marks.",
                    "英尺与英寸合用时始终保留两种符号。",
                ));
            #[cfg(feature = "qa-benchmark")]
            ui.ctx().data_mut(|d| {
                d.insert_temp(egui::Id::new("qa-dim-suffix"), _suffix.rect.center())
            });
        });
        ui.add_space(gap + 4.);
        let mut update = json!({"op":"annotation_style"});
        if length != style.length {
            update["length"] = length.into();
        }
        if precision != style.precision {
            update["precision"] = precision.into();
        }
        if ends != style.ends {
            update["ends"] = ends.into();
        }
        if show_unit != style.show_unit {
            update["show_unit"] = show_unit.into();
        }
        let mut error = None;
        ui.add_enabled_ui(!self.busy, |ui| {
            ui.spacing_mut().item_spacing.y = gap;
            annotation_field(ui, self.chinese, self.t("Text size", "文字大小"), |ui| {
                if let Some(text) =
                    committed_field(ui, "dimension-size", style.font_size.to_string(), "", "pt")
                {
                    if let Ok(value) = text.parse::<u8>()
                        && (6..=28).contains(&value)
                    {
                        update["font_size"] = value.into();
                    } else {
                        error = Some(self.t(
                            "Enter a whole text size from 6 to 28 pt.",
                            "请输入 6 至 28 pt 的整数文字大小。",
                        ));
                    }
                }
            });
            annotation_field(ui, self.chinese, self.t("Dimension color", "标注颜色"), |ui| {
                if chrome::color_edit(
                    ui,
                    &mut color,
                    None,
                    self.t("Dimension color", "标注颜色"),
                    self.chinese,
                )
                .changed()
                {
                    update["color"] = json!(color);
                }
            });
            annotation_field(ui, self.chinese, self.t("Baseline spacing", "基线行距"), |ui| {
                if let Some(text) = committed_field(
                    ui,
                    "dimension-baseline",
                    style.base_step_mm.to_string(),
                    "",
                    "mm",
                ) {
                    if let Ok(value) = text.parse::<f64>()
                        && (1.0..=60.0).contains(&value)
                    {
                        update["base_step_mm"] = json!(value);
                    } else {
                        error = Some(self.t(
                            "Enter a paper baseline spacing from 1 to 60 mm.",
                            "请输入 1 至 60 mm 的纸面基线行距。",
                        ));
                    }
                }
            });
        });
        if update.as_object().is_some_and(|fields| fields.len() > 1) {
            self.edit(ui.ctx(), update);
        }
        if let Some(error) = error {
            self.error = Some(error.into());
        }
    }

    fn dimension_unit<'a>(&self, unit: &'a str) -> &'a str {
        match unit {
            "mm" => self.t("Millimetres (mm)", "毫米 (mm)"),
            "cm" => self.t("Centimetres (cm)", "厘米 (cm)"),
            "m" => self.t("Metres (m)", "米 (m)"),
            "in" => self.t("Inches (in)", "英寸 (in)"),
            "ft" => self.t("Feet (ft)", "英尺 (ft)"),
            "in-frac" => self.t("Fractional inches", "分数英寸"),
            "ft-in" => self.t("Feet and inches", "英尺和英寸"),
            "ft-in-frac" => self.t("Fractional feet and inches", "分数英尺和英寸"),
            _ => unit,
        }
    }

    fn end_name(&self, ends: &str) -> &'static str {
        match ends {
            "tick" => self.t("Oblique tick", "斜线"),
            "none" => self.t("None", "无"),
            _ => self.t("Arrow", "箭头"),
        }
    }

    fn annotation_rows(&mut self, ui: &mut Ui) {
        let snapshot = &self.annotations.snapshot;
        if snapshot.dimensions.is_empty() && snapshot.labels.is_empty() {
            return;
        }
        ui.add_space(14.);
        ui.separator();
        ui.add_space(10.);
        ui.spacing_mut().item_spacing = Vec2::new(10., 6.);
        ui.spacing_mut().interact_size.y = 34.;
        let mut change = None;
        let dimensions = snapshot.dimensions.iter().map(|d| {
            (
                "dimension",
                &d.id,
                d.label.as_str(),
                &d.text,
                Some(&d.measured),
                d.editable,
            )
        });
        let labels = snapshot.labels.iter().map(|l| {
            (
                "label",
                &l.id,
                l.text.lines().next().unwrap_or_default(),
                &l.text,
                None,
                l.editable,
            )
        });
        for (kind, id, summary, text, measured, editable) in dimensions.chain(labels) {
            ui.push_id(id, |ui| {
                ui.horizontal(|ui| {
                    let width = (ui.available_width() - 130.).max(24.);
                    ui.add_sized(
                        [width, 34.],
                        egui::Label::new(RichText::new(summary).color(chrome::colors(ui).ink)).truncate(),
                    );
                    if ui
                        .add_enabled(editable, egui::Button::new(self.t("Edit", "编辑"))
                            .min_size(Vec2::new(50., 34.)).frame_when_inactive(false))
                        .clicked()
                    {
                        change = Some((
                            kind,
                            id,
                            Some(Dialog::Text {
                                update: json!({"op":format!("{kind}_edit"),"id":id}),
                                automatic: measured.is_some() && text.is_empty(),
                                preedit: None,
                                text: text.clone(),
                                measured: measured.cloned(),
                            }),
                        ));
                    }
                    if ui
                        .add_enabled(
                            editable,
                            egui::Button::new(RichText::new(self.t("Delete", "删除")).color(chrome::colors(ui).muted))
                                .min_size(Vec2::new(60., 34.)).frame_when_inactive(false),
                        )
                        .clicked()
                    {
                        change = Some((kind, id, None));
                    }
                });
            });
        }
        let Some((kind, id, edit)) = change else {
            return;
        };
        if let Some(dialog) = edit {
            self.annotations.focus_leader_text = true;
            self.annotations.dialog = Some(dialog);
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() && kind == "dimension" {
            if let Some(index) = id.strip_prefix("dimension:").and_then(|s| s.parse().ok()) {
                self.remove_dimensions(vec![index]);
            }
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() && kind == "label" {
            if let Some(index) = id.strip_prefix("label:").and_then(|s| s.parse().ok()) {
                self.remove_labels(vec![index]);
            }
            return;
        }
        self.edit(ui.ctx(), json!({"op":format!("{kind}_delete"),"id":id}));
    }
}
