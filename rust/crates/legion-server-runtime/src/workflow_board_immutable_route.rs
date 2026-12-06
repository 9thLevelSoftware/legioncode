use crate::workflow_board_types::internal;
use legion_contracts::workflow_board::{
    WorkflowBoardImmutableCheckCandidate, WorkflowBoardPlanDocument, WorkflowBoardRequestError,
};
use rusqlite::{Connection, OptionalExtension as _, params};
use std::{
    collections::HashSet,
    fs,
    io::Read as _,
    path::{Component, Path},
};

pub(crate) fn validate_plan(
    plan: &WorkflowBoardPlanDocument,
) -> Result<(), WorkflowBoardRequestError> {
    let candidates = plan
        .immutable_check_candidates
        .as_deref()
        .unwrap_or_default();
    if candidates.len() > 20 {
        return Err(internal("At most 20 immutable candidates are supported"));
    }
    let mut ids = HashSet::new();
    for candidate in candidates {
        let name = candidate_name(candidate)?;
        if !ids.insert(&candidate.check_id)
            || !candidate.digest.strip_prefix("sha256:").is_some_and(|hex| {
                hex.len() == 64
                    && hex
                        .bytes()
                        .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            })
        {
            return Err(internal(
                "Immutable candidate IDs must be unique and digests must be lowercase SHA-256",
            ));
        }
        let check = plan
            .checks
            .iter()
            .find(|check| check.id == candidate.check_id)
            .ok_or_else(|| internal("Immutable candidate requires an existing planned Check"))?;
        if check.argv
            != [
                "/usr/bin/python3".to_owned(),
                "-I".to_owned(),
                format!("/candidate/{name}"),
            ]
        {
            return Err(internal(
                "Immutable Check argv must be exactly /usr/bin/python3 -I /candidate/<candidate filename>",
            ));
        }
        if plan
            .checks
            .iter()
            .filter(|other| other.argv == check.argv)
            .count()
            != 1
        {
            return Err(internal(
                "Immutable candidate argv must identify exactly one planned Check",
            ));
        }
    }
    Ok(())
}

fn candidate_name(
    candidate: &WorkflowBoardImmutableCheckCandidate,
) -> Result<&str, WorkflowBoardRequestError> {
    let path = Path::new(&candidate.path);
    if candidate.path.is_empty()
        || candidate.path.len() > 1024
        || candidate.path.contains(['\\', '\0'])
        || path.components().any(|component| {
            !matches!(component, Component::Normal(part) if !part.eq_ignore_ascii_case(".git"))
        })
    {
        return Err(internal(
            "Immutable candidate requires a confined relative file path outside Git metadata",
        ));
    }
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| internal("Invalid candidate filename"))?;
    if name.len() > 128
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    {
        return Err(internal("Immutable candidate requires a plain filename"));
    }
    Ok(name)
}

pub(crate) fn selected(
    raw: Option<&str>,
    check_id: &str,
) -> Result<Option<WorkflowBoardImmutableCheckCandidate>, WorkflowBoardRequestError> {
    let Some(raw) = raw else { return Ok(None) };
    let value: serde_json::Value =
        serde_json::from_str(raw).map_err(|e| internal(e.to_string()))?;
    if value.get("immutableCheckCandidates").is_none() {
        return Ok(None);
    }
    let plan: WorkflowBoardPlanDocument =
        serde_json::from_str(raw).map_err(|e| internal(e.to_string()))?;
    validate_plan(&plan)?;
    Ok(plan
        .immutable_check_candidates
        .unwrap_or_default()
        .into_iter()
        .find(|c| c.check_id == check_id))
}

pub(crate) fn capture(
    root: &Path,
    candidate: &WorkflowBoardImmutableCheckCandidate,
) -> Result<Vec<u8>, WorkflowBoardRequestError> {
    candidate_name(candidate)?;
    let canonical_root = root.canonicalize().map_err(|e| internal(e.to_string()))?;
    let mut path = canonical_root.clone();
    for component in Path::new(&candidate.path).components() {
        path.push(component);
        let meta = fs::symlink_metadata(&path).map_err(|e| internal(e.to_string()))?;
        if crate::workflow_board_fs::is_symlink_or_reparse_point(&meta) {
            return Err(internal("Linked immutable candidates are unsupported"));
        }
    }
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        // Linux O_NOFOLLOW | O_NONBLOCK rejects final links and prevents FIFO replacement from blocking admission.
        options.custom_flags(0x20000 | 0x800);
    }
    let mut file = options.open(&path).map_err(|e| internal(e.to_string()))?;
    let meta = file.metadata().map_err(|e| internal(e.to_string()))?;
    if !meta.is_file()
        || meta.len() > 8 * 1024 * 1024
        || !path
            .canonicalize()
            .is_ok_and(|p| p.starts_with(&canonical_root))
    {
        return Err(internal(
            "Immutable candidate must be a bounded confined regular file",
        ));
    }
    let mut bytes = Vec::new();
    file.by_ref()
        .take(8 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| internal(e.to_string()))?;
    if bytes.len() > 8 * 1024 * 1024
        || legion_workflows::sha256_prefixed(&bytes) != candidate.digest
    {
        return Err(internal(
            "Immutable candidate bytes differ from the approved Plan",
        ));
    }
    Ok(bytes)
}

pub(crate) fn sandbox_digest(root: &Path) -> Result<String, WorkflowBoardRequestError> {
    if !cfg!(target_os = "linux") {
        return Err(internal(
            "Immutable copied-file Checks are unavailable on this host; Linux Bubblewrap is required",
        ));
    }
    Ok(
        crate::workflow_board_check_identity::CheckLaunchIdentity::capture(root, "/usr/bin/bwrap")
            .map_err(|error| internal(format!("Immutable sandbox unavailable: {}", error.message)))?
            .digest,
    )
}

pub(crate) async fn execute(
    root: &Path,
    candidate: &WorkflowBoardImmutableCheckCandidate,
    argv: &[String],
) -> Result<
    (
        crate::workflow_board_immutable_check::ImmutableCheckOutput,
        String,
    ),
    WorkflowBoardRequestError,
> {
    let source = capture(root, candidate)?;
    let sandbox = sandbox_digest(root)?;
    let output =
        crate::workflow_board_immutable_check::run(candidate_name(candidate)?, &source, argv)
            .await
            .map_err(|e| {
                internal(format!(
                    "Immutable sandbox unavailable or execution unverified: {e}"
                ))
            })?;
    if output.exit_code != Some(0) {
        return Err(internal(
            "Immutable sandbox did not produce a successful verification; setup and candidate failure are unverified, no Check receipt was recorded",
        ));
    }
    if output.source_digest != candidate.digest || sandbox_digest(root)? != sandbox {
        return Err(internal(
            "Immutable sandbox identity changed during verification",
        ));
    }
    capture(root, candidate)?;
    Ok((output, sandbox))
}

pub(crate) fn record(
    conn: &Connection,
    receipt: &str,
    candidate: &WorkflowBoardImmutableCheckCandidate,
    sandbox: &str,
) -> Result<(), WorkflowBoardRequestError> {
    conn.execute("INSERT INTO workflow_board_immutable_check_inputs(receipt_id,candidate_path,candidate_digest,sandbox_digest) VALUES(?1,?2,?3,?4)",params![receipt,candidate.path,candidate.digest,sandbox]).map_err(|e|internal(e.to_string()))?;
    Ok(())
}

pub(crate) fn is_current(
    conn: &Connection,
    card: &str,
    check: &str,
    root: &Path,
) -> Result<bool, WorkflowBoardRequestError> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT plan_json FROM workflow_board_cards WHERE card_id=?1",
            [card],
            |r| r.get(0),
        )
        .map_err(|e| internal(e.to_string()))?;
    let selected = selected(raw.as_deref(), check)?;
    let proof: Option<(String,String,String)> = conn.query_row("SELECT i.candidate_path,i.candidate_digest,i.sandbox_digest FROM workflow_board_planned_checks p JOIN workflow_board_immutable_check_inputs i ON i.receipt_id=p.last_receipt_id WHERE p.card_id=?1 AND p.check_id=?2",params![card,check],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional().map_err(|e|internal(e.to_string()))?;
    Ok(match (selected, proof) {
        (None, None) => true,
        (Some(candidate), Some((path, digest, sandbox))) => {
            candidate.path == path
                && candidate.digest == digest
                && capture(root, &candidate).is_ok()
                && sandbox_digest(root).is_ok_and(|current| current == sandbox)
        }
        _ => false,
    })
}

pub(crate) fn reconcile(
    conn: &Connection,
    card: &str,
    root: &Path,
    now: &str,
) -> Result<bool, WorkflowBoardRequestError> {
    let opted_in: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM workflow_board_cards WHERE card_id=?1 AND instr(coalesce(plan_json,''),'\"immutableCheckCandidates\"')>0) OR EXISTS(SELECT 1 FROM workflow_board_planned_checks p JOIN workflow_board_immutable_check_inputs i ON i.receipt_id=p.last_receipt_id WHERE p.card_id=?1)",[card],|row|row.get(0)).map_err(|e|internal(e.to_string()))?;
    if !opted_in {
        return Ok(false);
    }
    let mut query = conn.prepare("SELECT check_id FROM workflow_board_planned_checks WHERE card_id=?1 AND status IN ('passed','failed')").map_err(|e|internal(e.to_string()))?;
    let checks = query
        .query_map([card], |row| row.get::<_, String>(0))
        .map_err(|e| internal(e.to_string()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| internal(e.to_string()))?;
    let mut stale = Vec::new();
    for check in checks {
        if !is_current(conn, card, &check, root)? {
            stale.push(check);
        }
    }
    legion_persistence::workflow_board_repo::check_source_captures::stale_check_runner_captures(
        conn, card, &stale, now,
    )
    .map_err(crate::workflow_board_types::map_repo_err)
}

#[cfg(test)]
mod tests {
    #[test]
    fn legacy_absence_preserves_route_and_malformed_opt_in_fails_closed() {
        assert!(super::selected(Some("{}"), "check").is_ok_and(|value| value.is_none()));
        for raw in [
            r#"{"immutableCheckCandidates":null}"#,
            r#"{"immutableCheckCandidates":{}}"#,
        ] {
            assert!(super::selected(Some(raw), "check").is_err());
        }
    }

    #[test]
    fn capture_requires_exact_bounded_confined_regular_bytes()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        std::fs::write(temp.path().join("probe.py"), b"approved")?;
        let mut candidate =
            legion_contracts::workflow_board::WorkflowBoardImmutableCheckCandidate {
                check_id: "check".into(),
                path: "probe.py".into(),
                digest: legion_workflows::sha256_prefixed(b"approved"),
            };
        assert_eq!(super::capture(temp.path(), &candidate)?, b"approved");
        std::fs::create_dir(temp.path().join(".git"))?;
        std::fs::write(temp.path().join(".git/probe.py"), b"approved")?;
        candidate.path = ".git/probe.py".into();
        assert!(super::capture(temp.path(), &candidate).is_err());
        candidate.path = "probe.py".into();
        std::fs::write(temp.path().join("probe.py"), b"changed")?;
        assert!(super::capture(temp.path(), &candidate).is_err());
        candidate.path = "../probe.py".into();
        assert!(super::capture(temp.path(), &candidate).is_err());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(
                temp.path().join("probe.py"),
                temp.path().join("linked.py"),
            )?;
            candidate.path = "linked.py".into();
            assert!(super::capture(temp.path(), &candidate).is_err());
        }
        Ok(())
    }
}
