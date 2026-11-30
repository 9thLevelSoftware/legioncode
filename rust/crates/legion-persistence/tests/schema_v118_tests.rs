use legion_persistence::sqlite::{BUILD_MIGRATION_HEAD, SqliteStore};

#[test]
fn greenfield_design_marker_defaults_to_legacy_and_survives_reopen()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("greenfield.sqlite");
    let store = SqliteStore::open(&path)?;
    store.connection().execute_batch(
        "INSERT INTO workflow_board_cards
            (card_id, project_id, title, stage, status, intake_goal, created_at, updated_at)
         VALUES ('old', 'project', 'Existing greenfield', 'execute', 'active', 'greenfield', 'now', 'now');
         ALTER TABLE workflow_board_cards DROP COLUMN system_design_required;
         DELETE FROM effect_sql_migrations WHERE migration_id = 118;",
    )?;
    store.close()?;
    let reopened = SqliteStore::open(&path)?;
    assert!(!reopened.connection().query_row(
        "SELECT system_design_required FROM workflow_board_cards WHERE card_id = 'old'",
        [],
        |row| row.get::<_, bool>(0),
    )?);
    reopened.connection().execute(
        "UPDATE workflow_board_cards SET system_design_required = 1 WHERE card_id = 'old'",
        [],
    )?;
    reopened.close()?;
    let reopened = SqliteStore::open(&path)?;
    assert!(reopened.connection().query_row(
        "SELECT system_design_required FROM workflow_board_cards WHERE card_id = 'old'",
        [],
        |row| row.get::<_, bool>(0),
    )?);
    assert_eq!(
        reopened.recorded_migration_head()?,
        Some(BUILD_MIGRATION_HEAD)
    );
    assert!(
        reopened
            .connection()
            .execute(
                "UPDATE workflow_board_cards SET system_design_required = 2 WHERE card_id = 'old'",
                [],
            )
            .is_err()
    );
    Ok(())
}
