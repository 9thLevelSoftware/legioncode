use super::{CardRow, Connection, Origin, Result, blocked, digest, sql};
use legion_contracts::workflow_board::{
    WorkflowBoardReviewRemediationDisposition as Disposition,
    WorkflowBoardReviewRemediationQualification as Qualification,
};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Context {
    pub source_digest: Option<String>,
    pub snapshot_digest: Option<String>,
    pub spec_digest: Option<String>,
    pub plan_digest: Option<String>,
    pub tasks_digest: Option<String>,
    pub spec_approval_id: Option<String>,
    pub plan_approval_id: Option<String>,
    pub product_binding_digest: Option<String>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Fact {
    pub qualification: Qualification,
    pub origin_digest: String,
    pub context: Context,
    pub session: String,
}
pub(super) fn context(
    conn: &Connection,
    card: &CardRow,
    source: Option<&str>,
    snapshot: Option<&str>,
) -> Result<Context> {
    let approval = |gate: &str, artifact: Option<&str>| {
        conn.query_row("SELECT id FROM workflow_board_approvals WHERE card_id=?1 AND gate=?2 AND status='valid' AND artifact_digest=?3 ORDER BY rowid DESC LIMIT 1",params![card.card_id,gate,artifact],|r|r.get::<_,String>(0)).optional().map_err(sql)
    };
    let binding =
        super::super::product_governance::current_product_governance_binding(conn, &card.card_id);
    let product_binding_digest = match binding {
        Ok(binding) => binding.map(|b| digest(&b)).transpose()?,
        Err(_) => Some(digest(&"Product governing source is unavailable")?),
    };
    Ok(Context {
        source_digest: source.map(str::to_owned),
        snapshot_digest: snapshot.map(str::to_owned),
        spec_digest: card.spec_digest.clone(),
        plan_digest: card.plan_digest.clone(),
        tasks_digest: card.tasks_digest.clone(),
        spec_approval_id: approval("spec", card.spec_digest.as_deref())?,
        plan_approval_id: approval("plan", card.plan_digest.as_deref())?,
        product_binding_digest,
    })
}
pub(super) fn inferred_context(conn: &Connection, card: &CardRow) -> Result<Context> {
    let source:Option<String>=conn.query_row("SELECT c.source_digest FROM workflow_board_review_runs r JOIN workflow_board_review_source_captures c ON c.stage_run_id=r.stage_run_id WHERE r.card_id=?1 AND r.status='completed' AND r.source_capture_required=1 AND r.snapshot_digest=?2 ORDER BY r.rowid DESC LIMIT 1",params![card.card_id,card.product_snapshot_digest],|r|r.get(0)).optional().map_err(sql)?;
    context(
        conn,
        card,
        source.as_deref(),
        card.product_snapshot_digest.as_deref(),
    )
}
pub(super) fn capture_review_subject(
    conn: &Connection,
    card: &CardRow,
    review: &str,
) -> Result<()> {
    let capture:Option<(String,String)>=conn.query_row("SELECT c.source_digest,c.snapshot_digest FROM workflow_board_review_runs r JOIN workflow_board_review_source_captures c ON c.stage_run_id=r.stage_run_id WHERE r.id=?1 AND r.card_id=?2 AND r.source_capture_required=1",params![review,card.card_id],|r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(sql)?;
    if let Some((source, snapshot)) = capture {
        let subject = context(conn, card, Some(&source), Some(&snapshot))?;
        let raw =
            serde_json::to_string(&subject).map_err(|_| blocked("Review subject cannot encode"))?;
        conn.execute("INSERT OR IGNORE INTO workflow_board_review_remediation_review_subjects VALUES(?1,?2,?3)",params![review,card.card_id,raw]).map_err(sql)?;
        let retained:String=conn.query_row("SELECT subject_json FROM workflow_board_review_remediation_review_subjects WHERE review_id=?1 AND card_id=?2",params![review,card.card_id],|r|r.get(0)).map_err(sql)?;
        if retained != raw {
            return Err(blocked("Original Review accepted scope cannot be replaced"));
        }
    }
    Ok(())
}
pub(super) fn head(conn: &Connection, card: &str, finding: &str) -> Result<Option<(Fact, bool)>> {
    let row:Option<(String,String,bool)>=conn.query_row("SELECT q.qualification_id,q.record_json,q.invalidated FROM workflow_board_review_remediation_heads h JOIN workflow_board_review_remediation_qualifications q ON q.qualification_id=h.qualification_id AND q.card_id=h.card_id AND q.finding_id=h.finding_id WHERE h.card_id=?1 AND h.finding_id=?2",params![card,finding],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional().map_err(sql)?;
    row.map(|(id, raw, invalidated)| {
        if raw.len() > 65536 {
            return Err(blocked("Remediation qualification exceeds bounds"));
        }
        let fact: Fact = serde_json::from_str(&raw)
            .map_err(|_| blocked("Remediation qualification is malformed"))?;
        let mut unsigned = fact.clone();
        unsigned.qualification.qualification_digest.clear();
        if fact.qualification.qualification_id != id
            || fact.qualification.finding_id != finding
            || digest(&unsigned)? != fact.qualification.qualification_digest
        {
            return Err(blocked("Remediation qualification identity changed"));
        }
        Ok((fact, invalidated))
    })
    .transpose()
}
pub(super) fn current(
    conn: &Connection,
    card: &CardRow,
    origin: &Origin,
    context: &Context,
    fact: &Fact,
    invalidated: bool,
) -> Result<bool> {
    let valid = !invalidated
        && fact.origin_digest == digest(origin)?
        && fact.context == *context
        && fact.qualification.disposition != Disposition::Defer
        && (fact.qualification.disposition != Disposition::Fixed
            || super::evidence::valid(conn, card, origin, context, &fact.qualification).is_ok());
    if !valid && !invalidated && fact.qualification.disposition != Disposition::Defer {
        conn.execute("UPDATE workflow_board_review_remediation_qualifications SET invalidated=1 WHERE qualification_id=?1",[&fact.qualification.qualification_id]).map_err(sql)?;
    }
    Ok(valid)
}
pub fn invalidate_source(conn: &Connection, card: &str, source: Option<&str>) -> Result<()> {
    conn.execute("UPDATE workflow_board_review_remediation_qualifications SET invalidated=1 WHERE card_id=?1 AND invalidated=0 AND (?2 IS NULL OR json_extract(record_json,'$.context.sourceDigest') IS NOT ?2)",params![card,source]).map_err(sql)?;
    Ok(())
}
