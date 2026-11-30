use rusqlite::Connection;
pub(super) fn apply(conn: &Connection) -> rusqlite::Result<()> {
    let tx = conn.unchecked_transaction()?;
    let present:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('product_release_candidates') WHERE name='managed_delivery_required')",[],|row|row.get(0))?;
    if !present {
        tx.execute_batch("ALTER TABLE product_release_candidates ADD COLUMN managed_delivery_required INTEGER NOT NULL DEFAULT 0 CHECK(managed_delivery_required IN (0,1));")?;
    }
    tx.execute_batch("CREATE TABLE IF NOT EXISTS product_release_delivery_operations(project_id TEXT NOT NULL,operation_id TEXT NOT NULL,sequence INTEGER NOT NULL,authorized_session TEXT NOT NULL,operation_json TEXT NOT NULL,PRIMARY KEY(project_id,operation_id),FOREIGN KEY(project_id) REFERENCES product_release_state(project_id)); CREATE INDEX IF NOT EXISTS product_release_delivery_operations_order ON product_release_delivery_operations(project_id,sequence);
 INSERT OR IGNORE INTO effect_sql_migrations(migration_id,name) VALUES(120,'ManualDeliveryOperations');")?;
    tx.commit()
}
