use rusqlite::Connection;

pub(super) fn apply(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch("CREATE TABLE IF NOT EXISTS workflow_board_decision_commitment_epochs (
        card_id TEXT NOT NULL, decision_id TEXT NOT NULL, epoch INTEGER NOT NULL CHECK(epoch>0),
        PRIMARY KEY(card_id,decision_id), FOREIGN KEY(card_id,decision_id) REFERENCES workflow_board_decisions(card_id,decision_id));
        CREATE TABLE IF NOT EXISTS product_requirement_decision_bindings (
        project_id TEXT NOT NULL, baseline_id TEXT NOT NULL, digest TEXT NOT NULL, bindings_json TEXT NOT NULL,
        PRIMARY KEY(project_id,baseline_id), FOREIGN KEY(project_id,baseline_id) REFERENCES product_intent_baselines(project_id,baseline_id));
        CREATE TRIGGER IF NOT EXISTS product_requirement_decision_bindings_immutable_update BEFORE UPDATE ON product_requirement_decision_bindings BEGIN SELECT RAISE(ABORT,'Product decision source binding is immutable'); END;
        CREATE TRIGGER IF NOT EXISTS product_requirement_decision_bindings_immutable_delete BEFORE DELETE ON product_requirement_decision_bindings BEGIN SELECT RAISE(ABORT,'Product decision source binding is immutable'); END;
        INSERT OR IGNORE INTO effect_sql_migrations(migration_id,name) VALUES(147,'ProductRequirementDecisionSourceBindings');")
}
