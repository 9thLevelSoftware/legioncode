use super::{Connection, Error, Path, Subject, conflict, internal, repo};
use crate::workflow_board_types::map_repo_err;
pub(super) fn require_reviewed_root(
    conn: &Connection,
    subject: &Subject,
    root: &Path,
) -> Result<(), Error> {
    let review = repo::cli_source_revision::genesis_review(conn, subject.card_id.as_str())
        .map_err(map_repo_err)?;
    let receipt = &review.input.proposal.proof.receipt;
    let mut query=conn.prepare("SELECT target_path FROM workflow_board_write_journal WHERE card_id=?1 AND operation='write' AND status='committed' AND revision=?2 AND expected_digest=?3 AND previous_digest=?4 AND created_at=?5 LIMIT 2").map_err(|error|internal(error.to_string()))?;
    let paths = query
        .query_map(
            rusqlite::params![
                subject.card_id.as_str(),
                receipt.revision,
                receipt.spec_digest,
                receipt.subject.expected_spec_digest,
                receipt.accepted_at
            ],
            |row| row.get::<_, String>(0),
        )
        .map_err(|error| internal(error.to_string()))?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|error| internal(error.to_string()))?;
    let [target] = paths.as_slice() else {
        return Err(conflict(
            "The exact reviewed checkout anchor is unavailable or ambiguous. Retained history remains available.",
        ));
    };
    let target = Path::new(target);
    let card = target
        .parent()
        .ok_or_else(|| conflict("Reviewed checkout anchor is malformed"))?;
    let workflows = card
        .parent()
        .ok_or_else(|| conflict("Reviewed checkout anchor is malformed"))?;
    let metadata = workflows
        .parent()
        .ok_or_else(|| conflict("Reviewed checkout anchor is malformed"))?;
    let anchor = metadata
        .parent()
        .ok_or_else(|| conflict("Reviewed checkout anchor is malformed"))?;
    if !target.is_absolute()
        || target.file_name() != Some(std::ffi::OsStr::new("spec.md"))
        || card.file_name() != Some(std::ffi::OsStr::new(subject.card_id.as_str()))
        || workflows.file_name() != Some(std::ffi::OsStr::new("workflows"))
        || metadata.file_name() != Some(std::ffi::OsStr::new(".legion"))
    {
        return Err(conflict("Reviewed checkout anchor is malformed"));
    }
    let current = root
        .canonicalize()
        .map_err(|_| conflict("Reviewed checkout is unavailable"))?;
    let normalize = legion_persistence::worktree_lookup::normalize_project_path_for_comparison;
    if normalize(&current.to_string_lossy()) != normalize(&anchor.to_string_lossy()) {
        return Err(conflict(
            "The project no longer resolves to the exact reviewed checkout. Retained history remains available.",
        ));
    }
    Ok(())
}
