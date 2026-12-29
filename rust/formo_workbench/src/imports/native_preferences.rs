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
            && crate::chrome::TEMPERATURE_RANGE.contains(&self.navigation.window_temperature_kelvin)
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
fn general_preferences_keep_theme_labels_and_navigation_visible() {
    use crate::chrome::InterfaceTheme;
    use eframe::egui::{FullOutput, Pos2, RawInput, Rect, Shape, Vec2};

    for (chinese, theme, labels) in [
        (false, InterfaceTheme::Light,
            ["Interface theme", "Window temperature", "Accent color", "Show toolbar labels", "Reverse scroll zoom"]),
        (true, InterfaceTheme::Dark, ["界面主题", "窗口色温", "强调色", "显示工具栏文字", "反转滚轮缩放方向"]),
    ] {
        let ctx = Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = Workbench::build(&cc, "native:".into()).unwrap();
        app.native = Some(Default::default());
        app.chinese = chinese;
        theme.apply(&ctx);
        app.open_import_preferences(&ctx);
        assert!(app.imports.page == super::PreferencePage::General);
        let mut output = FullOutput::default();
        for _ in 0..3 {
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1680., 960.))),
                ..Default::default()
            };
            output = ctx.run(raw, |ctx| app.import_dialogs(ctx));
        }
        for label in labels {
            let item = output.shapes.iter().find(|s| {
                matches!(&s.shape, Shape::Text(t) if t.galley.text() == label)
            }).unwrap_or_else(|| panic!("missing {label}"));
            let bounds = item.shape.visual_bounding_rect();
            assert!(item.clip_rect.contains_rect(bounds),
                "{label} {bounds:?} clipped by {:?}", item.clip_rect);
        }
    }
}

#[cfg(test)]
#[test]
fn window_appearance_keeps_tree_icons_legible_and_layer_marker_in_sync() {
    use crate::chrome::{self, Accent, InterfaceTheme};
    use eframe::egui::{self, Rect, Shape};

    let ctx = Context::default();
    let cc = eframe::CreationContext::_new_kittest(ctx.clone());
    let mut app = Workbench::build(&cc, "native:".into()).unwrap();
    for theme in [InterfaceTheme::Light, InterfaceTheme::Dark] {
        let prefs = NavigationPreferences {
            interface_theme: theme,
            accent: Accent::Blue,
            window_temperature_kelvin: 7500,
            ..Default::default()
        };
        chrome::apply_appearance(&ctx, prefs);
        app.icons.sync_theme(&ctx);
        let colors = chrome::context_colors(&ctx);
        let icons = [("tree-eye", colors.ink), ("tree-lock", colors.ink),
                     ("layer_active", colors.marker)];
        let frame = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                for (i, (key, _)) in icons.iter().enumerate() {
                    let at = egui::pos2(30.0 + 40.0 * i as f32, 30.0);
                    app.row_icon(ui, Rect::from_center_size(at, egui::Vec2::splat(24.)), key, key, true);
                }
            });
        });
        for (key, color) in icons {
            let image = app.icons.image(key, 18.).unwrap();
            let egui::ImageSource::Texture(texture) = image.source(&ctx) else { unreachable!() };
            let tint = frame.shapes.iter().find_map(|item| match &item.shape {
                Shape::Rect(r) if item.shape.texture_id() == texture.id => Some(r.fill),
                _ => None,
            });
            assert_eq!(tint, Some(color), "{key} {theme:?}");
        }
    }
}

#[cfg(test)]
#[test]
fn interface_theme_preserves_legacy_labels_and_roundtrips_all_choices() {
    use crate::chrome::InterfaceTheme;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(FILE);
    std::fs::write(
        &path,
        br#"{"navigation":{"sidebar_labels":true,"chinese":true},"group_edit":{}}"#,
    )
    .unwrap();
    let mut local = Local::read(dir.path()).unwrap();
    assert_eq!(local.navigation.interface_theme, InterfaceTheme::Light);
    assert!(local.navigation.sidebar_labels && local.navigation.chinese);
    for (theme, key) in [
        (InterfaceTheme::Dark, "dark"),
        (InterfaceTheme::System, "system"),
        (InterfaceTheme::Light, "light"),
    ] {
        local.navigation.interface_theme = theme;
        local.write(dir.path()).unwrap();
        let json: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(json["navigation"]["interface_theme"], key);
        assert_eq!(Local::read(dir.path()).unwrap().navigation, local.navigation);
    }
}

#[cfg(all(test, feature = "qa-benchmark"))]
#[test]
fn window_appearance_drag_type_and_cancel_are_preview_only() {
    use crate::chrome;
    use eframe::egui::{self, Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape};

    let ctx = Context::default();
    let cc = eframe::CreationContext::_new_kittest(ctx.clone());
    let mut app = Workbench::build(&cc, "native:".into()).unwrap();
    app.native = Some(Default::default());
    let original = chrome::context_colors(&ctx);
    let saved = app.imports.navigation;
    app.open_import_preferences(&ctx);
    let frame = |app: &mut Workbench, events: Vec<Event>| {
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1280., 720.))),
            events,
            ..Default::default()
        };
        ctx.run(raw, |ctx| app.import_dialogs(ctx))
    };
    let button = |pos, pressed| Event::PointerButton {
        pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE,
    };
    let key = |key| Event::Key {
        key, physical_key: Some(key), pressed: true, modifiers: Modifiers::NONE, repeat: false,
    };
    for _ in 0..3 {
        frame(&mut app, vec![]);
    }
    let point = |id| ctx.data(|d| d.get_temp::<Pos2>(egui::Id::new(id))).unwrap();
    let warm = point("qa-temp-warm");
    let cool = point("qa-temp-cool");
    let value = |app: &Workbench| app.imports.preferences.as_ref().unwrap().navigation.window_temperature_kelvin;
    frame(&mut app, vec![Event::PointerMoved(warm), button(warm, true)]);
    frame(&mut app, vec![Event::PointerMoved(cool)]);
    assert_eq!(value(&app), 7500);
    frame(&mut app, vec![Event::PointerMoved(warm), button(warm, false)]);
    assert_eq!(value(&app), 4500);
    let screen = frame(&mut app, vec![]);
    let entry = screen.shapes.iter().find_map(|item| match &item.shape {
        Shape::Text(t) if t.galley.text() == "4500 K" => Some(item.shape.visual_bounding_rect().center()),
        _ => None,
    }).expect("visible temperature value");
    frame(&mut app, vec![Event::PointerMoved(entry), button(entry, true)]);
    frame(&mut app, vec![button(entry, false)]);
    frame(&mut app, vec![]);
    frame(&mut app, vec![Event::Text("7125".into()), key(Key::Enter)]);
    frame(&mut app, vec![]);
    assert_eq!(value(&app), 7125);
    assert_ne!(chrome::context_colors(&ctx).paper, original.paper);
    assert_eq!(app.imports.navigation, saved);
    frame(&mut app, vec![key(Key::Escape)]);
    assert!(!app.import_modal());
    assert_eq!(chrome::context_colors(&ctx), original);
    assert_eq!(app.imports.navigation, saved);
}

#[cfg(test)]
#[test]
fn window_appearance_preserves_legacy_theme_and_roundtrips_each_accent() {
    use crate::chrome::{Accent, InterfaceTheme};

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(FILE);
    std::fs::write(
        &path,
        br#"{"navigation":{"interface_theme":"dark","sidebar_labels":true},"group_edit":{}}"#,
    )
    .unwrap();
    let mut local = Local::read(dir.path()).unwrap();
    assert_eq!(local.navigation.interface_theme, InterfaceTheme::Dark);
    assert!(local.navigation.sidebar_labels);
    assert_eq!(local.navigation.window_temperature_kelvin, 6000);
    assert_eq!(local.navigation.accent, Accent::Orange);
    for (accent, key, kelvin) in [
        (Accent::Orange, "orange", 3500),
        (Accent::Blue, "blue", 4000),
        (Accent::Green, "green", 4500),
        (Accent::Red, "red", 5000),
        (Accent::Purple, "purple", 6000),
        (Accent::Yellow, "yellow", 6213),
        (Accent::White, "white", 7000),
        (Accent::LightGrey, "light_grey", 8000),
        (Accent::System, "system", 8500),
    ] {
        local.navigation.accent = accent;
        local.navigation.window_temperature_kelvin = kelvin;
        local.write(dir.path()).unwrap();
        let json: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(json["navigation"]["accent"], key);
        assert_eq!(json["navigation"]["window_temperature_kelvin"], kelvin);
        assert_eq!(Local::read(dir.path()).unwrap().navigation, local.navigation);
    }
}

#[cfg(test)]
#[test]
fn window_appearance_rejects_invalid_profiles_and_preserves_last_valid_write() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(FILE);
    std::fs::write(&path, br#"{"navigation":{},"group_edit":{}}"#).unwrap();
    let mut local = Local::read(dir.path()).unwrap();
    let before = std::fs::read(&path).unwrap();
    for kelvin in [3499, 8501] {
        local.navigation.window_temperature_kelvin = kelvin;
        let err = local.write(dir.path()).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }
    for navigation in [
        serde_json::json!({"window_temperature_kelvin": 3499}),
        serde_json::json!({"window_temperature_kelvin": 8501}),
        serde_json::json!({"window_temperature_kelvin": "6000"}),
        serde_json::json!({"window_temperature_kelvin": 6000.5}),
        serde_json::json!({"accent": "grey"}),
        serde_json::json!({"accent": null}),
    ] {
        let invalid = serde_json::json!({"navigation": navigation, "group_edit": {}});
        std::fs::write(&path, serde_json::to_vec(&invalid).unwrap()).unwrap();
        assert!(Local::read(dir.path()).is_err());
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
