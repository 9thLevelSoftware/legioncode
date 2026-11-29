use super::{
    WorkflowBoardRepoError, types::CardRow, types_m2::AcMappingInput,
    types_m3::RecordManualAcceptanceInput,
};
use legion_contracts::workflow_board::{
    WorkflowBoardAcceptanceBoundary as Boundary, WorkflowBoardAcceptancePhase as Phase,
    WorkflowBoardAcceptanceProcedure as Procedure, WorkflowBoardExpectedObservation as Expected,
    validate_acceptance_procedure,
};
use rusqlite::{Connection, OptionalExtension as _, params};
type Result<T> = std::result::Result<T, WorkflowBoardRepoError>;
fn invalid(message: impl Into<String>) -> WorkflowBoardRepoError {
    WorkflowBoardRepoError::PreconditionFailed(message.into())
}
fn sql(error: rusqlite::Error) -> WorkflowBoardRepoError {
    WorkflowBoardRepoError::Sqlite {
        operation: "acceptance_procedure",
        source: error,
    }
}
fn spec_conditions(spec_json: &str) -> Result<Vec<(String, String)>> {
    let spec: serde_json::Value =
        serde_json::from_str(spec_json).map_err(|error| invalid(error.to_string()))?;
    let Some(criteria) = spec
        .get("acceptanceCriteria")
        .or_else(|| spec.get("ac"))
        .and_then(serde_json::Value::as_array)
    else {
        return Ok(Vec::new());
    };
    criteria
        .iter()
        .filter(|criterion| criterion.get("notApplicableWhen").is_some())
        .map(|criterion| {
            let criterion: legion_contracts::workflow_board::WorkflowBoardAcceptanceCriterion =
                serde_json::from_value(criterion.clone())
                    .map_err(|error| invalid(error.to_string()))?;
            Ok((
                criterion.id,
                criterion
                    .not_applicable_when
                    .ok_or_else(|| invalid("Invalid Spec applicability condition"))?,
            ))
        })
        .collect()
}

fn require_matching_condition(
    criterion: &str,
    condition: &str,
    procedure: Option<&Procedure>,
) -> Result<()> {
    if procedure.and_then(|value| value.applicability_condition.as_deref()) != Some(condition) {
        return Err(invalid(format!(
            "Acceptance criterion `{criterion}` requires the exact notApplicableWhen condition from the approved Spec"
        )));
    }
    Ok(())
}

pub(super) fn validate_declared_condition(
    spec_json: &str,
    criterion: &str,
    procedure: Option<&Procedure>,
) -> Result<()> {
    if let Some((_, condition)) = spec_conditions(spec_json)?
        .into_iter()
        .find(|(id, _)| id == criterion)
    {
        require_matching_condition(criterion, &condition, procedure)?;
    }
    Ok(())
}

pub(super) fn validate_plan_applicability(
    spec_json: &str,
    planning: &super::types_m2::CardPlanningDetail,
) -> Result<()> {
    for (id, condition) in spec_conditions(spec_json)? {
        if super::method_catalog::catalog(planning)?
            .iter()
            .any(|entry| entry.criterion_id == id)
        {
            continue;
        }
        let procedure = planning
            .ac_evidence
            .iter()
            .find(|mapping| mapping.criterion_id == id)
            .and_then(|mapping| mapping.acceptance_procedure_json.as_deref())
            .map(parse)
            .transpose()?;
        require_matching_condition(&id, &condition, procedure.as_ref())?;
    }
    Ok(())
}

pub(super) fn parse(raw: &str) -> Result<Procedure> {
    let value: Procedure = serde_json::from_str(raw).map_err(|error| invalid(error.to_string()))?;
    validate_acceptance_procedure(&value).map_err(invalid)?;
    Ok(value)
}
pub(super) fn validate_mapping(mapping: &AcMappingInput<'_>) -> Result<()> {
    if let Some(value) = mapping.acceptance_procedure {
        validate_acceptance_procedure(value).map_err(invalid)?;
        if matches!(
            value.expected_observation,
            Expected::StdoutEquals { .. } | Expected::CheckObservation { .. }
        ) && (mapping.method.trim() != "automated" || mapping.check_ids.is_empty())
        {
            return Err(invalid("Exact stdout requires linked planned checks"));
        }
        if mapping
            .procedure
            .is_some_and(|legacy| legacy.trim() != value.procedure.trim())
        {
            return Err(invalid(
                "Legacy procedure conflicts with explicit acceptance procedure",
            ));
        }
    }
    Ok(())
}
pub(super) fn digest(
    conn: &Connection,
    card: &str,
    mapping: &AcMappingInput<'_>,
    procedure: &Procedure,
) -> Result<String> {
    let mut checks = Vec::new();
    for id in mapping.check_ids {
        let argv:String=conn.query_row("SELECT argv_json FROM workflow_board_planned_checks WHERE card_id=?1 AND check_id=?2",params![card,id],|row|row.get(0)).map_err(sql)?;
        checks.push((id, argv));
    }
    let spec: Option<String> = conn
        .query_row(
            "SELECT spec_digest FROM workflow_board_cards WHERE card_id=?1",
            [card],
            |row| row.get(0),
        )
        .map_err(sql)?;
    let base = (
        mapping.criterion_id,
        mapping.method,
        &spec,
        procedure,
        mapping.command_argv,
        checks,
    );
    let bytes = if let Some(selection) =
        super::method_catalog::selected(conn, card, mapping.criterion_id)?
    {
        serde_json::to_vec(&(
            base,
            selection.catalog_digest,
            selection.method_id,
            selection.method_digest,
            selection.selection_id,
        ))
    } else {
        serde_json::to_vec(&base)
    }
    .map_err(|e| invalid(e.to_string()))?;
    Ok(super::invalidation_digests::compute_prefixed_sha256(&bytes))
}
fn require_selected_method(conn: &Connection, card: &CardRow, criterion: &str) -> Result<()> {
    let planning = super::get_card_planning_detail(conn, &card.card_id)?;
    if super::method_catalog::catalog(&planning)?
        .iter()
        .any(|entry| entry.criterion_id == criterion)
        && super::method_catalog::selected(conn, &card.card_id, criterion)?.is_none()
    {
        return Err(invalid(
            "Choose an approved acceptance method before recording its evidence",
        ));
    }
    Ok(())
}
pub(super) fn validate_manual(
    conn: &Connection,
    card: &CardRow,
    input: &RecordManualAcceptanceInput<'_>,
    verdict: &str,
) -> Result<Option<String>> {
    if super::component_assurance_evidence::is_assurance_criterion(
        conn,
        &card.card_id,
        input.criterion_id,
    )? {
        return Err(invalid(
            "Only the trusted component can record evidence for this Assurance criterion",
        ));
    }
    require_selected_method(conn, card, input.criterion_id)?;
    let row:Option<(String,Option<String>,Option<String>)>=conn.query_row("SELECT method,acceptance_procedure_json,procedure_digest FROM workflow_board_ac_evidence WHERE card_id=?1 AND criterion_id=?2",params![card.card_id,input.criterion_id],|row|Ok((row.get(0)?,row.get(1)?,row.get(2)?))).optional().map_err(sql)?;
    if verdict == "not_applicable"
        && let Some((_, condition)) = spec_conditions(&card.spec_json)?
            .into_iter()
            .find(|(id, _)| id == input.criterion_id)
    {
        let definition = row
            .as_ref()
            .and_then(|(_, raw, _)| raw.as_deref())
            .map(parse)
            .transpose()?;
        require_matching_condition(input.criterion_id, &condition, definition.as_ref())?;
    }
    let Some((method, Some(raw), digest)) = row else {
        return Ok(None);
    };
    let digest =
        digest.ok_or_else(|| invalid("Explicit acceptance procedure digest is missing"))?;
    let definition = parse(&raw)?;
    let check_observation = matches!(
        definition.expected_observation,
        Expected::CheckObservation { .. }
    );
    if method == "automated" && !check_observation {
        return Err(invalid(
            "Automated acceptance procedures require trusted runner evidence",
        ));
    }
    if definition.phase != Phase::PreDelivery
        || definition.boundary != Boundary::Real
        || input.boundary != Some("real")
    {
        return Err(invalid(
            "Only real pre-delivery observations can satisfy change-card acceptance; later observations remain pending for release verification",
        ));
    }
    if !matches!(
        definition.expected_observation,
        Expected::Observation { .. } | Expected::CheckObservation { .. }
    ) {
        return Err(invalid("Human evidence cannot satisfy a runner predicate"));
    }
    if input.expected_procedure_digest != Some(digest.as_str())
        || input.expected_product_snapshot_digest.is_none()
        || input.expected_product_snapshot_digest != card.product_snapshot_digest.as_deref()
    {
        return Err(invalid(
            "Observation must bind the exact approved procedure and current product snapshot",
        ));
    }
    let approved:bool=conn.query_row("SELECT EXISTS(SELECT 1 FROM workflow_board_approvals WHERE card_id=?1 AND gate='plan' AND status='valid' AND artifact_digest=?2)",params![card.card_id,card.plan_digest],|row|row.get(0)).map_err(sql)?;
    if !approved {
        return Err(invalid(
            "Approve the exact acceptance procedure in the current Plan before recording evidence",
        ));
    }
    if input
        .note
        .is_none_or(|s| s.trim().is_empty() || s.len() > 8192)
    {
        return Err(invalid(
            "Explicit procedures require a bounded actual observation for every result",
        ));
    }
    if method == "external" && input.evidence_ref.is_none_or(|s| s.trim().is_empty()) {
        return Err(invalid(
            "External procedure observations require an evidence origin reference",
        ));
    }
    if verdict == "not_applicable"
        && (definition.applicability_condition.is_none()
            || input
                .applicability_observation
                .is_none_or(|s| s.trim().is_empty() || s.len() > 8192))
    {
        return Err(invalid(
            "Not applicable requires the approved applicability condition and a qualifying actual applicability observation",
        ));
    }
    if check_observation {
        validate_check_claim(conn, card, input, verdict, &method, &definition)?;
    }
    Ok(Some(digest))
}
fn validate_check_claim(
    conn: &Connection,
    card: &CardRow,
    input: &RecordManualAcceptanceInput<'_>,
    verdict: &str,
    method: &str,
    definition: &Procedure,
) -> Result<()> {
    if method != "automated" {
        return Err(invalid(
            "Check observation requires the approved automated method",
        ));
    }
    super::check_observation::validate_checks(conn, card, input.criterion_id)?;
    if verdict == "not_applicable" {
        let condition = spec_conditions(&card.spec_json)?
            .into_iter()
            .find(|(id, _)| id == input.criterion_id)
            .ok_or_else(|| {
                invalid("Check-observation N/A requires an exact Spec applicability condition")
            })?
            .1;
        require_matching_condition(input.criterion_id, &condition, Some(definition))?;
        super::check_observation::validate_reference(
            conn,
            &card.card_id,
            input.criterion_id,
            input.evidence_ref,
        )?;
    }
    Ok(())
}

pub(super) enum AutomaticPredicate {
    Legacy,
    ExitCode,
    StdoutDigest(String),
    CheckObservation,
    Unsupported,
}

pub(super) fn automatic_predicate(raw: Option<&str>) -> Result<AutomaticPredicate> {
    let Some(raw) = raw else {
        return Ok(AutomaticPredicate::Legacy);
    };
    let value = parse(raw)?;
    if value.phase != Phase::PreDelivery
        || value.boundary != Boundary::Real
        || !value.fixtures.is_empty()
    {
        return Ok(AutomaticPredicate::Unsupported);
    }
    Ok(match value.expected_observation {
        Expected::CheckObservation { .. } => AutomaticPredicate::CheckObservation,
        Expected::ExitCode { exit_code: 0 } => AutomaticPredicate::ExitCode,
        Expected::StdoutEquals { text } => AutomaticPredicate::StdoutDigest(
            super::invalidation_digests::compute_prefixed_sha256(text.as_bytes()),
        ),
        _ => AutomaticPredicate::Unsupported,
    })
}

pub(super) fn append_fact(
    conn: &Connection,
    card: &str,
    criterion: &str,
    id: &str,
    observed_by: &str,
    now: &str,
) -> Result<()> {
    let raw:Option<(String,String)>=conn.query_row("SELECT acceptance_procedure_json,procedure_digest FROM workflow_board_ac_evidence WHERE card_id=?1 AND criterion_id=?2 AND acceptance_procedure_json IS NOT NULL AND procedure_digest IS NOT NULL",params![card,criterion],|row|Ok((row.get(0)?,row.get(1)?))).optional().map_err(sql)?;
    let Some((definition, digest)) = raw else {
        return Ok(());
    };
    let definition = parse(&definition)?;
    let row = super::get_card_planning_detail(conn, card)?;
    let ac = row
        .ac_evidence
        .iter()
        .find(|ac| ac.criterion_id == criterion)
        .ok_or_else(|| invalid("Acceptance mapping disappeared"))?;
    let check_ids: Vec<String> =
        serde_json::from_str(&ac.check_ids_json).map_err(|e| invalid(e.to_string()))?;
    let receipts: Vec<_> = row
        .planned_checks
        .iter()
        .filter(|check| check_ids.contains(&check.check_id))
        .filter_map(|check| check.last_receipt_id.clone())
        .collect();
    let approved = row
        .card_detail
        .approvals
        .iter()
        .find(|approval| approval.gate == "plan" && approval.status == "valid")
        .map(|approval| approval.id.clone());
    let record = serde_json::json!({"selectedMethod":super::method_catalog::selected(conn,card,criterion)?,"criterionId":criterion,"definition":definition,"procedureDigest":digest,"planApprovalId":approved,"method":ac.method,"result":ac.status,"actualObservation":ac.observation_note,"applicabilityObservation":ac.applicability_observation,"boundary":ac.observed_boundary,"productSnapshotDigest":ac.product_snapshot_digest,"specDigest":row.card_detail.card.spec_digest,"planDigest":row.card_detail.card.plan_digest,"checkReceiptIds":receipts,"evidenceRef":ac.evidence_ref,"evidenceDigest":ac.evidence_digest,"observedBy":observed_by,"observedAt":now});
    let json = serde_json::to_string(&record).map_err(|e| invalid(e.to_string()))?;
    if json.len() > 1_048_576 {
        return Err(invalid("Acceptance observation exceeds 1 MiB"));
    }
    conn.execute("INSERT INTO workflow_board_acceptance_observations(observation_id,card_id,criterion_id,procedure_digest,record_json,observed_at) VALUES(?1,?2,?3,?4,?5,?6)",params![id,card,criterion,digest,json,now]).map_err(sql)?;
    Ok(())
}

pub(super) fn evidence_current(ac: &super::types_m2::AcEvidenceRow) -> bool {
    let Some(raw) = &ac.acceptance_procedure_json else {
        return true;
    };
    let Ok(definition) = parse(raw) else {
        return false;
    };
    definition.phase == Phase::PreDelivery
        && definition.boundary == Boundary::Real
        && ac.procedure_digest.is_some()
        && ac.observed_procedure_digest == ac.procedure_digest
        && ac.observed_boundary.as_deref() == Some("real")
        && ac
            .observation_note
            .as_ref()
            .is_some_and(|note| !note.trim().is_empty())
        && (ac.status != "not_applicable"
            || (definition.applicability_condition.is_some()
                && ac
                    .applicability_observation
                    .as_ref()
                    .is_some_and(|note| !note.trim().is_empty())))
}
