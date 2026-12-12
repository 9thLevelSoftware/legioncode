use super::*;

#[test]
fn newly_governed_unlinked_intent_change_also_requires_product_authority() -> R {
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    let revision = setup_approved_execute_card(conn, "change")?;
    conn.execute(
        "UPDATE workflow_board_cards SET system_design_required=1 WHERE card_id='change'",
        [],
    )?;
    let error = propose_amendment(conn, &amendment(revision, "spec", "intentChange"), NOW)
        .expect_err("governed unlinked cards require Product authority");
    assert!(
        error.to_string().to_ascii_lowercase().contains("product"),
        "{error}"
    );
    assert_eq!(
        conn.query_row(
            "SELECT revision FROM workflow_board_cards WHERE card_id='change'",
            [],
            |row| row.get::<_, i64>(0)
        )?,
        revision
    );
    assert_eq!(
        conn.query_row(
            "SELECT COUNT(*) FROM workflow_board_amendments WHERE card_id='change'",
            [],
            |row| row.get::<_, u64>(0)
        )?,
        0
    );
    Ok(())
}
