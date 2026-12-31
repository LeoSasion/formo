use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::mpsc,
    time::{Duration, Instant},
};

use eframe::egui::{self, Align2, Context, FontId, Key, Rect, RichText, Ui, Vec2};
use formo_plugin_host::lifecycle::Phase;
use serde_json::json;

use super::{
    DocumentAction, DocumentEdits, Workbench,
    project_store::{ProjectStore, Recovery},
};
use crate::{
    api::{self, PickedFile, Request, Snapshot, Update, same_file},
    chrome,
};

fn binding_end(switching: bool, closing: bool, replacing: bool, left_root: bool) -> Option<Phase> {
    if switching {
        Some(if closing {
            Phase::Closed
        } else {
            Phase::Switched
        })
    } else if replacing {
        Some(Phase::Replaced)
    } else if left_root {
        Some(Phase::LeftRoot)
    } else {
        None
    }
}

struct Project {
    session: String,
    name: String,
    path: Option<PathBuf>,
    recovery_key: Option<String>,
    backup_epoch: u64,
    dirty: bool,
    edits: DocumentEdits,
    views: super::view_grid::ProjectViews,
    selection: Vec<String>,
}

#[derive(Default)]
enum Change {
    #[default]
    None,
    Open,
    Recover(Recovery),
    Switch {
        session: String,
        closing: bool,
        exit: bool,
    },
}

struct Backup {
    request: BackupRequest,
    data: Result<Vec<u8>, String>,
}

struct BackupRequest {
    epoch: u64,
    key: String,
    name: String,
    path: Option<PathBuf>,
    url: String,
    native: Option<(crate::native::Projects, String, crate::native::Capture)>,
}

pub(super) struct Projects {
    store: Result<ProjectStore, std::io::Error>,
    inactive: Vec<Project>,
    change: Change,
    recovery_key: Option<String>,
    backup_epoch: u64,
    recovery_dialog: Option<Vec<Recovery>>,
    backup_at: Option<Instant>,
    backups: HashSet<String>,
    waiting: HashMap<String, BackupRequest>,
    backup: (
        mpsc::Sender<(String, Backup)>,
        mpsc::Receiver<(String, Backup)>,
    ),
    started: bool,
}

impl Default for Projects {
    fn default() -> Self {
        Self::with_store(ProjectStore::open())
    }
}

// The receiver belongs to this specific dialog. Closing or replacing the
// dialog drops the receiver, including late picker or validation results.
pub(super) struct ModelInsert {
    session: String,
    base: String,
    pending: Option<mpsc::Receiver<Result<Option<crate::native::ModelPreview>, String>>>,
}

impl Projects {
    pub(super) fn inactive_session(&self, session: &str) -> bool {
        self.inactive.iter().any(|p| p.session == session)
    }

    pub(super) fn style_library_path(&self) -> Option<PathBuf> {
        self.store.as_ref().ok().map(ProjectStore::style_library_path)
    }

    pub(super) fn with_store(store: std::io::Result<ProjectStore>) -> Self {
        Self {
            store,
            inactive: Vec::new(),
            change: Change::None,
            recovery_key: None,
            backup_epoch: 0,
            recovery_dialog: None,
            backup_at: None,
            backups: HashSet::new(),
            waiting: HashMap::new(),
            backup: mpsc::channel(),
            started: false,
        }
    }

    pub(super) fn started(&self) -> bool {
        self.started
    }

    #[cfg(test)]
    pub(super) fn expire_scheduled_backup(&mut self) {
        *self.backup_at.as_mut().expect("dirty project scheduled recovery") = Instant::now();
    }

    pub(super) fn schedule_backup(&mut self, preferences: super::document_preferences::SavePreferences) {
        if preferences.auto_recovery {
            self.backup_at.get_or_insert_with(|| {
                Instant::now() + Duration::from_secs(u64::from(preferences.recovery_minutes) * 60)
            });
        }
    }

    pub(super) fn rearm_backup(
        &mut self,
        preferences: super::document_preferences::SavePreferences,
        dirty: bool,
    ) {
        self.backup_at = None;
        if !preferences.auto_recovery {
            // The user may enable recovery again before an older write returns.
            // Invalidate queued work without touching files or releasing leases.
            self.backup_epoch += 1;
            for project in &mut self.inactive {
                project.backup_epoch += 1;
            }
            self.waiting.clear();
        }
        if dirty {
            self.schedule_backup(preferences);
        }
    }

    pub(super) fn failed(&mut self) {
        if let Change::Recover(recovery) = std::mem::take(&mut self.change)
            && let Ok(store) = &mut self.store
        {
            store.release(&recovery.key);
        }
    }

    pub(super) fn inactive_paths(&self) -> Vec<PathBuf> {
        self.inactive
            .iter()
            .filter_map(|project| project.path.clone())
            .collect()
    }

    fn send_backup(&mut self, ctx: &Context, session: String, request: BackupRequest) {
        if !self.backups.insert(session.clone()) {
            self.waiting.insert(session, request);
            return;
        }
        let tx = self.backup.0.clone();
        let ctx = ctx.clone();
        if request.native.is_some() {
            std::thread::spawn(move || {
                let (host, revision, view) = request.native.as_ref().expect("native backup");
                let data = host.save(&session, revision, Some(view));
                let _ = tx.send((session, Backup { request, data }));
                ctx.request_repaint();
            });
            return;
        }
        api::fetch(Request::get(request.url.clone()), move |data| {
            let _ = tx.send((session, Backup { request, data }));
            ctx.request_repaint();
        });
    }
}

#[cfg(test)]
mod recovery_tests {
    use super::*;
    use crate::app::document_preferences::SavePreferences;

    #[test]
    fn pdf_exports_preserve_active_inactive_and_opening_projects_even_under_aliases() {
        let dir = tempfile::tempdir().unwrap();
        let cc = eframe::CreationContext::_new_kittest(Context::default());
        let mut app = Workbench::build(&cc, "native:".into()).unwrap();
        let active = dir.path().join("active.pdf");
        let inactive = dir.path().join("inactive.fm");
        let opening = dir.path().join("opening.pdf");
        let alias = dir.path().join("alias.pdf");
        for path in [&active, &inactive, &opening] {
            std::fs::write(path, b"project").unwrap();
        }
        std::fs::hard_link(&inactive, &alias).unwrap();
        app.document_path = Some(active.clone());
        app.pending_open_path = Some(opening.clone());
        app.projects.inactive.push(Project {
            session: "other".into(),
            name: "inactive.fm".into(),
            path: Some(inactive),
            recovery_key: None,
            backup_epoch: 0,
            dirty: false,
            edits: DocumentEdits::loaded(0),
            views: app.project_views(),
            selection: vec![],
        });
        for target in [active, alias, opening] {
            let (tx, rx) = mpsc::channel();
            api::save_artifact(
                "sheets.pdf".into(),
                Some(target.clone()),
                "PDF",
                "pdf",
                b"export".to_vec(),
                app.export_protected_paths(),
                move |result| tx.send(result).unwrap(),
            );
            assert!(rx.recv_timeout(Duration::from_secs(5)).unwrap().is_err());
            assert_eq!(std::fs::read(target).unwrap(), b"project");
        }
    }

    #[test]
    fn native_recovery_and_manual_save_use_the_same_camera_and_layout() {
        use crate::native::{Capture, Job, Projects as Host};
        let host = Host::default();
        let file = host.run(Job::Open {
            name: "measured.fm".into(),
            bytes: include_bytes!("../../../examples/model/measured.fm").to_vec(),
        }).unwrap();
        let session = file.session;
        let revision = file.revision.unwrap();
        let camera = serde_json::from_value(json!({
            "target":[1.,2.,3.],"distance":12.5,"yaw":1.25,"pitch":0.5,
            "fov_deg":45.,"perspective":true,"two_point":true,"frame_aspect":1.5,
            "shift_y":0.375,"roll_deg":3.0,"sensor":[36.,24.]
        })).unwrap();
        let layout = json!({"layout":"two","columns":0.625,"rows":[0.25,0.75],
            "panes":[{"camera":camera,"locked":false},{"camera":camera,"locked":true},null,null]});
        let capture = Capture {camera, layout: Some(layout.clone())};
        let temp = tempfile::tempdir().unwrap();
        let mut projects = Projects::with_store(ProjectStore::open_at(temp.path().into()));
        let ctx = Context::default();
        projects.send_backup(&ctx, session.clone(), BackupRequest {
            key: session.clone(), epoch: 1, name: "测量.fm".into(), path: None, url: String::new(),
            native: Some((host.clone(), revision.clone(), capture.clone())),
        });
        let (returned, backup) = projects.backup.1.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(returned, session);
        let data = backup.data.unwrap();
        let mut store = projects.store.unwrap();
        store.backup(&backup.request.key, &backup.request.name, None, &data).unwrap();
        let (tx, rx) = mpsc::channel();
        api::native_download(host.clone(), session.clone(), revision.clone(), capture.clone(), None,
            api::SaveReply {sequence: 5, tx, ctx});
        let api::Event::Downloaded(5, Ok(bytes), None) = rx.recv_timeout(Duration::from_secs(5)).unwrap() else {
            panic!("native download failed")
        };
        assert_eq!(data,bytes);
        let mut bad = capture;
        bad.camera.distance = 0.;
        assert!(host.save(&session, &revision, Some(&bad)).is_err());
        let live = host.run(Job::Refresh(session.clone())).unwrap();
        assert_eq!(live.revision, Some(revision));
        assert!(!live.can_undo);
        host.close(&session);
        assert!(store.recoveries().unwrap().is_empty());
        drop(store);
        let store = ProjectStore::open_at(temp.path().into()).unwrap();
        let recovery = store.recoveries().unwrap().pop().unwrap();
        assert_eq!(recovery.name, "测量.fm");
        let recovered = host.run(Job::Open {
            name: recovery.name, bytes: std::fs::read(recovery.path).unwrap(),
        }).unwrap();
        assert_ne!(session, recovered.session);
        assert_eq!(recovered.views_home, layout);
        assert_eq!(recovered.mesh.unwrap().camera_home, Some(camera));
        assert!(!recovered.can_undo);
    }

    #[test]
    fn active_document_lifetime_ends_only_at_an_accepted_transition() {
        assert_eq!(binding_end(false, false, false, false), None);
        assert_eq!(binding_end(false, false, false, true), Some(Phase::LeftRoot));
        assert_eq!(binding_end(false, false, true, true), Some(Phase::Replaced));
        assert_eq!(binding_end(true, false, true, false), Some(Phase::Switched));
        assert_eq!(binding_end(true, true, true, false), Some(Phase::Closed));
    }

    #[test]
    fn recovery_pause_invalidates_late_results_without_releasing_the_live_copy() {
        let temp = tempfile::tempdir().unwrap();
        let mut owner = ProjectStore::open_at(temp.path().into()).unwrap();
        owner
            .backup("active", "active.fm", None, b"last good")
            .unwrap();
        let other = ProjectStore::open_at(temp.path().into()).unwrap();
        let ctx = Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = Workbench::build(&cc, "native:".into()).unwrap();
        app.projects = Projects::with_store(Ok(owner));
        app.session = Some("active".into());
        app.set_dirty(true);
        let request = BackupRequest {
            epoch: app.projects.backup_epoch,
            key: "active".into(),
            name: "active.fm".into(),
            path: None,
            url: String::new(),
            native: None,
        };
        app.projects.backups.insert("active".into());
        app.projects.inactive.push(Project {
            session: "other".into(),
            name: "other.fm".into(),
            path: None,
            recovery_key: None,
            backup_epoch: 7,
            dirty: true,
            edits: DocumentEdits::loaded(0),
            views: app.project_views(),
            selection: vec![],
        });
        app.projects.waiting.insert(
            "active".into(),
            BackupRequest {
                epoch: app.projects.backup_epoch,
                key: "active".into(),
                name: "active.fm".into(),
                path: None,
                url: String::new(),
                native: None,
            },
        );
        let mut prefs = SavePreferences {
            auto_recovery: false,
            ..Default::default()
        };
        app.apply_save_preferences(prefs);
        assert!(app.projects.backup_at.is_none());
        assert!(app.projects.waiting.is_empty());
        assert_eq!(app.projects.inactive[0].backup_epoch, 8);
        assert!(other.recoveries().unwrap().is_empty());
        prefs.auto_recovery = true;
        prefs.recovery_minutes = 1;
        app.apply_save_preferences(prefs);
        assert!(app.projects.backup_at.is_some());
        let late = Backup {
            request,
            data: Ok(b"late".to_vec()),
        };
        app.projects.backup.0.send(("active".into(), late)).unwrap();
        app.poll_project_recovery(&ctx);
        assert!(app.projects.backups.is_empty());
        assert!(other.recoveries().unwrap().is_empty());
        drop(app);
        let copy = other.recoveries().unwrap().pop().unwrap();
        assert_eq!(std::fs::read(copy.path).unwrap(), b"last good");
    }

    #[test]
    fn failed_retirement_keeps_the_live_key_until_project_close() {
        for key in ["active", "recovered"] {
            let temp = tempfile::tempdir().unwrap();
            let mut owner = ProjectStore::open_at(temp.path().into()).unwrap();
            let other = ProjectStore::open_at(temp.path().into()).unwrap();
            owner.backup(key, "active.fm", None, b"first").unwrap();
            // A file in place of the archive directory prevents retirement.
            std::fs::write(temp.path().join("retired"), b"occupied").unwrap();
            let ctx = Context::default();
            let cc = eframe::CreationContext::_new_kittest(ctx.clone());
            let mut app = Workbench::build(&cc, "native:".into()).unwrap();
            app.projects = Projects::with_store(Ok(owner));
            app.session = Some("active".into());
            app.projects.recovery_key = (key != "active").then(|| key.to_owned());
            app.set_dirty(false);
            app.project_saved();
            assert!(app.error.is_some());
            assert!(other.recoveries().unwrap().is_empty());
            app.set_dirty(true);
            let live = app.projects.recovery_key.as_deref().unwrap_or("active");
            assert_eq!(live, key);
            app.projects.store.as_mut().unwrap()
                .backup(live, "active.fm", None, b"next edit").unwrap();
            assert!(other.recoveries().unwrap().is_empty());
            app.discard_active_project();
            assert!(app.projects.recovery_key.is_none());
            let copies = other.recoveries().unwrap();
            assert_eq!(copies.len(), 1);
            assert_eq!(std::fs::read(&copies[0].path).unwrap(), b"next edit");
        }
    }

    #[test]
    fn recovery_interval_runs_from_the_first_change_and_rearms_on_preference_change() {
        let mut projects = Projects::default();
        let mut preferences = SavePreferences { recovery_minutes: 2, ..SavePreferences::default() };
        let before = Instant::now();
        projects.schedule_backup(preferences);
        let deadline = projects.backup_at.unwrap();
        assert!(deadline >= before + Duration::from_secs(120));
        projects.schedule_backup(preferences);
        assert_eq!(projects.backup_at, Some(deadline));
        preferences.recovery_minutes = 1;
        projects.rearm_backup(preferences, true);
        assert!(projects.backup_at.unwrap() < deadline);
        preferences.auto_recovery = false;
        projects.rearm_backup(preferences, true);
        projects.schedule_backup(preferences);
        assert!(projects.backup_at.is_none());
    }
}

impl Workbench {
    pub(super) fn create_project(&mut self, ctx: &Context, action: DocumentAction) {
        if !self.is_native() && matches!(action, DocumentAction::New) && self.offer_start_units(ctx) {
            return;
        }
        self.create_project_with_units(ctx, action, None);
    }

    pub(super) fn create_project_with_units(&mut self, ctx: &Context, action: DocumentAction, startup: Option<(super::workspaces::UnitProfile, bool)>) {
        self.start_project_backup(ctx);
        self.begin();
        if self.is_native() {
            let job = if matches!(action, DocumentAction::Demo) {
                crate::native::Job::Open {
                    name: "measured.fm".into(),
                    bytes: include_bytes!("../../../examples/model/measured.fm").to_vec(),
                }
            } else {
                crate::native::Job::New
            };
            self.native_snapshot(ctx, job, Update::Replaced);
            return;
        }
        let kind = if matches!(action, DocumentAction::Demo) {
            "demo"
        } else {
            "new"
        };
        let mut request = json!({"kind":kind});
        if let Some((profile, ask)) = startup {
            request["startup_units"] = json!(profile);
            request["ask_units"] = json!(ask);
        }
        self.modeling.snapshot(
            api::json_request(
                format!("{}/api/session", self.endpoint),
                request,
            ),
            if kind == "demo" { Update::Demo } else { Update::Replaced },
            self.client.0.clone(),
            ctx.clone(),
        );
    }

    pub(super) fn open_picked_project(&mut self, ctx: &Context, file: PickedFile) {
        if !matches!(self.projects.change, Change::Recover(_)) {
            if let Some(path) = &file.path {
                if self
                    .document_path
                    .as_ref()
                    .is_some_and(|current| same_file(path, current))
                {
                    self.busy = false;
                    return;
                }
                if let Some(project) = self.projects.inactive.iter().find(|project| {
                    project
                        .path
                        .as_ref()
                        .is_some_and(|existing| same_file(path, existing))
                }) {
                    let session = project.session.clone();
                    self.switch_project(ctx, session, false, false);
                    return;
                }
            }
            self.projects.change = Change::Open;
        }
        self.start_project_backup(ctx);
        let (name, path) = match &self.projects.change {
            Change::Recover(recovery) => (recovery.name.as_str(), None),
            _ => (file.name.as_str(), file.path),
        };
        self.pending_open_path = path;
        if self.is_native() {
            let job = crate::native::Job::Open { name: name.to_owned(), bytes: file.bytes };
            self.native_snapshot(ctx, job, Update::Opened);
            return;
        }
        let url = format!(
            "{}/api/session/open?name={}",
            self.endpoint,
            urlencoding::encode(name)
        );
        self.modeling.snapshot(
            Request::upload(url, file.bytes),
            Update::Opened,
            self.client.0.clone(),
            ctx.clone(),
        );
    }

    fn pick_project_path(&mut self, ctx: &Context, path: PathBuf) {
        self.begin();
        api::pick_project(path, self.is_native(), self.client.0.clone(), ctx.clone());
    }

    fn switch_project(&mut self, ctx: &Context, session: String, closing: bool, exit: bool) {
        if !closing {
            self.start_project_backup(ctx);
        }
        self.begin();
        self.projects.change = Change::Switch {
            session: session.clone(),
            closing,
            exit,
        };
        if self.is_native() {
            self.native_snapshot(ctx, crate::native::Job::Refresh(session), Update::Replaced);
            return;
        }
        self.modeling.snapshot(
            Request::get(format!("{}/api/session/{session}", self.endpoint)),
            Update::Replaced,
            self.client.0.clone(),
            ctx.clone(),
        );
    }

    fn delete_project(&self, session: &str) {
        if let Some(host) = &self.native {
            host.close(session);
            return;
        }
        api::fetch(
            Request::delete(format!("{}/api/session/{session}", self.endpoint)),
            |_| {},
        );
    }

    pub(super) fn before_project_snapshot(&mut self, snapshot: &Snapshot, update: &Update) {
        // The incoming snapshot is accepted. Capture the previous displayed
        // identity before ModelingApi::applied installs its replacement.
        let switching = self
            .session
            .as_ref()
            .is_some_and(|s| *s != snapshot.session);
        let replacing = self.modeling.document_id() != snapshot.document_id.as_deref()
            || matches!(update, Update::Demo | Update::Replaced | Update::Opened);
        if let Some(phase) = binding_end(
            switching,
            matches!(self.projects.change, Change::Switch { closing: true, .. }),
            replacing,
            !snapshot.edit_path.is_empty(),
        ) {
            self.finish_plugin_observers(phase);
        }
        let Some(session) = self
            .session
            .clone()
            .filter(|session| *session != snapshot.session)
        else {
            return;
        };
        if matches!(self.projects.change, Change::Switch { closing: true, .. }) {
            self.discard_active_project();
            self.delete_project(&session);
        } else {
            self.projects.inactive.push(Project {
                session,
                name: self.document_name.clone(),
                path: self.document_path.take(),
                recovery_key: self.projects.recovery_key.take(),
                backup_epoch: self.projects.backup_epoch,
                dirty: self.dirty,
                edits: self.document_edits,
                views: self.project_views(),
                selection: std::mem::take(&mut self.selected),
            });
        }
        self.projects.backup_at = None;
        self.projects.backup_epoch = 0;
    }

    pub(super) fn after_project_snapshot(&mut self, ctx: &Context) {
        self.projects.started = true;
        match std::mem::take(&mut self.projects.change) {
            Change::None => {}
            Change::Open => self.remember_project(),
            Change::Recover(recovery) => {
                self.projects.recovery_key = Some(recovery.key);
                self.mark_document_changed();
            }
            Change::Switch { session, exit, .. } => {
                if let Some(index) = self
                    .projects
                    .inactive
                    .iter()
                    .position(|project| project.session == session)
                {
                    let project = self.projects.inactive.remove(index);
                    self.document_name = project.name;
                    self.document_path = project.path;
                    self.projects.recovery_key = project.recovery_key;
                    self.projects.backup_epoch = project.backup_epoch;
                    self.restore_project_views(project.views);
                    self.selected = project
                        .selection
                        .into_iter()
                        .filter(|id| {
                            self.objects
                                .iter()
                                .any(|object| &object.id == id && object.editable)
                                || self.editable_edges.contains(id)
                        })
                        .collect();
                    // Reload the model's authoritative history position while
                    // restoring this project's independent savepoint.
                    self.document_edits.saved = project.edits.saved;
                    self.document_edits.current.local = project.edits.current.local;
                    self.set_dirty(self.document_edits.dirty());
                    if exit {
                        self.request_document_action(ctx, DocumentAction::Close);
                    }
                }
            }
        }
    }

    fn remember_project(&mut self) {
        if let (Ok(store), Some(path)) = (&mut self.projects.store, &self.document_path)
            && let Err(error) = store.remember(path)
        {
            self.error = Some(error.to_string());
        }
    }

    pub(super) fn retire_recovery(&mut self) {
        let Some(session) = &self.session else {
            return;
        };
        self.projects.waiting.remove(session);
        self.projects.backup_epoch += 1;
        let key = self
            .projects
            .recovery_key
            .take()
            .unwrap_or_else(|| session.clone());
        if let Ok(store) = &mut self.projects.store
            && let Err(error) = store.retire(&key)
        {
            self.projects.recovery_key = Some(key);
            self.error = Some(error.to_string());
        }
        self.projects.backup_at = None;
    }

    pub(super) fn project_saved(&mut self) {
        if !self.dirty {
            self.retire_recovery();
        }
        self.remember_project();
    }

    pub(super) fn discard_active_project(&mut self) {
        self.retire_recovery();
        if let Some(key) = self.projects.recovery_key.take()
            && let Ok(store) = &mut self.projects.store
        {
            store.release(&key);
        }
        self.set_dirty(false);
    }

    pub(super) fn close_project(&mut self, ctx: &Context) {
        if let Some(project) = self.projects.inactive.last() {
            self.switch_project(ctx, project.session.clone(), true, false);
        } else if let Some(session) = self.session.clone() {
            self.finish_plugin_observers(Phase::Closed);
            self.discard_active_project();
            self.delete_project(&session);
            self.reset_assistant(None);
            self.solid_inspector = Default::default();
            self.solid_tools.close();
            self.session = None;
            self.modeling.applied(None, None);
            self.document_path = None;
            self.document_name.clear();
            self.views.clear();
            self.objects.clear();
            #[cfg(not(target_arch = "wasm32"))]
            self.layer_owner_rows.take();
            self.materials.clear();
            self.layers.clear();
            self.active_layer.clear();
            self.layer_folders.clear();
            self.layer_search.clear();
            self.layer_filter = Default::default();
            self.layer_rows = Default::default();
            self.layer_order.invalidate();
            self.layer_isolation = Default::default();
            #[cfg(not(target_arch = "wasm32"))]
            {
                self.layer_usage = Default::default();
            }
            self.selected.clear();
            self.edit_path.clear();
            self.edit_instances = None;
            #[cfg(not(target_arch = "wasm32"))]
            self.plugin_snapshot(vec![], true);
            self.reset_view_grid(None);
            self.viewport.set_scene(Default::default());
            self.current_view = None;
            self.set_tool(super::Tool::Select);
            self.reset_animation_media();
            ctx.request_repaint();
        }
    }

    pub(super) fn close_window(&mut self, ctx: &Context) {
        if let Some(project) = self
            .projects
            .inactive
            .iter()
            .rev()
            .find(|project| project.dirty)
        {
            self.switch_project(ctx, project.session.clone(), false, true);
        } else {
            self.finish_plugin_observers(Phase::Closed);
            for project in &self.projects.inactive {
                self.delete_project(&project.session);
            }
            if let Some(session) = &self.session {
                self.delete_project(session);
            }
            self.finish_close(ctx);
        }
    }

    fn start_project_backup(&mut self, ctx: &Context) {
        if !self.imports.save.auto_recovery {
            return;
        }
        let Some(session) = self.session.clone().filter(|_| self.dirty) else {
            return;
        };
        self.projects.backup_at = None;
        if self.projects.store.is_err() {
            return;
        }
        let name = self.document_name.clone();
        let path = self.document_path.clone();
        let key = self
            .projects
            .recovery_key
            .clone()
            .unwrap_or_else(|| session.clone());
        let (url, native) = if let Some(host) = self.native.clone() {
            let Some(revision) = self.modeling.revision() else {return};
            (String::new(), Some((host, revision.to_owned(), self.capture_native_view())))
        } else {
            let parameters = self.view_save_parameters();
            (format!("{}/api/session/{session}/recovery?{parameters}", self.endpoint), None)
        };
        self.projects.send_backup(
            ctx,
            session,
            BackupRequest {
                native,
                epoch: self.projects.backup_epoch,
                key,
                name,
                path,
                url,
            },
        );
    }

    pub(super) fn poll_project_recovery(&mut self, ctx: &Context) {
        while let Ok((session, backup)) = self.projects.backup.1.try_recv() {
            self.projects.backups.remove(&session);
            let epoch = backup.request.epoch;
            let active = self.session.as_ref() == Some(&session)
                && self.dirty
                && self.projects.backup_epoch == epoch;
            let inactive = self.projects.inactive.iter().any(|project| {
                project.session == session && project.dirty && project.backup_epoch == epoch
            });
            let pending = self.projects.waiting.remove(&session);
            if self.imports.save.auto_recovery && (active || inactive)
                && let Ok(store) = &mut self.projects.store
            {
                if let Err(error) = backup.data.and_then(|data| {
                    store
                        .backup(
                            &backup.request.key,
                            &backup.request.name,
                            backup.request.path.as_deref(),
                            &data,
                        )
                        .map_err(|error| error.to_string())
                }) {
                    self.error = Some(format!(
                        "{} {error}",
                        self.t("Recovery save failed.", "恢复副本保存失败。")
                    ));
                }
            }
            if self.imports.save.auto_recovery && let Some(request) = pending {
                self.projects.send_backup(ctx, session, request);
            }
        }
        if !self.busy
            && let Some(at) = self.projects.backup_at
        {
            let wait = at.saturating_duration_since(Instant::now());
            if wait.is_zero() {
                if ctx.input(|input| input.pointer.any_down()) {
                    ctx.request_repaint_after(Duration::from_millis(250));
                } else {
                    self.projects.backup_at = None;
                    self.start_project_backup(ctx);
                }
            } else {
                ctx.request_repaint_after(wait);
            }
        }
    }

    pub(super) fn choose_model_insert(&mut self) {
        let (Some(session), Some(base)) = (&self.session, self.modeling.revision()) else { return };
        self.dialog = Some(super::actions::Dialog::InsertModel(ModelInsert {
            session: session.clone(),
            base: base.to_owned(),
            pending: None,
        }));
    }

    fn pick_insert_file(&self, ctx: &Context, state: &mut ModelInsert) {
        let Some(host) = self.native.clone() else { return };
        let (send, recv) = mpsc::channel();
        state.pending = Some(recv);
        let session = state.session.clone();
        let base = state.base.clone();
        let chinese = self.chinese;
        let repaint = ctx.clone();
        let receive = move |result: Result<Vec<PickedFile>, String>| {
            let preview = result.and_then(|mut files| {
                files.pop().map(|file| host.file_insert_preview(&session, &base, file, chinese)).transpose()
            });
            if send.send(preview).is_ok() {
                repaint.request_repaint();
            }
        };
        let limit = api::model_byte_limit(true);
        #[cfg(any(test, feature = "qa-benchmark"))]
        {
            let picked = ctx.data_mut(|d| d.remove_temp::<egui::DroppedFile>(egui::Id::new("qa-model-file")));
            if let Some(file) = picked {
                api::read_dropped_assets(vec![file], limit, receive);
                return;
            }
            if cfg!(test) || std::env::var_os("FORMO_QA_BACKGROUND").is_some() {
                receive(Ok(Vec::new()));
                return;
            }
        }
        api::pick_assets("FORMO model", api::DOCUMENT_EXTENSIONS, false, limit, receive);
    }

    pub(super) fn insert_model_dialog(&mut self, ui: &mut Ui, state: &mut ModelInsert) -> bool {
        if self.busy || self.session.as_deref() != Some(&state.session)
            || self.modeling.revision() != Some(&state.base)
            || !self.edit_path.is_empty() || ui.input(|i| i.key_pressed(Key::Escape))
        {
            return true;
        }
        ui.set_width(chrome::dialog_width(ui.ctx(), 524.));
        chrome::dialog_title(ui, self.t("Insert Model", "插入模型"));
        if let Some(receiver) = &state.pending {
            let result = receiver.try_recv();
            ui.label(self.t("Waiting for a model…", "正在等待模型…"));
            let mut cancel = false;
            chrome::dialog_actions(ui, |ui| {
                cancel = ui.add(chrome::dialog_secondary(self.t("Cancel","取消"))).clicked();
            });
            if cancel { return true; }
            match result {
                Ok(Ok(Some(preview))) => self.start_model_insert(ui.ctx(), preview),
                Ok(Ok(None)) => state.pending = None,
                Ok(Err(error)) => self.error = Some(error),
                Err(mpsc::TryRecvError::Empty) => return false,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.error = Some(self.t("Could not load model.", "无法载入模型。").into());
                }
            }
            ui.ctx().request_repaint();
            return state.pending.is_some();
        }
        ui.label(self.t(
            "Choose a file or an open project. Click to place its origin. The initial scale figure stays in the source.",
            "选择文件或已打开的项目，单击放置模型原点。初始比例人物留在源项目。",
        ));
        if !self.projects.inactive.is_empty() {
            ui.add_space(16.);
            ui.label(RichText::new(self.t("Open Projects", "打开的项目")).font(chrome::medium(18.)));
        }
        let mut chosen = None;
        let height = (chrome::dialog_body_height(ui.ctx()) - 144.).clamp(48., 280.);
        egui::ScrollArea::vertical().min_scrolled_height(38.).max_height(height).show(ui, |ui| {
            for project in self.projects.inactive.iter().rev() {
                let path = project.path.as_ref().map(|p| p.display().to_string());
                let label = self.untitled_label(&project.name, project.path.as_deref()).unwrap_or(&project.name);
                if project_row(ui, label,
                    if project.dirty { self.t("Unsaved", "未保存") } else { "" },
                    false, !self.busy, path.as_deref().unwrap_or(label))
                {
                    chosen = Some((project.session.clone(), project.name.clone()));
                }
                #[cfg(feature = "qa-benchmark")]
                {
                    let pos = ui.min_rect().left_bottom() + egui::vec2(35., -chrome::MENU_ROW_HEIGHT * 0.5);
                    ui.data_mut(|d| d.insert_temp(egui::Id::new(("qa-insert-model",project.name.clone())),pos));
                }
            }
        });
        let mut close = false;
        chrome::dialog_actions(ui, |ui| {
            let file = ui.add(chrome::dialog_primary(self.t("Choose File…", "选择文件…")));
            #[cfg(feature = "qa-benchmark")]
            ui.data_mut(|d| d.insert_temp(egui::Id::new("qa-model-browse"),file.rect.center()));
            if file.clicked() {
                self.pick_insert_file(ui.ctx(), state);
            }
            close = ui.add(chrome::dialog_secondary(self.t("Cancel","取消"))).clicked();
        });
        if let Some((source, name)) = chosen {
            let Some(host) = &self.native else { return true };
            match host.model_insert_preview(
                &state.session, &state.base, &source, api::document_stem(&name).into(), self.chinese,
            ) {
                Ok(preview) => self.start_model_insert(ui.ctx(), preview),
                Err(error) => self.error = Some(error),
            }
            return true;
        }
        close
    }

    pub(super) fn project_menu(&mut self, ui: &mut Ui) {
        ui.set_width(360.);
        // Keep the commands below the scroll area reachable with long recent lists.
        let height = ui.ctx().content_rect().height()
            - chrome::CAPTION_HEIGHT - chrome::menu_rows_height(3) - 84.;
        egui::ScrollArea::vertical()
            .max_height(height.max(chrome::MENU_ROW_HEIGHT))
            .min_scrolled_height(chrome::MENU_ROW_HEIGHT)
            .auto_shrink([false, true])
            .show(ui, |ui| self.project_menu_list(ui));
        ui.add_space(6.);
        ui.separator();
        ui.add_space(6.);
        for action in [
            super::Action::Open,
            super::Action::RecoverProjects,
            super::Action::CloseProject,
        ] {
            self.menu_item(ui, action);
        }
        ui.add_space(4.0);
    }

    fn project_menu_list(&mut self, ui: &mut Ui) {
        let active_label = self.t("Open Projects", "打开的项目");
        let dirty_label = self.t("Unsaved", "未保存");
        chrome::menu_heading(ui, active_label);
        let active = self.session.is_some();
        if active {
            let path = self.document_path.as_ref().map(|p| p.to_string_lossy());
            if project_row(
                ui,
                self.document_label(),
                "✓",
                true,
                !self.busy,
                path.as_deref().unwrap_or_else(|| self.document_label()),
            ) {
                ui.close();
            }
        }
        let mut switch = None;
        for project in self.projects.inactive.iter().rev() {
            let label = self.untitled_label(&project.name, project.path.as_deref()).unwrap_or(&project.name);
            let path = project.path.as_ref().map(|p| p.to_string_lossy());
            if project_row(
                ui,
                label,
                if project.dirty { dirty_label } else { "" },
                false,
                !self.busy,
                path.as_deref().unwrap_or(label),
            ) {
                switch = Some(project.session.clone());
            }
        }
        if let Some(session) = switch {
            self.switch_project(ui.ctx(), session, false, false);
            ui.close();
        }
        let recent = self
            .projects
            .store
            .as_ref()
            .map(ProjectStore::recent)
            .unwrap_or_default();
        if !recent.is_empty() {
            ui.add_space(16.);
            chrome::menu_heading(ui, self.t("Recent Files", "最近文件"));
        }
        let mut open = None;
        for path in recent {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if project_row(
                ui,
                &name,
                "",
                false,
                !self.busy,
                &path.display().to_string(),
            ) {
                open = Some(path.clone());
            }
        }
        if let Some(path) = open {
            self.pick_project_path(ui.ctx(), path);
            ui.close();
        }
    }

    pub(super) fn open_recoveries(&mut self) {
        match self
            .projects
            .store
            .as_ref()
            .map_err(ToString::to_string)
            .and_then(|store| store.recoveries().map_err(|error| error.to_string()))
        {
            Ok(mut list) => {
                list.retain(|recovery| {
                    self.session.as_ref() != Some(&recovery.key)
                        && self.projects.recovery_key.as_ref() != Some(&recovery.key)
                        && !self.projects.inactive.iter().any(|project| {
                            project.session == recovery.key
                                || project.recovery_key.as_ref() == Some(&recovery.key)
                        })
                });
                self.projects.recovery_dialog = Some(list);
            }
            Err(error) => self.error = Some(error),
        }
    }

    pub(super) fn recovery_modal(&self) -> bool {
        self.projects.recovery_dialog.is_some()
    }

    pub(super) fn recovery_dialog(&mut self, ctx: &Context) {
        let Some(list) = &self.projects.recovery_dialog else {
            return;
        };
        let mut close = ctx.input(|input| input.key_pressed(Key::Escape));
        let mut recover = None;
        chrome::modal(ctx, "recover-projects", |ui| {
            ui.set_width(chrome::dialog_width(ctx, 420.0));
            chrome::dialog_title(ui, self.t("Recover Unsaved Projects", "恢复未保存的项目"));
            if list.is_empty() {
                ui.label(self.t("No recovery copies available.", "没有可恢复的副本。"));
            } else {
                egui::ScrollArea::vertical()
                    .max_height((ctx.content_rect().height() - 212.0).clamp(90.0, 280.0))
                    .show(ui, |ui| {
                        for (index, recovery) in list.iter().enumerate() {
                            let title = recovery.source_path.as_ref().map_or_else(
                                || recovery.name.clone(),
                                |path| path.display().to_string(),
                            );
                            if project_row(
                                ui,
                                &recovery.name,
                                self.t("Open", "打开"),
                                false,
                                !self.busy,
                                &title,
                            ) {
                                recover = Some(index);
                            }
                        }
                    });
            }
            chrome::dialog_footer(ui, |ui| {
                close |= ui
                    .add(chrome::dialog_secondary(self.t("Close", "关闭")))
                    .clicked();
            });
        });
        if let Some(index) = recover {
            let recovery = self
                .projects
                .recovery_dialog
                .take()
                .unwrap()
                .swap_remove(index);
            if let Err(error) = self.projects.store.as_mut()
                .map_err(|e| e.to_string())
                .and_then(|store| store.claim(&recovery).map_err(|e| e.to_string()))
            {
                self.error = Some(format!("{} {error}", self.t(
                    "Recovery copy in use or changed. Please reopen the list.",
                    "恢复副本使用中或已更新，请重新打开恢复列表。"
                )));
                return;
            }
            let path = recovery.path.clone();
            self.projects.change = Change::Recover(recovery);
            self.pick_project_path(ctx, path);
        } else if close {
            self.projects.recovery_dialog = None;
        }
    }
}

fn project_row(
    ui: &mut Ui,
    label: &str,
    suffix: &str,
    current: bool,
    enabled: bool,
    tooltip: &str,
) -> bool {
    let response = ui.add_enabled(
        enabled,
        egui::Button::new("")
            .frame(false)
            .min_size(Vec2::new(ui.available_width(), chrome::MENU_ROW_HEIGHT)),
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, enabled, current, label)
    });
    if current {
        chrome::accent(ui.painter(), response.rect);
    } else if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(response.rect, 0, chrome::colors(ui).line);
    }
    let rect = response.rect.shrink2(Vec2::new(chrome::SELECTION_LABEL_INSET, 0.));
    let suffix_width = if suffix.is_empty() {
        0.0
    } else {
        ui.painter()
            .text(
                rect.right_center(),
                Align2::RIGHT_CENTER,
                suffix,
                FontId::proportional(15.0),
                if current { chrome::colors(ui).ink } else { chrome::colors(ui).muted },
            )
            .width()
            + 16.0
    };
    let title = Rect::from_min_max(rect.min, rect.max - Vec2::new(suffix_width, 0.0));
    super::inspector::row_label(
        ui, title, label, 0.,
        FontId::proportional(17.),
        if enabled { chrome::colors(ui).ink } else { chrome::colors(ui).muted },
    );
    response.on_hover_text(tooltip).clicked()
}
