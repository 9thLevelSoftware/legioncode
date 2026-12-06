#[path = "workflow_board_cli_method_completion_review.rs"]
mod method_review;
use std::path::Path;

use legion_contracts::workflow_board::{
    WorkflowBoardCardStatus, WorkflowBoardCliAdoptionDraft as Draft,
    WorkflowBoardCliAdoptionPhaseReview as PhaseReview,
    WorkflowBoardCliAdoptionPhaseStatus as Status, WorkflowBoardCliAdoptionReview as Review,
    WorkflowBoardCliPlanSourceObligationKind, WorkflowBoardPlanDocument as Plan,
    WorkflowBoardPreparationArtifact, WorkflowBoardRequestError as Error, WorkflowBoardStage,
    WorkflowCardDetail,
};
use legion_persistence::workflow_board_repo::{
    self as repo, cli_adoption_plan_mapping as plan,
    cli_adoption_receipts::{self as receipts, Phase, Receipt},
    cli_adoption_spec_mapping as spec,
};
use rusqlite::Connection;

use crate::workflow_board_types::map_repo_err;

pub(crate) fn read(
    conn: &Connection,
    root: &Path,
    detail: &WorkflowCardDetail,
) -> Result<Option<Review>, Error> {
    let Some(source) = detail.cli_import.as_ref() else {
        return Ok(None);
    };
    let Some(draft) = source.adoption.as_ref() else {
        return Ok(None);
    };
    let card = detail.summary.card_id.as_str();
    let planning = repo::get_card_planning_detail(conn, card).map_err(map_repo_err)?;
    let mut spec_review = phase(
        conn,
        card,
        Phase::Spec,
        draft.spec_obligations.as_ref().map(|m| m.digest.clone()),
        detail.spec.spec_digest.clone(),
    )?;
    let mut plan_review = phase(
        conn,
        card,
        Phase::Plan,
        draft.plan_obligations.as_ref().map(|m| m.digest.clone()),
        detail.plan.as_ref().and_then(|p| p.plan_digest.clone()),
    )?;
    let approved_spec = approved(conn, card, Phase::Spec, &mut spec_review);
    approved(conn, card, Phase::Plan, &mut plan_review);
    plan_review.approved_spec_receipt_id = approved_spec;

    if matches!(
        detail.summary.status,
        WorkflowBoardCardStatus::Active | WorkflowBoardCardStatus::Blocked
    ) {
        match detail.summary.stage {
            WorkflowBoardStage::Spec => pending(conn, card, Phase::Spec, &mut spec_review, || {
                crate::workflow_board_cli_source_guard::require_spec_ready(
                    conn,
                    root,
                    &planning.card_detail.card,
                )?;
                spec::validate_current_subject(conn, card).map_err(map_repo_err)
            }),
            WorkflowBoardStage::Plan => pending(conn, card, Phase::Plan, &mut plan_review, || {
                validate_plan_subject(conn, root, &planning)
            }),
            _ => {}
        }
    }
    let artifacts = plan_artifacts(draft);
    let assurance_binding =
        repo::cli_component_assurance::current_binding(conn, card).map_err(map_repo_err)?;
    let assurance_bindings =
        repo::cli_component_assurance::current_bindings(conn, card).map_err(map_repo_err)?;
    let component_assurance = assurance_binding
        .as_ref()
        .map(|binding| {
            crate::workflow_board_cli_component_assurance::card_state(conn, card, draft, binding)
        })
        .transpose()?;
    let (method_catalog_draft, method_input_plan) = artifacts
        .as_deref()
        .and_then(|items| {
            crate::workflow_board_cli_adoption_compatibility::project_method_input_plan(
                draft, items,
            )
            .ok()
        })
        .unzip();
    let (integration_catalog_draft, integration_plan) = artifacts
        .as_deref()
        .and_then(|items| integration_inputs(source, draft, items))
        .unzip();
    let (mixed_catalog_draft, mixed_plan) = artifacts
        .as_deref()
        .and_then(|items| {
            crate::workflow_board_cli_adoption_compatibility::project_mixed_input_plan(draft, items)
                .ok()
        })
        .unzip();
    let method_input_plan = method_input_plan.or(integration_plan).or(mixed_plan);
    let method_completion = method_review::read(conn, detail, draft, method_input_plan.is_some())?;
    let suggested_plan = (detail.summary.stage == WorkflowBoardStage::Plan
        && plan_review.approved_spec_receipt_id.is_some()
        && matches!(plan_review.status, Status::Pending | Status::Blocked))
    .then(|| {
        suggested_plan_from_source(draft, artifacts.as_deref(), &assurance_bindings)
            .or_else(|| method_input_plan.clone())
    })
    .flatten();
    Ok(Some(Review {
        component_assurance,
        integration_catalog_draft,
        mixed_catalog_draft,
        method_catalog_draft,
        method_input_plan,
        method_completion,
        source_digest: draft.source_digest.clone(),
        source_omits_granularity: plan::source_omits_granularity(draft),
        spec: spec_review,
        plan: plan_review,
        suggested_plan,
    }))
}

fn suggested_plan_from_source(
    draft: &Draft,
    artifacts: Option<&[WorkflowBoardPreparationArtifact]>,
    bindings: &[repo::cli_component_assurance::Binding],
) -> Option<Plan> {
    let artifacts = artifacts?;
    if bindings.is_empty() {
        plan_suggestion(draft, artifacts)
    } else {
        crate::workflow_board_cli_adoption_compatibility::project_assurance_plan(
            draft, artifacts, bindings,
        )
        .ok()
    }
}

fn validate_plan_subject(
    conn: &Connection,
    root: &Path,
    planning: &repo::types_m2::CardPlanningDetail,
) -> Result<(), Error> {
    let card = &planning.card_detail.card;
    let dir = crate::workflow_board_fs::ensure_confined_card_dir(root, &card.card_id)?;
    crate::workflow_board_plan::verify_plan_artifacts_on_disk(&dir, &card.card_id, planning)?;
    crate::workflow_board_cli_source_guard::require_plan_ready(conn, root, card)?;
    plan::validate_current_subject(conn, &card.card_id).map_err(map_repo_err)
}

fn integration_inputs(
    source: &legion_contracts::workflow_board::WorkflowBoardCliImportProvenance,
    draft: &Draft,
    artifacts: &[WorkflowBoardPreparationArtifact],
) -> Option<(
    legion_contracts::workflow_board::WorkflowBoardCliIntegrationCatalogDraft,
    Plan,
)> {
    let inventory = source.source_input_manifest.as_ref()?;
    crate::workflow_board_cli_adoption_compatibility::project_integration_input_plan(
        draft,
        artifacts,
        &source.source_cli_dir,
        &inventory.files,
    )
    .ok()
}

fn phase(
    conn: &Connection,
    card: &str,
    phase: Phase,
    manifest_digest: Option<String>,
    subject_digest: Option<String>,
) -> Result<PhaseReview, Error> {
    Ok(PhaseReview {
        status: Status::Pending,
        manifest_digest,
        subject_digest,
        predecessor_receipt_id: receipts::head(conn, card, phase)
            .map_err(map_repo_err)?
            .map(|receipt| receipt.input.receipt_id),
        current_receipt_id: None,
        approved_spec_receipt_id: None,
        blocker: None,
    })
}

fn approved(
    conn: &Connection,
    card: &str,
    phase: Phase,
    review: &mut PhaseReview,
) -> Option<String> {
    review.predecessor_receipt_id.as_ref()?;
    let receipt = match phase {
        Phase::Spec => spec::require_approved(conn, card),
        Phase::Plan => plan::require_approved(conn, card),
    }
    .ok()
    .flatten()?;
    review.status = Status::Approved;
    review.current_receipt_id = Some(receipt.input.receipt_id.clone());
    Some(receipt.input.receipt_id)
}

fn pending(
    conn: &Connection,
    card: &str,
    phase: Phase,
    review: &mut PhaseReview,
    validate: impl FnOnce() -> Result<(), Error>,
) {
    if review.status == Status::Approved {
        return;
    }
    if let Err(error) = validate() {
        review.status = Status::Blocked;
        review.blocker = Some(error.message.chars().take(512).collect());
        return;
    }
    let current: Option<Receipt> = match phase {
        Phase::Spec => spec::require_current(conn, card),
        Phase::Plan => plan::require_current(conn, card),
    }
    .ok()
    .flatten();
    if let Some(receipt) = current {
        review.status = Status::Confirmed;
        review.current_receipt_id = Some(receipt.input.receipt_id);
    } else if review.subject_digest.is_some() && review.manifest_digest.is_some() {
        review.status = Status::Confirmable;
    }
}

fn plan_artifacts(draft: &Draft) -> Option<Vec<WorkflowBoardPreparationArtifact>> {
    let mut artifacts = Vec::new();
    for row in draft
        .plan_obligations
        .as_ref()?
        .obligations
        .iter()
        .filter(|row| {
            row.kind == WorkflowBoardCliPlanSourceObligationKind::Artifact
                && row.key.starts_with("planArtifacts/")
        })
    {
        let value = row.payload.as_ref()?.get("nativeProposals")?.clone();
        let mut proposals: Vec<_> = serde_json::from_value(value).ok()?;
        artifacts.append(&mut proposals);
    }
    Some(artifacts)
}

fn plan_suggestion(draft: &Draft, artifacts: &[WorkflowBoardPreparationArtifact]) -> Option<Plan> {
    let suggestion =
        crate::workflow_board_cli_adoption_compatibility::project_plan(draft, artifacts).ok()?;
    crate::workflow_board_cli_adoption_compatibility::assess_source_plan(&suggestion, draft, false)
        .ok()?;
    Some(suggestion)
}
