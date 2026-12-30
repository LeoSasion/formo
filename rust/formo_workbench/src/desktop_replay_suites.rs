// SPDX-License-Identifier: GPL-3.0-or-later
//! The selector and the frame driver share one ordered schedule.
use super::ui_states;
use std::{io::Error, ops::Range};

// Exclusive ends. The previous end is the next suite's first frame.
// Keep absolute frame numbers for the shared fixtures and diagnostics.
const PHASE_ENDS: &[(&str, u16)] = &[
    ("clipboard", 1130),
    ("scenes", 1163),
    ("visibility", 1199),
    ("qt-scenes", 1217),
    ("group-display", 1245),
    ("save-history", 1308),
    ("document-units", 1351),
    ("dimension-style", 1374),
    ("dimension-pull", 1433),
    ("crossing", 1483),
    ("line-inference", 1526),
    ("line-lock", 1577),
    ("line-points", 1641),
    ("line-align", 1736),
    ("move-axes", 1774),
    ("tape-axes", 1860),
    ("shape-axes", 1911),
    ("profile-values", 1981),
    ("drawing-values", 2027),
    ("value-readout", 2082),
    ("pull-values", 2145),
    ("arc-values", 2210),
    ("arc-tangent", 2271),
    ("arc-wire", 2349),
    ("arc-partition", 2409),
    ("arc-fillet", 2498),
    ("arc-enlarge", 2569),
    ("arc-series", 2643),
    ("arc-pull", 2705),
    ("arc-copy", 2796),
    ("arc-edit", 2882),
    ("arc-scope", 3017),
    ("arc-scope-pull", 3103),
    ("arc-bridge", 3189),
    ("arc-scope-draw", 3275),
    ("arc-scope-fillet", 3384),
    ("arc-contact", 3470),
    ("arc-legacy", 3540),
    ("arc-junction", 3596),
    ("arc-boundary", 3649),
    ("arc-holes", 3721),
    ("arc-terrace", 3804),
    ("arc-scope-terrace", 3919),
    ("arc-across", 3981),
    ("arc-across-edit", 4061),
    ("arc-across-copy", 4150),
    ("follow-arc", 4268),
    ("revolve", 4317),
    ("sphere", 4388),
    ("torus", 4459),
    ("equator", 4510),
    ("crossed-circles", 4581),
    ("wire-sphere", 4671),
    ("circle-parts", 4711),
    ("circle-rejoin", 4766),
    ("circle-pull", 4829),
    ("angled-sphere", 4919),
    ("follow-panel", 4983),
    ("follow-bend", 5050),
    ("mixed-preview", 5093),
    ("section-motion", 5148),
    ("box-motion", 5211),
    ("section-menu", 5312),
    ("section-style", 5361),
    ("section-defaults", 5406),
    ("box-switch", 5458),
    ("joined-line-values", 5492),
    ("division-values", 5542),
    ("trace-soft", 5596),
    ("family-division", 5653),
    ("line-continue", 5703),
    ("scale-values", 5752),
    ("layer-hatch", 5928),
    ("brick-size", 6044),
    ("wall-brick", 6102),
    ("brick-joints", 6223),
    ("brick-bonds", 6324),
    ("brick-english", 6438),
    ("brick-mixed", 6525),
    ("copy-values", 6598),
    ("motion-values", 6656),
    ("child-values", 6715),
    ("multi-values", 6787),
    ("aid-values", 6855),
    ("annotation-values", 6912),
    ("pane-fit", 6956),
    ("brick-honeycomb", 7027),
    ("brick-block", 7106),
    ("brick-aac", 7185),
    ("brick-hollow", 7264),
    ("brick-perforated", 7343),
    ("brick-precast", 7422),
    ("hinge", 7455),
    ("hinge-continue", 7505),
    ("weld-values", 7538),
    ("weld-turn", 7576),
    ("scale-instance", 7625),
    ("paper-hatch", 7675),
    ("aggregate-hatch", 7725),
    ("stone-hatch", 7775),
    ("grain-hatch", 7825),
    ("band-hatch", 7875),
    ("paving-hatch", 7925),
    ("landscape-hatch", 7975),
    ("model-hatch", 8025),
    ("timber-hatch", 8075),
    ("calculation", 8130),
    ("pat-import", 8188),
    ("layer-lines", 8223),
    ("lin-import", 8273),
    ("model-lines", 8304),
    ("line-color", 8352),
    ("line-text", 8406),
    ("line-remove", 8466),
    ("layer-rows", 8524),
    ("layer-isolation", 8603),
    ("layer-order", 8652),
    ("layer-rename", 8703),
    ("layer-active", 8749),
    ("guide-array", 8784),
    ("weld-selection", 8820),
    ("weld-bridge", 8856),
    ("weld-reverse", 8892),
    ("weld-scope", 8942),
    ("weld-family", 8992),
    ("weld-paste", 9046),
    ("move-base", 9084),
    ("move-coordinates", 9146),
    ("motion-coordinates", 9204),
    ("move-turn", 9239),
    ("child-turn", 9276),
    ("direct-turn", 9305),
    ("family-turn", 9336),
    ("zoom-lens", 9362),
    ("focus-return", 9378),
    ("fold-move", 9416),
    ("fold-box", 9446),
    ("fold-turn", 9478),
    ("turn-flat", 9510),
    ("sequence", 9537),
    ("weld-multi", 9573),
    ("guide-weld", 9609),
    ("guide-group", 9651),
    ("guide-scale", 9706),
    ("nested-review", 9753),
    ("mixed-review", 9798),
    ("weld-group", 9841),
    ("aid-weld", 9909),
    ("oblique-child", 9946),
    ("transfer-child", 9984),
    ("transfer-curves", 10022),
    ("transfer-twin", 10055),
    ("cut-curves", 10100),
    ("wrap-curves", 10127),
    ("loose-rims", 10166),
    ("owner-rims", 10192),
    ("nested-rims", 10218),
    ("mixed-rims", 10244),
    ("earlier-rims", 10300),
    ("near-panel", 10336),
    ("front-wire", 10366),
    ("tree-move", 10412),
    ("tree-visibility", 10443),
    ("box-extend", 10480),
    ("tree-keys", 10521),
    ("tree-range", 10548),
    ("tree-filter", 10584),
    ("tree-order", 10628),
    ("tree-branch", 10683),
    ("tree-lock", 10720),
    ("tree-isolate", 10767),
    ("tree-flags", 10831),
    ("tree-heading", 10865),
    ("tree-drop", 10929),
    ("tree-instances", 10972),
    ("tree-paint", 11025),
    ("tree-layer", 11101),
    ("tree-child", 11175),
    ("library", 11208),
    ("library-insert", 11242),
    ("library-unique", 11269),
    ("library-hidden", 11298),
    ("library-replace", 11332),
    ("library-kept", 11374),
    ("library-rims", 11410),
    ("library-nested", 11458),
    ("library-starter", 11486),
    ("parts-panel", 11539),
    ("split-parts", 11575),
    ("part-skins", 11615),
    ("brick-scale", 11681),
    ("pointer-return", 11697),
    ("leader-ime", 11758),
    ("solid-text", 11810),
    ("terrain-brush", 11897),
    ("site-trace", 11959),
    ("terrain-contour", 12063),
    ("terrain-build", 12177),
    ("paint-sample", 12216),
    ("texture-pins", 12277),
    ("reference-image", 12338),
    ("solid-mixed", 12402),
    ("reference-opacity", 12523),
    ("reference-move", 12624),
    ("reference-size", 12745),
    ("reference-turn", 12876),
    ("reference-scale", 13006),
    ("reference-lock", 13120),
    ("reference-explode", 13240),
    ("reference-remove", 13373),
    ("reference-group", 13507),
    ("reference-multi", 13657),
    ("reference-review", 13789),
    ("face-me", 13860),
    ("scale-figure", 13947),
    ("model-insert", 13991),
    ("model-file", 14031),
    ("model-legacy", 14071),
    ("model-picture", 14111),
    ("library-bench", 14174),
    ("library-bench-unique", 14243),
    ("model-legacy-paint", 14283),
    ("selection-boundary", 14340),
    ("library-bench-nested", 14412),
    ("selection-nested-boundary", 14452),
    ("group-feedback", 14509),
    ("selection-endpoint", 14541),
    ("library-replace-selection", 14621),
    ("mixed-unique", 14651),
    ("terrain-explode", 14713),
    ("solid-explode", 14782),
    ("group-undo-move", 14810),
    ("group-explode-selection", 14838),
    ("component-undo-selection", 14872),
    ("delete-undo-face", 14897),
    ("delete-undo-edge", 14922),
    ("weld-history", 14962),
    ("guide-history-array", 14996),
    ("guide-history-weld", 15030),
    ("guide-history-delete", 15064),
    ("guide-group-history", 15096),
    ("guide-component-history", 15128),
    ("guide-clipboard-copy", 15162),
    ("guide-clipboard-cut", 15207),
    ("group-delete-history", 15267),
    ("instance-cut-history", 15327),
    ("child-copy-history", 15374),
    ("child-turn-history", 15421),
    ("child-mixed-history", 15477),
    ("solid-copy", 15558),
    ("solid-turn", 15639),
    ("solid-clipboard", 15720),
    ("hover-delete", 15751),
    ("hover-delete-priority", 15782),
    ("hover-delete-group", 15842),
    ("solid-cut", 15923),
    ("solid-delete", 15977),
    ("terrain-copy", 16096),
    ("terrain-cut", 16199),
    ("terrain-delete", 16278),
    ("solid-transfer", 16364),
    ("solid-insert", 16450),
    ("terrain-transfer", 16569),
    ("terrain-insert", 16688),
    ("annotation-clipboard-copy", 16746),
    ("annotation-clipboard-cut", 16815),
    ("annotation-group-history", 16862),
    ("annotation-component-history", 16918),
    ("annotation-move-copy", 16978),
    ("annotation-move-array", 17060),
    ("annotation-rotate-copy", 17161),
    ("annotation-rotate-array", 17284),
    ("annotation-explode-history", 17354),
    ("annotation-explode-separated", 17435),
    ("annotation-unique-history", 17503),
    ("annotation-unique-vertex", 17577),
    ("mixed-replace", 17660),
    ("selection-layer", 17753),
    ("mixed-layer", 17854),
    ("reference-layer", 17948),
    ("section-layer", 18040),
    ("layer-membership", 18129),
    ("member-layer", 18203),
    ("qt-sections", 18230),
    ("layer-folders", 18318),
    ("layer-filter", 18442),
    ("layer-print", 18548),
    ("layer-template", 18619),
    ("layer-new-hidden", 18700),
    ("layer-merge", 18807),
    ("layer-bricks", 18898),
    ("layer-brick-project", 18993),
    ("layer-opacity", 19064),
    ("layer-pens", 19184),
    ("layer-legend", 19289),
    ("selection-copy-endpoint", 19346),
    ("endpoint-group", 19386),
    ("member-component", 19448),
    ("member-unique", 19524),
    ("selection-feedback", 19571),
    ("transform-context", 19643),
    ("member-unique-mixed", 19690),
    ("member-unique-many", 19734),
    ("enter-mixed", 19784),
    ("explode-mixed", 19825),
    ("unlock-context", 19875),
    ("lock-mixed", 19912),
    ("align-face", 19971),
    ("soften-faces", 20026),
    ("show-edge", 20084),
    ("explode-many", 20136),
    ("unique-container", 20187),
    ("explode-complete", 20245),
    ("fit-reference", 20307),
    ("cut-corner", 20349),
    ("member-corner", 20394),
    ("rotated-values", 20437),
    ("rotated-front", 20478),
    ("rotated-inset", 20529),
    ("rotated-scope", 20591),
    ("rotated-lock", 20622),
    ("rotated-border", 20668),
    ("rotated-axes", 20724),
    ("rotated-placed", 20756),
    ("rotated-alt", 20799),
    ("mixed-many", 20833),
    ("mixed-corner", 20867),
    ("mixed-instance", 20914),
    ("mixed-families", 20961),
    ("mixed-nested", 21016),
    ("unique-shell", 21052),
    ("release-shell", 21105),
    ("wrap-shell", 21156),
    ("release-copy", 21224),
    ("cabinet-task", 21288),
    ("plate-task", 21334),
    ("array-task", 21435),
    ("furniture-task", 21530),
    ("roof-task", 21613),
    ("appearance", ui_states::START),
    ("ui-states", ui_states::END),
];

// Only these portions of the clipboard fixture start at an isolated project.
const CLIPBOARD_PARTS: &[(&str, Range<u16>)] = &[
    ("clipboard-root-paste", 112..138),
    ("clipboard-member-rotation", 567..657),
    ("clipboard-linked-wrapper", 916..963),
    ("clipboard-child-wrap", 963..986),
];

// Each of these runs its own state machine after the numbered frames.
const AFTER_PHASES: &[&str] = &[
    "rotation",
    "inset",
    "window",
    "room",
    "guide-room",
    "modeling",
];

#[derive(Clone)]
pub(super) struct Suites(pub(super) Vec<String>);

impl Suites {
    pub(super) fn requested() -> Result<Self, Error> {
        match std::env::var_os("FORMO_QA_SUITES") {
            Some(raw) => Self::parse(&raw.to_string_lossy()),
            None => Ok(Self(Vec::new())),
        }
    }

    fn parse(raw: &str) -> Result<Self, Error> {
        let mut names = Vec::new();
        for name in raw.split(',').map(str::trim) {
            if !PHASE_ENDS.iter().any(|&(s, _)| s == name)
                && !CLIPBOARD_PARTS.iter().any(|(s, _)| *s == name)
                && !AFTER_PHASES.contains(&name)
            {
                return Err(Error::other("Unknown FORMO_QA_SUITES entry"));
            }
            names.push(name.to_owned());
        }
        Ok(Self(names))
    }

    pub(super) fn includes(&self, name: &str) -> bool {
        self.0.is_empty() || self.0.iter().any(|s| s == name)
    }

    pub(super) fn at(&self, phase: u16) -> (&'static str, Range<u16>) {
        let index = PHASE_ENDS.partition_point(|&(_, end)| end <= phase);
        let (name, end) = PHASE_ENDS[index];
        if index == 0 {
            // A full run or an explicit clipboard request includes every part once.
            if !self.includes(name) {
                for (part, range) in CLIPBOARD_PARTS {
                    if phase < range.end && self.includes(part) {
                        return (part, range.clone());
                    }
                }
            }
            return (name, 0..end);
        }
        (name, PHASE_ENDS[index - 1].1..end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replay_schedule_has_unique_selectors_and_contiguous_frames() {
        let full = Suites(Vec::new());
        let mut names = std::collections::HashSet::new();
        let mut start = 0;
        for &(name, end) in PHASE_ENDS {
            assert!(names.insert(name) && start < end, "{name}");
            let selected = Suites::parse(name).unwrap();
            for phase in [start, end - 1] {
                assert_eq!(full.at(phase), (name, start..end));
                assert_eq!(selected.at(phase), full.at(phase));
            }
            start = end;
        }
        assert_eq!(start, ui_states::END);
        for &name in AFTER_PHASES {
            assert!(names.insert(name));
            assert!(Suites::parse(name).unwrap().includes(name));
        }
        let mut previous = 0;
        for (name, range) in CLIPBOARD_PARTS {
            assert!(names.insert(name));
            assert!(previous <= range.start && !range.is_empty() && range.end <= PHASE_ENDS[0].1);
            assert_eq!(Suites::parse(name).unwrap().at(0), (*name, range.clone()));
            previous = range.end;
        }
        for input in ["", "missing", "room,", ",clipboard", "room, wrong"] {
            assert!(Suites::parse(input).is_err(), "{input}");
        }
    }

    #[test]
    fn replay_clipboard_parts_follow_frame_order_without_repeating_the_full_suite() {
        let parts = Suites::parse("clipboard-child-wrap, clipboard-root-paste").unwrap();
        assert_eq!(parts.at(0), ("clipboard-root-paste", 112..138));
        assert_eq!(parts.at(137), parts.at(0));
        assert_eq!(parts.at(138), ("clipboard-child-wrap", 963..986));
        assert!(!parts.includes(parts.at(986).0));
        let full = Suites::parse("clipboard-root-paste, clipboard").unwrap();
        assert_eq!(full.at(112), ("clipboard", 0..1130));
    }
}
