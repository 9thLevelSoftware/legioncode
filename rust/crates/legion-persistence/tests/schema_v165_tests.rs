//! Migration 165 (`WorkflowBoardChatLinks`) upgrade and chat link rules.

use legion_persistence::service_preflight::run_service_preflight;
use legion_persistence::sqlite::{BUILD_MIGRATION_HEAD, SqliteStore};
use legion_persistence::workflow_board_repo::{
    WorkflowBoardRepoError, chat_card_for_thread, chat_message_created_card, chat_thread_for_card,
    get_card_detail, link_chat_card, unlink_chat_card,
};
use rusqlite::Connection;

type TestResult = Result<(), Box<dyn std::error::Error>>;
const NOW: &str = "2026-12-25T00:00:00Z";

fn card(conn: &Connection, id: &str) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO workflow_board_cards (card_id, project_id, title, stage, status, created_at, updated_at)
         VALUES (?1, 'proj-1', 'Mark as done', 'spec', 'active', ?2, ?2)",
        [id, NOW],
    )?;
    Ok(())
}

fn schema(conn: &Connection) -> rusqlite::Result<Vec<(String, String)>> {
    conn.prepare(
        "SELECT name, sql FROM sqlite_schema WHERE sql IS NOT NULL
         AND name NOT LIKE 'workflow_board_chat_links%' ORDER BY name",
    )?
    .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
    .collect()
}

#[test]
fn v164_database_upgrades_by_adding_only_the_link_table() -> TestResult {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("v164.sqlite");
    let store = SqliteStore::open(&path)?;
    card(store.connection(), "existing")?;
    store.connection().execute_batch(
        "DROP TABLE workflow_board_chat_links;
         DELETE FROM effect_sql_migrations WHERE migration_id >= 165;",
    )?;
    let before = schema(store.connection())?;
    let card_before = get_card_detail(store.connection(), "existing")?;
    store.close()?;

    assert!(run_service_preflight(&path, 4, "0.5.0").is_ready());
    let upgraded = SqliteStore::open(&path)?;
    assert_eq!(
        upgraded.recorded_migration_head()?,
        Some(BUILD_MIGRATION_HEAD)
    );
    assert_eq!(schema(upgraded.connection())?, before);
    assert_eq!(
        get_card_detail(upgraded.connection(), "existing")?,
        card_before
    );
    assert_eq!(
        chat_thread_for_card(upgraded.connection(), "existing")?,
        None
    );
    Ok(())
}

#[test]
fn a_chat_holds_one_unfinished_card_and_a_message_creates_one_card_ever() -> TestResult {
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    for id in ["first", "second", "third"] {
        card(conn, id)?;
    }
    link_chat_card(conn, "first", "chat", "message-1", NOW)?;
    for status in ["active", "blocked", "paused"] {
        conn.execute("UPDATE workflow_board_cards SET status = ?1", [status])?;
        assert!(link_chat_card(conn, "second", "chat", "message-2", NOW).is_err());
        assert_eq!(
            chat_card_for_thread(conn, "chat")?.map(|card| card.card_id),
            Some("first".to_owned())
        );
    }
    assert!(link_chat_card(conn, "second", "other-chat", "message-1", NOW).is_err());

    conn.execute(
        "UPDATE workflow_board_cards SET status = 'shipped' WHERE card_id = 'first'",
        [],
    )?;
    link_chat_card(conn, "second", "chat", "message-2", NOW)?;
    assert_eq!(chat_thread_for_card(conn, "first")?, None);

    conn.execute(
        "UPDATE workflow_board_cards SET archived_at = ?1 WHERE card_id = 'second'",
        [NOW],
    )?;
    link_chat_card(conn, "third", "chat", "message-3", NOW)?;
    assert_eq!(
        chat_thread_for_card(conn, "third")?.as_deref(),
        Some("chat")
    );
    Ok(())
}

#[test]
fn unlinking_frees_the_chat_and_keeps_the_card() -> TestResult {
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    card(conn, "first")?;
    card(conn, "second")?;
    link_chat_card(conn, "first", "chat", "message-1", NOW)?;
    conn.execute_batch(
        "INSERT INTO workflow_board_stage_runs (id, card_id, stage, attempt, stable_launch_key, status,
           card_revision, provider_instance_id, model, runtime_mode, interaction_mode,
           workspace_strategy_json, thread_id, created_at, updated_at)
         VALUES ('run', 'first', 'spec', 1, 'key', 'running', 1, 'codex', 'model', 'approval-required',
           'default', '{}', 'chat', '', '');",
    )?;
    let before = get_card_detail(conn, "first")?.card;
    assert!(matches!(
        unlink_chat_card(conn, "first", before.revision + 1, NOW),
        Err(WorkflowBoardRepoError::RevisionConflict { .. })
    ));
    assert!(unlink_chat_card(conn, "first", before.revision, NOW)?);
    assert!(!unlink_chat_card(conn, "first", before.revision, NOW)?);

    let after = get_card_detail(conn, "first")?;
    assert_eq!(after.card, before);
    assert_eq!(after.stage_runs[0].status, "cancelled");
    assert!(chat_card_for_thread(conn, "chat")?.is_none());
    assert!(chat_message_created_card(conn, "message-1")?);
    link_chat_card(conn, "second", "chat", "message-2", NOW)?;
    Ok(())
}
