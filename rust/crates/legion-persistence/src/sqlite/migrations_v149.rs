use rusqlite::Connection;
pub(super) fn apply(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch("CREATE TABLE IF NOT EXISTS workflow_board_component_assurance_bindings (
        binding_digest TEXT PRIMARY KEY,card_id TEXT NOT NULL REFERENCES workflow_board_cards(card_id) ON DELETE CASCADE,
        command_id TEXT NOT NULL UNIQUE,record_json TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS workflow_board_component_assurance_heads (
        card_id TEXT PRIMARY KEY REFERENCES workflow_board_cards(card_id) ON DELETE CASCADE,
        binding_digest TEXT NOT NULL REFERENCES workflow_board_component_assurance_bindings(binding_digest));
    CREATE TABLE IF NOT EXISTS workflow_board_component_assurance_claims (
        claim_id TEXT PRIMARY KEY,command_id TEXT NOT NULL UNIQUE,
        card_id TEXT NOT NULL REFERENCES workflow_board_cards(card_id) ON DELETE CASCADE,
        binding_digest TEXT NOT NULL REFERENCES workflow_board_component_assurance_bindings(binding_digest),
        checkout_digest TEXT NOT NULL,
        phase TEXT NOT NULL CHECK(phase IN ('claimed','settled')),owner_token_digest TEXT NOT NULL,record_json TEXT NOT NULL);
    CREATE UNIQUE INDEX IF NOT EXISTS component_assurance_single_checkout_claim ON workflow_board_component_assurance_claims(checkout_digest) WHERE phase='claimed';
    CREATE UNIQUE INDEX IF NOT EXISTS component_assurance_single_claim ON workflow_board_component_assurance_claims(card_id) WHERE phase='claimed';
    CREATE TRIGGER IF NOT EXISTS component_assurance_binding_immutable BEFORE UPDATE ON workflow_board_component_assurance_bindings BEGIN SELECT RAISE(ABORT,'Assurance bindings are immutable'); END;
    CREATE TRIGGER IF NOT EXISTS component_assurance_claim_identity_immutable BEFORE UPDATE ON workflow_board_component_assurance_claims WHEN NEW.rowid IS NOT OLD.rowid OR NEW.claim_id IS NOT OLD.claim_id OR NEW.command_id IS NOT OLD.command_id OR NEW.card_id IS NOT OLD.card_id OR NEW.binding_digest IS NOT OLD.binding_digest OR NEW.checkout_digest IS NOT OLD.checkout_digest OR NEW.owner_token_digest IS NOT OLD.owner_token_digest BEGIN SELECT RAISE(ABORT,'Assurance claim identity is immutable'); END;
    CREATE TRIGGER IF NOT EXISTS component_assurance_settlement_immutable BEFORE UPDATE ON workflow_board_component_assurance_claims WHEN OLD.phase='settled' BEGIN SELECT RAISE(ABORT,'Assurance settlements are immutable'); END;
    CREATE TRIGGER IF NOT EXISTS component_assurance_unknown_process_fence BEFORE DELETE ON workflow_board_cards WHEN EXISTS(SELECT 1 FROM workflow_board_component_assurance_claims WHERE card_id=OLD.card_id AND phase='claimed') BEGIN SELECT RAISE(ABORT,'Unknown assurance process must remain fenced'); END;
    INSERT OR IGNORE INTO effect_sql_migrations(migration_id,name) VALUES(149,'NativeComponentAssuranceClaims');")
}

#[cfg(test)]
mod tests {
    #[test]
    fn replay_preserves_unknown_checkout_claim_and_allows_terminal_cleanup() -> rusqlite::Result<()>
    {
        let conn = rusqlite::Connection::open_in_memory()?;
        conn.execute_batch(
            "PRAGMA foreign_keys=ON;
            CREATE TABLE workflow_board_cards(card_id TEXT PRIMARY KEY);
            CREATE TABLE effect_sql_migrations(migration_id INTEGER PRIMARY KEY,name TEXT NOT NULL);
            INSERT INTO workflow_board_cards VALUES('card');",
        )?;
        super::apply(&conn)?;
        conn.execute_batch("INSERT INTO workflow_board_component_assurance_bindings VALUES('binding','card','bind','{}');
            INSERT INTO workflow_board_component_assurance_heads VALUES('card','binding');
            INSERT INTO workflow_board_component_assurance_claims VALUES('claim','command','card','binding','checkout','claimed','private-owner','{}');")?;
        conn.execute("INSERT INTO workflow_board_cards VALUES('other')", [])?;
        conn.execute("INSERT INTO workflow_board_component_assurance_bindings VALUES('other-binding','other','other-bind','{}')",[])?;
        assert!(conn.execute("INSERT INTO workflow_board_component_assurance_claims VALUES('other-claim','other-command','other','other-binding','checkout','claimed','other-owner','{}')",[]).is_err());
        assert!(
            conn.execute(
                "UPDATE workflow_board_component_assurance_claims SET checkout_digest='forged'",
                []
            )
            .is_err()
        );
        super::apply(&conn)?;
        let phase:String=conn.query_row("SELECT phase FROM workflow_board_component_assurance_claims WHERE checkout_digest='checkout'",[],|row|row.get(0))?;
        assert_eq!(phase, "claimed");
        assert!(
            conn.execute("DELETE FROM workflow_board_cards", [])
                .is_err()
        );
        conn.execute(
            "UPDATE workflow_board_component_assurance_claims SET phase='settled'",
            [],
        )?;
        conn.execute("DELETE FROM workflow_board_cards", [])?;
        let remaining: i64 = conn.query_row(
            "SELECT COUNT(*) FROM workflow_board_component_assurance_claims",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(remaining, 0);
        Ok(())
    }
}
