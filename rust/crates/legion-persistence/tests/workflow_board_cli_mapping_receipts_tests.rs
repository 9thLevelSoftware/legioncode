use legion_persistence::{
    sqlite::SqliteStore,
    workflow_board_repo::{
        CreateCardInput,
        cli_adoption_receipts::{self as receipts, Phase, RecordInput},
        create_card,
        decision_delegation::DecisionPrincipal,
    },
};
use rusqlite::{Connection, params};
use serde_json::json;
type TestResult = Result<(), Box<dyn std::error::Error>>;
const NOW: &str = "2026-11-24T00:00:00Z";
fn digest(c: char) -> String {
    format!("sha256:{}", c.to_string().repeat(64))
}
fn seed_card(conn: &Connection, card_id: &str) -> TestResult {
    create_card(
        conn,
        &CreateCardInput {
            card_id,
            revision_id: Box::leak(format!("rev-{card_id}-1").into_boxed_str()),
            project_id: "proj-1",
            title: "M2 Feature",
            brief: "Initial brief",
            intake_goal: None,
            brief_path: None,
            brief_digest: None,
            input_paths_json: None,
            source_type: "idea",
            assistance_mode: "guided",
            workspace_strategy_json: "{\"type\":\"root\"}",
            worktree_path: None,
            branch: None,
            model_selection_json: None,
            runtime_mode: None,
            interaction_mode: None,
            spec_json: "{\"acceptanceCriteria\":[{\"id\":\"AC-01\",\"text\":\"Persists\"}]}",
            spec_digest: Some("sha256:spec-1"),
            wireframes_digest: None,
        },
        "2026-11-24T00:00:00Z",
    )?;
    Ok(())
}

fn setup(conn: &Connection) -> TestResult {
    seed_card(conn, "mapping-card")?;
    conn.execute_batch("INSERT INTO projection_projects(project_id,title,workspace_root,scripts_json,created_at,updated_at) VALUES('proj-1','Project','/tmp/mapping','[]','2026-11-24T00:00:00Z','2026-11-24T00:00:00Z');
    INSERT INTO auth_sessions(session_id,subject,scopes,method,issued_at,expires_at) VALUES('mapping-human','owner','[\"orchestration:operate\"]','browser','2026-11-24T00:00:00Z','2026-11-25T00:00:00Z');")?;
    conn.execute(
        "UPDATE workflow_board_cards SET spec_digest=?1 WHERE card_id='mapping-card'",
        [digest('a')],
    )?;
    let provenance = json!({"adoption":{"schemaVersion":"legioncode-cli-adoption/v1","sourceDigest":digest('b'),"preparationProposalDigest":digest('c'),"preparationSource":{"path":"prep.json","digest":digest('d'),"schemaVersion":"legion-cli-workflow-preparation/v1","assessmentSchemaVersion":"legion-cli-workflow-assessment/v1","policyVersion":2,"specId":"source","inputFingerprint":"fingerprint"},"artifactIdentityRule":"exact","adoptedBy":"owner","adoptedAt":NOW,"authorityDigest":digest('e'),"blockers":[{"field":"preparation","code":"pending","message":"Mapping pending"}]}});
    conn.execute("INSERT INTO workflow_board_cli_imports(card_id,project_id,source_cli_spec_id,source_cli_dir,source_digest,last_imported_revision,import_provenance_json,imported_at,last_synced_at) VALUES('mapping-card','proj-1','source','/tmp/cli',?1,1,?2,?3,?3)",params![digest('b'),provenance.to_string(),NOW])?;
    Ok(())
}
fn input() -> RecordInput {
    RecordInput {
        receipt_id: "spec-1".into(),
        card_id: "mapping-card".into(),
        expected_revision: 1,
        phase: Phase::Spec,
        source_digest: digest('b'),
        proposal_digest: digest('c'),
        subject_digest: digest('a'),
        predecessor_receipt_id: None,
        spec_receipt_id: None,
        mapping_evidence: json!({"sourceObligations":"unvalidated draft"}),
    }
}
fn record(conn: &Connection, input: &RecordInput) -> receipts::Receipt {
    receipts::record(
        conn,
        input,
        DecisionPrincipal {
            subject: "owner",
            session: "mapping-human",
        },
        NOW,
    )
    .expect("valid draft receipt")
}
#[test]
fn staged_mapping_drafts_preserve_exact_immutable_subjects_without_lifting_gates() -> TestResult {
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    setup(conn)?;
    assert!(receipts::require_current(conn, "mapping-card", Phase::Spec).is_err());
    let first = record(conn, &input());
    assert_eq!(
        receipts::require_current(conn, "mapping-card", Phase::Spec)?,
        first
    );
    assert_eq!(first.recorded_by, "owner");
    assert!(
        conn.execute(
            "UPDATE workflow_board_cli_mapping_receipts SET record_json='{}'",
            []
        )
        .is_err()
    );
    assert!(
        legion_persistence::workflow_board_repo::cli_adoption::require_mapped(conn, "mapping-card")
            .is_err()
    );
    let mut next = input();
    next.receipt_id = "spec-2".into();
    assert!(
        receipts::record(
            conn,
            &next,
            DecisionPrincipal {
                subject: "owner",
                session: "mapping-human"
            },
            NOW
        )
        .is_err()
    );
    next.predecessor_receipt_id = Some(first.input.receipt_id.clone());
    let second = record(conn, &next);
    assert_eq!(receipts::get(conn, "spec-1")?, Some(first));
    assert_eq!(
        receipts::require_current(conn, "mapping-card", Phase::Spec)?,
        second
    );
    assert_negative_mutations(conn, &next)?;
    assert_plan_binding(conn, &next)?;
    conn.execute("INSERT INTO workflow_board_cli_mapping_receipts VALUES('malformed','mapping-card','plan','{}')",[])?;
    conn.execute(
        "UPDATE workflow_board_cli_mapping_heads SET receipt_id='malformed' WHERE phase='plan'",
        [],
    )?;
    assert!(receipts::require_current(conn, "mapping-card", Phase::Plan).is_err());
    assert!(receipts::get(conn, "malformed").is_err());
    Ok(())
}
fn assert_negative_mutations(conn: &Connection, previous: &RecordInput) -> TestResult {
    let mut next = previous.clone();
    next.receipt_id = "spec-3".into();
    next.predecessor_receipt_id = Some(previous.receipt_id.clone());
    for failure in [
        "source",
        "proposal",
        "subject",
        "revision",
        "evidence",
        "foreign-spec",
    ] {
        let mut bad = next.clone();
        match failure {
            "source" => bad.source_digest = digest('f'),
            "proposal" => bad.proposal_digest = digest('f'),
            "subject" => bad.subject_digest = digest('f'),
            "revision" => bad.expected_revision = 2,
            "evidence" => bad.mapping_evidence = json!({}),
            _ => bad.spec_receipt_id = Some("foreign".into()),
        }
        assert!(
            receipts::record(
                conn,
                &bad,
                DecisionPrincipal {
                    subject: "owner",
                    session: "mapping-human"
                },
                NOW
            )
            .is_err(),
            "{failure}"
        );
    }
    conn.execute(
        "UPDATE auth_sessions SET scopes='[]' WHERE session_id='mapping-human'",
        [],
    )?;
    assert!(
        receipts::record(
            conn,
            &next,
            DecisionPrincipal {
                subject: "owner",
                session: "mapping-human"
            },
            NOW
        )
        .is_err()
    );
    conn.execute("UPDATE auth_sessions SET scopes='[\"orchestration:operate\"]' WHERE session_id='mapping-human'",[])?;
    conn.execute(
        "UPDATE workflow_board_cards SET revision=2 WHERE card_id='mapping-card'",
        [],
    )?;
    assert!(receipts::require_current(conn, "mapping-card", Phase::Spec).is_err());
    conn.execute(
        "UPDATE workflow_board_cards SET revision=1 WHERE card_id='mapping-card'",
        [],
    )?;
    Ok(())
}
fn assert_plan_binding(conn: &Connection, spec: &RecordInput) -> TestResult {
    conn.execute("UPDATE workflow_board_cards SET stage='plan',revision=2,plan_digest=?1 WHERE card_id='mapping-card'",[digest('f')])?;
    let mut plan = input();
    plan.receipt_id = "plan-1".into();
    plan.phase = Phase::Plan;
    plan.expected_revision = 2;
    plan.subject_digest = digest('f');
    plan.spec_receipt_id = Some(spec.receipt_id.clone());
    assert!(
        receipts::record(
            conn,
            &plan,
            DecisionPrincipal {
                subject: "owner",
                session: "mapping-human"
            },
            NOW
        )
        .is_err()
    );
    conn.execute("INSERT INTO workflow_board_approvals(id,card_id,gate,status,revision,artifact_digest,spec_digest,approved_by,approved_at) VALUES('spec-approval','mapping-card','spec','valid',2,?1,?1,'owner',?2)",params![digest('a'),NOW])?;
    let saved = record(conn, &plan);
    assert!(saved.spec_receipt_digest.is_some());
    assert_eq!(
        receipts::require_current(conn, "mapping-card", Phase::Plan)?,
        saved
    );
    conn.execute(
        "UPDATE workflow_board_approvals SET status='stale' WHERE id='spec-approval'",
        [],
    )?;
    assert!(receipts::require_current(conn, "mapping-card", Phase::Plan).is_err());
    conn.execute(
        "UPDATE workflow_board_approvals SET status='valid' WHERE id='spec-approval'",
        [],
    )?;
    conn.execute(
        "UPDATE workflow_board_cli_mapping_heads SET receipt_id='plan-1' WHERE phase='spec'",
        [],
    )?;
    assert!(receipts::require_current(conn, "mapping-card", Phase::Plan).is_err());
    Ok(())
}
