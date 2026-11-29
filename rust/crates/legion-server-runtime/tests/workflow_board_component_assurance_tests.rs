#![forbid(unsafe_code)]
use legion_server_runtime::workflow_board_component_assurance::{
    ComponentInput, ComponentLifecycle, ComponentStatus, DeclaredComponentFile,
    ExpectedComponentHost, JSON_CONTRACT_SHA256, NativeGuard, ObservationStatus, SETTINGS_SHA256,
    TrustedComponentAssets, ValidatorStatus, collect_component,
};
use serde_json::json;
use sha2::{Digest as _, Sha256};
use std::path::PathBuf;
#[path = "workflow_board_component_support/factory.rs"]
mod factory;

fn source_fixture() -> (Vec<u8>, Vec<u8>) {
    let plan = json!({"schemaVersion":"legion-cli-assurance-plan/v1","specId":"SPEC-01","acceptanceIds":["AC-01"],"taskIds":["TASK-01"],
        "security":{"mode":"adapter-default","sources":[],"sinks":[],"transformations":[],"tasks":[],"externalCalls":[]},"knowledge":[],
        "validators":[{"id":"native-price","extensionRef":"extension:json-contract","extensionCheckId":"json-contract","componentSha256":JSON_CONTRACT_SHA256,
            "inputUnitIds":[],"inputFiles":["data/product.json"],"acceptanceIds":["AC-01"],"configuration":input(b"").configuration}],"delivery":{"artifacts":[]}});
    let method = json!({"id":"price-method","kind":"assurance","validatorId":"native-price","expectedObservation":"Price is positive."});
    (
        serde_json::to_vec(&plan).expect("valid isolated source fixture"),
        serde_json::to_vec(&method).expect("valid isolated source fixture"),
    )
}
fn selection(
    plan: &[u8],
    method: &[u8],
) -> legion_server_runtime::workflow_board_component_assurance::source::SourceSelection {
    legion_server_runtime::workflow_board_component_assurance::source::SourceSelection {
        spec_id: "SPEC-01".into(),
        criterion_id: "AC-01".into(),
        validator_id: "native-price".into(),
        method_id: "price-method".into(),
        plan_sha256: format!("{:x}", Sha256::digest(plan)),
        method_sha256: format!("{:x}", Sha256::digest(method)),
        catalog_sha256: "a".repeat(64),
    }
}

#[test]
fn exact_source_adapter_builds_owned_packet_and_refuses_scope_and_semantic_substitution() {
    use legion_server_runtime::workflow_board_component_assurance::source::validate_source;
    let Some(assets) = assets() else {
        assert_eq!(
            collect_component(None, input(b"{}")).status,
            ComponentStatus::Unavailable
        );
        eprintln!("SOURCE_ADAPTER_PROOF unavailable: trusted asset fixture root not configured");
        return;
    };
    if !cfg!(windows) {
        return;
    }
    let directory = tempfile::tempdir().expect("valid isolated source fixture");
    let (plan, method) = source_fixture();
    std::fs::create_dir(directory.path().join("data")).expect("valid isolated source fixture");
    std::fs::write(directory.path().join("assurance-plan.json"), &plan)
        .expect("valid isolated source fixture");
    std::fs::write(
        directory.path().join("data/product.json"),
        br#"{"price":10}"#,
    )
    .expect("valid isolated source fixture");
    let observed = std::fs::read(directory.path().join("assurance-plan.json"))
        .expect("valid isolated source fixture");
    let files = input(
        &std::fs::read(directory.path().join("data/product.json"))
            .expect("valid isolated source fixture"),
    )
    .files;
    let prepared = validate_source(
        &observed,
        &method,
        selection(&plan, &method),
        &assets,
        &"a".repeat(64),
    )
    .expect("valid isolated source fixture")
    .build(files)
    .expect("valid isolated source fixture");
    let original_packet = prepared.packet().to_vec();
    let packet_digest = prepared.packet_sha256();
    std::fs::write(
        directory.path().join("data/product.json"),
        br#"{"price":-1}"#,
    )
    .expect("valid isolated source fixture");
    assert_eq!(prepared.packet(), original_packet);
    let (trusted, input) = prepared.into_collector_input();
    let collected = collect_component(Some(&trusted), input);
    assert_eq!(
        collected.status,
        ComponentStatus::Passed,
        "{:?}",
        collected.reason
    );
    assert_eq!(
        collected.packet_digest.as_deref(),
        Some(packet_digest.as_str())
    );
    let changed = input_fixture_file(directory.path());
    let fresh = validate_source(
        &plan,
        &method,
        selection(&plan, &method),
        &assets,
        &"a".repeat(64),
    )
    .expect("valid isolated source fixture")
    .build(changed)
    .expect("valid isolated source fixture");
    assert_ne!(fresh.packet_sha256(), packet_digest);
    let (trusted, input) = fresh.into_collector_input();
    assert_eq!(
        collect_component(Some(&trusted), input).status,
        ComponentStatus::Failed
    );
    source_negatives(&plan, &method, &assets);
    eprintln!(
        "SOURCE_ADAPTER_PROOF exact source+method, owned packet, real host pass/fail, no imported proof"
    );
}
fn source_negatives(plan: &[u8], method: &[u8], assets: &TrustedComponentAssets) {
    use legion_server_runtime::workflow_board_component_assurance::source::validate_source;
    let mut wrong = selection(plan, method);
    wrong.spec_id = "foreign-spec".into();
    assert!(validate_source(plan, method, wrong, assets, &"a".repeat(64)).is_err());
    let mut wrong = selection(plan, method);
    wrong.method_id = "foreign-method".into();
    assert!(validate_source(plan, method, wrong, assets, &"a".repeat(64)).is_err());
    assert!(
        validate_source(
            plan,
            method,
            selection(plan, method),
            assets,
            &"a".repeat(64)
        )
        .expect("valid isolated source fixture")
        .build(vec![])
        .is_err()
    );
    assert!(
        validate_source(
            plan,
            method,
            selection(plan, method),
            assets,
            &"b".repeat(64)
        )
        .is_err()
    );
    for (field, value) in [
        ("knowledge", json!([{"id":"unused"}])),
        (
            "security",
            json!({"mode":"information-flow","sources":[],"sinks":[],"transformations":[],"tasks":[],"externalCalls":[]}),
        ),
        (
            "delivery",
            json!({"artifacts":[{"name":"artifact","path":"data/product.json"}]}),
        ),
    ] {
        let mut changed: serde_json::Value =
            serde_json::from_slice(plan).expect("valid isolated source fixture");
        changed[field] = value;
        let bytes = serde_json::to_vec(&changed).expect("valid isolated source fixture");
        assert!(
            validate_source(
                &bytes,
                method,
                selection(&bytes, method),
                assets,
                &"a".repeat(64)
            )
            .is_err()
        );
    }
    let mut changed = plan.to_vec();
    changed.push(b' ');
    assert!(
        validate_source(
            &changed,
            method,
            selection(plan, method),
            assets,
            &"a".repeat(64)
        )
        .is_err()
    );
}
fn input_fixture_file(root: &std::path::Path) -> Vec<DeclaredComponentFile> {
    input(&std::fs::read(root.join("data/product.json")).expect("valid isolated source fixture"))
        .files
}

fn input(bytes: &[u8]) -> ComponentInput {
    ComponentInput {
        knowledge: None,
        project_check_id: "native-price".into(),
        acceptance_ids: vec!["AC-01".into()],
        configuration: json!({"assertions":[{"id":"price-positive","predicate":{"file":"data/product.json","pointer":"/price","op":"gt","expected":0}}]}),
        files: vec![DeclaredComponentFile {
            path: "data/product.json".into(),
            mode: "100644".into(),
            bytes: bytes.into(),
        }],
    }
}
fn assets() -> Option<TrustedComponentAssets> {
    let root = PathBuf::from(std::env::var_os("LEGIONCODE_COMPONENT_ASSET_ROOT")?);
    Some(TrustedComponentAssets {
        host_path: root
            .join("packages/sandbox/dist/native/x86_64-pc-windows-msvc/legion-wasi-host.exe"),
        component_path: root.join("extensions/json-contract/assets/json-contract.wasm"),
        component_sha256: JSON_CONTRACT_SHA256.into(),
        identity: ExpectedComponentHost {
            host_sha256: "729eb3e9454127962a4224e3b1477374618f4757fd022d5974a1427f1a039b96".into(),
            host_bytes: 10_070_528,
            version: "0.0.0".into(),
            abi: "legion-validator/v1".into(),
            target: "x86_64-pc-windows-msvc".into(),
            settings_digest: SETTINGS_SHA256.into(),
            guard: NativeGuard::WindowsJobCommitted,
            guard_verified: true,
        },
    })
}
#[test]
fn absent_assets_are_explicitly_unavailable_without_fallback() {
    let unavailable = collect_component(None, input(br#"{"price":10}"#));
    assert_eq!(unavailable.status, ComponentStatus::Unavailable);
    assert_eq!(unavailable.lifecycle, ComponentLifecycle::NotStarted);
    assert!(unavailable.output.is_none());
    assert!(unavailable.runtime.is_none());
    assert!(
        unavailable
            .reason
            .as_deref()
            .is_some_and(|reason| reason.contains("not configured"))
    );
}
#[test]
fn configured_real_host_preserves_pass_failure_and_duplicate_json_error() {
    let configured = assets();
    let passed = collect_component(configured.as_ref(), input(br#"{"price":10}"#));
    let Some(configured) = configured else {
        assert_eq!(passed.status, ComponentStatus::Unavailable);
        eprintln!(
            "COMPONENT_COLLECTOR_PROOF unavailable: trusted asset fixture root not configured"
        );
        return;
    };
    if !cfg!(windows) {
        assert_eq!(passed.status, ComponentStatus::Unavailable);
        assert_eq!(passed.lifecycle, ComponentLifecycle::NotStarted);
        return;
    }
    assert_eq!(
        passed.status,
        ComponentStatus::Passed,
        "{:?}",
        passed.reason
    );
    assert_eq!(passed.lifecycle, ComponentLifecycle::Settled);
    assert_eq!(passed.runtime.as_ref(), Some(&configured.identity));
    assert_eq!(passed.module_sha256.as_deref(), Some(JSON_CONTRACT_SHA256));
    assert!(
        passed
            .packet_digest
            .as_ref()
            .is_some_and(|digest| digest.len() == 64)
    );
    let output = passed.output.expect("actual structured result");
    assert_eq!(output.check_id, "json-contract");
    assert_eq!(output.status, ValidatorStatus::Passed);
    assert_eq!(output.observations[0].status, ObservationStatus::Passed);
    let failed = collect_component(Some(&configured), input(br#"{"price":-1}"#));
    assert_eq!(
        failed.status,
        ComponentStatus::Failed,
        "{:?}",
        failed.reason
    );
    assert_eq!(failed.lifecycle, ComponentLifecycle::Settled);
    assert_eq!(
        failed
            .output
            .expect("actual failed validator output")
            .status,
        ValidatorStatus::Failed
    );
    let duplicate = collect_component(Some(&configured), input(br#"{"price":10,"price":-1}"#));
    assert_eq!(
        duplicate.status,
        ComponentStatus::Failed,
        "{:?}",
        duplicate.reason
    );
    assert!(
        duplicate
            .output
            .expect("actual strict JSON failure")
            .observations
            .iter()
            .any(|observation| observation.status == ObservationStatus::Error)
    );
    eprintln!(
        "COMPONENT_COLLECTOR_PROOF host={} module={} target={} actual=passed,failed,duplicate-json-error",
        configured.identity.host_sha256, configured.component_sha256, configured.identity.target
    );
}
#[test]
fn declared_paths_and_asset_identity_fail_closed_before_validation() {
    let Some(mut configured) = assets() else {
        assert_eq!(
            collect_component(None, input(b"{}")).status,
            ComponentStatus::Unavailable
        );
        return;
    };
    let mut bad = input(b"{}");
    bad.files[0].path = ".legion-cli/workflow/assurance.yaml".into();
    let rejected = collect_component(Some(&configured), bad);
    assert_eq!(rejected.status, ComponentStatus::Unavailable);
    assert_eq!(rejected.lifecycle, ComponentLifecycle::NotStarted);
    configured.component_sha256 = "0".repeat(64);
    assert_eq!(
        collect_component(Some(&configured), input(b"{}")).lifecycle,
        ComponentLifecycle::NotStarted
    );
    configured.component_sha256 = JSON_CONTRACT_SHA256.into();
    configured.identity.host_sha256 = "0".repeat(64);
    let wrong_host = collect_component(Some(&configured), input(b"{}"));
    assert_eq!(wrong_host.status, ComponentStatus::Unavailable);
    assert_eq!(wrong_host.lifecycle, ComponentLifecycle::NotStarted);
}
#[test]
fn pinned_binary_probe_must_match_the_expected_identity() {
    let Some(mut configured) = assets() else {
        assert_eq!(
            collect_component(None, input(b"{}")).status,
            ComponentStatus::Unavailable
        );
        return;
    };
    configured.identity.version = "999.0.0".into();
    let wrong = collect_component(Some(&configured), input(b"{}"));
    assert_eq!(wrong.status, ComponentStatus::Unavailable);
    if cfg!(windows) {
        assert_eq!(
            wrong.lifecycle,
            ComponentLifecycle::Settled,
            "{:?}",
            wrong.reason
        );
        assert!(
            wrong
                .reason
                .as_deref()
                .is_some_and(|reason| reason.contains("probe differs")),
            "{:?}",
            wrong.reason
        );
    }
    assert!(wrong.output.is_none());
    assert!(wrong.runtime.is_none());
}
