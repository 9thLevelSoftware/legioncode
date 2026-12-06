use super::*;
use crate::sqlite::SqliteStore;
const NOW: &str = "2026-11-29T00:00:00Z";
type TestResult = std::result::Result<(), Box<dyn std::error::Error>>;
fn subject() -> Subject {
    let h = |s: &str| token_digest(s);
    Subject {
        project_id: "project".into(),
        card_id: "card".into(),
        check_id: "check".into(),
        receipt_id: "receipt".into(),
        checkout_digest: h("checkout"),
        card_revision: 3,
        plan_approval_id: Some("approval".into()),
        plan_digest: Some(h("plan")),
        spec_digest: Some(h("spec")),
        argv_digest: h("argv"),
        source_snapshot_digest: h("snapshot"),
        source_inputs_digest: h("inputs"),
        runner_digest: h("runner"),
    }
}
fn owned(value: Admission) -> std::result::Result<Claim, Box<dyn std::error::Error>> {
    match value {
        Admission::New(c) => Ok(c),
        Admission::Replay(_) => Err("expected new owner".into()),
    }
}
#[test]
fn exact_checkout_has_one_unsettled_owner() -> TestResult {
    let db = SqliteStore::open_in_memory()?;
    let conn = db.connection();
    let input = subject();
    let _owner = owned(claim(conn, "first", &input, "epoch", NOW)?)?;
    let mut other = input.clone();
    other.receipt_id = "other-receipt".into();
    other.card_id = "other-card".into();
    assert!(
        claim(conn, "second", &other, "epoch", NOW).is_err(),
        "a second exact-checkout claim must fail"
    );
    assert!(has_claim_for_checkout(conn, &input.checkout_digest)?);
    Ok(())
}

#[test]
fn owner_replay_and_settlement_are_exact_and_do_not_restore_capability() -> TestResult {
    let db = SqliteStore::open_in_memory()?;
    let c = db.connection();
    let input = subject();
    let owner = owned(claim(c, "owned", &input, "original-epoch", NOW)?)?;
    let snapshot = owner.record().clone();
    assert!(
        matches!(claim(c,"owned",&input,"original-epoch",NOW)?,Admission::Replay(r) if r==snapshot)
    );
    assert!(claim(c, "owned", &input, "new-host", NOW).is_err());
    let mut changed = input.clone();
    changed.source_inputs_digest = token_digest("changed");
    assert!(claim(c, "owned", &changed, "original-epoch", NOW).is_err());
    let forged = Claim {
        record: snapshot.clone(),
        owner_token: "forged".into(),
    };
    assert!(settle(c, &forged, EndState::Ended, "Observed end", NOW).is_err());
    assert!(require_ended_owner(c, &forged).is_err());
    assert!(require_ended_owner(c, &owner).is_err());
    let altered = Claim {
        record: Record {
            subject: changed,
            ..snapshot.clone()
        },
        owner_token: owner.owner_token.clone(),
    };
    assert!(settle(c, &altered, EndState::Ended, "Observed end", NOW).is_err());
    assert_eq!(read(c, "owned")?, Some(snapshot));
    assert!(
        c.execute(
            "DELETE FROM workflow_board_planned_check_claims WHERE claim_id='owned'",
            []
        )
        .is_err()
    );
    let terminal = settle(c, &owner, EndState::Ended, "Observed end", NOW)?;
    assert_eq!(require_ended_owner(c, &owner)?, terminal);
    assert_eq!(
        settle(c, &owner, EndState::Ended, "Observed end", NOW)?,
        terminal
    );
    assert!(settle(c, &owner, EndState::NeverStarted, "Observed end", NOW).is_err());
    assert!(
        matches!(claim(c,"owned",&input,"original-epoch",NOW)?,Admission::Replay(r) if r==terminal)
    );
    assert!(!has_claim_for_checkout(c, &input.checkout_digest)?);
    let mut fresh = input;
    fresh.receipt_id = "fresh-receipt".into();
    let next = owned(claim(c, "next", &fresh, "original-epoch", NOW)?)?;
    settle(
        c,
        &next,
        EndState::NeverStarted,
        "Spawn was never attempted",
        NOW,
    )?;
    assert!(require_ended_owner(c, &next).is_err());
    assert!(
        require_ended_owner(c, &owner).is_err(),
        "an intervening checkout claim must invalidate delayed new output evidence"
    );
    Ok(())
}
#[test]
fn strict_read_and_failed_settlement_cas_keep_checkout_quarantined() -> TestResult {
    let db = SqliteStore::open_in_memory()?;
    let c = db.connection();
    let input = subject();
    let owner = owned(claim(c, "owned", &input, "epoch", NOW)?)?;
    c.execute_batch("CREATE TRIGGER test_refuse_settle BEFORE UPDATE OF phase ON workflow_board_planned_check_claims BEGIN SELECT RAISE(IGNORE); END;")?;
    assert!(settle(c, &owner, EndState::Ended, "Observed end", NOW).is_err());
    assert_eq!(read(c, "owned")?, Some(owner.record().clone()));
    assert!(has_claim_for_checkout(c, &input.checkout_digest)?);
    c.execute_batch("DROP TRIGGER test_refuse_settle;")?;
    c.execute(
        "UPDATE workflow_board_planned_check_claims SET record_json='{}' WHERE claim_id='owned'",
        [],
    )?;
    assert!(read(c, "owned").is_err());
    assert!(settle(c, &owner, EndState::Ended, "Observed end", NOW).is_err());
    assert!(has_claim_for_checkout(c, &input.checkout_digest)?);
    assert!(has_claim_for_checkout(c, "not-a-digest").is_err());
    Ok(())
}
#[test]
fn concurrent_connections_and_cold_reopen_preserve_single_checkout_claim() -> TestResult {
    use std::sync::{Arc, Barrier};
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("claims.sqlite");
    drop(SqliteStore::open(&path)?);
    let barrier = Arc::new(Barrier::new(3));
    let handles = (0..2)
        .map(|index| {
            let path = path.clone();
            let barrier = Arc::clone(&barrier);
            std::thread::spawn(move || {
                let c = Connection::open(path).expect("isolated database");
                c.busy_timeout(std::time::Duration::from_secs(5))
                    .expect("SQLite busy timeout");
                let mut input = subject();
                input.receipt_id = format!("receipt-{index}");
                barrier.wait();
                matches!(
                    claim(&c, &format!("claim-{index}"), &input, "epoch", NOW),
                    Ok(Admission::New(_))
                )
            })
        })
        .collect::<Vec<_>>();
    barrier.wait();
    let won = handles
        .into_iter()
        .map(|thread| thread.join().expect("claim worker"))
        .filter(|won| *won)
        .count();
    assert_eq!(won, 1);
    let cold = SqliteStore::open(&path)?;
    assert!(has_claim_for_checkout(
        cold.connection(),
        &subject().checkout_digest
    )?);
    let count: i64 = cold.connection().query_row(
        "SELECT COUNT(*) FROM workflow_board_planned_check_claims",
        [],
        |r| r.get(0),
    )?;
    assert_eq!(count, 1);
    let mut isolated = subject();
    isolated.checkout_digest = token_digest("physically-isolated-checkout");
    isolated.receipt_id = "isolated-receipt".into();
    let _owner = owned(claim(
        cold.connection(),
        "isolated",
        &isolated,
        "new-host",
        NOW,
    )?)?;
    assert!(has_claim_for_checkout(
        cold.connection(),
        &subject().checkout_digest
    )?);
    Ok(())
}

#[test]
fn rejected_shapes_and_receipt_reuse_make_no_partial_claim_or_settlement() -> TestResult {
    let db = SqliteStore::open_in_memory()?;
    let c = db.connection();
    let input = subject();
    let mut malformed = input.clone();
    malformed.checkout_digest = "sha256:ABC".into();
    assert!(claim(c, "bad", &malformed, "epoch", NOW).is_err());
    assert!(read(c, "bad")?.is_none());
    let owner = owned(claim(c, "owned", &input, "epoch", NOW)?)?;
    let mut unrelated = input.clone();
    unrelated.checkout_digest = token_digest("other");
    assert!(claim(c, "reused-receipt", &unrelated, "epoch", NOW).is_err());
    assert!(!has_claim_for_checkout(c, &unrelated.checkout_digest)?);
    assert!(
        settle(
            c,
            &owner,
            EndState::Ended,
            "Observed end",
            "2026-11-28T00:00:00Z"
        )
        .is_err()
    );
    assert_eq!(read(c, "owned")?, Some(owner.record().clone()));
    let mut forged = owner.record().clone();
    forged.subject.argv_digest = token_digest("different argv");
    c.execute(
        "UPDATE workflow_board_planned_check_claims SET record_json=?1 WHERE claim_id='owned'",
        [encode(&forged)?],
    )?;
    assert!(read(c, "owned").is_err());
    assert!(has_claim_for_checkout(c, &input.checkout_digest)?);
    Ok(())
}

#[test]
fn absent_legacy_approval_and_artifact_digests_remain_absent_and_exact() -> TestResult {
    let db = SqliteStore::open_in_memory()?;
    let c = db.connection();
    let mut input = subject();
    input.plan_approval_id = None;
    input.plan_digest = None;
    input.spec_digest = None;
    let owner = owned(claim(c, "legacy", &input, "epoch", NOW)?)?;
    let stored = read(c, "legacy")?.ok_or("legacy claim")?;
    assert_eq!(stored.subject, input);
    let json: serde_json::Value = serde_json::from_str(&encode(&stored)?)?;
    assert!(json["subject"]["plan_approval_id"].is_null());
    assert!(json["subject"]["plan_digest"].is_null());
    assert!(json["subject"]["spec_digest"].is_null());
    let mut invented = input.clone();
    invented.plan_digest = Some(token_digest("invented"));
    assert!(claim(c, "legacy", &invented, "epoch", NOW).is_err());
    settle(
        c,
        &owner,
        EndState::Ended,
        "Original native process ended",
        NOW,
    )?;
    let mut invalid = input;
    invalid.plan_approval_id = Some(String::new());
    invalid.receipt_id = "invalid".into();
    assert!(claim(c, "invalid", &invalid, "epoch", NOW).is_err());
    invalid.plan_approval_id = None;
    invalid.plan_digest = Some("not-a-hash".into());
    assert!(claim(c, "invalid", &invalid, "epoch", NOW).is_err());
    Ok(())
}
