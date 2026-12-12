use super::*;

#[test]
fn exact_project_scoped_observation_reconciles_without_claiming_writer_identity() -> Result<()> {
    for uncertain in [false, true] {
        let directory = tempfile::tempdir().expect("root");
        let database = directory.path().join("journal.sqlite");
        let store = SqliteStore::open(&database).expect("journal");
        let conn = store.connection();
        let actor =
            issue_scoped_session(conn, IssueSessionInput::default().with_subject("observer"))
                .expect("human");
        let input = input("uncertain");
        let Admission::New(owned) = begin_at(
            conn,
            &input,
            &actor.subject,
            &actor.session_id,
            directory.path(),
            now(),
            "claimed",
        )?
        else {
            panic!("fresh owner")
        };
        let prior = if uncertain {
            finish(
                conn,
                &owned,
                Phase::InDoubt,
                None,
                Some("Worker result unknown"),
                "unknown",
            )?
        } else {
            owned.receipt().clone()
        };
        let observer = issue_scoped_session(
            conn,
            IssueSessionInput::default().with_subject("independent-observer"),
        )
        .expect("observer");
        let pending = unresolved(conn, "project")?;
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].canonical_root(), Some(directory.path()));
        assert_eq!(pending[0].receipt(), &prior);
        assert!(unresolved(conn, "foreign")?.is_empty());
        assert!(get_for_project(conn, "foreign", &prior.claim_id)?.is_none());
        let mut request = ReconcileInput {
            project_id: "project",
            claim_id: &prior.claim_id,
            expected_receipt_digest: &prior.receipt_digest,
            observed_commit: &input.subject.desired_commit,
            actor: &observer.subject,
            session: &observer.session_id,
            now_ms: now(),
            now: "observed",
        };
        let foreign_commit = "c".repeat(40);
        for invalid_observation in [
            "",
            input.subject.expected_old_commit.as_deref().expect("old"),
            foreign_commit.as_str(),
        ] {
            request.observed_commit = invalid_observation;
            assert!(reconcile_observed(conn, &request).is_err());
            assert!(
                current(
                    conn,
                    &input.subject.repository_digest,
                    &input.subject.target_ref
                )?
                .is_some()
            );
        }
        request.observed_commit = &input.subject.desired_commit;
        request.project_id = "foreign";
        assert!(reconcile_observed(conn, &request).is_err());
        request.project_id = "project";
        request.expected_receipt_digest = "stale";
        assert!(reconcile_observed(conn, &request).is_err());
        request.expected_receipt_digest = &prior.receipt_digest;
        let reconciled = reconcile_observed(conn, &request)?;
        assert_eq!(reconciled.phase, Phase::Reconciled);
        assert_eq!(reconciled.claimed_at, prior.claimed_at);
        assert_eq!(
            reconciled.note.as_deref(),
            Some("Observed desired target; writer unknown")
        );
        assert!(
            current(
                conn,
                &input.subject.repository_digest,
                &input.subject.target_ref
            )?
            .is_none()
        );
        assert!(unresolved(conn, "project")?.is_empty());
        assert!(reconcile_observed(conn, &request).is_err());
        assert_retained_history(conn, &owned, &prior, &reconciled, &input, &actor)?;
        drop(store);
        assert_cold_reconciled(&database, directory.path(), &reconciled)?;
    }
    Ok(())
}

fn assert_cold_reconciled(
    database: &std::path::Path,
    root: &std::path::Path,
    reconciled: &Receipt,
) -> Result<()> {
    let cold = SqliteStore::open(database).expect("cold reconciliation");
    assert_eq!(
        recently_reconciled(cold.connection(), "project")?,
        vec![reconciled.clone()]
    );
    let history = pending_for_project(cold.connection(), "project", &reconciled.claim_id)?
        .expect("terminal private scope");
    assert_eq!(history.receipt(), reconciled);
    assert_eq!(history.canonical_root(), Some(root));
    Ok(())
}

#[test]
fn unresolved_lookup_is_bounded_and_missing_private_root_or_revocation_cannot_release_fence()
-> Result<()> {
    let store = SqliteStore::open_in_memory().expect("journal");
    let conn = store.connection();
    let actor = issue_scoped_session(conn, IssueSessionInput::default().with_subject("observer"))
        .expect("human");
    for index in 0..22 {
        let mut input = input(&format!("bounded-{index}"));
        input.subject.repository_digest =
            super::super::super::compute_prefixed_sha256(format!("repository-{index}").as_bytes());
        claim(conn, &input, &actor)?;
    }
    let rows = unresolved(conn, "project")?;
    assert_eq!(rows.len(), 21);
    let receipt = rows[0].receipt();
    assert!(rows[0].canonical_root().is_none());
    let request = ReconcileInput {
        project_id: "project",
        claim_id: &receipt.claim_id,
        expected_receipt_digest: &receipt.receipt_digest,
        observed_commit: &receipt.subject.desired_commit,
        actor: &actor.subject,
        session: &actor.session_id,
        now_ms: now(),
        now: "now",
    };
    assert!(reconcile_observed(conn, &request).is_err());
    assert!(revoke_session(conn, &actor.session_id).expect("revoke"));
    assert!(reconcile_observed(conn, &request).is_err());
    assert_eq!(unresolved(conn, "project")?.len(), 21);
    Ok(())
}

fn assert_retained_history(
    conn: &Connection,
    owned: &Claim,
    prior: &Receipt,
    reconciled: &Receipt,
    input: &Input,
    actor: &crate::auth_mutations::IssuedSession,
) -> Result<()> {
    assert!(
        finish(
            conn,
            owned,
            Phase::Advanced,
            Some(&input.subject.desired_commit),
            None,
            "later"
        )
        .is_err()
    );
    let raw: String = conn.query_row(
        "SELECT prior_receipt_json FROM product_integration_ref_reconciliations WHERE claim_id=?1",
        [&prior.claim_id],
        |r| r.get(0),
    )?;
    assert_eq!(&serde_json::from_str::<Receipt>(&raw)?, prior);
    assert!(
        conn.execute("DELETE FROM product_integration_ref_reconciliations", [])
            .is_err()
    );
    assert!(
        conn.execute(
            "UPDATE product_integration_ref_reconciliations SET record_json='{}'",
            []
        )
        .is_err()
    );
    let public = serde_json::to_value(reconciled)?;
    assert!(public.get("rootPath").is_none() && public.get("ownerToken").is_none());
    assert_eq!(
        replay(conn, input, &actor.subject, &actor.session_id, now())?,
        Some(reconciled.clone())
    );
    assert_eq!(
        recently_reconciled(conn, "project")?,
        vec![reconciled.clone()]
    );
    assert_eq!(
        recently_reconciled(conn, "foreign")?,
        [] as [legion_contracts::workflow_board::ProductIntegrationRefReceipt; 0]
    );
    Ok(())
}

#[test]
fn recent_receipts_follow_reconciliation_order_instead_of_original_claim_order() -> Result<()> {
    let directory = tempfile::tempdir().expect("private root");
    let store = SqliteStore::open_in_memory().expect("journal");
    let conn = store.connection();
    let actor = issue_scoped_session(conn, IssueSessionInput::default().with_subject("observer"))
        .expect("human");
    let mut claims = Vec::new();
    for index in 0..2 {
        let mut input = input(&format!("order-{index}"));
        input.subject.repository_digest =
            super::super::super::compute_prefixed_sha256(format!("repository-{index}").as_bytes());
        let Admission::New(claim) = begin_at(
            conn,
            &input,
            &actor.subject,
            &actor.session_id,
            directory.path(),
            now(),
            "claim",
        )?
        else {
            panic!("fresh claim")
        };
        claims.push(claim);
    }
    for claim in claims.iter().rev() {
        reconcile_observed(
            conn,
            &ReconcileInput {
                project_id: "project",
                claim_id: &claim.receipt().claim_id,
                expected_receipt_digest: &claim.receipt().receipt_digest,
                observed_commit: &claim.receipt().subject.desired_commit,
                actor: &actor.subject,
                session: &actor.session_id,
                now_ms: now(),
                now: "reconciled",
            },
        )?;
    }
    assert_eq!(
        recently_reconciled(conn, "project")?
            .iter()
            .map(|r| r.claim_id.as_str())
            .collect::<Vec<_>>(),
        claims
            .iter()
            .map(|c| c.receipt().claim_id.as_str())
            .collect::<Vec<_>>()
    );
    Ok(())
}
