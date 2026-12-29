// SPDX-License-Identifier: GPL-3.0-or-later
//! Local preferences live alongside the tool rail, outside every FM session.
use super::{Preferences, Workbench};
use crate::{
    api,
    app::{GroupPreferences, document_preferences::SavePreferences, project_store},
    viewport::NavigationPreferences,
};
use eframe::egui::Context;
use serde::{Deserialize, Serialize};
use std::{
    io::{self, Read},
    path::Path,
};

const FILE: &str = "standalone-preferences-v1.json";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Local {
    #[serde(default)]
    figure: crate::app::scale_figure::Defaults,
    navigation: NavigationPreferences,
    group_edit: GroupPreferences,
    #[serde(default)]
    save: SavePreferences,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    new_document_units: Option<formo_api::DocumentUnits>,
}
impl Local {
    fn valid(&self) -> bool {
        self.figure.valid() && self.group_edit.valid()
            && self.save.valid()
            && self
                .new_document_units
                .as_ref()
                .is_none_or(|u| u.supported())
    }

    fn read(dir: &Path) -> io::Result<Self> {
        let mut bytes = vec![];
        std::fs::File::open(dir.join(FILE))?
            .take(4097)
            .read_to_end(&mut bytes)?;
        if bytes.len() > 4096 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let prefs: Self = serde_json::from_slice(&bytes)?;
        if !prefs.valid() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(prefs)
    }
    fn write(&self, dir: &Path) -> io::Result<()> {
        if !self.valid() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        std::fs::create_dir_all(dir)?;
        api::write_model(&dir.join(FILE), &serde_json::to_vec(self)?)
    }
}

impl Workbench {
    pub(in crate::app) fn load_native_preferences(&mut self, ctx: &Context) {
        if let Ok(prefs) = project_store::data_folder().and_then(|dir| Local::read(&dir)) {
            if let Err(error) = self.apply_native_preferences(ctx, prefs) {
                self.error = Some(error.to_string());
            }
        }
    }

    pub(super) fn save_native_preferences(
        &mut self,
        ctx: &Context,
        draft: Preferences,
    ) -> io::Result<()> {
        let local = Local {
            figure: self.imports.figure.save(&project_store::data_folder()?)?,
            navigation: draft.navigation,
            group_edit: draft.group_edit,
            save: draft.save,
            new_document_units: self
                .native
                .as_ref()
                .and_then(|host| host.new_document_units()),
        };
        local.write(&project_store::data_folder()?)?;
        self.apply_native_preferences(ctx, local)
    }

    pub(in crate::app) fn save_unit_defaults(
        &self,
        units: Option<formo_api::DocumentUnits>,
    ) -> io::Result<()> {
        let host = self.native.as_ref().ok_or(io::ErrorKind::NotConnected)?;
        let local = Local {
            figure: host.figure(),
            navigation: self.imports.navigation,
            group_edit: self.imports.group_edit,
            save: self.imports.save,
            new_document_units: units,
        };
        local.write(&project_store::data_folder()?)?;
        host.set_new_document_units(local.new_document_units);
        Ok(())
    }

    fn apply_native_preferences(&mut self, ctx: &Context, local: Local) -> io::Result<()> {
        if self.imports.save.undo_steps != local.save.undo_steps
            && let Some(host) = self.native.as_ref()
        {
            host.set_undo_steps(local.save.undo_steps)
                .map_err(io::Error::other)?;
        }
        if let Some(host) = self.native.as_ref() {
            host.set_new_document_units(local.new_document_units);
            host.set_figure(local.figure);
        }
        self.apply_save_preferences(local.save);
        self.apply_navigation_preferences(ctx, local.navigation);
        self.apply_group_display(ctx, local.group_edit);
        Ok(())
    }

    pub(in crate::app) fn apply_group_display(&mut self, ctx: &Context, prefs: GroupPreferences) {
        let Some(host) = self.native.as_ref() else {
            return;
        };
        if !prefs.valid() || self.imports.group_edit == prefs {
            return;
        }
        host.set_group_display(prefs);
        self.imports.group_edit = prefs;
        if !self.edit_path.is_empty()
            && let Some(id) = self.session.clone()
        {
            self.native_snapshot(
                ctx,
                crate::native::Job::Refresh(id),
                api::Update::GroupDisplay,
            );
        }
    }
}

#[cfg(test)]
#[test]
fn save_history_escape_keeps_the_applied_settings() {
    use eframe::egui::{Event, Key, Modifiers, RawInput};

    let ctx = Context::default();
    let cc = eframe::CreationContext::_new_kittest(ctx.clone());
    let mut app = Workbench::build(&cc, "native:".into()).unwrap();
    app.native = Some(Default::default());
    app.open_import_preferences(&ctx);
    app.imports.page = super::PreferencePage::Save;
    let draft = &mut app.imports.preferences.as_mut().unwrap().save;
    draft.undo_steps = 1;
    draft.backup_previous = false;
    draft.auto_recovery = false;
    for pressed in [false, true] {
        let mut raw = RawInput::default();
        if pressed {
            raw.events.push(Event::Key {
                key: Key::Escape,
                physical_key: Some(Key::Escape),
                pressed,
                modifiers: Modifiers::NONE,
                repeat: false,
            });
        }
        let _ = ctx.run(raw, |ctx| app.import_dialogs(ctx));
        assert_eq!(app.import_modal(), !pressed);
        assert!(app.imports.save == SavePreferences::default());
    }
}

#[cfg(test)]
#[test]
fn save_history_accepts_old_profiles_and_validates_the_full_draft_before_writing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(FILE);
    std::fs::write(&path, br#"{"navigation":{},"group_edit":{"mode":"hide"}}"#).unwrap();
    let mut local = Local::read(dir.path()).unwrap();
    assert!(local.group_edit.hides(false));
    assert!(local.save == SavePreferences::default());
    local.save = SavePreferences {
        recovery_minutes: 60,
        undo_steps: 0,
        auto_recovery: false,
        backup_previous: false,
    };
    local.write(dir.path()).unwrap();
    let before = std::fs::read(&path).unwrap();
    assert!(Local::read(dir.path()).unwrap().save == local.save);
    for (minutes, steps) in [(0, 1), (61, 1), (1, 5001)] {
        local.save.recovery_minutes = minutes;
        local.save.undo_steps = steps;
        assert!(local.write(dir.path()).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }
    std::fs::write(&path, serde_json::to_vec(&local).unwrap()).unwrap();
    assert!(Local::read(dir.path()).is_err());
}

#[cfg(test)]
#[test]
fn group_display_local_settings_roundtrip_and_reject_invalid_strength() {
    let dir = tempfile::tempdir().unwrap();
    let mut prefs = Local {
        figure: Default::default(),
        save: SavePreferences::default(),
        new_document_units: None,
        navigation: NavigationPreferences {
            invert_wheel: true,
            ..Default::default()
        },
        group_edit: serde_json::from_str(
            r#"{"mode":"fade","fade_strength":50,"hide_similar":true}"#,
        )
        .unwrap(),
    };
    let mut legacy = serde_json::to_value(&prefs).unwrap();
    legacy.as_object_mut().unwrap().remove("figure");
    std::fs::write(dir.path().join(FILE), serde_json::to_vec(&legacy).unwrap()).unwrap();
    assert_eq!(Local::read(dir.path()).unwrap().figure, Default::default());
    prefs.figure.enabled = true;
    prefs.figure.pick = "hawking".into();
    prefs.new_document_units =
        Some(serde_json::from_str(r#"{"length":"ft-in","precision":2}"#).unwrap());
    prefs.write(dir.path()).unwrap();
    assert_eq!(
        Local::read(dir.path()).unwrap().new_document_units,
        prefs.new_document_units
    );
    prefs.new_document_units.as_mut().unwrap().precision = 7;
    assert!(prefs.write(dir.path()).is_err());
    assert_eq!(
        Local::read(dir.path())
            .unwrap()
            .new_document_units
            .unwrap()
            .precision,
        2
    );
    prefs.new_document_units = None;
    let stored = Local::read(dir.path()).unwrap();
    assert!(stored.navigation.invert_wheel);
    assert_eq!(stored.figure, prefs.figure);
    assert_eq!(stored.group_edit.fade(), 128);
    assert!(stored.group_edit.hides(true) && !stored.group_edit.hides(false));
    prefs.group_edit = serde_json::from_str(r#"{"mode":"hide","fade_strength":101}"#).unwrap();
    assert!(prefs.write(dir.path()).is_err());
    assert_eq!(Local::read(dir.path()).unwrap().group_edit.fade(), 128);
}
