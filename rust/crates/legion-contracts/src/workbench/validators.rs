//! Deserialization and path validators for Harness & Loop Workbench wire contracts.

use serde::{Deserialize, Deserializer, de};

const WORKBENCH_RELATIVE_PATH_MAX_CHARS: usize = 256;

/// Returns `true` when `raw` trims to a safe relative workspace path without traversal or root/drive prefixes.
#[must_use]
pub fn is_valid_workbench_relative_path(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().count() > WORKBENCH_RELATIVE_PATH_MAX_CHARS {
        return false;
    }
    if trimmed.contains('\0')
        || trimmed.contains('\\')
        || trimmed.contains(':')
        || trimmed.starts_with('/')
    {
        return false;
    }
    trimmed
        .split('/')
        .all(|seg| !seg.is_empty() && seg != "." && seg != "..")
}

pub(super) fn deserialize_trimmed_non_empty<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: Deserializer<'de>,
{
    let raw = String::deserialize(deserializer)?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(de::Error::custom(
            "string cannot be empty or whitespace-only",
        ));
    }
    Ok(trimmed.to_owned())
}

pub(super) fn deserialize_opt_trimmed_non_empty<'de, D>(
    deserializer: D,
) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    match Option::<String>::deserialize(deserializer)? {
        None => Ok(None),
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return Err(de::Error::custom(
                    "string cannot be empty or whitespace-only",
                ));
            }
            Ok(Some(trimmed.to_owned()))
        }
    }
}

pub(super) fn deserialize_opt_string<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    Option::<String>::deserialize(deserializer)
}

pub(super) fn deserialize_trimmed_non_empty_vec<'de, D>(
    deserializer: D,
) -> Result<Vec<String>, D::Error>
where
    D: Deserializer<'de>,
{
    let items = Vec::<String>::deserialize(deserializer)?;
    items
        .into_iter()
        .map(|raw| {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                Err(de::Error::custom(
                    "string cannot be empty or whitespace-only",
                ))
            } else {
                Ok(trimmed.to_owned())
            }
        })
        .collect()
}

pub(super) fn deserialize_present_trimmed_non_empty_vec<'de, D>(
    deserializer: D,
) -> Result<Option<Vec<String>>, D::Error>
where
    D: Deserializer<'de>,
{
    deserialize_trimmed_non_empty_vec(deserializer).map(Some)
}

pub(super) fn deserialize_relative_path<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: Deserializer<'de>,
{
    let raw = String::deserialize(deserializer)?;
    let trimmed = raw.trim();
    if !is_valid_workbench_relative_path(trimmed) {
        return Err(de::Error::custom(
            "expected a safe relative workspace path without traversal or root/drive prefixes",
        ));
    }
    Ok(trimmed.to_owned())
}

pub(super) fn deserialize_positive_u64<'de, D>(deserializer: D) -> Result<u64, D::Error>
where
    D: Deserializer<'de>,
{
    let val = u64::deserialize(deserializer)?;
    if val == 0 {
        return Err(de::Error::custom("expected positive integer >= 1"));
    }
    Ok(val)
}

pub(super) fn deserialize_opt_positive_u64<'de, D>(deserializer: D) -> Result<Option<u64>, D::Error>
where
    D: Deserializer<'de>,
{
    match Option::<u64>::deserialize(deserializer)? {
        None => Ok(None),
        Some(0) => Err(de::Error::custom("expected positive integer >= 1")),
        Some(val) => Ok(Some(val)),
    }
}

pub(super) fn deserialize_present_positive_u64<'de, D>(
    deserializer: D,
) -> Result<Option<u64>, D::Error>
where
    D: Deserializer<'de>,
{
    deserialize_positive_u64(deserializer).map(Some)
}

pub(super) fn deserialize_present_some<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

pub(super) fn deserialize_present_trimmed_non_empty<'de, D>(
    deserializer: D,
) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    deserialize_trimmed_non_empty(deserializer).map(Some)
}
