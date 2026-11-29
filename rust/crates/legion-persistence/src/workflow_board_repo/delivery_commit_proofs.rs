use super::{
    WorkflowBoardRepoError as Error, WriteTx,
    types_m3::{ApproveDeliveryInput, CardExecutionDetail},
};
use rusqlite::{Connection, params};
pub struct ExactDeliveryCommitProof<'a> {
    pub commit_sha: &'a str,
    pub snapshot_digest: &'a str,
    pub source_digest: &'a str,
}
pub fn approve_delivery_with_commit_proof(
    conn: &Connection,
    input: &ApproveDeliveryInput<'_>,
    proof: Option<&ExactDeliveryCommitProof<'_>>,
    now: &str,
) -> Result<CardExecutionDetail, Error> {
    let tx = WriteTx::begin(conn)?;
    let detail = super::approve_delivery(conn, input, now)?;
    if let Some(proof) = proof {
        let invalid = || {
            Error::PreconditionFailed(
                "Accepted commit proof does not bind the newly accepted source".into(),
            )
        };
        if input.commit_sha != Some(proof.commit_sha)
            || !crate::product_release_repo::git_integration::exact_commit(proof.commit_sha)
            || detail
                .planning
                .card_detail
                .card
                .product_snapshot_digest
                .as_deref()
                != Some(proof.snapshot_digest)
            || !proof
                .source_digest
                .strip_prefix("sha256:")
                .is_some_and(|value| {
                    value.len() == 64
                        && value
                            .bytes()
                            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
                })
        {
            return Err(invalid());
        }
        conn.execute("INSERT INTO workflow_board_delivery_commit_proofs(receipt_id,proof_version,boundary,commit_sha,snapshot_digest,source_digest) VALUES(?1,1,'raw-git-tree-endpoints-v1',?2,?3,?4)",params![input.delivery_receipt_id,proof.commit_sha,proof.snapshot_digest,proof.source_digest]).map_err(|source|Error::Sqlite{operation:"record_accepted_commit_proof",source})?;
    }
    tx.commit()?;
    Ok(detail)
}
