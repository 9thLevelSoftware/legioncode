use super::super::{WriteTx, cards::load_card_row, decision_delegation::DecisionPrincipal};
use super::{Connection, Result, blocked, digest, origins, snapshot, sql, state};
use legion_contracts::workflow_board::{
    WorkflowBoardQualifyReviewFindingInput as Input,
    WorkflowBoardQualifyReviewFindingResult as Output,
    WorkflowBoardReviewRemediationDisposition as Disposition,
    WorkflowBoardReviewRemediationQualification as Qualification,
};
use rusqlite::{OptionalExtension, params};
pub fn qualify(
    conn: &Connection,
    input: &Input,
    actor: DecisionPrincipal<'_>,
    source: &str,
    snapshot_digest: &str,
    now_ms: i64,
    now: &str,
) -> Result<Output> {
    validate(input)?;
    let tx = WriteTx::begin(conn)?;
    if !crate::auth_records::active_human_session_grants(
        conn,
        actor.subject,
        actor.session,
        legion_contracts::permissions::EnvironmentScope::OrchestrationOperate,
        now_ms,
    )
    .map_err(|_| blocked("Human remediation authority unavailable"))?
    {
        return Err(blocked(
            "Current authenticated human operate grant is required for remediation",
        ));
    }
    let card = load_card_row(conn, input.card_id.as_str())?;
    if card.project_id != input.project_id.as_str() {
        return Err(blocked("Remediation finding belongs to another project"));
    }
    let request = digest(&(input, actor.subject, actor.session))?;
    if let Some((id,prior))=conn.query_row("SELECT qualification_id,request_digest FROM workflow_board_review_remediation_qualifications WHERE card_id=?1 AND command_id=?2",params![card.card_id,input.command_id],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?))).optional().map_err(sql)? {
        if prior!=request{return Err(blocked("Remediation command belongs to another exact request or actor"));}
        let output=Output {qualification_id:id.clone(),qualification_digest:load_digest(conn,&id)?,snapshot:snapshot(conn,&card,source,snapshot_digest)?};
        tx.commit()?;return Ok(output);
    }
    if card.revision
        != i64::try_from(input.expected_revision)
            .map_err(|_| blocked("Invalid remediation revision"))?
    {
        return Err(blocked("Remediation card revision changed"));
    }
    if !matches!(card.stage.as_str(), "execute" | "ship")
        || matches!(card.status.as_str(), "paused" | "shipped" | "completed")
        || card.archived_at.is_some()
    {
        return Err(blocked(
            "Qualify remediation on an active approved Execute or Ship card",
        ));
    }
    super::super::product_governance::validate_current_plan_product_governance(
        conn,
        &card.card_id,
    )?;
    let before = snapshot(conn, &card, source, snapshot_digest)?;
    if before.subject_digest != input.expected_subject_digest {
        return Err(blocked(
            "Original findings, accepted scope, source or evidence changed",
        ));
    }
    let origin = origins(conn, &card.card_id)?
        .into_iter()
        .find(|o| o.finding_id == input.finding_id)
        .ok_or_else(|| blocked("Finding is not a known native remediation obligation"))?;
    let context = state::context(conn, &card, Some(source), Some(snapshot_digest))?;
    if context.plan_approval_id.is_none()
        || context.spec_approval_id.is_none()
        || card.product_snapshot_digest.as_deref() != Some(snapshot_digest)
    {
        return Err(blocked(
            "Current exact accepted Spec, Plan and source snapshot are required",
        ));
    }
    let qualification = Qualification {
        qualification_id: format!("remediation-{}", uuid::Uuid::new_v4()),
        qualification_digest: String::new(),
        finding_id: input.finding_id.clone(),
        disposition: input.disposition,
        reason: input.reason.clone(),
        scope: input.scope.clone(),
        owner: input.owner.clone(),
        source_digest: source.into(),
        snapshot_digest: snapshot_digest.into(),
        spec_digest: card.spec_digest.clone(),
        plan_digest: card.plan_digest.clone(),
        tasks_digest: card.tasks_digest.clone(),
        verification_review_id: input.verification_review_id.clone(),
        check_receipt_ids: input.check_receipt_ids.clone(),
        qualified_by: actor.subject.into(),
        qualified_at: now.into(),
    };
    if input.disposition == Disposition::Fixed {
        super::evidence::valid(conn, &card, &origin, &context, &qualification)?;
    }
    let mut fact = state::Fact {
        qualification,
        origin_digest: digest(&origin)?,
        context,
        session: actor.session.into(),
    };
    fact.qualification.qualification_digest = digest(&fact)?;
    commit_qualification(conn, &card, input, actor, now, &request, &fact)?;
    let card = load_card_row(conn, &card.card_id)?;
    let output = Output {
        qualification_id: fact.qualification.qualification_id,
        qualification_digest: fact.qualification.qualification_digest,
        snapshot: snapshot(conn, &card, source, snapshot_digest)?,
    };
    tx.commit()?;
    Ok(output)
}
fn commit_qualification(
    conn: &Connection,
    card: &super::CardRow,
    input: &Input,
    actor: DecisionPrincipal<'_>,
    now: &str,
    request: &str,
    fact: &state::Fact,
) -> Result<()> {
    conn.execute("INSERT INTO workflow_board_review_remediation_qualifications(qualification_id,card_id,finding_id,command_id,request_digest,record_json) VALUES(?1,?2,?3,?4,?5,?6)",params![fact.qualification.qualification_id,card.card_id,input.finding_id,input.command_id,request,serde_json::to_string(&fact).map_err(|_|blocked("Remediation cannot encode"))?]).map_err(sql)?;
    conn.execute("INSERT INTO workflow_board_review_remediation_heads VALUES(?1,?2,?3) ON CONFLICT(card_id,finding_id) DO UPDATE SET qualification_id=excluded.qualification_id",params![card.card_id,input.finding_id,fact.qualification.qualification_id]).map_err(sql)?;
    let disposition = match input.disposition {
        Disposition::Fixed => "fix",
        Disposition::Dismiss => "dismiss",
        Disposition::AcceptRisk => "accept_risk",
        Disposition::Defer => "defer",
    };
    conn.execute("UPDATE workflow_board_review_findings SET disposition=?3,resolution_note=?4,resolved_by=?5,resolved_at=?6,updated_at=?6,status=CASE WHEN status='historical' THEN status ELSE 'resolved' END WHERE card_id=?1 AND id=?2",params![card.card_id,input.finding_id,disposition,input.reason,actor.subject,now]).map_err(sql)?;
    super::super::blocker_status::recompute_card_blocker_status(
        conn,
        card,
        card.revision + 1,
        "ready_for_ship",
        None,
        None,
        None,
        now,
    )?;
    super::super::invalidation::insert_revision_ledger(conn,&super::super::invalidation::RevisionWrite {
        revision_id:&format!("revision-{}",fact.qualification.qualification_id),card_id:&card.card_id,revision:card.revision+1,
        stage:&card.stage,kind:"review_remediation_qualified",summary:"Explicit native finding remediation qualification",
        spec_digest:card.spec_digest.as_deref(),plan_digest:card.plan_digest.as_deref(),payload_json:&serde_json::json!({"findingId":input.finding_id,"qualificationId":fact.qualification.qualification_id,"qualificationDigest":fact.qualification.qualification_digest}).to_string(),now})?;
    Ok(())
}
fn load_digest(conn: &Connection, id: &str) -> Result<String> {
    conn.query_row("SELECT json_extract(record_json,'$.qualification.qualificationDigest') FROM workflow_board_review_remediation_qualifications WHERE qualification_id=?1",[id],|r|r.get(0)).map_err(sql)
}
fn validate(input: &Input) -> Result<()> {
    for (value, max) in [
        (&input.command_id, 256),
        (&input.finding_id, 256),
        (&input.reason, 8192),
        (&input.scope, 4096),
    ] {
        if value.trim().is_empty() || value.len() > max {
            return Err(blocked(
                "Remediation requires bounded explicit identity, reason and scope",
            ));
        }
    }
    if input.disposition == Disposition::Defer
        && input
            .owner
            .as_deref()
            .is_none_or(|v| v.trim().is_empty() || v.len() > 512)
    {
        return Err(blocked(
            "Deferred remediation requires exact scope and owner and remains blocking",
        ));
    }
    if input.disposition != Disposition::Fixed
        && (!input.check_receipt_ids.is_empty() || input.verification_review_id.is_some())
    {
        return Err(blocked(
            "Only a fixed qualification can assert verified repair evidence",
        ));
    }
    Ok(())
}
