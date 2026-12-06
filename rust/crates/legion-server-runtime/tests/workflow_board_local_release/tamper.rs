use super::{
    LIMITATIONS, LIVE, NativeRelease, OUTPUT, STATUS_OUTPUT, TestResult, execute_app,
    execute_installed, install, installed_identity,
};
use serde_json::{Value, json};
use std::{fs, process::Command};

pub(super) fn reject_tampered_installation_then_restore(
    release: &NativeRelease<'_>,
    candidate: &Value,
) -> Result<String, Box<dyn std::error::Error>> {
    fs::write(
        release.destination.join("app.cjs"),
        "process.stdout.write('WRONG_INSTALLED_PAYLOAD\\n');process.exitCode=7;\n",
    )?;
    let actual = installed_identity(&release.destination)?;
    assert_ne!(actual, release.artifact.identity);
    let output = Command::new("node")
        .arg("app.cjs")
        .current_dir(&release.destination)
        .output()?;
    assert_eq!(output.status.code(), Some(7));
    assert_eq!(output.stdout, b"WRONG_INSTALLED_PAYLOAD\n");
    assert_eq!(output.stderr, b"");
    let denied = release
        .observe(
            "wrong-installed-live-proof",
            candidate,
            "verification",
            Some("live-check"),
            &actual,
            LIVE,
        )
        .expect_err("A different installed payload cannot satisfy this exact candidate");
    assert!(
        denied
            .to_string()
            .contains("observed artifact/source/destination differs from candidate")
    );
    let summary = format!(
        "Verification of authorized candidate {} failed: measured installed payload {actual}; actual node app.cjs exit 7, stdout WRONG_INSTALLED_PAYLOAD followed by newline, empty stderr. The installed bytes differ from the authorized artifact.",
        release.artifact.identity
    );
    let failed=release.apply("failed-installed-live-proof",json!({"type":"recordObservation","candidateId":candidate["candidateId"],"candidateDigest":candidate["digest"],"observation":{"kind":"verification","criterionId":"live-check","artifactIdentity":release.artifact.identity,"sourceIdentity":release.source_identity,"destination":release.destination.to_string_lossy(),"result":"failed","boundary":"real","procedure":LIVE,"observationSummary":summary,"limitations":LIMITATIONS}}))?;
    assert_failed_delivery_fact(&failed, &actual)?;
    install(release.artifact, &release.destination)?;
    let restored = installed_identity(&release.destination)?;
    assert_eq!(restored, release.artifact.identity);
    assert_eq!(execute_installed(&release.destination)?, OUTPUT);
    assert_eq!(
        execute_app(&release.destination, &["--status"])?,
        STATUS_OUTPUT
    );
    let pending = serde_json::to_value(
        release
            .board
            .get_release(&legion_contracts::ids::ProjectId::new(super::PROJECT)?)?,
    )?;
    assert_eq!(
        pending["targetCompletion"]["status"], "incomplete",
        "Restoring bytes cannot silently author a fresh passing observation"
    );
    assert_eq!(pending["currentCandidate"]["scopeVerified"], false);
    Ok(restored)
}

fn assert_failed_delivery_fact(failed: &Value, actual: &str) -> TestResult {
    assert_eq!(
        failed["currentCandidate"]["deliveryObserved"], true,
        "Failed live verification must preserve the observed delivery fact"
    );
    assert_eq!(failed["currentCandidate"]["scopeVerified"], false);
    assert_eq!(failed["targetCompletion"]["status"], "incomplete");
    assert_eq!(failed["deliveryOperations"][0]["status"], "delivered");
    let observation = failed["currentCandidate"]["observations"]
        .as_array()
        .ok_or("observations")?
        .last()
        .ok_or("failure observation")?;
    assert_eq!(observation["input"]["result"], "failed");
    assert_eq!(observation["input"]["criterionId"], "live-check");
    assert!(
        observation["input"]["observationSummary"]
            .as_str()
            .is_some_and(|summary| summary.contains(actual) && summary.contains("exit 7"))
    );
    Ok(())
}
