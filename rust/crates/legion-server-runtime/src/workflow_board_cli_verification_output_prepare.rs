use super::{
    DecisionPrincipal, ProjectWorkflowBoardService, Result, RunInput, authority, db_lock_err,
    denied, digest, map_repo_err, project, repo, store,
};
use crate::{
    workflow_board_check_identity::CheckLaunchIdentity,
    workflow_board_verification_output::{
        FrozenOutputScope, OutputSnapshot, VerificationOutputAnchor,
    },
};
use std::path::PathBuf;
pub(super) struct Prepared {
    pub root: PathBuf,
    pub checkout: String,
    pub id: String,
    pub request: String,
    pub source: store::SourceSubject,
    pub argv: Vec<String>,
    pub runner: CheckLaunchIdentity,
    pub scope: FrozenOutputScope,
    pub before: OutputSnapshot,
    pub product: String,
    pub inputs: String,
    pub commit: Option<String>,
}
pub(super) fn prepare(
    service: &ProjectWorkflowBoardService,
    input: &RunInput,
    actor: DecisionPrincipal<'_>,
    root: PathBuf,
    checkout: String,
    id: String,
    request: String,
) -> Result<Prepared> {
    let conn = service
        .orchestrator_ref()
        .sink()
        .db()
        .lock()
        .map_err(|_| db_lock_err())?;
    authority(&conn, actor)?;
    project(&conn, input.project_id.as_str(), input.card_id.as_str())?;
    if crate::workflow_board_execute_admission::checkout_has_active_writer(&conn, &checkout)? {
        return Err(denied(
            "The output checkout has an active or unresolved native writer",
        ));
    }
    crate::workflow_board_recovery::reconcile_card_external_edits(
        &conn,
        input.card_id.as_str(),
        &crate::outbox_state::utc_now_iso(),
    )?;
    crate::workflow_board_assurance::require_card_supported(&conn, input.card_id.as_str())?;
    crate::workflow_board_execute_admission::reject_cli_source_marker_for_check(
        &conn,
        input.card_id.as_str(),
        &root,
    )?;
    crate::workflow_board_cli_source_guard::require_current(&conn, input.card_id.as_str(), &root)?;
    let product = crate::workflow_board_snapshot::compute_product_snapshot_digest(&root);
    let planning =
        repo::get_card_planning_detail(&conn, input.card_id.as_str()).map_err(map_repo_err)?;
    let card = &planning.card_detail.card;
    crate::workflow_board_types::check_revision(
        input.card_id.as_str(),
        card.revision,
        input.expected_revision,
    )?;
    if card.status != "active"
        || !matches!(card.stage.as_str(), "execute" | "ship")
        || card.archived_at.is_some()
    {
        return Err(denied(
            "Run output verification only on an active approved Execute or Ship card",
        ));
    }
    let dir = crate::workflow_board_fs::ensure_confined_card_dir(&root, input.card_id.as_str())?;
    if !crate::workflow_board_recovery::verify_disk_task_contracts(
        &dir,
        input.card_id.as_str(),
        &planning,
    ) {
        return Err(denied("Native task contracts changed on disk"));
    }
    let source =
        store::derive(&conn, input.card_id.as_str(), &input.check_id).map_err(map_repo_err)?;
    if digest(&source)? != input.expected_source_subject_digest {
        return Err(denied("The exact output source subject changed"));
    }
    let FrozenCommand {
        argv,
        runner,
        scope,
    } = freeze_command(card, &source, &root, &id)?;
    let before =
        crate::workflow_board_verification_output::capture(&root, &scope).map_err(denied)?;
    if before.checkout_digest() != legion_workflows::sha256_prefixed(checkout.as_bytes()) {
        return Err(denied("Physical output checkout identity changed"));
    }
    let inputs = crate::workflow_board_snapshot::capture_check_source_inputs(&root)?;
    let commit = crate::workflow_board_snapshot::resolve_head_commit_sha(&root);
    Ok(Prepared {
        root,
        checkout,
        id,
        request,
        source,
        argv,
        runner,
        scope,
        before,
        product,
        inputs,
        commit,
    })
}

pub(super) fn revalidate_claimed(
    service: &ProjectWorkflowBoardService,
    input: &RunInput,
    actor: DecisionPrincipal<'_>,
    prepared: &Prepared,
) -> Result<()> {
    let conn = service
        .orchestrator_ref()
        .sink()
        .db()
        .lock()
        .map_err(|_| db_lock_err())?;
    authority(&conn, actor)?;
    project(&conn, input.project_id.as_str(), input.card_id.as_str())?;
    if crate::workflow_board_execute_admission::checkout_has_active_writer_excluding_planned_claim(
        &conn,
        &prepared.checkout,
        &prepared.id,
    )? {
        return Err(denied(
            "Another native writer entered before the output claim",
        ));
    }
    crate::workflow_board_cli_source_guard::require_current(
        &conn,
        input.card_id.as_str(),
        &prepared.root,
    )?;
    crate::workflow_board_execute_admission::reject_cli_source_marker_for_check(
        &conn,
        input.card_id.as_str(),
        &prepared.root,
    )?;
    if store::derive(&conn, input.card_id.as_str(), &input.check_id).map_err(map_repo_err)?
        != prepared.source
        || crate::workflow_board_snapshot::capture_check_source_inputs(&prepared.root)?
            != prepared.inputs
        || crate::workflow_board_snapshot::compute_product_snapshot_digest(&prepared.root)
            != prepared.product
        || crate::workflow_board_snapshot::resolve_head_commit_sha(&prepared.root)
            != prepared.commit
        || CheckLaunchIdentity::capture(&prepared.root, &prepared.argv[0])?.digest
            != prepared.runner.digest
    {
        return Err(denied(
            "Output source, revision or runner changed before process spawn",
        ));
    }
    let current =
        crate::workflow_board_verification_output::capture(&prepared.root, &prepared.scope)
            .map_err(denied)?;
    prepared.before.require_identical(&current).map_err(denied)
}

struct FrozenCommand {
    argv: Vec<String>,
    runner: CheckLaunchIdentity,
    scope: FrozenOutputScope,
}
fn freeze_command(
    card: &repo::types::CardRow,
    source: &store::SourceSubject,
    root: &std::path::Path,
    id: &str,
) -> Result<FrozenCommand> {
    if crate::workflow_board_immutable_route::selected(card.plan_json.as_deref(), &source.check_id)?
        .is_some()
    {
        return Err(denied(
            "Output-producing verification cannot substitute for an immutable-input Check",
        ));
    }
    let plan: legion_contracts::workflow_board::WorkflowBoardPlanDocument = serde_json::from_str(
        card.plan_json
            .as_deref()
            .ok_or_else(|| denied("Plan unavailable"))?,
    )
    .map_err(|_| denied("Plan malformed"))?;
    let task = plan
        .tasks
        .iter()
        .find(|task| task.task_id == source.task_id)
        .ok_or_else(|| denied("Source task unavailable"))?;
    let check = plan
        .checks
        .iter()
        .find(|check| check.id == source.check_id)
        .ok_or_else(|| denied("Source Check unavailable"))?;
    let argv = check.argv.clone();
    let runner = CheckLaunchIdentity::capture(root, &argv[0])?;
    let scope = FrozenOutputScope::freeze(
        VerificationOutputAnchor {
            approval_id: source.plan_approval_id.clone(),
            plan_digest: source.plan_digest.clone(),
            policy_digest: source.plan_manifest_digest.clone(),
            runner_digest: runner.digest.clone(),
            execution_id: id.to_owned(),
        },
        task,
        check,
        source.command_index,
    )
    .map_err(denied)?;
    Ok(FrozenCommand {
        argv,
        runner,
        scope,
    })
}
