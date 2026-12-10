//! Contact codes: `yakluu:` + Crockford base32 of version, public key and checksum.

use data_encoding::{Encoding, Specification};
use std::sync::OnceLock;

const PREFIX: &str = "yakluu:";
const VERSION: u8 = 0x01;
const RAW_LEN: usize = 1 + 32 + 4;

/// A shareable code that identifies a YaKluu user by their public key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContactCode {
    pub key: [u8; 32],
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ContactError {
    #[error("This isn't a YaKluu code")]
    WrongPrefix,
    #[error("This code is incomplete")]
    BadLength,
    #[error("This code looks mistyped")]
    Mistyped,
}

fn crockford() -> &'static Encoding {
    static ENC: OnceLock<Encoding> = OnceLock::new();
    ENC.get_or_init(|| {
        let mut spec = Specification::new();
        spec.symbols.push_str("0123456789abcdefghjkmnpqrstvwxyz");
        // Let the checksum, not padding bits, decide whether the last character is a typo.
        spec.check_trailing_bits = false;
        spec.encoding().expect("valid Crockford spec")
    })
}

fn checksum(version: u8, key: &[u8; 32]) -> u32 {
    let mut h = crc32fast::Hasher::new();
    h.update(&[version]);
    h.update(key);
    h.finalize()
}

impl ContactCode {
    pub fn encode(&self) -> String {
        let mut raw = Vec::with_capacity(RAW_LEN);
        raw.push(VERSION);
        raw.extend_from_slice(&self.key);
        raw.extend_from_slice(&checksum(VERSION, &self.key).to_be_bytes());
        let body = crockford().encode(&raw);
        let grouped: Vec<String> = body
            .as_bytes()
            .chunks(4)
            .map(|c| String::from_utf8_lossy(c).into_owned())
            .collect();
        format!("{PREFIX}{}", grouped.join("-"))
    }

    pub fn parse(s: &str) -> Result<ContactCode, ContactError> {
        let lower = s.trim().to_lowercase();
        let rest = lower
            .strip_prefix(PREFIX)
            .ok_or(ContactError::WrongPrefix)?;
        let body: String = rest
            .chars()
            .filter(|c| *c != '-' && !c.is_whitespace())
            .map(|c| match c {
                'o' => '0',
                'i' | 'l' => '1',
                other => other,
            })
            .collect();
        if body.chars().count() != crockford().encode_len(RAW_LEN) {
            return Err(ContactError::BadLength);
        }
        // Right length but an impossible character: that's a typo.
        let raw = crockford()
            .decode(body.as_bytes())
            .map_err(|_| ContactError::Mistyped)?;
        let version = raw[0];
        let mut key = [0u8; 32];
        key.copy_from_slice(&raw[1..33]);
        let crc = u32::from_be_bytes(raw[33..37].try_into().expect("4 bytes"));
        if version != VERSION || crc != checksum(version, &key) {
            return Err(ContactError::Mistyped);
        }
        Ok(ContactCode { key })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(b: u8) -> [u8; 32] {
        [b; 32]
    }

    #[test]
    fn roundtrip() {
        let c = ContactCode { key: k(7) };
        let s = c.encode();
        assert!(s.starts_with("yakluu:"));
        assert_eq!(ContactCode::parse(&s).unwrap().key, k(7));
    }

    #[test]
    fn tolerant_of_spacing_case_and_dashes() {
        let s = ContactCode { key: k(9) }.encode();
        let messy = format!("  {}\n", s.to_uppercase().replace('-', " "));
        assert_eq!(ContactCode::parse(&messy).unwrap().key, k(9));
        let nodash = s.replace('-', "");
        assert_eq!(ContactCode::parse(&nodash).unwrap().key, k(9));
    }

    #[test]
    fn typo_is_mistyped() {
        let mut s = ContactCode { key: k(3) }.encode();
        let i = s.len() - 3;
        let flipped = if &s[i..i + 1] == "a" { "b" } else { "a" };
        s.replace_range(i..i + 1, flipped);
        assert!(matches!(
            ContactCode::parse(&s),
            Err(ContactError::Mistyped)
        ));
    }

    #[test]
    fn typo_in_last_character_is_mistyped() {
        let s = ContactCode { key: k(3) }.encode();
        for c in "0123456789abcdefghjkmnpqrstvwxyz".chars() {
            let mut t = s.clone();
            if t.ends_with(c) {
                continue;
            }
            t.pop();
            t.push(c);
            // The last character carries 1 data bit and 4 padding bits: a change
            // that only touches padding still decodes to the same person.
            match ContactCode::parse(&t) {
                Err(ContactError::Mistyped) => {}
                Ok(same) if same.key == k(3) => {}
                other => panic!("last char {c} gave {other:?}"),
            }
        }
    }

    #[test]
    fn invalid_character_is_mistyped() {
        let mut s = ContactCode { key: k(3) }.encode();
        let i = s.len() - 7; // inside the second-to-last group, not a dash
        s.replace_range(i..i + 1, "u");
        assert!(matches!(
            ContactCode::parse(&s),
            Err(ContactError::Mistyped)
        ));
    }

    #[test]
    fn wrong_prefix() {
        assert!(matches!(
            ContactCode::parse("hello"),
            Err(ContactError::WrongPrefix)
        ));
    }

    #[test]
    fn truncated() {
        let s = ContactCode { key: k(1) }.encode();
        assert!(matches!(
            ContactCode::parse(&s[..20]),
            Err(ContactError::BadLength)
        ));
    }
}
