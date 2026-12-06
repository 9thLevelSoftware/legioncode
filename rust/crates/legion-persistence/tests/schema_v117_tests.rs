use legion_persistence::sqlite::{BUILD_MIGRATION_HEAD, SqliteStore};

#[test]
fn capture_bindings_survive_reopen_without_relabeling_legacy_receipts()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("capture-state.sqlite");
    let store = SqliteStore::open(&path)?;
    let conn = store.connection();
    conn.execute_batch(
        "INSERT INTO workflow_board_cards
            (card_id, project_id, title, stage, status, created_at, updated_at)
         VALUES ('card', 'project', 'Source capture', 'execute', 'active', 'now', 'now');
         INSERT INTO workflow_board_check_receipts
            (id, card_id, check_id, card_revision, argv_json, status, updated_at)
         VALUES ('legacy', 'card', 'check', 1, '[\"node\"]', 'passed', 'now');",
    )?;
    assert_eq!(
        conn.query_row(
            "SELECT COUNT(*) FROM workflow_board_check_source_captures",
            [],
            |row| row.get::<_, i64>(0)
        )?,
        0
    );
    conn.execute(
        "INSERT INTO workflow_board_check_source_captures
            (receipt_id, capture_version, source_digest, boundary, captured_at)
         VALUES ('legacy', 1, 'sha256:explicit-binding', 'tracked-nonignored-or-bounded-source', 'now')",
        [],
    )?;
    store.close()?;
    let store = SqliteStore::open(&path)?;
    assert_eq!(store.recorded_migration_head()?, Some(BUILD_MIGRATION_HEAD));
    assert_eq!(store.connection().query_row("SELECT source_digest FROM workflow_board_check_source_captures WHERE receipt_id = 'legacy'", [], |row| row.get::<_, String>(0))?, "sha256:explicit-binding");
    assert!(store.connection().execute(
        "INSERT INTO workflow_board_check_source_captures
            (receipt_id, capture_version, source_digest, boundary, captured_at)
         VALUES ('missing-receipt', 1, 'sha256:invalid', 'tracked-nonignored-or-bounded-source', 'now')",
        [],
    ).is_err());
    Ok(())
}
