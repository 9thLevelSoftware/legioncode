use rusqlite::Connection;
pub(super) fn apply(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch("CREATE TABLE IF NOT EXISTS workflow_board_cli_decision_mappings (
        card_id TEXT PRIMARY KEY REFERENCES workflow_board_cards(card_id),
        subject_json TEXT NOT NULL
    );
    INSERT OR IGNORE INTO effect_sql_migrations(migration_id,name) VALUES(141,'CliDecisionMappingSubjects');")
}

#[cfg(test)]
mod tests {
    #[test]
    fn replay_preserves_decision_mapping_subject() -> rusqlite::Result<()> {
        let conn = rusqlite::Connection::open_in_memory()?;
        conn.execute_batch("CREATE TABLE effect_sql_migrations(migration_id INTEGER PRIMARY KEY,name TEXT NOT NULL);CREATE TABLE workflow_board_cards(card_id TEXT PRIMARY KEY);INSERT INTO workflow_board_cards VALUES('card');")?;
        super::apply(&conn)?;
        conn.execute(
            "INSERT INTO workflow_board_cli_decision_mappings VALUES('card','exact-subject')",
            [],
        )?;
        super::apply(&conn)?;
        let subject: String = conn.query_row(
            "SELECT subject_json FROM workflow_board_cli_decision_mappings WHERE card_id='card'",
            [],
            |r| r.get(0),
        )?;
        assert_eq!(subject, "exact-subject");
        Ok(())
    }
}
