#[cfg(not(target_arch = "wasm32"))]
#[path = "component_catalog.rs"]
mod bundled;

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    io::Cursor,
    sync::mpsc::{self, Receiver, Sender},
};

use eframe::egui::{
    self, Align, Align2, Color32, Context, FontId, Layout, Rect, RichText, Stroke, Ui, Vec2,
};
use serde::Deserialize;
use serde_json::json;

use super::{Action, Panel, Tool, Workbench, actions::{NameTarget, RowTargets}};
use crate::{
    api,
    chrome::{self, INK},
    viewport::{RenderScene, ViewportResponse},
};

#[derive(Clone, Copy, Default, Eq, Hash, PartialEq)]
enum Source {
    Document,
    #[default]
    Builtin,
}

impl Source {
    fn api_name(self) -> &'static str {
        match self {
            Self::Document => "document",
            Self::Builtin => "builtin",
        }
    }
}

#[derive(Clone, Eq, Hash, PartialEq)]
struct ComponentKey {
    source: Source,
    id: String,
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Copy)]
enum Insertion {
    Instance(usize),
    Definition,
}

#[derive(Clone, Deserialize)]
struct Component {
    id: String,
    name: String,
    name_zh: Option<String>,
    #[serde(default)]
    category: String,
    category_zh: Option<String>,
    #[serde(default)]
    thumbnail: bool,
    #[serde(default)]
    instances: Vec<String>,
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    insertion: Option<Insertion>,
    #[cfg(not(target_arch = "wasm32"))]
    #[serde(skip)]
    preview_id: Option<String>,
}

impl Component {
    fn name(&self, chinese: bool) -> &str {
        if chinese {
            self.name_zh.as_deref().unwrap_or(&self.name)
        } else {
            &self.name
        }
    }

    fn category(&self, chinese: bool) -> &str {
        if chinese {
            self.category_zh.as_deref().unwrap_or(&self.category)
        } else {
            &self.category
        }
    }

    fn matches(&self, normalized: &str) -> bool {
        [
            self.name.as_str(),
            self.name_zh.as_deref().unwrap_or_default(),
            self.category.as_str(),
            self.category_zh.as_deref().unwrap_or_default(),
        ]
        .iter()
        .any(|name| name.to_lowercase().contains(normalized))
    }
}

#[derive(Deserialize)]
struct Catalog {
    builtin: Vec<Component>,
    document: Vec<Component>,
}

impl Catalog {
    // Keep definition indices local to one snapshot. Instance names are
    // independent and a definition can span several editing contexts.
    #[cfg(not(target_arch = "wasm32"))]
    fn native(rows: &[api::OutlinerGroup]) -> Self {
        let mut by_definition = HashMap::new();
        let mut document = Vec::new();
        for (index, row) in rows.iter().enumerate() {
            let Some(definition) = row.definition.filter(|_| row.component && !row.billboard)
            else {
                continue;
            };
            let (slot, nested_only) = by_definition.entry(definition).or_insert_with(|| {
                document.push(Component {
                    id: row.id.clone(),
                    name: row.name.clone(),
                    name_zh: None,
                    category: String::new(),
                    category_zh: None,
                    thumbnail: false,
                    instances: Vec::new(),
                    insertion: None,
                    preview_id: None,
                });
                (document.len() - 1, true)
            });
            *nested_only &= row.nested_source;
            let i = *slot;
            document[i].instances.push(row.id.clone());
            if row.component_preview {
                document[i].preview_id.get_or_insert_with(|| row.id.clone());
            }
            if row.component_pin.is_some() {
                document[i].insertion.get_or_insert(Insertion::Instance(index));
            }
        }
        for (i, nested_only) in by_definition.into_values() {
            if nested_only {
                let entry = &mut document[i];
                entry.insertion = Some(Insertion::Definition);
                entry.preview_id = Some(entry.id.clone());
            }
        }
        document.sort_by_cached_key(|entry| {
            (
                std::cmp::Reverse(entry.instances.len()),
                entry.name.to_lowercase(),
            )
        });
        Self {
            builtin: bundled::catalog(),
            document,
        }
    }

    fn from_source(&self, source: Source) -> &[Component] {
        match source {
            Source::Document => &self.document,
            Source::Builtin => &self.builtin,
        }
    }
}

enum Thumbnail {
    Loading,
    Image(egui::TextureHandle),
    Missing,
}

struct Placement {
    component: ComponentKey,
    preview: Option<RenderScene>,
    #[cfg(not(target_arch = "wasm32"))]
    native: Option<NativePlacement>,
}

#[cfg(not(target_arch = "wasm32"))]
struct NativePlacement {
    source: NativeSource,
    revision: String,
    session: String,
    offset: [f64; 3],
    mesh: Vec<[[f32; 3]; 2]>,
}

#[cfg(not(target_arch = "wasm32"))]
enum NativeSource {
    Instance(String),
    Definition { id: String, starter: Option<&'static str> },
    Model {
        figures: Vec<(crate::native::InsertFigure, egui::TextureHandle)>,
        live: Option<(String, String)>,
        clip: std::sync::Arc<formo_core::model::GeometryClip>,
    },
}

#[cfg(not(target_arch = "wasm32"))]
fn insertion_point(response: &ViewportResponse) -> Option<[f64; 3]> {
    let point = response.point?;
    Some(
        response
            .anchor
            .map_or_else(|| point.position.map(f64::from), |a| a.position),
    )
}

#[derive(Deserialize)]
struct PastePreview {
    reference: [f32; 3],
    mesh: RenderScene,
}

enum Response {
    #[cfg(not(target_arch = "wasm32"))]
    Starter(u64, Result<NativePlacement, String>),
    Catalog(Result<Catalog, String>),
    Thumbnail(ComponentKey, Result<egui::ColorImage, String>),
    Preview(ComponentKey, Result<RenderScene, String>),
    Paste(u64, Result<PastePreview, String>),
    Parts(String, Result<PartsReport, String>),
}

#[derive(Deserialize)]
struct Part {
    id: String,
    name: String,
    material: String,
    size: [f64; 3],
    hidden: bool,
}

#[derive(Deserialize)]
struct Cut {
    qty: usize,
    size: [f64; 3],
    material: String,
}

#[derive(Deserialize)]
struct PartsReport {
    name: String,
    rows: Vec<Part>,
    cut: Vec<Cut>,
    text_en: String,
    text_zh: String,
}

#[cfg(not(target_arch = "wasm32"))]
impl PartsReport {
    fn native(list: formo_core::model::display::PartList, fmt: &super::units::LengthFormat) -> Self {
        use std::fmt::Write;
        let fmt = fmt.for_cut_list();
        let mut text_en = String::from("Qty\tParts\tMaterial\tLength\tWidth\tThickness\n");
        let mut text_zh = String::from("数量\t零件\t材质\t长度\t宽度\t厚度\n");
        let cell = |name: &str| {
            let name = name.replace(['\t', '\n', '\r'], " ");
            if name.trim_start().starts_with(['=', '+', '-', '@']) {
                format!("'{name}")
            } else {
                name
            }
        };
        let mut cut = Vec::with_capacity(list.cut.len());
        for line in list.cut {
            let [l, w, t] = line.size.map(|v| fmt.format(v));
            let qty = line.names.len();
            let names = cell(&line.names.join(", "));
            let material = cell(&line.material);
            for (out, surface) in [(&mut text_en, "surface"), (&mut text_zh, "表面")] {
                let thickness = if line.size[2] < 0.0005 { surface } else { &t };
                writeln!(out, "{qty}\t{names}\t{material}\t{l}\t{w}\t{thickness}").unwrap();
            }
            cut.push(Cut { qty, size: line.size, material: line.material });
        }
        Self {
            name: list.name,
            rows: list.rows.into_iter().map(|p| Part {
                id: p.id, name: p.name, material: p.material, size: p.size, hidden: p.hidden,
            }).collect(),
            cut,
            text_en,
            text_zh,
        }
    }
}

struct Replacement {
    #[cfg(not(target_arch = "wasm32"))]
    pick: RowTargets,
    ids: Vec<String>,
    targets: HashSet<String>,
    keep: bool,
}

impl Replacement {
    // The chooser offers a new definition for the entire selection.
    // A direct card context action can intentionally unify a mixed family.
    fn offers(&self, entry: &Component) -> bool {
        !entry.instances.iter().any(|id| self.targets.contains(id))
    }
}

pub(super) struct Components {
    source: Source,
    search: String,
    category: String,
    selected: Option<String>,
    catalog: Option<std::sync::Arc<Catalog>>,
    loading: bool,
    needs_refresh: bool,
    error: Option<String>,
    thumbnails: HashMap<ComponentKey, Thumbnail>,
    #[cfg(not(target_arch = "wasm32"))]
    sampling: bool,
    #[cfg(not(target_arch = "wasm32"))]
    order: std::collections::VecDeque<ComponentKey>,
    placement: Option<Placement>,
    #[cfg(not(target_arch = "wasm32"))]
    starter_request: u64,
    paste_request: u64,
    paste: Option<PastePreview>,
    replacement: Option<Replacement>,
    #[cfg(not(target_arch = "wasm32"))]
    card_pick: Option<(String, RowTargets)>,
    parts_id: Option<String>,
    parts_result: Option<Result<PartsReport, String>>,
    parts_loading: bool,
    generation: u64,
    messages: (Sender<(u64, Response)>, Receiver<(u64, Response)>),
}

impl Default for Components {
    fn default() -> Self {
        Self {
            source: Source::default(),
            search: String::new(),
            category: String::new(),
            selected: None,
            catalog: None,
            loading: false,
            needs_refresh: true,
            error: None,
            thumbnails: HashMap::new(),
            #[cfg(not(target_arch = "wasm32"))]
            sampling: false,
            #[cfg(not(target_arch = "wasm32"))]
            order: Default::default(),
            placement: None,
            #[cfg(not(target_arch = "wasm32"))]
            starter_request: 0,
            paste_request: 0,
            paste: None,
            replacement: None,
            #[cfg(not(target_arch = "wasm32"))]
            card_pick: None,
            parts_id: None,
            parts_result: None,
            parts_loading: false,
            generation: 0,
            messages: mpsc::channel(),
        }
    }
}

impl Components {
    #[cfg(all(test,not(target_arch = "wasm32")))]
    pub(super) fn thumbnail_requested(&self) -> bool {
        self.sampling || !self.thumbnails.is_empty()
    }

    fn request(
        &self,
        ctx: &Context,
        url: String,
        response: impl FnOnce(Result<Vec<u8>, String>) -> Response + Send + 'static,
    ) {
        let sender = self.messages.0.clone();
        let generation = self.generation;
        let ctx = ctx.clone();
        api::fetch(api::Request::get(url), move |result| {
            if sender.send((generation, response(result))).is_ok() {
                ctx.request_repaint();
            }
        });
    }
}

impl Workbench {
    pub(super) fn component_targets(&self) -> Vec<String> {
        let selected = super::id_membership(self.selected.iter(), self.outliner_groups.len());
        self.outliner_groups
            .iter()
            .filter(|group| {
                group.component && !group.billboard && selected(&group.id)
            })
            .map(|group| group.id.clone())
            .collect()
    }

    // A hierarchy must be the entire pick. Count companions before filtering
    // by component type, including guides and annotations outside the tree.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn single_root_container(&self, id: &str) -> bool {
        self.edit_path.is_empty() && matches!(self.selected.as_slice(), [only] if only == id)
            && self.hidden_selection.is_empty() && self.selected_guides.is_empty()
            && !self.has_selected_annotations() && self.annotations.selected_plane.is_none()
            && self.reference_image.selected.is_empty() && self.edit_instances.is_none()
            && self.python_console.edit_ids.is_empty() && self.idle_context_pick()
            && !self.preview_active() && !self.scene_transition_active()
            && self.part_selection.as_ref().is_none_or(|p| p.closed() && p.matches(&self.selected))
    }

    // Only explicit picks of a component hierarchy use this gate. Keep a
    // selected ordinary group opaque, even when a component lives inside it.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn container_group_check(&self) -> Option<Result<(), &'static str>> {
        if self.hidden_selection.is_empty() && self.selected.iter().all(|id|
            self.layer_owner(id).is_some_and(|owner| owner.placement.is_some()))
        {
            return None;
        }
        let selected = super::id_membership(
            self.selected.iter().chain(&self.hidden_selection), self.outliner_groups.len(),
        );
        // The native snapshot is parent-first, before outliner sorting. A
        // component can have a mesh of its own as well as child placements.
        let root = self.outliner_groups.windows(2).find_map(|pair| {
            let row = &pair[0];
            (row.component && pair[1].parent.as_ref() == Some(&row.id) && selected(&row.id))
                .then_some(row)
        })?;
        Some(self.check_container_companions(root))
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn check_container_companions(&self, root: &api::OutlinerGroup) -> Result<(), &'static str> {
        let selection = self.t(
            "Select one independent top-level component with children and loose edges or faces only.",
            "请在顶层选择一个已独立的含子件组件，只搭配散边或面建组。",
        );
        if !self.edit_path.is_empty() || !self.python_console.edit_ids.is_empty()
            || self.edit_instances.is_some() || !self.mixed_geometry_only()
        {
            return Err(selection);
        }
        if root.container_unique {
            return Err(self.t(
                "Make this shared component unique before grouping it with loose geometry.",
                "请先将此共享组件独立化，再与散几何建组。",
            ));
        }
        // A released sibling can leave shared children outside the last
        // shell. Being able to explode it does not imply private ownership.
        if root.container_explode && !root.container_wrap {
            return Err(self.t(
                "This component still shares its children. Select an independent component to group with loose geometry.",
                "此组件的子件仍与其他实例共享定义。请选择子件也已独立的组件与散几何建组。",
            ));
        }
        if self.selected.len() > formo_api::MAX_GROUP_MEMBERS {
            return Err(self.t("Select fewer objects to group.", "选中的对象过多，请减少选择后再建组。"));
        }
        let protected = self.t(
            "Check the component, loose geometry, layers and saved scenes for restrictions.",
            "请检查组件、散几何、图层和已保存的场景是否受限。",
        );
        if !root.container_wrap || self.modeling.revision().is_none()
            || self.modeling.document_id().is_none() || !self.idle_context_pick()
            || self.scene_transition_active() || self.terrain_viewport_tool().is_some()
            || self.solid_text_placement()
        {
            return Err(protected);
        }
        let mut pending: HashSet<_> = self.selected.iter().collect();
        if pending.len() != self.selected.len() || !pending.remove(&root.id) {
            return Err(selection);
        }
        let mut budget = 131_072usize;
        if let Some(pick) = &self.part_selection {
            for p in pick.parts() {
                if !p.vertices.is_empty() {
                    return Err(self.t(
                        "Deselect explicit vertices before grouping with this component.",
                        "请先取消单独选中的顶点，再与此组件建组。",
                    ));
                }
                if p.whole && !p.closed() && self.viewport.copy_source(&p.id)
                    .is_none_or(|s| !s.selection_covers_mesh(p.edges.len(), p.faces.len()))
                {
                    return Err(protected);
                }
                budget = budget.checked_sub(p.edges.len() + p.faces.len()).ok_or_else(|| {
                    self.t(
                        "Select at most 131,072 loose edges and faces in total.",
                        "伴选的散边和面总数不能超过 131,072。",
                    )
                })?;
            }
        }
        // The same occurrence check used to enter a mixed pick rejects a
        // second closed owner, stale rows and mismatched element selections.
        if self.mixed_group_target() != Some(root.id.as_str()) {
            return Err(selection);
        }
        for row in &self.outliner_groups {
            if !pending.remove(&row.id) {
                continue;
            }
            if row.depth != 0 || row.parent.is_some() || row.component || row.picture
                || row.billboard || row.solid_text || row.protected_text || row.release_blocked
            {
                return Err(protected);
            }
        }
        if pending.is_empty() { Ok(()) } else { Err(selection) }
    }

    pub(super) fn unique_targets(&self) -> Result<Vec<String>, &'static str> {
        let targets = self.component_targets();
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() && self.edit_path.is_empty() && !targets.is_empty() {
            let selected = super::id_membership(targets.iter(), self.outliner_groups.len());
            if self.outliner_groups.iter().any(|row| row.parent.as_ref().is_some_and(&selected)) {
                // Do not detach just the leaves of an unsupported mixed pick.
                if targets.len() != 1 || !self.single_root_container(&targets[0]) {
                    return Err(self.t(
                        "Select one component with children by itself to make it unique.",
                        "请单独选择一个含子件的组件再独立化。",
                    ));
                }
                if !self.outliner_groups.iter().any(|row| row.id == targets[0] && row.container_unique) {
                    return Err(self.t(
                        "This component with children cannot be made unique. Select an editable shared component.",
                        "此含子件的组件无法独立化。请选择可编辑的共享组件。",
                    ));
                }
            }
        }
        Ok(targets)
    }

    // A selected closed group does not count as selecting its nested
    // components. Inside a group we only explain a disabled command.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn unique_hint(&self) -> Option<&'static str> {
        if !self.is_native() || self.busy || self.session.is_none() || self.sheets_active()
            || self.selected.is_empty() && self.hidden_selection.is_empty()
        {
            return None;
        }
        if self.edit_path.is_empty() {
            return self.unique_targets().err();
        }
        let path = &self.python_console.edit_ids;
        let selected = super::id_membership(
            self.selected.iter().chain(&self.hidden_selection), self.outliner_groups.len(),
        );
        let mut count = 0;
        let mut blocked = false;
        let mut outside = path.len() != self.edit_path.len();
        for row in self.outliner_groups.iter().filter(|r| r.component && selected(&r.id)) {
            count += 1;
            blocked |= !row.member_unique;
            outside |= row.depth != path.len() || row.parent.as_ref() != path.last();
        }
        if count == 0 {
            return None;
        }
        if self.edit_instances.is_some() {
            return Some(self.t(
                "Exit component editing and select instances in their parent group.",
                "请先退出组件编辑，再在所属组中选择实例。",
            ));
        }
        if count >= formo_api::MAX_STEPS {
            return Some(self.t(
                "Make up to 255 components unique at once. Select fewer instances.",
                "每次最多独立化 255 个组件，请减少选中的实例。",
            ));
        }
        if let Some(pick) = self.part_selection.as_ref().filter(|p| p.matches(&self.selected)) {
            let [vertices, edges, faces] = pick.counts();
            if vertices != 0 {
                return Some(self.t(
                    "Deselect explicit vertices before making components unique.",
                    "请先取消单独选中的顶点，再独立化组件。",
                ));
            }
            if edges + faces > 131_072 {
                return Some(self.t(
                    "Select at most 131,072 edges and faces in total.",
                    "选中的边和面合计不能超过 131,072 个。",
                ));
            }
        }
        if self.selected.len() > formo_api::MAX_OBJECT_EDITS {
            return Some(self.t(
                "Select at most 8,192 objects in total.",
                "选中的对象合计不能超过 8,192 个。",
            ));
        }
        if !self.hidden_selection.is_empty() || !self.selected_guides.is_empty()
            || self.has_selected_annotations() || self.annotations.selected_plane.is_some()
            || !self.reference_image.selected.is_empty()
        {
            return Some(self.t(
                "Keep only visible geometry and instances selected in the open group.",
                "请只保留当前组内可见的几何体和实例。",
            ));
        }
        if !matches!(self.gesture, super::Gesture::Idle) && self.selected.len() > 1 {
            return Some(self.t(
                "Finish or cancel the current operation first.",
                "请先完成或取消当前操作。",
            ));
        }
        // The snapshot stores a joint eligibility bit, not a failure reason.
        // A singleton and an unavailable peer must not be confused.
        Some(if blocked && !outside {
            self.t(
                "Select shared components without children. Check that all instances, parent groups and layers are visible and unlocked.",
                "仅支持没有子件的共享组件。请检查全部实例、父组及相关图层是否可见且未锁定。",
            )
        } else {
            self.t(
                "Reselect editable members directly inside the same open group.",
                "请重新选择同一打开组内可编辑的直属成员。",
            )
        })
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn member_unique_targets(&self) -> Option<Vec<&str>> {
        let path = &self.python_console.edit_ids;
        if self.edit_instances.is_some() || path.is_empty() || path.len() != self.edit_path.len()
            || !(1..=formo_api::MAX_OBJECT_EDITS).contains(&self.selected.len())
            || !self.hidden_selection.is_empty() || !self.selected_guides.is_empty()
            || self.has_selected_annotations() || self.annotations.selected_plane.is_some()
            || !self.reference_image.selected.is_empty()
            || (self.selected.len() == 1 && self.local_selection())
            || (self.selected.len() > 1 && !matches!(self.gesture, super::Gesture::Idle))
        {
            return None;
        }
        // A closed sibling is retained by its placement. Its own descendants
        // are outside this edit scope and are never additional detach targets.
        let mut pending: HashSet<_> = self.selected.iter().collect();
        if pending.len() != self.selected.len() {
            return None;
        }
        // Resolve every selected component, including ineligible ones, in
        // model order. Reserve the final step for collision-free renames.
        let mut targets = Vec::new();
        for row in &self.outliner_groups {
            if !pending.remove(&row.id) {
                continue;
            }
            let owner = self.layer_owner(&row.id)?;
            if row.depth != path.len() || row.parent.as_ref() != path.last()
                || row.billboard || row.solid_text || row.protected_text
                || !owner.editable || owner.hidden || owner.locked
            {
                return None;
            }
            if row.component {
                if !row.member_unique || targets.len() >= formo_api::MAX_STEPS - 1 {
                    return None;
                }
                targets.push(row.id.as_str());
            } else if owner.placement.is_some()
                && self.viewport.editable_source(std::slice::from_ref(&row.id)).is_none()
            {
                return None;
            }
            if pending.is_empty() {
                break;
            }
        }
        if targets.is_empty() || !pending.is_empty() {
            return None;
        }
        if let Some(pick) = &self.part_selection {
            if !pick.matches(&self.selected) {
                return None;
            }
            let mut remaining = 131_072usize;
            for p in pick.parts() {
                if !p.vertices.is_empty() {
                    return None;
                }
                if p.closed() {
                    if p.has_geometry() || self.layer_owner(&p.id)?.placement.is_some() {
                        return None;
                    }
                } else {
                    remaining = remaining.checked_sub(p.edges.len() + p.faces.len())?;
                    if self.layer_owner(&p.id)?.placement.is_none() || p.whole
                        || !p.has_geometry() || !self.editable_member_rows(p)
                    {
                        return None;
                    }
                }
            }
        }
        Some(targets)
    }

    // Model order matches the Make Unique targets. Consume names as if the
    // changes were sequential, but publish just one edit with the detach.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn name_unique_components(&self, request: &mut formo_api::Request) {
        use formo_api::{EditTargets, ObjectEdit, Step, Target};
        if request.steps.len() >= formo_api::MAX_STEPS {
            return;
        }
        let mut taken = HashMap::<String, usize>::new();
        let mut candidates = HashMap::new();
        for row in &self.outliner_groups {
            *taken.entry(row.name.clone()).or_default() += 1;
            // A hierarchy detach is a single step and preserves all names.
            if row.component && !row.container_unique && row.depth == self.edit_path.len()
                && (row.depth == 0
                    || row.member_unique && row.parent.as_ref() == self.python_console.edit_ids.last())
            {
                candidates.insert(row.id.as_str(), row.name.as_str());
            }
        }
        let mut targets = Vec::new();
        let mut names = Vec::new();
        for step in &request.steps {
            let Step::MakeUnique {
                target: Target::Id { id },
            } = step
            else {
                return;
            };
            let Some(&name) = candidates.get(id.as_str()) else {
                return;
            };
            if taken[name] <= 1 {
                continue;
            }
            let (base, mut number) = if let Some((base, n)) = name.rsplit_once('#')
                && !n.is_empty()
                && n.bytes().all(|b| b.is_ascii_digit())
            {
                let Ok(number) = n.parse::<u128>() else {
                    continue;
                };
                (base.trim_end(), number)
            } else {
                (name, 1)
            };
            // Never truncate a user's label or prevent an otherwise valid
            // detach when the suffix cannot fit the document's name limit.
            while let Some(next) = number.checked_add(1) {
                number = next;
                let candidate = format!("{base} #{number}");
                if candidate.chars().count() > 120 {
                    break;
                }
                if !taken.contains_key(&candidate) {
                    *taken.get_mut(name).unwrap() -= 1;
                    taken.insert(candidate.clone(), 1);
                    targets.push(Target::Id { id: id.clone() });
                    names.push(candidate);
                    break;
                }
            }
        }
        if !targets.is_empty() {
            request.steps.push(Step::EditObjects {
                targets: EditTargets::Items(targets),
                edit: ObjectEdit::Rename { names },
            });
        }
    }

    pub(super) fn component_from_parts(&self) -> bool {
        self.local_selection()
            || self.is_native()
                && self
                    .part_selection
                    .as_ref()
                    .is_some_and(|p| !p.others.is_empty())
    }

    pub(super) fn can_make_component(&self) -> bool {
        if self.is_native() && !self.hidden_selection.is_empty() {
            return false;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() && self.selected.len() > 1 {
            return self.selected.len() <= formo_api::MAX_GROUP_MEMBERS
                && self.part_selection.is_none()
                && self.selected.iter().all(|id| {
                    self.viewport.editable_source(std::slice::from_ref(id)).is_some()
                });
        }
        (self.can_group || self.is_native() && self.selected.len() == 1)
            && !self.selected.is_empty()
            && !self.outliner_groups.iter().any(|group| {
                self.selected.contains(&group.id)
                    && (group.billboard || self.selected.len() == 1 && group.component)
            })
    }

    pub(super) fn open_make_component(&mut self, _ctx: &Context) {
        let group = self.outliner_groups.iter().find(|group| {
            !self.local_selection() && self.selected.len() == 1 && self.selected[0] == group.id
        });
        let name = group.map(|group| group.name.clone()).unwrap_or_else(|| {
            let base = self.t("Component", "组件");
            (1..)
                .map(|number| format!("{base} #{number}"))
                .find(|name| !self.outliner_groups.iter().any(|group| group.name == *name))
                .unwrap()
        });
        #[cfg(not(target_arch = "wasm32"))]
        if !self.reference_selection().is_empty() {
            self.name_dialog(NameTarget::PictureComponent(self.reference_selection().to_vec()), name);
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native()
            && (!self.edit_path.is_empty() || self.component_from_parts() || self.selected.len() > 1)
        {
            let part = if let Some(part) = &self.part_selection {
                part.clone()
            } else {
                // Ctrl+A, window selection and the outliner can store just
                // IDs. Resolve them once, without changing the user's pick.
                match self.viewport.select_rows(&self.selected, false, &[], None) {
                    Some(crate::viewport::BoundaryPick::Selected(p))
                        if p.parts().count() == self.selected.len()
                            && p.parts().all(|row| {
                                // Group edits deliberately keep even a full pick
                                // as loose rows. Never infer a whole mesh from
                                // just the visible subset of a hidden boundary.
                                row.has_geometry() && if self.edit_path.is_empty() {
                                    row.whole
                                } else {
                                    self.viewport.copy_source(&row.id).is_some_and(|source| {
                                        source.selection_covers_mesh(row.edges.len(), row.faces.len())
                                    })
                                }
                            }) => p,
                    _ => {
                        self.command_notice = Some((_ctx.input(|i| i.time) + 4., self.t(
                            "Select complete, visible meshes to make one component.",
                            "请先确保所选网格完整可见，再制作组件。",
                        ).into()));
                        return;
                    }
                }
            };
            if !self.edit_path.is_empty() && !self.editable_member_rows(&part) {
                self.command_notice = Some((_ctx.input(|i| i.time) + 4., self.t(
                    "Select visible, unprotected edges or faces in this group.",
                    "请在当前组内选择可见且未受保护的边或面。",
                ).into()));
                return;
            }
            self.name_dialog(
                NameTarget::LocalComponent {
                    rows: RowTargets::capture(self),
                    from_owners: self.part_selection.is_none(),
                    part,
                },
                name,
            );
            return;
        }
        self.name_dialog(NameTarget::Component(RowTargets::capture(self)), name);
    }

    pub(super) fn open_component_replacement(&mut self, ctx: &Context) {
        self.cancel_component_placement();
        let ids = self.component_targets();
        self.components.replacement = Some(Replacement {
            #[cfg(not(target_arch = "wasm32"))]
            pick: RowTargets::capture(self),
            targets: ids.iter().cloned().collect(),
            ids,
            keep: true,
        });
        self.components.source = Source::Document;
        self.components.category.clear();
        self.components.search.clear();
        self.components.selected = None;
        self.run(ctx, Action::ShowPanel(Panel::Components));
    }

    pub(super) fn cancel_component_replacement(&mut self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.components.card_pick = None;
        }
        self.components.replacement.take().is_some()
    }

    pub(super) fn split_component_target(&self) -> Option<&str> {
        if !self.edit_path.is_empty() {
            return None;
        }
        let id = self.single_part_group()?;
        if self.is_native()
            && (self.local_selection()
                || !self.hidden_selection.is_empty()
                || !self.selected_guides.is_empty()
                || !self.annotations.selected_dimensions.is_empty()
                || !self.annotations.selected_labels.is_empty()
                || self.annotations.selected_plane.is_some()
                || self.outliner_groups.iter().enumerate().any(|(i, g)| {
                    (g.id == id && (g.component || g.solid_text || g.parent.is_some()))
                        || (g.parent.as_deref() == Some(id)
                            && (g.component
                                || g.solid_text
                                || g.billboard
                                || g.locked
                                || g.hidden
                                || self
                                    .outliner_groups
                                    .get(i + 1)
                                    .is_some_and(|next| next.depth > g.depth)))
                }))
        {
            return None;
        }
        self.objects
            .iter()
            .any(|obj| obj.id == id && obj.editable)
            .then_some(id)
    }

    fn single_part_group(&self) -> Option<&str> {
        let [id] = self.selected.as_slice() else {
            return None;
        };
        self.outliner_groups
            .iter()
            .find(|group| group.id == *id && !group.billboard)
            .map(|group| group.id.as_str())
    }

    fn parts_container(&self) -> Option<String> {
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() {
            if self.local_selection() || self.edit_instances.is_some() || !self.hidden_selection.is_empty()
                && self.python_console.edit_ids.is_empty() {
                return None;
            }
            let parent = self.python_console.edit_ids.last();
            if let Some(id) = self.single_part_group()
                && (parent.is_none() || self.outliner_groups.iter().any(|g| g.parent.as_deref() == Some(id)))
            {
                return Some(id.to_owned());
            }
            return parent.cloned();
        }
        if let Some(id) = self.single_part_group() {
            let group = self.outliner_groups.iter().find(|group| group.id == id)?;
            let children = self
                .outliner_groups
                .iter()
                .any(|node| node.parent.as_deref() == Some(id));
            return if !children && !self.edit_path.is_empty() {
                group.parent.clone().or_else(|| Some(id.to_owned()))
            } else {
                Some(id.to_owned())
            };
        }
        self.components
            .parts_id
            .as_ref()
            .filter(|id| {
                !self.edit_path.is_empty()
                    && self.outliner_groups.iter().any(|group| &group.id == *id)
            })
            .cloned()
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn native_part_action(
        &mut self, ctx: &Context, parent: String, part: Option<String>, visible: Option<bool>,
    ) {
        let (Some(session), Some(base)) = (self.session.clone(), self.modeling.revision()) else {
            return;
        };
        if self.busy || self.local_selection() || self.edit_instances.is_some() {
            return;
        }
        let job = crate::native::Job::PartAction {
            session,
            base: base.to_owned(),
            from: self.python_console.edit_ids.clone(),
            parent,
            part,
            visible,
            chinese: self.chinese,
        };
        let update = if visible.is_some() {
            api::Update::Edited { select_result: false, line: false }
        } else {
            self.set_tool(Tool::Select);
            self.begin_selection_change();
            api::Update::OutlinerPicked
        };
        self.native_snapshot(ctx, job, update);
    }

    pub(super) fn component_parts_panel(&mut self, ui: &mut Ui) {
        use crate::api::Update;
        self.panel_heading(ui, self.t("Parts", "零件"));
        let Some(id) = self.parts_container() else {
            ui.label(
                RichText::new(self.t("Select a group or component.", "请选择组或组件。"))
                    .color(chrome::colors(ui).muted),
            );
            return;
        };
        if self.components.parts_id.as_ref() != Some(&id) {
            self.components.parts_id = Some(id.clone());
            self.components.parts_result = None;
            self.components.parts_loading = false;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.components.parts_result.is_none() && !self.busy
            && let (Some(projects), Some(session), Some(revision)) =
                (&self.native, &self.session, self.modeling.revision())
        {
            self.components.parts_result = Some(projects
                .part_list(session, revision, &self.python_console.edit_ids, &id)
                .map(|list| PartsReport::native(list, &self.units.document.length))
                .map_err(|e| if self.chinese {
                    "无法读取零件，请在当前编辑范围内选择较小的组。".into()
                } else { e }));
        }
        if self.components.parts_result.is_none() {
            if !self.components.parts_loading
                && let Some(url) = self.session_url("component-parts")
            {
                self.components.parts_loading = true;
                let url = format!("{url}?id={id}");
                self.components.request(ui.ctx(), url, move |response| {
                    Response::Parts(id, response.and_then(super::delivery::decode))
                });
            }
            ui.spinner();
            return;
        }
        let report = match self.components.parts_result.as_ref().unwrap() {
            Ok(report) => report,
            Err(error) => {
                ui.colored_label(chrome::colors(ui).marker, error);
                return;
            }
        };
        let count = report.rows.len();
        let subtitle = if self.chinese {
            format!("{} · {} 个零件", report.name, count)
        } else {
            format!("{} · {} parts", report.name, count)
        };
        ui.label(RichText::new(subtitle).color(chrome::colors(ui).muted));
        let mut pick = None;
        let mut visibility = None;
        if report.rows.is_empty() {
            ui.label(if self.is_native() {
                self.t("This group has no parts.", "此组没有直属零件。")
            } else {
                self.t("Split the group to list its parts.", "拆分组后即可查看零件。")
            });
        }
        for part in &report.rows {
            ui.push_id(&part.id, |ui| {
                let active = self.selected.contains(&part.id);
                let (row, rect) =
                    super::inspector::collection_row(ui, &part.name, active, 66.0, false);
                super::inspector::row_text(ui, row.rect, &part.name, 10.0, chrome::colors(ui).ink);
                let state_label = if part.hidden {
                    self.t("Hidden", "隐藏")
                } else {
                    self.t("Visible", "显示")
                };
                let state_area =
                    Rect::from_min_max(egui::pos2(rect.right() - 62.0, rect.top()), rect.max);
                #[cfg(feature = "qa-benchmark")]
                ui.ctx().data_mut(|d| {
                    d.insert_temp(egui::Id::new(format!("qa-part-row-{}", part.id)), row.rect.center());
                    d.insert_temp(egui::Id::new(format!("qa-part-state-{}", part.id)), state_area.center());
                });
                let state = ui.interact(state_area, ui.id().with("visible"), egui::Sense::click());
                state.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::WidgetType::Checkbox,
                        !self.busy,
                        !part.hidden,
                        state_label,
                    )
                });
                chrome::paint_control(ui, &state, state_area, false);
                ui.painter().text(
                    state_area.center(),
                    Align2::CENTER_CENTER,
                    state_label,
                    FontId::proportional(14.0),
                    chrome::colors(ui).muted,
                );
                if !self.busy && state.clicked() {
                    visibility = Some((Some(part.id.clone()), part.hidden));
                }
                if !self.busy && !part.hidden && row.clicked() {
                    pick = Some(part.id.clone());
                }
                if active {
                    super::inspector::field_row(
                        ui,
                        self.t("L × W × T", "长 × 宽 × 厚"),
                        |ui| {
                            let size = part_size(part.size, self.chinese);
                            let label = if part.size[2] < 0.0005 {
                                size.rsplit_once(" × ").map_or_else(|| size.clone(),
                                    |(dims, kind)| format!("{dims} mm · {kind}"))
                            } else {
                                format!("{size} mm")
                            };
                            ui.add(egui::Label::new(&label).truncate()).on_hover_text(label);
                        },
                    );
                    super::inspector::field_row(ui, self.t("Material", "材质"), |ui| {
                        let material = if part.material.is_empty() {
                            self.t("Default", "默认")
                        } else {
                            &part.material
                        };
                        ui.add(egui::Label::new(material).truncate())
                            .on_hover_text(material);
                    });
                }
            });
        }
        if count > 0 {
            ui.separator();
            ui.label(RichText::new(self.t("Cut list", "下料清单")).size(17.0));
            let colors = chrome::colors(ui);
            let mut line = |size: &str, material: &str, qty: &str, color| {
                ui.horizontal(|ui| {
                    let width = (ui.available_width() - 2. * ui.spacing().item_spacing.x).max(0.);
                    for (text, fraction) in [(size, 0.54), (material, 0.30), (qty, 0.16)] {
                        ui.add_sized([width * fraction, 24.],
                            egui::Label::new(RichText::new(text).color(color)).truncate()
                                .halign(Align::Min)).on_hover_text(text);
                    }
                });
            };
            line(self.t("Size / mm", "尺寸 / mm"), self.t("Material", "材质"), self.t("Qty", "数量"), colors.muted);
            for cut in &report.cut {
                let material = if cut.material.is_empty() { self.t("Default", "默认") } else { &cut.material };
                line(&part_size(cut.size, self.chinese), material, &cut.qty.to_string(), colors.ink);
            }
            let mut all_visible = report.rows.iter().all(|part| !part.hidden);
            let all = ui.add_enabled(
                !self.busy,
                egui::Checkbox::new(&mut all_visible, self.t("Show all parts", "显示所有零件")),
            );
            #[cfg(feature = "qa-benchmark")]
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("qa-parts-all"), all.rect.center()));
            if all.changed() {
                visibility = Some((None, all_visible));
            }
        }
        ui.separator();
        let mut split = false;
        ui.horizontal_wrapped(|ui| {
            let split_button = ui
                .add_enabled(
                    !self.busy && self.split_component_target() == Some(id.as_str()),
                    chrome::dialog_secondary(self.t("Split into Parts", "拆为零件")),
                );
            #[cfg(feature = "qa-benchmark")]
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("qa-parts-split"), split_button.rect.center()));
            split = split_button.clicked();
            if ui
                .add_enabled(
                    count > 0,
                    chrome::dialog_primary(self.t("Copy Cut List", "复制下料清单")),
                )
                .clicked()
            {
                ui.ctx().copy_text(if self.chinese {
                    report.text_zh.clone()
                } else {
                    report.text_en.clone()
                });
            }
        });
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() {
            if split {
                self.run(ui.ctx(), Action::SplitComponent);
            } else if let Some(part) = pick {
                self.native_part_action(ui.ctx(), id, Some(part), None);
            } else if let Some((part, visible)) = visibility {
                self.native_part_action(ui.ctx(), id, part, Some(visible));
            }
            return;
        }
        if let Some(part) = pick {
            self.command(
                ui.ctx(),
                json!({"op":"outliner_pick_group", "id":part}),
                Update::OutlinerPicked,
            );
        } else if let Some((part, visible)) = visibility {
            self.edit(
                ui.ctx(),
                json!({"op":"component_parts_visible", "id":id, "part":part, "visible":visible}),
            );
        } else if split {
            self.edit(ui.ctx(), json!({"op":"component_split", "ids":[id]}));
        }
    }

    pub(super) fn invalidate_components(&mut self, replaced: bool) {
        if self.is_native() {
            self.cancel_component_replacement();
        }
        let state = &mut self.components;
        state.generation += 1;
        state.needs_refresh = true;
        state.loading = false;
        state.paste = None;
        self.paste_pending = false;
        state.error = None;
        state.parts_result = None;
        state.parts_loading = false;
        #[cfg(not(target_arch = "wasm32"))]
        state.order.clear();
        state.thumbnails.retain(|key, thumbnail| {
            key.source == Source::Builtin && matches!(thumbnail, Thumbnail::Image(_))
        });
        #[cfg(not(target_arch = "wasm32"))]
        if state.placement.as_ref().is_some_and(|p| p.native.is_some() || self.native.is_some()) {
            state.placement = None;
        }
        if replaced {
            state.catalog = None;
            state.selected = None;
            state.placement = None;
            state.replacement = None;
            state.parts_id = None;
        }
    }

    pub(super) fn poll_components(&mut self, ctx: &Context) {
        let state = &mut self.components;
        while let Ok((generation, response)) = state.messages.1.try_recv() {
            #[cfg(not(target_arch = "wasm32"))]
            if matches!(response, Response::Thumbnail(..)) {
                state.sampling = false;
            }
            if generation != state.generation {
                continue;
            }
            match response {
                #[cfg(not(target_arch = "wasm32"))]
                Response::Starter(request, result) => {
                    if request == state.starter_request && state.placement.as_ref()
                        .is_some_and(|p| p.component.source == Source::Builtin && p.native.is_none())
                    {
                        match result {
                            Ok(preview) if self.session.as_ref()==Some(&preview.session)
                                && self.modeling.revision()==Some(preview.revision.as_str()) =>
                                state.placement.as_mut().unwrap().native = Some(preview),
                            Ok(_) => state.placement = None,
                            Err(e) => { state.placement = None; self.error = Some(e); }
                        }
                    }
                }
                Response::Catalog(result) => {
                    state.loading = false;
                    match result {
                        Ok(catalog) => {
                            state.error = None;
                            state.catalog = Some(catalog.into());
                        }
                        Err(error) => state.error = Some(error),
                    }
                }
                Response::Thumbnail(key, result) => {
                    let thumbnail = match result {
                        Ok(image) => Thumbnail::Image(ctx.load_texture(
                            format!("component-{}-{}", key.source.api_name(), key.id),
                            image,
                            egui::TextureOptions::LINEAR,
                        )),
                        Err(_) => Thumbnail::Missing,
                    };
                    state.thumbnails.insert(key, thumbnail);
                }
                Response::Preview(key, result) => {
                    if let Some(placement) = &mut state.placement
                        && placement.component == key
                        && let Ok(preview) = result
                    {
                        placement.preview = Some(preview);
                    }
                }
                Response::Paste(request, result) => {
                    if self.paste_pending && request == state.paste_request {
                        match result {
                            Ok(preview) => state.paste = Some(preview),
                            Err(error) => {
                                self.paste_pending = false;
                                self.error = Some(error);
                            }
                        }
                    }
                }
                Response::Parts(id, result) => {
                    if state.parts_id.as_ref() == Some(&id) {
                        state.parts_loading = false;
                        state.parts_result = Some(result);
                    }
                }
            }
        }
    }

    fn refresh_component_library(&mut self, ctx: &Context) {
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() {
            let state = &mut self.components;
            if state.needs_refresh {
                // Keep the active built-in card across edits. Switching to the
                // first document card here can place an unrelated component.
                if state.catalog.is_none() {
                    state.source = Source::Document;
                }
                let mut catalog = Catalog::native(&self.outliner_groups);
                if let (Some(projects), Some(session), Some(revision)) =
                    (&self.native, &self.session, self.modeling.revision())
                    && let Some(kept) = projects.kept_components(session, revision)
                {
                    catalog
                        .document
                        .extend(kept.into_iter().map(|(id, name, editable)| Component {
                            preview_id: (editable && self.edit_path.is_empty()).then(|| id.clone()),
                            id,
                            name,
                            name_zh: None,
                            category: String::new(),
                            category_zh: None,
                            thumbnail: false,
                            instances: Vec::new(),
                            insertion: editable.then_some(Insertion::Definition),
                        }));
                }
                state.catalog = Some(catalog.into());
                state.needs_refresh = false;
            }
            return;
        }
        let Some(url) = self.session_url("components") else {
            return;
        };
        let state = &mut self.components;
        if state.needs_refresh && !state.loading {
            state.needs_refresh = false;
            state.loading = true;
            state.request(ctx, url, |response| {
                Response::Catalog(response.and_then(super::delivery::decode))
            });
        }
    }

    fn component_url(&self, operation: &str, key: &ComponentKey) -> Option<String> {
        self.session_url(operation).map(|url| {
            format!(
                "{url}?source={}&id={}",
                key.source.api_name(),
                urlencoding::encode(&key.id),
            )
        })
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn native_thumbnail(&mut self, ctx: &Context, key: ComponentKey, id: &str) {
        let state = &mut self.components;
        if state.sampling
            || self.busy
            || state.thumbnails.contains_key(&key)
            || key.source == Source::Document && self.edit_instances.is_some()
        {
            return;
        }
        let (Some(projects), Some(session), Some(revision)) = (
            self.native.clone(),
            self.session.clone(),
            self.modeling.revision(),
        ) else {
            return;
        };
        let revision = revision.to_owned();
        let path = self.python_console.edit_ids.clone();
        let generation = state.generation;
        let sender = state.messages.0.clone();
        let repaint = ctx.clone();
        let id = id.to_owned();
        let card = key.clone();
        // Only one read in flight, even if the user changes tabs or undoes.
        if std::thread::Builder::new()
            .name("component thumbnail".into())
            .spawn(move || {
                let result = if card.source == Source::Builtin {
                    bundled::ENTRIES
                        .iter()
                        .find(|e| e.id == id)
                        .ok_or_else(|| "Missing component preview".to_owned())
                        .and_then(|e| png_thumbnail(e.thumb.to_vec()))
                } else {
                    projects
                        .component_thumbnail(&session, &revision, &path, &id)
                        .and_then(png_thumbnail)
                };
                let _ = sender.send((generation, Response::Thumbnail(card, result)));
                repaint.request_repaint();
            })
            .is_ok()
        {
            state.sampling = true;
            if state.order.len() >= 64
                && let Some(old) = state.order.pop_front()
            {
                state.thumbnails.remove(&old);
            }
            state.order.push_back(key.clone());
            state.thumbnails.insert(key, Thumbnail::Loading);
        }
    }

    fn component_thumbnail(&mut self, ctx: &Context, key: ComponentKey) {
        let Some(url) = self.component_url("component-thumbnail", &key) else {
            return;
        };
        let state = &mut self.components;
        if let std::collections::hash_map::Entry::Vacant(entry) =
            state.thumbnails.entry(key.clone())
        {
            entry.insert(Thumbnail::Loading);
            state.request(ctx, url, |response| {
                Response::Thumbnail(key, response.and_then(png_thumbnail))
            });
        }
    }

    pub(super) fn start_paste(&mut self, ctx: &Context) {
        let Some(url) = self.session_url("paste-preview") else {
            return;
        };
        self.set_tool(Tool::Select);
        self.paste_pending = true;
        self.components.paste = None;
        self.components.paste_request += 1;
        let request = self.components.paste_request;
        self.components.request(ctx, url, move |reply| {
            Response::Paste(request, reply.and_then(super::delivery::decode))
        });
    }

    pub(super) fn paste_reference(&self) -> Option<[f32; 3]> {
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() {
            return self.current_clip().map(|c| c.reference.map(|x| x as f32));
        }
        self.components.paste.as_ref().map(|p| p.reference)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn place_library_instance(&mut self, entry: &Component) -> Option<()> {
        let (source, offset, mesh) = match entry.insertion? {
            Insertion::Definition => {
                let (offset, mesh) = self.native.as_ref()?.library_preview(
                    self.session.as_deref()?,
                    self.modeling.revision()?,
                    &entry.id,
                )?;
                if mesh.is_empty() {
                    return None;
                }
                (entry.id.clone(), offset, mesh)
            }
            Insertion::Instance(index) => {
                let row = self.outliner_groups.get(index)?;
                let (pin, offset) = *row.component_pin.as_deref()?;
                let source = row.id.clone();
                let (_, mesh) =
                    self.viewport
                        .preview_at(std::slice::from_ref(&source), None, Some(pin))?;
                (source, offset, mesh)
            }
        };
        let preview = NativePlacement {
            source: if matches!(entry.insertion, Some(Insertion::Definition)) {
                NativeSource::Definition { id: source, starter: None }
            } else {
                NativeSource::Instance(source)
            },
            offset,
            mesh,
            revision: self.modeling.revision()?.to_owned(),
            session: self.session.clone()?,
        };
        self.set_tool(Tool::Select);
        self.components.placement = Some(Placement {
            component: ComponentKey {
                source: Source::Document,
                id: entry.id.clone(),
            },
            preview: None,
            native: Some(preview),
        });
        Some(())
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn start_model_insert(&mut self, ctx: &Context, model: crate::native::ModelPreview) {
        let (Some(session), Some(base)) = (&self.session, self.modeling.revision()) else { return };
        let crate::native::ModelPreview { live, clip, mesh, figures } = model;
        let mut textures = HashMap::new();
        let figures = figures.into_iter().map(|figure| {
            let texture = textures.entry(figure.tile.id.clone())
                .or_insert_with(|| super::materials::tile_handle(ctx, &figure.tile));
            (figure, texture.clone())
        }).collect();
        let id = live.as_ref().map(|(id, _)| id.clone()).unwrap_or_default();
        let placement = Placement {
            component: ComponentKey { source: Source::Document, id },
            preview: None,
            native: Some(NativePlacement {
                source: NativeSource::Model { live, clip, figures },
                offset: [0.;3],
                mesh,
                session: session.clone(),
                revision: base.to_owned(),
            }),
        };
        self.set_tool(Tool::Select);
        self.components.placement = Some(placement);
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn model_insert_active(&self) -> bool {
        self.components.placement.as_ref().and_then(|p| p.native.as_ref())
            .is_some_and(|p| matches!(p.source,NativeSource::Model { .. }))
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn commit_library_instance(&mut self, ctx: &Context, response: &ViewportResponse) {
        let Some(position) = insertion_point(response) else {
            return;
        };
        let Some(preview) = self.components.placement.take().and_then(|p| p.native) else {
            return;
        };
        if self.busy
            || self.session.as_ref() != Some(&preview.session)
            || !self.edit_path.is_empty()
            || self.modeling.revision() != Some(preview.revision.as_str())
        {
            return;
        }
        let origin = std::array::from_fn(|i| position[i] - preview.offset[i]);
        if let NativeSource::Model { live, clip, .. } = preview.source {
            let ids: Vec<_> = clip.source_labels().map(|(_,id)|id).collect();
            let command = json!({"op":"paste","copy":true,"ids":ids,"delta":origin});
            self.submit_paste(ctx,command,clip,None,live);
            return;
        }
        if let NativeSource::Definition { id, starter } = preview.source {
            self.native_snapshot(
                ctx,
                crate::native::Job::PlaceDefinition {
                    session: preview.session,
                    base: preview.revision,
                    id,
                    starter,
                    origin,
                },
                api::Update::Edited {
                    select_result: true,
                    line: false,
                },
            );
            return;
        }
        let mut request = formo_api::Request::new(formo_api::Action::Apply);
        request.base = Some(preview.revision);
        let NativeSource::Instance(id) = preview.source else { return };
        request.steps.push(formo_api::Step::Instance {
            target: formo_api::Target::Id { id },
            alias: None,
            name: None,
            origin,
        });
        self.submit_native(
            ctx,
            request,
            api::Update::Edited {
                select_result: true,
                line: false,
            },
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn can_replace_components(&self) -> bool {
        if self.busy || self.selected.is_empty() || !self.hidden_selection.is_empty()
            || !self.project_rows_editable()
            || matches!(self.gesture, super::Gesture::MoveLinked { .. }
                | super::Gesture::MoveBoundary { .. } | super::Gesture::MoveGuide { .. })
            || self.part_selection.as_ref().is_some_and(|p| !p.matches(&self.selected))
        {
            return false;
        }
        // Keep the owner's original rows for history. Only complete
        // component placements can be replacement targets.
        let selected = super::id_membership(self.selected.iter(), self.outliner_groups.len());
        let local: HashSet<_> = self.part_selection.iter()
            .flat_map(|pick| pick.parts())
            .filter(|part| !part.whole)
            .map(|part| &part.id)
            .collect();
        let mut found = 0;
        let mut targets = 0;
        for row in self.outliner_groups.iter().filter(|row| selected(&row.id)) {
            if row.depth != 0 || row.hidden || row.locked || row.billboard {
                return false;
            }
            found += 1;
            if row.component {
                if row.component_pin.is_none() || local.contains(&row.id) {
                    return false;
                }
                targets += 1;
            }
        }
        found == self.selected.len() && targets > 0
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn can_replace_with(&self, entry: &Component) -> bool {
        entry.insertion.is_some()
            && self.can_replace_components()
            && self.component_targets().iter().any(|id| !entry.instances.contains(id))
            && match &self.components.replacement {
                Some(draft) => draft.offers(entry) && draft.pick.same_members(self),
                None => self.components.card_pick.as_ref()
                    .is_some_and(|(id, pick)| *id == entry.id && pick.same_members(self)),
            }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn replace_with_card(&mut self, ctx: &Context, entry: &Component) {
        if !self.can_replace_with(entry) {
            return;
        }
        let source = match entry.insertion {
            Some(Insertion::Definition) => entry.id.clone(),
            Some(Insertion::Instance(i)) => {
                let Some(row) = self
                    .outliner_groups
                    .get(i)
                    .filter(|r| entry.instances.contains(&r.id))
                else {
                    return;
                };
                row.id.clone()
            }
            None => return,
        };
        let (Some(session), Some(base)) = (&self.session, self.modeling.revision()) else {
            return;
        };
        let ids = self.component_targets();
        let selection = if ids.len() != self.selected.len() || self.geometry_with_project_rows() {
            let (whole, parts) = self.part_selection.as_ref().map_or_else(
                || (self.selected.clone(), Default::default()),
                |p| p.split_owners(),
            );
            let rows = self.selected_project_rows();
            Some(Box::new(api::HistorySelection {
                geometry: formo_core::model::CopiedSelection { whole, parts },
                guides: rows.guides,
                dimensions: rows.dimensions,
                labels: rows.labels,
            }))
        } else {
            None
        };
        let job = crate::native::Job::ReplaceComponents {
            session: session.clone(),
            base: base.to_owned(),
            ids,
            selection,
            source,
            chinese: self.chinese,
        };
        self.cancel_component_replacement();
        self.native_snapshot(
            ctx,
            job,
            api::Update::Edited {
                select_result: true,
                line: false,
            },
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn start_library_copy(&mut self, entry: &Component) {
        if !self.busy
            && entry.insertion.is_some()
            && self.edit_path.is_empty()
            && self.place_library_instance(entry).is_none()
        {
            self.error = Some(
                self.t("No visible edges to preview.", "没有可用于预览的可见边。")
                    .into(),
            );
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn library_card_actions(&mut self, response: &egui::Response, entry: &Component) {
        if !self.busy && (response.clicked() || response.secondary_clicked()) {
            self.cancel_component_placement();
            self.components.selected = Some(entry.id.clone());
            if response.clicked() && self.components.replacement.is_none() {
                self.start_library_copy(entry);
            }
        }
        if self.components.replacement.is_some() {
            return;
        }
        if response.secondary_clicked() {
            self.components.card_pick = self.can_replace_components()
                .then(|| (entry.id.clone(), RowTargets::capture(self)));
        }
        let menu = chrome::context_menu(response).show(|ui| {
            let count = entry.instances.len();
            let label = if self.chinese {
                format!("选择实例（{count}）")
            } else {
                format!("Select Instances ({count})")
            };
            let select = chrome::menu_row(
                ui,
                &label,
                "",
                false,
                !self.busy && self.edit_instances.is_none() && !entry.instances.is_empty(),
            );
            let place = chrome::menu_row(
                ui,
                self.t("Place a Copy", "放置副本"),
                "",
                false,
                !self.busy && entry.insertion.is_some() && self.edit_path.is_empty(),
            );
            let replace = chrome::menu_row(
                ui,
                self.t("Replace Selected", "替换所选组件"),
                "",
                false,
                self.can_replace_with(entry),
            );
            #[cfg(any(test, feature = "qa-benchmark"))]
            ui.ctx().data_mut(|d| {
                d.insert_temp(
                    egui::Id::new("qa-library-context-replace"),
                    replace.rect.center(),
                );
                d.insert_temp(
                    egui::Id::new("qa-library-context-select"),
                    select.rect.center(),
                );
                d.insert_temp(
                    egui::Id::new("qa-library-context-place"),
                    place.rect.center(),
                );
            });
            if select.clicked() {
                ui.close();
                self.cancel_component_placement();
                self.select_instances(ui.ctx(), Some(&entry.id));
            } else if replace.clicked() {
                ui.close();
                self.replace_with_card(ui.ctx(), entry);
            } else if place.clicked() {
                ui.close();
                self.start_library_copy(entry);
            }
        });
        if menu.is_none() && self.components.card_pick.as_ref().is_some_and(|(id, _)| *id == entry.id) {
            self.components.card_pick = None;
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn library_buttons(&mut self, ui: &mut Ui, entry: &Component) {
        let placing = self.component_placement_active();
        let can_place = entry.insertion.is_some() && self.edit_path.is_empty();
        let label = if placing {
            self.t("Cancel Placement", "取消放置")
        } else {
            self.t("Insert into Model", "插入到模型")
        };
        let insert = ui.add_enabled(!self.busy && (placing || can_place), chrome::dialog_primary(label))
            .on_disabled_hover_text(self.t(
                "Return to the model and choose a visible, unlocked component.",
                "请先退出编辑，并选择可见且未锁定的组件。",
            ));
        let select = ui.add_enabled(
            !self.busy && self.edit_instances.is_none() && !entry.instances.is_empty(),
            chrome::dialog_secondary(self.t("Select Instances", "选择实例")),
        );
        #[cfg(any(test, feature = "qa-benchmark"))]
        ui.ctx().data_mut(|d| {
            d.insert_temp(egui::Id::new("qa-library-select"), select.rect.center());
            d.insert_temp(egui::Id::new("qa-library-insert"), insert.rect.center());
        });
        if select.clicked() {
            self.cancel_component_placement();
            self.select_instances(ui.ctx(), Some(&entry.id));
        } else if insert.clicked() && !self.cancel_component_placement() {
            self.start_library_copy(entry);
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn start_starter(&mut self, ctx: &Context, data: &'static bundled::Entry) {
        let (Some(host), Some(session), Some(base), Some(bytes)) = (
            self.native.clone(), self.session.clone(), self.modeling.revision().map(str::to_owned), data.archive()
        ) else { return };
        if self.busy || !self.edit_path.is_empty() || self.edit_instances.is_some() { return; }
        if let Some(owner) = host.starter_owner(&session, data.id) {
            if let Some(mesh) = host.starter_instance_preview(&session, &base, data.id, &owner) {
                self.set_tool(Tool::Select);
                self.components.placement = Some(Placement {
                    component: ComponentKey { source: Source::Builtin, id: data.id.into() },
                    preview: None,
                    native: Some(NativePlacement {
                        source: NativeSource::Definition { id: owner, starter: Some(data.id) },
                        session, revision: base, mesh, offset: [0.; 3],
                    }),
                });
            } else {
                self.error = Some(self.t("Check the original component and its layer.",
                    "请检查原组件和所在图层的可见及锁定状态。").into());
            }
            return;
        }
        let chinese = self.chinese;
        let name = data.name[usize::from(chinese)].to_owned();
        self.set_tool(Tool::Select);
        let state = &mut self.components;
        state.starter_request = state.starter_request.wrapping_add(1);
        let request = state.starter_request;
        let generation = state.generation;
        let send = state.messages.0.clone();
        let ctx = ctx.clone();
        state.placement = Some(Placement {
            component: ComponentKey { source: Source::Builtin, id: data.id.into() },
            preview: None,
            native: None,
        });
        std::thread::spawn(move || {
            let result = host.starter_preview(&session, &base, data.id, bytes, name, chinese)
                .map(|model| NativePlacement {
                    source: NativeSource::Model { live: None, clip: model.clip, figures: vec![] },
                    session, revision: base, mesh: model.mesh, offset: [0.;3],
                });
            let _ = send.send((generation, Response::Starter(request, result)));
            ctx.request_repaint();
        });
    }

    fn start_component_placement(&mut self, ctx: &Context, component: ComponentKey) {
        let Some(url) = self.component_url("component-preview", &component) else {
            return;
        };
        self.set_tool(Tool::Select);
        self.components.placement = Some(Placement {
            component: component.clone(),
            preview: None,
            #[cfg(not(target_arch = "wasm32"))]
            native: None,
        });
        self.components.request(ctx, url, |response| {
            Response::Preview(component, response.and_then(super::delivery::decode))
        });
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn starter_hint(&self) -> Option<&'static str> {
        let placement = self.components.placement.as_ref()?;
        if !self.is_native() || placement.component.source != Source::Builtin {
            return None;
        }
        Some(if placement.native.is_some() {
            self.t("Click to place the base center. Esc cancels.", "单击放置组件底面中心。按 Esc 取消。")
        } else {
            self.t("Preparing component preview… Esc cancels.", "正在准备组件预览… 按 Esc 取消。")
        })
    }

    pub(super) fn component_placement_active(&self) -> bool {
        self.components.placement.is_some()
    }

    pub(super) fn cancel_component_placement(&mut self) -> bool {
        self.components.placement.take().is_some()
    }

    pub(super) fn accept_component_placement(
        &mut self,
        ctx: &Context,
        response: &ViewportResponse,
    ) -> bool {
        let Some(placement) = &self.components.placement else {
            return false;
        };
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() {
            if response.clicked && placement.native.is_some() {
                self.commit_library_instance(ctx, response);
            }
            return true;
        }
        if response.clicked
            && let Some(point) = response.point
        {
            let key = placement.component.clone();
            self.components.placement = None;
            self.edit(
                ctx,
                json!({"op":"component_place", "source":key.source.api_name(),
                       "id":key.id, "point":point.position}),
            );
        }
        true
    }

    pub(super) fn paint_component_preview(&self, ui: &Ui, response: &ViewportResponse) {
        if self.paste_pending {
            #[cfg(not(target_arch = "wasm32"))]
            if self.is_native() {
                if let Some(clip) = self.current_clip()
                    && let Some(target) = clip.target(response)
                {
                    self.viewport.draw_placement(
                        ui.painter(),
                        clip.mesh.iter().copied(),
                        target.map(|v| v as f32),
                    );
                }
                return;
            }
            if let (Some(preview), Some(point)) = (&self.components.paste, response.point) {
                self.viewport
                    .draw_component_preview(ui.painter(), &preview.mesh, point.position);
            }
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(preview) = self
            .components
            .placement
            .as_ref()
            .and_then(|p| p.native.as_ref())
            && let Some(point) = insertion_point(response)
        {
            if let NativeSource::Model { figures, .. } = &preview.source {
                for (figure, texture) in figures {
                    let base = glam::DVec3::from(figure.base) + glam::DVec3::from(point);
                    self.viewport.draw_figure_frame(ui.painter(), base.as_vec3(), figure.size,
                        figure.tile.foot_fraction(), Some(texture.id()));
                }
            }
            self.viewport.draw_placement(
                ui.painter(),
                preview.mesh.iter().copied(),
                point.map(|v| v as f32),
            );
            return;
        }
        if let Some(point) = response.point
            && let Some(scene) = self
                .components
                .placement
                .as_ref()
                .and_then(|p| p.preview.as_ref())
        {
            self.viewport
                .draw_component_preview(ui.painter(), scene, point.position);
        }
    }

    pub(super) fn component_library(&mut self, ui: &mut Ui) {
        self.refresh_component_library(ui.ctx());
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            let back = self.t("Back to Structure", "返回结构");
            if self.icon_button(ui, "chevron_left", back, true).clicked() {
                self.cancel_component_placement();
                self.run(ui.ctx(), Action::ShowPanel(Panel::Structure));
            }
            let title = if self.components.replacement.is_some() {
                self.t("Replace Component", "替换组件")
            } else {
                self.t("Components", "组件")
            };
            ui.label(RichText::new(title).font(FontId::new(22.0, chrome::heading_family())));
        });
        ui.add_space(7.0);
        let placeholder = self.t("Search components…", "搜索组件…");
        egui::Frame::new()
            .fill(SEARCH_BACKGROUND)
            .stroke(Stroke::new(1.0_f32, chrome::colors(ui).line))
            .corner_radius(4)
            .inner_margin(egui::Margin::symmetric(8, 3))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if let Some(icon) = self.icons.image("search", 15.0) {
                        ui.add(icon);
                    }
                    let _search = ui.add(
                        egui::TextEdit::singleline(&mut self.components.search)
                            .desired_width(ui.available_width())
                            .hint_text(placeholder)
                            .frame(false),
                    );
                    #[cfg(any(test, feature = "qa-benchmark"))]
                    ui.ctx().data_mut(|d| {
                        d.insert_temp(egui::Id::new("qa-library-search"), _search.rect.center())
                    });
                });
            });
        ui.add_space(12.0);
        let source_label = [
            self.t("In This File", "本文件"),
            if self.is_native() {
                self.t("Built-in", "内置组件")
            } else {
                self.t("Built-in", "内置")
            },
        ];
        let mut between = self.components.source;
        if self.components.replacement.is_none() {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let width = ui.available_width() / 2.0;
                for (choice, label) in [Source::Document, Source::Builtin]
                    .into_iter()
                    .zip(source_label)
                {
                    let tab = component_tab(ui, label, between == choice, width);
                    #[cfg(any(test, feature = "qa-benchmark"))]
                    ui.ctx().data_mut(|d| {
                        d.insert_temp(
                            egui::Id::new(format!("qa-library-tab-{}", choice.api_name())),
                            tab.rect.center(),
                        )
                    });
                    if tab.clicked() {
                        between = choice;
                    }
                }
            });
        }
        if self.components.source != between {
            self.components.source = between;
            self.components.category.clear();
            self.components.selected = None;
            self.cancel_component_placement();
        }

        let catalog = self.components.catalog.clone();
        let entries = catalog
            .as_ref()
            .map_or(&[][..], |catalog| catalog.from_source(between));
        let categories: BTreeMap<_, _> = entries
            .iter()
            .filter(|component| !component.category.is_empty())
            .map(|component| {
                (
                    component.category.clone(),
                    component.category(self.chinese).to_owned(),
                )
            })
            .collect();
        if !categories.is_empty() {
            ui.add_space(16.0);
            let all = self.t("All", "全部");
            let category = self.t("Category", "类别");
            ui.horizontal(|ui| {
                ui.label(RichText::new(category).strong());
                ui.add_space(14.0);
                chrome::combo_box("component-category")
                    .selected_text(
                        categories
                            .get(&self.components.category)
                            .map_or(all, String::as_str),
                    )
                    .width(116.0)
                    .show_ui(ui, |ui| {
                        chrome::combo_option(ui, &mut self.components.category, String::new(), all);
                        for (key, label) in &categories {
                            chrome::combo_option(
                                ui,
                                &mut self.components.category,
                                key.clone(),
                                label,
                            );
                        }
                    });
            });
            ui.add_space(5.0);
        }
        ui.separator();
        ui.add_space(7.0);
        let query = self.components.search.trim().to_lowercase();
        let filtered = entries
            .iter()
            .filter(|entry| {
                (self.components.category.is_empty() || entry.category == self.components.category)
                    && entry.matches(&query)
                    && self.components.replacement.as_ref().is_none_or(|draft| {
                        if self.is_native() {
                            draft.offers(entry)
                        } else {
                            draft.ids.iter().any(|id| !entry.instances.contains(id))
                        }
                    })
            })
            .collect::<Vec<_>>();
        if !filtered
            .iter()
            .any(|entry| self.components.selected.as_ref() == Some(&entry.id))
        {
            // An empty catalog is redrawn every frame. It does not own a
            // model being placed from another project or an imported file.
            if self.components.placement.as_ref().is_some_and(|p| {
                p.component.source == between
                    && self.components.selected.as_ref() == Some(&p.component.id)
            }) {
                self.cancel_component_placement();
            }
            self.components.selected = filtered.first().map(|entry| entry.id.clone());
        }

        let footer = if self.is_native() { 138.0 } else { 119.0 };
        let body_height = (ui.available_height() - footer).max(75.0);
        egui::ScrollArea::vertical()
            .id_salt((
                "component-cards",
                between.api_name(),
                &query,
                &self.components.category,
            ))
            .auto_shrink([false, false])
            .max_height(body_height)
            .show(ui, |ui| {
                ui.set_min_height(body_height);
                if filtered.is_empty() {
                    if self.components.loading {
                        ui.spinner();
                    } else if let Some(error) = &self.components.error {
                        ui.colored_label(Color32::DARK_RED, error);
                        if ui.button(self.t("Retry", "重试")).clicked() {
                            self.components.needs_refresh = true;
                            ui.ctx().request_repaint();
                        }
                    } else if self.session.is_some() {
                        let message = if between == Source::Document
                            && query.is_empty()
                            && categories.is_empty()
                        {
                            if self.is_native() && self.components.replacement.is_some() {
                                self.t("No other component to replace with.", "本文件中没有其他可供替换的组件。")
                            } else {
                                self.t("No components in this file.", "此文件还没有组件。")
                            }
                        } else {
                            self.t("No components match.", "没有匹配的组件。")
                        };
                        ui.label(RichText::new(message).color(chrome::colors(ui).muted));
                    }
                    return;
                }
                let gap = 11.0;
                let width = (ui.available_width() - gap) / 2.0;
                for row in filtered.chunks(2) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for entry in row {
                            self.component_card(ui, between, entry, width);
                        }
                    });
                    ui.add_space(8.0);
                }
            });
        ui.separator();
        let selected = filtered
            .iter()
            .copied()
            .find(|entry| Some(&entry.id) == self.components.selected.as_ref());
        self.component_footer(ui, between, selected);
    }

    fn component_card(&mut self, ui: &mut Ui, source: Source, entry: &Component, width: f32) {
        let key = ComponentKey {
            source,
            id: entry.id.clone(),
        };
        let name = entry.name(self.chinese);
        let height = (width * 0.74).clamp(74.0, 136.0);
        let active = self.components.selected.as_ref() == Some(&entry.id);
        let response = ui
            .push_id(&entry.id, |ui| {
                ui.add(
                    egui::Button::new("")
                        .frame(false)
                        .min_size(Vec2::new(width, height + 33.0)),
                )
            })
            .inner;
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, active, name)
        });
        #[cfg(any(test, feature = "qa-benchmark"))]
        ui.ctx().data_mut(|d| {
            if source == Source::Document && entry.instances.is_empty() {
                d.insert_temp(
                    egui::Id::new(format!("qa-kept-{}", entry.name)),
                    response.rect.center(),
                );
            }
            d.insert_temp(
                egui::Id::new(format!("qa-library-card-{}", entry.id)),
                response.rect.center(),
            )
        });
        if ui.is_rect_visible(response.rect) {
            let image = response.rect.with_max_y(response.rect.top() + height);
            let caption = response.rect.with_min_y(image.bottom());
            ui.painter().rect(
                image,
                4,
                SEARCH_BACKGROUND,
                Stroke::new(1.0_f32, chrome::colors(ui).line),
                egui::StrokeKind::Inside,
            );
            if let Some(Thumbnail::Image(texture)) = self.components.thumbnails.get(&key) {
                let area = image.shrink(5.0);
                let picture = texture.size_vec2();
                let scale = (area.width() / picture.x).min(area.height() / picture.y);
                ui.painter().image(
                    texture.id(),
                    Rect::from_center_size(area.center(), picture * scale),
                    Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            } else {
                #[cfg(not(target_arch = "wasm32"))]
                if let Some(id) = entry.preview_id.as_deref() {
                    self.native_thumbnail(ui.ctx(), key.clone(), id);
                }
                if entry.thumbnail {
                    self.component_thumbnail(ui.ctx(), key.clone());
                }
                if let Some(icon) = self.icons.image("tree_cube", 32.0) {
                    icon.tint(chrome::colors(ui).muted).paint_at(
                        ui,
                        Rect::from_center_size(image.center(), Vec2::splat(32.0)),
                    );
                }
            }
            if self.is_native() && source == Source::Document {
                ui.painter().text(
                    image.right_top() + egui::vec2(-6., 5.),
                    Align2::RIGHT_TOP,
                    format!("× {}", entry.instances.len()),
                    FontId::proportional(13.0),
                    chrome::colors(ui).muted,
                );
            }
            if active {
                chrome::accent(ui.painter(), caption);
            } else if response.hovered() || response.has_focus() {
                ui.painter().rect_filled(caption, 0, chrome::colors(ui).line);
            }
            ui.painter()
                .with_clip_rect(caption.shrink2(Vec2::new(6.0, 0.0)))
                .text(
                    caption.center(),
                    Align2::CENTER_CENTER,
                    name,
                    FontId::proportional(15.0),
                    chrome::colors(ui).ink,
                );
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() && source == Source::Document {
            self.library_card_actions(&response, entry);
            response.on_hover_text(name);
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.is_native() && source == Source::Builtin {
            let already_placing = self.components.placement.as_ref()
                .is_some_and(|p| p.component == key);
            if !self.busy && (response.secondary_clicked() || (response.clicked() && !already_placing)) {
                self.cancel_component_placement();
                self.components.selected = Some(entry.id.clone());
                if response.clicked()
                    && let Some(data) = bundled::ENTRIES.iter().find(|e| e.id == entry.id)
                {
                    self.start_starter(ui.ctx(), data);
                }
            }
            response.on_hover_text(name);
            return;
        }
        if response.clicked() && !active {
            self.cancel_component_placement();
            self.components.selected = Some(entry.id.clone());
        }
        response.on_hover_text(name);
    }

    fn component_footer(&mut self, ui: &mut Ui, source: Source, selected: Option<&Component>) {
        ui.add_space(12.0);
        if self.components.replacement.is_some() {
            let keep_label = self.t(
                "Keep previous definitions in file",
                "在文件中保留原组件定义",
            );
            let apply_label = self.t("Replace Selected", "替换所选组件");
            #[cfg(not(target_arch = "wasm32"))]
            if self.is_native() {
                let stale = !self.busy && (!self.can_replace_components()
                    || self.components.replacement.as_ref().is_some_and(|draft| {
                        !draft.pick.same_members(self)
                    }));
                let message = if stale {
                    self.t(
                        "Selection changed. Restore the original selection or cancel.",
                        "选区已改变。请恢复原选区，或取消替换。",
                    )
                } else {
                    self.t("Keep previous definitions in this file.", "原组件定义会保留在本文件中。")
                };
                ui.label(message);
                ui.horizontal(|ui| {
                    let apply = ui.add_enabled(
                        selected.is_some_and(|e| self.can_replace_with(e)),
                        chrome::dialog_primary(apply_label),
                    );
                    #[cfg(any(test, feature = "qa-benchmark"))]
                    ui.ctx().data_mut(|d| {
                        d.insert_temp(egui::Id::new("qa-library-stale"), stale);
                        d.insert_temp(egui::Id::new("qa-library-apply"), apply.rect.center())
                    });
                    if apply.clicked()
                        && let Some(entry) = selected
                    {
                        self.replace_with_card(ui.ctx(), entry);
                    }
                    if ui
                        .add(chrome::dialog_secondary(self.t("Cancel", "取消")))
                        .clicked()
                    {
                        self.cancel_component_replacement();
                    }
                });
                return;
            }
            let draft = self.components.replacement.as_mut().unwrap();
            ui.checkbox(&mut draft.keep, keep_label);
            if ui
                .add_enabled(
                    !self.busy && selected.is_some(),
                    chrome::dialog_primary(apply_label),
                )
                .clicked()
                && let Some(entry) = selected
            {
                let draft = self.components.replacement.take().unwrap();
                self.edit(ui.ctx(), json!({"op":"component_replace", "ids":draft.ids, "definition":entry.id, "keep":draft.keep}));
                self.run(ui.ctx(), Action::ShowPanel(Panel::Structure));
            }
            return;
        }
        if let Some(entry) = selected {
            #[cfg(not(target_arch = "wasm32"))]
            if self.is_native() && source == Source::Builtin {
                if let Some(data) = bundled::ENTRIES.iter().find(|e| e.id == entry.id) {
                    ui.label(RichText::new(entry.name(self.chinese)).strong().size(16.0));
                    #[cfg(any(test, feature = "qa-benchmark"))]
                    ui.ctx().data_mut(|d| {
                        d.insert_temp(egui::Id::new("qa-library-detail"), entry.id.clone())
                    });
                    ui.label(RichText::new(data.credit).color(chrome::colors(ui).muted).size(12.0));
                    ui.add_space(6.);
                    if data.archive().is_some() {
                        let placing = self.component_placement_active();
                        let label = if placing {
                            self.t("Cancel Placement", "取消放置")
                        } else {
                            self.t("Insert into Model", "插入到模型")
                        };
                        let insert = ui.add_enabled(!self.busy && self.edit_path.is_empty()
                            && self.edit_instances.is_none(), chrome::dialog_primary(label));
                        #[cfg(any(test, feature = "qa-benchmark"))]
                        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("qa-starter-insert"), insert.rect.center()));
                        if insert.clicked() && !self.cancel_component_placement() {
                            self.start_starter(ui.ctx(), data);
                        }
                    }
                    ui.label(data.limit.message(self.chinese));
                }
                return;
            }
            let placing = self.component_placement_active();
            let kind = if self.is_native() {
                self.t("In This File", "本文件")
            } else if source == Source::Builtin {
                self.t("Built-in component", "内置组件")
            } else {
                self.t("Document component", "本文件组件")
            };
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                ui.label(RichText::new(kind).color(chrome::colors(ui).muted));
                let name = RichText::new(entry.name(self.chinese)).strong().size(16.0);
                ui.add(egui::Label::new(name).truncate());
            });
            ui.add_space(14.0);
            ui.separator();
            ui.add_space(8.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                #[cfg(not(target_arch = "wasm32"))]
                if self.is_native() {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    self.library_buttons(ui, entry);
                    return;
                }
                let label = if placing {
                    self.t("Cancel Placement", "取消放置")
                } else {
                    self.t("Insert into Model", "插入到模型")
                };
                let button = egui::Button::new(RichText::new(label).color(Color32::WHITE))
                    .fill(INK)
                    .min_size(Vec2::new(140.0, 40.0));
                if ui.add_enabled(!self.busy, button).clicked() {
                    if placing {
                        self.cancel_component_placement();
                    } else {
                        self.start_component_placement(
                            ui.ctx(),
                            ComponentKey {
                                source,
                                id: entry.id.clone(),
                            },
                        );
                    }
                }
            });
        }
    }
}

fn part_size(size: [f64; 3], chinese: bool) -> String {
    let mut fields = size.map(|value| {
        let mm = value * 1000.0;
        let text = format!("{mm:.1}");
        text.strip_suffix(".0").unwrap_or(&text).to_owned()
    });
    if size[2] < 0.0005 {
        fields[2] = if chinese { "表面" } else { "surface" }.into();
    }
    fields.join(" × ")
}

const SEARCH_BACKGROUND: Color32 = Color32::from_rgb(250, 249, 247);

fn component_tab(ui: &mut Ui, label: &str, selected: bool, width: f32) -> egui::Response {
    let tab = ui.add(
        egui::Button::new("")
            .frame(false)
            .min_size(Vec2::new(width, 34.0)),
    );
    tab.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, selected, label)
    });
    ui.painter().rect(
        tab.rect,
        3,
        chrome::colors(ui).paper,
        Stroke::new(1.0_f32, chrome::colors(ui).line),
        egui::StrokeKind::Inside,
    );
    ui.painter().add(chrome::horizontal_control_background(&tab, tab.rect, selected));
    ui.painter().text(
        tab.rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(15.0),
        chrome::colors(ui).ink,
    );
    tab
}

pub(super) fn png_thumbnail(bytes: Vec<u8>) -> Result<egui::ColorImage, String> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|error| error.to_string())?;
    let size = reader
        .output_buffer_size()
        .filter(|size| *size <= 4 * 1024 * 1024)
        .ok_or("Component thumbnail is too large.")?;
    let mut pixels = vec![0; size];
    let frame = reader
        .next_frame(&mut pixels)
        .map_err(|error| error.to_string())?;
    let size = [frame.width as usize, frame.height as usize];
    let pixels = &pixels[..frame.buffer_size()];
    let image = match frame.color_type {
        png::ColorType::Rgb => egui::ColorImage::from_rgb(size, pixels),
        png::ColorType::Rgba => egui::ColorImage::from_rgba_unmultiplied(size, pixels),
        png::ColorType::Grayscale => egui::ColorImage::from_gray(size, pixels),
        png::ColorType::GrayscaleAlpha => {
            let rgba: Vec<_> = pixels
                .chunks_exact(2)
                .flat_map(|p| [p[0], p[0], p[0], p[1]])
                .collect();
            egui::ColorImage::from_rgba_unmultiplied(size, &rgba)
        }
        png::ColorType::Indexed => return Err("Could not expand the component thumbnail.".into()),
    };
    Ok(image)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn parts_panel_bilingual_spreadsheet_units_and_surface() {
        use formo_core::model::display::{CutLine, PartList};
        let report = PartsReport::native(PartList {
            name: "Cabinet".into(),
            rows: vec![],
            cut: vec![
                CutLine { names: vec!["Beam 2".into(),"Beam 10".into()], material: "Oak".into(), size: [2.4,0.06,0.045] },
                CutLine { names: vec!["=A1\tName".into()], material: "Blue\nPaint".into(), size: [1.,0.5,0.] },
            ],
        }, &Default::default());
        assert!(report.text_en.starts_with("Qty\tParts\tMaterial\tLength\tWidth\tThickness\n2\tBeam 2, Beam 10\tOak\t"));
        assert!(report.text_en.contains("0.045"));
        assert!(report.text_zh.starts_with("数量\t零件\t材质"));
        assert!(report.text_en.ends_with("\tsurface\n"));
        assert!(report.text_zh.ends_with("\t表面\n"));
        assert!(report.text_zh.contains("\t'=A1 Name\tBlue Paint\t"));
        assert!(report.text_en.lines().all(|line| line.split('\t').count()==6));
    }

    #[test]
    fn decodes_the_builtin_bench_thumbnail() {
        let bytes = include_bytes!("../../../resources/components/thumbs/banco.png");
        let image = png_thumbnail(bytes.to_vec()).unwrap();
        assert!(image.size[0] > 32 && image.size[1] > 32);
        assert!(image.pixels.iter().any(|pixel| *pixel != image.pixels[0]));
    }
}
