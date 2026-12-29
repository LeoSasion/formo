// SPDX-License-Identifier: GPL-3.0-or-later
//! Window appearance lives in the isolated profile, never in the active FM.
use super::{
    Context, Key, Modifiers, RawInput, Replay, check, egui, json, key, preferences::click,
};
use crate::{
    app::Action,
    chrome::{Accent, context_colors},
    viewport::NavigationPreferences,
};
use egui::ThemePreference;

pub(super) const STEPS: u16 = 65;

fn profile() -> Result<Option<Vec<u8>>, String> {
    match std::fs::read("testdata/standalone-preferences-v1.json") {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

impl Replay {
    pub(super) fn appearance_cycle(
        &mut self,
        ctx: &Context,
        raw: &mut RawInput,
        n: u16,
    ) -> Result<(), String> {
        const FILE: &str = "appearance.fm";
        let id = egui::Id::new(FILE);
        let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
        let nav = self.app.imports.navigation;
        let colors = context_colors(ctx);
        let theme = ctx.options(|o| o.theme_preference);
        let paint = (theme, colors.paper, colors.marker);
        if n == 0 {
            check(
                nav.accent == Accent::Orange && nav.window_temperature_kelvin == 6000,
                "start with default tones in the QA profile",
            )?;
            let before = profile()?;
            ctx.data_mut(|d| {
                d.insert_temp(id, nav);
                d.insert_temp(id.with("paint"), paint);
                d.insert_temp(id.with("profile"), before);
            });
            return self.child_values_cycle(ctx, raw, 0, FILE);
        }
        let start = ctx
            .data(|d| d.get_temp::<NavigationPreferences>(id))
            .ok_or("missing original preferences")?;
        let original = ctx
            .data(|d| {
                d.get_temp::<(ThemePreference, egui::Color32, egui::Color32)>(id.with("paint"))
            })
            .ok_or("missing original appearance")?;
        let capture = |label: &str| {
            let path = self.path.with_file_name(format!("appearance-{label}.png"));
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(path)));
        };
        let mut button = |first: u16, name: &str| click(ctx, raw, n - first, name);
        eprintln!(
            "appearance {n} {theme:?} paper={:?} marker={:?}",
            colors.paper, colors.marker
        );
        if n < 47 {
            check(
                nav == start && !self.app.dirty && self.app.objects.is_empty(),
                "preview must not change navigation or the blank project",
            )?;
        }
        match n {
            1 | 29 | 54 => key(raw, Key::Comma, ctrl),
            2 => {
                check(
                    self.app.import_modal()
                        && ctx.data(|d| {
                            d.get_temp::<egui::Pos2>(egui::Id::new("qa-theme-system"))
                                .is_some()
                        }),
                    "Ctrl+, opens General by default",
                )?;
                capture("general");
            }
            3..=5 => button(3, "qa-theme-system")?,
            6 => {
                check(theme == ThemePreference::System, "follow the system theme")?;
                capture("system");
            }
            7..=9 => button(7, "qa-theme-light")?,
            10 => {
                check(theme == ThemePreference::Light, "preview light")?;
                capture("light");
            }
            11..=13 => button(11, "qa-theme-dark")?,
            14 => {
                check(theme == ThemePreference::Dark, "preview dark")?;
                capture("dark");
            }
            15..=17 => button(15, "qa-accent-system")?,
            18..=20 => button(18, "qa-temp-warm")?,
            21 => {
                check(colors.paper.r() > colors.paper.b(), "warm preview")?;
                capture("warm");
            }
            22..=24 => button(22, "qa-accent-blue")?,
            25 => {
                check(
                    colors.marker.b() > colors.marker.r(),
                    "blue preview before cancel",
                )?;
                capture("before-cancel");
            }
            26 => key(raw, Key::Escape, Modifiers::NONE),
            27 | 28 => {
                let before = ctx
                    .data(|d| d.get_temp::<Option<Vec<u8>>>(id.with("profile")))
                    .ok_or("missing original profile")?;
                check(
                    !self.app.import_modal() && paint == original && profile()? == before,
                    "cancel restores preview and leaves the profile untouched",
                )?;
                if n == 28 {
                    capture("cancelled");
                }
            }
            30..=32 => button(30, "qa-accent-blue")?,
            33..=35 => button(33, "qa-accent-orange")?,
            36 => check(paint == original, "original accent and neutral temperature")?,
            37..=39 => button(37, "qa-temp-cool")?,
            40..=42 => button(40, "qa-accent-blue")?,
            43 => {
                check(
                    colors.paper.b() > colors.paper.r()
                        && colors.marker.b() > colors.marker.r()
                        && theme == original.0,
                    "cool blue preview on the original theme",
                )?;
                capture("blue");
            }
            44..=46 => button(44, "qa-save-preferences")?,
            47 => {
                check(
                    !self.app.import_modal()
                        && nav.accent == Accent::Blue
                        && nav.window_temperature_kelvin.abs_diff(7500) <= 250
                        && nav.interface_theme == start.interface_theme
                        && !self.app.dirty,
                    "save blue and the cool slider position",
                )?;
                ctx.data_mut(|d| d.insert_temp(id.with("saved"), nav));
                // A failed read must not pass by retaining the in-memory copy.
                self.app.imports.navigation = start;
                self.app.load_native_preferences(ctx);
            }
            48 => {
                check(
                    ctx.data(|d| d.get_temp::<NavigationPreferences>(id.with("saved")))
                        == Some(nav)
                        && colors.marker.b() > colors.marker.r()
                        && colors.paper.b() > colors.paper.r(),
                    "startup reader restored the saved appearance",
                )?;
                self.app.replay_recipe(
                    ctx,
                    json!({"version":1,"action":"apply","unit":"m",
                    "steps":[{"op":"box","size":[2,1.2,1.5]}]}),
                )?;
            }
            49 => self.app.run(ctx, Action::FitModel),
            50 => key(raw, Key::Space, Modifiers::NONE),
            51 => key(raw, Key::A, ctrl),
            52 => {
                check(
                    self.app.objects.len() == 1 && self.app.selected.len() == 1,
                    "select the solid with the saved accent",
                )?;
                capture("selected");
            }
            53 => key(raw, Key::S, ctrl),
            55 => {
                check(
                    self.app.import_modal() && !self.app.dirty,
                    "reopen after saving the FM",
                )?;
                capture("reloaded");
            }
            56..=58 => button(56, "qa-tones-reset")?,
            59 => {
                check(
                    paint == original && nav.accent == Accent::Blue,
                    "preview reset without saving",
                )?;
                capture("reset");
            }
            60..=62 => button(60, "qa-save-preferences")?,
            63 => {
                check(
                    !self.app.import_modal() && nav == start && !self.app.dirty,
                    "save reset without changing the FM",
                )?;
                self.app.imports.navigation.accent = Accent::Blue;
                self.app.load_native_preferences(ctx);
                self.app.run(ctx, Action::CloseProject);
            }
            64 => check(
                nav == start
                    && paint == original
                    && self.app.document_path.as_ref() == Some(&self.path)
                    && self.app.objects.is_empty(),
                "restore startup preferences and the untouched seed project",
            )?,
            _ => unreachable!(),
        }
        Ok(())
    }
}
