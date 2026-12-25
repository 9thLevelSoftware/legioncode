#[path = "workflow_board_m3_support/mod.rs"]
mod support;
use legion_persistence::{sqlite::SqliteStore, workflow_board_repo};
use rusqlite::Connection;
use serde_json::json;
type TestResult = Result<(), Box<dyn std::error::Error>>;

fn seed_product(conn: &Connection) -> TestResult {
    use legion_contracts::workflow_board::product::ProductTargetAction;
    use legion_persistence::product_target_repo::{ProductTargetCommand, apply_product_command};
    let target = serde_json::from_value(
        json!({"title":"Prior target","purpose":"Preserve established intent","users":["Operator"],"outcomes":["Retain behavior"],"constraints":[],"exclusions":[],"finishConditions":["Observe retained behavior"],"capabilities":[{"id":"retain","title":"Retain","outcome":"Prior behavior remains"}],"journeys":[],"requirements":[]}),
    )?;
    apply_product_command(
        conn,
        &ProductTargetCommand {
            command_id: "prior-product".into(),
            project_id: "proj-1".into(),
            actor_id: "original-human".into(),
            session_id: "original-session".into(),
            expected_revision: 0,
            expected_baseline_id: None,
            action: ProductTargetAction::SaveDraft { target },
        },
        "2026-11-29T00:00:00Z",
    )?;
    Ok(())
}
fn history(conn: &Connection) -> rusqlite::Result<Vec<(String, String)>> {
    conn.prepare("SELECT id,payload_json FROM workflow_board_revisions WHERE card_id='prior-card' ORDER BY revision,id")?.query_map([], |row| Ok((row.get(0)?,row.get(1)?)))?.collect()
}
fn v156_objects(conn: &Connection) -> rusqlite::Result<u64> {
    conn.query_row("SELECT count(*) FROM sqlite_master WHERE name IN ('workflow_board_cli_title_reconciliations','workflow_board_cli_title_reconciliation_card','workflow_board_cli_title_reconciliation_no_update','workflow_board_cli_title_reconciliation_no_delete')", [], |row| row.get(0))
}
#[test]
fn failed_v156_upgrade_preserves_prior_native_state_and_recovers_atomically() -> TestResult {
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("prior-v155.sqlite");
    let prior = Connection::open(&path)?;
    prior.execute_batch(
        "CREATE TABLE effect_sql_migrations (
        migration_id integer PRIMARY KEY NOT NULL,
        created_at datetime NOT NULL DEFAULT current_timestamp,
        name VARCHAR(255) NOT NULL
    );
    CREATE TRIGGER fail_v156_record BEFORE INSERT ON effect_sql_migrations
    WHEN NEW.migration_id=156 BEGIN SELECT RAISE(ABORT,'injected v156 failure'); END;",
    )?;
    let initial = SqliteStore::open(&path)
        .err()
        .ok_or("v156 unexpectedly succeeded")?;
    assert!(initial.to_string().contains("injected v156 failure"));
    let store = prior;
    // Today's repository code reads tables that later migrations add.
    workflow_board_repo::ensure_workflow_board_schema(&store)?;
    support::setup_approved_execute_card(&store, "prior-card")?;
    seed_product(&store)?;
    let prior_card = workflow_board_repo::get_card_detail(&store, "prior-card")?;
    let prior_product = legion_persistence::product_target_repo::get_product(&store, "proj-1")?;
    let prior_history = history(&store)?;
    assert!(prior_history.len() >= 3);
    drop(store);
    let failure = SqliteStore::open(&path)
        .err()
        .ok_or("injected upgrade unexpectedly succeeded")?;
    assert!(failure.to_string().contains("injected v156 failure"));
    let raw = Connection::open(&path)?;
    assert_eq!(v156_objects(&raw)?, 0);
    let head: u64 = raw.query_row(
        "SELECT max(migration_id) FROM effect_sql_migrations",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(head, 155);
    assert_eq!(
        workflow_board_repo::get_card_detail(&raw, "prior-card")?,
        prior_card
    );
    assert_eq!(
        legion_persistence::product_target_repo::get_product(&raw, "proj-1")?,
        prior_product
    );
    assert_eq!(history(&raw)?, prior_history);
    raw.execute_batch("DROP TRIGGER fail_v156_record;")?;
    drop(raw);
    let recovered = SqliteStore::open(&path)?;
    assert_eq!(v156_objects(recovered.connection())?, 4);
    assert_eq!(
        workflow_board_repo::get_card_detail(recovered.connection(), "prior-card")?,
        prior_card
    );
    assert_eq!(
        legion_persistence::product_target_repo::get_product(recovered.connection(), "proj-1")?,
        prior_product
    );
    assert_eq!(history(recovered.connection())?, prior_history);
    let recorded: u64 = recovered.connection().query_row(
        "SELECT count(*) FROM effect_sql_migrations WHERE migration_id=156",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(recorded, 1);
    recovered.close()?;
    let replayed = SqliteStore::open(&path)?;
    assert_eq!(v156_objects(replayed.connection())?, 4);
    assert_eq!(history(replayed.connection())?, prior_history);
    println!(
        "F_T08_M156 failedUpgradeRolledBack=true priorProductCardHistoryExact=true retryAndReopen=true"
    );
    replayed.close()?;
    Ok(())
}
