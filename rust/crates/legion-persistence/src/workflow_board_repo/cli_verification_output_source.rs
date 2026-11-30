use super::{Connection, Result, SourceSubject, blocked, digest};
use crate::workflow_board_repo::{
    self as repo, cli_adoption_plan_mapping, cli_adoption_spec_mapping,
};
use legion_contracts::workflow_board::{
    WorkflowBoardCliPlanSourceObligationKind as Kind, WorkflowBoardPlanDocument as Plan,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;
pub fn derive(conn: &Connection, card: &str, check: &str) -> Result<SourceSubject> {
    let mapping = cli_adoption_plan_mapping::require_approved(conn, card)?
        .ok_or_else(|| blocked("Current approved policy-2 Plan mapping is required"))?;
    let draft = cli_adoption_spec_mapping::adoption(conn, card)?
        .ok_or_else(|| blocked("Exact policy-2 draft is required"))?;
    if draft.assurance_source.as_ref().is_some_and(|source| {
        source.records.iter().any(|row| {
            row.kind == legion_contracts::workflow_board::WorkflowBoardCliAssuranceSourceKind::Plan
                && row
                    .payload
                    .as_ref()
                    .is_none_or(|v| v["security"]["mode"] != "adapter-default")
        })
    }) {
        return Err(blocked(
            "Broader information-flow policy remains unsupported",
        ));
    }
    let manifest = draft
        .plan_obligations
        .as_ref()
        .ok_or_else(|| blocked("Original confirmed Plan manifest unavailable"))?;
    let planning = repo::get_card_planning_detail(conn, card)?;
    let current = &planning.card_detail.card;
    let plan: Plan = serde_json::from_str(
        current
            .plan_json
            .as_deref()
            .ok_or_else(|| blocked("Authored Plan unavailable"))?,
    )
    .map_err(|_| blocked("Authored Plan malformed"))?;
    let Selected {
        check,
        task,
        ordinal,
        output,
    } = select(&plan, check)?;
    let source: Vec<_> = manifest
        .obligations
        .iter()
        .filter(|row| {
            row.kind == Kind::Task
                && row
                    .payload
                    .as_ref()
                    .is_some_and(|raw| raw["id"] == task.task_id)
        })
        .collect();
    if source.len() != 1 {
        return Err(blocked("Exact original source task is required"));
    }
    let original = source[0];
    let raw = original
        .payload
        .as_ref()
        .ok_or_else(|| blocked("Original task payload unavailable"))?;
    let raw_command = raw["contract"]["verificationCommands"]
        .get(ordinal)
        .and_then(Value::as_str)
        .ok_or_else(|| blocked("Original command text unavailable"))?;
    let command = legion_contracts::workflow_board::cli_literal_argv(raw_command)
        .ok_or_else(|| blocked("Original lossless command unavailable"))?;
    if command != check.argv
        || raw["specId"] != draft.preparation_source.spec_id
        || raw["contract"]["expectedArtifacts"] != json!([output])
        || digest(raw)? != original.digest
    {
        return Err(blocked("Original task command/output identity differs"));
    }
    let approval:String=conn.query_row("SELECT id FROM workflow_board_approvals WHERE card_id=?1 AND gate='plan' AND status='valid' AND plan_digest=?2 AND artifact_digest=?2 ORDER BY revision DESC LIMIT 1",rusqlite::params![card,current.plan_digest],|row|row.get(0)).map_err(super::sql)?;
    Ok(SourceSubject {
        project_id: current.project_id.clone(),
        card_id: card.into(),
        card_revision: current.revision,
        plan_approval_id: approval,
        plan_digest: current
            .plan_digest
            .clone()
            .ok_or_else(|| blocked("Plan digest unavailable"))?,
        spec_digest: current
            .spec_digest
            .clone()
            .ok_or_else(|| blocked("Spec digest unavailable"))?,
        plan_mapping_digest: mapping.digest,
        source_digest: draft.source_digest.clone(),
        plan_manifest_digest: manifest.digest.clone(),
        source_spec_id: draft.preparation_source.spec_id.clone(),
        source_task_key: original.key.clone(),
        source_task_digest: original.digest.clone(),
        source_refs: original.source_refs.clone(),
        task_id: task.task_id.clone(),
        check_id: check.id.clone(),
        command_index: ordinal,
        argv_digest: digest(&check.argv)?,
        command_fingerprint: source_command_fingerprint(&task.task_id, ordinal, raw_command)?,
        task_contract_digest: digest(task)?,
        output_path: output.clone(),
    })
}

struct Selected<'a> {
    check: &'a legion_contracts::workflow_board::WorkflowBoardPlannedCheck,
    task: &'a legion_contracts::workflow_board::WorkflowBoardTaskContract,
    ordinal: usize,
    output: &'a String,
}
fn select<'a>(plan: &'a Plan, check: &str) -> Result<Selected<'a>> {
    let check = plan
        .checks
        .iter()
        .find(|row| row.id == check)
        .ok_or_else(|| blocked("Approved planned Check unavailable"))?;
    let task = plan
        .tasks
        .iter()
        .find(|row| Some(row.task_id.as_str()) == check.owner_task_id.as_deref())
        .ok_or_else(|| blocked("Exact Check task owner required"))?;
    let commands = task
        .verification_commands
        .as_ref()
        .ok_or_else(|| blocked("Original task commands unavailable"))?;
    let ordinal = unique_ordinal(commands, &check.argv)?;
    let output = task
        .expected_artifacts
        .as_ref()
        .filter(|paths| paths.len() == 1)
        .and_then(|paths| paths.first())
        .ok_or_else(|| blocked("One exact declared task output is required"))?;
    if !task.files_allowed.contains(output)
        || output.contains(['*', '?', '[', ']', '\\', ':'])
        || output
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
        || task.files_forbidden.as_ref().is_some_and(|paths| {
            paths.iter().any(|path| {
                path.eq_ignore_ascii_case(output) || path.contains(['*', '?', '[', ']'])
            })
        })
    {
        return Err(blocked(
            "Only exact literal allowed task output is supported",
        ));
    }
    Ok(Selected {
        check,
        task,
        ordinal,
        output,
    })
}
fn unique_ordinal(commands: &[Vec<String>], argv: &[String]) -> Result<usize> {
    let ordinals: Vec<_> = commands
        .iter()
        .enumerate()
        .filter(|(_, command)| command.as_slice() == argv)
        .map(|(i, _)| i)
        .collect();
    if ordinals.len() != 1 {
        return Err(blocked("Source command ordinal must be unique"));
    }
    Ok(ordinals[0])
}
fn source_command_fingerprint(task: &str, index: usize, command: &str) -> Result<String> {
    let value = BTreeMap::from([
        ("command", json!(command)),
        ("index", json!(index)),
        ("taskId", json!(task)),
    ]);
    digest(&value)?
        .strip_prefix("sha256:")
        .map(str::to_owned)
        .ok_or_else(|| blocked("Original command fingerprint unavailable"))
}
#[cfg(test)]
mod tests {
    use super::{source_command_fingerprint, unique_ordinal};
    #[test]
    fn source_fingerprint_preserves_raw_text_and_refuses_ambiguous_ordinal() {
        assert_eq!(
            source_command_fingerprint("task", 0, "git diff --exit-code").expect("hash"),
            "27e864e8f77a9d99018c0d4be1e627bed164b39b30249c308cc6319a03729bc5"
        );
        let spaced = "git  diff --exit-code";
        assert_ne!(
            source_command_fingerprint("task", 0, spaced).expect("hash"),
            source_command_fingerprint("task", 0, "git diff --exit-code").expect("hash")
        );
        let argv =
            legion_contracts::workflow_board::cli_literal_argv(spaced).expect("literal argv");
        assert_eq!(
            argv,
            legion_contracts::workflow_board::cli_literal_argv("git diff --exit-code")
                .expect("argv")
        );
        assert_eq!(
            unique_ordinal(std::slice::from_ref(&argv), &argv).expect("ordinal"),
            0
        );
        assert!(unique_ordinal(&[argv.clone(), argv.clone()], &argv).is_err());
        assert!(unique_ordinal(&[], &argv).is_err());
    }
}
