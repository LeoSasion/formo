// SPDX-License-Identifier: GPL-3.0-or-later
//! Parse command envelopes without silently replacing an earlier field.
//! A generic JSON map would lose repeated keys before schema validation.
use super::{Failure, MAX_REQUEST_BYTES};
use serde::de::{Deserialize, Deserializer, Error, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Number, Value};
use std::fmt;

/// Includes plugin arguments and the JSON-RPC envelope, not just the steps.
/// Callers that already received a checked value can deserialize it directly.
pub fn read_message(bytes: &[u8]) -> Result<Value, Failure> {
    if bytes.len() > MAX_REQUEST_BYTES {
        return Err(Failure::new("limit", "The model request exceeds 1 MiB."));
    }
    serde_json::from_slice::<Unique>(bytes)
        .map(|message| message.0)
        .map_err(|error| Failure::new("invalid_request", &error.to_string()))
}

struct Unique(Value);
struct Message;

impl<'de> Deserialize<'de> for Unique {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_any(Message).map(Unique)
    }
}

impl<'de> Visitor<'de> for Message {
    type Value = Value;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON message with distinct keys")
    }
    fn visit_unit<E>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }
    fn visit_bool<E>(self, v: bool) -> Result<Value, E> {
        Ok(v.into())
    }
    fn visit_i64<E>(self, v: i64) -> Result<Value, E> {
        Ok(v.into())
    }
    fn visit_u64<E>(self, v: u64) -> Result<Value, E> {
        Ok(v.into())
    }
    fn visit_f64<E: Error>(self, v: f64) -> Result<Value, E> {
        Number::from_f64(v)
            .map(Value::Number)
            .ok_or_else(|| E::custom("Expected a finite number."))
    }
    fn visit_str<E>(self, v: &str) -> Result<Value, E> {
        Ok(v.into())
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Value, A::Error> {
        let mut items = Vec::new();
        while let Some(Unique(v)) = seq.next_element()? {
            items.push(v);
        }
        Ok(Value::Array(items))
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
        let mut object = Map::new();
        while let Some(key) = map.next_key::<String>()? {
            if object.contains_key(&key) {
                return Err(A::Error::custom("Repeated JSON key. Use each field once."));
            }
            let Unique(v) = map.next_value()?;
            object.insert(key, v);
        }
        Ok(Value::Object(object))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinct_keys_after_json_unescaping_in_every_object() {
        for input in [
            r#"{"action":"preview","act\u0069on":"apply"}"#,
            r#"{"base":"old","base":"new"}"#,
            r#"{"operation_id":null,"operation_id":"another"}"#,
            r#"{"steps":[{"target":{"id":"first","id":"second"}}]}"#,
            r#"{"params":{"arguments":{"height_mm":1,"height_mm":2}}}"#,
            r#"{"plugin":"first","plugin":"second"}"#,
        ] {
            let err = read_message(input.as_bytes()).unwrap_err();
            assert_eq!(err.code, "invalid_request");
            assert!(err.message.starts_with("Repeated JSON key"));
        }
        let data = r#"{"值":[null,true,false,"Å",{"a":-9223372036854775808},{"a":18446744073709551615},-0.0,1.7923475681264766e-7]}"#.as_bytes();
        assert_eq!(
            read_message(data).unwrap(),
            serde_json::from_slice::<Value>(data).unwrap()
        );
        assert!(read_message(br#"{} {}"#).is_err());
        assert_eq!(
            read_message(&vec![b' '; MAX_REQUEST_BYTES + 1])
                .unwrap_err()
                .code,
            "limit"
        );
    }
}
