use rusqlite::Connection;
pub(super) fn apply(conn: &Connection) -> rusqlite::Result<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch("CREATE TABLE IF NOT EXISTS workflow_board_cli_source_returns(command_id TEXT PRIMARY KEY,card_id TEXT NOT NULL REFERENCES workflow_board_cards(card_id),actor_session TEXT NOT NULL,receipt_json TEXT NOT NULL);
    CREATE INDEX IF NOT EXISTS workflow_board_cli_source_return_card ON workflow_board_cli_source_returns(card_id);
    CREATE TRIGGER IF NOT EXISTS workflow_board_cli_source_return_no_update BEFORE UPDATE ON workflow_board_cli_source_returns BEGIN SELECT RAISE(ABORT,'CLI source return is immutable'); END;
    CREATE TRIGGER IF NOT EXISTS workflow_board_cli_source_return_no_delete BEFORE DELETE ON workflow_board_cli_source_returns BEGIN SELECT RAISE(ABORT,'CLI source return is immutable'); END;")?;
    let present:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('workflow_board_cli_source_epochs') WHERE name='return_command_id')",[],|r|r.get(0))?;
    if !present {
        tx.execute_batch("ALTER TABLE workflow_board_cli_source_epochs ADD COLUMN return_command_id TEXT REFERENCES workflow_board_cli_source_returns(command_id);")?;
    }
    tx.execute_batch("INSERT OR IGNORE INTO effect_sql_migrations(migration_id,name) VALUES(158,'CliReviewedSourceReturn');")?;
    tx.commit()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn source_return_migration_rolls_back_column_and_custody_then_replays() -> rusqlite::Result<()>
    {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch("CREATE TABLE effect_sql_migrations(migration_id INTEGER PRIMARY KEY,name TEXT NOT NULL); CREATE TABLE workflow_board_cards(card_id TEXT PRIMARY KEY); CREATE TABLE workflow_board_cli_source_epochs(card_id TEXT PRIMARY KEY,review_command_id TEXT NOT NULL); INSERT INTO workflow_board_cards VALUES('retained'); INSERT INTO workflow_board_cli_source_epochs VALUES('retained','review-origin'); CREATE TRIGGER fail158 BEFORE INSERT ON effect_sql_migrations WHEN NEW.migration_id=158 BEGIN SELECT RAISE(ABORT,'injected158'); END;")?;
        assert!(apply(&conn).is_err());
        let column:bool=conn.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('workflow_board_cli_source_epochs') WHERE name='return_command_id')",[],|r|r.get(0))?;
        assert!(!column);
        let objects:u64=conn.query_row("SELECT count(*) FROM sqlite_master WHERE name LIKE 'workflow_board_cli_source_return%'",[],|r|r.get(0))?;
        assert_eq!(objects, 0);
        let origin:String=conn.query_row("SELECT review_command_id FROM workflow_board_cli_source_epochs WHERE card_id='retained'",[],|r|r.get(0))?;
        assert_eq!(origin, "review-origin");
        conn.execute_batch("DROP TRIGGER fail158;")?;
        apply(&conn)?;
        apply(&conn)?;
        let head: i64 = conn.query_row(
            "SELECT max(migration_id) FROM effect_sql_migrations",
            [],
            |r| r.get(0),
        )?;
        assert_eq!(head, 158);
        Ok(())
    }
}
