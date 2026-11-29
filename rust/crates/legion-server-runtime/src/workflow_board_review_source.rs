//! Mutable-source endpoint comparison detects drift without claiming execution isolation.
use crate::workflow_board_snapshot::capture_check_source_inputs;
use crate::workflow_board_types::map_repo_err;
use legion_contracts::workflow_board::WorkflowBoardRequestError;
use legion_persistence::workflow_board_repo::review_source_captures::get_review_source_capture;
use rusqlite::Connection;
use std::path::Path;
pub(crate) struct ReviewSourceProof {
    pub verdict: String,
    pub summary: Option<String>,
    pub snapshot_digest: Option<String>,
    pub failure_reason: Option<String>,
}
pub(crate) fn review_source_proof(
    conn: &Connection,
    stage: &str,
    root: &Path,
    current_snapshot: Option<&str>,
    verdict: &str,
    summary: Option<&str>,
) -> Result<ReviewSourceProof, WorkflowBoardRequestError> {
    let capture = get_review_source_capture(conn, stage).map_err(map_repo_err)?;
    let observed = capture_check_source_inputs(root);
    let reason = match (&capture, &observed) {
        (None, _) => Some("Review launch source capture is missing".to_owned()),
        (_, Err(error)) => Some(format!(
            "Review source capture is unavailable: {}",
            error.message
        )),
        (Some(initial), Ok(now)) if initial.source_digest != *now => {
            Some("Source changed during Review".to_owned())
        }
        (Some(initial), Ok(_)) if Some(initial.snapshot_digest.as_str()) != current_snapshot => {
            Some("Review product snapshot changed".to_owned())
        }
        _ => None,
    };
    let failure_reason = reason.map(|reason| format!("{reason}; rerun Review on current source"));
    let combined = match (&failure_reason, summary) {
        (Some(reason), Some(summary)) => Some(format!("{reason}. Original review: {summary}")),
        (Some(reason), None) => Some(reason.clone()),
        (None, summary) => summary.map(str::to_owned),
    };
    Ok(ReviewSourceProof {
        verdict: if failure_reason.is_some() {
            "failed".into()
        } else {
            verdict.into()
        },
        summary: combined,
        snapshot_digest: capture
            .map(|capture| capture.snapshot_digest)
            .or_else(|| current_snapshot.map(str::to_owned)),
        failure_reason,
    })
}
