use super::{Connection, Phase, Receipt, Result, WriteTx, invalid, load, signed, validation};
use rusqlite::{OptionalExtension, params};
use std::path::Path;

pub struct Pending {
    receipt: Receipt,
    root: Option<std::path::PathBuf>,
}
impl Pending {
    pub fn receipt(&self) -> &Receipt {
        &self.receipt
    }
    pub fn canonical_root(&self) -> Option<&Path> {
        self.root.as_deref()
    }
}
pub fn get_for_project(conn: &Connection, project: &str, id: &str) -> Result<Option<Receipt>> {
    let id:Option<String>=conn.query_row("SELECT claim_id FROM product_integration_ref_journal WHERE project_id=?1 AND claim_id=?2",params![project,id],|r|r.get(0)).optional()?;
    id.map(|id| super::get(conn, &id)?.ok_or_else(|| invalid("Integration claim disappeared")))
        .transpose()
}
pub fn pending_for_project(conn: &Connection, project: &str, id: &str) -> Result<Option<Pending>> {
    let Some(receipt) = get_for_project(conn, project, id)? else {
        return Ok(None);
    };
    let row =
        load(conn, &receipt.claim_id)?.ok_or_else(|| invalid("Integration claim disappeared"))?;
    Ok(Some(Pending {
        receipt,
        root: row.root,
    }))
}
pub fn recently_reconciled(conn: &Connection, project: &str) -> Result<Vec<Receipt>> {
    let mut query=conn.prepare_cached("SELECT j.claim_id FROM product_integration_ref_journal j JOIN product_integration_ref_reconciliations r ON r.claim_id=j.claim_id WHERE j.project_id=?1 AND j.phase='reconciled' ORDER BY r.rowid DESC LIMIT 20")?;
    let ids = query
        .query_map([project], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    ids.into_iter()
        .map(|id| super::get(conn, &id)?.ok_or_else(|| invalid("Reconciled receipt disappeared")))
        .collect()
}
pub fn unresolved(conn: &Connection, project: &str) -> Result<Vec<Pending>> {
    let mut query=conn.prepare_cached("SELECT claim_id FROM product_integration_ref_journal WHERE project_id=?1 AND phase IN ('claimed','inDoubt') ORDER BY rowid DESC LIMIT 21")?;
    let ids = query
        .query_map([project], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    ids.into_iter()
        .map(|id| {
            let row = load(conn, &id)?.ok_or_else(|| invalid("Integration claim disappeared"))?;
            Ok(Pending {
                receipt: row.receipt,
                root: row.root,
            })
        })
        .collect()
}
pub struct ReconcileInput<'a> {
    pub project_id: &'a str,
    pub claim_id: &'a str,
    pub expected_receipt_digest: &'a str,
    pub observed_commit: &'a str,
    pub actor: &'a str,
    pub session: &'a str,
    pub now_ms: i64,
    pub now: &'a str,
}
const NOTE: &str = "Observed desired target; writer unknown";
pub fn reconcile_observed(conn: &Connection, input: &ReconcileInput<'_>) -> Result<Receipt> {
    validation::text(input.now, 128)?;
    let tx = WriteTx::begin(conn)?;
    super::super::native_check::authority(conn, input.actor, input.session, input.now_ms)?;
    let prior = get_for_project(conn, input.project_id, input.claim_id)?
        .ok_or_else(|| invalid("Unresolved integration claim is outside this project"))?;
    let row =
        load(conn, input.claim_id)?.ok_or_else(|| invalid("Integration claim disappeared"))?;
    if prior.receipt_digest != input.expected_receipt_digest
        || !matches!(prior.phase, Phase::Claimed | Phase::InDoubt)
        || row.root.is_none()
        || input.observed_commit != prior.subject.desired_commit
    {
        return Err(invalid(
            "Reconciliation requires the exact current unresolved claim and independently observed desired target",
        ));
    }
    let prior_json = serde_json::to_string(&prior)?;
    let mut receipt = prior.clone();
    receipt.phase = Phase::Reconciled;
    receipt.observed_commit = Some(input.observed_commit.into());
    receipt.note = Some(NOTE.into());
    receipt.settled_at = Some(input.now.into());
    validation::receipt(&receipt)?;
    let receipt = signed(receipt)?;
    let fact = serde_json::json!({"schemaVersion":"legioncode-integration-ref-reconciliation/v1",
        "projectId":input.project_id,"claimId":input.claim_id,"priorReceiptDigest":prior.receipt_digest,
        "priorPhase":prior.phase,"observedCommit":input.observed_commit,"observedBy":input.actor,
        "observedBySession":input.session,"observedAt":input.now,"note":NOTE,"receiptDigest":receipt.receipt_digest});
    conn.execute(
        "INSERT INTO product_integration_ref_reconciliations VALUES(?1,?2,?3)",
        params![input.claim_id, prior_json, serde_json::to_string(&fact)?],
    )?;
    let changed=conn.execute("UPDATE product_integration_ref_journal SET phase='reconciled',record_json=?3 WHERE project_id=?1 AND claim_id=?2 AND phase IN ('claimed','inDoubt') AND json_extract(record_json,'$.receiptDigest')=?4",params![input.project_id,input.claim_id,serde_json::to_string(&receipt)?,input.expected_receipt_digest])?;
    if changed != 1 {
        return Err(invalid("Integration claim changed during reconciliation"));
    }
    tx.commit()?;
    Ok(receipt)
}
