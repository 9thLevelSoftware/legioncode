use rusqlite::Connection;
pub(super) fn apply(conn: &Connection) -> rusqlite::Result<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch("CREATE TABLE IF NOT EXISTS workflow_execution_objectives(
      objective_id TEXT PRIMARY KEY,project_id TEXT NOT NULL,status TEXT NOT NULL,snapshot_json TEXT NOT NULL);
      CREATE UNIQUE INDEX IF NOT EXISTS workflow_execution_objective_live_project ON workflow_execution_objectives(project_id)
      WHERE status IN ('running','paused','blocked');
      CREATE TABLE IF NOT EXISTS workflow_objective_dispatches(
      objective_id TEXT NOT NULL,sequence INTEGER NOT NULL,card_id TEXT NOT NULL,task_id TEXT NOT NULL,
      stable_launch_key TEXT NOT NULL UNIQUE,state TEXT NOT NULL,PRIMARY KEY(objective_id,sequence),
      FOREIGN KEY(objective_id) REFERENCES workflow_execution_objectives(objective_id));")?;
    tx.execute("INSERT OR IGNORE INTO effect_sql_migrations(migration_id,name) VALUES(121,'ExecutionObjectives')", [])?;
    tx.commit()?;
    Ok(())
}
