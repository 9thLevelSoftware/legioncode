//! Wire-parity, roundtrip, optional/null rejection, and 4-way permission tests for `workbench`.

use legion_contracts::environment::{
    EnvironmentCapabilities, ExecutionEnvironmentDescriptor, PlatformArch, PlatformInfo, PlatformOs,
};
use legion_contracts::ids::EnvironmentId;
use legion_contracts::permissions::{
    EnvironmentScope, WsMethod, required_scopes_for_rpc, requires_human_client_caller,
    server_required_scope_for_ws_method, server_required_scopes_for_rpc,
};
use legion_contracts::workbench::{
    ArchiveBundleRecord, ContextPackReport, HarnessHealthReport, HermesYamlImportInput,
    HermesYamlImportResult, LessonProposal, RuntimeQualificationRecord, WORKBENCH_WS_METHODS,
    WorkbenchArchiveRunInput, WorkbenchProposeLessonInput, WorkbenchRequestError,
    WorkbenchRequestErrorCode, WorkbenchResolveLessonInput,
};
use serde_json::{Value, json};

#[test]
fn workbench_rpcs_have_4_way_permission_parity_and_human_only_guards() {
    let cases = [
        (
            "workbench.getContextPack",
            WsMethod::WorkbenchGetContextPack,
            EnvironmentScope::OrchestrationRead,
            false,
        ),
        (
            "workbench.refreshContextPack",
            WsMethod::WorkbenchRefreshContextPack,
            EnvironmentScope::OrchestrationOperate,
            false,
        ),
        (
            "workbench.getHarnessHealth",
            WsMethod::WorkbenchGetHarnessHealth,
            EnvironmentScope::OrchestrationRead,
            false,
        ),
        (
            "workbench.setAutonomyMode",
            WsMethod::WorkbenchSetAutonomyMode,
            EnvironmentScope::OrchestrationOperate,
            true,
        ),
        (
            "workbench.updateHarnessPolicy",
            WsMethod::WorkbenchUpdateHarnessPolicy,
            EnvironmentScope::OrchestrationOperate,
            true,
        ),
        (
            "workbench.qualifyRuntime",
            WsMethod::WorkbenchQualifyRuntime,
            EnvironmentScope::OrchestrationOperate,
            false,
        ),
        (
            "workbench.listLessons",
            WsMethod::WorkbenchListLessons,
            EnvironmentScope::OrchestrationRead,
            false,
        ),
        (
            "workbench.proposeLesson",
            WsMethod::WorkbenchProposeLesson,
            EnvironmentScope::OrchestrationOperate,
            false,
        ),
        (
            "workbench.resolveLesson",
            WsMethod::WorkbenchResolveLesson,
            EnvironmentScope::OrchestrationOperate,
            true,
        ),
        (
            "workbench.listArchives",
            WsMethod::WorkbenchListArchives,
            EnvironmentScope::OrchestrationRead,
            false,
        ),
        (
            "workbench.archiveRun",
            WsMethod::WorkbenchArchiveRun,
            EnvironmentScope::OrchestrationOperate,
            false,
        ),
        (
            "workbench.importHermesYaml",
            WsMethod::WorkbenchImportHermesYaml,
            EnvironmentScope::OrchestrationOperate,
            false,
        ),
    ];

    assert_eq!(WORKBENCH_WS_METHODS.len(), cases.len());
    for (wire, variant, expected_scope, human_only) in cases {
        assert!(WORKBENCH_WS_METHODS.contains(&wire));
        let parsed = WsMethod::parse(wire).expect("parse workbench RPC method");
        assert_eq!(parsed, variant);
        assert_eq!(parsed.as_str(), wire);
        assert_eq!(
            required_scopes_for_rpc(&parsed, None).expect("client scope"),
            vec![expected_scope]
        );
        assert_eq!(
            server_required_scopes_for_rpc(&parsed, None).expect("server scope"),
            vec![expected_scope]
        );
        assert_eq!(
            server_required_scope_for_ws_method(&parsed),
            Some(expected_scope)
        );
        assert_eq!(requires_human_client_caller(&parsed), human_only);
    }
}

#[test]
fn environment_capabilities_advertise_and_roundtrip_harness_workbench() {
    let default_caps: EnvironmentCapabilities =
        serde_json::from_value(json!({"repositoryIdentity": true})).expect("decode default caps");
    assert_eq!(default_caps.harness_workbench, None);

    let descriptor = ExecutionEnvironmentDescriptor::builder(
        EnvironmentId::new("env-wb").expect("env id"),
        "Workbench Host",
        PlatformInfo::new(PlatformOs::Linux, PlatformArch::X64),
        "0.5.0",
    )
    .build();
    assert_eq!(descriptor.capabilities.project_workflow_board, Some(true));
    assert_eq!(descriptor.capabilities.harness_workbench, Some(true));

    let wire = serde_json::to_value(&descriptor).expect("serialize descriptor");
    assert_eq!(wire["capabilities"]["harnessWorkbench"], json!(true));
}

#[test]
fn workbench_context_pack_and_health_dtos_roundtrip_with_ts_camel_case_wire_shape() {
    let pack_json = json!({
        "repoMapPath": "AGENTS.md",
        "repoMapLines": 142,
        "repoMapWithinBudget": true,
        "skillsLoaded": ["test-legioncode-app"],
        "exposedMcpToolsCount": 9,
        "baselineDigest": "sha256:abc123",
        "staleSources": [],
        "poisoningWarnings": []
    });
    let pack: ContextPackReport = serde_json::from_value(pack_json.clone()).expect("decode pack");
    assert_eq!(serde_json::to_value(&pack).expect("re-encode"), pack_json);

    let mut bad_null_opt = pack_json;
    bad_null_opt["cardId"] = Value::Null;
    assert!(serde_json::from_value::<ContextPackReport>(bad_null_opt).is_err());

    let health_json = json!({
        "projectId": "proj-1",
        "autonomyMode": "delegate",
        "harnessPresent": true,
        "policyOverrides": [{
            "ruleId": "no-rm-rf",
            "verdict": "deny",
            "pattern": "rm -rf /",
            "reason": "Prevent root deletion"
        }],
        "canary": {
            "available": true,
            "initialized": true,
            "state": "healthy",
            "cliVersion": "0.3.1",
            "policyPath": ".harness/policy.json",
            "totalChecks": 8,
            "passedChecks": 8,
            "deniedIncidents": 2,
            "askedIncidents": 1,
            "checkedAt": "2026-12-02T21:00:00Z",
            "message": null
        },
        "qualifications": [{
            "providerInstanceId": "codex-default",
            "driver": "codex",
            "executablePath": "/usr/local/bin/codex",
            "runtimeVersion": "0.24.0",
            "binarySha256": "sha256:9f8e7d",
            "sandboxBackend": "bwrap",
            "status": "qualified",
            "verifiedAt": "2026-12-02T21:00:00Z"
        }],
        "computationalSensors": [{
            "sensorId": "tsgo",
            "label": "Typecheck",
            "kind": "computational",
            "status": "passed",
            "passCount": 4,
            "failCount": 0,
            "lastRunAt": "2026-12-02T21:00:00Z",
            "detail": null
        }],
        "inferentialSensors": [],
        "activeHumanGates": ["auth", "destructive_migrations", "codify_promote"],
        "generatedAt": "2026-12-02T21:00:00Z"
    });
    let health: HarnessHealthReport =
        serde_json::from_value(health_json.clone()).expect("decode health");
    assert_eq!(
        serde_json::to_value(&health).expect("re-encode health"),
        health_json
    );
    assert!(
        serde_json::from_value::<RuntimeQualificationRecord>(json!({
            "providerInstanceId": "codex-default",
            "executablePath": null,
            "runtimeVersion": null,
            "binarySha256": null,
            "sandboxBackend": "chroot",
            "status": "failed",
            "verifiedAt": "2026-12-02T21:00:00Z"
        }))
        .is_err()
    );
}

#[test]
fn workbench_lessons_archives_hermes_and_errors_enforce_ts_invariants() {
    let lesson_json = json!({
        "lessonId": "lesson-1",
        "projectId": "proj-1",
        "title": "Forbid inline Schema compilers",
        "summary": "Repeated lint failures in contract tests",
        "targetKind": "oxlint_rule",
        "targetPath": "oxlint-plugin-legioncode/rules/no-inline-schema-compile.ts",
        "proposedDiff": "+// hoisted",
        "sourceRefs": ["checks/lint.json"],
        "incidentIds": ["BUG-004"],
        "recurrenceCount": 3,
        "status": "proposed",
        "createdAt": "2026-12-02T21:00:00Z",
        "updatedAt": "2026-12-02T21:00:00Z"
    });
    let lesson: LessonProposal =
        serde_json::from_value(lesson_json.clone()).expect("decode lesson");
    assert_eq!(
        serde_json::to_value(&lesson).expect("encode lesson"),
        lesson_json
    );

    let mut zero_recurrence = lesson_json.clone();
    zero_recurrence["recurrenceCount"] = json!(0);
    assert!(serde_json::from_value::<LessonProposal>(zero_recurrence).is_err());

    let mut traversal = lesson_json;
    traversal["targetPath"] = json!("../AGENTS.md");
    assert!(serde_json::from_value::<LessonProposal>(traversal).is_err());

    assert!(
        serde_json::from_value::<WorkbenchProposeLessonInput>(json!({
            "projectId": "proj-1",
            "title": "Harness rule",
            "summary": "Add deny rule",
            "targetKind": "aegis_policy",
            "targetPath": ".harness/policy.json",
            "proposedDiff": "+{}"
        }))
        .is_ok()
    );
    assert!(
        serde_json::from_value::<WorkbenchResolveLessonInput>(json!({
            "projectId": "proj-1",
            "lessonId": "lesson-1",
            "action": "approve"
        }))
        .is_ok()
    );

    let archive_json = json!({
        "archiveId": "arch-1",
        "projectId": "proj-1",
        "cardId": "card-1",
        "runId": null,
        "manifestDigest": "sha256:manifest",
        "bundlePath": ".legion/archives/arch-1/bundle.zip",
        "artifactCount": 6,
        "archivedAt": "2026-12-02T21:05:00Z"
    });
    let archive: ArchiveBundleRecord =
        serde_json::from_value(archive_json.clone()).expect("decode archive");
    assert_eq!(
        serde_json::to_value(&archive).expect("encode archive"),
        archive_json
    );

    assert!(
        serde_json::from_value::<ArchiveBundleRecord>(json!({
            "archiveId": "arch-1",
            "projectId": "proj-1",
            "cardId": null,
            "runId": null,
            "manifestDigest": "sha256:manifest",
            "bundlePath": ".legion/archives/arch-1/bundle.zip",
            "artifactCount": 6,
            "archivedAt": "2026-12-02T21:05:00Z"
        }))
        .is_err()
    );
    assert!(
        serde_json::from_value::<WorkbenchArchiveRunInput>(json!({
            "projectId": "proj-1"
        }))
        .is_err()
    );
    assert!(
        serde_json::from_value::<WorkbenchArchiveRunInput>(json!({
            "projectId": "proj-1",
            "runId": "run-1"
        }))
        .is_ok()
    );
}

#[test]
fn workbench_hermes_and_errors_enforce_ts_invariants() {
    assert!(
        serde_json::from_value::<HermesYamlImportInput>(json!({
            "projectId": "proj-1",
            "fileName": ".legion/workflows/triage.yaml",
            "yamlSource": "id: triage\nversion: 1\n",
            "dryRun": true
        }))
        .is_ok()
    );
    let hermes_res: HermesYamlImportResult = serde_json::from_value(json!({
        "projectId": "proj-1",
        "fileName": ".legion/workflows/triage.yaml",
        "workflowName": "triage",
        "version": 1,
        "triggers": ["daily at 09:00"],
        "nodes": [{
            "nodeId": "plan",
            "kind": "agent_task",
            "goalMode": true,
            "goalMaxTurns": 4
        }],
        "saved": true,
        "warnings": []
    }))
    .expect("decode hermes result");
    assert_eq!(hermes_res.nodes.len(), 1);

    let err = WorkbenchRequestError::new(
        WorkbenchRequestErrorCode::HumanGateRequired,
        "Human approval required.",
    );
    let err_wire = serde_json::to_value(&err).expect("serialize workbench error");
    assert_eq!(
        err_wire,
        json!({
            "_tag": "WorkbenchRequestError",
            "code": "human_gate_required",
            "message": "Human approval required."
        })
    );
    let decoded_err: WorkbenchRequestError =
        serde_json::from_value(err_wire).expect("deserialize workbench error");
    assert_eq!(decoded_err, err);
}
