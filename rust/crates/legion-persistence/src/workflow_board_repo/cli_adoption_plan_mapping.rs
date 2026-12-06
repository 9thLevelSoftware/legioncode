use super::{
    WorkflowBoardRepoError as Error, WriteTx,
    cli_adoption_receipts::{self as drafts, Phase, Receipt, RecordInput},
    decision_delegation::DecisionPrincipal,
};
use legion_contracts::workflow_board::{
    WorkflowBoardCliAdoptionDraft as Draft, WorkflowBoardCliPlanObligations as Manifest,
};
use rusqlite::{Connection, OptionalExtension as _, params};
use serde::Serialize;
use serde_json::{Value, json};
#[path = "cli_adoption_plan_equivalence.rs"]
mod equivalence;
type Result<T> = std::result::Result<T, Error>;
#[derive(Debug, Clone)]
pub struct ConfirmPlanMappingInput {
    pub receipt_id: String,
    pub card_id: String,
    pub expected_revision: i64,
    pub expected_plan_digest: String,
    pub expected_manifest_digest: String,
    pub predecessor_receipt_id: Option<String>,
    pub spec_receipt_id: String,
}
fn blocked(message: &str) -> Error {
    Error::PreconditionFailed(message.into())
}
fn sql(source: rusqlite::Error) -> Error {
    Error::Sqlite {
        operation: "confirmed_cli_plan_mapping",
        source,
    }
}
fn value(value: &impl Serialize) -> Result<Value> {
    serde_json::to_value(value).map_err(|_| blocked("Plan mapping subject cannot be encoded"))
}
fn hash(value: &impl Serialize) -> Result<String> {
    Ok(super::invalidation_digests::compute_prefixed_sha256(
        &serde_json::to_vec(value)
            .map_err(|_| blocked("Plan mapping subject cannot be encoded"))?,
    ))
}
fn adoption(conn: &Connection, card: &str) -> Result<Option<Draft>> {
    let Some(import) = super::get_cli_import_by_card(conn, card)? else {
        return Ok(None);
    };
    let provenance: Value = serde_json::from_str(&import.import_provenance_json)
        .map_err(|_| blocked("CLI provenance is malformed"))?;
    if !provenance.is_object() {
        return Err(blocked("CLI provenance is malformed"));
    }
    let Some(raw) = provenance.get("adoption") else {
        return Ok(None);
    };
    let draft: Draft =
        serde_json::from_value(raw.clone()).map_err(|_| blocked("CLI adoption is malformed"))?;
    if draft.source_digest != import.source_digest
        || draft.preparation_source.spec_id != import.source_cli_spec_id
    {
        return Err(blocked("CLI adopted source is stale"));
    }
    Ok(Some(draft))
}
pub fn source_omits_granularity(draft: &Draft) -> bool {
    draft.plan_obligations.as_ref().is_some_and(|manifest| {
        manifest.obligations.iter().any(|row| {
            row.key == "strategy/granularity"
                && row.payload.as_ref() == Some(&json!({"present": false}))
        })
    })
}

pub(super) fn adoption_omits_granularity(conn: &Connection, card: &str) -> Result<bool> {
    Ok(adoption(conn, card)?
        .as_ref()
        .is_some_and(source_omits_granularity))
}

fn manifest(draft: &Draft) -> Result<&Manifest> {
    let manifest = draft
        .plan_obligations
        .as_ref()
        .ok_or_else(|| blocked("Exact Plan source manifest unavailable"))?;
    let mut unsigned = manifest.clone();
    unsigned.digest.clear();
    let absence = manifest
        .obligations
        .iter()
        .filter(|row| {
            row.blockers
                .iter()
                .any(|blocker| blocker.code == "source_field_absent")
        })
        .count();
    if manifest.digest != hash(&unsigned)?
        || manifest.source_digest != draft.source_digest
        || manifest.proposal_digest != draft.preparation_proposal_digest
        || manifest.spec_id != draft.preparation_source.spec_id
        || manifest.selected_spec.is_none()
        || manifest.unavailable_count != absence
        || manifest.obligations.is_empty()
        || manifest.obligations.len() > 256
        || serde_json::to_vec(manifest)
            .map_err(|_| blocked("Plan manifest unavailable"))?
            .len()
            > 256 * 1024
    {
        return Err(blocked(
            "Plan manifest is incomplete, stale, oversized or malformed",
        ));
    }
    let mut keys = std::collections::BTreeSet::new();
    for row in &manifest.obligations {
        let payload = row
            .payload
            .as_ref()
            .ok_or_else(|| blocked("Plan obligation payload is unavailable"))?;
        let comparison = super::cli_adoption_comparison_mapping::exact_plan_row(draft, row)?;
        if row.digest != hash(payload)?
            || serde_json::to_vec(payload)
                .map_err(|_| blocked("Plan obligation unavailable"))?
                .len()
                > 16 * 1024
            || !keys.insert(&row.key)
            || !row.source_refs.iter().any(|source| {
                source.path == draft.preparation_source.path
                    && source.digest == draft.preparation_source.digest
            })
            || row.blockers.iter().any(|blocker| {
                !(matches!(
                    blocker.code.as_str(),
                    "native_plan_mapping_required" | "source_field_absent"
                ) || comparison && blocker.code == "unsupported_source_extension")
            })
        {
            return Err(blocked(
                "Plan obligation identity or supported boundary is malformed",
            ));
        }
    }
    Ok(manifest)
}
fn evidence(conn: &Connection, card: &str, draft: &Draft) -> Result<Value> {
    let manifest = manifest(draft)?;
    let spec = super::cli_adoption_spec_mapping::require_approved(conn, card)?
        .ok_or_else(|| blocked("Current approved confirmed Spec ancestry is required"))?;
    if spec.input.mapping_evidence["planManifestDigest"] != manifest.digest {
        return Err(blocked(
            "Confirmed Spec does not bind this pending Plan manifest",
        ));
    }
    let planning = super::get_card_planning_detail(conn, card)?;
    let authored: legion_contracts::workflow_board::WorkflowBoardPlanDocument =
        serde_json::from_str(
            planning
                .card_detail
                .card
                .plan_json
                .as_deref()
                .ok_or_else(|| blocked("Authored Plan is unavailable"))?,
        )
        .map_err(|_| blocked("Authored Plan is malformed"))?;
    let assurance = if authored
        .acceptance_method_catalog
        .as_ref()
        .is_some_and(|entries| {
            entries.iter().any(|entry| {
                entry.methods.iter().any(|method| {
                    method.kind == legion_contracts::workflow_board::AcceptanceMethodKind::Assurance
                })
            })
        }) {
        let binding =
            super::cli_adoption_assurance_method::require_catalog(conn, card, draft, &authored)?;
        if spec.input.mapping_evidence["assuranceBindingDigest"] != binding.binding_digest {
            return Err(blocked(
                "Approved Spec Assurance binding differs from current Plan",
            ));
        }
        Some(binding)
    } else {
        None
    };
    let completion = if (assurance.is_none()
        || super::cli_adoption_method_completion::has_source_automated_method(manifest))
        && authored
            .acceptance_method_catalog
            .as_ref()
            .is_some_and(|c| !c.is_empty())
    {
        Some(super::cli_adoption_method_completion::require_current(
            conn, card, manifest, &authored,
        )?)
    } else {
        None
    };
    equivalence::validate(&planning, draft, manifest)?;
    let (approval,metadata):(String,String)=conn.query_row("SELECT id,metadata_json FROM workflow_board_approvals WHERE card_id=?1 AND gate='spec' AND status='valid' AND spec_digest=?2 ORDER BY revision DESC LIMIT 1",params![card,planning.card_detail.card.spec_digest],|row|Ok((row.get(0)?,row.get(1)?))).map_err(sql)?;
    let mut evidence = json!({"schemaVersion":"legioncode-cli-plan-equivalence/v1","manifestDigest":manifest.digest,"planJsonDigest":hash(&planning.card_detail.card.plan_json)?,"nativeDesignDigest":design_digest(&planning)?,"specReceiptId":spec.input.receipt_id,"specReceiptDigest":spec.digest,"specApprovalId":approval,"specApprovalMetadataDigest":hash(&metadata)?,"rows":manifest.obligations.iter().map(|row|json!({"kind":row.kind,"key":row.key,"sourceDigest":row.digest,"verdict":if assurance.is_some() && row.key.starts_with("acceptanceMappings/"){"nativeAssuranceBound"}else if completion.is_some() && row.key.starts_with("acceptanceMappings/"){"nativeCompletionConfirmed"}else if row.key.starts_with("planArtifacts/") && row.key.ends_with("/version") && row.payload.as_ref()==Some(&json!({"present":false})){"assignedInitialVersion"}else if row.blockers.iter().any(|blocker|blocker.code=="source_field_absent"){"equivalentAbsence"}else{"equivalent"}})).collect::<Vec<_>>()});
    if let Some(completion) = completion {
        evidence["methodCompletionSubject"] = value(&completion)?;
    }
    if let Some(assurance) = assurance {
        evidence["assuranceBindingDigest"] = json!(assurance.binding_digest);
        if assurance.subjects.len() == 1 {
            evidence["assuranceSourceSubject"] = value(&assurance.subjects[0])?;
        } else {
            evidence["assuranceSourceSubjects"] = value(&assurance.subjects)?;
        }
    }
    record_probe_augmentation(&mut evidence, manifest, &authored)?;
    record_retirement_augmentation(&mut evidence, &authored)?;
    record_ordered_testing_augmentation(&mut evidence, &authored)?;
    Ok(evidence)
}
fn record_ordered_testing_augmentation(
    evidence: &mut Value,
    plan: &legion_contracts::workflow_board::WorkflowBoardPlanDocument,
) -> Result<()> {
    let facts: Vec<_> = plan.tasks.iter().filter_map(|task| {
        let declaration = task.testing_intent.as_ref()?.order_evidence()?;
        Some(json!({"taskId":task.task_id,"testingMethod":task.testing_method,"orderEvidence":declaration}))
    }).collect();
    if !facts.is_empty() {
        evidence["nativeOrderedTestingAugmentation"] =
            json!({"verdict":"explicitNativeAugmentation","digest":hash(&facts)?,"facts":facts});
    }
    Ok(())
}
fn record_retirement_augmentation(
    evidence: &mut Value,
    plan: &legion_contracts::workflow_board::WorkflowBoardPlanDocument,
) -> Result<()> {
    if plan.strategy
        == Some(legion_contracts::workflow_board::WorkflowBoardPlanningStrategy::ExpandContract)
    {
        let metadata = plan
            .strategy_metadata
            .as_ref()
            .ok_or_else(|| blocked("Migration metadata required"))?;
        let augmentation = json!({"compatibilityTaskIds":metadata.compatibility_task_ids,"transitionTaskIds":metadata.transition_task_ids,"retirementPrereq":metadata.retirement_prereq,"taskChecks":metadata.retirement_gate().map(|gate| &gate.task_checks)});
        evidence["nativeRetirementAugmentation"] = json!({"verdict":"explicitNativeAugmentation","digest":hash(&augmentation)?,"facts":augmentation});
    }
    Ok(())
}
fn record_probe_augmentation(
    evidence: &mut Value,
    manifest: &Manifest,
    plan: &legion_contracts::workflow_board::WorkflowBoardPlanDocument,
) -> Result<()> {
    let source = manifest
        .obligations
        .iter()
        .find(|row| row.key == "strategy")
        .and_then(|row| row.payload.as_ref())
        .and_then(|payload| payload.get("value"));
    if source.is_some_and(|source| {
        source["kind"] == "risk-first" && source.pointer("/risk/probeExitCriterion").is_none()
    }) {
        let exit = plan
            .strategy_metadata
            .as_ref()
            .and_then(|metadata| metadata.probe_exit_criterion())
            .ok_or_else(|| blocked("Explicit native probe exit is required"))?;
        evidence["nativeProbeExitAugmentation"] = value(exit)?;
        if let Some(rows) = evidence["rows"].as_array_mut() {
            for row in rows
                .iter_mut()
                .filter(|row| row["key"] == "strategy/risk/probeExitCriterion")
            {
                row["verdict"] = json!("explicitNativeAugmentation");
            }
        }
    }
    Ok(())
}
fn design_digest(planning: &super::types_m2::CardPlanningDetail) -> Result<String> {
    let design = planning
        .plan_design
        .as_ref()
        .ok_or_else(|| blocked("Native Plan design is unavailable"))?;
    hash(
        &json!({"lenses":design.lenses_json,"alternatives":design.alternatives_json,"selected":design.selected_alternative_id,"rationale":design.selection_rationale,"comparisonRevision":design.comparison_revision_count,"strategy":design.strategy,"strategyRationale":design.strategy_rationale,"strategyMetadata":design.strategy_metadata_json,"granularity":design.granularity,"designDigest":design.design_digest,"cardDesignDigest":planning.card_detail.card.design_digest}),
    )
}
pub fn confirm(
    conn: &Connection,
    input: &ConfirmPlanMappingInput,
    actor: DecisionPrincipal<'_>,
    now: &str,
) -> Result<Receipt> {
    let tx = WriteTx::begin(conn)?;
    let draft = adoption(conn, &input.card_id)?
        .ok_or_else(|| blocked("Plan confirmation requires an adopted draft"))?;
    let evidence = evidence(conn, &input.card_id, &draft)?;
    if evidence["manifestDigest"] != input.expected_manifest_digest
        || evidence["specReceiptId"] != input.spec_receipt_id
    {
        return Err(blocked(
            "Plan manifest or approved Spec ancestry changed before confirmation",
        ));
    }
    let command = RecordInput {
        receipt_id: input.receipt_id.clone(),
        card_id: input.card_id.clone(),
        expected_revision: input.expected_revision,
        phase: Phase::Plan,
        source_digest: draft.source_digest,
        proposal_digest: draft.preparation_proposal_digest,
        subject_digest: input.expected_plan_digest.clone(),
        predecessor_receipt_id: input.predecessor_receipt_id.clone(),
        spec_receipt_id: Some(input.spec_receipt_id.clone()),
        mapping_evidence: evidence.clone(),
    };
    if let Some(receipt) = drafts::replay_confirmed(conn, &command, actor, now)? {
        return Ok(receipt);
    }
    let receipt = drafts::record(conn, &command, actor, now)?;
    conn.execute("INSERT INTO workflow_board_cli_plan_mapping_confirmations(receipt_id,receipt_digest,manifest_digest) VALUES(?1,?2,?3)",params![receipt.input.receipt_id,receipt.digest,input.expected_manifest_digest]).map_err(sql)?;
    conn.execute(
        "UPDATE workflow_board_cards SET updated_at=?2 WHERE card_id=?1",
        params![input.card_id, receipt.recorded_at],
    )
    .map_err(sql)?;
    tx.commit()?;
    Ok(receipt)
}
fn confirmed(conn: &Connection, receipt: &Receipt, evidence: &Value) -> Result<()> {
    let exists:bool=conn.query_row("SELECT EXISTS(SELECT 1 FROM workflow_board_cli_plan_mapping_confirmations WHERE receipt_id=?1 AND receipt_digest=?2 AND manifest_digest=?3)",params![receipt.input.receipt_id,receipt.digest,evidence["manifestDigest"].as_str()],|row|row.get(0)).map_err(sql)?;
    if !exists
        || receipt.input.mapping_evidence != *evidence
        || evidence["specReceiptId"] != json!(receipt.input.spec_receipt_id)
        || evidence["specReceiptDigest"] != json!(receipt.spec_receipt_digest)
    {
        return Err(blocked(
            "A current native confirmed equivalent Plan mapping is required",
        ));
    }
    Ok(())
}
pub fn require_current(conn: &Connection, card: &str) -> Result<Option<Receipt>> {
    let Some(draft) = adoption(conn, card)? else {
        return Ok(None);
    };
    let receipt = drafts::require_current(conn, card, Phase::Plan)?;
    confirmed(conn, &receipt, &evidence(conn, card, &draft)?)?;
    Ok(Some(receipt))
}

pub fn validate_current_subject(conn: &Connection, card: &str) -> Result<()> {
    let draft = adoption(conn, card)?.ok_or_else(|| blocked("No CLI Plan adoption draft"))?;
    evidence(conn, card, &draft).map(|_| ())
}
pub fn require_approved(conn: &Connection, card: &str) -> Result<Option<Receipt>> {
    let Some(draft) = adoption(conn, card)? else {
        return Ok(None);
    };
    let current = super::cards::load_card_row(conn, card)?;
    let approval:Option<(i64,String)>=conn.query_row("SELECT revision,metadata_json FROM workflow_board_approvals WHERE card_id=?1 AND gate='plan' AND status='valid' AND plan_digest=?2 AND artifact_digest=?2 ORDER BY revision DESC LIMIT 1",params![card,current.plan_digest],|row|Ok((row.get(0)?,row.get(1)?))).optional().map_err(sql)?;
    let (revision, metadata) = approval.ok_or_else(|| {
        blocked("A current Plan approval bound to native CLI mapping is required")
    })?;
    let metadata: Value =
        serde_json::from_str(&metadata).map_err(|_| blocked("Plan approval metadata malformed"))?;
    let binding = &metadata["cliPlanMapping"];
    let receipt = drafts::get(
        conn,
        binding["receiptId"]
            .as_str()
            .ok_or_else(|| blocked("Plan approval mapping unavailable"))?,
    )?
    .ok_or_else(|| blocked("Plan mapping receipt unavailable"))?;
    let evidence = evidence(conn, card, &draft)?;
    if current.archived_at.is_some()
        || receipt.input.card_id != card
        || receipt.input.phase != Phase::Plan
        || receipt.input.expected_revision.checked_add(1) != Some(revision)
        || current.plan_digest.as_deref() != Some(receipt.input.subject_digest.as_str())
        || receipt.input.source_digest != draft.source_digest
        || receipt.input.proposal_digest != draft.preparation_proposal_digest
        || binding["receiptDigest"] != receipt.digest
        || binding["manifestDigest"] != evidence["manifestDigest"]
    {
        return Err(blocked(
            "Plan approval mapping ancestry or native subject is stale",
        ));
    }
    confirmed(conn, &receipt, &evidence)?;
    Ok(Some(receipt))
}
pub(crate) fn bind_approval(conn: &Connection, card: &str, approval: &str) -> Result<()> {
    if let Some(receipt) = require_current(conn, card)? {
        let changed=conn.execute("UPDATE workflow_board_approvals SET metadata_json=json_set(metadata_json,'$.cliPlanMapping',json(?3)) WHERE id=?1 AND card_id=?2 AND gate='plan'",params![approval,card,value(&json!({"receiptId":receipt.input.receipt_id,"receiptDigest":receipt.digest,"manifestDigest":receipt.input.mapping_evidence["manifestDigest"]}))?.to_string()]).map_err(sql)?;
        if changed != 1 {
            return Err(blocked("Plan approval mapping binding unavailable"));
        }
    }
    Ok(())
}

pub fn assess_proposal(
    plan: &legion_contracts::workflow_board::WorkflowBoardPlanDocument,
    draft: &Draft,
) -> Result<()> {
    if plan
        .acceptance_method_catalog
        .as_ref()
        .is_some_and(|catalog| !catalog.is_empty())
    {
        return Err(blocked(
            "Source-preserved method catalogs require an authenticated native completion receipt",
        ));
    }
    equivalence::validate_proposal(plan, draft, manifest(draft)?, None)
}

pub fn assess_method_input_proposal(
    plan: &legion_contracts::workflow_board::WorkflowBoardPlanDocument,
    draft: &Draft,
) -> Result<()> {
    equivalence::validate_method_input_proposal(plan, draft, manifest(draft)?)
}

pub fn assess_pending_source_proposal(
    plan: &legion_contracts::workflow_board::WorkflowBoardPlanDocument,
    draft: &Draft,
    pending_methods: bool,
) -> Result<()> {
    if plan
        .acceptance_method_catalog
        .as_ref()
        .is_some_and(|catalog| !catalog.is_empty())
    {
        return Err(blocked(
            "Pending source assessment cannot activate a native method catalog",
        ));
    }
    equivalence::validate_pending_proposal(plan, draft, manifest(draft)?, pending_methods)
}
