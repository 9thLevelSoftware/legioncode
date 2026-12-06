#[path = "workflow_board_m3_support/mod.rs"]
mod support;
use legion_persistence::{
    SqliteStore,
    workflow_board_repo::{RecordManualAcceptanceInput, record_manual_acceptance},
};
use serde_json::json;
type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn explicit_manual_procedure_requires_exact_actual_observation() -> TestResult {
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    let revision = support::setup_approved_execute_card(conn, "strict")?;
    conn.execute(
        "UPDATE workflow_board_cards SET product_snapshot_digest='snapshot' WHERE card_id='strict'",
        [],
    )?;
    let procedure = json!({"id":"manual-reload","procedure":"Open saved session, restart, and reopen it.","expectedObservation":{"kind":"observation","text":"The same signed-in user and session are shown."},"phase":"preDelivery","boundary":"real","fixtures":[]});
    conn.execute("UPDATE workflow_board_ac_evidence SET acceptance_procedure_json=?1,procedure_digest='procedure-v1' WHERE card_id='strict' AND criterion_id='AC-02'",[procedure.to_string()])?;
    let mut input = RecordManualAcceptanceInput {
        expected_procedure_digest: None,
        boundary: None,
        applicability_observation: None,
        card_id: "strict",
        revision_id: "observation",
        expected_revision: revision,
        criterion_id: "AC-02",
        verdict: "pass",
        note: None,
        evidence_ref: None,
        evidence_digest: None,
        expected_product_snapshot_digest: Some("snapshot"),
        observed_by: "human",
    };
    assert!(
        record_manual_acceptance(conn, &input, "now").is_err(),
        "a strict procedure cannot pass without an actual observation and exact procedure binding"
    );
    input.expected_procedure_digest = Some("procedure-v1");
    input.boundary = Some("real");
    input.note = Some("Restarted the test app and observed the same user and saved session.");
    for phase in ["postDelivery", "ongoing"] {
        let mut later = procedure.clone();
        later["phase"] = json!(phase);
        later["observationWindow"] = json!("First five minutes after deployment");
        conn.execute("UPDATE workflow_board_ac_evidence SET acceptance_procedure_json=?1 WHERE card_id='strict' AND criterion_id='AC-02'",[later.to_string()])?;
        assert!(record_manual_acceptance(conn, &input, "now").is_err());
    }
    conn.execute("UPDATE workflow_board_ac_evidence SET acceptance_procedure_json=?1 WHERE card_id='strict' AND criterion_id='AC-02'",[procedure.to_string()])?;
    input.expected_procedure_digest = Some("old-procedure");
    assert!(record_manual_acceptance(conn, &input, "now").is_err());
    input.expected_procedure_digest = Some("procedure-v1");
    input.boundary = Some("simulated");
    assert!(record_manual_acceptance(conn, &input, "now").is_err());
    input.boundary = Some("real");
    let observed = record_manual_acceptance(conn, &input, "now")?;
    assert_eq!(
        observed
            .planning
            .ac_evidence
            .iter()
            .find(|ac| ac.criterion_id == "AC-02")
            .ok_or("observation")?
            .observed_procedure_digest
            .as_deref(),
        Some("procedure-v1")
    );
    input.expected_revision = observed.planning.card_detail.card.revision;
    conn.execute("UPDATE workflow_board_ac_evidence SET observed_procedure_digest='older-definition' WHERE card_id='strict' AND criterion_id='AC-02'",[])?;
    assert!(
        legion_persistence::workflow_board_repo::compute_ship_blockers(conn, "strict")?
            .iter()
            .any(|blocker| blocker.kind == "ac_unverified"
                && blocker.target_id.as_deref() == Some("AC-02"))
    );
    conn.execute("UPDATE workflow_board_ac_evidence SET observed_procedure_digest=procedure_digest WHERE card_id='strict' AND criterion_id='AC-02'",[])?;
    input.revision_id = "applicability";
    input.verdict = "not_applicable";
    assert!(record_manual_acceptance(conn, &input, "now").is_err());
    let mut applicable = procedure;
    applicable["applicabilityCondition"] = json!("No signed-in session exists in the fixture");
    conn.execute("UPDATE workflow_board_ac_evidence SET acceptance_procedure_json=?1 WHERE card_id='strict' AND criterion_id='AC-02'",[applicable.to_string()])?;
    assert!(record_manual_acceptance(conn, &input, "now").is_err());
    input.applicability_observation =
        Some("Opened the identified clean fixture and confirmed it has no signed-in session.");
    conn.execute("UPDATE workflow_board_cards SET spec_json=json_set(spec_json,'$.acceptanceCriteria[1].notApplicableWhen','No guest session exists in the fixture') WHERE card_id='strict'",[])?;
    assert!(
        record_manual_acceptance(conn, &input, "now").is_err(),
        "The Plan condition must match the explicitly approved Spec condition"
    );
    conn.execute("UPDATE workflow_board_cards SET spec_json=json_set(spec_json,'$.acceptanceCriteria[1].notApplicableWhen','No signed-in session exists in the fixture') WHERE card_id='strict'",[])?;
    record_manual_acceptance(conn, &input, "now")?;
    assert_eq!(
        conn.query_row(
            "SELECT COUNT(*) FROM workflow_board_acceptance_observations WHERE card_id='strict'",
            [],
            |row| row.get::<_, u64>(0)
        )?,
        2
    );
    let historical:String=conn.query_row("SELECT record_json FROM workflow_board_acceptance_observations WHERE observation_id='acceptance:observation'",[],|row|row.get(0))?;
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&historical)?["definition"]["id"],
        "manual-reload"
    );
    Ok(())
}

#[test]
fn plan_approval_requires_the_declared_spec_applicability_condition() -> TestResult {
    use legion_persistence::workflow_board_repo::{ApprovePlanInput, approve_plan};
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    let revision = support::setup_approved_execute_card(conn, "scope")?;
    conn.execute("UPDATE workflow_board_cards SET stage='plan',spec_json=json_set(spec_json,'$.acceptanceCriteria[1].notApplicableWhen','No signed-in session exists in the fixture') WHERE card_id='scope'",[])?;
    let input = ApprovePlanInput {
        card_id: "scope",
        revision_id: "scope-plan",
        approval_id: "scope-plan",
        expected_revision: revision,
        expected_spec_digest: None,
        expected_plan_digest: None,
        approved_by: "human",
    };
    assert!(
        approve_plan(conn, &input, "now").is_err(),
        "A legacy mapping cannot omit an explicitly declared condition"
    );
    let procedure = json!({"id":"scope","procedure":"Inspect the identified session fixture","expectedObservation":{"kind":"observation","text":"The session state is visible"},"phase":"preDelivery","boundary":"real","fixtures":[],"applicabilityCondition":"No guest session exists in the fixture"});
    conn.execute("UPDATE workflow_board_ac_evidence SET acceptance_procedure_json=?1 WHERE card_id='scope' AND criterion_id='AC-02'",[procedure.to_string()])?;
    assert!(approve_plan(conn, &input, "now").is_err());
    let mut matched = procedure;
    matched["applicabilityCondition"] = json!("No signed-in session exists in the fixture");
    conn.execute("UPDATE workflow_board_ac_evidence SET acceptance_procedure_json=?1 WHERE card_id='scope' AND criterion_id='AC-02'",[matched.to_string()])?;
    approve_plan(conn, &input, "now")?;
    Ok(())
}

#[test]
fn only_explicit_real_exit_predicate_uses_current_captured_runner_receipt() -> TestResult {
    use legion_persistence::workflow_board_repo::{
        RecordCheckReceiptInput, check_source_captures::record_source_bound_check_receipt,
        get_card_execution_detail, record_check_receipt,
    };
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    support::setup_approved_execute_card(conn, "checks")?;
    conn.execute(
        "UPDATE workflow_board_cards SET product_snapshot_digest='snapshot' WHERE card_id='checks'",
        [],
    )?;
    let base = json!({"id":"exit","procedure":"Run the approved linked command.","expectedObservation":{"kind":"exitCode","exitCode":0},"phase":"preDelivery","boundary":"real","fixtures":[]});
    conn.execute("UPDATE workflow_board_ac_evidence SET acceptance_procedure_json=?1,procedure_digest='exit-v1' WHERE card_id='checks' AND criterion_id='AC-01'",[base.to_string()])?;
    let argv = vec!["cargo".to_owned(), "test".to_owned()];
    let request = |revision, id| RecordCheckReceiptInput {
        card_id: "checks",
        revision_id: id,
        receipt_id: id,
        expected_revision: revision,
        check_id: "chk-1",
        argv: &argv,
        status: "passed",
        exit_code: Some(0),
        log_ref: None,
        stdout_excerpt: Some("ok"),
        stderr_excerpt: None,
        duration_ms: Some(1),
        snapshot_digest: "snapshot",
        commit_sha: None,
    };
    let detail = get_card_execution_detail(conn, "checks")?;
    let legacy = record_check_receipt(
        conn,
        &request(detail.planning.card_detail.card.revision, "uncaptured"),
        "now",
    )?;
    assert_eq!(legacy.planning.ac_evidence[0].status, "pending");
    let captured = record_source_bound_check_receipt(
        conn,
        &request(legacy.planning.card_detail.card.revision, "captured"),
        "sha256:source",
        None,
        None,
        "now",
    )?;
    assert_eq!(captured.planning.ac_evidence[0].status, "pass");
    for (index, definition) in [
        {
            let mut value = base.clone();
            value["expectedObservation"] =
                json!({"kind":"observation","text":"The saved session is restored."});
            value
        },
        {
            let mut value = base.clone();
            value["phase"] = json!("postDelivery");
            value
        },
        {
            let mut value = base.clone();
            value["expectedObservation"] = json!({"kind":"stdoutEquals","text":"ok"});
            value
        },
        {
            let mut value = base;
            value["boundary"] = json!("simulated");
            value
        },
    ]
    .into_iter()
    .enumerate()
    {
        conn.execute("UPDATE workflow_board_ac_evidence SET acceptance_procedure_json=?1 WHERE card_id='checks' AND criterion_id='AC-01'",[definition.to_string()])?;
        let revision = get_card_execution_detail(conn, "checks")?
            .planning
            .card_detail
            .card
            .revision;
        let id = ["pending-0", "pending-1", "pending-2", "pending-3"][index];
        let result = record_source_bound_check_receipt(
            conn,
            &request(revision, id),
            "sha256:source",
            None,
            None,
            "now",
        )?;
        assert_eq!(result.planning.ac_evidence[0].status, "pending");
    }
    assert_eq!(
        conn.query_row(
            "SELECT COUNT(*) FROM workflow_board_acceptance_observations WHERE card_id='checks'",
            [],
            |row| row.get::<_, u64>(0)
        )?,
        1
    );
    Ok(())
}

#[test]
fn check_observation_needs_captured_checks_and_fresh_human_claim() -> TestResult {
    use legion_persistence::workflow_board_repo::{
        RecordCheckReceiptInput, check_source_captures::record_source_bound_check_receipt,
        get_card_execution_detail,
    };
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    support::setup_approved_execute_card(conn, "mixed")?;
    conn.execute(
        "UPDATE workflow_board_cards SET product_snapshot_digest='snapshot' WHERE card_id='mixed'",
        [],
    )?;
    let procedure = json!({"id":"mixed","procedure":"Run and inspect the exact task result","expectedObservation":{"kind":"checkObservation","text":"Saved session remains authenticated"},"phase":"preDelivery","boundary":"real","fixtures":[]});
    conn.execute("UPDATE workflow_board_ac_evidence SET acceptance_procedure_json=?1,procedure_digest='mixed-v1' WHERE card_id='mixed' AND criterion_id='AC-01'",[procedure.to_string()])?;
    let revision = || {
        Ok::<_, Box<dyn std::error::Error>>(
            get_card_execution_detail(conn, "mixed")?
                .planning
                .card_detail
                .card
                .revision,
        )
    };
    let mut input = RecordManualAcceptanceInput {
        card_id: "mixed",
        revision_id: "human",
        expected_revision: revision()?,
        criterion_id: "AC-01",
        verdict: "pass",
        note: Some("Observed the saved session after running the approved check"),
        evidence_ref: None,
        evidence_digest: None,
        expected_product_snapshot_digest: Some("snapshot"),
        observed_by: "human",
        expected_procedure_digest: Some("mixed-v1"),
        boundary: Some("real"),
        applicability_observation: None,
    };
    assert!(record_manual_acceptance(conn, &input, "now").is_err());
    let argv = vec!["cargo".to_owned(), "test".to_owned()];
    let check = |rev, id| RecordCheckReceiptInput {
        card_id: "mixed",
        revision_id: id,
        receipt_id: id,
        expected_revision: rev,
        check_id: "chk-1",
        argv: &argv,
        status: "passed",
        exit_code: Some(0),
        log_ref: None,
        stdout_excerpt: Some("ok"),
        stderr_excerpt: None,
        duration_ms: Some(1),
        snapshot_digest: "snapshot",
        commit_sha: None,
    };
    let captured = record_source_bound_check_receipt(
        conn,
        &check(revision()?, "mixed-check"),
        "sha256:source",
        Some("sha256:runner"),
        None,
        "now",
    )?;
    assert_eq!(captured.planning.ac_evidence[0].status, "pending");
    input.expected_revision = revision()?;
    input.note = None;
    assert!(record_manual_acceptance(conn, &input, "now").is_err());
    input.note = Some("Observed the saved session after running the approved check");
    let passed = record_manual_acceptance(conn, &input, "now")?;
    assert_eq!(passed.planning.ac_evidence[0].status, "pass");
    let rerun = record_source_bound_check_receipt(
        conn,
        &check(revision()?, "mixed-rerun"),
        "sha256:source",
        Some("sha256:runner"),
        None,
        "now",
    )?;
    assert_eq!(rerun.planning.ac_evidence[0].status, "pending");
    let mut applicable = procedure.clone();
    applicable["applicabilityCondition"] = json!("No signed-in session exists");
    conn.execute("UPDATE workflow_board_ac_evidence SET acceptance_procedure_json=?1 WHERE card_id='mixed' AND criterion_id='AC-01'",[applicable.to_string()])?;
    input.expected_revision = revision()?;
    input.revision_id = "mixed-na";
    input.verdict = "not_applicable";
    input.applicability_observation = Some("Checked the fixture and observed no signed-in session");
    input.evidence_ref = Some("check:mixed-rerun");
    assert!(record_manual_acceptance(conn, &input, "now").is_err());
    conn.execute("UPDATE workflow_board_cards SET spec_json=json_set(spec_json,'$.acceptanceCriteria[0].notApplicableWhen','No signed-in session exists') WHERE card_id='mixed'",[])?;
    input.evidence_ref = Some("check:mixed-check");
    assert!(record_manual_acceptance(conn, &input, "now").is_err());
    input.evidence_ref = Some("check:mixed-rerun");
    record_manual_acceptance(conn, &input, "now")?;
    conn.execute("UPDATE workflow_board_check_source_captures SET runner_digest=NULL WHERE receipt_id='mixed-rerun'",[])?;
    input.expected_revision = revision()?;
    input.revision_id = "another-human";
    assert!(record_manual_acceptance(conn, &input, "now").is_err());
    Ok(())
}
