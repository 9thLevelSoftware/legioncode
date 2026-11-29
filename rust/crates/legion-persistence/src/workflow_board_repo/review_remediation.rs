use super::{
    WorkflowBoardRepoError as Error, invalidation_digests::compute_prefixed_sha256 as hash,
    types::CardRow,
};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
type Result<T> = std::result::Result<T, Error>;
#[path = "review_remediation_evidence.rs"]
mod evidence;
#[path = "review_remediation_qualify.rs"]
mod qualification;
#[path = "review_remediation_state.rs"]
mod state;
#[path = "review_remediation_snapshot.rs"]
mod view;
pub use qualification::qualify;
pub use state::invalidate_source;
pub use view::{pending, snapshot};
fn blocked(message: &str) -> Error {
    Error::PreconditionFailed(message.into())
}
fn sql(source: rusqlite::Error) -> Error {
    Error::Sqlite {
        operation: "review_remediation",
        source,
    }
}
fn digest(value: &impl Serialize) -> Result<String> {
    Ok(hash(&serde_json::to_vec(value).map_err(|_| {
        blocked("Remediation evidence cannot encode")
    })?))
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FindingOrigin {
    schema_version: u32,
    finding_id: String,
    origin_review_id: String,
    summary: String,
    severity: String,
    finding_json: serde_json::Value,
    source_digest: Option<String>,
    snapshot_digest: Option<String>,
    spec_digest: Option<String>,
    plan_digest: Option<String>,
    tasks_digest: Option<String>,
    #[serde(default)]
    thread_id: Option<String>,
    recovery_reason: Option<String>,
}
type Origin = FindingOrigin;
pub fn capture_review(conn: &Connection, card: &CardRow, review: &str) -> Result<()> {
    state::capture_review_subject(conn, card, review)?;
    conn.execute("INSERT OR IGNORE INTO workflow_board_review_remediation_obligations(card_id,finding_id,origin_review_id,record_json)
        SELECT f.card_id,f.id,r.id,json_object('schemaVersion',1,'findingId',f.id,'originReviewId',r.id,'summary',f.message,'severity',f.severity,
        'findingJson',json_object('id',f.id,'severity',f.severity,'criterionId',f.criterion_id,'filePath',f.file_path,'line',f.line,'message',f.message),
        'sourceDigest',c.source_digest,'snapshotDigest',r.snapshot_digest,'specDigest',?3,'planDigest',?4,'tasksDigest',?5,'threadId',r.thread_id,
        'recoveryReason',CASE WHEN s.stage='review' AND s.card_id=f.card_id AND s.thread_id=r.thread_id AND c.snapshot_digest=r.snapshot_digest AND c.source_digest IS NOT NULL THEN NULL ELSE 'Native Review identity or immutable source capture is incomplete; explicitly requalify this finding' END)
        FROM workflow_board_review_findings f JOIN workflow_board_review_runs r ON r.id=f.review_run_id
        LEFT JOIN workflow_board_stage_runs s ON s.id=r.stage_run_id LEFT JOIN workflow_board_review_source_captures c ON c.stage_run_id=r.stage_run_id
        WHERE f.card_id=?1 AND r.id=?2 AND r.source_capture_required=1",params![card.card_id,review,card.spec_digest,card.plan_digest,card.tasks_digest]).map_err(sql)?;
    Ok(())
}
fn origins(conn: &Connection, card: &str) -> Result<Vec<Origin>> {
    let mut query=conn.prepare_cached("SELECT finding_id,origin_review_id,record_json FROM workflow_board_review_remediation_obligations WHERE card_id=?1 ORDER BY finding_id LIMIT 257").map_err(sql)?;
    let rows = query
        .query_map([card], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })
        .map_err(sql)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(sql)?;
    if rows.len() > 256 {
        return Err(blocked(
            "Native remediation obligations exceed the bounded page; recovery is required",
        ));
    }
    rows.into_iter()
        .map(|(id, review, raw)| {
            if raw.len() > 65536 {
                return Err(blocked("Original finding identity exceeds bounds"));
            }
            let origin: Origin = serde_json::from_str(&raw)
                .map_err(|_| blocked("Original finding identity is malformed"))?;
            if origin.schema_version != 1
                || origin.finding_id != id
                || origin.origin_review_id != review
            {
                return Err(blocked("Original finding identity changed"));
            }
            Ok(origin)
        })
        .collect()
}
pub fn managed(conn: &Connection, card: &str, finding: &str) -> Result<bool> {
    conn.query_row("SELECT EXISTS(SELECT 1 FROM workflow_board_review_remediation_obligations WHERE card_id=?1 AND finding_id=?2)",params![card,finding],|r|r.get(0)).map_err(sql)
}
