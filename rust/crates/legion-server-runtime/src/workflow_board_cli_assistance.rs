use legion_contracts::workflow_board::{
    WorkflowBoardCliAssistanceAssociation as Association,
    WorkflowBoardCliAssistanceHistory as History, WorkflowBoardCliAssistanceRecord as Record,
    WorkflowBoardCliAssistanceSession as Session,
};
use serde_json::Value;
use std::{fs, path::Path};

const MAX_RECORDS: usize = 33;
const MAX_SOURCE_BYTES: u64 = 64 * 1024;
const MAX_HISTORY_BYTES: usize = 256 * 1024;

pub(crate) fn capture(
    root: &Path,
    cli: &str,
    selected: &str,
    known: &[String],
    parts: &mut Vec<(String, Vec<u8>)>,
) -> Option<History> {
    let mut history = History {
        schema_version: "legioncode-cli-assistance-history/v1".into(),
        historical_only: true,
        restored_authority: "none".into(),
        records: vec![],
        truncated: false,
        compatibility_blockers: vec![],
    };
    let mut budget = MAX_SOURCE_BYTES;
    let active = format!("{cli}/workflow/assistance.yaml");
    match fs::symlink_metadata(root.join(&active)) {
        Ok(_) => history
            .records
            .push(read(root, &active, selected, known, &mut budget, parts)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => history
            .records
            .push(unavailable(&active, &error.to_string())),
    }
    let directory = format!("{cli}/workflow/assistance-history");
    match archive_paths(root, &directory) {
        Ok((paths, truncated)) => {
            history.truncated = truncated;
            for path in paths {
                history
                    .records
                    .push(read(root, &path, selected, known, &mut budget, parts));
            }
        }
        Err(error) => history.records.push(unavailable(&directory, &error)),
    }
    if history.records.is_empty() && !history.truncated {
        return None;
    }
    bound(&mut history);
    for record in &history.records {
        if record.association == Association::Unknown
            || (record.session.is_none() && record.association != Association::OtherSpec)
        {
            history.compatibility_blockers.push(format!("{}: assistance source is incomplete and cannot be safely associated with another Spec",record.source_path));
        }
    }
    if history.truncated {
        history.compatibility_blockers.push("Assistance history is truncated; unresolved source association requires complete inspection".into());
    }
    if !serde_json::to_vec(&history).is_ok_and(|bytes| bytes.len() <= MAX_HISTORY_BYTES) {
        history.records.clear();
        history.truncated = true;
        history.compatibility_blockers=vec!["Assistance descriptor exceeds its complete bounded history; inspect the original source".into()];
    }
    Some(history)
}

fn archive_paths(root: &Path, directory: &str) -> Result<(Vec<String>, bool), String> {
    for path in [
        root.join(directory)
            .parent()
            .ok_or("Assistance directory has no parent")?
            .to_path_buf(),
        root.join(directory),
    ] {
        match fs::symlink_metadata(path) {
            Ok(meta)
                if crate::workflow_board_fs::is_symlink_or_reparse_point(&meta)
                    || !meta.is_dir() =>
            {
                return Err("Assistance history cannot traverse links or non-directories".into());
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok((vec![], false));
            }
            Err(error) => return Err(error.to_string()),
        }
    }
    let mut paths = Vec::new();
    for entry in fs::read_dir(root.join(directory))
        .map_err(|e| e.to_string())?
        .take(MAX_RECORDS)
    {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| "Assistance history filename is not UTF-8")?;
        paths.push(format!("{directory}/{name}"));
    }
    paths.sort();
    let truncated = paths.len() == MAX_RECORDS;
    paths.truncate(MAX_RECORDS - 1);
    Ok((paths, truncated))
}

fn unavailable(path: &str, message: &str) -> Record {
    Record {
        source_path: path.into(),
        source_digest: None,
        source_text: None,
        source_document: None,
        session: None,
        association: Association::Unknown,
        native_guidance_proposal: None,
        diagnostics: vec![message.chars().take(512).collect()],
    }
}

fn read(
    root: &Path,
    path: &str,
    selected: &str,
    known: &[String],
    budget: &mut u64,
    parts: &mut Vec<(String, Vec<u8>)>,
) -> Record {
    if !legion_contracts::workflow_board::is_valid_non_git_artifact_key(path) {
        return unavailable(
            path,
            "Assistance source path is outside supported artifact names",
        );
    }
    let mut file_budget = (*budget).min(32 * 1024);
    let observed =
        crate::workflow_board_cli_preparation::read_observed(root, path, &mut file_budget, parts);
    let hash = match observed {
        Ok(hash) => hash,
        Err(error) => {
            return unavailable(
                path,
                &format!(
                    "Assistance input unavailable within 32 KiB/file and 64 KiB total: {error}"
                ),
            );
        }
    };
    let Some((_, bytes)) = parts.last() else {
        return unavailable(path, "Assistance source bytes unavailable");
    };
    *budget = budget.saturating_sub(bytes.len() as u64);
    let mut record = unavailable(
        path,
        "Source pause, cursor and outstanding IDs remain historical; choose native actions independently",
    );
    record.source_digest = Some(format!("sha256:{hash}"));
    match std::str::from_utf8(bytes) {
        Ok(text) => {
            record.source_text = Some(text.to_owned());
            match serde_json::from_str::<Value>(text)
                .map_err(|error| error.to_string())
                .or_else(|_| crate::workflow_board_cli_yaml::parse_yaml_str(text, path))
            {
                Ok(value) => parse(&mut record, value, selected, known),
                Err(error) => record.diagnostics.push(error.chars().take(512).collect()),
            }
        }
        Err(_) => record
            .diagnostics
            .push("Assistance source is not UTF-8".into()),
    }
    record
}

fn parse(record: &mut Record, value: Value, selected: &str, known: &[String]) {
    record.association = match value.get("specId") {
        Some(Value::String(id))
            if value["schemaVersion"] == "legion-cli-assistance/v1" && id == selected =>
        {
            Association::SelectedSpec
        }
        Some(Value::String(id))
            if value["schemaVersion"] == "legion-cli-assistance/v1" && known.contains(id) =>
        {
            Association::OtherSpec
        }
        Some(Value::Null) if value["schemaVersion"] == "legion-cli-assistance/v1" => {
            Association::Unallocated
        }
        _ => Association::Unknown,
    };
    let session = serde_json::from_value::<Session>(value.clone())
        .ok()
        .filter(|s| valid(s, &value));
    if session.is_none() {
        record.diagnostics.push(
            "Assistance schema, cursor or identity exceeds the supported exact historical snapshot"
                .into(),
        );
    }
    if let Some(session) = &session
        && record.association == Association::SelectedSpec
        && record.source_path.ends_with("/workflow/assistance.yaml")
    {
        record.native_guidance_proposal = Some(session.guidance);
    }
    record.session = session;
    record.source_document = Some(value);
}

fn valid(session: &Session, value: &Value) -> bool {
    let text = |text: &str| !text.trim().is_empty() && text.len() <= 256;
    session.schema_version == "legion-cli-assistance/v1"
        && value.get("specId").is_some()
        && text(&session.session_id)
        && session.spec_id.as_deref().is_none_or(text)
        && text(&session.cursor.stage)
        && session.cursor.question_id.as_deref().is_none_or(text)
        && value
            .pointer("/cursor/questionId")
            .is_none_or(Value::is_string)
        && session.cursor.round <= 9_007_199_254_740_991
        && session.decision_ids.len() <= 128
        && session.comparison_ids.len() <= 128
        && session
            .decision_ids
            .iter()
            .chain(&session.comparison_ids)
            .all(|id| text(id))
}

fn bound(history: &mut History) {
    for index in (0..history.records.len()).rev() {
        if serde_json::to_vec(history).is_ok_and(|bytes| bytes.len() <= MAX_HISTORY_BYTES) {
            break;
        }
        let record = &mut history.records[index];
        record.session = None;
        record.source_text = None;
        record.source_document = None;
        record.native_guidance_proposal = None;
        record.diagnostics.push(
            "Assistance payload exceeds the bounded history descriptor and remains unavailable"
                .into(),
        );
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn omitted_assistance_owners_remain_explicitly_blocked()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let directory = root.path().join(".legion-cli/workflow/assistance-history");
        std::fs::create_dir_all(&directory)?;
        for index in 0..33 {
            std::fs::write(
                directory.join(format!("source-{index}.yaml")),
                serde_json::to_vec(
                    &serde_json::json!({"schemaVersion":"legion-cli-assistance/v1","sessionId":format!("source-{index}"),"specId":"known-other","guidance":"guided","paused":false,"cursor":{"stage":"intent","round":0},"decisionIds":[],"comparisonIds":[]}),
                )?,
            )?;
        }
        let history = super::capture(
            root.path(),
            ".legion-cli",
            "selected",
            &["selected".into(), "known-other".into()],
            &mut vec![],
        )
        .ok_or("history")?;
        assert!(history.truncated);
        assert_eq!(history.records.len(), 32);
        assert!(
            history
                .records
                .iter()
                .all(|record| record.association == super::Association::OtherSpec)
        );
        assert_eq!(history.compatibility_blockers.len(), 1);
        assert!(serde_json::to_vec(&history)?.len() <= super::MAX_HISTORY_BYTES);
        Ok(())
    }
}
