//! Links between a feature card and the ordinary chat that created it.

use rusqlite::{Connection, OptionalExtension as _, params};

use super::cards::load_card_row;
use super::{WorkflowBoardRepoError, WriteTx, require_non_empty};

/// The card a chat is currently working on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatCard {
    pub card_id: String,
    /// Shipped, completed or archived, so the chat may start another feature.
    pub finished: bool,
}

fn sql(operation: &'static str) -> impl FnOnce(rusqlite::Error) -> WorkflowBoardRepoError {
    move |source| WorkflowBoardRepoError::Sqlite { operation, source }
}

/// Returns the card linked to `thread_id`, if any.
pub fn chat_card_for_thread(
    conn: &Connection,
    thread_id: &str,
) -> Result<Option<ChatCard>, WorkflowBoardRepoError> {
    conn.query_row(
        "SELECT card.card_id,
                card.status IN ('completed', 'shipped') OR card.archived_at IS NOT NULL
         FROM workflow_board_chat_links link
         JOIN workflow_board_cards card ON card.card_id = link.card_id
         WHERE link.thread_id = ?1 AND link.unlinked_at IS NULL",
        [thread_id],
        |row| {
            Ok(ChatCard {
                card_id: row.get(0)?,
                finished: row.get(1)?,
            })
        },
    )
    .optional()
    .map_err(sql("chat_card_for_thread"))
}

/// Returns the chat linked to `card_id`, if any.
pub fn chat_thread_for_card(
    conn: &Connection,
    card_id: &str,
) -> Result<Option<String>, WorkflowBoardRepoError> {
    conn.query_row(
        "SELECT thread_id FROM workflow_board_chat_links
         WHERE card_id = ?1 AND unlinked_at IS NULL",
        [card_id],
        |row| row.get(0),
    )
    .optional()
    .map_err(sql("chat_thread_for_card"))
}

/// Returns whether `message_id` already created a card, including one unlinked since.
pub fn chat_message_created_card(
    conn: &Connection,
    message_id: &str,
) -> Result<bool, WorkflowBoardRepoError> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM workflow_board_chat_links WHERE message_id = ?1)",
        [message_id],
        |row| row.get(0),
    )
    .map_err(sql("chat_message_created_card"))
}

/// Links `card_id` to the chat message that asked for it, replacing a finished card's link.
/// An unfinished card keeps its link and makes this fail.
pub fn link_chat_card(
    conn: &Connection,
    card_id: &str,
    thread_id: &str,
    message_id: &str,
    now_iso: &str,
) -> Result<(), WorkflowBoardRepoError> {
    let card_id = require_non_empty(card_id, "card_id")?;
    let thread_id = require_non_empty(thread_id, "thread_id")?;
    let message_id = require_non_empty(message_id, "message_id")?;
    let tx = WriteTx::begin(conn)?;
    if let Some(previous) = chat_card_for_thread(conn, thread_id)?
        && previous.finished
    {
        conn.execute(
            "UPDATE workflow_board_chat_links SET unlinked_at = ?2 WHERE card_id = ?1",
            params![previous.card_id, now_iso],
        )
        .map_err(sql("replace_finished_chat_card"))?;
    }
    conn.execute(
        "INSERT INTO workflow_board_chat_links (card_id, thread_id, message_id, created_at)
         VALUES (?1, ?2, ?3, ?4)",
        params![card_id, thread_id, message_id, now_iso],
    )
    .map_err(sql("link_chat_card"))?;
    tx.commit()
}

/// Frees the chat. The card and its drafts stay, and its stages can start from the board.
pub fn unlink_chat_card(
    conn: &Connection,
    card_id: &str,
    expected_revision: i64,
    now_iso: &str,
) -> Result<bool, WorkflowBoardRepoError> {
    let card_id = require_non_empty(card_id, "card_id")?;
    let tx = WriteTx::begin(conn)?;
    let card = load_card_row(conn, card_id)?;
    if card.revision != expected_revision {
        return Err(WorkflowBoardRepoError::RevisionConflict {
            card_id: card_id.to_owned(),
            expected_revision,
            actual_revision: card.revision,
        });
    }
    let Some(thread_id) = chat_thread_for_card(conn, card_id)? else {
        return Ok(false);
    };
    conn.execute(
        "UPDATE workflow_board_chat_links SET unlinked_at = ?2 WHERE card_id = ?1",
        params![card_id, now_iso],
    )
    .map_err(sql("unlink_chat_card"))?;
    conn.execute(
        "UPDATE workflow_board_stage_runs
         SET status = 'cancelled', ended_at = COALESCE(ended_at, ?3), updated_at = ?3
         WHERE card_id = ?1 AND thread_id = ?2 AND workflow_run_id IS NULL
           AND stage IN ('spec', 'plan')
           AND status IN ('pending', 'launching', 'running', 'paused')",
        params![card_id, thread_id, now_iso],
    )
    .map_err(sql("cancel_chat_stage_runs"))?;
    conn.execute(
        "UPDATE workflow_board_cards SET updated_at = ?2 WHERE card_id = ?1",
        params![card_id, now_iso],
    )
    .map_err(sql("touch_unlinked_card"))?;
    tx.commit()?;
    Ok(true)
}
