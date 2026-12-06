#![forbid(unsafe_code)]
#[path = "workflow_board_cli_preparation_support/knowledge_mapping.rs"]
mod knowledge_mapping;
#[path = "workflow_board_cli_preparation_support/spec_lineage.rs"]
mod spec_lineage;

#[tokio::test]
async fn explicit_predecessor_chain_preserves_source_scope_through_native_spec_approval()
-> TestResult {
    Box::pin(spec_lineage::prove_lineage()).await
}
#[path = "workflow_board_cli_preparation_support/ordered_mapping.rs"]
mod ordered_mapping;

#[tokio::test]
async fn test_first_adoption_requires_explicit_ordered_native_evidence() -> TestResult {
    Box::pin(ordered_mapping::prove_ordered_mapping("test-first")).await
}

#[tokio::test]
async fn regression_first_adoption_requires_explicit_ordered_native_evidence() -> TestResult {
    Box::pin(ordered_mapping::prove_ordered_mapping("regression-first")).await
}
#[path = "workflow_board_cli_preparation_support/expand_mapping.rs"]
mod expand_mapping;

#[tokio::test]
async fn expand_contract_adoption_requires_exact_native_retirement_augmentation() -> TestResult {
    Box::pin(expand_mapping::prove_expand_mapping()).await
}
#[path = "workflow_board_cli_preparation_support/adoption_archive.rs"]
mod adoption_archive;
#[path = "workflow_board_cli_preparation_support/risk_mapping.rs"]
mod risk_mapping;
#[path = "workflow_board_cli_preparation_support/source_drift.rs"]
mod source_drift;

#[tokio::test]
async fn risk_first_adoption_requires_explicit_exact_probe_exit() -> TestResult {
    Box::pin(risk_mapping::prove_risk_mapping()).await
}

#[tokio::test]
async fn governed_spec_approval_refuses_cli_only_source_drift_until_exact_restore() -> TestResult {
    Box::pin(source_drift::prove_source_only_drift()).await
}
#[path = "workflow_board_cli_preparation_support/adoption_compatibility.rs"]
mod adoption_compatibility_support;

#[tokio::test]
async fn whole_source_adoption_assessment_is_exact_and_read_only() -> TestResult {
    adoption_compatibility_support::prove_assessment()
}
#[path = "workflow_board_cli_preparation_support/decision_mapping.rs"]
mod decision_mapping_support;

#[tokio::test]
async fn structured_source_decisions_require_fresh_native_authority() -> TestResult {
    Box::pin(decision_mapping_support::prove_mapping()).await
}
#[path = "workflow_board_m2_support/mod.rs"]
mod support;
use legion_contracts::workflow_board::{
    WorkflowBoardApplyCliImportInput, WorkflowBoardPreviewCliImportInput,
};
use serde_json::{Value, json};
use std::fmt::Write as _;
use std::{fs, path::Path};
use support::{TestResult, setup_m2_board};
#[path = "workflow_board_cli_preparation_support/eight_stage.rs"]
mod eight_stage;
#[path = "workflow_board_cli_preparation_support/fingerprint_gate.rs"]
mod fingerprint_gate;

#[tokio::test]
async fn cli_written_eight_stage_source_reaches_native_plan_approval() -> TestResult {
    Box::pin(eight_stage::prove_cli_written_source()).await
}

#[tokio::test]
async fn new_adoption_recomputes_reference_input_fingerprint() -> TestResult {
    Box::pin(fingerprint_gate::prove_new_adoption_gate()).await
}

#[tokio::test]
async fn stored_adoption_with_unmatched_fingerprint_fails_closed() -> TestResult {
    Box::pin(fingerprint_gate::prove_reauthorization_gate()).await
}

#[tokio::test]
async fn unknown_preparation_input_keys_are_refused_like_the_reference_schema() -> TestResult {
    fingerprint_gate::prove_unknown_input_keys_refused()
}

#[tokio::test]
async fn uppercase_and_underscore_spec_inputs_reach_native_spec_approval() -> TestResult {
    Box::pin(fingerprint_gate::prove_supported_inputs_reach_spec_approval()).await
}

#[tokio::test]
async fn plan_confirmation_rechecks_spec_input_fingerprint() -> TestResult {
    Box::pin(fingerprint_gate::prove_plan_reauthorization_gate()).await
}
#[path = "workflow_board_cli_preparation_support/plan_mapping.rs"]
mod plan_mapping;

#[tokio::test]
async fn all_eight_required_stages_reach_separate_native_spec_and_plan_approval() -> TestResult {
    Box::pin(eight_stage::prove_all_eight_required([
        ".legion-cli/specs/spec-integrity/preparation/context.md#goal",
        ".legion-cli/specs/spec-integrity/preparation/context.md#goal",
    ]))
    .await
}
#[tokio::test]
async fn all_eight_required_accepts_reference_spec_md_applicability_evidence() -> TestResult {
    Box::pin(eight_stage::prove_all_eight_required([
        ".legion-cli/specs/spec-integrity/SPEC.md#problem",
        "SPEC.md#acceptance",
    ]))
    .await
}
fn digest(bytes: &[u8]) -> String {
    legion_workflows::sha256_prefixed(bytes)
        .trim_start_matches("sha256:")
        .to_owned()
}
fn preparation(root: &Path) -> Result<Value, Box<dyn std::error::Error>> {
    let spec = "spec-integrity";
    let context = format!(".legion-cli/specs/{spec}/preparation/context.md");
    let requirements = format!(".legion-cli/specs/{spec}/preparation/requirements.md");
    let architecture = format!(".legion-cli/plans/{spec}/architecture.md");
    for (path, body) in [
        (context.as_str(), "context"),
        (requirements.as_str(), "requirements"),
        (architecture.as_str(), "architecture"),
        ("intent.md", "intent"),
    ] {
        let full = root.join(path);
        fs::create_dir_all(full.parent().ok_or("parent")?)?;
        fs::write(full, body)?;
    }
    fs::write(
        root.join(format!(".legion-cli/specs/{spec}/SPEC.md")),
        "# Input integrity

## Acceptance Criteria
- AC-01: Preserve input identity
",
    )?;
    let stages = [
        "context",
        "requirements",
        "user-experience",
        "functional-design",
        "architecture",
        "nfr-design",
        "infrastructure-design",
        "delivery-handoff",
    ];
    Ok(
        json!({"schemaVersion":"legion-cli-workflow-preparation/v1","assessment":{
        "schemaVersion":"legion-cli-workflow-assessment/v1","policyVersion":2,"specId":spec,"inputFingerprint":digest(b"original-fingerprint"),
        "stageDecisions":stages.map(|stage|json!({"stage":stage,"decision":if ["context","requirements","architecture"].contains(&stage){"required"}else{"not_applicable"},"rationale":"Assessed for this local change","evidenceRefs":["assumption:local scope"]})),"unresolvedDecisions":[]},
        "specArtifacts":[{"stage":"context","path":context,"digest":digest(b"context"),"inputs":[{"path":"intent.md","digest":digest(b"intent")}],"fields":{}},{"stage":"requirements","path":requirements,"digest":digest(b"requirements"),"inputs":[{"path":context,"digest":digest(b"context")}],"fields":{}}],
        "planArtifacts":[{"stage":"architecture","path":architecture,"digest":digest(b"architecture"),"inputs":[{"path":context,"digest":digest(b"context")},{"path":requirements,"digest":digest(b"requirements")}],"fields":{}}],"acceptanceMappings":[]}),
    )
}
fn write_preparation(root: &Path, value: &Value) -> TestResult {
    let directory = root.join(".legion-cli/workflow/spec-integrity");
    fs::create_dir_all(&directory)?;
    fs::write(
        directory.join("preparation.yaml"),
        serialize_preparation(value)?,
    )?;
    Ok(())
}
fn preview_input() -> Result<WorkflowBoardPreviewCliImportInput, serde_json::Error> {
    serde_json::from_value(json!({"projectId":"proj-board-1","specId":"spec-integrity"}))
}

#[tokio::test]
async fn explicit_cli_adoption_creates_bound_native_draft_with_durable_blockers() -> TestResult {
    let (_tmp, orch, board, root) = setup_m2_board()?;
    let source = preparation(Path::new(&root))?;
    fs::write(
        Path::new(&root).join(".legion-cli/specs/spec-integrity/SPEC.md"),
        "---\nschemaVersion: legion-cli-spec/v1\nid: spec-integrity\ntitle: Input integrity\nproblem: Preserve exact preparation inputs\nacceptance:\n  - id: AC-01\n    statement: Preserve input identity\n    kind: behavior\n    priority: P0\n    notApplicableWhen: Feature disabled\n---\nReview the exact inputs.\n",
    )?;
    write_preparation(Path::new(&root), &source)?;
    fs::write(
        Path::new(&root).join(".legion-cli/workflow/spec-approval.yaml"),
        "schemaVersion: legion-cli-spec-approval/v1\nspecId: spec-integrity\nspecFingerprint: 0000000000000000000000000000000000000000000000000000000000000000\napprovedAt: 2026-11-28T00:00:00Z\napprovedBy: original-owner\n",
    )?;
    let preview = board.preview_cli_import(&preview_input()?)?;
    let proposal = preview.spec_manifest[0]
        .preparation_review
        .as_ref()
        .and_then(|review| review.native_preparation_proposal.clone())
        .ok_or("native preparation proposal")?;
    let input = legion_contracts::workflow_board::WorkflowBoardAdoptCliDraftInput {
        source: serde_json::from_value(
            json!({"projectId":"proj-board-1","specId":"spec-integrity","expectedSourceDigest":preview.source_digest,"modelSelection":support::replay_model()}),
        )?,
        preparation_proposal: proposal,
    };
    let human = {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            legion_persistence::auth_mutations::IssueSessionInput::default()
                .with_subject("adoption-owner"),
        )?
    };
    assert_adoption_refuses_unbound(&board, &input, &human.subject, &human.session_id);
    let adopted = board.adopt_cli_draft_authenticated(&input, &human.subject, &human.session_id)?;
    assert_eq!(
        adopted.card.summary.stage,
        legion_contracts::workflow_board::WorkflowBoardStage::Spec
    );
    assert!(
        adopted
            .card
            .cli_import
            .as_ref()
            .and_then(|provenance| provenance.adoption.as_ref())
            .is_some()
    );
    let provenance = adopted
        .card
        .cli_import
        .as_ref()
        .ok_or("adoption provenance")?;
    let draft = provenance.adoption.as_ref().ok_or("adoption draft")?;
    assert_eq!(
        draft.preparation_proposal_digest,
        legion_workflows::sha256_prefixed(&serde_json::to_vec(&input.preparation_proposal)?)
    );
    assert_eq!(draft.adopted_by, human.subject);
    assert_spec_obligations(draft)?;
    assert_plan_obligations(draft)?;
    assert_eq!(
        adopted.card.spec.preparation_obligations,
        input.preparation_proposal.spec_preparation_obligations
    );
    assert_eq!(
        adopted
            .card
            .plan
            .as_ref()
            .and_then(|plan| plan.preparation_artifacts.as_ref()),
        Some(&input.preparation_proposal.plan_preparation_artifacts)
    );
    assert_unapproved_historical_spec(&adopted.card)?;
    let repeated =
        board.adopt_cli_draft_authenticated(&input, &human.subject, &human.session_id)?;
    assert_eq!(repeated.revision, adopted.revision);
    assert_eq!(repeated.card.cli_import, adopted.card.cli_import);
    assert_adoption_cold_and_malformed(&orch, adopted.card_id.as_str(), draft)?;
    let refusal = board
        .approve_spec(
            &serde_json::from_value(
                json!({"cardId":adopted.card_id,"expectedRevision":adopted.revision}),
            )?,
            "legacy-human",
        )
        .await
        .expect_err("older clients cannot approve unresolved adopted semantics");
    assert!(
        refusal
            .message
            .contains("CLI mapping draft receipt is missing"),
        "{refusal}"
    );
    assert_eq!(
        fs::read_to_string(
            Path::new(&root).join(".legion-cli/workflow/spec-integrity/preparation.yaml")
        )?,
        serialize_preparation(&source)?
    );
    Ok(())
}

/// Writes a source as the CLI would, recomputing the Spec input fingerprint when it can.
fn serialize_preparation(value: &Value) -> Result<String, Box<dyn std::error::Error>> {
    let mut value = value.clone();
    let inputs: Option<Vec<(&str, &str)>> =
        value["specArtifacts"].as_array().and_then(|artifacts| {
            artifacts
                .iter()
                .flat_map(|artifact| artifact["inputs"].as_array().into_iter().flatten())
                .map(|input| Some((input["path"].as_str()?, input["digest"].as_str()?)))
                .collect()
        });
    if let Some(fingerprint) = inputs.and_then(|inputs| {
        legion_contracts::workflow_board::preparation_input_fingerprint(inputs).ok()
    }) && value["assessment"].is_object()
    {
        value["assessment"]["inputFingerprint"] = json!(fingerprint);
    }
    serialize_exact_preparation(&value)
}
fn serialize_exact_preparation(value: &Value) -> Result<String, Box<dyn std::error::Error>> {
    let mut yaml = String::new();
    for (key, value) in value.as_object().ok_or("object")? {
        writeln!(yaml, "{key}: {}", serde_json::to_string(value)?)?;
    }
    Ok(yaml)
}

fn assert_spec_obligations(
    draft: &legion_contracts::workflow_board::WorkflowBoardCliAdoptionDraft,
) -> TestResult {
    use legion_contracts::workflow_board::WorkflowBoardCliSourceObligationKind as Kind;
    let manifest = draft
        .spec_obligations
        .as_ref()
        .ok_or("Spec source obligations")?;
    assert_eq!(manifest.source_digest, draft.source_digest);
    assert_eq!(manifest.proposal_digest, draft.preparation_proposal_digest);
    assert!(manifest.selected_spec.is_some());
    assert_eq!(
        manifest
            .obligations
            .iter()
            .filter(|o| o.kind == Kind::Applicability)
            .count(),
        8
    );
    assert!(manifest.obligations.iter().any(|o| {
        o.kind == Kind::Criterion
            && o.payload.as_ref().is_some_and(|p| {
                p["kind"] == "behavior"
                    && p["priority"] == "P0"
                    && p["notApplicableWhen"] == "Feature disabled"
            })
    }));
    assert!(manifest.obligations.iter().any(|o| {
        o.kind == Kind::Artifact
            && o.payload
                .as_ref()
                .is_some_and(|v| v.get("nativeProposal").is_some_and(Value::is_object))
    }));
    for obligation in &manifest.obligations {
        assert_eq!(obligation.blockers[0].field, obligation.key);
        if let Some(payload) = &obligation.payload {
            assert_eq!(
                obligation.digest,
                legion_workflows::sha256_prefixed(&serde_json::to_vec(payload)?)
            );
        }
    }
    let mut unsigned = manifest.clone();
    unsigned.digest.clear();
    assert_eq!(
        manifest.digest,
        legion_workflows::sha256_prefixed(&serde_json::to_vec(&unsigned)?)
    );
    Ok(())
}

fn assert_plan_obligations(
    draft: &legion_contracts::workflow_board::WorkflowBoardCliAdoptionDraft,
) -> TestResult {
    let manifest = draft
        .plan_obligations
        .as_ref()
        .ok_or("Plan source obligations")?;
    assert_eq!(manifest.source_digest, draft.source_digest);
    assert_eq!(manifest.proposal_digest, draft.preparation_proposal_digest);
    assert_eq!(manifest.spec_id, draft.preparation_source.spec_id);
    assert!(
        manifest
            .obligations
            .iter()
            .all(|row| !row.blockers.is_empty())
    );
    assert!(
        manifest
            .obligations
            .iter()
            .any(|row| row.key == "strategy/granularity"
                && row.payload == Some(json!({"present":false})))
    );
    assert!(
        manifest
            .obligations
            .iter()
            .any(|row| row.key == "planArtifacts/0/version"
                && row.payload == Some(json!({"present":false})))
    );
    let mut subject = manifest.clone();
    subject.digest.clear();
    assert_eq!(
        manifest.digest,
        legion_workflows::sha256_prefixed(&serde_json::to_vec(&subject)?)
    );
    assert!(serde_json::to_vec(manifest)?.len() <= 256 * 1024);
    Ok(())
}

fn assert_adoption_refuses_unbound(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    input: &legion_contracts::workflow_board::WorkflowBoardAdoptCliDraftInput,
    actor: &str,
    session: &str,
) {
    assert!(
        board
            .adopt_cli_draft_authenticated(input, actor, "wrong-session")
            .is_err()
    );
    let mut changed = input.clone();
    changed.source.expected_source_digest = None;
    assert!(
        board
            .adopt_cli_draft_authenticated(&changed, actor, session)
            .is_err()
    );
    changed = input.clone();
    changed
        .preparation_proposal
        .artifact_identity_rule
        .push_str("changed");
    assert!(
        board
            .adopt_cli_draft_authenticated(&changed, actor, session)
            .is_err()
    );
    assert!(board.apply_cli_import(&input.source).is_err());
}

fn assert_adoption_cold_and_malformed(
    orch: &legion_orchestrator::Orchestrator,
    card: &str,
    draft: &legion_contracts::workflow_board::WorkflowBoardCliAdoptionDraft,
) -> TestResult {
    use legion_persistence::workflow_board_repo::{
        cli_adoption::require_mapped, get_cli_import_by_card,
    };
    let conn = orch.sink().db().lock().map_err(|_| "db")?;
    let path: String = conn.query_row(
        "SELECT file FROM pragma_database_list WHERE name='main'",
        [],
        |row| row.get(0),
    )?;
    let reopened = legion_persistence::SqliteStore::open(path)?;
    let original = get_cli_import_by_card(reopened.connection(), card)?.ok_or("import")?;
    let provenance: legion_contracts::workflow_board::WorkflowBoardCliImportProvenance =
        serde_json::from_str(&original.import_provenance_json)?;
    assert_eq!(provenance.adoption.as_ref(), Some(draft));
    assert!(require_mapped(reopened.connection(), card).is_err());
    for malformed in [
        json!(null),
        json!({}),
        json!({"schemaVersion":"legioncode-cli-adoption/v1","blockers":[]}),
    ] {
        conn.execute("UPDATE workflow_board_cli_imports SET import_provenance_json=json_set(import_provenance_json,'$.adoption',json(?2)) WHERE card_id=?1",rusqlite::params![card,serde_json::to_string(&malformed)?])?;
        assert!(require_mapped(&conn, card).is_err());
    }
    conn.execute(
        "UPDATE workflow_board_cli_imports SET import_provenance_json=?2 WHERE card_id=?1",
        rusqlite::params![card, original.import_provenance_json],
    )?;
    Ok(())
}
#[test]
fn preparation_preview_diagnoses_self_dependency_without_authorizing_takeover() -> TestResult {
    let (_tmp, orch, board, root) = setup_m2_board()?;
    let root = Path::new(&root);
    let mut source = preparation(root)?;
    source["specArtifacts"][0]["inputs"] = json!([{"path":source["specArtifacts"][0]["path"],"digest":source["specArtifacts"][0]["digest"]}]);
    write_preparation(root, &source)?;
    let preview = board.preview_cli_import(&preview_input()?)?;
    let selected = preview
        .spec_manifest
        .iter()
        .find(|entry| entry.spec_id == "spec-integrity")
        .ok_or("manifest")?;
    let diagnostic = selected
        .preparation_review_error
        .as_deref()
        .ok_or("missing self-dependency diagnostic")?;
    assert!(diagnostic.contains("self_dependency"), "{diagnostic}");
    assert!(
        diagnostic.contains("preparation.yaml#specArtifacts[0].inputs[0]"),
        "{diagnostic}"
    );
    assert!(selected.preparation_review.is_some());
    assert!(!preview.can_apply);
    let input: WorkflowBoardApplyCliImportInput = serde_json::from_value(
        json!({"projectId":"proj-board-1","specId":"spec-integrity","expectedSourceDigest":preview.source_digest,"modelSelection":support::replay_model()}),
    )?;
    let refused = board
        .apply_cli_import(&input)
        .expect_err("policy2 takeover remains blocked");
    assert!(
        refused.message.contains("self_dependency"),
        "{}",
        refused.message
    );
    let conn = orch.sink().db().lock().map_err(|_| "db")?;
    assert_eq!(
        conn.query_row("SELECT COUNT(*) FROM workflow_board_cards", [], |row| row
            .get::<_, i64>(
            0
        ))?,
        0
    );
    Ok(())
}

#[test]
fn preparation_preview_checks_graph_bindings_and_applicability() -> TestResult {
    let (_tmp, _orch, board, root) = setup_m2_board()?;
    let root = Path::new(&root);
    let valid = preparation(root)?;
    write_preparation(root, &valid)?;
    let initial = board.preview_cli_import(&preview_input()?)?;
    assert!(initial.spec_manifest[0].preparation_review_error.is_none());
    assert!(!initial.can_apply);
    for (case, code) in [
        ("cycle", "dependency_cycle"),
        ("conflict", "conflicting_digest"),
        ("missing", "missing_input"),
        ("foreign_output", "cross_spec_artifact"),
        ("foreign_prerequisite", "missing_current_spec_input"),
        ("duplicate", "duplicate_stage_decision"),
        ("contradiction", "contradictory_applicability"),
        ("ungrounded", "unbound_evidence"),
        ("unsafe", "unsafe_input"),
        ("limit", "inspection_limit"),
    ] {
        let mut value = valid.clone();
        match case {
            "cycle" => {
                value["specArtifacts"][0]["inputs"] = json!([{"path":value["specArtifacts"][1]["path"],"digest":value["specArtifacts"][1]["digest"]}]);
            }
            "conflict" => {
                value["planArtifacts"][0]["inputs"][0]["digest"] = json!(digest(b"other"));
            }
            "missing" => value["specArtifacts"][0]["inputs"][0]["path"] = json!("docs/missing.md"),
            "foreign_output" => {
                value["planArtifacts"][0]["path"] =
                    json!(".legion-cli/plans/other-spec/architecture.md");
            }
            "foreign_prerequisite" => {
                value["planArtifacts"][0]["inputs"][0]["path"] =
                    json!(".legion-cli/specs/other-spec/preparation/context.md");
            }
            "duplicate" => {
                let duplicate = value["assessment"]["stageDecisions"][0].clone();
                value["assessment"]["stageDecisions"]
                    .as_array_mut()
                    .ok_or("decisions")?
                    .push(duplicate);
            }
            "contradiction" => {
                value["assessment"]["stageDecisions"][0]["decision"] = json!("not_applicable");
            }
            "ungrounded" => {
                value["assessment"]["stageDecisions"][0]["evidenceRefs"] =
                    json!(["docs/unbound.md"]);
            }
            "unsafe" => value["specArtifacts"][0]["inputs"][0]["path"] = json!("../outside.md"),
            "limit" => {
                let artifact = value["planArtifacts"][0].clone();
                value["planArtifacts"] = json!(vec![artifact; 129]);
            }
            _ => unreachable!(),
        }
        write_preparation(root, &value)?;
        let preview = board.preview_cli_import(&preview_input()?)?;
        let selected = &preview.spec_manifest[0];
        let diagnostic = selected
            .preparation_review_error
            .as_deref()
            .ok_or("missing diagnostic")?;
        assert!(diagnostic.contains(code), "{case}: {diagnostic}");
        assert!(
            diagnostic.contains("preparation.yaml#"),
            "{case}: {diagnostic}"
        );
        assert!(selected.preparation_review.is_some());
        assert!(!preview.can_apply);
    }
    Ok(())
}
#[test]
fn preparation_referenced_bytes_change_native_identity_and_apply_rechecks() -> TestResult {
    let (_tmp, _orch, board, root) = setup_m2_board()?;
    let root = Path::new(&root);
    let valid = preparation(root)?;
    write_preparation(root, &valid)?;
    let before = board.preview_cli_import(&preview_input()?)?;
    fs::write(root.join("intent.md"), "changed intent")?;
    let after = board.preview_cli_import(&preview_input()?)?;
    assert_ne!(before.source_digest, after.source_digest);
    assert!(
        after.spec_manifest[0]
            .preparation_review_error
            .as_deref()
            .ok_or("stale input")?
            .contains("stale_input")
    );
    let input: WorkflowBoardApplyCliImportInput = serde_json::from_value(
        json!({"projectId":"proj-board-1","specId":"spec-integrity","expectedSourceDigest":before.source_digest}),
    )?;
    let refused = board
        .apply_cli_import(&input)
        .expect_err("changed input is revalidated before mapping refusal");
    assert!(refused.message.contains("changed since preview"));
    fs::write(
        root.join(".legion-cli/plans/spec-integrity/architecture.md"),
        "changed architecture",
    )?;
    let preview = board.preview_cli_import(&preview_input()?)?;
    assert!(
        preview.spec_manifest[0]
            .preparation_review_error
            .as_deref()
            .ok_or("stale artifact")?
            .contains("stale_artifact")
    );
    Ok(())
}

#[test]
fn policy_two_receipt_preserves_explicit_method_without_acceptance_authority() -> TestResult {
    let (_tmp, orch, board, root) = setup_m2_board()?;
    let root = Path::new(&root);
    let mut source = preparation(root)?;
    source["acceptanceMappings"] = json!([{ "criterionId":"AC-01","taskIds":[],"notApplicableWhen":"External service unavailable","methods":[
      {"id":"manual-inspection","kind":"manual","procedure":"Inspect the real feature","expectedObservation":"Feature visible"},
      {"id":"external-report","kind":"external","procedure":"Review partner report","expectedObservation":"Partner confirms expected output"}
    ] }]);
    write_preparation(root, &source)?;
    let receipt = json!({"schemaVersion":"legion-cli-acceptance-receipt/v1","specId":"spec-integrity","planFingerprint":"a".repeat(64),"approvalId":"source-approval","productFingerprint":"b".repeat(64),"recordedAt":"2026-11-28T00:00:00Z","recordedBy":"original-reviewer","entries":[{"id":"AC-01","status":"not_applicable","methodId":"external-report","note":"Partner is unavailable","evidenceRef":"external:partner-report"}]});
    let mut yaml = String::new();
    for (key, value) in receipt.as_object().ok_or("receipt")? {
        writeln!(yaml, "{key}: {}", serde_json::to_string(value)?)?;
    }
    fs::write(root.join(".legion-cli/workflow/acceptance.yaml"), yaml)?;
    let preview = board.preview_cli_import(&preview_input()?)?;
    let wire = serde_json::to_value(&preview)?;
    let passive = &wire["specManifest"][0]["acceptanceReceipt"];
    assert_eq!(passive["entries"][0]["methodId"], "external-report");
    assert_eq!(passive["entries"][0]["selectedMethod"]["kind"], "external");
    assert_eq!(
        passive["entries"][0]["selectedMethod"]["expectedObservation"],
        "Partner confirms expected output"
    );
    assert_eq!(passive["entries"][0]["boundary"], "unrecorded");
    assert_eq!(
        passive["entries"][0]["notApplicableWhen"],
        "External service unavailable"
    );
    assert_eq!(passive["sourceDocument"], receipt);
    assert_eq!(
        preview.spec_manifest[0]
            .preparation_review
            .as_ref()
            .ok_or("review")?
            .native_check_translations
            .len(),
        0
    );
    let mut missing_selection = receipt.clone();
    missing_selection["entries"][0]
        .as_object_mut()
        .ok_or("entry")?
        .remove("methodId");
    let mut yaml = String::new();
    for (key, value) in missing_selection.as_object().ok_or("receipt")? {
        writeln!(yaml, "{key}: {}", serde_json::to_string(value)?)?;
    }
    fs::write(root.join(".legion-cli/workflow/acceptance.yaml"), yaml)?;
    let changed = board.preview_cli_import(&preview_input()?)?;
    let changed_wire = serde_json::to_value(&changed)?;
    assert!(
        changed_wire["specManifest"][0]["acceptanceReceipt"]["entries"][0]["selectedMethod"]
            .is_null()
    );
    assert!(
        changed_wire["specManifest"][0]["acceptanceReceipt"]["diagnostics"]
            .to_string()
            .contains("selection_unresolved")
    );
    assert_ne!(preview.source_digest, changed.source_digest);
    let stale: WorkflowBoardApplyCliImportInput = serde_json::from_value(
        json!({"projectId":"proj-board-1","specId":"spec-integrity","expectedSourceDigest":preview.source_digest}),
    )?;
    assert!(
        board
            .apply_cli_import(&stale)
            .expect_err("receipt changed")
            .message
            .contains("changed since preview")
    );
    assert!(!preview.can_apply);
    assert!(!changed.can_apply);
    assert_eq!(
        orch.sink().db().lock().map_err(|_| "db")?.query_row(
            "SELECT COUNT(*) FROM workflow_board_cards",
            [],
            |row| row.get::<_, i64>(0)
        )?,
        0
    );
    Ok(())
}

fn strategy_tasks(root: &Path, depends: bool) -> TestResult {
    fs::create_dir_all(root.join(".legion-cli/tasks"))?;
    for (id, blocked) in [
        ("TSK-probe", "[]"),
        ("TSK-dependent", if depends { "[TSK-probe]" } else { "[]" }),
    ] {
        fs::write(
            root.join(format!(".legion-cli/tasks/{id}.md")),
            format!(
                "---\nid: {id}\nspecId: spec-integrity\ntitle: Strategy task\nstatus: pending\nblockedBy: {blocked}\ncontract: {{filesAllowed: [src/{id}.ts]}}\n---\nAC-01\n"
            ),
        )?;
    }
    Ok(())
}

#[test]
fn testing_method_preview_preserves_intent_and_diagnoses_task_mapping() -> TestResult {
    let (_tmp, _orch, board, root) = setup_m2_board()?;
    let root = Path::new(&root);
    let mut source = preparation(root)?;
    strategy_tasks(root, true)?;
    fs::write(
        root.join(".legion-cli/tasks/TSK-foreign.md"),
        "---\nid: TSK-foreign\nspecId: another-spec\ntitle: Foreign task\nstatus: pending\ncontract: {filesAllowed: [src/foreign.ts]}\n---\n",
    )?;
    source["testingMethods"] = json!([
        {"taskId":" TSK-probe ","method":"regression-first","behavior":"Restart retains committed records","testInterface":"Existing restart integration test","limitations":["No external service exercised"]},
        {"taskId":"TSK-dependent","method":"existing-checks","behavior":"Old callers keep working","testInterface":"Compatibility suite","limitations":[]}
    ]);
    write_preparation(root, &source)?;
    let before = board.preview_cli_import(&preview_input()?)?;
    let wire = serde_json::to_value(&before)?;
    let review = &wire["specManifest"][0]["preparationReview"];
    let methods = &review["testingMethodPreview"];
    assert_eq!(methods["methods"], source["testingMethods"]);
    assert_eq!(methods["evidenceBoundary"], "declared_methodology");
    assert_eq!(methods["diagnostics"], json!([]));
    assert_eq!(
        review["sourceDocument"]["testingMethods"],
        source["testingMethods"]
    );
    assert!(!before.can_apply);

    source["testingMethods"][0]["method"] = json!("test-first");
    write_preparation(root, &source)?;
    let changed = board.preview_cli_import(&preview_input()?)?;
    assert_ne!(before.source_digest, changed.source_digest);
    let stale: WorkflowBoardApplyCliImportInput = serde_json::from_value(json!({
        "projectId":"proj-board-1","specId":"spec-integrity","expectedSourceDigest":before.source_digest
    }))?;
    let stale_error = board.apply_cli_import(&stale).expect_err("method changed");
    assert!(
        stale_error.message.contains("changed since preview"),
        "{stale_error}"
    );

    source["testingMethods"] = json!([
        {"taskId":"TSK-probe","method":"test-first","behavior":"Records survive","testInterface":"Restart test","limitations":[]},
        {"taskId":" TSK-probe ","method":"existing-checks","behavior":"Compatibility holds","testInterface":"Compatibility suite","limitations":[]},
        {"taskId":"TSK-foreign","method":"regression-first","behavior":"Unknown owner","testInterface":"Unknown test","limitations":[]},
        {"taskId":"TSK-dependent","method":"automatic-success","behavior":"Unsupported method","testInterface":"Unknown test","limitations":[]},
        {"taskId":"TSK-dependent","method":"existing-checks","behavior":" ","testInterface":"Existing suite","limitations":[]}
    ]);
    write_preparation(root, &source)?;
    let invalid = serde_json::to_value(board.preview_cli_import(&preview_input()?)?)?;
    let review = &invalid["specManifest"][0]["preparationReview"];
    let methods = &review["testingMethodPreview"];
    for code in [
        "duplicate_task",
        "unknown_task",
        "method_structure",
        "blank_text",
    ] {
        assert!(
            methods["diagnostics"].to_string().contains(code),
            "{methods}"
        );
    }
    assert_eq!(methods["methods"].as_array().ok_or("methods")?.len(), 4);
    assert_eq!(
        review["sourceDocument"]["testingMethods"],
        source["testingMethods"]
    );
    assert_eq!(methods["evidenceBoundary"], "declared_methodology");

    source["testingMethods"] = Value::Null;
    write_preparation(root, &source)?;
    let malformed = serde_json::to_value(board.preview_cli_import(&preview_input()?)?)?;
    assert!(
        malformed["specManifest"][0]["preparationReview"]["testingMethodPreview"]["diagnostics"]
            .to_string()
            .contains("method_structure")
    );
    source
        .as_object_mut()
        .ok_or("source")?
        .remove("testingMethods");
    write_preparation(root, &source)?;
    let absent = serde_json::to_value(board.preview_cli_import(&preview_input()?)?)?;
    assert!(
        absent["specManifest"][0]["preparationReview"]
            .get("testingMethodPreview")
            .is_none()
    );
    Ok(())
}

#[test]
fn outcomes_strategy_proposes_complete_native_groups_without_approval() -> TestResult {
    let (_tmp, _orch, board, root) = setup_m2_board()?;
    let root = Path::new(&root);
    let mut source = preparation(root)?;
    fs::write(
        root.join(".legion-cli/specs/spec-integrity/SPEC.md"),
        "---\nacceptance: [{id: AC-01, statement: Preserve records}, {id: AC-02, statement: Read records}]\n---\nExact outcomes\n",
    )?;
    fs::create_dir_all(root.join(".legion-cli/tasks"))?;
    for id in ["store", "read"] {
        fs::write(
            root.join(format!(".legion-cli/tasks/{id}.md")),
            format!(
                "---\nid: {id}\nspecId: spec-integrity\ncontract: {{filesAllowed: [src/{id}.ts]}}\n---\nExact task\n"
            ),
        )?;
    }
    source["strategy"] = json!({"kind":"outcomes","rationale":"Keep storage and reading separately inspectable.","outcomes":[
        {"id":"store-result","statement":"Records survive restart.","acceptanceIds":["AC-01"],"taskIds":["store"]},
        {"id":"read-result","statement":"Stored records can be read.","acceptanceIds":["AC-02"],"taskIds":["read"]}
    ]});
    let complete_strategy = source["strategy"].clone();
    write_preparation(root, &source)?;
    let preview = board.preview_cli_import(&preview_input()?)?;
    let strategy = preview.spec_manifest[0]
        .preparation_review
        .as_ref()
        .and_then(|review| review.strategy_preview.as_ref())
        .ok_or("typed strategy")?;
    let proposal = strategy
        .native_plan_strategy_proposal
        .as_ref()
        .ok_or("native outcome proposal")?;
    assert_eq!(
        proposal.strategy,
        legion_contracts::workflow_board::WorkflowBoardPlanningStrategy::Outcomes
    );
    assert_eq!(proposal.granularity, None);
    assert_eq!(
        proposal.strategy_rationale,
        "Keep storage and reading separately inspectable."
    );
    assert_eq!(
        proposal.authority_boundary,
        legion_contracts::workflow_board::WorkflowBoardCliStrategyProposalBoundary::ProposalOnly
    );
    let groups = proposal
        .strategy_metadata
        .outcomes()
        .ok_or("typed groups")?;
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0].id, "store-result");
    assert_eq!(groups[0].statement, "Records survive restart.");
    assert_eq!(groups[0].criterion_ids, ["AC-01"]);
    assert_eq!(groups[0].task_ids, ["store"]);
    assert_eq!(groups[1].id, "read-result");
    assert_eq!(groups[1].statement, "Stored records can be read.");
    assert_eq!(groups[1].criterion_ids, ["AC-02"]);
    assert_eq!(groups[1].task_ids, ["read"]);
    assert!(!preview.can_apply);
    let refused = board.apply_cli_import(&serde_json::from_value(json!({"projectId":"proj-board-1","specId":"spec-integrity","expectedSourceDigest":preview.source_digest}))?).expect_err("proposal has no takeover authority");
    assert!(refused.message.contains("no native semantic mapping"));
    for invalid in [json!(["unknown"]), json!([]), json!(["store", "store"])] {
        source["strategy"]["outcomes"][0]["taskIds"] = invalid;
        write_preparation(root, &source)?;
        let invalid = board.preview_cli_import(&preview_input()?)?;
        let strategy = invalid.spec_manifest[0]
            .preparation_review
            .as_ref()
            .and_then(|review| review.strategy_preview.as_ref())
            .ok_or("invalid typed strategy")?;
        assert_eq!(strategy.native_plan_strategy_proposal, None);
        assert!(
            strategy
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.contains("native_outcome_scope"))
        );
    }

    source["strategy"] = complete_strategy;
    let path = root.join(".legion-cli/tasks/store.md");
    fs::write(
        &path,
        fs::read_to_string(&path)?.replace("specId: spec-integrity", "specId: foreign-spec"),
    )?;
    write_preparation(root, &source)?;
    let foreign = board.preview_cli_import(&preview_input()?)?;
    let strategy = foreign.spec_manifest[0]
        .preparation_review
        .as_ref()
        .and_then(|review| review.strategy_preview.as_ref())
        .ok_or("foreign scope")?;
    assert_eq!(strategy.native_plan_strategy_proposal, None);
    assert!(
        strategy
            .diagnostics
            .iter()
            .any(|message| message.contains("unknown current task store"))
    );
    Ok(())
}

#[test]
fn strategy_preview_preserves_outcomes_probe_order_and_retirement_identity() -> TestResult {
    let (_tmp, _orch, board, root) = setup_m2_board()?;
    let root = Path::new(&root);
    let mut source = preparation(root)?;
    source["strategy"] = json!({"kind":"risk-first","outcomes":[{"id":"outcome-restart","statement":"Retain records across restart","acceptanceIds":["AC-01"],"taskIds":["TSK-probe","TSK-dependent"]}],"risk":{"uncertainty":"Does restart lose records?","probeTaskId":"TSK-probe","dependentTaskIds":["TSK-dependent"]}});
    strategy_tasks(root, false)?;
    write_preparation(root, &source)?;
    let before = board.preview_cli_import(&preview_input()?)?;
    assert_eq!(
        before.spec_manifest[0]
            .preparation_review
            .as_ref()
            .and_then(|review| review.strategy_preview.as_ref())
            .and_then(|strategy| strategy.native_plan_strategy_proposal.as_ref()),
        None
    );
    let wire = serde_json::to_value(&before)?;
    let strategy = &wire["specManifest"][0]["preparationReview"]["strategyPreview"];
    assert_eq!(strategy["strategy"]["risk"]["probeTaskId"], "TSK-probe");
    assert!(strategy["strategy"]["rationale"].is_null());
    assert!(strategy["strategy"]["granularity"].is_null());
    assert!(strategy["diagnostics"].to_string().contains("risk_order"));
    strategy_tasks(root, true)?;
    let ordered = board.preview_cli_import(&preview_input()?)?;
    let ordered_wire = serde_json::to_value(&ordered)?;
    assert!(
        !ordered_wire["specManifest"][0]["preparationReview"]["strategyPreview"]["diagnostics"]
            .to_string()
            .contains("risk_order")
    );
    fs::write(root.join("consumer-transition.md"), "Consumer migrated")?;
    source["strategy"]["kind"] = json!("expand-contract");
    source["strategy"]["rationale"] = json!("Maintain compatibility");
    source["strategy"]["migration"] = json!({"compatibility":"Retain old entry point","transition":"Observe upgraded consumer","retirementTaskIds":["TSK-dependent"],"prerequisites":[{"path":"consumer-transition.md","digest":digest(b"Consumer migrated")}]});
    write_preparation(root, &source)?;
    let migration = board.preview_cli_import(&preview_input()?)?;
    let migration_wire = serde_json::to_value(&migration)?;
    let strategy = &migration_wire["specManifest"][0]["preparationReview"]["strategyPreview"];
    assert_eq!(
        strategy["strategy"]["migration"]["retirementTaskIds"][0],
        "TSK-dependent"
    );
    assert_eq!(
        strategy["strategy"]["migration"]["transition"],
        "Observe upgraded consumer"
    );
    assert_eq!(strategy["prerequisites"][0]["status"], "matches");
    fs::write(root.join("consumer-transition.md"), "Consumer not migrated")?;
    let changed = board.preview_cli_import(&preview_input()?)?;
    let changed_wire = serde_json::to_value(&changed)?;
    assert_eq!(
        changed_wire["specManifest"][0]["preparationReview"]["strategyPreview"]["prerequisites"][0]
            ["status"],
        "mismatch"
    );
    assert_ne!(migration.source_digest, changed.source_digest);
    let stale: WorkflowBoardApplyCliImportInput = serde_json::from_value(
        json!({"projectId":"proj-board-1","specId":"spec-integrity","expectedSourceDigest":migration.source_digest}),
    )?;
    assert!(
        board
            .apply_cli_import(&stale)
            .expect_err("prerequisite changed")
            .message
            .contains("changed since preview")
    );
    source["strategy"]["outcomes"][0]["acceptanceIds"] = json!(["unknown-criterion"]);
    source["strategy"]["outcomes"][0]["taskIds"] = json!(["unknown-task"]);
    source["strategy"]["migration"]["retirementTaskIds"] = json!(["unknown-retirement"]);
    source["strategy"]["migration"]["prerequisites"] = json!([{"path":"missing-transition.md","digest":digest(b"missing")},{"path":"../outside.md","digest":digest(b"outside")}]);
    write_preparation(root, &source)?;
    let invalid = serde_json::to_value(board.preview_cli_import(&preview_input()?)?)?;
    let invalid_strategy = &invalid["specManifest"][0]["preparationReview"]["strategyPreview"];
    for code in ["unknown_criterion", "unknown_task", "unknown_retirement"] {
        assert!(invalid_strategy["diagnostics"].to_string().contains(code));
    }
    assert_eq!(
        invalid_strategy["prerequisites"][0]["status"],
        "unavailable"
    );
    assert_eq!(invalid_strategy["prerequisites"][1]["status"], "invalid");
    assert_eq!(
        invalid["specManifest"][0]["preparationReview"]["sourceDocument"]["strategy"],
        source["strategy"]
    );
    assert!(!changed.can_apply);
    Ok(())
}

fn comparison_source() -> Value {
    json!({"id":" CMP-store ","decisionId":" D-store ","stageId":"architecture","alternatives":[
        {"id":"local","name":"Local store","behavior":"Store records on this device","usageExample":"Read a record while offline","constraints":["Single device"],"failureImplications":["Disk loss needs backup"],"testingApproach":"Restart and recovery checks","tradeoffs":["No service dependency"]},
        {"id":"remote","name":"Remote store","behavior":"Store records on a shared service","constraints":["Requires account access"],"failureImplications":["Network outage delays writes"],"testingApproach":"Real service roundtrip","tradeoffs":["Cross-device access"]}
    ],"recommendation":"Prefer local for the offline target"})
}

#[test]
fn comparison_preview_preserves_choices_history_and_refuses_missing_meaning() -> TestResult {
    let (_tmp, _orch, board, root) = setup_m2_board()?;
    let root = Path::new(&root);
    let mut source = preparation(root)?;
    let mut comparison = comparison_source();
    source["comparisons"] = json!([comparison]);
    let discuss_dir = root.join(".legion-cli/discuss");
    fs::create_dir_all(&discuss_dir)?;
    fs::write(
        discuss_dir.join("DISCUSS.md"),
        "---\nschemaVersion: legion-cli-discuss/v1\ndecisions: [{\"id\":\"D-store\",\"statement\":\"Where do records live?\",\"status\":\"proposed\"}]\n---\nCanonical decisions\n",
    )?;
    let history_dir = root.join(".legion-cli/workflow/spec-integrity/comparison-history");
    fs::create_dir_all(&history_dir)?;
    let history_path = history_dir.join(format!("{}.yaml", "a".repeat(64)));
    fs::write(&history_path, serde_json::to_string(&comparison)?)?;
    write_preparation(root, &source)?;
    let before = board.preview_cli_import(&preview_input()?)?;
    let wire = serde_json::to_value(&before)?;
    let preview = &wire["specManifest"][0]["preparationReview"]["comparisonPreview"];
    assert_original_comparison_preview(preview, &source, &comparison, &history_path)?;
    assert!(!before.can_apply);

    comparison["selectedOptionId"] = json!(" local ");
    comparison["rationale"] = json!("Offline availability is required");
    comparison["revisionCount"] = json!(1);
    source["comparisons"] = json!([comparison]);
    write_preparation(root, &source)?;
    let selected = board.preview_cli_import(&preview_input()?)?;
    let selected_wire = serde_json::to_value(&selected)?;
    assert_eq!(
        selected_wire["specManifest"][0]["preparationReview"]["comparisonPreview"]["comparisons"],
        source["comparisons"]
    );
    assert_ne!(before.source_digest, selected.source_digest);
    fs::write(&history_path, "{\"invalid\":true}")?;
    let history_changed = board.preview_cli_import(&preview_input()?)?;
    assert_ne!(selected.source_digest, history_changed.source_digest);
    let stale: WorkflowBoardApplyCliImportInput = serde_json::from_value(
        json!({"projectId":"proj-board-1","specId":"spec-integrity","expectedSourceDigest":selected.source_digest}),
    )?;
    assert!(
        board
            .apply_cli_import(&stale)
            .expect_err("history changed")
            .message
            .contains("changed since preview")
    );

    source["comparisons"][0]["decisionId"] = json!("unknown-decision");
    source["comparisons"][0]["stageId"] = json!("unknown-stage");
    source["comparisons"][0]["selectedOptionId"] = json!("unknown-option");
    source["comparisons"][0]["rationale"] = Value::Null;
    source["comparisons"][0]["alternatives"][1]["behavior"] =
        source["comparisons"][0]["alternatives"][0]["behavior"].clone();
    let repeated = source["comparisons"][0].clone();
    source["comparisons"] = json!([repeated.clone(), repeated]);
    write_preparation(root, &source)?;
    let invalid = serde_json::to_value(board.preview_cli_import(&preview_input()?)?)?;
    assert_invalid_comparison_preview(&invalid, &source);
    source
        .as_object_mut()
        .ok_or("source")?
        .remove("comparisons");
    write_preparation(root, &source)?;
    fs::write(&history_path, "alternatives: [unterminated")?;
    let history_only = serde_json::to_value(board.preview_cli_import(&preview_input()?)?)?;
    let preview = &history_only["specManifest"][0]["preparationReview"]["comparisonPreview"];
    assert_eq!(preview["comparisons"], json!([]));
    assert_eq!(
        preview["history"][0]["sourceText"],
        "alternatives: [unterminated"
    );
    for index in 0..33 {
        fs::write(history_dir.join(format!("revision-{index}.yaml")), "{}")?;
    }
    let bounded = serde_json::to_value(board.preview_cli_import(&preview_input()?)?)?;
    let preview = &bounded["specManifest"][0]["preparationReview"]["comparisonPreview"];
    assert_eq!(preview["historyTruncated"], true);
    assert!(preview["diagnostics"].to_string().contains("32 entries"));
    Ok(())
}

fn assert_original_comparison_preview(
    preview: &Value,
    source: &Value,
    comparison: &Value,
    history_path: &Path,
) -> TestResult {
    assert_eq!(preview["comparisons"], source["comparisons"]);
    assert_eq!(preview["authorityBoundary"], "historical_source");
    assert!(
        preview["diagnostics"]
            .to_string()
            .contains("selection_unrecorded")
    );
    assert!(
        !preview["diagnostics"]
            .to_string()
            .contains("decision_reference")
    );
    assert_eq!(preview["history"][0]["comparison"], *comparison);
    assert_eq!(preview["history"][0]["sourceDocument"], *comparison);
    assert_eq!(
        preview["history"][0]["sourceDigest"],
        legion_workflows::sha256_prefixed(&fs::read(history_path)?)
    );
    assert!(preview["comparisons"][0].get("selectedOptionId").is_none());
    assert!(
        preview["comparisons"][0]["alternatives"][1]
            .get("usageExample")
            .is_none()
    );
    Ok(())
}

fn assert_invalid_comparison_preview(invalid: &Value, source: &Value) {
    let preview = &invalid["specManifest"][0]["preparationReview"]["comparisonPreview"];
    assert!(
        preview["diagnostics"]
            .to_string()
            .contains("comparisons[0]: [comparison_structure]")
    );
    for code in [
        "unknown_stage",
        "decision_reference_unavailable",
        "unknown_selection",
        "missing_rationale",
        "indistinct_alternatives",
        "duplicate_comparison",
        "history_structure",
    ] {
        assert!(
            preview["diagnostics"].to_string().contains(code),
            "{preview}"
        );
    }
    assert_eq!(
        invalid["specManifest"][0]["preparationReview"]["sourceDocument"]["comparisons"],
        source["comparisons"]
    );
    assert_eq!(
        preview["history"][0]["sourceDocument"],
        json!({"invalid":true})
    );
}

#[test]
fn selected_spec_tasks_exclude_foreign_and_refuse_ambiguous_ownership() -> TestResult {
    let (_tmp, _orch, board, root) = setup_m2_board()?;
    let root = Path::new(&root);
    preparation(root)?;
    fs::create_dir_all(root.join(".legion-cli/specs/foreign-spec"))?;
    fs::write(
        root.join(".legion-cli/specs/foreign-spec/SPEC.md"),
        "# Foreign spec\n",
    )?;
    fs::create_dir_all(root.join(".legion-cli/tasks"))?;
    let selected = "---\nid: selected-task\nspecId: spec-integrity\ntitle: Selected\ncontract: {filesAllowed: [src/selected.rs]}\n---\nSelected task\n";
    let foreign = "---\nid: foreign-task\nspecId: foreign-spec\ntitle: Foreign\ncontract: {filesAllowed: [src/foreign.rs]}\n---\nForeign task\n";
    let selected_path = root.join(".legion-cli/tasks/selected-file.md");
    fs::write(&selected_path, selected)?;
    fs::write(root.join(".legion-cli/tasks/foreign-file.md"), foreign)?;
    let before = board.preview_cli_import(&preview_input()?)?;
    assert_eq!(
        before
            .tasks
            .iter()
            .map(|task| task.id.as_str())
            .collect::<Vec<_>>(),
        ["selected-task"]
    );
    fs::write(
        &selected_path,
        selected.replace("specId: spec-integrity\n", ""),
    )?;
    let ambiguous = board.preview_cli_import(&preview_input()?)?;
    assert!(!ambiguous.can_apply);
    assert!(
        ambiguous
            .refusal_reason
            .as_deref()
            .is_some_and(|reason| reason.contains("selected-file.md: specId"))
    );
    let apply = |digest: &str| -> Result<WorkflowBoardApplyCliImportInput, serde_json::Error> {
        serde_json::from_value(
            json!({"projectId":"proj-board-1","specId":"spec-integrity","expectedSourceDigest":digest,"modelSelection":support::replay_model()}),
        )
    };
    assert!(
        board
            .apply_cli_import(&apply(&ambiguous.source_digest)?)
            .is_err()
    );
    fs::write(
        &selected_path,
        selected.replace(
            "title: Selected",
            "blockedBy: [foreign-task]\ntitle: Selected",
        ),
    )?;
    let wrong_ref = board.preview_cli_import(&preview_input()?)?;
    assert!(
        wrong_ref
            .refusal_reason
            .as_deref()
            .is_some_and(|reason| reason.contains("selected-file.md: blockedBy"))
    );
    fs::write(&selected_path, selected)?;
    fs::write(
        root.join(".legion-cli/tasks/foreign-file.md"),
        format!("{foreign}Changed foreign content\n"),
    )?;
    let current = board.preview_cli_import(&preview_input()?)?;
    assert_ne!(before.source_digest, current.source_digest);
    assert!(
        board
            .apply_cli_import(&apply(&before.source_digest)?)
            .is_err()
    );
    let applied = board.apply_cli_import(&apply(&current.source_digest)?)?;
    assert_eq!(applied.card.plan.as_ref().ok_or("plan")?.tasks.len(), 1);
    assert_eq!(
        applied.card.plan.as_ref().ok_or("plan")?.tasks[0]
            .id
            .as_deref(),
        Some("selected-task")
    );
    Ok(())
}

#[tokio::test]
async fn adopted_draft_keeps_exact_task_scope_and_refuses_foreign_governing_references()
-> TestResult {
    let (_tmp, orch, board, root) = setup_m2_board()?;
    let root = Path::new(&root);
    let mut source = preparation(root)?;
    fs::create_dir_all(root.join(".legion-cli/specs/foreign-spec"))?;
    fs::write(
        root.join(".legion-cli/specs/foreign-spec/SPEC.md"),
        "# Foreign spec\n",
    )?;
    strategy_tasks(root, true)?;
    fs::write(
        root.join(".legion-cli/tasks/foreign-file.md"),
        "---\nid: foreign-task\nspecId: foreign-spec\ncontract: {filesAllowed: [src/foreign.rs]}\n---\nForeign task\n",
    )?;
    source["testingMethods"] = json!([{"taskId":"foreign-task","method":"existing-checks","behavior":"Foreign behavior","testInterface":"Foreign suite","limitations":[]}]);
    write_preparation(root, &source)?;
    let human = {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            legion_persistence::auth_mutations::IssueSessionInput::default()
                .with_subject("scope-owner"),
        )?
    };
    let bad = board.preview_cli_import(&preview_input()?)?;
    assert!(
        bad.refusal_reason
            .as_deref()
            .is_some_and(|reason| reason.contains("preparation.yaml: testingMethods[0].taskId"))
    );
    let proposal =
        |preview: &legion_contracts::workflow_board::WorkflowBoardPreviewCliImportResult| {
            preview
                .spec_manifest
                .iter()
                .find(|entry| entry.spec_id == "spec-integrity")
                .and_then(|entry| entry.preparation_review.as_ref())
                .and_then(|review| review.native_preparation_proposal.clone())
                .ok_or("proposal")
        };
    let input =
        |preview: &legion_contracts::workflow_board::WorkflowBoardPreviewCliImportResult| -> Result<
            legion_contracts::workflow_board::WorkflowBoardAdoptCliDraftInput,
            Box<dyn std::error::Error>,
        > {
            Ok(
                legion_contracts::workflow_board::WorkflowBoardAdoptCliDraftInput {
                    source: serde_json::from_value(
                        json!({"projectId":"proj-board-1","specId":"spec-integrity","expectedSourceDigest":preview.source_digest,"modelSelection":support::replay_model()}),
                    )?,
                    preparation_proposal: proposal(preview)?,
                },
            )
        };
    assert!(
        board
            .adopt_cli_draft_authenticated(&input(&bad)?, &human.subject, &human.session_id)
            .expect_err("foreign governing task")
            .message
            .contains("testingMethods[0].taskId")
    );
    source["testingMethods"][0]["taskId"] = json!("TSK-probe");
    write_preparation(root, &source)?;
    let good = board.preview_cli_import(&preview_input()?)?;
    let draft =
        board.adopt_cli_draft_authenticated(&input(&good)?, &human.subject, &human.session_id)?;
    let tasks = &draft.card.plan.as_ref().ok_or("plan")?.tasks;
    assert_eq!(tasks.len(), 2);
    assert!(
        tasks
            .iter()
            .all(|task| task.id.as_deref() != Some("foreign-task"))
    );
    let conn = orch.sink().db().lock().map_err(|_| "db")?;
    let foreign_count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM workflow_board_tasks WHERE task_id = 'foreign-task'",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(foreign_count, 0);
    Ok(())
}

#[test]
fn historical_approval_unknown_provenance_stays_unavailable() -> TestResult {
    for (fields, observed) in [
        ("", false),
        (
            "specFingerprint: malformed\napprovedAt: 2026-02-30T00:00:00Z\napprovedBy: []\n",
            false,
        ),
        (
            "specFingerprint: 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef\napprovedAt: 2026-11-28T00:00:00Z\napprovedBy: recorded-owner\n",
            true,
        ),
    ] {
        let (_tmp, orch, board, root) = setup_m2_board()?;
        let root = Path::new(&root);
        preparation(root)?;
        fs::create_dir_all(root.join(".legion-cli/workflow"))?;
        let bytes =
            format!("schemaVersion: legion-cli-spec-approval/v1\nspecId: spec-integrity\n{fields}");
        let path = root.join(".legion-cli/workflow/spec-approval.yaml");
        fs::write(&path, &bytes)?;
        fs::write(
            root.join(".legion-cli/workflow/plan-approval.yaml"),
            bytes
                .replace("legion-cli-spec-approval/v1", "legion-cli-plan-approval/v1")
                .replace("specFingerprint:", "planFingerprint:"),
        )?;
        fs::write(
            root.join(".legion-cli/plans/spec-integrity/review.md"),
            "Historical review text without attribution",
        )?;
        let preview = board.preview_cli_import(&preview_input()?)?;
        let review = preview
            .historical_receipts
            .iter()
            .find(|receipt| receipt.id == "hist-review-1")
            .ok_or("review receipt")?;
        assert_eq!(review.recorded_at, None);
        assert_eq!(review.recorded_by, None);
        assert_eq!(
            review.source_path,
            ".legion-cli/plans/spec-integrity/review.md"
        );
        let receipt = preview
            .historical_receipts
            .iter()
            .find(|receipt| receipt.id == "hist-apr-spec")
            .ok_or("receipt")?;
        assert_eq!(
            receipt.recorded_at.as_deref(),
            observed.then_some("2026-11-28T00:00:00Z")
        );
        assert_eq!(
            receipt.recorded_by.as_deref(),
            observed.then_some("recorded-owner")
        );
        assert!(receipt.requires_native_revalidation);
        let plan_receipt = preview
            .historical_receipts
            .iter()
            .find(|receipt| receipt.id == "hist-apr-plan")
            .ok_or("plan receipt")?;
        assert_eq!(plan_receipt.recorded_at, receipt.recorded_at);
        assert_eq!(plan_receipt.recorded_by, receipt.recorded_by);
        if !observed {
            assert!(receipt.summary.contains("missing or invalid"));
        }
        let input: WorkflowBoardApplyCliImportInput = serde_json::from_value(
            json!({"projectId":"proj-board-1","specId":"spec-integrity","expectedSourceDigest":preview.source_digest,"modelSelection":support::replay_model()}),
        )?;
        let imported = board.apply_cli_import(&input)?;
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        let (historical, current): (i64,i64) = conn.query_row("SELECT COUNT(*) FILTER (WHERE status='historical'), COUNT(*) FILTER (WHERE status='approved') FROM workflow_board_approvals WHERE card_id=?1", [imported.card.summary.card_id.as_str()], |row| Ok((row.get(0)?,row.get(1)?)))?;
        assert_eq!(historical, 2 * i64::from(observed));
        assert_eq!(current, 0);
        let completed: Option<String> = conn.query_row("SELECT completed_at FROM workflow_board_review_runs WHERE card_id=?1 AND status='historical'", [imported.card.summary.card_id.as_str()], |row|row.get(0))?;
        assert_eq!(completed, None);
        assert!(
            imported
                .card
                .review_report
                .as_ref()
                .is_some_and(|review| review.completed_at.is_none())
        );
        assert_eq!(fs::read_to_string(path)?, bytes);
    }
    Ok(())
}

#[test]
fn historical_execution_refuses_invented_results_and_unrelated_check_times() -> TestResult {
    type HistoricalExecutionEvidence = (
        Option<i64>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    );
    for (blocker, exact, exit_code) in [
        ("Blocked pending external decision", false, None),
        (
            "verification command failed with exit 7: node --test src/other.test.ts",
            false,
            None,
        ),
        (
            "verification command failed with exit 7: node --test src/probe.test.ts",
            true,
            Some(7),
        ),
        (
            "verification command failed: node --test src/probe.test.ts",
            true,
            None,
        ),
    ] {
        let (_tmp, orch, board, root) = setup_m2_board()?;
        let root = Path::new(&root);
        preparation(root)?;
        fs::create_dir_all(root.join(".legion-cli/tasks"))?;
        fs::write(
            root.join(".legion-cli/tasks/probe-file.md"),
            "---\nid: probe\nspecId: spec-integrity\nstatus: blocked\ncontract:\n  filesAllowed: [src/probe.test.ts]\n  verificationCommands: [node --test src/probe.test.ts]\n---\nAC-01\n",
        )?;
        fs::create_dir_all(root.join(".legion-cli/workflow"))?;
        let known_inputs = exact && exit_code.is_none();
        let observed = if known_inputs {
            "specFingerprint: 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef\nplanFingerprint: abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789\nexecutedAt: 2026-11-27T01:02:03Z\n"
        } else {
            ""
        };
        fs::write(
            root.join(".legion-cli/workflow/execution.yaml"),
            format!(
                "specId: spec-integrity\nstatus: blocked\nblocker: {blocker}\nupdatedAt: 2026-11-28T01:02:03Z\n{observed}"
            ),
        )?;
        let preview = board.preview_cli_import(&preview_input()?)?;
        let input: WorkflowBoardApplyCliImportInput = serde_json::from_value(
            json!({"projectId":"proj-board-1","specId":"spec-integrity","expectedSourceDigest":preview.source_digest,"modelSelection":support::replay_model()}),
        )?;
        let imported = board.apply_cli_import(&input)?;
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        let card_id = imported.card.summary.card_id.as_str();
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM workflow_board_check_receipts WHERE card_id=?1",
            [card_id],
            |row| row.get(0),
        )?;
        assert_eq!(count, i64::from(exact));
        let runs: i64 = conn.query_row("SELECT COUNT(*) FROM workflow_board_planned_checks WHERE card_id=?1 AND (last_run_at IS NOT NULL OR last_exit_code IS NOT NULL)", [card_id], |row|row.get(0))?;
        assert_eq!(runs, 0);
        if exact {
            let evidence: HistoricalExecutionEvidence = conn.query_row("SELECT exit_code, criterion_id, executed_at, spec_digest, plan_digest FROM workflow_board_check_receipts WHERE card_id=?1", [card_id], |row|Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?,row.get(4)?)))?;
            assert_eq!(evidence.0, exit_code);
            assert_eq!(evidence.1, None);
            assert_eq!(
                evidence.2.as_deref(),
                known_inputs.then_some("2026-11-27T01:02:03Z")
            );
            assert_eq!(
                evidence.3.as_deref(),
                known_inputs
                    .then_some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef")
            );
            assert_eq!(
                evidence.4.as_deref(),
                known_inputs
                    .then_some("abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789")
            );
        }
    }
    Ok(())
}

#[tokio::test]
async fn exact_equivalent_spec_mapping_enables_only_native_spec_approval() -> TestResult {
    use legion_persistence::workflow_board_repo::{
        cli_adoption_spec_mapping as mapping, decision_delegation::DecisionPrincipal,
    };
    let (_temp, orch, board, root) = setup_m2_board()?;
    let root = Path::new(&root);
    write_equivalent_spec_source(root)?;
    knowledge_mapping::prepare(&board, root)?;
    let preview = board.preview_cli_import(&preview_input()?)?;
    let input = legion_contracts::workflow_board::WorkflowBoardAdoptCliDraftInput {
        source: serde_json::from_value(
            json!({"projectId":"proj-board-1","specId":"spec-integrity","expectedSourceDigest":preview.source_digest,"modelSelection":support::replay_model()}),
        )?,
        preparation_proposal: preview.spec_manifest[0]
            .preparation_review
            .as_ref()
            .and_then(|r| r.native_preparation_proposal.clone())
            .ok_or("proposal")?,
    };
    let human = knowledge_mapping::issue_human(&orch)?;
    let adopted = board.adopt_cli_draft_authenticated(&input, &human.subject, &human.session_id)?;
    let draft = adopted
        .card
        .cli_import
        .as_ref()
        .and_then(|p| p.adoption.as_ref())
        .ok_or("adoption")?;
    let confirm = mapping::ConfirmSpecMappingInput {
        receipt_id: "operative-spec-map".into(),
        card_id: adopted.card_id.to_string(),
        expected_revision: i64::try_from(adopted.revision)?,
        expected_spec_digest: adopted.card.spec.spec_digest.clone().ok_or("digest")?,
        expected_manifest_digest: draft
            .spec_obligations
            .as_ref()
            .ok_or("manifest")?
            .digest
            .clone(),
        predecessor_receipt_id: None,
    };
    {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        assert_mapping_authority_and_forgery(
            &conn,
            &confirm,
            &human.subject,
            &human.session_id,
            &draft.adopted_at,
        )?;
        let card = legion_persistence::workflow_board_repo::get_card_detail(
            &conn,
            adopted.card_id.as_str(),
        )?;
        knowledge_mapping::assert_foreign_consumers(&card.card, draft)?;
        legion_persistence::workflow_board_repo::validate_spec_approval_m2_readiness(
            &conn,
            adopted.card_id.as_str(),
            &card.card.spec_json,
        )?;
    }
    let principal = DecisionPrincipal {
        subject: &human.subject,
        session: &human.session_id,
    };
    let mut runtime_confirm = confirm.clone();
    runtime_confirm.receipt_id = "runtime-confirmed".into();
    runtime_confirm.predecessor_receipt_id = Some("confirmed-after-copy".into());
    knowledge_mapping::assert_source_refusals(&board, root, &runtime_confirm, principal).await?;
    let mut wrong_subject = runtime_confirm.clone();
    wrong_subject.expected_spec_digest = "sha256:wrong".into();
    assert!(
        board
            .confirm_cli_spec_mapping(&wrong_subject, principal)
            .await
            .is_err()
    );
    board
        .confirm_cli_spec_mapping(&runtime_confirm, principal)
        .await?;
    let current = Box::pin(confirm_after_native_spec_edit(
        &board,
        &orch,
        &runtime_confirm,
        principal,
    ))
    .await?;
    let approved=board.approve_spec_authenticated(&serde_json::from_value(json!({"cardId":adopted.card_id,"expectedRevision":current.expected_revision,"expectedDigest":current.expected_spec_digest}))?,&human.subject,&human.session_id).await?;
    assert_eq!(
        approved.card.summary.stage,
        legion_contracts::workflow_board::WorkflowBoardStage::Plan
    );
    let conn = orch.sink().db().lock().map_err(|_| "db")?;
    assert_spec_mapping_approval_ancestry(&conn, adopted.card_id.as_str(), draft)?;
    Ok(())
}

fn assert_mapping_authority_and_forgery(
    conn: &rusqlite::Connection,
    input:&legion_persistence::workflow_board_repo::cli_adoption_spec_mapping::ConfirmSpecMappingInput,
    actor: &str,
    session: &str,
    now: &str,
) -> TestResult {
    use legion_persistence::workflow_board_repo::{
        cli_adoption_receipts as drafts, cli_adoption_spec_mapping as mapping,
        decision_delegation::DecisionPrincipal,
    };
    let principal = DecisionPrincipal {
        subject: actor,
        session,
    };
    assert!(
        mapping::confirm(
            conn,
            input,
            DecisionPrincipal {
                subject: actor,
                session: "foreign"
            },
            now
        )
        .is_err()
    );
    for failure in ["revision", "spec", "manifest"] {
        let mut changed = input.clone();
        match failure {
            "revision" => changed.expected_revision += 1,
            "spec" => changed.expected_spec_digest = "sha256:wrong".into(),
            _ => changed.expected_manifest_digest = "sha256:wrong".into(),
        }
        assert!(
            mapping::confirm(conn, &changed, principal, now).is_err(),
            "{failure}"
        );
    }
    let receipt = mapping::confirm(conn, input, principal, now)?;
    mapping::require_current(conn, &input.card_id)?;
    assert!(
        receipt.input.mapping_evidence["rows"]
            .as_array()
            .ok_or("evidence rows")?
            .iter()
            .any(|row| row["verdict"] == "DeferredToPlan")
    );
    let scopes: String = conn.query_row(
        "SELECT scopes FROM auth_sessions WHERE session_id=?1",
        [session],
        |r| r.get(0),
    )?;
    conn.execute(
        "UPDATE auth_sessions SET scopes='[]' WHERE session_id=?1",
        [session],
    )?;
    let mut revoked = input.clone();
    revoked.receipt_id = "revoked-confirmation".into();
    revoked.predecessor_receipt_id = Some(receipt.input.receipt_id.clone());
    assert!(mapping::confirm(conn, &revoked, principal, now).is_err());
    conn.execute(
        "UPDATE auth_sessions SET scopes=?2 WHERE session_id=?1",
        rusqlite::params![session, scopes],
    )?;
    conn.execute_batch("SAVEPOINT malformed_mapping_manifest")?;
    conn.execute("UPDATE workflow_board_cli_imports SET import_provenance_json=json_set(import_provenance_json,'$.adoption.specObligations.unavailableCount',1) WHERE card_id=?1",[&input.card_id])?;
    assert!(mapping::require_current(conn, &input.card_id).is_err());
    conn.execute_batch(
        "ROLLBACK TO malformed_mapping_manifest; RELEASE malformed_mapping_manifest",
    )?;

    let mut forged = receipt.input.clone();
    forged.receipt_id = "unconfirmed-copy".into();
    forged.predecessor_receipt_id = Some(receipt.input.receipt_id.clone());
    drafts::record(conn, &forged, principal, now)?;
    assert!(mapping::require_current(conn, &input.card_id).is_err());
    let mut confirmed = input.clone();
    confirmed.receipt_id = "confirmed-after-copy".into();
    confirmed.predecessor_receipt_id = Some(forged.receipt_id);
    mapping::confirm(conn, &confirmed, principal, now)?;
    Ok(())
}

async fn confirm_after_native_spec_edit(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    orch: &legion_orchestrator::Orchestrator,
    prior:&legion_persistence::workflow_board_repo::cli_adoption_spec_mapping::ConfirmSpecMappingInput,
    principal: legion_persistence::workflow_board_repo::decision_delegation::DecisionPrincipal<'_>,
) -> Result<
    legion_persistence::workflow_board_repo::cli_adoption_spec_mapping::ConfirmSpecMappingInput,
    Box<dyn std::error::Error>,
> {
    let edited=board.update_spec(&serde_json::from_value(json!({"cardId":prior.card_id,"expectedRevision":prior.expected_revision,"brief":"Changed native meaning"}))?).await?;
    {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        assert!(
            legion_persistence::workflow_board_repo::cli_adoption_spec_mapping::require_current(
                &conn,
                &prior.card_id
            )
            .is_err()
        );
    }
    let restored=board.update_spec(&serde_json::from_value(json!({"cardId":prior.card_id,"expectedRevision":edited.revision,"brief":"Preserve exact preparation inputs"}))?).await?;
    let mut current = prior.clone();
    current.receipt_id = "confirmed-after-edit".into();
    current.expected_revision = i64::try_from(restored.revision)?;
    current.expected_spec_digest = restored.spec_digest.ok_or("restored digest")?;
    current.predecessor_receipt_id = Some(prior.receipt_id.clone());
    assert!(
        board
            .confirm_cli_spec_mapping(prior, principal)
            .await
            .is_err()
    );
    board.confirm_cli_spec_mapping(&current, principal).await?;
    Ok(current)
}

fn write_equivalent_spec_source(root: &Path) -> TestResult {
    let mut source = preparation(root)?;
    source["strategy"] = json!({"kind":"outcomes","granularity":"standard","outcomes":[]});
    source["testingMethods"] = json!([]);
    source["specArtifacts"][0]["inputs"] = json!([]);
    source["specArtifacts"][0]["fields"] = json!({"goal":"Retain behavior","affectedPaths":"src","constraints":"Local only","assumptions":"Single process"});
    source["specArtifacts"][1]["fields"] = json!({"outcomes":"Retain output","invariants":"Existing output retained","acceptanceIds":"AC-01","qualityAttributes":"Bounded resource use"});
    fs::write(
        root.join(".legion-cli/specs/spec-integrity/SPEC.md"),
        "---\nschemaVersion: legion-cli-spec/v1\nworkflowPolicyVersion: 2\nid: spec-integrity\ntitle: Input integrity\nproblem: Preserve exact preparation inputs\ndecisions: []\nacceptance:\n  - id: AC-01\n    statement: Preserve input identity\n---\nContext.\n",
    )?;
    fs::create_dir_all(root.join(".legion-cli/discuss"))?;
    fs::write(
        root.join(".legion-cli/discuss/DISCUSS.md"),
        "---\nschemaVersion: legion-cli-discuss/v1\ndecisions: []\n---\n",
    )?;
    write_preparation(root, &source)?;
    Ok(())
}

fn assert_unapproved_historical_spec(
    card: &legion_contracts::workflow_board::WorkflowCardDetail,
) -> TestResult {
    let provenance = card.cli_import.as_ref().ok_or("import provenance")?;
    assert!(card.spec_approval.is_none());
    assert!(provenance.historical_receipts.iter().any(|receipt|
        receipt.kind == legion_contracts::workflow_board::WorkflowBoardCliImportHistoricalReceiptKind::SpecApproval
        && receipt.requires_native_revalidation));
    Ok(())
}

fn assert_spec_mapping_approval_ancestry(
    conn: &rusqlite::Connection,
    card: &str,
    draft: &legion_contracts::workflow_board::WorkflowBoardCliAdoptionDraft,
) -> TestResult {
    use legion_persistence::workflow_board_repo::cli_adoption_spec_mapping as mapping;
    assert!(
        legion_persistence::workflow_board_repo::cli_adoption::require_mapped(conn, card).is_err()
    );
    let bound:String=conn.query_row("SELECT json_extract(metadata_json,'$.cliSpecMapping.receiptId') FROM workflow_board_approvals WHERE card_id=?1 AND gate='spec' AND status='valid'",[card],|r|r.get(0))?;
    assert_eq!(bound, "confirmed-after-edit");
    let pending:String=conn.query_row("SELECT json_extract(metadata_json,'$.cliSpecMapping.pendingPlanManifestDigest') FROM workflow_board_approvals WHERE card_id=?1 AND gate='spec' AND status='valid'",[card],|r|r.get(0))?;
    assert_eq!(
        pending,
        draft
            .plan_obligations
            .as_ref()
            .ok_or("pending Plan source")?
            .digest
    );
    assert_eq!(
        mapping::require_approved(conn, card)?
            .ok_or("approved mapping")?
            .input
            .receipt_id,
        "confirmed-after-edit"
    );
    Ok(())
}

#[path = "workflow_board_cli_preparation_support/method_completion.rs"]
mod method_completion;

#[path = "workflow_board_cli_preparation_support/integration_completion.rs"]
mod integration_completion;

#[path = "workflow_board_cli_preparation_support/assurance_capture.rs"]
mod assurance_capture;
#[path = "workflow_board_objective_support/component_assurance.rs"]
mod component_assurance;

#[tokio::test]
async fn source_bound_component_assurance_uses_trusted_local_runtime() -> TestResult {
    Box::pin(component_assurance::prove_source_bound_component()).await
}
#[tokio::test]
async fn source_bound_component_assurance_preserves_task_check_alternative() -> TestResult {
    Box::pin(component_assurance::prove_source_bound_mixed()).await
}
#[tokio::test]
async fn source_bound_component_assurance_set_requires_every_independent_validator() -> TestResult {
    Box::pin(component_assurance::prove_source_bound_component_set()).await
}

#[tokio::test]
async fn source_bound_component_assurance_ships_only_with_current_assets() -> TestResult {
    Box::pin(component_assurance::prove_source_bound_component_ship()).await
}

#[path = "workflow_board_cli_preparation_support/mixed_completion.rs"]
mod mixed_completion;

#[tokio::test]
async fn source_bound_component_assurance_observes_exact_whole_file_knowledge() -> TestResult {
    Box::pin(component_assurance::prove_source_bound_knowledge()).await
}

#[tokio::test]
async fn source_bound_cli_verification_output_runs_only_explicit_owned_command() -> TestResult {
    Box::pin(component_assurance::prove_source_output_run()).await
}

#[path = "workflow_board_cli_preparation_support/title_reconciliation.rs"]
mod title_reconciliation;

#[path = "workflow_board_cli_preparation_support/takeover_recovery.rs"]
mod takeover_recovery;
#[test]
fn policy2_takeover_recovery_before_commit_is_atomic() -> TestResult {
    takeover_recovery::before_commit()
}
#[cfg(windows)]
#[test]
fn policy2_takeover_recovery_after_commit_partial_projection_is_durable() -> TestResult {
    takeover_recovery::partial_projection()
}

#[path = "workflow_board_cli_preparation_support/task_hierarchy.rs"]
mod task_hierarchy;
#[tokio::test]
async fn source_parent_relation_survives_native_plan_without_invented_dependency() -> TestResult {
    Box::pin(task_hierarchy::prove_parent_mapping()).await
}
#[test]
fn source_parent_cycle_refuses_native_takeover() -> TestResult {
    task_hierarchy::prove_cycle_refusal()
}

#[test]
fn source_parent_foreign_scope_refuses_native_takeover_without_owner() -> TestResult {
    task_hierarchy::prove_foreign_refusal()
}

#[path = "workflow_board_cli_preparation_support/historical_integration.rs"]
mod historical_integration;
