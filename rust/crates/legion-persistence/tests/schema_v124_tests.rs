#[path = "workflow_board_m3_support/mod.rs"]
mod support;
use legion_persistence::SqliteStore;

#[test]
fn legacy_acceptance_remains_distinct_and_unchanged_after_upgrade()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("legacy.sqlite");
    let store = SqliteStore::open(&path)?;
    support::setup_approved_execute_card(store.connection(), "legacy")?;
    store.connection().execute_batch("UPDATE workflow_board_ac_evidence SET status='pass',observed_by='original-human' WHERE criterion_id='AC-02'; DROP TABLE workflow_board_acceptance_observations; ALTER TABLE workflow_board_ac_evidence DROP COLUMN acceptance_procedure_json; ALTER TABLE workflow_board_ac_evidence DROP COLUMN procedure_digest; ALTER TABLE workflow_board_ac_evidence DROP COLUMN observed_procedure_digest; ALTER TABLE workflow_board_ac_evidence DROP COLUMN observed_boundary; ALTER TABLE workflow_board_ac_evidence DROP COLUMN applicability_observation; DELETE FROM effect_sql_migrations WHERE migration_id=124;")?;
    store.close()?;
    let reopened = SqliteStore::open(&path)?;
    let row:(String,String,Option<String>,Option<String>)=reopened.connection().query_row("SELECT status,observed_by,acceptance_procedure_json,procedure_digest FROM workflow_board_ac_evidence WHERE card_id='legacy' AND criterion_id='AC-02'",[],|row|Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?)))?;
    assert_eq!(row, ("pass".into(), "original-human".into(), None, None));
    assert_eq!(
        reopened.connection().query_row(
            "SELECT COUNT(*) FROM workflow_board_acceptance_observations",
            [],
            |row| row.get::<_, u64>(0)
        )?,
        0
    );
    reopened.close()?;
    SqliteStore::open(&path)?.close()?;
    Ok(())
}
