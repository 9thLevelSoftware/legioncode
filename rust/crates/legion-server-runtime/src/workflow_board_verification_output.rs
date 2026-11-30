//! Observes bounded task output changes; callers establish approval and owned process completion.
use legion_contracts::workflow_board::{WorkflowBoardPlannedCheck, WorkflowBoardTaskContract};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
#[path = "workflow_board_verification_output/capture.rs"]
mod capture;
pub use capture::{OutputSnapshot, capture};

pub const OBSERVED_BOUNDARY: &str = "native-check-product-inputs-plus-exact-output/v1";
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VerificationOutputAnchor {
    pub approval_id: String,
    pub plan_digest: String,
    pub policy_digest: String,
    pub runner_digest: String,
    pub execution_id: String,
}
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FrozenOutputScope {
    anchor: VerificationOutputAnchor,
    task_id: String,
    native_check_id: String,
    command_index: usize,
    native_argv_fingerprint: String,
    task_contract_digest: String,
    output_path: String,
}
fn digest(value: &impl Serialize) -> Result<String, String> {
    Ok(legion_workflows::sha256_prefixed(
        &serde_json::to_vec(value).map_err(|_| "Output subject cannot encode")?,
    ))
}
fn hash(value: &str) -> bool {
    value.strip_prefix("sha256:").is_some_and(|raw| {
        raw.len() == 64
            && raw
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}
fn text(value: &str) -> bool {
    !value.trim().is_empty() && value.len() <= 256 && !value.chars().any(char::is_control)
}
fn forbidden_output(pattern: &str, output: &str) -> bool {
    let key = pattern.replace('\\', "/").to_ascii_lowercase();
    let output = output.to_ascii_lowercase();
    pattern.contains(['*', '?', '[', ']'])
        || key == output
        || output.starts_with(&format!("{key}/"))
}

impl FrozenOutputScope {
    pub fn freeze(
        anchor: VerificationOutputAnchor,
        task: &WorkflowBoardTaskContract,
        check: &WorkflowBoardPlannedCheck,
        command_index: usize,
    ) -> Result<Self, String> {
        let outputs = task
            .expected_artifacts
            .as_deref()
            .ok_or("An exact declared output is required")?;
        let argv = task
            .verification_commands
            .as_ref()
            .and_then(|commands| commands.get(command_index))
            .ok_or("Exact original task verification command is required")?;
        if outputs.len() != 1
            || !task.files_allowed.contains(&outputs[0])
            || task
                .files_forbidden
                .as_ref()
                .is_some_and(|paths| paths.iter().any(|path| forbidden_output(path, &outputs[0])))
            || task
                .required_outputs
                .as_ref()
                .is_some_and(|outputs| !outputs.is_empty())
            || check.owner_task_id.as_deref() != Some(task.task_id.as_str())
            || check.argv != *argv
            || argv.is_empty()
            || argv.len() > 64
            || argv
                .iter()
                .any(|arg| arg.is_empty() || arg.len() > 4096 || arg.contains('\0'))
            || ![
                &anchor.approval_id,
                &anchor.execution_id,
                &task.task_id,
                &check.id,
            ]
            .into_iter()
            .all(|v| text(v))
            || ![
                &anchor.plan_digest,
                &anchor.policy_digest,
                &anchor.runner_digest,
            ]
            .into_iter()
            .all(|v| hash(v))
        {
            return Err("Only one exact task-authorized output and matching command/approval anchor are supported".into());
        }
        crate::workflow_board_component_assurance::factory::bounded_product_path(&outputs[0])?;
        let command = BTreeMap::from([
            ("command", serde_json::json!(argv)),
            ("index", serde_json::json!(command_index)),
            ("taskId", serde_json::json!(task.task_id)),
        ]);
        Ok(Self {
            anchor,
            task_id: task.task_id.clone(),
            native_check_id: check.id.clone(),
            command_index,
            native_argv_fingerprint: digest(&command)?,
            task_contract_digest: digest(task)?,
            output_path: outputs[0].clone(),
        })
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ObservedOutputFile {
    pub sha256: String,
    pub mode: String,
    pub bytes: u64,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VerificationOutputObservation {
    pub scope: FrozenOutputScope,
    pub checkout_digest: String,
    pub before_snapshot_digest: String,
    pub after_snapshot_digest: String,
    pub before: Option<ObservedOutputFile>,
    pub after: ObservedOutputFile,
    pub integrity: &'static str,
    pub confidentiality: &'static str,
    pub observed_boundary: &'static str,
}
#[derive(Debug)]
pub enum OutputDelta {
    Unchanged,
    Observed(Box<VerificationOutputObservation>),
}
pub fn classify(
    scope: &FrozenOutputScope,
    before: &OutputSnapshot,
    after: &OutputSnapshot,
) -> Result<OutputDelta, String> {
    let frozen = digest(scope)?;
    if before.scope_digest != frozen
        || after.scope_digest != frozen
        || before.checkout_digest != after.checkout_digest
    {
        return Err(
            "Output snapshots belong to different frozen command or physical checkout".into(),
        );
    }
    let paths: BTreeSet<_> = before.files.keys().chain(after.files.keys()).collect();
    for path in paths {
        if path != &scope.output_path && before.files.get(path) != after.files.get(path) {
            return Err(format!(
                "Verification changed product outside exact expectedArtifacts: {path}"
            ));
        }
    }
    let previous = before.files.get(&scope.output_path).cloned().flatten();
    let current = after.files.get(&scope.output_path).cloned().flatten();
    if previous == current {
        return Ok(OutputDelta::Unchanged);
    }
    let current =
        current.ok_or("Deletion is outside the bounded regular-output provenance case")?;
    Ok(OutputDelta::Observed(Box::new(
        VerificationOutputObservation {
            scope: scope.clone(),
            checkout_digest: before.checkout_digest.clone(),
            before_snapshot_digest: before.digest.clone(),
            after_snapshot_digest: after.digest.clone(),
            before: previous,
            after: current,
            integrity: "untrusted",
            confidentiality: "sealed",
            observed_boundary: OBSERVED_BOUNDARY,
        },
    )))
}
#[cfg(test)]
#[path = "workflow_board_verification_output/tests.rs"]
mod tests;
