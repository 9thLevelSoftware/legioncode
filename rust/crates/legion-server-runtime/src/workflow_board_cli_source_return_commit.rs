use super::{Connection, DecisionPrincipal, Error, Input, Path, Receipt, repo};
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
    let current = repo::get_card_detail(conn, card)
        .map_err(map_repo_err)?
        .card;
    let mut next = current.clone();
    next.revision += 1;
    next.stage = "spec".into();
    next.current_task_id = None;
    next.next_action = Some("revise_spec".into());
    now.clone_into(&mut next.updated_at);
    let fields = crate::workflow_board_render::parse_stored_spec_fields(&current.spec_json);
    let bytes = crate::workflow_board_render::render_card_json(&next, &fields)?.into_bytes();
    let writes = [crate::workflow_board_journal::JournaledWriteSpec {
        key: "card.json".into(),
        expected_digest: legion_workflows::sha256_prefixed(&bytes),
        bytes,
        revision: Some(next.revision),
    }];
    let directory = crate::workflow_board_fs::ensure_confined_card_dir(root, card)?;
    crate::workflow_board_journal::execute_journaled_writes(
        conn,
        card,
        &directory,
        &writes,
        now,
        |conn| {
            repo::cli_source_return::commit(conn, input, actor, now, || {
                verify().map_err(|error| {
                    repo::WorkflowBoardRepoError::PreconditionFailed(error.message)
                })
            })
            .map_err(map_repo_err)
        },
    )
}
