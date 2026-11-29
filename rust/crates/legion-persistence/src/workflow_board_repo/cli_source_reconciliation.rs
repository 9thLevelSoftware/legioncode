use super::{WorkflowBoardRepoError as Error, WriteTx, decision_delegation::DecisionPrincipal};
use legion_contracts::{
    permissions::EnvironmentScope,
    workflow_board::{
        WorkflowBoardCliTitleReconciliation as Subject,
        WorkflowBoardCliTitleReconciliationReceipt as Receipt,
    },
};
use rusqlite::{Connection, OptionalExtension as _, params};
type Result<T> = std::result::Result<T, Error>;
fn denied(message: &str) -> Error {
    Error::PreconditionFailed(message.into())
}
fn sql(source: rusqlite::Error) -> Error {
    Error::Sqlite {
        operation: "cli_title_reconciliation",
        source,
    }
}
pub fn subject_digest(subject: &Subject) -> Result<String> {
    let mut unsigned = subject.clone();
    unsigned.subject_digest.clear();
    let bytes =
        serde_json::to_vec(&unsigned).map_err(|_| denied("Cannot encode title proposal"))?;
    Ok(super::invalidation_digests::compute_prefixed_sha256(&bytes))
}
pub fn original_title(conn: &Connection, card: &str) -> Result<String> {
    let draft = super::cli_adoption_spec_mapping::adoption(conn, card)?
        .ok_or_else(|| denied("Title reconciliation requires an exact adopted policy-2 source"))?;
    let manifest = super::cli_adoption_spec_mapping::manifest(&draft)?;
    let mut rows = manifest
        .obligations
        .iter()
        .filter(|row| row.key == "selectedSpec/title");
    let row = rows
        .next()
        .ok_or_else(|| denied("Original source title is unavailable"))?;
    if rows.next().is_some() {
        return Err(denied("Original source title is ambiguous"));
    }
    row.payload
        .as_ref()
        .and_then(serde_json::Value::as_str)
        .filter(|title| !title.trim().is_empty() && title.len() <= 512 && title.trim() == *title)
        .map(str::to_owned)
        .ok_or_else(|| denied("Original source title is not exactly representable"))
}
pub fn require_authority(conn: &Connection, actor: DecisionPrincipal<'_>, now: &str) -> Result<()> {
    super::decision_delegation::require_human(conn, actor, now)?;
    if !crate::auth_records::active_human_session_grants(
        conn,
        actor.subject,
        actor.session,
        EnvironmentScope::OrchestrationOperate,
        crate::ownership::parse_iso8601_utc_millis(now)
            .ok_or_else(|| denied("Invalid reconciliation timestamp"))?,
    )
    .map_err(|_| denied("Title reconciliation grant cannot be verified"))?
    {
        return Err(denied(
            "Title reconciliation requires a current human operate grant",
        ));
    }
    Ok(())
}
pub fn replay(
    conn: &Connection,
    command: &str,
    subject: &Subject,
    actor: DecisionPrincipal<'_>,
) -> Result<Option<Receipt>> {
    let stored: Option<(String, String)> = conn.query_row("SELECT receipt_json,accepted_by_session FROM workflow_board_cli_title_reconciliations WHERE command_id=?1", [command], |r| Ok((r.get(0)?, r.get(1)?))).optional().map_err(sql)?;
    let Some((raw, session)) = stored else {
        return Ok(None);
    };
    let receipt: Receipt = serde_json::from_str(&raw)
        .map_err(|_| denied("Title reconciliation history is malformed"))?;
    let card = super::get_card_detail(conn, subject.card_id.as_str())?.card;
    if receipt.command_id != command
        || receipt.subject != *subject
        || receipt.accepted_by != actor.subject
        || session != actor.session
        || card.revision
            != i64::try_from(receipt.revision).map_err(|_| denied("Invalid receipt revision"))?
        || card.spec_digest.as_deref() != Some(receipt.spec_digest.as_str())
        || card.title != subject.proposed_title
    {
        return Err(denied(
            "Title reconciliation command conflicts with its current accepted subject",
        ));
    }
    Ok(Some(receipt))
}
pub fn accept<F>(
    conn: &Connection,
    command: &str,
    subject: &Subject,
    actor: DecisionPrincipal<'_>,
    now: &str,
    commit: F,
) -> Result<Receipt>
where
    F: FnOnce(&Connection) -> Result<super::CardDetail>,
{
    if command.trim() != command || command.is_empty() || command.len() > 128 {
        return Err(denied("Invalid reconciliation command ID"));
    }
    let tx = WriteTx::begin(conn)?;
    require_authority(conn, actor, now)?;
    if let Some(receipt) = replay(conn, command, subject, actor)? {
        tx.commit()?;
        return Ok(receipt);
    }
    let old = super::get_card_detail(conn, subject.card_id.as_str())?.card;
    let project = crate::project_store::find_project_by_id_or_workspace(conn, &old.project_id)
        .map_err(|_| denied("Reconciliation project cannot be verified"))?
        .filter(|project| project.id == old.project_id && project.is_active());
    if project.is_none() {
        return Err(denied("Reconciliation project is no longer active"));
    }
    let import = super::get_cli_import_by_card(conn, subject.card_id.as_str())?
        .ok_or_else(|| denied("CLI import missing"))?;
    if old.archived_at.is_some()
        || old.status == "completed"
        || subject.schema_version != 1
        || subject_digest(subject)? != subject.subject_digest
        || subject.imported_source_digest != import.source_digest
        || subject.source_spec_id != import.source_cli_spec_id
        || subject.project_id.as_str() != old.project_id
        || subject.expected_revision != u64::try_from(old.revision).unwrap_or(0)
        || old.spec_digest.as_deref() != Some(subject.expected_spec_digest.as_str())
        || old.title != subject.current_native_title
        || old.title != original_title(conn, &old.card_id)?
        || subject.original_title != old.title
        || subject.proposed_title == old.title
        || subject.proposed_title.trim() != subject.proposed_title
        || subject.proposed_title.is_empty()
        || subject.proposed_title.len() > 512
        || subject.current_source_digest == subject.imported_source_digest
    {
        return Err(denied(
            "Title reconciliation no longer matches exact native and original source state",
        ));
    }
    let updated = commit(conn)?.card;
    if updated.revision != old.revision + 1
        || updated.title != subject.proposed_title
        || updated.brief != old.brief
        || updated.spec_json != old.spec_json
        || updated.intake_goal != old.intake_goal
        || updated.input_paths_json != old.input_paths_json
    {
        return Err(denied(
            "Title reconciliation must change only the native title",
        ));
    }
    let receipt = Receipt {
        command_id: command.into(),
        subject: subject.clone(),
        revision: u64::try_from(updated.revision)
            .map_err(|_| denied("Invalid resulting revision"))?,
        spec_digest: updated
            .spec_digest
            .ok_or_else(|| denied("Updated Spec digest missing"))?,
        accepted_by: actor.subject.into(),
        accepted_at: now.into(),
    };
    let raw = serde_json::to_string(&receipt).map_err(|_| denied("Cannot encode title receipt"))?;
    conn.execute("INSERT INTO workflow_board_cli_title_reconciliations(command_id,card_id,accepted_revision,accepted_by_session,receipt_json) VALUES(?1,?2,?3,?4,?5)", params![command, old.card_id, updated.revision, actor.session, raw]).map_err(sql)?;
    tx.commit()?;
    Ok(receipt)
}

pub fn history(
    conn: &Connection,
    card: &str,
) -> Result<legion_contracts::workflow_board::WorkflowBoardCliTitleReconciliationHistory> {
    let mut query = conn.prepare_cached("SELECT command_id,accepted_revision,receipt_json FROM workflow_board_cli_title_reconciliations WHERE card_id=?1 ORDER BY accepted_revision DESC,command_id LIMIT 21").map_err(sql)?;
    let rows = query
        .query_map([card], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, u64>(1)?,
                row.get::<_, String>(2)?,
            ))
        })
        .map_err(sql)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(sql)?;
    let mut receipts = Vec::new();
    let truncated = rows.len() > 20;
    for (command, revision, raw) in rows.into_iter().take(20) {
        let receipt: Receipt = serde_json::from_str(&raw)
            .map_err(|_| denied("Reconciliation history is malformed"))?;
        if receipt.command_id != command
            || receipt.revision != revision
            || receipt.subject.card_id.as_str() != card
            || receipt.subject.subject_digest != subject_digest(&receipt.subject)?
        {
            return Err(denied(
                "Reconciliation history does not match its immutable row",
            ));
        }
        receipts.push(receipt);
    }
    Ok(
        legion_contracts::workflow_board::WorkflowBoardCliTitleReconciliationHistory {
            receipts,
            truncated,
        },
    )
}
