use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use legion_contracts::workflow_board::{
    WorkflowBoardAcceptanceCriterion, WorkflowBoardCliImportPreparationReview as Review,
    WorkflowBoardCliPlanningStrategy as Strategy,
    WorkflowBoardCliStrategyInputObservation as Observation,
    WorkflowBoardCliStrategyInputStatus as Status, WorkflowBoardCliStrategyKind as Kind,
    WorkflowBoardCliStrategyPreview as Preview,
};

use crate::workflow_board_cli_scan::ScannedTask;

fn diagnostic(diagnostics: &mut Vec<String>, code: &str, message: impl std::fmt::Display) {
    if diagnostics.len() < 64 {
        diagnostics.push(format!("[{code}] {message}"));
    } else if diagnostics.len() == 64 {
        diagnostics.push("[diagnostic_limit] Additional strategy diagnostics omitted".into());
    }
}

pub(crate) fn inspect(
    root: &Path,
    review: &Review,
    criteria: &[WorkflowBoardAcceptanceCriterion],
    tasks: &[ScannedTask],
    parts: &mut Vec<(String, Vec<u8>)>,
) -> Option<Preview> {
    let source = review.source_document.get("strategy")?;
    let mut preview = Preview {
        native_plan_strategy_proposal: None,
        strategy: None,
        diagnostics: vec![],
        prerequisites: vec![],
        prerequisites_truncated: false,
    };
    if !serde_json::to_vec(source).is_ok_and(|bytes| bytes.len() <= 128 * 1024) {
        diagnostic(
            &mut preview.diagnostics,
            "strategy_limit",
            "Source strategy exceeds its 128 KiB inspection limit",
        );
        return Some(preview);
    }
    let strategy = match serde_json::from_value::<Strategy>(source.clone()) {
        Ok(value) => value,
        Err(error) => {
            diagnostic(
                &mut preview.diagnostics,
                "strategy_structure",
                format!("Original source retained without typed strategy interpretation: {error}"),
            );
            return Some(preview);
        }
    };
    if strategy
        .rationale
        .as_deref()
        .is_none_or(|value| value.trim().is_empty())
    {
        diagnostic(
            &mut preview.diagnostics,
            "missing_rationale",
            "Source strategy rationale is absent or blank; no default is supplied",
        );
    }
    if source
        .get("granularity")
        .is_some_and(serde_json::Value::is_null)
    {
        diagnostic(
            &mut preview.diagnostics,
            "invalid_granularity",
            "Source granularity is null; no granularity is inferred",
        );
    }
    let mut by_id = BTreeMap::new();
    for task in tasks
        .iter()
        .filter(|task| task.source_spec_id.as_deref() == Some(review.assessment.spec_id.as_str()))
    {
        if by_id.insert(task.id.as_str(), task).is_some() {
            diagnostic(&mut preview.diagnostics, "duplicate_task", &task.id);
        }
    }
    let edges: usize = by_id.values().map(|task| task.blocked_by.len()).sum();
    if by_id.len() > 512
        || strategy.outcomes.len() > 128
        || edges > 4096
        || strategy
            .risk
            .as_ref()
            .is_some_and(|risk| risk.dependent_task_ids.len() > 128)
        || strategy
            .outcomes
            .iter()
            .any(|outcome| outcome.acceptance_ids.len() > 128 || outcome.task_ids.len() > 128)
    {
        diagnostic(
            &mut preview.diagnostics,
            "reference_limit",
            "Strategy reference inspection is limited to 512 tasks, 4096 dependency edges, 128 outcomes and 128 references per group",
        );
    } else {
        inspect_outcomes(&strategy, criteria, &by_id, &mut preview.diagnostics);
        inspect_order(&strategy, &by_id, &mut preview.diagnostics);
    }
    inspect_prerequisites(root, &strategy, &mut preview, parts);
    propose_native_outcomes(&strategy, review, criteria, tasks, &mut preview);
    preview.strategy = Some(strategy);
    Some(preview)
}

fn propose_native_outcomes(
    strategy: &Strategy,
    review: &Review,
    criteria: &[WorkflowBoardAcceptanceCriterion],
    tasks: &[ScannedTask],
    preview: &mut Preview,
) {
    use legion_contracts::workflow_board::{
        WorkflowBoardCliNativePlanStrategyProposal, WorkflowBoardCliStrategyGranularity,
        WorkflowBoardCliStrategyProposalBoundary, WorkflowBoardPlanOutcome,
        WorkflowBoardPlanningStrategy, WorkflowBoardStrategyMetadata, WorkflowBoardTaskGranularity,
        validate_plan_outcome_coverage,
    };
    if strategy.kind != Kind::Outcomes || strategy.risk.is_some() || strategy.migration.is_some() {
        diagnostic(
            &mut preview.diagnostics,
            "native_strategy_unsupported",
            "Only an outcomes strategy without risk or migration obligations has a native Plan strategy proposal",
        );
        return;
    }
    let selected: Vec<_> = tasks
        .iter()
        .filter(|task| task.source_spec_id.as_deref() == Some(review.assessment.spec_id.as_str()))
        .collect();
    if selected.iter().any(|task| task.contract_refusal.is_some()) {
        diagnostic(
            &mut preview.diagnostics,
            "native_task_contract",
            "Outcome proposal requires representable same-spec task contracts",
        );
        return;
    }
    let outcomes: Vec<_> = strategy
        .outcomes
        .iter()
        .map(|outcome| WorkflowBoardPlanOutcome {
            id: outcome.id.clone(),
            statement: outcome.statement.clone(),
            criterion_ids: outcome.acceptance_ids.clone(),
            task_ids: outcome.task_ids.clone(),
        })
        .collect();
    if let Err(error) = validate_plan_outcome_coverage(
        &outcomes,
        &criteria
            .iter()
            .map(|criterion| criterion.id.as_str())
            .collect::<Vec<_>>(),
        &selected
            .iter()
            .map(|task| task.id.as_str())
            .collect::<Vec<_>>(),
    ) {
        diagnostic(&mut preview.diagnostics, "native_outcome_scope", error);
    }
    let Some(rationale) = strategy
        .rationale
        .as_ref()
        .filter(|text| !text.trim().is_empty() && text.len() <= 8192)
    else {
        diagnostic(
            &mut preview.diagnostics,
            "native_strategy_rationale",
            "An exact bounded source rationale is required; no default is supplied",
        );
        return;
    };
    if !preview.diagnostics.is_empty() {
        return;
    }
    preview.native_plan_strategy_proposal = Some(WorkflowBoardCliNativePlanStrategyProposal {
        strategy: WorkflowBoardPlanningStrategy::Outcomes,
        strategy_rationale: rationale.clone(),
        granularity: strategy.granularity.map(|granularity| match granularity {
            WorkflowBoardCliStrategyGranularity::Coarse => WorkflowBoardTaskGranularity::Coarse,
            WorkflowBoardCliStrategyGranularity::Balanced => WorkflowBoardTaskGranularity::Balanced,
            WorkflowBoardCliStrategyGranularity::Fine => WorkflowBoardTaskGranularity::Fine,
        }),
        strategy_metadata: WorkflowBoardStrategyMetadata {
            outcomes: legion_contracts::orchestration::PatchValue::Set(outcomes),
            ..Default::default()
        },
        authority_boundary: WorkflowBoardCliStrategyProposalBoundary::ProposalOnly,
    });
}

fn inspect_outcomes(
    strategy: &Strategy,
    criteria: &[WorkflowBoardAcceptanceCriterion],
    tasks: &BTreeMap<&str, &ScannedTask>,
    diagnostics: &mut Vec<String>,
) {
    let known: BTreeSet<_> = criteria
        .iter()
        .map(|criterion| criterion.id.as_str())
        .collect();
    let mut outcomes = BTreeSet::new();
    let mut covered_criteria = BTreeSet::new();
    let mut covered_tasks = BTreeSet::new();
    if strategy.outcomes.is_empty() {
        diagnostic(
            diagnostics,
            "empty_outcomes",
            "Selected source strategy has no outcomes",
        );
    }
    for outcome in &strategy.outcomes {
        if outcome.id.trim().is_empty()
            || outcome.statement.trim().is_empty()
            || !outcomes.insert(outcome.id.as_str())
        {
            diagnostic(diagnostics, "invalid_outcome", &outcome.id);
        }
        if outcome.acceptance_ids.is_empty() || outcome.task_ids.is_empty() {
            diagnostic(diagnostics, "empty_outcome_references", &outcome.id);
        }
        for id in &outcome.acceptance_ids {
            covered_criteria.insert(id.as_str());
            if !known.contains(id.as_str()) {
                diagnostic(
                    diagnostics,
                    "unknown_criterion",
                    format!("Outcome {} references {id}", outcome.id),
                );
            }
        }
        for id in &outcome.task_ids {
            covered_tasks.insert(id.as_str());
            if !tasks.contains_key(id.as_str()) {
                diagnostic(
                    diagnostics,
                    "unknown_task",
                    format!("Outcome {} references {id}", outcome.id),
                );
            }
        }
    }
    for id in known.difference(&covered_criteria) {
        diagnostic(diagnostics, "uncovered_criterion", id);
    }
    for id in tasks.keys().filter(|id| !covered_tasks.contains(**id)) {
        diagnostic(diagnostics, "uncovered_task", id);
    }
}

fn depends_on(task: &str, probe: &str, tasks: &BTreeMap<&str, &ScannedTask>) -> bool {
    let mut pending = vec![task];
    let mut seen = BTreeSet::new();
    while let Some(id) = pending.pop() {
        if !seen.insert(id) {
            continue;
        }
        if let Some(task) = tasks.get(id) {
            for dependency in &task.blocked_by {
                if dependency == probe {
                    return true;
                }
                pending.push(dependency);
            }
        }
    }
    false
}

fn inspect_order(
    strategy: &Strategy,
    tasks: &BTreeMap<&str, &ScannedTask>,
    diagnostics: &mut Vec<String>,
) {
    if strategy.kind == Kind::RiskFirst {
        if let Some(risk) = &strategy.risk {
            if risk.uncertainty.trim().is_empty()
                || !tasks.contains_key(risk.probe_task_id.as_str())
            {
                diagnostic(diagnostics, "risk_probe", &risk.probe_task_id);
            }
            if risk.dependent_task_ids.is_empty() {
                diagnostic(
                    diagnostics,
                    "risk_order",
                    "No source risk-dependent task is identified",
                );
            }
            for id in &risk.dependent_task_ids {
                if id == &risk.probe_task_id
                    || !tasks.contains_key(id.as_str())
                    || !depends_on(id, &risk.probe_task_id, tasks)
                {
                    diagnostic(
                        diagnostics,
                        "risk_order",
                        format!(
                            "Task {id} must transitively depend on probe {}",
                            risk.probe_task_id
                        ),
                    );
                }
            }
        } else {
            diagnostic(
                diagnostics,
                "risk_probe",
                "Source risk-first strategy has no probe definition",
            );
        }
    }
    if strategy.kind == Kind::ExpandContract {
        if let Some(migration) = &strategy.migration {
            if migration.compatibility.trim().is_empty() || migration.transition.trim().is_empty() {
                diagnostic(
                    diagnostics,
                    "migration",
                    "Source compatibility and transition text must be nonempty",
                );
            }
            for id in &migration.retirement_task_ids {
                if !tasks.contains_key(id.as_str()) {
                    diagnostic(diagnostics, "unknown_retirement", id);
                }
            }
            if !migration.retirement_task_ids.is_empty() && migration.prerequisites.is_empty() {
                diagnostic(
                    diagnostics,
                    "retirement_evidence",
                    "Source retirement tasks have no prerequisite evidence identities",
                );
            }
        } else {
            diagnostic(
                diagnostics,
                "migration",
                "Source expand/contract strategy has no migration definition",
            );
        }
    }
}

fn inspect_prerequisites(
    root: &Path,
    strategy: &Strategy,
    preview: &mut Preview,
    parts: &mut Vec<(String, Vec<u8>)>,
) {
    let Some(migration) = &strategy.migration else {
        return;
    };
    preview.prerequisites_truncated = migration.prerequisites.len() > 20;
    if preview.prerequisites_truncated {
        diagnostic(
            &mut preview.diagnostics,
            "prerequisite_limit",
            "Only the first 20 source prerequisite identities are inspected",
        );
    }
    let mut budget = 8 * 1024 * 1024;
    let mut observed = BTreeMap::new();
    for input in migration.prerequisites.iter().take(20) {
        let valid = crate::workflow_board_cli_preparation::safe_path(&input.path)
            && input.digest.len() == 64
            && input
                .digest
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte));
        let (status, digest) = if valid {
            let result = observed.entry(input.path.clone()).or_insert_with(|| {
                crate::workflow_board_cli_preparation::read_observed(
                    root,
                    &input.path,
                    &mut budget,
                    parts,
                )
            });
            match result {
                Ok(value) if value.as_str() == input.digest.as_str() => {
                    (Status::Matches, Some(value.clone()))
                }
                Ok(value) => (Status::Mismatch, Some(value.clone())),
                Err(_) => (Status::Unavailable, None),
            }
        } else {
            (Status::Invalid, None)
        };
        if status != Status::Matches {
            diagnostic(
                &mut preview.diagnostics,
                "prerequisite_unverified",
                format!("{}: {status:?}", input.path),
            );
        }
        preview.prerequisites.push(Observation {
            path: input.path.clone(),
            expected_digest: input.digest.clone(),
            observed_digest: digest,
            status,
        });
    }
}
