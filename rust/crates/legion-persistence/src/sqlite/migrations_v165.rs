//! Links a feature card to the ordinary chat that created it.
use rusqlite::Connection;

/// One live link per chat and one card per chat message, for the life of the database.
pub(crate) const CHAT_LINKS_SQL: &str = "CREATE TABLE IF NOT EXISTS workflow_board_chat_links (
  card_id TEXT PRIMARY KEY REFERENCES workflow_board_cards(card_id) ON DELETE CASCADE,
  thread_id TEXT NOT NULL,
  message_id TEXT NOT NULL UNIQUE,
  created_at TEXT NOT NULL,
  unlinked_at TEXT
);
CREATE UNIQUE INDEX IF NOT EXISTS workflow_board_chat_links_live_thread
  ON workflow_board_chat_links(thread_id) WHERE unlinked_at IS NULL;";

pub(super) fn apply(conn: &Connection) -> rusqlite::Result<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch(CHAT_LINKS_SQL)?;
    tx.execute(
        "INSERT OR IGNORE INTO effect_sql_migrations(migration_id, name)
         VALUES (165, 'WorkflowBoardChatLinks')",
        [],
    )?;
    tx.commit()
}
