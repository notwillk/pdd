//! The hashes in IDs. How they are written is specified in
//! `bootstrap/specification/ids/`.

use std::fmt;

use sha2::{Digest, Sha256};
use twox_hash::XxHash3_64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Algorithm {
    Xxh3_64,
    Sha256,
}

/// A hash as it is written in an ID, such as `xxh3-64=LQaABTjTlMI`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hash {
    algorithm: Algorithm,
    value: String,
}

impl Hash {
    /// The error says what is wrong with `text`.
    pub fn parse(text: &str) -> Result<Hash, String> {
        let (name, value) = text
            .split_once('=')
            .ok_or("the hash is not `<algorithm>=<hash>`")?;
        let (algorithm, is_valid, format) = match name {
            "xxh3-64" => (
                Algorithm::Xxh3_64,
                is_base64url_u64(value),
                "11 Base64URL characters for 8 bytes",
            ),
            "sha256" => (
                Algorithm::Sha256,
                value.len() == 64
                    && value
                        .bytes()
                        .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
                "64 lowercase hex digits",
            ),
            _ => return Err(format!("unknown hash algorithm `{name}`")),
        };
        if !is_valid {
            return Err(format!("the `{name}` hash is not {format}"));
        }
        Ok(Hash {
            algorithm,
            value: value.to_string(),
        })
    }

    /// The name of the algorithm.
    pub fn algorithm(&self) -> &'static str {
        match self.algorithm {
            Algorithm::Xxh3_64 => "xxh3-64",
            Algorithm::Sha256 => "sha256",
        }
    }

    pub fn value(&self) -> &str {
        &self.value
    }
}

impl fmt::Display for Hash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}={}", self.algorithm(), self.value)
    }
}

/// The hashes of one source, with every algorithm.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hashes {
    xxh3_64: Hash,
    sha256: Hash,
}

impl Hashes {
    pub fn of(source: &[u8]) -> Hashes {
        let sha256 = Sha256::digest(source);
        Hashes {
            xxh3_64: Hash {
                algorithm: Algorithm::Xxh3_64,
                value: base64url_u64(XxHash3_64::oneshot(source)),
            },
            sha256: Hash {
                algorithm: Algorithm::Sha256,
                value: sha256.iter().map(|byte| format!("{byte:02x}")).collect(),
            },
        }
    }

    /// The hash to use unless there is a reason for another.
    pub fn preferred(&self) -> &Hash {
        &self.xxh3_64
    }

    /// The hash with the same algorithm as `other`.
    pub fn like(&self, other: &Hash) -> &Hash {
        match other.algorithm {
            Algorithm::Xxh3_64 => &self.xxh3_64,
            Algorithm::Sha256 => &self.sha256,
        }
    }
}

const BASE64URL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// The bytes of `value` in big-endian order, as Base64URL without padding. That is
/// 10 characters of 6 bits, and one with the last 4 bits and two zeros.
fn base64url_u64(value: u64) -> String {
    let bits = u128::from(value) << 2;
    (0..11)
        .rev()
        .map(|i| char::from(BASE64URL[(bits >> (6 * i)) as usize & 63]))
        .collect()
}

/// Whether `base64url_u64` could have returned `text`.
fn is_base64url_u64(text: &str) -> bool {
    let digit = |b| BASE64URL.iter().position(|&c| c == b);
    text.len() == 11
        && text.bytes().all(|b| digit(b).is_some())
        && text
            .bytes()
            .last()
            .and_then(digit)
            .is_some_and(|last| last % 4 == 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHA256_OF_ABC: &str =
        "sha256=ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    #[test]
    fn hashes_match_the_reference_implementations() {
        // From xxHash's own C code. The lengths use different parts of XXH3.
        for (len, expected) in [
            (0_u32, "LQaABTjTlMI"),
            (1, "iiHXixU4scA"),
            (3, "Xx-m0qOqWjs"),
            (4, "qKm4LIFUKkM"),
            (8, "Z7j2eoDTCKY"),
            (9, "ffFmeY_jdnA"),
            (16, "wJZ_7mdqWDc"),
            (17, "vDB1eNBunZM"),
            (128, "pFYXv-m7iNY"),
            (129, "TKMfayz9mj4"),
            (240, "KBftPN-VR-c"),
            (241, "Avg43UggDug"),
            (1024, "Ts3gmGXDdRE"),
            (1025, "oIsmlL9SlX4"),
            (1100, "HOPyY5pqqrg"),
        ] {
            let source: Vec<u8> = (0..len).map(|i| (i * 167 + 13) as u8).collect();
            let hash = Hashes::of(&source).xxh3_64.to_string();
            assert_eq!(hash, format!("xxh3-64={expected}"), "{len} bytes");
        }
        let abc = Hashes::of(b"abc");
        assert_eq!(abc.xxh3_64.to_string(), "xxh3-64=eK9flIkvOVA");
        assert_eq!(abc.sha256.to_string(), SHA256_OF_ABC);
    }

    #[test]
    fn base64url_has_one_spelling_for_each_value() {
        assert_eq!(base64url_u64(0), "AAAAAAAAAAA");
        assert_eq!(base64url_u64(1), "AAAAAAAAAAE");
        assert_eq!(base64url_u64(u64::MAX), "__________8");
        assert_eq!(base64url_u64(0xfb << 56), "-wAAAAAAAAA");
        for last in *BASE64URL {
            let text = format!("AAAAAAAAAA{}", char::from(last));
            let is_canonical = (0..16).any(|value| base64url_u64(value) == text);
            assert_eq!(is_base64url_u64(&text), is_canonical, "{text}");
        }
    }

    #[test]
    fn parses_and_prints_valid_hashes() {
        for text in ["xxh3-64=LQaABTjTlMI", "xxh3-64=-2D_5iLCY3M", SHA256_OF_ABC] {
            assert_eq!(Hash::parse(text).unwrap().to_string(), text);
        }
    }

    #[test]
    fn rejects_invalid_hashes() {
        for text in [
            "",
            "LQaABTjTlMI",
            "=LQaABTjTlMI",
            "XXH3-64=LQaABTjTlMI",
            "xxh3=LQaABTjTlMI",
            "xxh3-64=",
            "xxh3-64=LQaABTjTlM",
            "xxh3-64=LQaABTjTlMI=",
            "xxh3-64=LQaABTjTlMIA",
            // The same bits as `LQaABTjTlMI`, with a spare one set.
            "xxh3-64=LQaABTjTlMJ",
            "xxh3-64=+2D/5iLCY3M",
            "xxh3-64=2d06800538d394c2",
            "xxh3-64=LQaABTjTlMI&sha256=00",
            "xxh3-64=LQaABTjTlé",
            "sha1=a9993e364706816aba3e25717850c26c9cd0d89d",
            "sha256=abc123",
            &SHA256_OF_ABC.replace("ba78", "BA78"),
            &format!("{SHA256_OF_ABC}0"),
        ] {
            assert!(Hash::parse(text).is_err(), "{text}");
        }
    }
}
