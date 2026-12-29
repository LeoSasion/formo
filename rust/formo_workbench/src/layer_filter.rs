use super::outliner_filter::matches_text;
use crate::api::Layer;
use std::collections::HashSet;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LayerState {
    #[default]
    All,
    Visible,
    Hidden,
    Locked,
    Unprinted,
    Selection,
    Used,
    Unused,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LayerFilter {
    pub state: LayerState,
    pub inverted: bool,
}

pub(crate) struct LayerQuery<'a> {
    filter: LayerFilter,
    search: String,
    marked: &'a HashSet<String>,
    used: &'a HashSet<String>,
    held: &'a HashSet<String>,
}

impl LayerFilter {
    pub(crate) fn query<'a>(
        &self,
        search: &str,
        marked: &'a HashSet<String>,
        used: &'a HashSet<String>,
        held: &'a HashSet<String>,
    ) -> LayerQuery<'a> {
        LayerQuery {
            filter: *self,
            // Follow the native outliner. Unlike Qt's casefold + fnmatchcase,
            // use Unicode lowercase and treat brackets as literal characters.
            search: search.trim().to_lowercase(),
            marked,
            used,
            held,
        }
    }
}

impl LayerQuery<'_> {
    pub(crate) fn active(&self) -> bool {
        self.filter.state != LayerState::All || self.filter.inverted || !self.search.is_empty()
    }

    pub(crate) fn matches_layer(&self, layer: &Layer) -> bool {
        let state = match self.filter.state {
            LayerState::All => true,
            LayerState::Visible => layer.visible,
            LayerState::Hidden => !layer.visible,
            LayerState::Locked => layer.locked,
            LayerState::Unprinted => !layer.printable,
            LayerState::Selection => self.marked.contains(&layer.name),
            LayerState::Used => self.used.contains(&layer.name),
            // Scene-only references protect a layer without making it used.
            LayerState::Unused => {
                !self.used.contains(&layer.name) && !self.held.contains(&layer.name)
            }
        };
        (state && matches_text(&layer.name, &self.search)) != self.filter.inverted
    }

    // A direct folder hit may reveal its entire subtree. State and inverse
    // filters always decide membership on individual layers instead.
    pub(crate) fn matches_folder(&self, name: &str) -> bool {
        self.filter.state == LayerState::All
            && !self.filter.inverted
            && matches_text(name, &self.search)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layer(name: &str, visible: bool, locked: bool) -> Layer {
        Layer {
            name: name.into(),
            folder: None,
            visible,
            locked,
            printable: true,
            opacity: 1.0,
            rgba: None,
            custom_color: false,
            drafting: Default::default(),
        }
    }

    #[test]
    fn layer_filter_states_distinguish_selection_use_and_scene_references() {
        use LayerState::*;
        let mut layers = [
            layer("Layer 0", true, false),
            layer("Usada", true, false),
            layer("Oculta", false, false),
            layer("Fija", true, true),
            layer("Vacia", true, false),
            layer("Scene", true, false),
        ];
        layers[2].printable = false;
        layers[3].printable = false;
        let marked = HashSet::from(["Vacia".into()]);
        let used = HashSet::from(["Layer 0".into(), "Usada".into()]);
        let held = HashSet::from(["Scene".into(), "Usada".into()]);
        for (state, expected) in [
            (
                All,
                vec!["Layer 0", "Usada", "Oculta", "Fija", "Vacia", "Scene"],
            ),
            (Visible, vec!["Layer 0", "Usada", "Fija", "Vacia", "Scene"]),
            (Hidden, vec!["Oculta"]),
            (Locked, vec!["Fija"]),
            (Unprinted, vec!["Oculta", "Fija"]),
            (Selection, vec!["Vacia"]),
            (Used, vec!["Layer 0", "Usada"]),
            (Unused, vec!["Oculta", "Fija", "Vacia"]),
        ] {
            let query = LayerFilter {
                state,
                inverted: false,
            }
            .query("  ", &marked, &used, &held);
            assert_eq!(query.active(), state != All);
            assert_eq!(query.matches_folder("Empty"), state == All);
            let names: Vec<_> = layers
                .iter()
                .filter(|layer| query.matches_layer(layer))
                .map(|layer| layer.name.as_str())
                .collect();
            assert_eq!(names, expected, "{state:?}");
        }
    }

    #[test]
    fn layer_filter_unprinted_is_independent_of_visibility_and_inverts_with_the_name() {
        let empty = HashSet::new();
        let mut a = layer("A", true, false);
        let mut b = layer("B", false, true);
        let c = layer("A-Print", false, true);
        a.printable = false;
        b.printable = false;
        for inverted in [false, true] {
            let query = LayerFilter { state: LayerState::Unprinted, inverted }
                .query("A*", &empty, &empty, &empty);
            assert_eq!(query.matches_layer(&a), !inverted);
            assert_eq!(query.matches_layer(&b), inverted);
            assert_eq!(query.matches_layer(&c), inverted);
            assert!(!query.matches_folder("A"));
        }
    }

    #[test]
    fn layer_filter_text_and_folder_names_follow_native_wildcards() {
        let empty = HashSet::new();
        for (text, pattern, expected) in [
            ("A-MUROS", "  a-* ", true),
            ("E-MUROS", "a-*", false),
            ("E-MUROS", "*mur*", true),
            ("A-PUERTAS", "puert", true),
            ("A-PUERTAS", "puert*", false),
            ("A-MUROS", "?-muros", true),
            ("AA-MUROS", "?-muros", false),
            ("Étage 屋面🧱", "étage ??", false),
            ("Étage 屋面🧱", "étage ???", true),
            ("屋面屋檐", "**屋*屋?", true),
            ("屋面屋檐", "*屋*屋*屋*", false),
            ("Straße", "STRASSE", false),
            ("A-MUROS", "[ae]-*", false),
            ("[AE]-MUROS", "[ae]-*", true),
        ] {
            let query = LayerFilter::default().query(pattern, &empty, &empty, &empty);
            assert!(query.active());
            assert_eq!(
                query.matches_layer(&layer(text, true, false)),
                expected,
                "{pattern}"
            );
            assert_eq!(query.matches_folder(text), expected, "{pattern}");
        }
    }

    #[test]
    fn layer_filter_inverts_the_complete_intersection_and_never_expands_folders() {
        let empty = HashSet::new();
        let mut filter = LayerFilter {
            state: LayerState::Hidden,
            inverted: false,
        };
        for inverted in [false, true] {
            filter.inverted = inverted;
            let query = filter.query("Roof*", &empty, &empty, &empty);
            assert_eq!(query.matches_layer(&layer("Roof", false, false)), !inverted);
            assert_eq!(query.matches_layer(&layer("Roof", true, false)), inverted);
            assert_eq!(query.matches_layer(&layer("Wall", false, false)), inverted);
            assert_eq!(query.matches_layer(&layer("Wall", true, false)), inverted);
            assert!(!query.matches_folder("Roof"));
        }
        filter.state = LayerState::All;
        let query = filter.query("", &empty, &empty, &empty);
        assert!(query.active());
        assert!(!query.matches_folder("Roof"));
        assert!(!query.matches_layer(&layer("Roof", true, false)));
    }
}
