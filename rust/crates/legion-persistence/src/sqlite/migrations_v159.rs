use rusqlite::Connection;
pub(super) fn apply(conn: &Connection) -> rusqlite::Result<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch("CREATE TABLE IF NOT EXISTS workflow_board_cli_origin_restorations(
      command_id TEXT PRIMARY KEY,card_id TEXT NOT NULL REFERENCES workflow_board_cards(card_id),
      actor_session TEXT NOT NULL,receipt_json TEXT NOT NULL);
    CREATE INDEX IF NOT EXISTS workflow_board_cli_origin_restoration_card ON workflow_board_cli_origin_restorations(card_id);
    CREATE TRIGGER IF NOT EXISTS workflow_board_cli_origin_restoration_no_update BEFORE UPDATE ON workflow_board_cli_origin_restorations BEGIN SELECT RAISE(ABORT,'Original source restoration is immutable'); END;
    CREATE TRIGGER IF NOT EXISTS workflow_board_cli_origin_restoration_no_delete BEFORE DELETE ON workflow_board_cli_origin_restorations BEGIN SELECT RAISE(ABORT,'Original source restoration is immutable'); END;
    CREATE TABLE IF NOT EXISTS workflow_board_cli_source_custody_events(
      card_id TEXT NOT NULL REFERENCES workflow_board_cards(card_id),sequence INTEGER NOT NULL CHECK(sequence>0),
      genesis_review_command_id TEXT NOT NULL REFERENCES workflow_board_cli_source_reviews(command_id),
      kind TEXT NOT NULL CHECK(kind IN ('restoration','return')),epoch_id TEXT NOT NULL,
      receipt_digest TEXT NOT NULL,PRIMARY KEY(card_id,sequence),UNIQUE(card_id,epoch_id));
    CREATE INDEX IF NOT EXISTS workflow_board_cli_source_custody_genesis ON workflow_board_cli_source_custody_events(card_id,genesis_review_command_id,sequence);
    CREATE TRIGGER IF NOT EXISTS workflow_board_cli_source_custody_no_update BEFORE UPDATE ON workflow_board_cli_source_custody_events BEGIN SELECT RAISE(ABORT,'Source custody event is immutable'); END;
    CREATE TRIGGER IF NOT EXISTS workflow_board_cli_source_custody_no_delete BEFORE DELETE ON workflow_board_cli_source_custody_events BEGIN SELECT RAISE(ABORT,'Source custody event is immutable'); END;
    INSERT OR IGNORE INTO effect_sql_migrations(migration_id,name) VALUES(159,'CliOriginalSourceRestoration');")?;
    tx.commit()
}

#[cfg(test)]
mod tests {
    use super::apply;
    use rusqlite::Connection;
    #[test]
    fn original_source_restoration_migration_rolls_back_then_replays() -> rusqlite::Result<()> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch("CREATE TABLE effect_sql_migrations(migration_id INTEGER PRIMARY KEY,name TEXT NOT NULL); CREATE TABLE workflow_board_cards(card_id TEXT PRIMARY KEY); CREATE TABLE workflow_board_cli_source_reviews(command_id TEXT PRIMARY KEY); INSERT INTO workflow_board_cards VALUES('retained'); INSERT INTO workflow_board_cli_source_reviews VALUES('reviewed'); CREATE TRIGGER fail159 BEFORE INSERT ON effect_sql_migrations WHEN NEW.migration_id=159 BEGIN SELECT RAISE(ABORT,'injected159'); END;")?;
        assert!(apply(&conn).is_err());
        let tables:u64=conn.query_row("SELECT count(*) FROM sqlite_master WHERE type='table' AND name IN('workflow_board_cli_origin_restorations','workflow_board_cli_source_custody_events')",[],|row|row.get(0))?;
        assert_eq!(tables, 0);
        conn.execute_batch("DROP TRIGGER fail159;")?;
        apply(&conn)?;
        apply(&conn)?;
        let retained: String = conn.query_row(
            "SELECT command_id FROM workflow_board_cli_source_reviews",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(retained, "reviewed");
        let head: i64 = conn.query_row(
            "SELECT max(migration_id) FROM effect_sql_migrations",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(head, 159);
        Ok(())
    }
}
