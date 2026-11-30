//! CLI policy-2 preparation input fingerprint, matching the reference
//! `preparationInputFingerprint` at legion-cli 86c115ce.

use sha2::Digest as _;
use std::cmp::Ordering;

/// Printable ASCII in ICU root collation order, letters listed once (case is tertiary).
/// The reference sorts with the CLI host's default `localeCompare`; the source schema does
/// not record that locale, so only this pinned printable-ASCII subset is supported.
const NON_LETTER_ORDER: &[u8] = b" _-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$0123456789";

/// A fingerprint that cannot be recomputed without a collation this host does not pin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnsupportedInputCollation {
    pub path: String,
}

impl std::fmt::Display for UnsupportedInputCollation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Preparation input {} is outside the supported printable-ASCII collation",
            self.path
        )
    }
}

impl std::error::Error for UnsupportedInputCollation {}

fn primary(byte: u8) -> Option<usize> {
    if byte.is_ascii_alphabetic() {
        return Some(NON_LETTER_ORDER.len() + usize::from(byte.to_ascii_lowercase() - b'a'));
    }
    NON_LETTER_ORDER.iter().position(|&known| known == byte)
}

/// ICU root collation of two printable-ASCII strings; `None` outside that subset.
#[must_use]
pub fn reference_collation_cmp(left: &str, right: &str) -> Option<Ordering> {
    let primaries = |value: &str| value.bytes().map(primary).collect::<Option<Vec<_>>>();
    let (left_primary, right_primary) = (primaries(left)?, primaries(right)?);
    Some(left_primary.cmp(&right_primary).then_with(|| {
        let case = |value: &str| {
            value
                .bytes()
                .map(|b| b.is_ascii_uppercase())
                .collect::<Vec<_>>()
        };
        case(left).cmp(&case(right))
    }))
}

/// Fingerprint of the distinct Spec input `(path, digest)` pairs exactly as the reference CLI
/// computes it: lowercase hex SHA-256 of compact `[{"digest","path"}]` JSON.
///
/// # Errors
/// Returns [`UnsupportedInputCollation`] when more than one distinct input exists and a value
/// falls outside the pinned printable-ASCII collation.
pub fn preparation_input_fingerprint<'a>(
    inputs: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Result<String, UnsupportedInputCollation> {
    let mut unique: Vec<(&str, &str)> = Vec::new();
    for input in inputs {
        if !unique.contains(&input) {
            unique.push(input);
        }
    }
    if unique.len() > 1 {
        for (path, digest) in &unique {
            if reference_collation_cmp(path, digest).is_none() {
                return Err(UnsupportedInputCollation {
                    path: (*path).to_owned(),
                });
            }
        }
        unique.sort_by(|a, b| {
            reference_collation_cmp(a.0, b.0)
                .unwrap_or(Ordering::Equal)
                .then_with(|| reference_collation_cmp(a.1, b.1).unwrap_or(Ordering::Equal))
        });
    }
    let entries: Vec<String> = unique
        .iter()
        .map(|(path, digest)| {
            format!(
                "{{\"digest\":{},\"path\":{}}}",
                serde_json::Value::from(*digest),
                serde_json::Value::from(*path)
            )
        })
        .collect();
    let canonical = format!("[{}]", entries.join(","));
    Ok(hex::encode(sha2::Sha256::digest(canonical.as_bytes())))
}
