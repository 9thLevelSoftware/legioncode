#[path = "../src/sqlite/migrations_v152.rs"]
mod migration;
#[path = "workflow_board_m3_support/ship_helpers.rs"]
mod ship_helpers;
#[path = "workflow_board_m3_support/mod.rs"]
mod support;
use legion_persistence::{
    sqlite::SqliteStore,
    workflow_board_repo::{
        self as repo, RecordReviewRunInput, ResolveFindingInput, ReviewFindingInput,
        UpsertStageRunInput,
    },
};
const CARD: &str = "strict-remediation";
const NOW: &str = "2026-11-29T00:00:00Z";
type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn migration_preserves_native_live_obligations_without_promoting_history() -> TestResult {
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    let revision = support::setup_approved_execute_card(conn, CARD)?;
    let snapshot = format!("sha256:{}", "a".repeat(64));
    let revision =
        ship_helpers::complete_default_tasks_and_check(conn, CARD, revision, &snapshot, NOW)?;
    let findings: Vec<_> = [
        "fix", "open", "dismiss", "risk", "unclear", "imported", "history",
    ]
    .into_iter()
    .map(|id| ReviewFindingInput {
        id,
        severity: "major",
        criterion_id: Some("AC-01"),
        file_path: None,
        line: None,
        message: "Existing native finding",
    })
    .collect();
    record_native_review(conn, "migration-native", revision, &snapshot, &findings)?;
    conn.execute_batch("DELETE FROM workflow_board_review_remediation_obligations;
        DELETE FROM workflow_board_review_remediation_review_subjects;
        UPDATE workflow_board_review_findings SET status='resolved',disposition='fix' WHERE id='fix';
        UPDATE workflow_board_review_findings SET status='resolved',disposition='dismiss',resolution_note='Exact existing reason' WHERE id='dismiss';
        UPDATE workflow_board_review_findings SET status='resolved',disposition='accept_risk',resolution_note='Exact existing reason' WHERE id='risk';
        UPDATE workflow_board_review_findings SET status='historical' WHERE id='history';")?;
    // Separate imported and unbound source receipts exercise the migration's provenance boundary.
    conn.execute("INSERT INTO workflow_board_review_runs(id,card_id,card_revision,stage_run_id,thread_id,snapshot_digest,status,verdict,summary,created_at,completed_at,updated_at,source_capture_required) SELECT 'imported-review',card_id,card_revision,stage_run_id,thread_id,snapshot_digest,status,verdict,summary,created_at,completed_at,updated_at,0 FROM workflow_board_review_runs WHERE id='migration-native'", [])?;
    conn.execute("UPDATE workflow_board_review_findings SET review_run_id='imported-review' WHERE id='imported'",[])?;
    migration::apply(conn)?;
    let rows:Vec<(String,String)>=conn.prepare("SELECT finding_id,record_json FROM workflow_board_review_remediation_obligations ORDER BY finding_id")?
        .query_map([],|r|Ok((r.get(0)?,r.get(1)?)))?.collect::<Result<_,_>>()?;
    assert_eq!(
        rows.iter().map(|r| r.0.as_str()).collect::<Vec<_>>(),
        vec!["fix", "open", "unclear"]
    );
    for (_, raw) in rows {
        let origin: serde_json::Value = serde_json::from_str(&raw)?;
        assert!(origin["specDigest"].is_null());
        assert!(origin["planDigest"].is_null());
        assert!(
            origin["recoveryReason"]
                .as_str()
                .is_some_and(|v| !v.is_empty())
        );
    }
    assert_eq!(
        conn.query_row(
            "SELECT count(*) FROM workflow_board_review_remediation_qualifications",
            [],
            |r| r.get::<_, u64>(0)
        )?,
        0
    );
    assert_eq!(
        conn.query_row(
            "SELECT count(*) FROM workflow_board_review_remediation_review_subjects",
            [],
            |r| r.get::<_, u64>(0)
        )?,
        0
    );
    Ok(())
}

#[test]
fn strict_native_fix_obligation_cannot_disappear_in_a_new_passing_review() -> TestResult {
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    let revision = support::setup_approved_execute_card(conn, CARD)?;
    let snapshot = format!("sha256:{}", "a".repeat(64));
    let revision =
        ship_helpers::complete_default_tasks_and_check(conn, CARD, revision, &snapshot, NOW)?;
    let findings = [ReviewFindingInput {
        id: "stable-finding",
        severity: "major",
        criterion_id: Some("AC-01"),
        file_path: Some("src/a.rs"),
        line: Some(1),
        message: "Current source requires a real repair",
    }];
    let first = record_native_review(conn, "review-a", revision, &snapshot, &findings)?;
    let fix = repo::resolve_finding(
        conn,
        &ResolveFindingInput {
            card_id: CARD,
            revision_id: "fix-intent",
            expected_revision: first.planning.card_detail.card.revision,
            review_id: Some("review-a"),
            finding_id: "stable-finding",
            disposition: "fix",
            reason: Some("Repair then reverify"),
            resolved_by: "human",
        },
        NOW,
    )?;
    let second = record_native_review(
        conn,
        "review-b",
        fix.planning.card_detail.card.revision,
        &snapshot,
        &[],
    )?;
    assert!(
        second
            .review_findings
            .iter()
            .any(|finding| finding.id == "stable-finding"),
        "stable finding history is retained"
    );
    let blockers = repo::compute_ship_blockers(conn, CARD)?;
    assert!(
        blockers
            .iter()
            .any(|blocker| blocker.kind == "review_unresolved"
                && blocker.target_id.as_deref() == Some("stable-finding")),
        "A new pass with unchanged accepted scope and source cannot implicitly declare the original finding fixed: {blockers:?}"
    );
    verify_deliberate_qualification(conn)?;
    Ok(())
}

fn verify_deliberate_qualification(conn: &rusqlite::Connection) -> TestResult {
    use legion_contracts::workflow_board::{
        WorkflowBoardQualifyReviewFindingInput,
        WorkflowBoardReviewRemediationDisposition as Disposition,
    };
    use repo::{decision_delegation::DecisionPrincipal, review_remediation as remediation};
    let actor = legion_persistence::auth_mutations::issue_scoped_session(
        conn,
        legion_persistence::auth_mutations::IssueSessionInput::default()
            .with_subject("review-owner"),
    )?;
    let principal = DecisionPrincipal {
        subject: &actor.subject,
        session: &actor.session_id,
    };
    let source = format!("sha256:{}", "b".repeat(64));
    let snapshot = format!("sha256:{}", "a".repeat(64));
    let current = repo::get_card_detail(conn, CARD)?.card;
    let before = remediation::snapshot(conn, &current, &source, &snapshot)?;
    let mut input: WorkflowBoardQualifyReviewFindingInput = serde_json::from_value(
        serde_json::json!({
        "projectId":current.project_id,"cardId":CARD,"expectedRevision":before.card_revision,"commandId":"dismiss-exact",
        "expectedSubjectDigest":before.subject_digest,"findingId":"stable-finding","disposition":"dismiss",
        "reason":"Operator explicitly confirms this concern is outside accepted behavior","scope":"Current AC-01 and exact approved source",
        "owner":null,"verificationReviewId":null,"checkReceiptIds":[]}),
    )?;
    let now = i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_millis(),
    )?;
    assert!(
        remediation::qualify(
            conn,
            &input,
            DecisionPrincipal {
                subject: principal.subject,
                session: "revoked-or-forged"
            },
            &source,
            &snapshot,
            now,
            NOW
        )
        .is_err()
    );
    let mut no_proof = input.clone();
    no_proof.command_id = "fixed-without-proof".into();
    no_proof.disposition = Disposition::Fixed;
    assert!(
        remediation::qualify(conn, &no_proof, principal, &source, &snapshot, now, NOW).is_err()
    );
    let qualified = remediation::qualify(conn, &input, principal, &source, &snapshot, now, NOW)?;
    assert_eq!(qualified.snapshot.obligations[0].status, "qualified");
    assert!(
        !repo::compute_ship_blockers(conn, CARD)?
            .iter()
            .any(|b| b.target_id.as_deref() == Some("stable-finding"))
    );
    let replay = remediation::qualify(conn, &input, principal, &source, &snapshot, now, NOW)?;
    assert_eq!(qualified.qualification_id, replay.qualification_id);
    assert_eq!(qualified.qualification_digest, replay.qualification_digest);
    input.scope = "Different scope under reused command".into();
    assert!(remediation::qualify(conn, &input, principal, &source, &snapshot, now, NOW).is_err());
    remediation::invalidate_source(conn, CARD, Some(&format!("sha256:{}", "c".repeat(64))))?;
    let current = repo::get_card_detail(conn, CARD)?.card;
    let stale = remediation::snapshot(conn, &current, &source, &snapshot)?;
    assert_ne!(
        stale.obligations[0].status, "qualified",
        "restored bytes cannot revive observed stale qualification"
    );
    input.command_id = "defer-with-owner".into();
    input.expected_revision = stale.card_revision;
    input.expected_subject_digest = stale.subject_digest;
    input.disposition = Disposition::Defer;
    input.scope = "Visible tracked follow-up for current AC-01".into();
    assert!(remediation::qualify(conn, &input, principal, &source, &snapshot, now, NOW).is_err());
    input.owner = Some("human-owner".into());
    let deferred = remediation::qualify(conn, &input, principal, &source, &snapshot, now, NOW)?;
    assert_ne!(deferred.snapshot.obligations[0].status, "qualified");
    assert!(
        repo::compute_ship_blockers(conn, CARD)?
            .iter()
            .any(|b| b.target_id.as_deref() == Some("stable-finding"))
    );
    Ok(())
}
fn record_native_review(
    conn: &rusqlite::Connection,
    id: &str,
    revision: i64,
    snapshot: &str,
    findings: &[ReviewFindingInput<'_>],
) -> Result<repo::CardExecutionDetail, Box<dyn std::error::Error>> {
    repo::upsert_or_get_stage_run_by_launch_key(
        conn,
        &UpsertStageRunInput {
            id,
            card_id: CARD,
            stage: "review",
            task_id: None,
            attempt: 1,
            stable_launch_key: id,
            card_revision: revision,
            provider_instance_id: "devReplay",
            model: "dev-replay",
            model_options_json: None,
            runtime_mode: "full-access",
            interaction_mode: "default",
            workspace_strategy_json: r#"{"type":"root"}"#,
            worktree_path: None,
            branch: None,
            brief_digest: None,
        },
        NOW,
    )?;
    repo::link_stage_run_thread(
        conn,
        &repo::LinkStageRunThreadInput {
            id,
            status: "completed",
            thread_id: Some(id),
            workflow_run_id: None,
            worktree_path: None,
            branch: None,
            last_error: None,
            ended_at: Some(NOW),
        },
        NOW,
    )?;
    repo::review_source_captures::record_review_source_capture(
        conn,
        id,
        &format!("sha256:{}", "b".repeat(64)),
        snapshot,
        NOW,
    )?;
    Ok(repo::record_review_run(
        conn,
        &RecordReviewRunInput {
            card_id: CARD,
            revision_id: &format!("revision-{id}"),
            review_id: id,
            expected_revision: revision,
            stage_run_id: Some(id),
            thread_id: Some(id),
            snapshot_digest: Some(snapshot),
            verdict: if findings.is_empty() {
                "pass"
            } else {
                "findings"
            },
            summary: Some("Controlled native review"),
            findings,
        },
        NOW,
    )?)
}
