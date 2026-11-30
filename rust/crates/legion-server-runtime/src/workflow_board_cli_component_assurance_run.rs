use super::{Result, asset, conflict, source, store};
use crate::{
    ProjectWorkflowBoardService,
    workflow_board_component_assurance::{
        ComponentCollection, ComponentLifecycle, ComponentStatus, TrustedComponentAssets,
        collect_component, factory::SourceCandidate,
    },
    workflow_board_execute_admission::{
        checkout_has_active_writer_excluding_key, checkout_identity,
    },
    workflow_board_types::{check_revision, db_lock_err, map_repo_err},
};
use legion_contracts::workflow_board::{
    WorkflowBoardComponentAssuranceReceiptView as ReceiptView,
    WorkflowBoardComponentAssuranceRunSubject as Subject,
    WorkflowBoardRunComponentAssuranceInput as Input,
};
use legion_persistence::workflow_board_repo::{
    self as repo, decision_delegation::DecisionPrincipal, types::CardRow,
};
use legion_workflows::sha256_prefixed;
use rusqlite::Connection;

fn authority(conn: &Connection, card: &CardRow, input: &Input) -> Result<store::Binding> {
    use repo::{cli_adoption_plan_mapping, product_governance};
    check_revision(&card.card_id, card.revision, input.expected_revision)?;
    if card.status != "active"
        || !matches!(card.stage.as_str(), "execute" | "ship")
        || card.archived_at.is_some()
    {
        return Err(conflict(
            "Run source assurance on an active approved Execute or Ship card",
        ));
    }
    product_governance::validate_current_plan_product_governance(conn, &card.card_id)
        .map_err(map_repo_err)?;
    if cli_adoption_plan_mapping::require_approved(conn, &card.card_id)
        .map_err(map_repo_err)?
        .is_none()
    {
        return Err(conflict(
            "Source assurance requires the independently approved native Plan mapping",
        ));
    }
    let binding = store::binding_by_digest(conn, &card.card_id, &input.expected_binding_digest)
        .map_err(map_repo_err)?
        .ok_or_else(|| conflict("Source assurance is not bound"))?;
    let subject = &binding.input.subject;
    if binding.binding_digest != input.expected_binding_digest
        || subject.source_method_key != input.source.method_key
        || subject.criterion_id != input.source.criterion_id
        || subject.method_id != input.source.method_id
        || subject.validator_id != input.source.validator_id
        || subject.asset_entry_id != input.source.asset_entry_id
    {
        return Err(conflict("The approved source assurance binding changed"));
    }
    Ok(binding)
}

fn selected_subject(
    conn: &Connection,
    card: &CardRow,
    binding: &store::Binding,
    checkout: &str,
    packet_digest: String,
    source_snapshot_digest: String,
) -> Result<Subject> {
    let original = &binding.input.subject;
    let selected = repo::method_catalog::selected(conn, &card.card_id, &original.criterion_id)
        .map_err(map_repo_err)?
        .filter(|selection| selection.method_id == original.method_id)
        .ok_or_else(|| {
            conflict("Choose the exact approved Assurance method before running its validator")
        })?;
    Ok(Subject {
        binding_digest: binding.binding_digest.clone(),
        plan_approval_id: selected.plan_approval_id,
        native_plan_digest: card
            .plan_digest
            .clone()
            .ok_or_else(|| conflict("The approved native Plan is unavailable"))?,
        card_revision: u64::try_from(card.revision)
            .map_err(|_| conflict("Invalid native card revision"))?,
        checkout_digest: sha256_prefixed(checkout.as_bytes()),
        method_epoch: selected.selection_id,
        packet_digest,
        source_snapshot_digest,
    })
}

fn checkout(candidate: &SourceCandidate) -> Result<String> {
    candidate
        .workspace_root()
        .to_str()
        .and_then(checkout_identity)
        .ok_or_else(|| conflict("The physical source assurance checkout is unavailable"))
}

pub(super) fn receipt_view(receipt: store::Receipt) -> ReceiptView {
    ReceiptView {
        claim_id: receipt.input.claim_id,
        receipt_digest: receipt.receipt_digest,
        subject: receipt.input.subject,
        phase: receipt.phase,
        outcome: receipt.outcome,
        claimed_at: receipt.claimed_at,
        settled_at: receipt.settled_at,
    }
}

fn authenticated_replay(
    conn: &Connection,
    input: &Input,
    card: &str,
    claim: &str,
    actor: DecisionPrincipal<'_>,
) -> Result<Option<ReceiptView>> {
    crate::workflow_board_cli_spec_mapping::require_mapping_project(
        conn,
        card,
        Some(&input.project_id),
    )?;
    let human = legion_persistence::auth_records::active_human_session_grants(
        conn,
        actor.subject,
        actor.session,
        legion_contracts::permissions::EnvironmentScope::OrchestrationOperate,
        crate::http_auth::now_unix_ms(),
    )
    .map_err(|_| conflict("Human assurance authority could not be verified"))?;
    if !human {
        return Err(conflict(
            "Run source assurance with a current authenticated human operate grant",
        ));
    }
    let Some(prior) = store::get_receipt(conn, claim).map_err(map_repo_err)? else {
        return Ok(None);
    };
    if prior.recorded_by != actor.subject || prior.recorded_by_session != actor.session {
        return Err(conflict(
            "Run command belongs to another authenticated actor",
        ));
    }
    Ok(Some(receipt_view(prior)))
}

impl ProjectWorkflowBoardService {
    pub async fn run_cli_component_assurance(
        &self,
        input: &Input,
        actor: DecisionPrincipal<'_>,
    ) -> Result<ReceiptView> {
        let card_id = crate::workflow_board_fs::validate_safe_card_id(input.card_id.as_str())?;
        if input.command_id.trim().is_empty() || input.command_id.len() > 256 {
            return Err(conflict("Run needs a bounded native command ID"));
        }
        let card_guard =
            crate::workflow_board_locks::acquire_card_lock(self.orchestrator_ref(), card_id).await;
        let id_bytes =
            serde_json::to_vec(input).map_err(|_| conflict("The run request cannot be encoded"))?;
        let claim_id = format!("assurance:{}", sha256_prefixed(&id_bytes));
        let (claim, candidate, before, checkout_guard) = {
            let conn = self
                .orchestrator_ref()
                .sink()
                .db()
                .lock()
                .map_err(|_| db_lock_err())?;
            if let Some(prior) = authenticated_replay(&conn, input, card_id, &claim_id, actor)? {
                return Ok(prior);
            }
            let now = crate::outbox_state::utc_now_iso();
            crate::workflow_board_recovery::reconcile_card_external_edits(&conn, card_id, &now)?;
            let detail = repo::get_card_detail(&conn, card_id).map_err(map_repo_err)?;
            let binding = authority(&conn, &detail.card, input)?;
            let catalog = asset(
                self.component_asset_catalog_path(),
                &input.source.asset_entry_id,
            )?;
            let (candidate, manifest) = source(&conn, &detail.card, &input.source, &catalog)?;
            if candidate.subject(&manifest) != binding.input.subject {
                return Err(conflict(
                    "The exact source or trusted component asset changed",
                ));
            }
            let checkout = checkout(&candidate)?;
            let checkout_guard = crate::workflow_board_locks::try_acquire_checkout_dispatch(
                self.orchestrator_ref(),
                &checkout,
            )
            .map_err(|()| conflict("A native checkout operation is already in progress"))?;
            if checkout_has_active_writer_excluding_key(&conn, &checkout, None)? {
                return Err(conflict(
                    "The assurance checkout has a queued or active native writer",
                ));
            }
            let before = candidate.capture().map_err(conflict)?;
            let request = store::ClaimInput {
                claim_id,
                command_id: input.command_id.clone(),
                card_id: card_id.into(),
                subject: selected_subject(
                    &conn,
                    &detail.card,
                    &binding,
                    &checkout,
                    before.prepared.packet_sha256(),
                    before.source_snapshot_digest.clone(),
                )?,
            };
            let tx = conn
                .unchecked_transaction()
                .map_err(|_| conflict("Native assurance claim transaction unavailable"))?;
            let claim = match store::claim(&tx, &request, actor, &now).map_err(map_repo_err)? {
                store::ClaimAdmission::New(claim) => claim,
                store::ClaimAdmission::Replay(prior) => return Ok(receipt_view(prior)),
            };
            repo::component_assurance_evidence::begin(&tx, &detail.card, &binding, &now)
                .map_err(map_repo_err)?;
            tx.commit()
                .map_err(|_| conflict("Native assurance claim could not commit"))?;
            (claim, candidate, before, checkout_guard)
        };
        self.notify_project_change(input.project_id.as_str());
        let checkpoint = before.checkpoint();
        let (assets, packet) = before.prepared.into_collector_input();
        let board = self.clone();
        let input = input.clone();
        tokio::spawn(async move {
            let (_card_guard, _checkout_guard) = (card_guard, checkout_guard);
            let collected =
                tokio::task::spawn_blocking(move || collect_component(Some(&assets), packet)).await;
            let result = match collected {
                Ok(collected) if collected.lifecycle != ComponentLifecycle::Unobserved => board
                    .finish_component_assurance(
                        &input,
                        &claim,
                        &candidate,
                        &checkpoint,
                        &collected,
                    ),
                _ => Ok(claim.receipt().clone()),
            }?;
            board.notify_project_change(input.project_id.as_str());
            Ok(receipt_view(result))
        })
        .await
        .map_err(|_| {
            conflict("Assurance collector lifecycle is unobserved; the checkout remains fenced")
        })?
    }

    fn finish_component_assurance(
        &self,
        input: &Input,
        claim: &store::Claim,
        candidate: &SourceCandidate,
        checkpoint: &super::factory::SnapshotCheckpoint,
        collected: &ComponentCollection,
    ) -> Result<store::Receipt> {
        let conn = self
            .orchestrator_ref()
            .sink()
            .db()
            .lock()
            .map_err(|_| db_lock_err())?;
        let now = crate::outbox_state::utc_now_iso();
        let finish = || {
            let tx = conn
                .unchecked_transaction()
                .map_err(|_| conflict("Native assurance evidence transaction unavailable"))?;
            let card = repo::get_card_detail(&tx, input.card_id.as_str())
                .map_err(map_repo_err)?
                .card;
            let binding = authority(&tx, &card, input)?;
            let asset = asset(
                self.component_asset_catalog_path(),
                &input.source.asset_entry_id,
            )?;
            crate::workflow_board_component_assurance::verify_component_assets(&asset.assets)
                .map_err(|_| {
                    conflict(
                        "Pinned validator bytes changed or became unavailable during collection",
                    )
                })?;
            let (current, manifest) = source(&tx, &card, &input.source, &asset)?;
            if current.subject(&manifest) != binding.input.subject
                || current.workspace_root() != candidate.workspace_root()
            {
                return Err(conflict(
                    "Source or trusted component identity changed during validation",
                ));
            }
            current.require_unchanged(checkpoint).map_err(conflict)?;
            let recorded = &claim.receipt().input.subject;
            let observed = outcome(collected, &asset.assets, &recorded.packet_digest)?;
            let current = selected_subject(
                &tx,
                &card,
                &binding,
                &checkout(&current)?,
                recorded.packet_digest.clone(),
                recorded.source_snapshot_digest.clone(),
            )?;
            let settled = store::settle_native(&tx, claim, &current, &observed, &now)
                .map_err(map_repo_err)?;
            repo::component_assurance_evidence::project(&tx, &card, &binding, &settled, &now)
                .map_err(map_repo_err)?;
            tx.commit()
                .map_err(|_| conflict("Native assurance evidence could not commit"))?;
            Ok(settled)
        };
        match finish() {
            Ok(settled) => Ok(settled),
            Err(error) => store::settle_ended_unavailable(&conn, claim, &error.message, &now)
                .map_err(map_repo_err),
        }
    }
}

fn outcome(
    collected: &ComponentCollection,
    assets: &TrustedComponentAssets,
    packet: &str,
) -> Result<store::Outcome> {
    let result = match collected.status {
        ComponentStatus::Passed => store::Verdict::Passed,
        ComponentStatus::Failed => store::Verdict::Failed,
        ComponentStatus::Unavailable => {
            return Ok(store::Outcome {
                knowledge_inputs: vec![],
                result: store::Verdict::Unavailable,
                evidence_digest: None,
                note: collected
                    .reason
                    .clone()
                    .unwrap_or_else(|| "The trusted component result was unavailable".into()),
            });
        }
    };
    if collected.lifecycle != ComponentLifecycle::Settled
        || collected.output.is_none()
        || collected.output_digest.is_none()
        || collected.packet_digest.as_deref() != Some(packet)
        || collected.module_sha256.as_deref() != Some(assets.component_sha256.as_str())
        || collected.runtime.as_ref() != Some(&assets.identity)
    {
        return Err(conflict(
            "Trusted component evidence identities did not match the claimed packet",
        ));
    }
    let encoded = serde_json::to_vec(collected)
        .map_err(|_| conflict("Native assurance evidence cannot be encoded"))?;
    Ok(store::Outcome {
        knowledge_inputs: collected.knowledge_inputs.clone(),
        result,
        evidence_digest: Some(sha256_prefixed(&encoded)),
        note: if result == store::Verdict::Passed {
            "The trusted component passed the approved criterion on the captured input."
        } else {
            "The trusted component reported a failed approved criterion on the captured input."
        }
        .into(),
    })
}
