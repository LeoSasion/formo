// SPDX-License-Identifier: GPL-3.0-or-later
//! Project masonry sizes in real millimetres. The same six keys are used by
//! layer templates and FM. Keep project defaults separate from layer overrides.
use super::{BrickSize, HatchPattern, LayerHatch};
use serde::{de, ser::SerializeMap, Deserialize, Deserializer, Serialize, Serializer};

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Piece {
    Brick,
    Hollow,
    Perforated,
    Cored,
    Block,
    Aac,
}

const PIECES: [Piece; 6] = [
    Piece::Brick,
    Piece::Hollow,
    Piece::Perforated,
    Piece::Cored,
    Piece::Block,
    Piece::Aac,
];

impl HatchPattern {
    fn brick_piece(self) -> Option<Piece> {
        Some(match self {
            HatchPattern::HollowBrick => Piece::Hollow,
            HatchPattern::PerforatedBlock => Piece::Perforated,
            HatchPattern::ConcreteBrick => Piece::Cored,
            HatchPattern::Block => Piece::Block,
            HatchPattern::AacBlock => Piece::Aac,
            p if p.is_brick() => Piece::Brick,
            _ => return None,
        })
    }

    /// Preserve a layer size across changes of bond within one family.
    pub fn same_brick_kind(self, other: Self) -> bool {
        self.brick_piece()
            .is_some_and(|piece| other.brick_piece() == Some(piece))
    }
}

/// A missing size means to use the built-in size for that family.
/// A missing family in a template leaves the existing project value intact.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BrickLibrary([Option<BrickSize>; PIECES.len()]);

fn checked_piece(dims: [f64; 5]) -> Option<BrickSize> {
    // Qt collapses nearly equal joints. Never discard a real distinction.
    if dims[3] != dims[4] && (dims[3] - dims[4]).abs() < 1e-9 {
        return None;
    }
    BrickSize::checked(dims)
}

impl BrickLibrary {
    pub fn is_empty(&self) -> bool {
        self.0.iter().all(Option::is_none)
    }

    pub fn get(&self, pattern: HatchPattern) -> Option<BrickSize> {
        let piece = pattern.brick_piece()?;
        // Qt rounds the two joints separately when writing a file. They
        // can coincide in a five-value record. Keep that representation on
        // disk but use a common joint for drawing and editing.
        BrickSize::checked(self.0[piece as usize]?.dimensions())
    }

    /// The built-in size releases the project override. Accept no size
    /// that Qt would round to a different joint arrangement.
    pub fn with_size(&self, pattern: HatchPattern, size: BrickSize) -> Option<Self> {
        let piece = pattern.brick_piece()? as usize;
        let dims = size.dimensions();
        let size = checked_piece(dims)?;
        let mut next = *self;
        next.0[piece] = if size == pattern.default_brick_size() {
            None
        } else if self.get(pattern) == Some(size) {
            self.0[piece]
        } else {
            Some(size)
        };
        Some(next)
    }

    pub fn merged(&self, incoming: &Self) -> Self {
        Self(std::array::from_fn(|i| match (self.0[i], incoming.0[i]) {
            (Some(old), Some(new)) if old.dimensions() == new.dimensions() => Some(old),
            (prior, supplied) => supplied.or(prior),
        }))
    }

    /// Resolve an ephemeral drawing or preview. Store the original hatch
    /// so subsequent project changes still reach inheriting layers.
    pub fn resolve(&self, mut hatch: LayerHatch) -> LayerHatch {
        if hatch.brick_mm.is_none() {
            hatch.brick_mm = self.get(hatch.pattern);
        }
        hatch
    }
}

impl Serialize for BrickLibrary {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.iter().flatten().count()))?;
        for kind in PIECES {
            if let Some(size) = self.0[kind as usize] {
                map.serialize_entry(&kind, &size)?;
            }
        }
        map.end()
    }
}

impl<'de> Deserialize<'de> for BrickLibrary {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Library;
        impl<'de> de::Visitor<'de> for Library {
            type Value = BrickLibrary;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a map of masonry families to brick sizes in millimetres")
            }

            fn visit_map<M: de::MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
                use de::Error;
                let mut library = BrickLibrary::default();
                while let Some(kind) = map.next_key::<Piece>()? {
                    let slot = &mut library.0[kind as usize];
                    if slot.is_some() {
                        return Err(M::Error::custom("duplicate masonry family"));
                    }
                    let size = map.next_value::<BrickSize>()?;
                    let dims = size.dimensions();
                    if checked_piece(dims).is_none() {
                        return Err(M::Error::custom("invalid masonry size"));
                    }
                    *slot = Some(size);
                }
                Ok(library)
            }
        }
        deserializer.deserialize_map(Library)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{from_str, from_value, json, to_value};

    #[test]
    fn only_the_six_families_are_accepted_and_bonds_share_one_key() {
        use HatchPattern::*;
        let values = json!({
            "brick":[216,102.5,69.125,9,10], "hollow":[252,120,170,7],
            "perforated":[255,120,190,11], "cored":[258,120,60,10],
            "block":[392,140,190,8], "aac":[590,150,200,3]
        });
        let lib: BrickLibrary = from_value(values.clone()).unwrap();
        assert_eq!(
            from_value::<BrickLibrary>(to_value(lib).unwrap()).unwrap(),
            lib
        );
        for bond in [
            Brick,
            BrickHeader,
            BrickOnEdge,
            BrickRowlock,
            BrickBond,
            BrickAuto,
            BrickCross,
            BrickOneHalf,
            BrickFlemish,
            BrickDutch,
            BrickHoneycomb,
        ] {
            assert!(bond.same_brick_kind(Brick));
            assert_eq!(
                lib.get(bond).unwrap().dimensions(),
                [216., 102.5, 69.125, 9., 10.]
            );
        }
        for (p, l) in [
            (Block, 392.),
            (AacBlock, 590.),
            (HollowBrick, 252.),
            (PerforatedBlock, 255.),
            (ConcreteBrick, 258.),
        ] {
            assert!(!p.same_brick_kind(Brick));
            assert!(p.same_brick_kind(p));
            assert_eq!(lib.get(p).unwrap().dimensions()[0], l);
        }
        for p in [Pat, Solid, Diagonal, FireBrick, Tile, Concrete] {
            assert!(!p.same_brick_kind(p));
            assert_eq!(lib.get(p), None);
        }
        let changed = lib.merged(&from_value(json!({"brick":[245,106,60,5,5]})).unwrap());
        assert_eq!(changed.get(Block), lib.get(Block));
        assert_eq!(
            changed.get(Brick),
            Some(BrickSize::Common([245., 106., 60., 5.]))
        );
        let short = from_value(json!({"brick":[245,106,60,5]})).unwrap();
        assert_eq!(changed.merged(&short), changed);
        assert_eq!(
            to_value(changed).unwrap()["brick"]
                .as_array()
                .unwrap()
                .len(),
            5
        );
        let row: LayerHatch = from_value(json!({"pattern":"brick_header"})).unwrap();
        let resolved = lib.resolve(row);
        assert_eq!(row.brick_mm, None);
        assert_eq!(changed.resolve(resolved), resolved);
        assert_ne!(changed.resolve(row), resolved);
    }

    #[test]
    fn invalid_sizes_and_repeated_keys_are_never_silently_repaired() {
        for bad in [
            r#"{"brick":[200,100,80,8],"brick":[201,100,80,8]}"#,
            r#"{"block":null}"#,
            r#"{"unknown":[200,100,80,8]}"#,
            "[]",
            "true",
            "null",
            r#"{"aac":[600,100,100,9,9.0000000001]}"#,
            r#"{"brick":[100,101,80,8]}"#,
            r#"{"brick":[200,100,80,41]}"#,
            r#"{"brick":[200,100,80,8,-0.1]}"#,
            r#"{"brick":[200,100,80,true]}"#,
        ] {
            assert!(from_str::<BrickLibrary>(bad).is_err(), "{bad}");
        }
    }
}
