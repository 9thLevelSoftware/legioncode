use rusqlite::Connection;

pub(super) fn apply(conn: &Connection) -> rusqlite::Result<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch("CREATE TABLE IF NOT EXISTS product_release_exceptions (
        project_id TEXT NOT NULL,
        exception_id TEXT NOT NULL,
        candidate_id TEXT NOT NULL,
        sequence INTEGER NOT NULL,
        exception_json TEXT NOT NULL,
        PRIMARY KEY(project_id,exception_id),
        FOREIGN KEY(project_id,candidate_id) REFERENCES product_release_candidates(project_id,candidate_id)
    );
    CREATE INDEX IF NOT EXISTS product_release_exceptions_candidate ON product_release_exceptions(project_id,candidate_id,sequence);
    INSERT OR IGNORE INTO effect_sql_migrations(migration_id,name) VALUES(129,'ProductReleaseExceptions');")?;
    tx.commit()
}
