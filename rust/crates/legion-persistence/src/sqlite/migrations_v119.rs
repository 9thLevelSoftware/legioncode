use rusqlite::Connection;
pub(super) fn apply(conn: &Connection) -> rusqlite::Result<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch("CREATE TABLE IF NOT EXISTS product_release_candidates(project_id TEXT NOT NULL,candidate_id TEXT NOT NULL,digest TEXT NOT NULL,baseline_id TEXT NOT NULL,baseline_digest TEXT NOT NULL,content_json TEXT NOT NULL,approved_by TEXT NOT NULL,approved_at TEXT NOT NULL,PRIMARY KEY(project_id,candidate_id),FOREIGN KEY(project_id,baseline_id) REFERENCES product_intent_baselines(project_id,baseline_id));
 CREATE TABLE IF NOT EXISTS product_release_state(project_id TEXT PRIMARY KEY,revision INTEGER NOT NULL,current_candidate_id TEXT NOT NULL,FOREIGN KEY(project_id,current_candidate_id) REFERENCES product_release_candidates(project_id,candidate_id));
 CREATE TABLE IF NOT EXISTS product_release_observations(project_id TEXT NOT NULL,candidate_id TEXT NOT NULL,sequence INTEGER NOT NULL,observation_json TEXT NOT NULL,PRIMARY KEY(project_id,candidate_id,sequence),FOREIGN KEY(project_id,candidate_id) REFERENCES product_release_candidates(project_id,candidate_id));
 CREATE TABLE IF NOT EXISTS product_release_command_receipts(project_id TEXT NOT NULL,command_id TEXT NOT NULL,request_digest TEXT NOT NULL,response_json TEXT NOT NULL,PRIMARY KEY(project_id,command_id));")?;
    tx.execute("INSERT OR IGNORE INTO effect_sql_migrations(migration_id,name) VALUES(119,'ProductRelease')",[])?;
    tx.commit()?;
    Ok(())
}
