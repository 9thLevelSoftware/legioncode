use rusqlite::Connection;

pub(super) fn apply(conn: &Connection) -> rusqlite::Result<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS product_release_evidence_archives (
            project_id TEXT PRIMARY KEY,
            manifest_json TEXT NOT NULL CHECK (json_valid(manifest_json))
         );
         INSERT OR IGNORE INTO effect_sql_migrations(migration_id, name)
         VALUES (123, 'PortableReleaseEvidence');",
    )?;
    tx.commit()
}
