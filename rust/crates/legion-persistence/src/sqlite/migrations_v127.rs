use rusqlite::Connection;

pub(super) fn apply(conn: &Connection) -> rusqlite::Result<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS workflow_board_decision_delegations (
            grant_id TEXT PRIMARY KEY,
            grant_version INTEGER NOT NULL DEFAULT 1 CHECK(grant_version = 1),
            card_id TEXT NOT NULL,
            decision_id TEXT NOT NULL,
            card_revision INTEGER NOT NULL,
            frozen_answer TEXT NOT NULL,
            granted_by TEXT NOT NULL,
            grantor_session_id TEXT NOT NULL,
            grantee_subject TEXT NOT NULL,
            grantee_session_id TEXT NOT NULL,
            stage_run_id TEXT NOT NULL,
            thread_id TEXT NOT NULL,
            granted_at TEXT NOT NULL,
            expires_at TEXT,
            revoked_at TEXT,
            revoked_by_session_id TEXT,
            consumed_at TEXT,
            consumed_by_session_id TEXT,
            CHECK((consumed_at IS NULL) = (consumed_by_session_id IS NULL)),
            CHECK((revoked_at IS NULL) = (revoked_by_session_id IS NULL)),
            CHECK(consumed_at IS NULL OR revoked_at IS NULL),
            FOREIGN KEY(card_id, decision_id) REFERENCES workflow_board_decisions(card_id, decision_id)
                ON DELETE CASCADE
         ) WITHOUT ROWID;
         CREATE INDEX IF NOT EXISTS workflow_board_decision_delegations_by_card
         ON workflow_board_decision_delegations(card_id, decision_id, granted_at);
         INSERT OR IGNORE INTO effect_sql_migrations (migration_id, name)
         VALUES (127, 'WorkflowDecisionDelegations');",
    )?;
    tx.commit()
}
