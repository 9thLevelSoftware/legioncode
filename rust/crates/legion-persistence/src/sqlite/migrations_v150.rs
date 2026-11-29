use rusqlite::Connection;

pub(super) fn apply(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS workflow_board_stage_resource_reservations (
            stage_run_id TEXT NOT NULL REFERENCES workflow_board_stage_runs(id) ON DELETE CASCADE,
            plan_digest TEXT NOT NULL,
            resource_kind TEXT NOT NULL CHECK(resource_kind IN ('sharedSchema','port','database','generatedOutput','deploymentTarget')),
            resource_key TEXT NOT NULL,
            PRIMARY KEY(stage_run_id, resource_kind, resource_key)
         ) WITHOUT ROWID;
         CREATE INDEX IF NOT EXISTS workflow_board_resource_reservations_by_key
         ON workflow_board_stage_resource_reservations(resource_kind,resource_key,stage_run_id);
         CREATE TRIGGER IF NOT EXISTS workflow_board_resource_reservations_immutable
         BEFORE UPDATE ON workflow_board_stage_resource_reservations
         BEGIN SELECT RAISE(ABORT,'Workflow resource reservations are immutable'); END;
         INSERT OR IGNORE INTO effect_sql_migrations(migration_id,name) VALUES(150,'WorkflowBoardStageResources');",
    )
}
