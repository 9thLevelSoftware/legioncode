use crate::{
    ProjectWorkflowBoardService,
    workflow_board_component_assurance::factory::{self, CandidateSelection, SourceCandidate},
    workflow_board_component_catalog::{self, CatalogEntry},
    workflow_board_types::{check_revision, db_lock_err, map_repo_err},
};
use legion_contracts::workflow_board::{
    WorkflowBoardBindComponentAssuranceInput as BindInput, WorkflowBoardCliAdoptionDraft as Draft,
    WorkflowBoardComponentAssuranceCardState as CardState,
    WorkflowBoardComponentAssurancePreview as Preview,
    WorkflowBoardComponentAssuranceSelection as Selection,
    WorkflowBoardPreviewComponentAssuranceInput as PreviewInput,
    WorkflowBoardRequestError as Error, WorkflowBoardRequestErrorCode as Code,
};
use legion_persistence::workflow_board_repo::{
    self as repo, cli_adoption_spec_mapping::component_assurance_provenance,
    cli_component_assurance as store, decision_delegation::DecisionPrincipal, types::CardRow,
};
use rusqlite::Connection;
use std::path::Path;

#[path = "workflow_board_cli_component_assurance_run.rs"]
mod run;
#[path = "workflow_board_cli_component_assurance_set.rs"]
mod set;

type Result<T> = std::result::Result<T, Error>;

fn conflict(message: impl Into<String>) -> Error {
    Error::new(Code::ContractConflict, message)
}

fn asset(operator_path: Option<&Path>, id: &str) -> Result<CatalogEntry> {
    workflow_board_component_catalog::load(operator_path)
        .map_err(|_| conflict("The environment component asset catalog could not be loaded"))?
        .and_then(|catalog| catalog.get(id).cloned())
        .ok_or_else(|| {
            conflict("The requested trusted component asset is unavailable in this environment")
        })
}

fn source(
    conn: &Connection,
    card: &CardRow,
    requested: &Selection,
    asset: &CatalogEntry,
) -> Result<(SourceCandidate, String)> {
    let root = crate::workflow_board_fs::resolve_card_workspace_root(conn, card)?;
    crate::workflow_board_cli_source_guard::require_current(conn, &card.card_id, &root)?;
    let (draft, capture, spec_manifest) =
        component_assurance_provenance(conn, &card.card_id).map_err(map_repo_err)?;
    let manifest = draft
        .assurance_source
        .as_ref()
        .ok_or_else(|| conflict("The adopted Spec has no captured source assurance"))?;
    let selected = CandidateSelection {
        plan_key: requested.plan_key.clone(),
        method_key: requested.method_key.clone(),
        criterion_id: requested.criterion_id.clone(),
        method_id: requested.method_id.clone(),
        validator_id: requested.validator_id.clone(),
        asset_entry_id: requested.asset_entry_id.clone(),
    };
    let candidate =
        factory::candidate(&root, &draft, manifest, &capture, selected, asset).map_err(conflict)?;
    Ok((candidate, spec_manifest))
}

fn preview(
    conn: &Connection,
    operator_path: Option<&Path>,
    card: &CardRow,
    requested: &Selection,
) -> Result<Preview> {
    let (draft, _, _) =
        component_assurance_provenance(conn, &card.card_id).map_err(map_repo_err)?;
    factory::draft_selection(&draft).map_err(|_| {
        conflict("This source requires an explicit complete Assurance set preview and binding")
    })?;
    let asset = asset(operator_path, &requested.asset_entry_id)?;
    let (candidate, manifest) = source(conn, card, requested, &asset)?;
    let previous = store::current_binding(conn, &card.card_id).map_err(map_repo_err)?;
    let subject = candidate.subject(&manifest);
    let acceptance_method_catalog = previous
        .as_ref()
        .filter(|binding| binding.input.subject == subject)
        .map(|binding| proposed_catalog(conn, &card.card_id, binding))
        .transpose()?;
    Ok(Preview {
        card_revision: u64::try_from(card.revision)
            .map_err(|_| conflict("Invalid native card revision"))?,
        subject,
        binding_digest: previous.as_ref().map(|value| value.binding_digest.clone()),
        historical_approval_count: candidate.historical_approval_count(),
        acceptance_method_catalog,
        latest_receipt: previous
            .as_ref()
            .map(|binding| {
                store::latest_receipt(conn, &card.card_id, &binding.binding_digest)
                    .map_err(map_repo_err)
            })
            .transpose()?
            .flatten()
            .map(run::receipt_view),
    })
}

fn proposed_catalog(
    conn: &Connection,
    card: &str,
    binding: &store::Binding,
) -> Result<Vec<legion_contracts::workflow_board::AcceptanceMethodCatalogEntry>> {
    let (draft, _, _) = component_assurance_provenance(conn, card).map_err(map_repo_err)?;
    repo::cli_adoption_assurance_method::catalog_for_binding(&draft, binding).map_err(map_repo_err)
}

pub(crate) fn require_current_asset(
    conn: &Connection,
    operator_path: Option<&Path>,
    card: &str,
) -> Result<()> {
    let mut verified = std::collections::BTreeSet::new();
    let mut bytes = 0u64;
    for binding in store::current_bindings(conn, card).map_err(map_repo_err)? {
        let subject = binding.input.subject;
        let configured = asset(operator_path, &subject.asset_entry_id)?;
        if configured.digest != subject.asset_entry_digest {
            return Err(conflict(
                "Trusted component asset changed since the source binding",
            ));
        }
        let key = serde_json::to_string(&(
            &configured.assets.host_path,
            &configured.assets.component_path,
            &configured.assets.component_sha256,
            &configured.assets.identity,
        ))
        .map_err(|_| conflict("Trusted asset identity cannot encode"))?;
        if !verified.insert(key) {
            continue;
        }
        let component_bytes = std::fs::metadata(&configured.assets.component_path)
            .map_err(|_| conflict("Pinned component bytes unavailable"))?
            .len();
        bytes = bytes
            .saturating_add(configured.assets.identity.host_bytes)
            .saturating_add(component_bytes);
        if bytes > 128 * 1024 * 1024 {
            return Err(conflict(
                "Complete Assurance set exceeds bounded native asset verification I/O",
            ));
        }
        crate::workflow_board_component_assurance::verify_component_assets(&configured.assets)
            .map_err(|_| conflict("Pinned validator bytes are unavailable in this environment"))?;
    }
    Ok(())
}

pub(crate) fn card_state(
    conn: &Connection,
    card: &str,
    draft: &Draft,
    binding: &store::Binding,
) -> Result<CardState> {
    Ok(CardState {
        source: bound_selection(draft, binding)?,
        binding_digest: binding.binding_digest.clone(),
        latest_receipt: store::latest_receipt(conn, card, &binding.binding_digest)
            .map_err(map_repo_err)?
            .map(run::receipt_view),
    })
}

fn bound_selection(draft: &Draft, binding: &store::Binding) -> Result<Selection> {
    let origin = &binding.input.subject;
    let plan = draft
        .assurance_source
        .as_ref()
        .and_then(|manifest| {
            manifest.records.iter().find(|row| {
                row.kind
                    == legion_contracts::workflow_board::WorkflowBoardCliAssuranceSourceKind::Plan
                    && row.source_path == origin.source_plan_path
            })
        })
        .ok_or_else(|| conflict("The original assurance Plan is unavailable"))?;
    Ok(Selection {
        plan_key: plan.key.clone(),
        method_key: origin.source_method_key.clone(),
        criterion_id: origin.criterion_id.clone(),
        method_id: origin.method_id.clone(),
        validator_id: origin.validator_id.clone(),
        asset_entry_id: origin.asset_entry_id.clone(),
    })
}

pub(crate) fn require_delivery_current(
    conn: &Connection,
    operator_path: Option<&Path>,
    card: &CardRow,
) -> Result<()> {
    for (binding, receipt) in repo::component_assurance_evidence::require_current_pass(conn, card)
        .map_err(map_repo_err)?
    {
        let origin = &binding.input.subject;
        let (draft, _, _) =
            component_assurance_provenance(conn, &card.card_id).map_err(map_repo_err)?;
        let requested = bound_selection(&draft, &binding)?;
        let trusted = asset(operator_path, &origin.asset_entry_id)?;
        crate::workflow_board_component_assurance::verify_component_assets(&trusted.assets)
            .map_err(|_| conflict("Pinned validator bytes changed or are unavailable"))?;
        let (candidate, manifest) = source(conn, card, &requested, &trusted)?;
        let checkout = candidate
            .workspace_root()
            .to_str()
            .and_then(crate::workflow_board_execute_admission::checkout_identity)
            .ok_or_else(|| conflict("The assurance checkout identity is unavailable"))?;
        let current = candidate.capture().map_err(conflict)?;
        let approved = receipt.input.subject;
        if candidate.subject(&manifest) != *origin
            || current.source_snapshot_digest != approved.source_snapshot_digest
            || current.prepared.packet_sha256() != approved.packet_digest
            || legion_workflows::sha256_prefixed(checkout.as_bytes()) != approved.checkout_digest
        {
            return Err(conflict(
                "Assurance inputs or validator identity changed; run a new trusted validation before accepting",
            ));
        }
    }
    Ok(())
}

impl ProjectWorkflowBoardService {
    pub fn preview_cli_component_assurance(&self, input: &PreviewInput) -> Result<Preview> {
        let card = crate::workflow_board_fs::validate_safe_card_id(input.card_id.as_str())?;
        let conn = self
            .orchestrator_ref()
            .sink()
            .db()
            .lock()
            .map_err(|_| db_lock_err())?;
        crate::workflow_board_cli_spec_mapping::require_mapping_project(
            &conn,
            card,
            Some(&input.project_id),
        )?;
        preview(
            &conn,
            self.component_asset_catalog_path(),
            &repo::get_card_detail(&conn, card)
                .map_err(map_repo_err)?
                .card,
            &input.source,
        )
    }

    pub async fn bind_cli_component_assurance(
        &self,
        input: &BindInput,
        actor: DecisionPrincipal<'_>,
    ) -> Result<Preview> {
        let card_id = crate::workflow_board_fs::validate_safe_card_id(input.card_id.as_str())?;
        let _card =
            crate::workflow_board_locks::acquire_card_lock(self.orchestrator_ref(), card_id).await;
        let conn = self
            .orchestrator_ref()
            .sink()
            .db()
            .lock()
            .map_err(|_| db_lock_err())?;
        crate::workflow_board_cli_spec_mapping::require_mapping_project(
            &conn,
            card_id,
            Some(&input.project_id),
        )?;
        let now = crate::outbox_state::utc_now_iso();
        crate::workflow_board_approvals::require_approval_session(
            &conn,
            actor.subject,
            Some(actor.session),
        )?;
        crate::workflow_board_recovery::reconcile_card_external_edits(&conn, card_id, &now)?;
        let detail = repo::get_card_detail(&conn, card_id).map_err(map_repo_err)?;
        let card = &detail.card;
        check_revision(card_id, card.revision, input.expected_revision)?;
        if card.stage != "spec"
            || !matches!(card.status.as_str(), "active" | "blocked")
            || card.archived_at.is_some()
        {
            return Err(conflict(
                "Bind source assurance on the active Spec before approving it",
            ));
        }
        let root = crate::workflow_board_fs::resolve_card_workspace_root(&conn, card)?;
        let result =
            crate::workflow_board_cli_source_guard::with_current(&conn, card_id, &root, |tx| {
                let mut current =
                    preview(tx, self.component_asset_catalog_path(), card, &input.source)?;
                if current.subject != input.subject {
                    return Err(conflict(
                        "The exact source or trusted asset changed since preview",
                    ));
                }
                let binding = store::bind(
                    tx,
                    &store::BindInput {
                        command_id: input.command_id.clone(),
                        card_id: card_id.into(),
                        expected_revision: input.expected_revision,
                        expected_binding_digest: input.expected_binding_digest.clone(),
                        subject: current.subject.clone(),
                    },
                    actor,
                    &now,
                )
                .map_err(map_repo_err)?;
                require_current_asset(tx, self.component_asset_catalog_path(), card_id)?;
                current.acceptance_method_catalog = Some(proposed_catalog(tx, card_id, &binding)?);
                current.latest_receipt =
                    store::latest_receipt(tx, card_id, &binding.binding_digest)
                        .map_err(map_repo_err)?
                        .map(run::receipt_view);
                current.binding_digest = Some(binding.binding_digest);
                Ok(current)
            })?;
        self.notify_project_change(&card.project_id);
        Ok(result)
    }
}
