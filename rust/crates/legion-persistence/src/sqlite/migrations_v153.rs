use rusqlite::Connection;
pub(super) fn apply(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch("CREATE TABLE IF NOT EXISTS workflow_board_component_assurance_sets(set_digest TEXT PRIMARY KEY,card_id TEXT NOT NULL REFERENCES workflow_board_cards(card_id) ON DELETE CASCADE,command_id TEXT NOT NULL UNIQUE,record_json TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS workflow_board_component_assurance_set_heads(card_id TEXT PRIMARY KEY REFERENCES workflow_board_cards(card_id) ON DELETE CASCADE,set_digest TEXT NOT NULL REFERENCES workflow_board_component_assurance_sets(set_digest));
    CREATE TABLE IF NOT EXISTS workflow_board_component_assurance_set_members(set_digest TEXT NOT NULL REFERENCES workflow_board_component_assurance_sets(set_digest) ON DELETE CASCADE,ordinal INTEGER NOT NULL CHECK(ordinal>=0 AND ordinal<16),binding_digest TEXT NOT NULL REFERENCES workflow_board_component_assurance_bindings(binding_digest),criterion_id TEXT NOT NULL,validator_id TEXT NOT NULL,PRIMARY KEY(set_digest,ordinal),UNIQUE(set_digest,criterion_id),UNIQUE(set_digest,validator_id),UNIQUE(set_digest,binding_digest));
    INSERT OR IGNORE INTO effect_sql_migrations(migration_id,name) VALUES(153,'OrderedNativeComponentAssuranceSets');")
}
