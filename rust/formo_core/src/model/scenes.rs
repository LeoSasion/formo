// SPDX-License-Identifier: GPL-3.0-or-later
//! Named views use stable scene and cut identities. Navigation itself does
//! not enter history. Visibility and cut changes form a single patch.
pub(super) mod qt;
use super::{
    batch::name,
    cuts::{Section, Shape},
    fail, hierarchy, Creation, Result,
};
use formo_api::{Failure, Layer, ModelingAids, SceneCamera, SceneEdit};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, sync::Arc};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Book {
    // The display patch owns these settings. FM writes them once at scene.units,
    // independently of whether there are any named views.
    #[serde(skip)]
    pub document_units: Option<formo_api::DocumentUnits>,
    // Store imported and edited styles in the same undoable display snapshot.
    #[serde(skip)]
    pub(super) dimension_style: Option<Arc<super::fm_input::DimensionStyle>>,
    #[serde(skip)]
    pub(super) edited_dimension_style: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    qt_base: Option<Arc<qt::Base>>,
    #[serde(default, skip_serializing_if = "formo_api::SceneAnimation::is_default")]
    pub animation: formo_api::SceneAnimation,
    #[serde(default, skip_serializing_if = "super::watermarks::Deck::empty")]
    pub watermarks: super::watermarks::Deck,
    #[serde(default, skip_serializing_if = "formo_api::ModelingAids::is_default")]
    pub aids: formo_api::ModelingAids,
    pub views: Vec<Arc<View>>,
    pub folders: Vec<Folder>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Folder {
    pub name: String,
    pub parent: Option<String>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct View {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    qt_display: Option<Arc<qt::Display>>,
    #[serde(default, skip_serializing_if = "formo_api::WatermarkStack::is_default")]
    pub watermarks: Arc<formo_api::WatermarkStack>,
    #[serde(default, skip_serializing_if = "formo_api::ModelingAids::is_default")]
    pub aids: formo_api::ModelingAids,
    pub id: String,
    pub name: String,
    pub folder: Option<String>,
    pub camera: SceneCamera,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<formo_api::SceneStyle>,
    hidden_layers: Arc<[String]>,
    // FM 13 has no mask. An explicitly empty mask restores all objects.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    hidden_objects: Option<Arc<[String]>>,
    cuts: Vec<Cut>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Cut {
    id: u64,
    active: bool,
    frame: bool,
}

impl View {
    pub(super) fn hidden_layers(&self) -> &[String] {
        &self.hidden_layers
    }

    pub(super) fn layer_visible(&self, layer: &Layer) -> bool {
        self.hidden_layers.binary_search(&layer.name).is_err()
    }

    pub(super) fn hidden(&self, o: &formo_api::Object) -> bool {
        self.hidden_objects
            .as_ref()
            .map_or(o.hidden, |ids| ids.binary_search(&o.id).is_ok())
    }

    fn recalls_sections(&self) -> bool {
        self.qt_display
            .as_ref()
            .is_none_or(|q| q.recalls_sections())
    }

    pub(super) fn recalled_aids(&self, current: ModelingAids) -> ModelingAids {
        if self.recalls_sections() {
            return self.aids;
        }
        // Older Qt scenes omitted the section switches but still saved fill in style.
        ModelingAids {
            show_section_planes: current.show_section_planes,
            show_section_cuts: current.show_section_cuts,
            ..self.aids
        }
    }

    pub(super) fn sections(&self, cuts: &[Section]) -> Result<Vec<Section>> {
        if !self.recalls_sections() {
            return Ok(cuts.to_vec());
        }
        let mut rows = cuts.to_vec();
        if let Some(display) = &self.qt_display {
            // Qt recalls the two active UIDs but keeps each live frame.
            let active = display.resolve_cuts(cuts)?;
            for s in &mut rows {
                s.active = active.contains(&Some(s.id));
            }
        } else {
            for s in &mut rows {
                let saved = self.cuts.iter().find(|c| c.id == s.id);
                s.active = saved.is_some_and(|c| c.active);
                if let Some(c) = saved {
                    s.frame = c.frame;
                }
            }
        }
        if rows != cuts {
            super::cuts::validate(&rows)?;
        }
        Ok(rows)
    }
}

// Scene edits are isolated. The same occurrences exist in both directions
// of a history step, even if their parents changed since the view was saved.
#[derive(Clone, Debug, Default)]
pub(super) struct Visibility {
    pub roots: Vec<String>,
    pub definitions: std::collections::BTreeSet<String>,
    pub changed: HashSet<String>,
}
impl Visibility {
    pub(super) fn plan(
        roots: &[Creation],
        hidden: impl Fn(&formo_api::Object) -> bool,
        layers: &[Layer],
        hidden_layers: &[String],
    ) -> Result<Self> {
        let blocked: HashSet<_> = layers
            .iter()
            .filter(|l| l.locked || (!l.visible && hidden_layers.binary_search(&l.name).is_ok()))
            .map(|l| l.name.as_str())
            .collect();
        let mut delta = Self::default();
        for root in roots {
            let before = delta.changed.len();
            delta.scan(root, &hidden, &blocked, false)?;
            if before != delta.changed.len() {
                delta.roots.push(root.object.id.clone());
            }
        }
        if delta.roots.len() > formo_api::MAX_EVENT_REFERENCES
            || delta.definitions.len() > formo_api::MAX_EVENT_DEFINITIONS
        {
            return fail("limit", "Too many visibility changes in one operation.");
        }
        Ok(delta)
    }

    fn scan(
        &mut self,
        row: &Creation,
        hidden: &impl Fn(&formo_api::Object) -> bool,
        blocked: &HashSet<&str>,
        protected: bool,
    ) -> Result<()> {
        let o = &row.object;
        let hide = hidden(o);
        let protected = protected
            || o.locked
            || !o.editable
            || blocked.contains(o.layer.as_deref().unwrap_or(formo_api::DEFAULT_LAYER));
        if hide != o.hidden {
            // Clearing the explicit flag follows ObjectEdit::SetHidden.
            // The layer and every enclosing visibility gate still apply.
            if hide && protected {
                return fail("locked", "Cannot hide a protected object in this scene.");
            }
            self.changed.insert(o.id.clone());
            if let Some(id) = &o.prototype_id {
                self.definitions.insert(id.clone());
            }
        }
        for child in row.children() {
            self.scan(child, hidden, blocked, protected)?;
        }
        Ok(())
    }

    pub fn toggle(&self, rows: &mut [Creation]) {
        if self.roots.is_empty() {
            return;
        }
        hierarchy::visit_mut(rows, true, &mut |row, _| {
            if self.changed.contains(&row.object.id) {
                row.object.hidden = !row.object.hidden;
            }
            Ok(())
        })
        .expect("visibility toggle is infallible");
    }
}

pub(super) struct Plan {
    pub pane_style: Option<Box<formo_api::PaneStyleChange>>,
    pub objects: Visibility,
    pub book: Option<Book>,
    pub cuts: Option<Vec<Section>>,
    pub visibility: Vec<(String, bool)>,
    pub focus: Option<String>,
}

fn missing() -> Failure {
    Failure::new("scene", "Choose a current scene or folder.")
}

fn valid_camera(c: &SceneCamera) -> bool {
    c.distance.is_finite()
        && c.distance > 0.
        && c.target.iter().all(|x| x.is_finite())
        && c.yaw.is_finite()
        && c.pitch.is_finite()
        && c.fov_deg > 0.
        && c.fov_deg < 180.
        && (-360.0..=360.0).contains(&c.roll_deg)
        && [c.shift_x, c.shift_y, c.pan_shift_x, c.pan_shift_y]
            .iter()
            .all(|x| x.abs() <= 1.)
        && c.frame_aspect.is_none_or(|v| (0.001..=1000.).contains(&v))
        && c.clip_near.is_none_or(|v| (0.001..=1e6).contains(&v))
        && c.clip_far.is_none_or(|v| (0.01..=1e6).contains(&v))
        && c.clip_near.zip(c.clip_far).is_none_or(|(a, b)| a < b)
        && c.sensor
            .is_none_or(|s| s.iter().all(|v| (1.0..=100.).contains(v)))
        && c.composition_turn <= 7
        && c.composition_guide.as_deref().is_none_or(|s| {
            matches!(
                s,
                "thirds"
                    | "golden"
                    | "grid"
                    | "diagonals"
                    | "golden_triangle"
                    | "spiral"
                    | "centre"
            )
        })
}

impl Book {
    // A component extracted from part of a mesh must follow its source in
    // every saved view. A single component cannot represent mixed masks.
    // The document prunes retired sources only after staging the new tree.
    pub(super) fn component_visibility(
        &self,
        sources: &[&str],
        component: &str,
        control: &super::RequestControl,
    ) -> Result<Option<Self>> {
        let (first, rest) = sources.split_first().ok_or_else(missing)?;
        let mut next = None;
        for (i, view) in self.views.iter().enumerate() {
            control.check()?;
            let Some(ids) = &view.hidden_objects else { continue };
            let hidden = |id: &str| ids.binary_search_by(|s| s.as_str().cmp(id)).is_ok();
            let masked = hidden(first);
            if rest.iter().any(|id| hidden(id) != masked) {
                return fail("protected", "A saved scene shows only part of this component.");
            }
            if masked {
                let Err(at) = ids.binary_search_by(|s| s.as_str().cmp(component)) else {
                    return Err(missing());
                };
                let book = next.get_or_insert_with(|| self.clone());
                let mut mask = Vec::with_capacity(ids.len() + 1);
                mask.extend_from_slice(&ids[..at]);
                mask.push(component.to_owned());
                mask.extend_from_slice(&ids[at..]);
                Arc::make_mut(&mut book.views[i]).hidden_objects = Some(mask.into());
            }
        }
        Ok(next)
    }

    // A new name is absent from every validated mask. Preserve each scene's
    // own captured controls, including Qt display and section references.
    pub(super) fn hide_new_layer(
        &self,
        name: &str,
        control: &super::RequestControl,
    ) -> Result<Option<Self>> {
        if self.views.is_empty() {
            return Ok(None);
        }
        let mut next = self.clone();
        for row in &mut next.views {
            control.check()?;
            let view = Arc::make_mut(row);
            let Err(at) = view.hidden_layers.binary_search_by(|key| key.as_str().cmp(name)) else {
                return Err(missing());
            };
            let mut hidden = Vec::with_capacity(view.hidden_layers.len() + 1);
            hidden.extend_from_slice(&view.hidden_layers[..at]);
            hidden.push(name.to_owned());
            hidden.extend_from_slice(&view.hidden_layers[at..]);
            view.hidden_layers = hidden.into();
        }
        Ok(Some(next))
    }

    pub(super) fn rename_layer(&self, old: &str, new: &str) -> Option<Self> {
        let mut result = None;
        for (i, view) in self.views.iter().enumerate() {
            if let Ok(at) = view.hidden_layers.binary_search_by(|name| name.as_str().cmp(old)) {
                let book = result.get_or_insert_with(|| self.clone());
                let view = Arc::make_mut(&mut book.views[i]);
                let hidden = Arc::make_mut(&mut view.hidden_layers);
                hidden[at] = new.to_owned();
                hidden.sort_unstable();
            }
        }
        result
    }

    // A merge is not a rename: the target already has its own visibility
    // in every saved view. Only forget the retiring name.
    pub(super) fn without_layer(
        &self,
        old: &str,
        control: &super::RequestControl,
    ) -> Result<Option<Self>> {
        let mut result = None;
        for (i, view) in self.views.iter().enumerate() {
            control.check()?;
            if let Ok(at) = view.hidden_layers.binary_search_by(|name| name.as_str().cmp(old)) {
                let book = result.get_or_insert_with(|| self.clone());
                let mut hidden = Vec::with_capacity(view.hidden_layers.len() - 1);
                hidden.extend_from_slice(&view.hidden_layers[..at]);
                hidden.extend_from_slice(&view.hidden_layers[at + 1..]);
                Arc::make_mut(&mut book.views[i]).hidden_layers = hidden.into();
            }
        }
        Ok(result)
    }

    // Enabling an existing cut or frame can change just its global switch.
    // Keep the saved scene snapshots intact when revealing the live controls.
    pub(super) fn reveal_section(&self, edit: &formo_api::SectionEdit) -> Option<Self> {
        use formo_api::SectionEdit::*;
        let mut aids = self.aids;
        match edit {
            Place { .. } | Box { .. } => {
                aids.show_section_planes = true;
                aids.show_section_cuts = true;
            }
            Activate { active: true, .. } => aids.show_section_cuts = true,
            Frame { shown: true, .. } => aids.show_section_planes = true,
            _ => return None,
        }
        (self.aids != aids).then(|| Self {
            aids,
            ..self.clone()
        })
    }

    /// Initial appearance for an imported project without a saved pane.
    pub fn imported_style(&self) -> Option<formo_api::SceneStyle> {
        self.qt_base
            .as_ref()?
            .project(&mut formo_api::ModelingAids::default())
            .ok()
    }

    pub(super) fn has_qt_display(&self) -> bool {
        self.qt_base.is_some() || self.views.iter().any(|v| v.qt_display.is_some())
    }

    pub(super) fn has_qt_cut_refs(&self) -> bool {
        self.views.iter().any(|v| {
            v.qt_display
                .as_ref()
                .is_some_and(|q| q.cut_refs().iter().any(Option::is_some))
        })
    }

    pub(super) fn captures_objects(&self) -> bool {
        self.views.iter().any(|v| v.hidden_objects.is_some())
    }

    // Compare against the staged graph, including descendants of a retired
    // group. A path change alone must never clear a member's identity.
    pub(super) fn without_retired(&self, roots: &[Creation]) -> Option<Self> {
        if !self
            .views
            .iter()
            .any(|v| v.hidden_objects.as_ref().is_some_and(|ids| !ids.is_empty()))
        {
            return None;
        }
        let live: HashSet<_> = hierarchy::walk(roots).map(|r| &r.object.id).collect();
        let mut next = None;
        for (i, v) in self.views.iter().enumerate() {
            if let Some(ids) = &v.hidden_objects {
                if ids.iter().any(|id| !live.contains(id)) {
                    let book = next.get_or_insert_with(|| self.clone());
                    Arc::make_mut(&mut book.views[i]).hidden_objects =
                        Some(ids.iter().filter(|id| live.contains(id)).cloned().collect());
                }
            }
        }
        next
    }

    pub(super) fn empty(&self) -> bool {
        self.views.is_empty()
            && self.folders.is_empty()
            && self.aids.is_default()
            && self.qt_base.is_none()
            && self.animation.is_default()
            && !self.has_watermarks()
    }
    pub(super) fn validate(&self, cuts: &[Section], layers: &[Layer]) -> Result<()> {
        self.validate_watermarks()?;
        if let Some(base) = &self.qt_base {
            base.project(&mut formo_api::ModelingAids::default())?;
        }
        if self.document_units.as_ref().is_some_and(|u| !u.supported()) {
            return fail("document_units", "Invalid document unit or precision.");
        }
        if self.edited_dimension_style
            && !self.dimension_style.as_ref().is_some_and(|s| s.supported())
        {
            return fail(
                "dimension_style",
                "Invalid dimension units, ends, precision, font size or spacing.",
            );
        }
        if !self.animation.supported() {
            return fail(
                "scene_animation",
                "Scene timing must be between 0 and 60 seconds.",
            );
        }
        if !self.aids.supported() || self.views.iter().any(|v| !v.aids.supported()) {
            return fail(
                "scene_aids",
                "Invalid modeling visibility, color or section width.",
            );
        }
        if self.views.len() > 256 || self.folders.len() > 128 {
            return fail("scene_limit", "Keep up to 256 scenes and 128 folders.");
        }
        let mut names = HashSet::new();
        let mut ids = HashSet::new();
        let layers: HashSet<_> = layers.iter().map(|l| &l.name).collect();
        for f in &self.folders {
            name(f.name.clone())?;
            if !names.insert(&f.name) {
                return fail("scene_name", "Use distinct folder names.");
            }
            let mut p = f.parent.as_ref();
            for _ in 0..32 {
                let Some(key) = p else { break };
                p = self
                    .folders
                    .iter()
                    .find(|a| &a.name == key)
                    .ok_or_else(missing)?
                    .parent
                    .as_ref();
            }
            if p.is_some() {
                return fail(
                    "scene_tree",
                    "Avoid cycles and more than 32 nested folders.",
                );
            }
        }
        names.clear();
        for v in &self.views {
            name(v.name.clone())?;
            if !names.insert(&v.name) {
                return fail("scene_name", "Use distinct scene names.");
            }
            if v.id.len() != 32
                || !v.id.bytes().all(|b| b.is_ascii_hexdigit())
                || !ids.insert(&v.id)
                || !valid_camera(&v.camera)
                || v.qt_display.as_ref().is_some_and(|q| !q.matches(v))
                || v.style.is_some_and(|s| !s.supported())
                || v.folder
                    .as_ref()
                    .is_some_and(|k| !self.folders.iter().any(|f| &f.name == k))
                || v.hidden_objects
                    .as_ref()
                    .is_some_and(|ids| ids.windows(2).any(|p| p[0] >= p[1]))
                || v.hidden_layers.windows(2).any(|p| p[0] >= p[1])
                || v.hidden_layers.iter().any(|k| !layers.contains(k))
            {
                return Err(missing());
            }
            if let Some(display) = &v.qt_display {
                display.resolve_cuts(cuts)?;
            }
            let mut active = [false; 2];
            let mut last = 0;
            for c in &v.cuts {
                let row = cuts.iter().find(|s| s.id == c.id).ok_or_else(missing)?;
                let kind = matches!(row.shape, Shape::Box { .. }) as usize;
                if c.id <= last || (c.active && active[kind]) {
                    return Err(missing());
                }
                active[kind] |= c.active;
                last = c.id;
            }
        }
        Ok(())
    }

    // A removed last cut's numeric ID may be allocated again. Never let a
    // later placement inherit a removed section's activation or frame.
    pub(super) fn without_cut(&self, id: u64) -> Option<Self> {
        let mut next = self.clone();
        let mut changed = false;
        for v in &mut next.views {
            if v.cuts.iter().any(|c| c.id == id) {
                Arc::make_mut(v).cuts.retain(|c| c.id != id);
                changed = true;
            }
            if let Some(display) = v.qt_display.as_ref().and_then(|q| q.without_cut(id)) {
                Arc::make_mut(v).qt_display = Some(Arc::new(display));
                changed = true;
            }
        }
        changed.then_some(next)
    }

    pub(super) fn plan(
        &self,
        edit: SceneEdit,
        cuts: &[Section],
        layers: &[Layer],
        roots: &[Creation],
    ) -> Result<Plan> {
        use SceneEdit::*;
        let mut plan = Plan {
            pane_style: None,
            objects: Visibility::default(),
            book: None,
            cuts: None,
            visibility: vec![],
            focus: None,
        };
        let mut next = self.clone();
        let index = |id: &str| {
            self.views
                .iter()
                .position(|v| v.id == id)
                .ok_or_else(missing)
        };
        let folder_index = |key: &str| {
            self.folders
                .iter()
                .position(|f| f.name == key)
                .ok_or_else(missing)
        };
        let pane = match &edit {
            Add { pane, .. } | Update { pane, .. } | Show { pane, .. } => pane.unwrap_or(1),
            _ => 1,
        };
        if pane >= 4 {
            return fail("scene_pane", "Choose a valid pane.");
        }
        let capture = |id, name, folder, camera, style| {
            let mut hidden_layers: Vec<_> = layers
                .iter()
                .filter(|l| !l.visible)
                .map(|l| l.name.clone())
                .collect();
            hidden_layers.sort();
            let mut hidden: Vec<_> = hierarchy::walk(roots)
                .filter(|row| row.object.hidden)
                .map(|row| row.object.id.clone())
                .collect();
            hidden.sort_unstable();
            Arc::new(View {
                qt_display: None,
                watermarks: self.watermarks.panes[pane].clone(),
                aids: self.aids,
                id,
                name,
                folder,
                camera,
                style,
                hidden_layers: hidden_layers.into(),
                hidden_objects: Some(hidden.into()),
                cuts: cuts
                    .iter()
                    .map(|s| Cut {
                        id: s.id,
                        active: s.cuts_when(|name| layers.iter().any(|l| l.name == name && l.visible)),
                        frame: s.frame,
                    })
                    .collect(),
            })
        };
        match edit {
            Add {
                name,
                folder,
                camera,
                style,
                ..
            } => {
                let id = uuid::Uuid::new_v4().simple().to_string();
                next.views
                    .push(capture(id.clone(), name, folder, camera, style));
                plan.focus = Some(id);
            }
            Update {
                id, camera, style, ..
            } => {
                let i = index(&id)?;
                let old = &self.views[i];
                next.views[i] = capture(
                    id.clone(),
                    old.name.clone(),
                    old.folder.clone(),
                    camera,
                    style.or(old.style),
                );
                plan.focus = Some(id);
            }
            Watermarks { pane, edit } => next.watermarks.edit(pane, edit)?,
            ApplyStyle {
                change,
                aids,
                watermarks,
            } => {
                if let Some(bundle) = watermarks {
                    next.watermarks.install(change.pane, *bundle)?;
                }
                if change.pane >= 4 || !change.before.supported() || !change.after.supported() {
                    return fail("scene_style", "Choose a valid pane and style.");
                }
                if change.before != change.after {
                    plan.pane_style = Some(change);
                }
                next.aids = aids;
            }
            DocumentUnits { settings } => {
                if let Some(style) = &mut next.dimension_style {
                    let style = Arc::make_mut(style);
                    style.units.clone_from(&settings.length);
                    style.decimals = settings.precision;
                }
                next.document_units = Some(settings);
            }
            DimensionStyle { changes } => {
                if changes == Default::default() {
                    return fail("dimension_style", "Choose a dimension style setting.");
                }
                let style = next.dimension_style.get_or_insert_with(|| {
                    Arc::new(super::fm_input::DimensionStyle::initial(
                        self.document_units.as_ref(),
                    ))
                });
                let style = Arc::make_mut(style);
                if let Some(value) = changes.length {
                    style.units = value;
                }
                if let Some(value) = changes.precision {
                    style.decimals = value;
                }
                if let Some(value) = changes.show_unit {
                    style.show_unit = value;
                }
                if let Some(value) = changes.ends {
                    style.ends = value;
                }
                if let Some(value) = changes.font_size {
                    style.font_size = value;
                }
                if let Some(value) = changes.color {
                    style.color = value;
                }
                if let Some(value) = changes.base_step_mm {
                    style.base_step_mm = value;
                }
                next.edited_dimension_style = true;
            }
            Animation { settings } => next.animation = settings,
            ModelingAids { aids } => next.aids = aids,
            Show { id, .. } => {
                let v = &self.views[index(&id)?];
                if v.hidden_objects.is_some() {
                    plan.objects =
                        Visibility::plan(roots, |o| v.hidden(o), layers, &v.hidden_layers)?;
                }
                let rows = v.sections(cuts)?;
                if rows != cuts {
                    plan.cuts = Some(rows);
                }
                for l in layers {
                    let visible = v.layer_visible(l);
                    if visible != l.visible {
                        plan.visibility.push((l.name.clone(), visible));
                    }
                }
                let aids = v.recalled_aids(self.aids);
                if self.aids != aids || self.watermarks.panes[pane] != v.watermarks {
                    next.aids = aids;
                    next.watermarks.panes[pane] = v.watermarks.clone();
                    next.trim_images();
                    next.validate_watermarks()?;
                    plan.book = Some(next);
                }
                plan.focus = Some(id);
                return Ok(plan);
            }
            Rename { id, name } => Arc::make_mut(&mut next.views[index(&id)?]).name = name,
            Remove { id } => {
                next.views.remove(index(&id)?);
            }
            Move { id, parent, before } => {
                let mut view = next.views.remove(index(&id)?);
                Arc::make_mut(&mut view).folder = parent.clone();
                let at = match before {
                    Some(k) => next
                        .views
                        .iter()
                        .position(|v| v.id == k && v.folder == parent)
                        .ok_or_else(missing)?,
                    None => next.views.len(),
                };
                next.views.insert(at, view);
            }
            AddFolder { name, parent } => next.folders.push(Folder { name, parent }),
            MoveFolder { folder, parent } => next.folders[folder_index(&folder)?].parent = parent,
            RenameFolder { folder, name } => {
                next.folders[folder_index(&folder)?].name = name.clone();
                next.reparent(&folder, Some(name));
            }
            RemoveFolder { folder } => {
                let f = next.folders.remove(folder_index(&folder)?);
                next.reparent(&folder, f.parent);
            }
        }
        next.trim_images();
        next.validate(cuts, layers)?;
        if &next != self {
            plan.book = Some(next);
        }
        Ok(plan)
    }
    fn reparent(&mut self, from: &str, to: Option<String>) {
        for f in &mut self.folders {
            if f.parent.as_deref() == Some(from) {
                f.parent = to.clone();
            }
        }
        for v in &mut self.views {
            if v.folder.as_deref() == Some(from) {
                Arc::make_mut(v).folder = to.clone();
            }
        }
    }
}
