use rusqlite::Connection;

pub(super) fn apply(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS product_design_revisions (
            project_id TEXT NOT NULL,
            design_id TEXT NOT NULL,
            baseline_id TEXT NOT NULL,
            baseline_digest TEXT NOT NULL,
            digest TEXT NOT NULL,
            content_json TEXT NOT NULL,
            created_by TEXT NOT NULL,
            created_at TEXT NOT NULL,
            submitted_by TEXT,
            submitted_at TEXT,
            review_json TEXT,
            accepted_by TEXT,
            accepted_at TEXT,
            PRIMARY KEY (project_id, design_id),
            FOREIGN KEY (project_id, baseline_id)
                REFERENCES product_intent_baselines (project_id, baseline_id)
        );
        CREATE TABLE IF NOT EXISTS product_design_state (
            project_id TEXT PRIMARY KEY,
            revision INTEGER NOT NULL,
            accepted_design_id TEXT,
            draft_design_id TEXT,
            FOREIGN KEY (project_id, accepted_design_id)
                REFERENCES product_design_revisions (project_id, design_id),
            FOREIGN KEY (project_id, draft_design_id)
                REFERENCES product_design_revisions (project_id, design_id)
        );
        CREATE TABLE IF NOT EXISTS product_design_command_receipts (
            project_id TEXT NOT NULL,
            command_id TEXT NOT NULL,
            request_digest TEXT NOT NULL,
            response_json TEXT NOT NULL,
            PRIMARY KEY (project_id, command_id)
        );
        CREATE TABLE IF NOT EXISTS product_design_reviews (
            project_id TEXT NOT NULL,
            design_id TEXT NOT NULL,
            command_id TEXT NOT NULL,
            review_json TEXT NOT NULL,
            PRIMARY KEY (project_id, command_id),
            FOREIGN KEY (project_id, design_id)
                REFERENCES product_design_revisions (project_id, design_id)
        );
        INSERT OR IGNORE INTO effect_sql_migrations (migration_id, name)
        VALUES (116, 'ProductDesign');",
    )
}
