#![forbid(unsafe_code)]
#[path = "workflow_board_cli_preparation_tests/fixtures.rs"]
mod fixtures;
use fixtures::{
    assert_spec_mapping_approval_ancestry, assert_unapproved_historical_spec,
    confirm_after_native_spec_edit, write_equivalent_spec_source,
};

#[path = "workflow_board_cli_preparation_tests/comparison_preview_preserves_choices_cases.rs"]
mod comparison_preview_preserves_choices_cases;
#[path = "workflow_board_cli_preparation_tests/exact_equivalent_spec_mapping_cases.rs"]
mod exact_equivalent_spec_mapping_cases;
#[path = "workflow_board_cli_preparation_tests/explicit_predecessor_chain_preserves_cases.rs"]
mod explicit_predecessor_chain_preserves_cases;
#[path = "workflow_board_cli_preparation_tests/policy_two_receipt_preserves_cases.rs"]
mod policy_two_receipt_preserves_cases;

#[path = "workflow_board_cli_preparation_support/knowledge_mapping.rs"]
mod knowledge_mapping;
#[path = "workflow_board_cli_preparation_support/spec_lineage.rs"]
mod spec_lineage;

#[path = "workflow_board_cli_preparation_support/ordered_mapping.rs"]
mod ordered_mapping;

#[path = "workflow_board_cli_preparation_support/expand_mapping.rs"]
mod expand_mapping;

#[path = "workflow_board_cli_preparation_support/adoption_archive.rs"]
mod adoption_archive;
#[path = "workflow_board_cli_preparation_support/risk_mapping.rs"]
mod risk_mapping;
#[path = "workflow_board_cli_preparation_support/source_drift.rs"]
mod source_drift;

#[path = "workflow_board_cli_preparation_support/adoption_compatibility.rs"]
mod adoption_compatibility_support;

#[path = "workflow_board_cli_preparation_support/decision_mapping.rs"]
mod decision_mapping_support;

#[path = "workflow_board_m2_support/mod.rs"]
mod support;
#[path = "workflow_board_unchanged_support/mod.rs"]
mod unchanged_support;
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

#[path = "workflow_board_cli_preparation_support/plan_mapping.rs"]
mod plan_mapping;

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

fn comparison_source() -> Value {
    json!({"id":" CMP-store ","decisionId":" D-store ","stageId":"architecture","alternatives":[
        {"id":"local","name":"Local store","behavior":"Store records on this device","usageExample":"Read a record while offline","constraints":["Single device"],"failureImplications":["Disk loss needs backup"],"testingApproach":"Restart and recovery checks","tradeoffs":["No service dependency"]},
        {"id":"remote","name":"Remote store","behavior":"Store records on a shared service","constraints":["Requires account access"],"failureImplications":["Network outage delays writes"],"testingApproach":"Real service roundtrip","tradeoffs":["Cross-device access"]}
    ],"recommendation":"Prefer local for the offline target"})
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

#[path = "workflow_board_cli_preparation_support/method_completion.rs"]
mod method_completion;

#[path = "workflow_board_cli_preparation_support/integration_completion.rs"]
mod integration_completion;

#[path = "workflow_board_cli_preparation_support/assurance_capture.rs"]
mod assurance_capture;
#[path = "workflow_board_objective_support/component_assurance.rs"]
mod component_assurance;

#[path = "workflow_board_cli_preparation_support/mixed_completion.rs"]
mod mixed_completion;

#[path = "workflow_board_cli_preparation_support/title_reconciliation.rs"]
mod title_reconciliation;

#[path = "workflow_board_cli_preparation_support/takeover_recovery.rs"]
mod takeover_recovery;

#[path = "workflow_board_cli_preparation_support/task_hierarchy.rs"]
mod task_hierarchy;

#[path = "workflow_board_cli_preparation_support/historical_integration.rs"]
mod historical_integration;
