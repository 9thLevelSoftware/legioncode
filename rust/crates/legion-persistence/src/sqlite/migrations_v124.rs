use rusqlite::Connection;
pub(super) fn apply(conn: &Connection) -> rusqlite::Result<()> {
    let tx = conn.unchecked_transaction()?;
    for column in [
        "acceptance_procedure_json",
        "procedure_digest",
        "observed_procedure_digest",
        "observed_boundary",
        "applicability_observation",
    ] {
        let present:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('workflow_board_ac_evidence') WHERE name=?1)",[column],|row|row.get(0))?;
        if !present {
            tx.execute_batch(&format!(
                "ALTER TABLE workflow_board_ac_evidence ADD COLUMN {column} TEXT;"
            ))?;
        }
    }
    tx.execute_batch("CREATE TABLE IF NOT EXISTS workflow_board_acceptance_observations(observation_id TEXT PRIMARY KEY,card_id TEXT NOT NULL REFERENCES workflow_board_cards(card_id) ON DELETE CASCADE,criterion_id TEXT NOT NULL,procedure_digest TEXT NOT NULL,record_json TEXT NOT NULL,observed_at TEXT NOT NULL); CREATE INDEX IF NOT EXISTS workflow_board_acceptance_observations_card ON workflow_board_acceptance_observations(card_id,criterion_id,observed_at);")?;
    tx.execute("INSERT OR IGNORE INTO effect_sql_migrations(migration_id,name) VALUES(124,'AcceptanceProcedures')",[])?;
    tx.commit()
}
