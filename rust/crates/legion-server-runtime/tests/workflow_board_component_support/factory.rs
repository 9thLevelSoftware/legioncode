use super::*;
use legion_contracts::workflow_board::{
    WorkflowBoardCliAdoptionDraft as Draft, WorkflowBoardCliAssuranceSource as Manifest,
    WorkflowBoardCliSourceInputManifest as Capture,
};
use legion_server_runtime::{
    workflow_board_component_assurance::factory::{CandidateSelection, candidate},
    workflow_board_component_catalog::CatalogEntry,
};
use serde_json::Value;
use std::fmt::Write as _;
fn hash(bytes: &[u8]) -> String {
    format!("sha256:{:x}", Sha256::digest(bytes))
}
fn encoded(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).expect("fixture JSON")
}
fn selected() -> CandidateSelection {
    CandidateSelection {
        plan_key: "plan".into(),
        method_key: "method".into(),
        criterion_id: "AC-01".into(),
        method_id: "price-method".into(),
        validator_id: "native-price".into(),
        asset_entry_id: "local-json".into(),
    }
}
struct Fixture {
    root: tempfile::TempDir,
    draft: Draft,
    manifest: Manifest,
    capture: Capture,
}
fn row(key: &str, path: &str, pointer: &str, kind: &str, payload: &Value, raw: &[u8]) -> Value {
    json!({"key":key,"sourcePath":path,"source":{"path":path,"digest":hash(raw)},"sourcePointer":pointer,"sourceSpecId":"SPEC-01","sourceSpec":null,"kind":kind,"schemaVersion":payload["schemaVersion"],"payloadDigest":hash(&encoded(payload)),"payload":payload,"validatorCount":null,"validators":[],"methods":[],"blockers":[]})
}
fn build_fixture(plan: &Value, approval: bool) -> Fixture {
    let root = tempfile::tempdir().expect("isolated source fixture");
    std::fs::create_dir_all(root.path().join(".legion-cli/workflow/SPEC-01"))
        .expect("fixture source dir");
    std::fs::create_dir(root.path().join("data")).expect("fixture product dir");
    std::fs::create_dir_all(root.path().join(".legion-cli/specs/SPEC-01"))
        .expect("fixture Spec dir");
    let spec_raw = b"---\nid: SPEC-01\n---\n# Product price\n";
    let spec_path = ".legion-cli/specs/SPEC-01/SPEC.md";
    std::fs::write(root.path().join(spec_path), spec_raw).expect("original Spec");
    std::fs::write(root.path().join("data/product.json"), br#"{"price":10}"#)
        .expect("fixture product");
    let plan_raw = plan
        .as_object()
        .expect("source plan")
        .iter()
        .fold(String::new(), |mut output, (key, value)| {
            writeln!(
                output,
                "{key}: {}",
                String::from_utf8(encoded(value)).expect("UTF8")
            )
            .expect("source YAML encoding");
            output
        })
        .into_bytes();
    let (_, method) = source_fixture();
    let method: Value = serde_json::from_slice(&method).expect("source method");
    let mapping = json!({"criterionId":"AC-01","taskIds":["TASK-01"],"methods":[method]});
    let prep = json!({"acceptanceMappings":[mapping]});
    let prep_raw = format!(
        "acceptanceMappings: {}\n",
        String::from_utf8(encoded(&prep["acceptanceMappings"])).expect("UTF8")
    )
    .into_bytes();
    let plan_path = ".legion-cli/workflow/assurance-plan.yaml";
    let prep_path = ".legion-cli/workflow/SPEC-01/preparation.yaml";
    std::fs::write(root.path().join(plan_path), &plan_raw).expect("actual YAML plan");
    std::fs::write(root.path().join(prep_path), &prep_raw).expect("actual YAML preparation");
    let mut rows = vec![
        row("plan", plan_path, "", "plan", plan, &plan_raw),
        row(
            "method",
            prep_path,
            "/acceptanceMappings/0",
            "acceptanceMethod",
            &mapping,
            &prep_raw,
        ),
    ];
    let mut files = vec![
        json!({"path":plan_path,"digest":hash(&plan_raw)}),
        json!({"path":prep_path,"digest":hash(&prep_raw)}),
    ];
    if approval {
        let path = ".legion-cli/workflow/assurance-approval.yaml";
        let value = json!({"schemaVersion":"legion-cli-assurance-approval/v1","specId":"SPEC-01","approvedAt":"historical-untrusted","nativeHost":{"hostPath":"C:/credentials/evil.exe"}});
        let raw = format!(
            "schemaVersion: legion-cli-assurance-approval/v1\nspecId: SPEC-01\napprovedAt: historical-untrusted\nnativeHost: {}\n",
            value["nativeHost"]
        );
        std::fs::write(root.path().join(path), &raw).expect("historical approval YAML");
        rows.push(row(
            "old-approval",
            path,
            "",
            "approval",
            &value,
            raw.as_bytes(),
        ));
        files.push(json!({"path":path,"digest":hash(raw.as_bytes())}));
    }
    let spec_identity = json!({"path":spec_path,"digest":hash(spec_raw)});
    for row in &mut rows {
        row["sourceSpec"] = spec_identity.clone();
    }
    files.push(spec_identity);
    let source_digest = hash(b"server-scanned-source-subject");
    let mut manifest:Manifest=serde_json::from_value(json!({"schemaVersion":"legioncode-cli-assurance-source/v1","sourceDigest":source_digest,"specId":"SPEC-01","records":rows,"unavailableCount":0,"omittedSourceCount":0,"omittedSourcesDigest":null,"digest":""})).expect("captured manifest");
    manifest.digest = hash(&serde_json::to_vec(&manifest).expect("manifest encoding"));
    let capture:Capture=serde_json::from_value(json!({"captureVersion":1,"sourceDigest":source_digest,"fileCount":files.len(),"omittedFileCount":0,"files":files})).expect("source inventory");
    let draft:Draft=serde_json::from_value(json!({"schemaVersion":"legioncode-cli-adoption/v1","sourceDigest":source_digest,"preparationProposalDigest":hash(b"proposal"),"preparationSource":{"path":prep_path,"digest":hash(&prep_raw),"schemaVersion":"legion-cli-preparation/v1","assessmentSchemaVersion":"legion-cli-assessment/v1","policyVersion":2,"specId":"SPEC-01","inputFingerprint":hash(b"inputs"),"predecessorSpecId":null},"artifactIdentityRule":"native-draft","adoptedBy":"human","adoptedAt":"2026-11-29T00:00:00Z","authorityDigest":hash(b"authority"),"blockers":[],"assuranceSource":manifest})).expect("persisted draft");
    Fixture {
        root,
        draft,
        manifest,
        capture,
    }
}
#[test]
fn exact_supported_draft_is_pending_without_any_operator_assets() {
    use legion_server_runtime::workflow_board_component_assurance::factory::draft_selection;
    let (plan, _) = source_fixture();
    let plan: Value = serde_json::from_slice(&plan).expect("original Plan");
    let fixture = build_fixture(&plan, true);
    let selected = draft_selection(&fixture.draft).expect("source-only pending shape");
    assert_eq!(selected.phase, "awaitingNativeAssetBinding");
    assert_eq!(selected.plan_key, "plan");
    assert_eq!(selected.method_key, "method");
    assert_eq!(selected.criterion_id, "AC-01");
    assert_eq!(selected.validator_id, "native-price");
    let mut malformed = plan.clone();
    malformed["validators"][0]["configuration"]["assertions"][0]["predicate"]["op"] =
        json!("shell");
    assert!(draft_selection(&build_fixture(&malformed, false).draft).is_err());
    let mut foreign = plan;
    foreign["specId"] = json!("OTHER");
    assert!(draft_selection(&build_fixture(&foreign, false).draft).is_err());
}
#[test]
fn original_yaml_membership_confined_capture_and_fresh_postprocess_identity() {
    let Some(assets) = assets() else {
        eprintln!("SOURCE_FACTORY_PROOF unavailable trusted asset fixture");
        return;
    };
    if !cfg!(windows) {
        return;
    }
    let catalog = CatalogEntry {
        digest: "a".repeat(64),
        assets,
    };
    legion_server_runtime::workflow_board_component_assurance::verify_component_assets(
        &catalog.assets,
    )
    .expect("as-of pinned bytes without spawning host");
    let mut substituted_assets = catalog.assets.clone();
    substituted_assets.identity.host_sha256 = "0".repeat(64);
    assert!(
        legion_server_runtime::workflow_board_component_assurance::verify_component_assets(
            &substituted_assets
        )
        .is_err()
    );
    let (plan, _) = source_fixture();
    let plan: Value = serde_json::from_slice(&plan).expect("source plan");
    let fixture = build_fixture(&plan, true);
    let candidate = candidate(
        fixture.root.path(),
        &fixture.draft,
        &fixture.manifest,
        &fixture.capture,
        selected(),
        &catalog,
    )
    .expect("actual source candidate");
    let before = candidate.capture().expect("fresh filesystem packet");
    candidate
        .require_unchanged(&before.checkpoint())
        .expect("unchanged endpoints");
    let snapshot = before.source_snapshot_digest.clone();
    let checkpoint = before.checkpoint();
    let (assets, input) = before.prepared.into_collector_input();
    assert_eq!(
        collect_component(Some(&assets), input).status,
        ComponentStatus::Passed
    );
    candidate
        .require_unchanged(&checkpoint)
        .expect("unchanged after actual component process");
    assert_eq!(candidate.historical_approval_count(), 1);
    assert_eq!(
        candidate
            .capture()
            .expect("after actual process")
            .source_snapshot_digest,
        snapshot
    );
    std::fs::write(
        fixture.root.path().join("data/product.json"),
        br#"{"price":-1}"#,
    )
    .expect("actual changed input");
    assert_ne!(
        candidate
            .capture()
            .expect("fresh changed packet")
            .source_snapshot_digest,
        snapshot
    );
    factory_negatives(&plan, &catalog);
    eprintln!(
        "SOURCE_FACTORY_PROOF actual YAML+historical sidecar, trusted host, exact source/input drift and credentials/scope refusal"
    );
}
fn factory_negatives(plan: &Value, catalog: &CatalogEntry) {
    let mut foreign = plan.clone();
    foreign["specId"] = json!("OTHER");
    let fixture = build_fixture(&foreign, false);
    assert!(
        candidate(
            fixture.root.path(),
            &fixture.draft,
            &fixture.manifest,
            &fixture.capture,
            selected(),
            catalog
        )
        .is_err()
    );
    for path in [
        "config/credentials.json",
        "config/.env",
        "../data/product.json",
        "C:/credentials/key.pem",
    ] {
        let mut credential = plan.clone();
        credential["validators"][0]["inputFiles"] = json!([path]);
        let fixture = build_fixture(&credential, false);
        assert!(
            candidate(
                fixture.root.path(),
                &fixture.draft,
                &fixture.manifest,
                &fixture.capture,
                selected(),
                catalog
            )
            .is_err()
        );
    }
    let fixture = build_fixture(plan, false);
    let candidate = candidate(
        fixture.root.path(),
        &fixture.draft,
        &fixture.manifest,
        &fixture.capture,
        selected(),
        catalog,
    )
    .expect("candidate");
    let before = candidate.capture().expect("packet");
    std::fs::write(
        fixture.root.path().join("data/product.json"),
        br#"{"price":12}"#,
    )
    .expect("changed bytes");
    assert!(candidate.require_unchanged(&before.checkpoint()).is_err());
    let external = tempfile::NamedTempFile::new().expect("external owned fixture file");
    std::fs::write(external.path(), br#"{"price":10}"#).expect("external fixture bytes");
    let product_path = fixture.root.path().join("data/product.json");
    std::fs::remove_file(&product_path).expect("replace owned fixture input");
    std::fs::hard_link(external.path(), &product_path).expect("actual hardlink alias");
    let refused = candidate
        .capture()
        .expect_err("hardlink alias must never enter a packet");
    assert!(refused.contains("Hard-linked"), "{refused}");
    std::fs::write(
        fixture
            .root
            .path()
            .join(".legion-cli/workflow/assurance-plan.yaml"),
        "schemaVersion: changed\n",
    )
    .expect("source drift");
    assert!(candidate.capture().is_err());
}
