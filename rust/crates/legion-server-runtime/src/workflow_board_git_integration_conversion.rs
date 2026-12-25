//! Accepts a checked-out file that Git converted, such as CRLF line endings on Windows, when Git
//! itself says it would store the committed blob for it.
use super::{Result, SanitizedChildEnv, invalid, run_git_input, source_unavailable};
use std::path::Path;
use std::time::Instant;

/// The user's own line-ending settings as `-c` arguments. The verification environment ignores
/// system and global Git config, where Git for Windows turns conversion on.
pub(super) fn line_ending_settings(root: &Path) -> Vec<String> {
    ["core.autocrlf", "core.eol"]
        .into_iter()
        .filter_map(|key| {
            let value =
                crate::git_checkpoints_cli::run_git(root, &["config", "--get", key], &[]).ok()?;
            let value = String::from_utf8(value).ok()?;
            Some(["-c".to_owned(), format!("{key}={}", value.trim())])
        })
        .flatten()
        .collect()
}

/// Requires Git to store exactly `oid` for each `(path, oid)` file on disk. A path with a `filter`
/// attribute is refused, because hashing it could run a command the repository configures.
pub(super) fn require_git_stores(
    git: &Path,
    root: &Path,
    files: &[(&str, &str)],
    line_endings: &[String],
    env: &SanitizedChildEnv,
    deadline: Instant,
) -> Result<()> {
    if files.is_empty() {
        return Ok(());
    }
    // `--stdin-paths` separates paths with line breaks and reads a leading quote as an escape.
    if files
        .iter()
        .any(|(path, _)| path.starts_with('"') || path.contains(['\n', '\r']))
    {
        return Err(source_unavailable());
    }
    let paths = |separator: char| -> String {
        files
            .iter()
            .flat_map(|(path, _)| path.chars().chain([separator]))
            .collect()
    };
    let ask = |args: &[&str], input: String| {
        let mut full: Vec<&str> = line_endings.iter().map(String::as_str).collect();
        full.push("--no-replace-objects");
        full.extend(args);
        match run_git_input(git, root, &full, Some(input), env, deadline)? {
            (0, output) => Ok(output),
            _ => Err(invalid()),
        }
    };
    let attributes = ask(&["check-attr", "-z", "--stdin", "filter"], paths('\0'))?;
    let mut fields = attributes.split_terminator('\0');
    for (path, _) in files {
        if fields.next() != Some(*path)
            || fields.next() != Some("filter")
            || !matches!(fields.next(), Some("unspecified" | "unset"))
        {
            return Err(source_unavailable());
        }
    }
    let stored = ask(&["hash-object", "--stdin-paths"], paths('\n'))?;
    if stored.lines().eq(files.iter().map(|(_, oid)| *oid)) {
        Ok(())
    } else {
        Err(source_unavailable())
    }
}

#[cfg(test)]
#[path = "workflow_board_git_integration_conversion_tests.rs"]
mod tests;
