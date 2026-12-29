// SPDX-License-Identifier: GPL-3.0-or-later
//! Qt layer standards are a sparse layer table, not an FM scene. Only the
//! line types referenced by the standard travel with it. Paper widths use
//! the FM layer fields. Templates do not carry a PAT library.
//! Project masonry sizes travel separately from per-layer overrides.
use super::{fail, fm, fm_input, layer_folders, lin, pat, Result};
use formo_api::{
    BrickLibrary, Failure, Layer, LayerColor, LayerFolder, MAX_LAYER_TEMPLATE_BYTES,
    MAX_OBJECT_EDITS,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

pub(super) struct Template {
    pub(super) layers: Vec<Layer>,
    pub(super) folders: Vec<LayerFolder>,
    pub(super) lines: lin::Styles,
    pub(super) bricks: BrickLibrary,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct File<T> {
    ingetrazo_layers: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    folders: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    folder_parents: Option<BTreeMap<String, String>>,
    layers: T,
    #[serde(skip_serializing_if = "Option::is_none")]
    line_types: Option<lin::Library>,
    #[serde(skip_serializing_if = "Option::is_none")]
    linetype_colors: Option<lin::Colors>,
    #[serde(skip_serializing_if = "Option::is_none")]
    bricks: Option<BrickLibrary>,
}

// A short JSON row expands into many optional style fields. Bound the
// decoded table before reserving memory for an untrusted array.
struct Rows(Vec<fm_input::LayerName>);

impl<'de> Deserialize<'de> for Rows {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct Table;
        impl<'de> serde::de::Visitor<'de> for Table {
            type Value = Rows;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a bounded array of layers")
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> std::result::Result<Rows, A::Error> {
                let mut rows = Vec::new();
                while let Some(row) = seq.next_element()? {
                    if rows.len() == MAX_OBJECT_EDITS {
                        return Err(serde::de::Error::custom("too many template layers"));
                    }
                    rows.push(row);
                }
                Ok(Rows(rows))
            }
        }
        d.deserialize_seq(Table)
    }
}

fn invalid() -> Failure {
    Failure::new(
        "layer_template",
        "Cannot preserve this layer template. Check the version, names, folders and styles.",
    )
}

fn check_size(bytes: usize, count: usize) -> Result<()> {
    if bytes > MAX_LAYER_TEMPLATE_BYTES || count > MAX_OBJECT_EDITS {
        return fail("limit", "Use a layer template up to 4 MiB and 8192 layers.");
    }
    Ok(())
}

// Qt's reader rounds signed line lengths to four decimals and text size to
// three. Colour channels are read at full precision, but an almost opaque
// fourth channel is discarded. Never coerce the native layer to fit.
fn compatible(layers: &[Layer], custom: &lin::Library, colors: &lin::Colors) -> Result<()> {
    lin::validate(custom).map_err(|_| invalid())?;
    if colors.values().any(|&rgb| !lin::valid_color(rgb))
        || custom.values().any(|d| {
            d.pattern
                .iter()
                .any(|&v| (v * 10000.).round() / 10000. != v)
                || d.text_size
                    .is_some_and(|v| (v * 1000.).round() / 1000. != v)
                // Qt filters out nonprinting characters. Be conservative
                // about non-ASCII scalars requiring Unicode escapes.
                || d.text.as_ref().is_some_and(|s| {
                    s.chars()
                        .any(|c| !c.is_ascii() && c.escape_debug().nth(1).is_some())
                })
        })
    {
        return Err(invalid());
    }
    let mut names = HashSet::new();
    let mut used = HashSet::new();
    for l in layers {
        if !names.insert(&l.name)
            || l.pat.is_some()
            || matches!(l.color, Some(LayerColor::Rgba([_, _, _, a])) if a >= 0.99995)
            || l.hatch.is_some_and(|h| !(0.0..360.0).contains(&h.angle))
            // Qt merges almost-equal bed and head joints.
            || matches!(l.hatch.and_then(|h| h.brick_mm),
                Some(formo_api::BrickSize::Separate([_, _, _, a, b])) if (a - b).abs() < 1e-9)
        {
            return Err(invalid());
        }
        if let Some(key) = &l.lin {
            if !custom.contains_key(key) {
                return Err(invalid());
            }
            used.insert(key);
        }
    }
    if layers.is_empty() || used.len() != custom.len() {
        return Err(invalid());
    }
    Ok(())
}

fn encode(file: &File<Vec<fm::LayerName<'_>>>) -> Result<String> {
    let text = serde_json::to_string(file).map_err(|_| invalid())?;
    check_size(text.len(), file.layers.len())?;
    Ok(text)
}

pub(super) fn parse(text: &str) -> Result<Template> {
    check_size(text.len(), 0)?;
    let File {
        ingetrazo_layers,
        folders,
        folder_parents,
        layers: Rows(layers),
        line_types,
        linetype_colors,
        bricks,
    } = serde_json::from_str::<File<Rows>>(text).map_err(|_| invalid())?;
    if ingetrazo_layers != 1
        || folders
            .as_ref()
            .is_some_and(|f| f.len() > layer_folders::MAX_FOLDERS)
        || folder_parents
            .as_ref()
            .is_some_and(|f| f.len() > layer_folders::MAX_FOLDERS)
    {
        return Err(invalid());
    }
    let empty = lin::Styles::default();
    let custom = line_types.as_ref().unwrap_or(&empty.custom);
    let colors = linetype_colors.as_ref().unwrap_or(&empty.colors);
    let patterns = pat::Library::new();
    let qt_opaque = fm_input::qt_opaque(&layers);
    let layers = layers
        .into_iter()
        .map(|row| fm_input::decode_layer(row, custom, &patterns))
        .collect::<Result<Vec<_>>>()
        .map_err(|_| invalid())?;
    compatible(&layers, custom, colors)?;

    // Compare before synthesizing implicit folders. This catches duplicate
    // map keys, nulls, unknown row fields and any lossy normalization.
    let canonical = File {
        ingetrazo_layers,
        folders,
        folder_parents,
        layers: fm::encode_layers(&layers, &qt_opaque),
        line_types,
        linetype_colors,
        bricks,
    };
    if !crate::jsondoc::proof::equivalent(text.as_bytes(), encode(&canonical)?.as_bytes()) {
        return Err(invalid());
    }
    drop(canonical.layers);
    let File {
        folders,
        folder_parents,
        line_types,
        linetype_colors,
        ..
    } = canonical;
    let folders = fm_input::LegacyLayerFolders {
        layer_folders: folders,
        layer_folder_parents: folder_parents,
    }
    .convert(&layers)
    .map_err(|_| invalid())?;
    Ok(Template {
        folders,
        layers,
        bricks: bricks.unwrap_or_default(),
        lines: lin::Styles {
            custom: line_types.unwrap_or_default(),
            colors: linetype_colors.unwrap_or_default(),
        },
    })
}

pub(super) fn export(
    layers: &[Layer],
    folders: &[LayerFolder],
    lines: &lin::Styles,
    bricks: &BrickLibrary,
) -> Result<String> {
    check_size(0, layers.len())?;
    layer_folders::validate(folders, layers).map_err(|_| invalid())?;
    let mut custom = lin::Library::new();
    for key in layers.iter().filter_map(|l| l.lin.as_ref()) {
        let definition = lines.custom.get(key).ok_or_else(invalid)?;
        custom.insert(key.clone(), definition.clone());
    }
    compatible(layers, &custom, &lines.colors)?;
    let parents: BTreeMap<_, _> = folders
        .iter()
        .filter_map(|f| Some((f.name.clone(), f.parent.clone()?)))
        .collect();
    encode(&File {
        ingetrazo_layers: 1,
        folders: Some(folders.iter().map(|f| f.name.clone()).collect()),
        folder_parents: (!parents.is_empty()).then_some(parents),
        layers: fm::encode_layers(layers, &[]),
        line_types: (!custom.is_empty()).then_some(custom),
        linetype_colors: (!lines.colors.is_empty()).then(|| lines.colors.clone()),
        bricks: (!bricks.is_empty()).then_some(*bricks),
    })
}
