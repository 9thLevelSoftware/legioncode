use super::{
    DecisionPrincipal, ProjectWorkflowBoardService, Receipt, Result, RunInput, authority,
    db_lock_err, denied, map_repo_err, preparation::Prepared, project, repo, store,
};
use crate::workflow_board_verification_output::{OutputDelta, capture, classify};
pub(super) fn finish(
    service: &ProjectWorkflowBoardService,
    input: &RunInput,
    actor: DecisionPrincipal<'_>,
    prepared: &Prepared,
    execution: &crate::workflow_board_checks::OwnedOutputCheckExecution,
    manual: &crate::workflow_board_checks::manual_claim::ManualCheck<'_>,
) -> Result<Receipt> {
    require_service_held(service, &execution.owner)?;
    let after = capture(&prepared.root, &prepared.scope).map_err(denied)?;
    let OutputDelta::Observed(observed) =
        classify(&prepared.scope, &prepared.before, &after).map_err(denied)?
    else {
        return Err(denied(
            "The exact declared regular output was missing or unchanged; no evidence was admitted",
        ));
    };
    if crate::workflow_board_snapshot::resolve_head_commit_sha(&prepared.root) != prepared.commit {
        return Err(denied("Git source HEAD changed during output verification"));
    }
    let after_product =
        crate::workflow_board_snapshot::compute_product_snapshot_digest(&prepared.root);
    let after_inputs = crate::workflow_board_snapshot::capture_check_source_inputs(&prepared.root)?;
    if crate::workflow_board_check_identity::CheckLaunchIdentity::capture(
        &prepared.root,
        &prepared.argv[0],
    )?
    .digest
        != prepared.runner.digest
    {
        return Err(denied("The output executable or runner endpoint changed"));
    }
    let evidence = build_evidence(
        input,
        prepared,
        execution,
        *observed,
        after_product,
        after_inputs,
        &after,
    );
    let conn = service
        .orchestrator_ref()
        .sink()
        .db()
        .lock()
        .map_err(|_| db_lock_err())?;
    crate::workflow_board_cli_source_guard::with_current(
        &conn,
        input.card_id.as_str(),
        &prepared.root,
        |tx| {
            require_held(tx, &execution.owner)?;
            authority(tx, actor)?;
            project(tx, input.project_id.as_str(), input.card_id.as_str())?;
            crate::workflow_board_recovery::reconcile_card_external_edits(
                tx,
                input.card_id.as_str(),
                &crate::outbox_state::utc_now_iso(),
            )?;
            crate::workflow_board_execute_admission::reject_cli_source_marker_for_check(
                tx,
                input.card_id.as_str(),
                &prepared.root,
            )?;
            let card = repo::get_card_detail(tx, input.card_id.as_str())
                .map_err(map_repo_err)?
                .card;
            if card.status != "active" || !matches!(card.stage.as_str(), "execute" | "ship") {
                return Err(denied("Output authorization phase changed"));
            }
            if store::derive(tx, input.card_id.as_str(), &input.check_id).map_err(map_repo_err)?
                != prepared.source
            {
                return Err(denied(
                    "Output source/Plan authority changed during the command",
                ));
            }
            let current = capture(&prepared.root, &prepared.scope).map_err(denied)?;
            if current.digest() != after.digest()
                || current.checkout_digest() != after.checkout_digest()
                || crate::workflow_board_snapshot::resolve_head_commit_sha(&prepared.root)
                    != prepared.commit
                || crate::workflow_board_snapshot::capture_check_source_inputs(&prepared.root)?
                    != evidence.after_source_inputs_digest
                || crate::workflow_board_snapshot::compute_product_snapshot_digest(&prepared.root)
                    != evidence.after_product_snapshot_digest
                || crate::workflow_board_check_identity::CheckLaunchIdentity::capture(
                    &prepared.root,
                    &prepared.argv[0],
                )?
                .digest
                    != prepared.runner.digest
            {
                return Err(denied(
                    "Output bytes, source or runner changed before admission",
                ));
            }
            manual.settle_in(tx, &execution.owner, &execution.lifecycle)?;
            store::record_native(
                tx,
                &execution.owner,
                &evidence,
                &crate::outbox_state::utc_now_iso(),
            )
            .map_err(map_repo_err)
        },
    )
}

fn require_held(
    conn: &rusqlite::Connection,
    owner: &legion_persistence::workflow_board_repo::planned_check_claims::Claim,
) -> Result<()> {
    let current = legion_persistence::workflow_board_repo::planned_check_claims::read(
        conn,
        &owner.record().claim_id,
    )
    .map_err(map_repo_err)?
    .ok_or_else(|| denied("Output checkout claim disappeared"))?;
    if current != *owner.record() || current.settlement.is_some() {
        return Err(denied(
            "The exact durable checkout fence must remain held through output capture",
        ));
    }
    Ok(())
}

fn build_evidence(
    input: &RunInput,
    prepared: &Prepared,
    execution: &crate::workflow_board_checks::OwnedOutputCheckExecution,
    observed: crate::workflow_board_verification_output::VerificationOutputObservation,
    after_product: String,
    after_inputs: String,
    after: &crate::workflow_board_verification_output::OutputSnapshot,
) -> store::EvidenceInput {
    let file = |value: crate::workflow_board_verification_output::ObservedOutputFile| {
        legion_contracts::workflow_board::VerificationOutputFile {
            sha256: value.sha256,
            mode: value.mode,
            bytes: value.bytes,
        }
    };
    store::EvidenceInput {
        command_id: input.command_id.clone(),
        request_digest: prepared.request.clone(),
        exit_code: 0,
        stdout_digest: execution.stdout_digest.clone(),
        source: prepared.source.clone(),
        claim_id: execution.owner.record().claim_id.clone(),
        receipt_id: prepared.id.clone(),
        checkout_digest: after.checkout_digest().into(),
        runner_digest: prepared.runner.digest.clone(),
        before_product_snapshot_digest: prepared.product.clone(),
        after_product_snapshot_digest: after_product,
        before_source_inputs_digest: prepared.inputs.clone(),
        after_source_inputs_digest: after_inputs,
        before_inventory_digest: prepared.before.digest().into(),
        after_inventory_digest: after.digest().into(),
        before: observed.before.map(file),
        after: file(observed.after),
        integrity: "untrusted".into(),
        confidentiality: "sealed".into(),
        observed_boundary: crate::workflow_board_verification_output::OBSERVED_BOUNDARY.into(),
    }
}

fn require_service_held(
    service: &ProjectWorkflowBoardService,
    owner: &legion_persistence::workflow_board_repo::planned_check_claims::Claim,
) -> Result<()> {
    let conn = service
        .orchestrator_ref()
        .sink()
        .db()
        .lock()
        .map_err(|_| db_lock_err())?;
    require_held(&conn, owner)
}
