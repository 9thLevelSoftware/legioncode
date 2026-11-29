use super::{ACTOR, NativeRelease, TestResult};
use legion_contracts::{
    ids::EnvironmentId,
    workflow_board::release::{
        ProductReleaseDeliveryStatus as Status, WorkflowBoardLocalDeliveryInput as Input,
        WorkflowBoardLocalDeliveryObservation as Observation,
    },
};
use legion_server_runtime::{LocalDeliveryTarget, ProjectWorkflowBoardService};
use serde_json::json;
use std::{fs, io::Write as _, sync::Arc};
pub(super) fn prove(release: &NativeRelease<'_>, workspace: &std::path::Path) -> TestResult {
    let home = workspace.parent().ok_or("fixture home")?;
    fs::create_dir_all(&release.destination)?;
    let packaging = home.join("query-packaging");
    fs::create_dir(&packaging)?;
    let artifact = packaging.join("query-artifact.bin");
    fs::write(&artifact, &release.artifact.bytes)?;
    let target = LocalDeliveryTarget::open(&release.destination, &artifact)?;
    reject_procedure(release, &target)?;
    let input = authorize(release, &target, "queryable-authorize")?;
    assert!(
        release
            .board
            .begin_local_delivery(ACTOR, "invalid-session", &input, &target)
            .is_err()
    );
    let denied=release.apply("manual-native-start-denied",json!({"type":"startDelivery","operationId":input.operation_id,"operationDigest":input.operation_digest})).expect_err("generic route cannot start native namespace");
    assert!(denied.to_string().contains("reserved local target"));
    let attempt = release
        .board
        .begin_local_delivery(ACTOR, release.session, &input, &target)?;
    assert!(matches!(
        release
            .board
            .query_local_delivery(ACTOR, release.session, &input, &target)?,
        Observation::Unknown { .. }
    ));
    assert!(matches!(
        attempt.perform(release.board, ACTOR, release.session)?,
        Observation::Delivered { .. }
    ));
    assert_eq!(
        operation(release.board, &input)?.status,
        Status::Started,
        "target accepted before any local receipt"
    );
    let current = operation(release.board, &input)?;
    let denied=release.apply("manual-native-outcome-denied",json!({"type":"recordDeliveryOutcome","operationId":current.operation_id,"operationDigest":current.digest,"outcome":"delivered","artifactIdentity":current.artifact_identity,"sourceIdentity":current.source_identity,"destination":current.destination,"procedure":current.procedure,"observationSummary":"Untrusted manual report without a native target query","limitations":super::LIMITATIONS,"remoteIdentity":null})).expect_err("generic observation cannot forge target receipt");
    assert!(denied.to_string().contains("reserved local target"));
    let paths = legion_persistence::paths::ServerDerivedPaths::derive(home, false, true);
    let cold = ProjectWorkflowBoardService::new(
        Arc::new(legion_orchestrator::Orchestrator::from_sqlite_store(
            legion_persistence::sqlite::SqliteStore::open(&paths.db_path)?,
        )),
        paths.worktrees_dir,
        Some(paths.settings_path),
        EnvironmentId::new("env-board-test")?,
        None,
    );
    assert!(
        cold.begin_local_delivery(ACTOR, release.session, &input, &target)
            .is_err()
    );
    assert!(matches!(
        cold.query_local_delivery(ACTOR, release.session, &input, &target)?,
        Observation::Delivered { .. }
    ));
    reject_overlap(release, &cold, &input, &target, workspace)?;
    let (_, settled) = cold.reconcile_local_delivery(ACTOR, release.session, &input, &target)?;
    let delivered = settled
        .delivery_operations
        .iter()
        .find(|op| op.operation_id == input.operation_id)
        .ok_or("settled")?;
    assert_eq!(delivered.status, Status::Delivered);
    assert_eq!(delivered.outcomes.len(), 1);
    cold.reconcile_local_delivery(ACTOR, release.session, &input, &target)?;
    assert_eq!(operation(&cold, &input)?.outcomes.len(), 1);
    let directories = operation_directories(&release.destination)?;
    assert_eq!(
        directories.len(),
        1,
        "query/recovery must never repeat installation"
    );
    let installed = directories[0].join("artifact.bin");
    fs::write(&installed, b"tampered installed bytes")?;
    assert!(matches!(
        cold.query_local_delivery(ACTOR, release.session, &input, &target)?,
        Observation::Unknown { .. }
    ));
    fs::write(&installed, &release.artifact.bytes)?;
    let configured_input = prove_configured(release, &target, &artifact, home)?;
    prove_unknown(release, &cold, &target)?;
    prove_packaging_absent(release, &configured_input, &target, &artifact, home)?;
    eprintln!(
        "LOCAL_QUERYABLE_TARGET_PROOF target success before local receipt; cold exact query; no duplicate effect; missing/tampered target unknown and blocked"
    );
    Ok(())
}
fn authorize(
    release: &NativeRelease<'_>,
    target: &LocalDeliveryTarget,
    id: &str,
) -> Result<Input, Box<dyn std::error::Error>> {
    let candidate = release
        .board
        .get_release(&legion_contracts::ids::ProjectId::new(super::PROJECT)?)?
        .current_candidate
        .ok_or("candidate")?;
    let state=release.apply(id,json!({"type":"authorizeDelivery","candidateId":candidate.candidate_id,"candidateDigest":candidate.digest,"operation":target.operation(),"procedure":target.procedure()}))?;
    let op = state["deliveryOperations"]
        .as_array()
        .and_then(|rows| rows.last())
        .ok_or("operation")?;
    Ok(serde_json::from_value(
        json!({"projectId":super::PROJECT,"operationId":op["operationId"],"operationDigest":op["digest"]}),
    )?)
}
fn operation(
    board: &ProjectWorkflowBoardService,
    input: &Input,
) -> Result<
    legion_contracts::workflow_board::release::ProductReleaseDeliveryOperation,
    Box<dyn std::error::Error>,
> {
    board
        .get_release(&input.project_id)?
        .delivery_operations
        .into_iter()
        .find(|op| op.operation_id == input.operation_id)
        .ok_or_else(|| "operation".into())
}

fn prove_unknown(
    release: &NativeRelease<'_>,
    cold: &ProjectWorkflowBoardService,
    target: &LocalDeliveryTarget,
) -> TestResult {
    let absent = authorize(release, target, "queryable-absent")?;
    let attempt = cold.begin_local_delivery(ACTOR, release.session, &absent, target)?;
    let before = cold
        .get_release(&absent.project_id)?
        .current_candidate
        .ok_or("candidate")?;
    release.apply("revoke-ready-status-after-start",json!({"type":"recordObservation","candidateId":before.candidate_id,"candidateDigest":before.digest,"observation":{"kind":"verification","criterionId":"status-check","integratedReceiptIds":[],"artifactIdentity":release.artifact.identity,"sourceIdentity":release.source_identity,"destination":release.destination.to_string_lossy(),"result":"failed","boundary":"real","observationSummary":"Controlled actual dispatch admission regression: readiness invalidated after Start","procedure":super::PRE,"limitations":super::LIMITATIONS}}))?;
    let after = cold
        .get_release(&absent.project_id)?
        .current_candidate
        .ok_or("candidate")?;
    assert_eq!(before.candidate_id, after.candidate_id);
    assert_eq!(before.digest, after.digest);
    assert!(!after.pre_delivery_ready);
    assert!(attempt.perform(cold, ACTOR, release.session).is_err());
    assert_eq!(operation(cold, &absent)?.status, Status::Started);
    assert_eq!(operation_directories(&release.destination)?.len(), 2);

    let (unknown, _) = cold.reconcile_local_delivery(ACTOR, release.session, &absent, target)?;
    assert!(matches!(unknown, Observation::Unknown { .. }));
    assert_eq!(operation(cold, &absent)?.status, Status::Unknown);
    cold.reconcile_local_delivery(ACTOR, release.session, &absent, target)?;
    assert_eq!(operation(cold, &absent)?.outcomes.len(), 1);
    assert!(
        cold.begin_local_delivery(ACTOR, release.session, &absent, target)
            .is_err()
    );
    assert_eq!(operation_directories(&release.destination)?.len(), 2);
    Ok(())
}

fn reject_overlap(
    release: &NativeRelease<'_>,
    cold: &ProjectWorkflowBoardService,
    input: &Input,
    target: &LocalDeliveryTarget,
    workspace: &std::path::Path,
) -> TestResult {
    let paths = legion_persistence::paths::ServerDerivedPaths::derive(
        workspace.parent().ok_or("home")?,
        false,
        true,
    );
    let store = legion_persistence::sqlite::SqliteStore::open(paths.db_path)?;
    store.connection().execute(
        "UPDATE projection_projects SET workspace_root=?2 WHERE project_id=?1",
        rusqlite::params![super::PROJECT, release.destination.to_str()],
    )?;
    let queried = cold.query_local_delivery(ACTOR, release.session, input, target);
    let reconciled = cold.reconcile_local_delivery(ACTOR, release.session, input, target);
    store.connection().execute(
        "UPDATE projection_projects SET workspace_root=?2 WHERE project_id=?1",
        rusqlite::params![super::PROJECT, workspace.to_str()],
    )?;
    assert!(queried.is_err());
    assert!(reconciled.is_err());
    Ok(())
}

fn prove_configured(
    release: &NativeRelease<'_>,
    target: &LocalDeliveryTarget,
    artifact: &std::path::Path,
    home: &std::path::Path,
) -> Result<Input, Box<dyn std::error::Error>> {
    let config = home.join("operator-local-target.json");
    let configured = release
        .board
        .clone()
        .with_local_delivery_config(config.clone());
    let input = authorize(release, target, "configured-target-authorize")?;
    assert!(
        configured
            .run_configured_local_delivery(ACTOR, release.session, &input)
            .is_err()
    );
    let value = json!({"schemaVersion":1,"projectId":"foreign-project","targetRoot":release.destination,"artifactPath":artifact});
    fs::write(&config, serde_json::to_vec(&value)?)?;
    assert!(
        configured
            .run_configured_local_delivery(ACTOR, release.session, &input)
            .is_err()
    );
    assert_eq!(operation(release.board, &input)?.status, Status::Authorized);
    assert_eq!(
        configured.get_local_delivery_target(&input.project_id)?,
        None
    );
    let mut value = value;
    value["projectId"] = json!(super::PROJECT);
    value["unexpected"] = json!(true);
    fs::write(&config, serde_json::to_vec(&value)?)?;
    assert!(
        configured
            .get_local_delivery_target(&input.project_id)
            .is_err()
    );
    value
        .as_object_mut()
        .ok_or("operator config")?
        .remove("unexpected");
    fs::write(&config, serde_json::to_vec(&value)?)?;
    assert_eq!(
        configured
            .get_local_delivery_target(&input.project_id)?
            .ok_or("target descriptor")?
            .operation,
        target.operation()
    );
    assert!(
        configured
            .run_configured_local_delivery(ACTOR, "invalid-session", &input)
            .is_err()
    );
    let result = configured.run_configured_local_delivery(ACTOR, release.session, &input)?;
    assert!(matches!(result.observation, Observation::Delivered { .. }));
    assert!(
        configured
            .run_configured_local_delivery(ACTOR, release.session, &input)
            .is_err()
    );
    let result = configured.reconcile_configured_local_delivery(ACTOR, release.session, &input)?;
    assert!(matches!(result.observation, Observation::Delivered { .. }));
    assert_eq!(operation(release.board, &input)?.outcomes.len(), 1);
    assert_eq!(operation_directories(&release.destination)?.len(), 2);
    Ok(input)
}

fn prove_packaging_absent(
    release: &NativeRelease<'_>,
    input: &Input,
    target: &LocalDeliveryTarget,
    artifact: &std::path::Path,
    home: &std::path::Path,
) -> TestResult {
    fs::remove_file(artifact)?;
    fs::remove_dir(artifact.parent().ok_or("packaging parent")?)?;
    let configured = release
        .board
        .clone()
        .with_local_delivery_config(home.join("operator-local-target.json"));
    assert_eq!(
        configured
            .get_local_delivery_target(&input.project_id)?
            .ok_or("descriptor without packaging")?
            .operation,
        target.operation()
    );
    assert!(matches!(
        configured
            .reconcile_configured_local_delivery(ACTOR, release.session, input)?
            .observation,
        Observation::Delivered { .. }
    ));
    Ok(())
}

fn operation_directories(
    path: &std::path::Path,
) -> Result<Vec<std::path::PathBuf>, Box<dyn std::error::Error>> {
    let mut values = Vec::new();
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            values.push(entry.path());
        }
    }
    Ok(values)
}

fn reject_procedure(release: &NativeRelease<'_>, target: &LocalDeliveryTarget) -> TestResult {
    let candidate = release
        .board
        .get_release(&legion_contracts::ids::ProjectId::new(super::PROJECT)?)?
        .current_candidate
        .ok_or("candidate")?;
    let state=release.apply("wrong-target-procedure",json!({"type":"authorizeDelivery","candidateId":candidate.candidate_id,"candidateDigest":candidate.digest,"operation":target.operation(),"procedure":format!("{} Also execute the application",target.procedure())}))?;
    let row = state["deliveryOperations"]
        .as_array()
        .and_then(|v| v.last())
        .ok_or("operation")?;
    let input: Input = serde_json::from_value(
        json!({"projectId":super::PROJECT,"operationId":row["operationId"],"operationDigest":row["digest"]}),
    )?;
    assert!(
        release
            .board
            .begin_local_delivery(ACTOR, release.session, &input, target)
            .is_err()
    );
    assert_eq!(operation(release.board, &input)?.status, Status::Authorized);
    assert_eq!(operation_directories(&release.destination)?.len(), 0);
    release.apply("revoke-wrong-native-procedure",json!({"type":"revokeDelivery","operationId":input.operation_id,"operationDigest":input.operation_digest}))?;
    Ok(())
}

pub(super) fn retain_client_seed(
    release: &NativeRelease<'_>,
    workspace: &std::path::Path,
) -> Result<bool, Box<dyn std::error::Error>> {
    let Some(manifest) = std::env::var_os("LEGIONCODE_TEST_LOCAL_DELIVERY_FIXTURE_MANIFEST") else {
        return Ok(false);
    };
    let manifest = std::path::PathBuf::from(manifest);
    if !manifest.is_absolute() {
        return Err("An absolute create-new fixture manifest path is required".into());
    }
    let home = workspace.parent().ok_or("fixture home")?;
    fs::create_dir_all(&release.destination)?;
    let packaging = home.join("client-packaging");
    fs::create_dir(&packaging)?;
    let artifact = packaging.join("artifact.bin");
    fs::write(&artifact, &release.artifact.bytes)?;
    let config = home.join("operator-local-target.json");
    fs::write(
        &config,
        serde_json::to_vec_pretty(
            &json!({"schemaVersion":1,"projectId":super::PROJECT,"targetRoot":release.destination,"artifactPath":artifact}),
        )?,
    )?;
    let target = LocalDeliveryTarget::open(&release.destination, &artifact)?;
    let input = authorize(release, &target, "client-local-target-authorize")?;
    assert_eq!(operation(release.board, &input)?.status, Status::Authorized);
    assert_eq!(operation_directories(&release.destination)?.len(), 0);
    let record = json!({"home":home,"workspace":workspace,"configPath":config,"projectId":input.project_id,"operationId":input.operation_id,"operationDigest":input.operation_digest});
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&manifest)?;
    file.write_all(&serde_json::to_vec_pretty(&record)?)?;
    file.sync_all()?;
    eprintln!(
        "LOCAL_DELIVERY_CLIENT_FIXTURE retained an exact authorized-before-start disposable operation; no target effect performed"
    );
    Ok(true)
}
