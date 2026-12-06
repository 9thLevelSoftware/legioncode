use crate::workflow_board_snapshot::{
    capture_check_source_inputs, compute_product_snapshot_digest, resolve_head_commit_sha,
};
use legion_contracts::workflow_board::WorkflowBoardRequestError;
use legion_orchestrator::Orchestrator;
use rusqlite::Connection;
use std::path::{Path, PathBuf};
use std::sync::Arc;
pub(crate) struct DeliveryCheckout {
    root: PathBuf,
    identity: String,
    _guard:
        crate::workflow_board_locks::ProjectDispatchGuard<tokio::sync::OwnedRwLockWriteGuard<()>>,
}
impl DeliveryCheckout {
    pub(crate) fn root(&self) -> &Path {
        &self.root
    }
    pub(crate) fn capture(
        &self,
        conn: &Connection,
        commit: Option<&str>,
        snapshot: &str,
    ) -> Option<CapturedCommit> {
        capture(conn, &self.root, &self.identity, commit, snapshot)
    }
}
pub(crate) async fn lock_checkout(
    orchestrator: &Arc<Orchestrator>,
    card: &str,
) -> Result<DeliveryCheckout, WorkflowBoardRequestError> {
    let root = {
        let conn = orchestrator
            .sink()
            .db()
            .lock()
            .map_err(|_| crate::workflow_board_types::db_lock_err())?;
        let card = legion_persistence::workflow_board_repo::get_card_detail(&conn, card)
            .map_err(crate::workflow_board_types::map_repo_err)?
            .card;
        crate::workflow_board_fs::resolve_card_workspace_root(&conn, &card)?
            .canonicalize()
            .map_err(|error| crate::workflow_board_types::internal(error.to_string()))?
    };
    let checkout = root
        .to_str()
        .and_then(crate::workflow_board_execute_admission::checkout_identity)
        .ok_or_else(|| {
            crate::workflow_board_types::internal("Acceptance checkout identity is unavailable")
        })?;
    let guard =
        crate::workflow_board_locks::acquire_checkout_dispatch(orchestrator, &checkout).await;
    Ok(DeliveryCheckout {
        root,
        identity: checkout,
        _guard: guard,
    })
}
pub(crate) struct CapturedCommit {
    root: PathBuf,
    checkout_identity: String,
    pub(crate) commit_sha: String,
    pub(crate) snapshot_digest: String,
    pub(crate) source_digest: String,
}
fn capture(
    conn: &Connection,
    root: &Path,
    expected_checkout: &str,
    commit: Option<&str>,
    snapshot: &str,
) -> Option<CapturedCommit> {
    let commit = commit?;
    if snapshot != legion_workflows::sha256_prefixed(format!("HEAD\0{commit}\0").as_bytes()) {
        return None;
    }
    let checkout = root
        .to_str()
        .and_then(crate::workflow_board_execute_admission::checkout_identity)?;
    if checkout != expected_checkout || root.canonicalize().ok().as_deref() != Some(root) {
        return None;
    }
    if crate::workflow_board_execute_admission::checkout_has_active_writer(conn, &checkout).ok()? {
        return None;
    }
    let before = capture_check_source_inputs(root).ok()?;
    let exact = crate::workflow_board::verify_accepted_commit_source(root, commit).ok()?;
    if exact != before {
        return None;
    }
    let proof = CapturedCommit {
        root: root.to_path_buf(),
        checkout_identity: checkout,
        commit_sha: commit.into(),
        snapshot_digest: snapshot.into(),
        source_digest: exact,
    };
    current(root, &proof).then_some(proof)
}
pub(crate) fn current(root: &Path, proof: &CapturedCommit) -> bool {
    root.canonicalize().ok().as_deref() == Some(proof.root.as_path())
        && root
            .to_str()
            .and_then(crate::workflow_board_execute_admission::checkout_identity)
            .as_deref()
            == Some(proof.checkout_identity.as_str())
        && resolve_head_commit_sha(root).as_deref() == Some(proof.commit_sha.as_str())
        && compute_product_snapshot_digest(root) == proof.snapshot_digest
        && capture_check_source_inputs(root).is_ok_and(|source| source == proof.source_digest)
}
pub(crate) fn ensure_current(
    root: &Path,
    proof: Option<&CapturedCommit>,
) -> Result<(), WorkflowBoardRequestError> {
    if proof.is_some_and(|proof| !current(root, proof)) {
        return Err(crate::workflow_board_types::internal(
            "Source changed before exact commit proof admission; refresh and accept current source",
        ));
    }
    Ok(())
}
