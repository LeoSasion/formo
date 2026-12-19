// SPDX-License-Identifier: GPL-3.0-or-later
//! Verify a workbench document against the canonical model encoding.
//! Serde parses the input, including every mesh coordinate and attribute.
//! Walk only the trusted encoder output with the existing span scanner. Keep
//! one object's field offsets at a time, never a second JSON tree of the mesh.
use super::{skip_string, skip_value, ws};
use serde::de::{DeserializeSeed, Deserializer, Error, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde::Deserialize;
use std::{borrow::Cow, fmt};

// The encoder writes most keys and IDs verbatim. Borrow these on both
// sides, falling back to the decoded spelling for escaped plugin keys.
#[derive(Deserialize)]
struct Text<'a>(#[serde(borrow)] Cow<'a, str>);

pub(crate) fn equivalent(input: &[u8], encoded: &[u8]) -> bool {
    let mut parser = serde_json::Deserializer::from_slice(input);
    Expected(encoded).deserialize(&mut parser).is_ok() && parser.end().is_ok()
}

#[derive(Clone, Copy)]
struct Expected<'a>(&'a [u8]);

impl<'de> DeserializeSeed<'de> for Expected<'_> {
    type Value = ();
    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        deserializer.deserialize_any(self)
    }
}

fn mismatch<E: Error>() -> E {
    E::custom("input differs from supported document")
}

fn require<E: Error>(ok: bool) -> Result<(), E> {
    ok.then_some(()).ok_or_else(mismatch)
}

impl<'de> Visitor<'de> for Expected<'_> {
    type Value = ();

    fn expecting(&self, fmt: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt.write_str("a lossless FORMO document")
    }

    fn visit_bool<E: Error>(self, value: bool) -> Result<(), E> {
        require(if value {
            self.0 == b"true"
        } else {
            self.0 == b"false"
        })
    }

    fn visit_unit<E: Error>(self) -> Result<(), E> {
        require(self.0 == b"null")
    }

    fn visit_str<E: Error>(self, value: &str) -> Result<(), E> {
        require(serde_json::from_slice::<Text<'_>>(self.0).is_ok_and(|s| s.0 == value))
    }

    // The two encoders write matrix entries as 1 and 1.0 respectively.
    // Compare exactly at document precision, never with a tolerance.
    fn visit_u64<E: Error>(self, value: u64) -> Result<(), E> {
        require(value <= 9_007_199_254_740_991)?;
        self.visit_f64(value as f64)
    }

    fn visit_i64<E: Error>(self, value: i64) -> Result<(), E> {
        require(value.unsigned_abs() <= 9_007_199_254_740_991)?;
        self.visit_f64(value as f64)
    }

    fn visit_f64<E: Error>(self, value: f64) -> Result<(), E> {
        require(serde_json::from_slice::<f64>(self.0).is_ok_and(|n| n == value))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut rows: A) -> Result<(), A::Error> {
        let d = self.0;
        require(d.first() == Some(&b'['))?;
        let mut i = ws(d, 1);
        while d[i] != b']' {
            let end = skip_value(d, i).map_err(|_| mismatch())?;
            rows.next_element_seed(Expected(&d[i..end]))?
                .ok_or_else(mismatch)?;
            i = ws(d, end);
            if d[i] == b',' {
                i = ws(d, i + 1);
            }
        }
        require(rows.next_element::<IgnoredAny>()?.is_none())
    }

    fn visit_map<A: MapAccess<'de>>(self, mut input: A) -> Result<(), A::Error> {
        let d = self.0;
        require(d.first() == Some(&b'{'))?;
        let mut fields = std::collections::BTreeMap::new();
        let mut i = ws(d, 1);
        while d[i] != b'}' {
            let key_end = skip_string(d, i).map_err(|_| mismatch())?;
            let Text(key) = serde_json::from_slice(&d[i..key_end]).map_err(|_| mismatch())?;
            let start = ws(d, ws(d, key_end) + 1);
            let end = skip_value(d, start).map_err(|_| mismatch())?;
            fields.insert(key, Expected(&d[start..end]));
            i = ws(d, end);
            if d[i] == b',' {
                i = ws(d, i + 1);
            }
        }
        // Consuming each key exactly once detects duplicates even in
        // extension dictionaries or a face with escaped JSON member names.
        while let Some(Text(key)) = input.next_key()? {
            input.next_value_seed(fields.remove(key.as_ref()).ok_or_else(mismatch)?)?;
        }
        require(fields.is_empty())
    }
}
