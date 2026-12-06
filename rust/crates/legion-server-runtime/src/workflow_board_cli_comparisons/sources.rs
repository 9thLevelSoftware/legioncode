use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use legion_contracts::workflow_board::WorkflowBoardCliComparisonHistory as History;
use serde_json::Value;

use super::{Preview, diagnostic, parse};
use crate::workflow_board_cli_yaml::{parse_markdown_frontmatter, parse_yaml_str};

fn read_source(
    root: &Path,
    path: &str,
    remaining: &mut u64,
    parts: &mut Vec<(String, Vec<u8>)>,
) -> Result<(String, String), String> {
    let mut file_budget = (*remaining).min(128 * 1024);
    let digest =
        crate::workflow_board_cli_preparation::read_observed(root, path, &mut file_budget, parts)?;
    let bytes = &parts.last().ok_or("source bytes unavailable")?.1;
    *remaining -= bytes.len() as u64;
    let text = std::str::from_utf8(bytes).map_err(|_| "source is not UTF-8")?;
    Ok((format!("sha256:{digest}"), text.to_owned()))
}

pub(super) fn decision_ids(
    root: &Path,
    cli: &str,
    parts: &mut Vec<(String, Vec<u8>)>,
    diagnostics: &mut Vec<String>,
) -> BTreeSet<String> {
    let path = format!("{cli}/discuss/DISCUSS.md");
    let mut budget = 128 * 1024;
    let source = read_source(root, &path, &mut budget, parts)
        .and_then(|(_, text)| parse_markdown_frontmatter(&text, &path))
        .and_then(|(frontmatter, _)| {
            frontmatter.ok_or_else(|| "canonical decision frontmatter missing".to_owned())
        });
    let mut ids = BTreeSet::new();
    let Ok(source) = source else {
        diagnostic(
            diagnostics,
            &path,
            "decision_source_unavailable",
            "Inspect the bounded canonical decision source to resolve comparison references",
        );
        return ids;
    };
    let Some(entries) = source
        .get("decisions")
        .and_then(Value::as_array)
        .filter(|entries| entries.len() <= 512)
    else {
        diagnostic(
            diagnostics,
            &path,
            "decision_source_structure",
            "Expected at most 512 canonical decisions",
        );
        return ids;
    };
    if source.get("schemaVersion").and_then(Value::as_str) != Some("legion-cli-discuss/v1") {
        diagnostic(
            diagnostics,
            &path,
            "decision_source_structure",
            "Unsupported canonical decision schema",
        );
        return ids;
    }
    for entry in entries {
        let Some(id) = entry
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
        else {
            diagnostic(
                diagnostics,
                &path,
                "decision_source_structure",
                "Canonical decision ID is unavailable",
            );
            continue;
        };
        if entry.get("planning").is_some_and(|planning| {
            planning
                .get("id")
                .and_then(Value::as_str)
                .is_none_or(|planning_id| planning_id.trim() != id)
        }) {
            diagnostic(
                diagnostics,
                &path,
                "decision_source_structure",
                format!("Canonical planning identity does not match {id}"),
            );
            continue;
        }
        if !ids.insert(id.to_owned()) {
            diagnostic(diagnostics, &path, "duplicate_decision", id);
        }
    }
    ids
}

fn directory(root: &Path, path: &str) -> Result<Option<PathBuf>, String> {
    let mut full = root.to_path_buf();
    for segment in path.split('/') {
        full.push(segment);
        let metadata = match fs::symlink_metadata(&full) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(format!("directory unavailable ({:?})", error.kind())),
        };
        if crate::workflow_board_fs::is_symlink_or_reparse_point(&metadata) || !metadata.is_dir() {
            return Err("history must be a confined regular directory".into());
        }
    }
    Ok(Some(full))
}

pub(super) fn has_history(root: &Path, cli: &str, spec: &str) -> bool {
    match directory(root, &format!("{cli}/workflow/{spec}/comparison-history")) {
        Ok(Some(full)) => fs::read_dir(full).map_or(true, |mut entries| entries.next().is_some()),
        Ok(None) => false,
        Err(_) => true,
    }
}

fn history_names(
    root: &Path,
    path: &str,
    parts: &mut Vec<(String, Vec<u8>)>,
) -> Result<Vec<String>, String> {
    let Some(full) = directory(root, path)? else {
        parts.push((
            format!("{path}/.import-history-manifest"),
            b"missing".to_vec(),
        ));
        return Ok(vec![]);
    };
    let mut names = vec![];
    for entry in fs::read_dir(full)
        .map_err(|error| error.to_string())?
        .take(33)
    {
        let entry = entry.map_err(|error| error.to_string())?;
        names.push(
            entry
                .file_name()
                .into_string()
                .map_err(|_| "history filename is not UTF-8")?,
        );
    }
    if names.len() > 32 {
        return Err("History exceeds 32 entries; inspect the source directory directly".into());
    }
    names.sort();
    parts.push((
        format!("{path}/.import-history-manifest"),
        serde_json::to_vec(&names).map_err(|error| error.to_string())?,
    ));
    Ok(names)
}

pub(super) fn history(
    root: &Path,
    cli: &str,
    spec: &str,
    parts: &mut Vec<(String, Vec<u8>)>,
    decisions: &BTreeSet<String>,
    preview: &mut Preview,
) {
    let directory = format!("{cli}/workflow/{spec}/comparison-history");
    let names = match history_names(root, &directory, parts) {
        Ok(names) => names,
        Err(error) => {
            diagnostic(
                &mut preview.diagnostics,
                &directory,
                "history_unavailable",
                error,
            );
            preview.history_truncated = true;
            return;
        }
    };
    let mut budget = 1024 * 1024;
    for name in names {
        let path = format!("{directory}/{name}");
        if ![Some("yaml"), Some("yml")].contains(
            &Path::new(&name)
                .extension()
                .and_then(|extension| extension.to_str()),
        ) {
            diagnostic(
                &mut preview.diagnostics,
                &path,
                "history_format",
                "Unsupported comparison history filename; inspect the source directly",
            );
            continue;
        }
        let (digest, text) = match read_source(root, &path, &mut budget, parts) {
            Ok(source) => source,
            Err(error) => {
                diagnostic(
                    &mut preview.diagnostics,
                    &path,
                    "history_unavailable",
                    error,
                );
                preview.history_truncated = true;
                continue;
            }
        };
        let (source_document, source_text) = match parse_yaml_str(&text, &path) {
            Ok(value) => (value, None),
            Err(error) => {
                diagnostic(&mut preview.diagnostics, &path, "history_structure", error);
                (Value::Null, Some(text))
            }
        };
        let mut history_diagnostics = vec![];
        let comparison = parse(&source_document, &path, decisions, &mut history_diagnostics);
        if comparison.is_none() {
            diagnostic(
                &mut preview.diagnostics,
                &path,
                "history_structure",
                "Inspect the original historical record to recover its comparison fields",
            );
        }
        for message in history_diagnostics {
            diagnostic(&mut preview.diagnostics, &path, "history_context", message);
        }
        preview.history.push(History {
            source_path: path,
            source_digest: digest,
            comparison,
            source_document,
            source_text,
        });
    }
}
