use super::{
    CardRow, Connection, DecisionPrincipal, Preview, ProjectWorkflowBoardService, Result,
    Selection, asset, card_state, check_revision, component_assurance_provenance, conflict,
    db_lock_err, factory, map_repo_err, repo, run, store,
};
use legion_contracts::workflow_board::{
    WorkflowBoardBindComponentAssuranceSetInput as BindInput,
    WorkflowBoardComponentAssuranceSetPreview as SetPreview,
    WorkflowBoardComponentAssuranceSetState as State,
    WorkflowBoardGetComponentAssuranceSetInput as GetInput,
    WorkflowBoardPreviewComponentAssuranceSetInput as PreviewInput,
};
use std::path::Path;

fn preview(
    conn: &Connection,
    path: Option<&Path>,
    card: &CardRow,
    requested: &[Selection],
    already_current: bool,
) -> Result<SetPreview> {
    let (draft, capture, spec_manifest) =
        component_assurance_provenance(conn, &card.card_id).map_err(map_repo_err)?;
    let original = factory::draft_selections(&draft).map_err(conflict)?;
    if !(2..=16).contains(&requested.len())
        || original.len() != requested.len()
        || original.iter().zip(requested).any(|(a, b)| {
            a.plan_key != b.plan_key
                || a.method_key != b.method_key
                || a.criterion_id != b.criterion_id
                || a.method_id != b.method_id
                || a.validator_id != b.validator_id
        })
    {
        return Err(conflict(
            "Select every original validator in its exact source order with distinct criterion coverage",
        ));
    }
    let previous = store::current_bindings(conn, &card.card_id).map_err(map_repo_err)?;
    let set = store::current_set(conn, &card.card_id).map_err(map_repo_err)?;
    let singleton = store::current_binding(conn, &card.card_id).map_err(map_repo_err)?;
    let root = crate::workflow_board_fs::resolve_card_workspace_root(conn, card)?;
    if !already_current {
        crate::workflow_board_cli_source_guard::require_current(conn, &card.card_id, &root)?;
    }
    let selected = requested
        .iter()
        .map(|selection| {
            Ok((
                factory::CandidateSelection {
                    plan_key: selection.plan_key.clone(),
                    method_key: selection.method_key.clone(),
                    criterion_id: selection.criterion_id.clone(),
                    method_id: selection.method_id.clone(),
                    validator_id: selection.validator_id.clone(),
                    asset_entry_id: selection.asset_entry_id.clone(),
                },
                asset(path, &selection.asset_entry_id)?,
            ))
        })
        .collect::<Result<Vec<_>>>()?;
    let manifest = draft
        .assurance_source
        .as_ref()
        .ok_or_else(|| conflict("Original Assurance source unavailable"))?;
    let candidates =
        factory::candidates(&root, &draft, manifest, &capture, &selected).map_err(conflict)?;
    let mut members = Vec::new();
    for candidate in candidates {
        let subject = candidate.subject(&spec_manifest);
        let prior = previous
            .iter()
            .find(|binding| binding.input.subject.criterion_id == subject.criterion_id);
        members.push(Preview {
            card_revision: u64::try_from(card.revision)
                .map_err(|_| conflict("Invalid card revision"))?,
            subject,
            binding_digest: prior.map(|binding| binding.binding_digest.clone()),
            historical_approval_count: candidate.historical_approval_count(),
            acceptance_method_catalog: None,
            latest_receipt: prior
                .map(|binding| {
                    store::latest_receipt(conn, &card.card_id, &binding.binding_digest)
                        .map_err(map_repo_err)
                })
                .transpose()?
                .flatten()
                .map(run::receipt_view),
        });
    }
    let catalog = if previous.len() == members.len()
        && previous
            .iter()
            .zip(&members)
            .all(|(binding, preview)| binding.input.subject == preview.subject)
    {
        repo::cli_adoption_assurance_method::catalog_for_bindings(&draft, &previous)
            .map_err(map_repo_err)?
    } else {
        Vec::new()
    };
    Ok(SetPreview {
        card_revision: u64::try_from(card.revision)
            .map_err(|_| conflict("Invalid card revision"))?,
        set_digest: set.map(|set| set.set_digest),
        binding_digest: singleton.map(|binding| binding.binding_digest),
        members,
        acceptance_method_catalog: catalog,
    })
}
fn state(conn: &Connection, card: &str) -> Result<State> {
    let bindings = store::current_bindings(conn, card).map_err(map_repo_err)?;
    let set = store::current_set(conn, card).map_err(map_repo_err)?;
    if bindings.is_empty() {
        return Ok(State {
            set_digest: None,
            members: Vec::new(),
            acceptance_method_catalog: Vec::new(),
        });
    }
    let (draft, _, _) = component_assurance_provenance(conn, card).map_err(map_repo_err)?;
    let members = bindings
        .iter()
        .map(|binding| card_state(conn, card, &draft, binding))
        .collect::<Result<Vec<_>>>()?;
    let catalog = repo::cli_adoption_assurance_method::catalog_for_bindings(&draft, &bindings)
        .map_err(map_repo_err)?;
    Ok(State {
        set_digest: set.map(|set| set.set_digest),
        members,
        acceptance_method_catalog: catalog,
    })
}
impl ProjectWorkflowBoardService {
    pub fn preview_cli_component_assurance_set(&self, input: &PreviewInput) -> Result<SetPreview> {
        let conn = self
            .orchestrator_ref()
            .sink()
            .db()
            .lock()
            .map_err(|_| db_lock_err())?;
        super::super::workflow_board_cli_spec_mapping::require_mapping_project(
            &conn,
            input.card_id.as_str(),
            Some(&input.project_id),
        )?;
        let card = repo::get_card_detail(&conn, input.card_id.as_str())
            .map_err(map_repo_err)?
            .card;
        preview(
            &conn,
            self.component_asset_catalog_path(),
            &card,
            &input.source,
            false,
        )
    }
    pub fn get_cli_component_assurance_set(&self, input: &GetInput) -> Result<State> {
        let conn = self
            .orchestrator_ref()
            .sink()
            .db()
            .lock()
            .map_err(|_| db_lock_err())?;
        crate::workflow_board_cli_spec_mapping::require_mapping_project(
            &conn,
            input.card_id.as_str(),
            Some(&input.project_id),
        )?;
        state(&conn, input.card_id.as_str())
    }
    pub async fn bind_cli_component_assurance_set(
        &self,
        input: &BindInput,
        actor: DecisionPrincipal<'_>,
    ) -> Result<State> {
        let card_id = crate::workflow_board_fs::validate_safe_card_id(input.card_id.as_str())?;
        let _lock =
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
        crate::workflow_board_recovery::reconcile_card_external_edits(&conn, card_id, &now)?;
        let card = repo::get_card_detail(&conn, card_id)
            .map_err(map_repo_err)?
            .card;
        check_revision(card_id, card.revision, input.expected_revision)?;
        if card.stage != "spec"
            || !matches!(card.status.as_str(), "active" | "blocked")
            || card.archived_at.is_some()
        {
            return Err(conflict(
                "Bind a complete Assurance set on active Spec before approving",
            ));
        }
        let root = crate::workflow_board_fs::resolve_card_workspace_root(&conn, &card)?;
        let result = crate::workflow_board_cli_source_guard::with_current(
            &conn,
            card_id,
            &root,
            |tx| {
                let current = preview(
                    tx,
                    self.component_asset_catalog_path(),
                    &card,
                    &input.source,
                    true,
                )?;
                let subjects: Vec<_> = current
                    .members
                    .into_iter()
                    .map(|preview| preview.subject)
                    .collect();
                if subjects != input.subjects {
                    return Err(conflict(
                        "Exact Assurance set source or trusted assets changed since preview",
                    ));
                }
                store::bind_set(tx,&legion_contracts::workflow_board::WorkflowBoardComponentAssuranceBindSetInput {command_id:input.command_id.clone(),card_id:card_id.into(),expected_revision:input.expected_revision,expected_set_digest:input.expected_set_digest.clone(),expected_binding_digest:input.expected_binding_digest.clone(),subjects},actor,&now).map_err(map_repo_err)?;
                super::require_current_asset(tx, self.component_asset_catalog_path(), card_id)?;
                state(tx, card_id)
            },
        )?;
        self.notify_project_change(&card.project_id);
        Ok(result)
    }
}
