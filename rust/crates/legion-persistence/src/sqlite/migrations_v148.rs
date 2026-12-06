use rusqlite::{Connection, Transaction, TransactionBehavior};

pub(super) fn apply(conn: &Connection) -> rusqlite::Result<()> {
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
    let applied: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM effect_sql_migrations WHERE migration_id = 148)",
        [],
        |row| row.get(0),
    )?;
    if applied {
        return tx.commit();
    }
    tx.execute_batch(
        "ALTER TABLE workflow_board_plan_designs RENAME TO workflow_board_plan_designs_147;
        CREATE TABLE workflow_board_plan_designs (
          card_id TEXT PRIMARY KEY REFERENCES workflow_board_cards(card_id) ON DELETE CASCADE,
          lenses_json TEXT NOT NULL DEFAULT '[]',
          alternatives_json TEXT NOT NULL DEFAULT '[]',
          selected_alternative_id TEXT,
          selection_rationale TEXT,
          comparison_revision_count INTEGER NOT NULL DEFAULT 0 CHECK (comparison_revision_count BETWEEN 0 AND 1),
          strategy TEXT NOT NULL DEFAULT 'outcomes' CHECK (strategy IN ('outcomes', 'risk-first', 'expand-contract', 'custom')),
          strategy_rationale TEXT,
          strategy_metadata_json TEXT NOT NULL DEFAULT '{}',
          granularity TEXT DEFAULT 'balanced' CHECK (granularity IN ('coarse', 'balanced', 'fine')),
          design_digest TEXT,
          updated_at TEXT NOT NULL
        );
        INSERT INTO workflow_board_plan_designs (
          card_id,lenses_json,alternatives_json,selected_alternative_id,selection_rationale,
          comparison_revision_count,strategy,strategy_rationale,strategy_metadata_json,granularity,
          design_digest,updated_at
        )
        SELECT card_id,lenses_json,alternatives_json,selected_alternative_id,selection_rationale,
          comparison_revision_count,strategy,strategy_rationale,strategy_metadata_json,granularity,
          design_digest,updated_at FROM workflow_board_plan_designs_147;
        DROP TABLE workflow_board_plan_designs_147;
        INSERT INTO effect_sql_migrations(migration_id,name) VALUES(148,'OptionalImportedPlanGranularity');",
    )?;
    tx.commit()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn optional_plan_granularity_preserves_prior_values_and_absence_on_reopen()
    -> rusqlite::Result<()> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(
            "PRAGMA foreign_keys=ON;
            CREATE TABLE workflow_board_cards(card_id TEXT PRIMARY KEY);
            CREATE TABLE effect_sql_migrations(migration_id INTEGER PRIMARY KEY,name TEXT NOT NULL);
            INSERT INTO workflow_board_cards VALUES('legacy'),('adopted');",
        )?;
        super::super::schema_workflow_board_m2::apply_m2_schema(&conn)?;
        conn.execute(
            "INSERT INTO workflow_board_plan_designs(card_id,granularity,updated_at) VALUES('legacy','fine','then')",
            [],
        )?;
        apply(&conn)?;
        conn.execute(
            "INSERT INTO workflow_board_plan_designs(card_id,granularity,updated_at) VALUES('adopted',NULL,'now')",
            [],
        )?;
        apply(&conn)?;
        let read = |id: &str| {
            conn.query_row(
                "SELECT granularity FROM workflow_board_plan_designs WHERE card_id=?1",
                [id],
                |row| row.get::<_, Option<String>>(0),
            )
        };
        assert_eq!(read("legacy")?.as_deref(), Some("fine"));
        assert_eq!(read("adopted")?, None);
        assert!(
            conn.execute(
                "UPDATE workflow_board_plan_designs SET granularity='invented' WHERE card_id='adopted'",
                [],
            )
            .is_err()
        );
        conn.execute(
            "DELETE FROM workflow_board_cards WHERE card_id='adopted'",
            [],
        )?;
        assert_eq!(read("adopted"), Err(rusqlite::Error::QueryReturnedNoRows));
        Ok(())
    }
}
