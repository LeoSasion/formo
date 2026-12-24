// SPDX-License-Identifier: GPL-3.0-or-later
//! Read-only starter catalog. The original mesh packages stay outside
//! the document until their attributes and topology can be represented.
use super::Component;

pub(super) enum Limit {
    Size,
    Plane,
    TexturedSize,
    TexturedPlane,
}

impl Limit {
    pub(super) fn message(&self, chinese: bool) -> &'static str {
        match (self, chinese) {
            (Self::Size, true) => "仅供预览。模型超过单个网格的容量限制。",
            (Self::Plane, true) => "仅供预览。部分面的顶点不在同一平面上。",
            (Self::TexturedSize, true) => "仅供预览。模型超出容量限制，且需要导入贴图。",
            (Self::TexturedPlane, true) => "仅供预览。模型含非平面多边形和外部贴图。",
            (Self::Size, false) => "Preview only. This model exceeds the mesh size limit.",
            (Self::Plane, false) => "Preview only. Some face vertices are off the face plane.",
            (Self::TexturedSize, false) => {
                "Preview only. This model exceeds size limits and requires texture import."
            }
            (Self::TexturedPlane, false) => {
                "Preview only. This model has nonplanar faces and texture attachments."
            }
        }
    }
}

pub(super) struct Entry {
    pub id: &'static str,
    pub name: [&'static str; 2],
    category: [&'static str; 2],
    pub credit: &'static str,
    pub thumb: &'static [u8],
    pub limit: Limit,
}

macro_rules! card {
    ($id:literal,$en:literal,$zh:literal,$cat:expr,$credit:literal,$limit:ident) => {
        Entry {
            id: $id,
            name: [$en, $zh],
            category: $cat,
            credit: $credit,
            thumb: include_bytes!(concat!(
                "../../../resources/components/thumbs/",
                $id,
                ".png"
            )),
            limit: Limit::$limit,
        }
    };
}

const OUTDOOR: [&str; 2] = ["Outdoor", "户外"];
const VEHICLES: [&str; 2] = ["Vehicles", "车辆"];

// Order and author credits follow components.json and SOURCES.md.
pub(super) static ENTRIES: &[Entry] = &[
    card!(
        "sofa",
        "Sofa",
        "沙发",
        ["Furniture", "家具"],
        "Blend Swap · CC0 1.0",
        Size
    ),
    card!(
        "banco",
        "Bench",
        "长椅",
        OUTDOOR,
        "Kator Legaz · CC BY 4.0",
        Plane
    ),
    card!(
        "fuente",
        "Fountain",
        "喷泉",
        OUTDOOR,
        "Pndrdm & Emmanuel Puybaret · CC BY 4.0",
        TexturedSize
    ),
    card!(
        "arbol",
        "Tree",
        "树",
        OUTDOOR,
        "Ola-Kristian Hoff · Free Art License 1.3",
        Plane
    ),
    card!(
        "abedul",
        "Birch",
        "白桦树",
        OUTDOOR,
        "Ola-Kristian Hoff · Free Art License 1.3",
        TexturedSize
    ),
    card!(
        "chica",
        "Woman",
        "女性",
        ["People", "人物"],
        "Reallusion · CC BY 4.0",
        TexturedSize
    ),
    card!(
        "pickup",
        "Pickup",
        "皮卡",
        VEHICLES,
        "Scopia · CC BY 4.0",
        TexturedPlane
    ),
    card!(
        "suv",
        "SUV",
        "SUV",
        VEHICLES,
        "Scopia · CC BY 4.0",
        TexturedPlane
    ),
];

pub(super) fn catalog() -> Vec<Component> {
    ENTRIES
        .iter()
        .map(|entry| Component {
            id: entry.id.into(),
            name: entry.name[0].into(),
            name_zh: Some(entry.name[1].into()),
            category: entry.category[0].into(),
            category_zh: Some(entry.category[1].into()),
            thumbnail: false,
            instances: Vec::new(),
            insertion: None,
            preview_id: Some(entry.id.into()),
        })
        .collect()
}

#[test]
fn library_starter_catalog_matches_manifest_and_decodes_all_cards() {
    let rows: Vec<serde_json::Value> = serde_json::from_str(include_str!(
        "../../../resources/components/components.json"
    ))
    .unwrap();
    let cards = catalog();
    assert_eq!(cards.len(), rows.len());
    for ((card, row), entry) in cards.iter().zip(rows).zip(ENTRIES) {
        assert_eq!(card.id, row["key"]);
        assert_eq!(card.name, row["name"]);
        assert!(
            card.matches(&card.name(true).to_lowercase())
                && card.matches(&card.category(false).to_lowercase())
        );
        assert!(card.insertion.is_none());
        let image = super::png_thumbnail(entry.thumb.to_vec()).unwrap();
        assert!(image.size[0] > 0 && image.size[1] > 0);
    }
}
