// SPDX-License-Identifier: GPL-3.0-or-later
//! Match the JSON identity already used by FM dimension anchors. Directed
//! edge addresses refer to the stored definition, never a render vertex.
use super::ifc_ids;
use uuid::Uuid;

// FM stores Python JSON numbers. Reuse serde_json's shortest round-trip
// digits, including signed zero, but use a two-digit exponent below 1e-4.
fn coordinate(value: f64) -> Option<String> {
    let raw = serde_json::Number::from_f64(value)?.to_string();
    if let Some((digits, power)) = raw.split_once('e') {
        let exp = power.parse::<i32>().ok()?;
        return Some(format!("{digits}e{exp:+03}"));
    }
    if value == 0. || value.abs() >= 1e-4 {
        return Some(raw);
    }
    let fraction = raw.split_once('.')?.1;
    let digits = fraction.trim_start_matches('0');
    let exp = fraction.len() - digits.len() + 1;
    let mut base = digits.to_owned();
    if base.len() > 1 {
        base.insert(1, '.');
    }
    if value < 0. {
        base.insert(0, '-');
    }
    Some(format!("{base}e-{exp:02}"))
}

pub(crate) fn stamp<P: serde::Serialize + ?Sized>(
    namespace: Uuid,
    endpoint: &str,
    path: &P,
    (proto, edge, end): (Option<usize>, usize, u8),
    local: [f64; 3],
) -> Option<String> {
    const TAG: &str = "formo.dimension.anchor.v1";
    let mut head = serde_json::to_string(&(TAG, endpoint, path, proto, edge, end)).ok()?;
    // Historical workbench placement IDs may contain arbitrary Unicode.
    // Python's ensure_ascii escapes DEL and uses surrogate pairs above U+FFFF.
    if head.bytes().any(|b| b >= 0x7f) {
        use std::fmt::Write;
        let mut escaped = String::with_capacity(head.len());
        for unit in head.encode_utf16() {
            if unit < 0x7f {
                escaped.push(unit as u8 as char);
            } else {
                write!(escaped, "\\u{unit:04x}").ok()?;
            }
        }
        head = escaped;
    }
    let head = head.strip_suffix(']')?;
    let [x, y, z] = local.map(coordinate);
    let key = format!("{head},[{},{},{}]]", x?, y?, z?);
    Some(ifc_ids::stable(namespace, &key))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signed_zero_and_exponent_boundaries_follow_the_saved_identity() {
        let namespace = Uuid::from_u128(0xaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa);
        let groups = ["bbbbbbbbbbbbbbbb".to_owned()];
        assert_eq!(
            stamp(namespace, "a", &groups, (Some(0), 0, 0), [1., 2., -0.]).as_deref(),
            Some("1Z5oH3DzLM0PJthyiVOF$M")
        );
        let key = r#"["formo.dimension.anchor.v1","b",["bbbbbbbbbbbbbbbb"],1,4,1,[1e-05,-1.2345e-08,1e+16]]"#;
        let local = [1e-5, -1.2345e-8, 1e16];
        assert_eq!(
            stamp(namespace, "b", &groups, (Some(1), 4, 1), local),
            Some(ifc_ids::stable(namespace, key))
        );
        let nonfinite = [1., 2., f64::INFINITY];
        assert!(stamp(namespace, "a", &groups, (Some(0), 0, 0), nonfinite).is_none());
    }
}
