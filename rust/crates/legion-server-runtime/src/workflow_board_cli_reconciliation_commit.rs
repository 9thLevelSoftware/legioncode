use super::{Accept, Error, Receipt, conflict};
use crate::workflow_board_types::map_repo_err;
use legion_persistence::workflow_board_repo::{
    self as repo, decision_delegation::DecisionPrincipal,
};
use rusqlite::Connection;
use std::path::Path;
pub(super) fn accept(
    conn: &Connection,
    root: &Path,
    input: &Accept,
    actor: DecisionPrincipal<'_>,
    now: &str,
    verify: impl Fn() -> Result<(), Error>,
) -> Result<Receipt, Error> {
    let card = input.subject.card_id.as_str();
    let current = repo::get_card_detail(conn, card).map_err(map_repo_err)?;
    let directory = crate::workflow_board_fs::ensure_confined_card_dir(root, card)?;
    let update = serde_json::from_value(serde_json::json!({"cardId":card,"expectedRevision":input.subject.expected_revision,"title":input.subject.proposed_title}))
        .map_err(|_| conflict("Cannot build title-only Spec update"))?;
    let prepared = crate::workflow_board_mutations::prepare_spec_update(
        &current, root, &directory, &update, card, now, false,
    )?;
    let revision = format!("rev-{}", uuid::Uuid::new_v4().simple());
    crate::workflow_board_journal::execute_journaled_writes(
        conn,
        card,
        &directory,
        &prepared.writes,
        now,
        |conn| {
            repo::cli_source_reconciliation::accept(
                conn,
                &input.command_id,
                &input.subject,
                actor,
                now,
                |tx| {
                    verify().map_err(|error| {
                        repo::WorkflowBoardRepoError::PreconditionFailed(error.message)
                    })?;
                    let updated = repo::update_spec(
                        tx,
                        &repo::UpdateSpecInput {
                            card_id: card,
                            revision_id: &revision,
                            expected_revision: i64::try_from(input.subject.expected_revision)
                                .map_err(|_| {
                                    repo::WorkflowBoardRepoError::InvalidInput(
                                        "Invalid revision".into(),
                                    )
                                })?,
                            title: Some(&prepared.next_title),
                            brief: None,
                            intake_goal: None,
                            input_paths_json: None,
                            spec_json: None,
                            spec_digest: Some(&prepared.spec_digest),
                            wireframes_digest: None,
                            clear_wireframes_digest: false,
                        },
                        now,
                    )?;
                    verify().map_err(|error| {
                        repo::WorkflowBoardRepoError::PreconditionFailed(error.message)
                    })?;
                    Ok(updated)
                },
            )
            .map_err(map_repo_err)
        },
    )
}
