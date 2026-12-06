use rusqlite::Connection;

pub(super) fn apply(conn: &Connection) -> rusqlite::Result<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS workflow_board_method_selections(
            card_id TEXT NOT NULL REFERENCES workflow_board_cards(card_id) ON DELETE CASCADE,
            criterion_id TEXT NOT NULL, selection_id TEXT NOT NULL,
            PRIMARY KEY(card_id,criterion_id));
         CREATE TABLE IF NOT EXISTS workflow_board_method_selection_receipts(
            selection_id TEXT PRIMARY KEY, card_id TEXT NOT NULL REFERENCES workflow_board_cards(card_id) ON DELETE CASCADE,
            command_id TEXT NOT NULL, request_digest TEXT NOT NULL, record_json TEXT NOT NULL,
            UNIQUE(card_id,command_id));
         INSERT OR IGNORE INTO effect_sql_migrations(migration_id,name) VALUES(132,'AcceptanceMethodSelections');",
    )?;
    tx.commit()
}
