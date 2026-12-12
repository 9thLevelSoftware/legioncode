use super::*;

#[tokio::test]
async fn explicit_predecessor_chain_preserves_source_scope_through_native_spec_approval()
-> TestResult {
    Box::pin(spec_lineage::prove_lineage()).await
}

#[tokio::test]
async fn test_first_adoption_requires_explicit_ordered_native_evidence() -> TestResult {
    Box::pin(ordered_mapping::prove_ordered_mapping("test-first")).await
}

#[tokio::test]
async fn regression_first_adoption_requires_explicit_ordered_native_evidence() -> TestResult {
    Box::pin(ordered_mapping::prove_ordered_mapping("regression-first")).await
}

#[tokio::test]
async fn expand_contract_adoption_requires_exact_native_retirement_augmentation() -> TestResult {
    Box::pin(expand_mapping::prove_expand_mapping()).await
}

#[tokio::test]
async fn risk_first_adoption_requires_explicit_exact_probe_exit() -> TestResult {
    Box::pin(risk_mapping::prove_risk_mapping()).await
}

#[tokio::test]
async fn governed_spec_approval_refuses_cli_only_source_drift_until_exact_restore() -> TestResult {
    Box::pin(source_drift::prove_source_only_drift()).await
}

#[tokio::test]
async fn whole_source_adoption_assessment_is_exact_and_read_only() -> TestResult {
    adoption_compatibility_support::prove_assessment()
}

#[tokio::test]
async fn structured_source_decisions_require_fresh_native_authority() -> TestResult {
    Box::pin(decision_mapping_support::prove_mapping()).await
}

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
