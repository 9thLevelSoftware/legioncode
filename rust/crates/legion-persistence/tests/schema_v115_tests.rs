use legion_persistence::sqlite::{BUILD_MIGRATION_HEAD, SqliteStore};
use rusqlite::params;

#[test]
fn v115_reopens_only_pending_spec_decisions_resolved_by_recommendation()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("pre-v115.sqlite");
    seed_cases(&path)?;
    let store = SqliteStore::open(&path)?;
    assert_eq!(store.recorded_migration_head()?, Some(BUILD_MIGRATION_HEAD));
    let conn = store.connection();
    for (card_id, _, _, _, approval, action, repaired) in CASES.iter().copied() {
        let expected = if repaired {
            ("unresolved", None, "old answer")
        } else {
            ("resolved", Some("old answer"), "old recommendation")
        };
        let actual: (
            String,
            Option<String>,
            String,
            String,
            String,
            String,
            String,
        ) = conn.query_row(
            "SELECT status, answer, recommendation, last_action, rationale, created_at, updated_at
                 FROM workflow_board_decisions WHERE card_id = ?1",
            [card_id],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                    row.get(6)?,
                ))
            },
        )?;
        assert_eq!(
            (
                actual.0.as_str(),
                actual.1.as_deref(),
                actual.2.as_str(),
                actual.3.as_str(),
                actual.4.as_str(),
                actual.5.as_str(),
                actual.6.as_str(),
            ),
            (
                expected.0,
                expected.1,
                expected.2,
                action,
                "rationale",
                "created",
                "updated"
            ),
            "{card_id}"
        );
        if let Some(approval) = approval {
            let stored: String = conn.query_row(
                "SELECT status FROM workflow_board_approvals WHERE card_id = ?1",
                [card_id],
                |row| row.get(0),
            )?;
            assert_eq!(stored, approval);
        }
    }
    conn.execute(
        "UPDATE workflow_board_decisions SET status = 'resolved' WHERE card_id = 'pending'",
        [],
    )?;
    store.close()?;
    let reopened = SqliteStore::open(&path)?;
    let status: String = reopened.connection().query_row(
        "SELECT status FROM workflow_board_decisions WHERE card_id = 'pending'",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(status, "resolved");
    Ok(())
}

type DecisionCase = (
    &'static str,
    &'static str,
    &'static str,
    Option<&'static str>,
    Option<&'static str>,
    &'static str,
    bool,
);
const CASES: &[DecisionCase] = &[
    ("pending", "spec", "active", None, None, "recommend", true),
    ("paused", "spec", "paused", None, None, "recommend", true),
    (
        "stale",
        "spec",
        "blocked",
        None,
        Some("stale"),
        "recommend",
        true,
    ),
    (
        "approved",
        "spec",
        "active",
        None,
        Some("valid"),
        "recommend",
        false,
    ),
    ("advanced", "plan", "active", None, None, "recommend", false),
    (
        "archived",
        "spec",
        "active",
        Some("now"),
        None,
        "recommend",
        false,
    ),
    (
        "completed",
        "spec",
        "completed",
        None,
        None,
        "recommend",
        false,
    ),
    ("edited", "spec", "active", None, None, "edit", false),
    ("ambiguous", "spec", "active", None, None, "resume", false),
];

fn seed_cases(path: &std::path::Path) -> Result<(), Box<dyn std::error::Error>> {
    let store = SqliteStore::open(path)?;
    let conn = store.connection();
    conn.execute(
        "DELETE FROM effect_sql_migrations WHERE migration_id = 115",
        [],
    )?;
    for (card_id, stage, status, archived_at, approval, action, _) in CASES.iter().copied() {
        conn.execute(
            "INSERT INTO workflow_board_cards
                (card_id, project_id, title, stage, status, created_at, updated_at, archived_at)
             VALUES (?1, 'project', ?1, ?2, ?3, 'created', 'updated', ?4)",
            params![card_id, stage, status, archived_at],
        )?;
        if let Some(approval) = approval {
            conn.execute(
                "INSERT INTO workflow_board_approvals
                    (id, card_id, gate, status, revision, artifact_digest, approved_at)
                 VALUES (?1, ?1, 'spec', ?2, 1, 'artifact', 'approved')",
                params![card_id, approval],
            )?;
        }
        conn.execute(
            "INSERT INTO workflow_board_decisions
                (card_id, decision_id, status, last_action, answer, recommendation,
                 rationale, created_at, updated_at)
             VALUES (?1, 'decision', 'resolved', ?2, 'old answer', 'old recommendation',
                     'rationale', 'created', 'updated')",
            params![card_id, action],
        )?;
    }
    store.close()?;

    Ok(())
}
