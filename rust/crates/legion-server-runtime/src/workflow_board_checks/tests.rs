use super::*;

#[tokio::test]
async fn planned_check_rejects_output_over_limit() -> Result<(), Box<dyn std::error::Error>> {
    let workspace = tempfile::tempdir()?;
    fs::write(
        workspace.path().join("emit.mjs"),
        "process.stdout.write(Buffer.alloc(1024 * 1024 + 1, 0x78));\n",
    )?;
    let launch = CheckLaunchIdentity::capture(workspace.path(), "node")?;
    let result = execute_argv_scrubbed(
        workspace.path(),
        &["node".into(), "emit.mjs".into()],
        &launch,
        None,
    )
    .await;
    assert!(
        matches!(result, Err(error) if error.code == WorkflowBoardRequestErrorCode::LaunchFailed
            && error.message.contains("output limit")),
        "a check exceeding its output limit must fail with a useful diagnostic"
    );
    Ok(())
}

#[cfg(windows)]
#[path = "windows_shim_tests.rs"]
mod windows_shim_tests;
