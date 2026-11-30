use super::WorkflowBoardRepoError;
use legion_contracts::workflow_board::{
    WorkflowBoardCliNativePlanStrategyProposal as Proposal,
    WorkflowBoardCliPlanningStrategy as Source, WorkflowBoardCliStrategyKind as Kind,
    WorkflowBoardCliStrategyProposalBoundary, WorkflowBoardPlanOutcome,
    WorkflowBoardPlanningStrategy, WorkflowBoardStrategyMetadata,
};
use serde_json::Value;

fn blocked(message: &str) -> WorkflowBoardRepoError {
    WorkflowBoardRepoError::PreconditionFailed(message.into())
}

pub fn map_source_strategy(value: &Value) -> Result<Proposal, WorkflowBoardRepoError> {
    if value.get("granularity").is_some_and(Value::is_null) {
        return Err(blocked(
            "Explicit null granularity is not an absent source field",
        ));
    }
    if value
        .pointer("/risk/probeExitCriterion")
        .is_some_and(Value::is_null)
    {
        return Err(blocked(
            "Explicit null probe exit is not an absent source field",
        ));
    }
    let source: Source = serde_json::from_value(value.clone())
        .map_err(|_| blocked("Source strategy contains unsupported fields"))?;
    if (source.kind != Kind::ExpandContract && source.migration.is_some())
        || source
            .rationale
            .as_deref()
            .is_none_or(|s| s.trim().is_empty())
        || (source.kind != Kind::RiskFirst && source.risk.is_some())
    {
        return Err(blocked(
            "Source strategy requires explicit bounded common fields",
        ));
    }
    let mut metadata = WorkflowBoardStrategyMetadata {
        outcomes: legion_contracts::orchestration::PatchValue::Set(
            source
                .outcomes
                .into_iter()
                .map(|o| WorkflowBoardPlanOutcome {
                    id: o.id,
                    statement: o.statement,
                    criterion_ids: o.acceptance_ids,
                    task_ids: o.task_ids,
                })
                .collect(),
        ),
        ..Default::default()
    };
    if source.kind == Kind::ExpandContract {
        map_migration(source.migration, &mut metadata)?;
    }
    if source.kind == Kind::RiskFirst {
        let risk = source
            .risk
            .ok_or_else(|| blocked("Source risk definition is required"))?;
        if risk.uncertainty.trim().is_empty()
            || risk.probe_task_id.trim().is_empty()
            || risk.dependent_task_ids.is_empty()
            || risk
                .probe_exit_criterion
                .as_ref()
                .is_some_and(|exit| exit.expected_exit_code != 0 || exit.check_id.trim().is_empty())
        {
            return Err(blocked(
                "Source risk definition or probe exit is unsupported",
            ));
        }
        metadata.uncertainty = Some(risk.uncertainty);
        metadata.probe_task_id = Some(risk.probe_task_id);
        metadata.dependent_task_ids = Some(risk.dependent_task_ids);
        if let Some(exit) = risk.probe_exit_criterion {
            metadata.probe_exit_criterion = legion_contracts::orchestration::PatchValue::Set(exit);
        }
    }
    Ok(Proposal {
        strategy: match source.kind {
            Kind::Outcomes => WorkflowBoardPlanningStrategy::Outcomes,
            Kind::RiskFirst => WorkflowBoardPlanningStrategy::RiskFirst,
            Kind::ExpandContract => WorkflowBoardPlanningStrategy::ExpandContract,
            Kind::Custom => WorkflowBoardPlanningStrategy::Custom,
        },
        strategy_rationale: source
            .rationale
            .ok_or_else(|| blocked("Source rationale required"))?,
        granularity: source.granularity.map(|g| match g {
            legion_contracts::workflow_board::WorkflowBoardCliStrategyGranularity::Coarse => {
                legion_contracts::workflow_board::WorkflowBoardTaskGranularity::Coarse
            }
            legion_contracts::workflow_board::WorkflowBoardCliStrategyGranularity::Balanced => {
                legion_contracts::workflow_board::WorkflowBoardTaskGranularity::Balanced
            }
            legion_contracts::workflow_board::WorkflowBoardCliStrategyGranularity::Fine => {
                legion_contracts::workflow_board::WorkflowBoardTaskGranularity::Fine
            }
        }),
        strategy_metadata: metadata,
        authority_boundary: WorkflowBoardCliStrategyProposalBoundary::ProposalOnly,
    })
}

fn map_migration(
    migration: Option<legion_contracts::workflow_board::WorkflowBoardCliStrategyMigration>,
    metadata: &mut WorkflowBoardStrategyMetadata,
) -> Result<(), WorkflowBoardRepoError> {
    let migration = migration.ok_or_else(|| blocked("Source migration is required"))?;
    if migration.compatibility.trim().is_empty()
        || migration.transition.trim().is_empty()
        || migration.retirement_task_ids.is_empty()
        || migration.prerequisites.is_empty()
        || migration.prerequisites.len() > 20
    {
        return Err(blocked(
            "Source migration requires explicit retirement and prerequisite identities",
        ));
    }
    let mut paths = std::collections::BTreeSet::new();
    for input in &migration.prerequisites {
        if !paths.insert(&input.path)
            || input.path.is_empty()
            || input.path.contains(['\\', ':', '\0'])
            || input
                .path
                .split('/')
                .any(|part| matches!(part, "" | "." | ".."))
            || input.digest.len() != 64
            || !input
                .digest
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            return Err(blocked(
                "Migration prerequisite identities must be unique safe paths and exact SHA-256 digests",
            ));
        }
    }
    metadata.compatibility_window = Some(migration.compatibility);
    metadata.transition_step = Some(migration.transition);
    metadata.retirement_task_ids = Some(migration.retirement_task_ids);
    metadata.prerequisite_evidence_paths = Some(
        migration
            .prerequisites
            .iter()
            .map(|input| input.path.clone())
            .collect(),
    );
    metadata.retirement_gate = legion_contracts::orchestration::PatchValue::Set(
        legion_contracts::workflow_board::WorkflowBoardRetirementGate {
            task_checks: Vec::new(),
            prerequisite_inputs: migration
                .prerequisites
                .into_iter()
                .map(
                    |input| legion_contracts::workflow_board::WorkflowBoardSourceInputDigest {
                        path: input.path,
                        digest: format!("sha256:{}", input.digest),
                    },
                )
                .collect(),
        },
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn risk_source_exit_is_exact_and_never_defaulted() {
        let mut source = json!({"kind":"risk-first","rationale":"Observe uncertainty","granularity":"balanced","outcomes":[],"risk":{"uncertainty":"Does it retain output?","probeTaskId":"probe","dependentTaskIds":["dependent"]}});
        let mapped = map_source_strategy(&source).expect("supported common fields");
        assert!(mapped.strategy_metadata.probe_exit_criterion().is_none());
        source["risk"]["probeExitCriterion"] =
            json!({"checkId":"qualified-check","expectedExitCode":0});
        let mapped = map_source_strategy(&source).expect("explicit exit");
        assert_eq!(
            serde_json::to_value(mapped.strategy_metadata.probe_exit_criterion()).expect("encode"),
            source["risk"]["probeExitCriterion"]
        );
        source["risk"]["probeExitCriterion"]["expectedExitCode"] = json!(1);
        assert!(map_source_strategy(&source).is_err());
        source["risk"]["probeExitCriterion"] = json!(null);
        assert!(
            map_source_strategy(&source).is_err(),
            "Explicit null cannot silently become absent"
        );
    }
}
