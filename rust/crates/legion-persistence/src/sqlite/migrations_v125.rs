use rusqlite::Connection;

pub(super) fn apply(conn: &Connection) -> rusqlite::Result<()> {
    let tx = conn.unchecked_transaction()?;
    let present: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('product_baseline_submissions')
         WHERE name = 'impact_digest')",
        [],
        |row| row.get(0),
    )?;
    if !present {
        tx.execute_batch(
            "ALTER TABLE product_baseline_submissions ADD COLUMN impact_digest TEXT;",
        )?;
    }
    tx.execute(
        "INSERT OR IGNORE INTO effect_sql_migrations (migration_id, name)
         VALUES (125, 'ProductReviewImpact')",
        [],
    )?;
    tx.commit()
}
