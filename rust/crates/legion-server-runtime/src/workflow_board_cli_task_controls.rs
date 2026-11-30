use legion_contracts::workflow_board::is_valid_argv_command;
use serde_json::Value;

use crate::workflow_board_diff_glob::path_matches_pattern;
use crate::workflow_board_fs::is_git_segment;

pub(super) fn strings(
    contract: Option<&Value>,
    field: &str,
) -> Result<Option<Vec<String>>, String> {
    let Some(value) = contract.and_then(|value| value.get(field)) else {
        return Ok(None);
    };
    let values = value
        .as_array()
        .ok_or_else(|| format!("{field}: expected an array"))?;
    values
        .iter()
        .enumerate()
        .map(|(index, value)| {
            value
                .as_str()
                .filter(|text| !text.trim().is_empty())
                .map(str::to_owned)
                .ok_or_else(|| format!("{field}[{index}]: expected a nonempty string"))
        })
        .collect::<Result<Vec<_>, _>>()
        .map(Some)
}

pub(super) fn forbidden(
    contract: Option<&Value>,
    allowed: &[String],
) -> Result<Option<Vec<String>>, String> {
    let paths = strings(contract, "filesForbidden")?;
    for (index, path) in paths.as_deref().unwrap_or_default().iter().enumerate() {
        if !supported_pattern(path) {
            return Err(format!(
                "filesForbidden[{index}]: source deny pattern has no exact supported native equivalent"
            ));
        }
        if allowed.iter().any(|file| path_matches_pattern(file, path)) {
            return Err(format!(
                "filesForbidden[{index}]: overlaps an exact allowed file"
            ));
        }
    }
    Ok(paths)
}

fn supported_pattern(path: &str) -> bool {
    !path.is_empty()
        && path == path.trim()
        && path.chars().count() <= 256
        && !path.starts_with('/')
        && !path.contains(['\\', ':', '?', '[', ']', '\0'])
        && !path.chars().any(char::is_control)
        && path.split('/').enumerate().all(|(index, segment)| {
            !segment.is_empty()
                && !matches!(segment, "." | "..")
                && !is_git_segment(segment)
                && (!segment.contains("**")
                    || (segment == "**" && index + 1 == path.split('/').count()))
        })
}

pub(super) fn commands(contract: Option<&Value>) -> Result<Option<Vec<Vec<String>>>, String> {
    strings(contract, "verificationCommands")?.map(|rows| rows.iter().enumerate().map(|(index, command)| {
        split_command(command).filter(|argv| is_valid_argv_command(argv))
            .ok_or_else(|| format!("verificationCommands[{index}]: command has no lossless supported native argv representation"))
    }).collect()).transpose()
}

// CLI tokenization preserves backslashes except escaped quotes; unsupported token boundaries refuse.
pub(super) fn split_command(raw: &str) -> Option<Vec<String>> {
    if raw
        .chars()
        .any(|ch| ch == '\u{feff}' || (ch.is_whitespace() && !ch.is_ascii_whitespace()))
    {
        return None;
    }
    let mut chars = raw.chars().peekable();
    let mut argv = Vec::new();
    while chars.peek().is_some() {
        while chars.peek().is_some_and(|ch| ch.is_whitespace()) {
            chars.next();
        }
        let Some(first) = chars.next() else {
            break;
        };
        let quoted = matches!(first, '\'' | '"');
        let mut token = String::new();
        if quoted {
            let mut closed = false;
            while let Some(ch) = chars.next() {
                if ch == first {
                    closed = true;
                    break;
                }
                if ch == '\\' && chars.peek().is_some_and(|next| matches!(next, '\'' | '"')) {
                    token.push(chars.next()?);
                } else {
                    token.push(ch);
                }
            }
            if !closed || chars.peek().is_some_and(|ch| !ch.is_whitespace()) {
                return None;
            }
        } else {
            token.push(first);
            while chars.peek().is_some_and(|ch| !ch.is_whitespace()) {
                token.push(chars.next()?);
            }
            if token.contains(['\'', '"']) || token == "&" {
                return None;
            }
        }
        argv.push(token);
    }
    (!argv.is_empty()).then_some(argv)
}
