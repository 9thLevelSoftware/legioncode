use rusqlite::Connection;
pub(super) fn apply(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch("CREATE TABLE IF NOT EXISTS product_cli_adoption_archives (
      project_id TEXT PRIMARY KEY,manifest_json TEXT NOT NULL,summary_json TEXT NOT NULL);
      CREATE TRIGGER IF NOT EXISTS cli_adoption_archive_immutable BEFORE UPDATE ON product_cli_adoption_archives BEGIN SELECT RAISE(ABORT,'Restored CLI history is immutable'); END;
      INSERT OR IGNORE INTO effect_sql_migrations(migration_id,name) VALUES(145,'HistoricalCliAdoptionArchives');")
}
