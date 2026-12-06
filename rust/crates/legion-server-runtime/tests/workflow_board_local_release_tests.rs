#![forbid(unsafe_code)]

#[path = "workflow_board_local_release/artifact_impact_seed.rs"]
mod artifact_impact_seed;
#[path = "workflow_board_local_release/brownfield.rs"]
mod brownfield;
#[path = "workflow_board_local_release/contextual_decision.rs"]
mod contextual_decision;
#[path = "workflow_board_local_release/decision_revision_archive.rs"]
mod decision_revision_archive;
#[path = "workflow_board_local_release/decision_revision_seed.rs"]
mod decision_revision_seed;
#[path = "workflow_board_local_release/design.rs"]
mod design;
#[path = "workflow_board_local_release/design_impact_seed.rs"]
mod design_impact_seed;
#[path = "workflow_board_local_release/greenfield_status.rs"]
mod greenfield_status;
#[path = "workflow_board_local_release/integrated_journey_failure.rs"]
mod integrated_journey_failure;
#[path = "workflow_board_local_release/lifecycle.rs"]
mod lifecycle;
#[path = "workflow_board_local_release/native_pre.rs"]
mod native_pre;
#[path = "workflow_board_local_release/product_scope_seed.rs"]
mod product_scope_seed;
#[path = "workflow_board_local_release/queryable.rs"]
mod queryable;
#[path = "workflow_board_m2_support/mod.rs"]
#[expect(
    dead_code,
    reason = "Shared board bootstrap includes Replay helpers; this local release demonstration settles controlled agent reports without a provider turn."
)]
mod support;
#[path = "workflow_board_local_release/tamper.rs"]
mod tamper;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use legion_contracts::ids::ProjectId;
use legion_server_runtime::ProjectWorkflowBoardService;
use legion_workflows::sha256_prefixed;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use support::{TestResult, setup_m2_board};

const PROJECT: &str = "proj-board-1";
const ACTOR: &str = "local-release-operator";
const PRE: &str = "Unpack the exact source package and verify both default readiness and --status output in local validation";
const LIVE: &str = "Measure installed payload identity and verify default readiness and --status output at the authorized destination";
const OUTPUT: &[u8] = b"LOCAL_RELEASE_READY\n";
const STATUS_OUTPUT: &[u8] = b"LOCAL_STATUS_READY\n";
const LIMITATIONS: &str = "Isolated temporary Node fixture; Product, Design, Spec, Plan, checks and approvals use native services; Execute and independent Review reports are controlled test-agent actions, not model-generated code or semantic assurance. No external deployment or production guarantee.";

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Package {
    schema_version: u32,
    entrypoint: String,
    content: String,
}

struct Artifact {
    bytes: Vec<u8>,
    identity: String,
    source: String,
}

struct NativeRelease<'a> {
    board: &'a ProjectWorkflowBoardService,
    session: &'a str,
    baseline: String,
    artifact: &'a Artifact,
    destination: PathBuf,
    receipts: Vec<String>,
    source_identity: String,
    native_precheck: bool,
}

#[tokio::test]
async fn exact_local_artifact_is_installed_executed_and_completed_through_native_release()
-> TestResult {
    Box::pin(prove_local_release(false, false)).await
}

#[tokio::test]
async fn trusted_native_predelivery_check_and_exact_git_inclusion_precede_actual_installation()
-> TestResult {
    Box::pin(prove_local_release(true, false)).await
}

#[tokio::test]
async fn queryable_local_target_reconciles_actual_acceptance_after_cold_restart() -> TestResult {
    Box::pin(prove_local_release(true, true)).await
}

async fn prove_local_release(native_precheck: bool, queryable_target: bool) -> TestResult {
    let (tmp, orchestrator, board, workspace) = setup_m2_board()?;
    let session = {
        let conn = orchestrator.sink().db().lock().map_err(|_| "db lock")?;
        legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            legion_persistence::auth_mutations::IssueSessionInput {
                subject: Some(ACTOR.into()),
                scopes: vec!["orchestration:operate".into()],
                ..Default::default()
            },
        )?
        .session_id
    };
    contextual_decision::require_grant(&orchestrator, &session)?;
    let baseline = accept_target(&board, &session)?;
    let (artifact, receipts) = Box::pin(approve_greenfield_changes(
        &board,
        &session,
        &baseline,
        Path::new(&workspace),
        native_precheck.then_some(&orchestrator),
    ))
    .await?;
    let source_identity = if native_precheck {
        native_pre::integrate_source(Path::new(&workspace), &artifact)?
    } else {
        artifact.source.clone()
    };
    if native_precheck {
        native_pre::assert_accepted_commit_proofs(&orchestrator, &receipts)?;
    }
    let release = NativeRelease {
        board: &board,
        session: &session,
        baseline,
        artifact: &artifact,
        destination: tmp.path().join("installed"),
        receipts,
        source_identity,
        native_precheck,
    };
    let candidate = release.create_candidate()?["currentCandidate"].clone();
    validate_package(&artifact, tmp.path())?;
    Box::pin(record_pre_delivery_evidence(&release, &candidate)).await?;
    if queryable_target {
        if queryable::retain_client_seed(&release, Path::new(&workspace))? {
            let _ = tmp.keep();
            return Ok(());
        }
        return queryable::prove(&release, Path::new(&workspace));
    }
    let authorized=release.apply("authorize",json!({"type":"authorizeDelivery","candidateId":candidate["candidateId"],"candidateDigest":candidate["digest"],"operation":"Install exact local package","procedure":LIVE}))?;
    let operation = authorized["deliveryOperations"]
        .as_array()
        .and_then(|rows| rows.last())
        .ok_or("authorized operation")?
        .clone();
    assert_eq!(operation["authorizedBy"], ACTOR);
    release.apply("start",json!({"type":"startDelivery","operationId":operation["operationId"],"operationDigest":operation["digest"]}))?;
    reject_wrong_installed_identity(&release, &operation)?;
    install(&artifact, &release.destination)?;
    let actual = installed_identity(&release.destination)?;
    assert_eq!(actual, artifact.identity);
    assert_eq!(execute_installed(&release.destination)?, OUTPUT);
    assert_eq!(
        execute_app(&release.destination, &["--status"])?,
        STATUS_OUTPUT
    );
    let delivered = release.delivered("delivered", &operation, &actual)?;
    assert_eq!(delivered["currentCandidate"]["deliveryObserved"], true);
    assert_eq!(
        delivered["targetCompletion"]["status"], "incomplete",
        "installation alone cannot establish the live finish condition"
    );
    let actual = tamper::reject_tampered_installation_then_restore(&release, &candidate)?;
    let completed = release.observe(
        "live-proof",
        &candidate,
        "verification",
        Some("live-check"),
        &actual,
        LIVE,
    )?;
    assert_complete(&completed)?;
    let decision = contextual_decision::terminal_proof(&board, &session)?;
    eprintln!(
        "GREENFIELD_CONTEXTUAL_DECISION_PROOF {decision}; native service resolution, authenticated follow-up, not transport/model proof"
    );
    eprintln!(
        "LOCAL_RELEASE_PROOF source={} artifact={} acceptedChangeReceipts={:?} target={}",
        release.source_identity,
        artifact.identity,
        release.receipts,
        completed["targetCompletion"]["status"]
    );
    Ok(())
}

fn assert_complete(completed: &Value) -> TestResult {
    assert_eq!(completed["currentCandidate"]["scopeVerified"], true);
    assert_eq!(completed["targetCompletion"]["status"], "complete");
    assert!(
        completed["currentCandidate"]["observations"]
            .as_array()
            .ok_or("observations")?
            .iter()
            .any(
                |observation| observation["input"]["criterionId"] == "live-check"
                    && observation["input"]["result"] == "failed"
            ),
        "Fresh verification must retain the earlier real failed attempt"
    );
    assert_eq!(
        completed["targetCompletion"]["verifiedCapabilityIds"],
        json!(["local-app", "local-status"])
    );
    assert_eq!(
        completed["targetCompletion"]["finishConditions"][0]["status"],
        "verified"
    );
    Ok(())
}

async fn approve_greenfield_changes(
    board: &ProjectWorkflowBoardService,
    session: &str,
    baseline: &str,
    workspace: &Path,
    orchestrator: Option<&std::sync::Arc<legion_orchestrator::Orchestrator>>,
) -> Result<(Artifact, Vec<String>), Box<dyn std::error::Error>> {
    let (initial, initial_receipt) = Box::pin(lifecycle::approve_change(
        board,
        session,
        baseline,
        workspace,
        orchestrator,
    ))
    .await?;
    let (artifact, status_receipt) = Box::pin(greenfield_status::approve_status_change(
        board,
        session,
        baseline,
        workspace,
        orchestrator,
    ))
    .await?;
    let initial_commit = initial
        .source
        .strip_prefix("git:")
        .ok_or("initial commit")?;
    let integrated_commit = artifact
        .source
        .strip_prefix("git:")
        .ok_or("integrated commit")?;
    git(
        workspace,
        &[
            "merge-base",
            "--is-ancestor",
            initial_commit,
            integrated_commit,
        ],
    )?;
    assert_ne!(initial_receipt, status_receipt);
    Ok((artifact, vec![initial_receipt, status_receipt]))
}

async fn record_pre_delivery_evidence(
    release: &NativeRelease<'_>,
    candidate: &Value,
) -> TestResult {
    let artifact = &release.artifact.identity;
    if release.native_precheck {
        native_pre::collect(release, candidate).await?;
    } else {
        release.observe("integration", candidate, "integration", None, artifact, PRE)?;
        release.observe(
            "pre-proof",
            candidate,
            "verification",
            Some("payload-check"),
            artifact,
            PRE,
        )?;
    }
    release.observe(
        "status-pre-proof",
        candidate,
        "verification",
        Some("status-check"),
        artifact,
        PRE,
    )?;
    let missing = release.apply("authorize-missing-journey-proof", json!({"type":"authorizeDelivery","candidateId":candidate["candidateId"],"candidateDigest":candidate["digest"],"operation":"Install exact local package","procedure":LIVE}));
    assert!(
        missing.is_err(),
        "component check evidence cannot replace the combined journey"
    );
    release.observe(
        "combined-journey",
        candidate,
        "verification",
        Some("combined-check"),
        artifact,
        PRE,
    )?;
    Ok(())
}

fn reject_wrong_installed_identity(release: &NativeRelease<'_>, operation: &Value) -> TestResult {
    install(release.artifact, &release.destination)?;
    fs::write(
        release.destination.join("app.cjs"),
        "process.stdout.write('wrong payload');\n",
    )?;
    let wrong_actual = installed_identity(&release.destination)?;
    assert_ne!(wrong_actual, release.artifact.identity);
    let rejected = release
        .delivered("wrong-actual-identity", operation, &wrong_actual)
        .expect_err("actual installed bytes must match the authorized artifact");
    assert!(
        rejected
            .to_string()
            .contains("does not match the authorized operation")
    );
    Ok(())
}

fn build_artifact(workspace: &Path) -> Result<Artifact, Box<dyn std::error::Error>> {
    git(workspace, &["add", "app.cjs"])?;
    git(
        workspace,
        &[
            "-c",
            "core.hooksPath=.git/no-fixture-hooks",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-m",
            "Local release source fixture",
        ],
    )?;
    let commit = String::from_utf8(git(workspace, &["rev-parse", "HEAD"])?)?
        .trim()
        .to_owned();
    assert_eq!(
        git(workspace, &["status", "--porcelain", "--", "app.cjs"])?,
        b""
    );
    let object = format!("{commit}:app.cjs");
    let content = String::from_utf8(git(workspace, &["show", &object])?)?;
    let bytes = serde_json::to_vec(&Package {
        schema_version: 1,
        entrypoint: "app.cjs".into(),
        content,
    })?;
    let repeated = serde_json::to_vec(&Package {
        schema_version: 1,
        entrypoint: "app.cjs".into(),
        content: String::from_utf8(git(workspace, &["show", &object])?)?,
    })?;
    assert_eq!(
        bytes, repeated,
        "same exact source produces identical package bytes"
    );
    Ok(Artifact {
        identity: sha256_prefixed(&bytes),
        bytes,
        source: format!("git:{commit}"),
    })
}

fn git(workspace: &Path, args: &[&str]) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let output = Command::new("git")
        .current_dir(workspace)
        .args(args)
        .output()?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(output.stdout)
}

fn install(artifact: &Artifact, destination: &Path) -> TestResult {
    let package: Package = serde_json::from_slice(&artifact.bytes)?;
    assert_eq!(package.schema_version, 1);
    assert_eq!(package.entrypoint, "app.cjs");
    fs::create_dir_all(destination)?;
    fs::write(destination.join("fixture-package.json"), &artifact.bytes)?;
    fs::write(destination.join(package.entrypoint), package.content)?;
    Ok(())
}

fn installed_identity(destination: &Path) -> Result<String, Box<dyn std::error::Error>> {
    let mut package: Package =
        serde_json::from_slice(&fs::read(destination.join("fixture-package.json"))?)?;
    assert_eq!(package.entrypoint, "app.cjs");
    package.content = fs::read_to_string(destination.join(&package.entrypoint))?;
    Ok(sha256_prefixed(&serde_json::to_vec(&package)?))
}

fn execute_installed(destination: &Path) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    execute_app(destination, &[])
}

fn execute_app(destination: &Path, args: &[&str]) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let output = Command::new("node")
        .arg("app.cjs")
        .args(args)
        .current_dir(destination)
        .output()?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.stderr, b"");
    Ok(output.stdout)
}

fn accept_target(
    board: &ProjectWorkflowBoardService,
    session: &str,
) -> Result<String, Box<dyn std::error::Error>> {
    let apply = |id: &str, revision, action| {
        board.apply_product_target_command(ACTOR,session,serde_json::from_value(json!({"projectId":PROJECT,"commandId":id,"expectedRevision":revision,"expectedBaselineId":null,"action":action})).expect("valid fixture command"))
    };
    let saved=apply("local-save",0,json!({"type":"saveDraft","target":{"title":"Local app","purpose":"Run and inspect a reproducible local package","users":["Local operator"],"outcomes":["Installed package reports startup readiness and command status"],"constraints":[],"exclusions":["External and production deployments"],"finishConditions":["The identified installed artifact executes both supported modes at the local destination"],"capabilities":[{"id":"local-app","title":"Local app","outcome":"Emit startup readiness"},{"id":"local-status","title":"Local status","outcome":"Report status on demand"}],"journeys":[{"id":"combined-local-use","title":"Run and inspect the installed app","actor":"Local operator","trigger":"Use the installed package","steps":["Run the entrypoint","Request status"],"successfulOutcome":"Both exact commands succeed on the same installed package","failurePaths":["Record a failed verification if either mode fails"],"capabilityIds":["local-app","local-status"]}],"requirements":[{"id":"payload","capabilityId":"local-app","statement":"Exact committed payload executes","expectedObservation":"LOCAL_RELEASE_READY"},{"id":"status","capabilityId":"local-status","statement":"The same payload reports status on demand","expectedObservation":"LOCAL_STATUS_READY"}]}}))?.draft.ok_or("draft")?;
    apply(
        "local-submit",
        1,
        json!({"type":"submitDraft","baselineId":saved.baseline_id}),
    )?;
    apply(
        "local-accept",
        2,
        json!({"type":"acceptBaseline","baselineId":saved.baseline_id,"digest":saved.digest}),
    )?;
    Ok(saved.baseline_id)
}

impl NativeRelease<'_> {
    fn apply(&self, id: &str, action: Value) -> Result<Value, Box<dyn std::error::Error>> {
        let revision = self
            .board
            .get_release(&ProjectId::new(PROJECT)?)
            .map_err(|error| format!("Read release before {id}: {error:?}"))?
            .revision;
        let request = legion_contracts::workflow_board::release::ProductReleaseCommandInput {
            project_id: ProjectId::new(PROJECT)?,
            command_id: id.into(),
            expected_revision: revision,
            expected_baseline_id: Some(self.baseline.clone()),
            action: serde_json::from_value(action)?,
        };
        Ok(serde_json::to_value(
            self.board
                .apply_release_command(ACTOR, self.session, &request)
                .map_err(|error| format!("Local release command {id}: {error:?}"))?,
        )?)
    }
    fn create_candidate(&self) -> Result<Value, Box<dyn std::error::Error>> {
        let mut payload = json!({"id":"payload-check","subjectKind":"requirement","subjectId":"payload","phase":"preDelivery","procedure":PRE,"expectedObservation":"LOCAL_RELEASE_READY from exact payload","accessReady":true});
        if self.native_precheck {
            payload["procedure"] = json!(native_pre::PROCEDURE);
            payload["nativeCheck"] = json!({"argv":["node","app.cjs"],"expectedExitCode":0,"expectedStdout":std::str::from_utf8(OUTPUT)?});
        }
        self.apply("local-candidate",json!({"type":"createCandidate","content":{"title":"Exact local package","acceptedChangeReceiptIds":self.receipts,"capabilityIds":["local-app","local-status"],"artifactIdentity":self.artifact.identity,"sourceIdentity":self.source_identity,"destination":self.destination.to_string_lossy(),"criteria":[payload,{"id":"status-check","subjectKind":"requirement","subjectId":"status","phase":"preDelivery","procedure":PRE,"expectedObservation":"LOCAL_STATUS_READY from exact payload","accessReady":true},{"id":"combined-check","subjectKind":"journey","subjectId":"combined-local-use","phase":"preDelivery","procedure":PRE,"expectedObservation":"Both exact outputs from one validation installation","accessReady":true},{"id":"live-check","subjectKind":"finishCondition","subjectId":"1","phase":"postDelivery","procedure":LIVE,"expectedObservation":"Both exact outputs from the same identified installed payload","accessReady":true}]}}))
    }
    fn observe(
        &self,
        id: &str,
        candidate: &Value,
        kind: &str,
        criterion: Option<&str>,
        actual: &str,
        procedure: &str,
    ) -> Result<Value, Box<dyn std::error::Error>> {
        self.apply(id,json!({"type":"recordObservation","candidateId":candidate["candidateId"],"candidateDigest":candidate["digest"],"observation":{"kind":kind,"criterionId":criterion,"integratedReceiptIds":if kind=="integration" {self.receipts.as_slice()} else {&[]},"artifactIdentity":actual,"sourceIdentity":self.source_identity,"destination":self.destination.to_string_lossy(),"result":"passed","boundary":"real","observationSummary":"Measured exact package SHA-256 and both successful, exact Node command outputs","procedure":procedure,"limitations":LIMITATIONS}}))
    }
    fn delivered(
        &self,
        id: &str,
        operation: &Value,
        actual: &str,
    ) -> Result<Value, Box<dyn std::error::Error>> {
        self.apply(id,json!({"type":"recordDeliveryOutcome","operationId":operation["operationId"],"operationDigest":operation["digest"],"outcome":"delivered","artifactIdentity":actual,"sourceIdentity":self.source_identity,"destination":self.destination.to_string_lossy(),"procedure":LIVE,"observationSummary":"Installed payload digest matches the authorized package and both local Node commands produced their approved output","limitations":LIMITATIONS,"remoteIdentity":null}))
    }
}

fn validate_package(artifact: &Artifact, root: &Path) -> TestResult {
    let validation = root.join("validation");
    install(artifact, &validation)?;
    assert_eq!(installed_identity(&validation)?, artifact.identity);
    assert_eq!(execute_installed(&validation)?, OUTPUT);
    assert_eq!(execute_app(&validation, &["--status"])?, STATUS_OUTPUT);
    Ok(())
}
