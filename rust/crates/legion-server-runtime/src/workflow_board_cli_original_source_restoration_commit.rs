use super::{Connection, DecisionPrincipal, Error, Input, Path, Receipt, conflict, repo};
use crate::workflow_board_types::map_repo_err;
pub(super) fn apply(
    conn: &Connection,
    root: &Path,
    input: &Input,
    actor: DecisionPrincipal<'_>,
    now: &str,
    verify: impl Fn() -> Result<(), Error>,
) -> Result<Receipt, Error> {
    let card = input.subject.card_id.as_str();
    let current = repo::get_card_detail(conn, card).map_err(map_repo_err)?;
    let directory = crate::workflow_board_fs::ensure_confined_card_dir(root, card)?;
    let update=serde_json::from_value(serde_json::json!({"cardId":card,"expectedRevision":input.subject.expected_revision,"title":input.subject.original_title})).map_err(|_|conflict("Cannot build exact title restoration"))?;
    let prepared = crate::workflow_board_mutations::prepare_spec_update(
        &current, root, &directory, &update, card, now, false,
    )?;
    crate::workflow_board_journal::execute_journaled_writes(
        conn,
        card,
        &directory,
        &prepared.writes,
        now,
        |conn| {
            repo::cli_original_source_restoration::commit(
                conn,
                input,
                &prepared.spec_digest,
                actor,
                now,
                || {
                    verify().map_err(|error| {
                        repo::WorkflowBoardRepoError::PreconditionFailed(error.message)
                    })
                },
            )
            .map_err(map_repo_err)
        },
    )
}
