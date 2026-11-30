//! Typed command proposals; source preparation still requires semantic migration before takeover.
#[path = "workflow_board_cli_acceptance_plan.rs"]
mod acceptance_plan;
#[path = "workflow_board_cli_manual_external_procedure.rs"]
mod manual_external_procedure;

use std::collections::BTreeSet;

use legion_contracts::workflow_board::{
    WorkflowBoardAcceptanceCriterion, WorkflowBoardCliImportNativeCheckTranslation as Translation,
    WorkflowBoardCliImportPreparationMapping as Mapping,
    WorkflowBoardCliImportPreparationMethodKind as Kind,
    WorkflowBoardCliImportPreparationReview as Review, WorkflowBoardPlannedCheck,
};
use serde_json::Value;

use crate::workflow_board_cli_scan::ScannedTask;

pub(crate) fn translate(
    review: &mut Review,
    mappings: Option<&[Mapping]>,
    criteria: &[WorkflowBoardAcceptanceCriterion],
    tasks: &[ScannedTask],
    plan: Option<&Value>,
    preparation_source: Option<(&str, &str)>,
) {
    review.native_acceptance_plan_proposals.clear();
    review.native_acceptance_plan_proposals_truncated = false;
    review.native_check_translations.clear();
    review.native_check_alternatives.clear();
    review.native_check_alternatives_truncated = false;
    review.native_check_translation_diagnostics.clear();
    review.native_manual_external_procedure_proposals.clear();
    let Some(mappings) = mappings.filter(|rows| rows.len() <= 128) else {
        review.native_check_translation_diagnostics.push("acceptanceMappings: [invalid_mappings] Expected at most 128 valid unique criterion mappings and methods".into());
        return;
    };
    let mut attempted = 0;
    let mut bytes = 0;
    for mapping in mappings {
        match translate_mapping(review, mapping, criteria, tasks, plan) {
            Ok(value) => review.native_check_translations.push(value),
            Err(error) => review.native_check_translation_diagnostics.push(format!(
                "acceptanceMappings[{}]: {error}",
                mapping.criterion_id
            )),
        }
        if mapping.methods.len() > 1 {
            for method in &mapping.methods {
                if attempted >= 128 || bytes >= 256 * 1024 {
                    review.native_check_alternatives_truncated = true;
                    break;
                }
                attempted += 1;
                match translate_method(review, mapping, method, criteria, tasks, plan) {
                    Ok(value) => {
                        let size = serde_json::to_vec(&value).map_or(usize::MAX, |data| data.len());
                        if size > 256 * 1024 - bytes {
                            review.native_check_alternatives_truncated = true;
                            break;
                        }
                        bytes += size;
                        review.native_check_alternatives.push(value);
                    }
                    Err(error) => review.native_check_translation_diagnostics.push(format!(
                        "acceptanceMappings[{}].methods[{}]: {error}",
                        mapping.criterion_id, method.id
                    )),
                }
            }
        }
    }
    acceptance_plan::propose(review, mappings, criteria, tasks, plan);
    manual_external_procedure::propose(review, mappings, criteria, tasks, preparation_source);
}

fn translate_mapping(
    review: &Review,
    mapping: &Mapping,
    criteria: &[WorkflowBoardAcceptanceCriterion],
    tasks: &[ScannedTask],
    plan: Option<&Value>,
) -> Result<Translation, String> {
    let fail = |code: &str, message: &str| format!("[{code}] {message}");
    if mapping.methods.len() != 1 {
        return Err(fail(
            "selection_required",
            "Multiple alternatives require an explicit selected method; no all-of or first-method default is inferred",
        ));
    }
    translate_method(review, mapping, &mapping.methods[0], criteria, tasks, plan)
}

fn translate_method(
    review: &Review,
    mapping: &Mapping,
    method: &legion_contracts::workflow_board::WorkflowBoardCliImportPreparationMethod,
    criteria: &[WorkflowBoardAcceptanceCriterion],
    tasks: &[ScannedTask],
    plan: Option<&Value>,
) -> Result<Translation, String> {
    let fail = |code: &str, message: &str| format!("[{code}] {message}");
    if !criteria
        .iter()
        .any(|criterion| criterion.id == mapping.criterion_id)
    {
        return Err(fail(
            "unknown_criterion",
            "Criterion is absent from selected source specification",
        ));
    }
    if [
        &mapping.criterion_id,
        &method.id,
        &method.expected_observation,
    ]
    .into_iter()
    .chain(mapping.task_ids.iter())
    .chain(mapping.not_applicable_when.iter())
    .any(|text| text.trim().is_empty() || text.len() > 8192)
    {
        return Err(fail(
            "text_limit",
            "Source identities and observations require 1–8192 bytes",
        ));
    }
    if mapping.task_ids.is_empty()
        || mapping.task_ids.len() > 128
        || mapping.task_ids.iter().collect::<BTreeSet<_>>().len() != mapping.task_ids.len()
    {
        return Err(fail(
            "task_coverage",
            "Unique responsible tasks are required",
        ));
    }
    for id in &mapping.task_ids {
        if tasks.iter().filter(|task| task.id == *id).count() != 1
            || !tasks.iter().any(|task| {
                task.id == *id
                    && task.source_spec_id.as_deref() == Some(review.assessment.spec_id.as_str())
            })
        {
            return Err(fail(
                "unknown_task",
                "Each responsible task must belong exactly to the selected source specification",
            ));
        }
    }
    if !matches!(method.kind, Kind::TaskCheck | Kind::IntegrationCheck)
        || method.validator_id.is_some()
        || method.procedure.is_some()
    {
        return Err(fail(
            "unsupported_method",
            "Only exact task/integration commands without unrelated fields have a native command proposal",
        ));
    }
    let command = method
        .command
        .as_deref()
        .ok_or_else(|| fail("missing_command", "A command is required"))?;
    let argv = literal_argv(command).ok_or_else(|| {
        fail(
            "command_translation",
            "Command cannot be represented losslessly by the bounded literal argv grammar",
        )
    })?;
    validate_method_binding(method, mapping, tasks, &review.assessment.spec_id, plan)?;
    let check = serde_json::from_value::<WorkflowBoardPlannedCheck>(serde_json::json!({
        "id":format!("cli:{}:{}:{}",mapping.criterion_id.len(),mapping.criterion_id,method.id),
        "criterionId":mapping.criterion_id,"argv":argv,"description":method.expected_observation
    }))
    .map_err(|error| fail("native_validation", &error.to_string()))?;
    Ok(Translation {
        criterion_id: mapping.criterion_id.clone(), method_id: method.id.clone(), kind: method.kind,
        source_command: command.into(), expected_observation: method.expected_observation.clone(),
        task_ids: mapping.task_ids.clone(), task_id: method.task_id.clone(),
        not_applicable_when: mapping.not_applicable_when.clone(), planned_check: check,
        limitations:vec!["Proposed native command only; historical source approval is not current native approval, and policy-2 takeover remains blocked.".into(),"Expected observation and applicability remain separate obligations; process success cannot prove narrative outcomes. Source phase, boundary and evidence contracts still need explicit native acceptance.".into()],
    })
}

fn validate_method_binding(
    method: &legion_contracts::workflow_board::WorkflowBoardCliImportPreparationMethod,
    mapping: &Mapping,
    tasks: &[ScannedTask],
    spec_id: &str,
    plan: Option<&Value>,
) -> Result<(), String> {
    let fail = |code: &str, message: &str| format!("[{code}] {message}");
    let command = method
        .command
        .as_deref()
        .ok_or_else(|| fail("missing_command", "A command is required"))?;
    match method.kind {
        Kind::TaskCheck => {
            let task = method
                .task_id
                .as_ref()
                .filter(|id| mapping.task_ids.contains(id))
                .and_then(|id| tasks.iter().find(|task| task.id == *id))
                .ok_or_else(|| fail("unknown_check", "Task check must name a responsible task"))?;
            if !task
                .source_verification_commands
                .iter()
                .any(|value| value.trim() == command.trim())
            {
                return Err(fail(
                    "unknown_check",
                    "Command is absent from the responsible task's original checks",
                ));
            }
        }
        Kind::IntegrationCheck => {
            if method.task_id.is_some()
                || !plan.is_some_and(|plan| {
                    plan.get("specId").and_then(Value::as_str) == Some(spec_id)
                        && plan
                            .get("verificationCommands")
                            .and_then(Value::as_array)
                            .is_some_and(|commands| {
                                commands.iter().any(|value| {
                                    value
                                        .as_str()
                                        .is_some_and(|value| value.trim() == command.trim())
                                })
                            })
                })
            {
                return Err(fail(
                    "unplanned_integration_check",
                    "Integrated command must match the selected specification's source plan; task-local evidence is not substituted",
                ));
            }
        }
        _ => unreachable!(),
    }
    Ok(())
}

fn literal_argv(command: &str) -> Option<Vec<String>> {
    legion_contracts::workflow_board::cli_literal_argv(command)
}

#[cfg(test)]
mod tests {
    use super::{literal_argv, validate_method_binding};

    #[test]
    fn integration_check_requires_original_plan_command_and_spec()
    -> Result<(), Box<dyn std::error::Error>> {
        let method = serde_json::from_value(
            serde_json::json!({"id":"integration","kind":"integration_check","command":"node test/integration.js","expectedObservation":"Components exchange the expected result."}),
        )?;
        let mapping = serde_json::from_value(
            serde_json::json!({"criterionId":"AC-1","taskIds":["T-1"],"methods":[],"methodSelection":"sole_method"}),
        )?;
        for (plan, expected) in [
            (
                serde_json::json!({"specId":"spec-1","verificationCommands":["node test/integration.js"]}),
                true,
            ),
            (
                serde_json::json!({"specId":"other","verificationCommands":["node test/integration.js"]}),
                false,
            ),
            (
                serde_json::json!({"specId":"spec-1","verificationCommands":["node test/unit.js"]}),
                false,
            ),
            (serde_json::json!({"specId":"spec-1"}), false),
        ] {
            assert_eq!(
                validate_method_binding(&method, &mapping, &[], "spec-1", Some(&plan)).is_ok(),
                expected
            );
        }
        Ok(())
    }

    #[test]
    fn literal_translation_preserves_quotes_and_rejects_shell_semantics() {
        assert_eq!(
            literal_argv("node --test \"test/check file.js\""),
            Some(vec![
                "node".into(),
                "--test".into(),
                "test/check file.js".into()
            ])
        );
        for command in [
            "node $FILE",
            "node %FILE%",
            "node *.js",
            "node a && node b",
            "sh -c run",
            "A=1 node test",
            "node \"unterminated",
            "node 'file'",
            "node path\\file",
            "node # ignored",
            "node ^argument",
        ] {
            assert!(literal_argv(command).is_none(), "{command}");
        }
    }
}
