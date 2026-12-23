#![forbid(unsafe_code)]
//! Extracts the one structured object an agent may report inside a prose or fenced reply.

use serde_json::{Deserializer, Map, Value};

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ReplyObject<'a> {
    Missing,
    /// The key appears, but not as exactly one well-formed top-level object.
    Ambiguous,
    Found(&'a str),
}

/// Finds the single top-level JSON object in `reply` that owns `key`.
pub(crate) fn sole_object_with_key<'a>(reply: &'a str, key: &str) -> ReplyObject<'a> {
    let quoted_key = format!("\"{key}\"");
    if !reply.contains(&quoted_key) {
        return ReplyObject::Missing;
    }
    let mut found = None;
    let mut cursor = 0;
    while let Some(offset) = reply[cursor..].find('{') {
        let start = cursor + offset;
        let mut stream = Deserializer::from_str(&reply[start..]).into_iter::<Map<String, Value>>();
        let Some(Ok(object)) = stream.next() else {
            cursor = start + 1;
            continue;
        };
        let end = start + stream.byte_offset();
        if object.contains_key(key) && found.replace(start..end).is_some() {
            return ReplyObject::Ambiguous;
        }
        cursor = end;
    }
    match found {
        // A second mention is a malformed or quoted rival report, so neither can be trusted.
        Some(range)
            if !reply[..range.start].contains(&quoted_key)
                && !reply[range.end..].contains(&quoted_key) =>
        {
            ReplyObject::Found(&reply[range])
        }
        _ => ReplyObject::Ambiguous,
    }
}
