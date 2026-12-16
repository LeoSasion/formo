// SPDX-License-Identifier: GPL-3.0-or-later
//! IFC uses a custom alphabet and 22 characters for the entire big-endian UUID.
#![forbid(unsafe_code)]

use uuid::Uuid;

pub fn compressed(id: Uuid) -> String {
    const CHARS: &[u8; 64] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz_$";
    let n = id.as_u128();
    let mut out = String::with_capacity(22);
    for i in (0..22).rev() {
        out.push(CHARS[((n >> (i * 6)) & 63u128) as usize] as char);
    }
    out
}

pub fn stable(namespace: Uuid, key: &str) -> String {
    compressed(Uuid::new_v5(&namespace, key.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn big_endian_and_custom_alphabet() {
        assert_eq!(compressed(Uuid::nil()), "0000000000000000000000");
        assert_eq!(compressed(Uuid::max()), "3$$$$$$$$$$$$$$$$$$$$$");
        assert_eq!(
            stable(Uuid::NAMESPACE_DNS, "example.org"),
            "2gq3Q1YsDJ18dWZAZqb66r"
        );
    }
}
