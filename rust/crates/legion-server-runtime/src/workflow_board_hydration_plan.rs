#![forbid(unsafe_code)]
//! Plan document, tasks, checks, and AC-evidence hydration from `CardPlanningDetail`.

use legion_contracts::workflow_board::{
    AcceptanceMethodKind, WorkflowBoardAcEvidenceMapping, WorkflowBoardEvidenceMethod,
    WorkflowBoardPlanAlternative, WorkflowBoardPlanDocument, WorkflowBoardPlanLensEntry,
    WorkflowBoardPlannedCheck, WorkflowBoardRequestError, WorkflowBoardStrategyMetadata,
    WorkflowBoardTaskContract,
};
use legion_persistence::workflow_board_repo::types_m2::CardPlanningDetail;

use crate::workflow_board_types::parse_enum;

pub(crate) fn hydrate_plan_document(
    planning: &CardPlanningDetail,
) -> Result<Option<WorkflowBoardPlanDocument>, WorkflowBoardRequestError> {
    let has_rows = planning.plan_design.is_some()
        || !planning.tasks.is_empty()
        || !planning.planned_checks.is_empty()
        || !planning.ac_evidence.is_empty();
    let stored_doc: Option<WorkflowBoardPlanDocument> = planning
        .card_detail
        .card
        .plan_json
        .as_deref()
        .and_then(|raw| serde_json::from_str::<WorkflowBoardPlanDocument>(raw).ok());
    if !has_rows {
        return Ok(stored_doc);
    }

    let (
        lenses,
        alternatives,
        alternatives_revision_count,
        selected_alternative_id,
        selection_rationale,
        strategy,
        strategy_rationale,
        strategy_metadata,
        granularity,
        updated_at,
    ) = match &planning.plan_design {
        Some(pd) => {
            let lenses: Vec<WorkflowBoardPlanLensEntry> =
                serde_json::from_str(&pd.lenses_json).unwrap_or_default();
            let alternatives: Vec<WorkflowBoardPlanAlternative> =
                serde_json::from_str(&pd.alternatives_json).unwrap_or_default();
            let meta: Option<WorkflowBoardStrategyMetadata> =
                serde_json::from_str(&pd.strategy_metadata_json).ok();
            (
                lenses,
                alternatives,
                u64::try_from(pd.comparison_revision_count.max(0)).unwrap_or(0),
                pd.selected_alternative_id.clone(),
                pd.selection_rationale.clone(),
                Some(parse_enum(&pd.strategy, "plan_strategy")?),
                pd.strategy_rationale.clone(),
                meta,
                pd.granularity
                    .as_deref()
                    .map(|value| parse_enum(value, "task_granularity"))
                    .transpose()?,
                pd.updated_at.clone(),
            )
        }
        None => (
            Vec::new(),
            Vec::new(),
            0,
            None,
            None,
            None,
            None,
            None,
            None,
            planning.card_detail.card.updated_at.clone(),
        ),
    };

    let tasks = hydrate_tasks(planning, stored_doc.as_ref())?;
    let checks = hydrate_checks(planning, stored_doc.as_ref());
    let ac_mappings = authored_mappings(planning, stored_doc.as_ref())?;

    Ok(Some(WorkflowBoardPlanDocument {
        required_preventive_controls: stored_doc
            .as_ref()
            .and_then(|doc| doc.required_preventive_controls.clone()),
        exclusive_resources: stored_doc
            .as_ref()
            .and_then(|doc| doc.exclusive_resources.clone()),
        immutable_check_candidates: stored_doc
            .as_ref()
            .and_then(|doc| doc.immutable_check_candidates.clone()),
        preparation_artifacts: stored_doc
            .as_ref()
            .and_then(|doc| doc.preparation_artifacts.clone()),
        acceptance_method_catalog: stored_doc
            .as_ref()
            .and_then(|doc| doc.acceptance_method_catalog.clone()),
        lenses,
        alternatives,
        alternatives_revision_count,
        selected_alternative_id,
        selection_rationale,
        strategy,
        strategy_rationale,
        strategy_metadata,
        granularity,
        tasks,
        checks,
        ac_mappings,
        plan_digest: planning.card_detail.card.plan_digest.clone(),
        tasks_digest: planning.card_detail.card.tasks_digest.clone(),
        updated_at,
    }))
}

fn authored_mappings(
    planning: &CardPlanningDetail,
    stored_doc: Option<&WorkflowBoardPlanDocument>,
) -> Result<Vec<WorkflowBoardAcEvidenceMapping>, WorkflowBoardRequestError> {
    let mut mappings = hydrate_ac_mappings(planning, stored_doc)?;
    if let Some(catalog) = stored_doc.and_then(|plan| plan.acceptance_method_catalog.as_ref()) {
        mappings.retain(|mapping| {
            !catalog
                .iter()
                .any(|entry| entry.criterion_id == mapping.criterion_id)
        });
    }
    Ok(mappings)
}

fn hydrate_tasks(
    planning: &CardPlanningDetail,
    stored_doc: Option<&WorkflowBoardPlanDocument>,
) -> Result<Vec<WorkflowBoardTaskContract>, WorkflowBoardRequestError> {
    let mut out = Vec::with_capacity(planning.tasks.len());
    for t in &planning.tasks {
        let doc_match = stored_doc.and_then(|d| d.tasks.iter().find(|dt| dt.task_id == t.task_id));
        let blocked_by: Vec<String> = serde_json::from_str(&t.blocked_by_json).unwrap_or_default();
        let blocks: Vec<String> = serde_json::from_str(&t.blocks_json).unwrap_or_default();
        let files_allowed: Vec<String> =
            serde_json::from_str(&t.files_allowed_json).unwrap_or_default();
        let files_forbidden: Vec<String> =
            serde_json::from_str(&t.files_forbidden_json).unwrap_or_default();
        let expected_artifacts: Vec<String> =
            serde_json::from_str(&t.expected_artifacts_json).unwrap_or_default();
        let verification_commands: Vec<Vec<String>> =
            serde_json::from_str(&t.verification_commands_json).unwrap_or_default();

        out.push(WorkflowBoardTaskContract {
            parent_id: t.parent_id.clone(),
            id: doc_match.and_then(|m| m.id.clone()).or_else(|| {
                planning
                    .card_detail
                    .card
                    .import_provenance_json
                    .as_ref()
                    .map(|_| t.task_id.clone())
            }),
            task_id: t.task_id.clone(),
            title: t.title.clone(),
            depends_on: doc_match
                .and_then(|m| m.depends_on.clone())
                .or_else(|| (!blocked_by.is_empty()).then_some(blocked_by.clone())),
            blocked_by: doc_match
                .and_then(|m| m.blocked_by.clone())
                .or_else(|| (!blocked_by.is_empty()).then_some(blocked_by)),
            blocks: (!blocks.is_empty()).then_some(blocks),
            files_allowed,
            files_forbidden: (!files_forbidden.is_empty()).then_some(files_forbidden),
            expected_artifacts: (!expected_artifacts.is_empty()).then_some(expected_artifacts),
            required_outputs: doc_match.and_then(|task| task.required_outputs.clone()),
            verification_commands: (!verification_commands.is_empty())
                .then_some(verification_commands),
            testing_method: parse_enum(&t.testing_method, "testing_method")?,
            testing_intent: doc_match.and_then(|task| task.testing_intent.clone()),
            testing_limitations: t
                .testing_boundary
                .clone()
                .or_else(|| doc_match.and_then(|m| m.testing_limitations.clone())),
            status: Some(parse_enum(&t.status, "task_status")?),
        });
    }
    Ok(out)
}

fn hydrate_checks(
    planning: &CardPlanningDetail,
    stored_doc: Option<&WorkflowBoardPlanDocument>,
) -> Vec<WorkflowBoardPlannedCheck> {
    let mut out = Vec::with_capacity(planning.planned_checks.len());
    for c in &planning.planned_checks {
        let doc_match = stored_doc.and_then(|d| d.checks.iter().find(|dc| dc.id == c.check_id));
        let argv: Vec<String> = serde_json::from_str(&c.argv_json).unwrap_or_default();
        out.push(WorkflowBoardPlannedCheck {
            id: c.check_id.clone(),
            owner_task_id: doc_match.and_then(|m| m.owner_task_id.clone()),
            criterion_id: doc_match.and_then(|m| m.criterion_id.clone()),
            argv,
            description: c
                .label
                .clone()
                .or_else(|| doc_match.and_then(|m| m.description.clone())),
        });
    }
    out
}

pub(crate) fn hydrate_ac_mappings(
    planning: &CardPlanningDetail,
    stored_doc: Option<&WorkflowBoardPlanDocument>,
) -> Result<Vec<WorkflowBoardAcEvidenceMapping>, WorkflowBoardRequestError> {
    let mut out = Vec::with_capacity(planning.ac_evidence.len());
    for m in &planning.ac_evidence {
        let doc_match = stored_doc.and_then(|d| {
            d.ac_mappings
                .iter()
                .find(|dm| dm.criterion_id == m.criterion_id)
        });
        let check_ids: Vec<String> = serde_json::from_str(&m.check_ids_json).unwrap_or_default();
        let command: Option<Vec<String>> = m
            .command_argv_json
            .as_deref()
            .and_then(|raw| serde_json::from_str(raw).ok());
        let mapping = WorkflowBoardAcEvidenceMapping {
            acceptance_procedure: m
                .acceptance_procedure_json
                .as_deref()
                .map(serde_json::from_str)
                .transpose()
                .map_err(|e| crate::workflow_board_types::internal(e.to_string()))?,
            criterion_id: m.criterion_id.clone(),
            method: parse_enum(&m.method, "evidence_method")?,
            check_ids: (!check_ids.is_empty()).then_some(check_ids),
            command,
            procedure: m.procedure.clone(),
            external_ref: m.evidence_ref.clone(),
            external_source: doc_match.and_then(|dm| dm.external_source.clone()),
            limitations: doc_match.and_then(|dm| dm.limitations.clone()),
        };
        if !assurance_sentinel(stored_doc, &mapping, m.observed_by.as_deref()) {
            out.push(mapping);
        }
    }
    Ok(out)
}

fn assurance_sentinel(
    plan: Option<&WorkflowBoardPlanDocument>,
    mapping: &WorkflowBoardAcEvidenceMapping,
    observed_by: Option<&str>,
) -> bool {
    mapping.method == WorkflowBoardEvidenceMethod::Automated
        && mapping.check_ids.is_none()
        && mapping.command.is_none()
        && mapping.acceptance_procedure.is_none()
        && mapping.procedure.is_none()
        && mapping.external_source.is_none()
        && mapping.limitations.is_none()
        && assurance_reference(mapping.external_ref.as_deref(), observed_by)
        && plan
            .and_then(|plan| plan.acceptance_method_catalog.as_ref())
            .is_some_and(|catalog| {
                // Alternatives make a bare automated row ambiguous, so it stays visible.
                catalog.iter().any(|entry| {
                    entry.criterion_id == mapping.criterion_id
                        && !entry.methods.is_empty()
                        && entry.methods.iter().all(|method| {
                            method.kind == AcceptanceMethodKind::Assurance
                                && method.assurance.is_some()
                                && method.mapping.is_none()
                        })
                })
            })
}

fn assurance_reference(reference: Option<&str>, observed_by: Option<&str>) -> bool {
    match (reference, observed_by) {
        (None, _) => true,
        // The collector projects its claim ID here. The typed catalog carries the binding digest.
        (Some(reference), Some("component_assurance")) => reference
            .strip_prefix("assurance:sha256:")
            .is_some_and(|hash| {
                hash.len() == 64
                    && hash
                        .bytes()
                        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
            }),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn assurance_placeholder_is_not_an_ordinary_evidence_mapping()
    -> Result<(), Box<dyn std::error::Error>> {
        let plan: WorkflowBoardPlanDocument = serde_json::from_value(json!({
            "lenses":[],"alternatives":[],"alternativesRevisionCount":0,"selectedAlternativeId":null,
            "tasks":[],"checks":[],"acMappings":[],"planDigest":null,"tasksDigest":null,"updatedAt":"now",
            "acceptanceMethodCatalog":[{"criterionId":"AC-01","methods":[{"id":"price-method","kind":"assurance","taskIds":["task"],"assurance":{
                "expectedObservation":"contract passes","phase":"preDelivery","boundary":"real",
                "predicate":{"kind":"assuranceResult","validatorId":"native-price","assetEntryId":"local-json","assetEntryDigest":"sha256:abc","bindingDigest":"sha256:def"}
            }}]}]
        }))?;
        let mut sentinel = WorkflowBoardAcEvidenceMapping {
            criterion_id: "AC-01".into(),
            method: WorkflowBoardEvidenceMethod::Automated,
            acceptance_procedure: None,
            check_ids: None,
            command: None,
            procedure: None,
            external_ref: None,
            external_source: None,
            limitations: None,
        };
        assert!(assurance_sentinel(Some(&plan), &sentinel, None));
        sentinel.external_ref = Some(format!("assurance:sha256:{}", "12ab".repeat(16)));
        assert!(assurance_sentinel(
            Some(&plan),
            &sentinel,
            Some("component_assurance")
        ));
        assert!(!assurance_sentinel(Some(&plan), &sentinel, None));
        sentinel.external_ref = Some("assurance:sha256:def".into());
        assert!(!assurance_sentinel(
            Some(&plan),
            &sentinel,
            Some("component_assurance")
        ));
        sentinel.external_ref = None;

        assert!(!assurance_sentinel(None, &sentinel, None));
        sentinel.criterion_id = "foreign".into();
        assert!(!assurance_sentinel(Some(&plan), &sentinel, None));
        sentinel.criterion_id = "AC-01".into();
        sentinel.check_ids = Some(vec!["actual-owned-check".into()]);
        assert!(!assurance_sentinel(Some(&plan), &sentinel, None));
        let _: WorkflowBoardAcEvidenceMapping =
            serde_json::from_value(serde_json::to_value(&sentinel)?)?;
        let mut mixed = plan.clone();
        let alternative: legion_contracts::workflow_board::AcceptanceMethodOption =
            serde_json::from_value(
                json!({"id":"ordinary","kind":"taskCheck","taskIds":["task"],"mapping":sentinel}),
            )?;
        mixed.acceptance_method_catalog.as_mut().ok_or("catalog")?[0]
            .methods
            .push(alternative);
        sentinel.check_ids = None;
        assert!(!assurance_sentinel(Some(&mixed), &sentinel, None));
        Ok(())
    }
}
