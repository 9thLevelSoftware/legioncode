use crate::workflow_board_cli_scan::ScannedCliProject;
use legion_contracts::workflow_board::{
    WorkflowBoardCliHistoricalMethodChoices as Snapshot,
    WorkflowBoardCliMethodHistorySchema as Schema, WorkflowBoardCliMethodHistoryState as State,
    WorkflowBoardRequestError as Error,
};
pub(crate) fn capture(scan: &ScannedCliProject) -> Result<Snapshot, Error> {
    let receipt = scan
        .spec_manifest
        .iter()
        .find(|e| e.spec_id == scan.spec_id)
        .and_then(|e| e.acceptance_receipt.clone());
    let mut snapshot = Snapshot {
        schema_version: Schema::V1,
        source_digest: scan.source_digest.clone(),
        spec_id: scan.spec_id.clone(),
        source_path: format!(
            "{}/workflow/acceptance.yaml",
            scan.source_cli_dir.trim_end_matches('/')
        ),
        source_file_digest: receipt.as_ref().map(|r| r.source_digest.clone()),
        state: if receipt.is_some() {
            State::Captured
        } else {
            State::Absent
        },
        receipt,
        digest: String::new(),
    };
    if serde_json::to_vec(&snapshot)
        .map_err(|_| {
            crate::workflow_board_cli_adoption::conflict(
                "Historical method capture cannot be encoded",
            )
        })?
        .len()
        > 128 * 1024
    {
        snapshot.receipt = None;
        snapshot.state = State::Unavailable;
    }
    snapshot.digest =
        legion_workflows::sha256_prefixed(&serde_json::to_vec(&snapshot).map_err(|_| {
            crate::workflow_board_cli_adoption::conflict(
                "Historical method capture cannot be encoded",
            )
        })?);
    Ok(snapshot)
}
