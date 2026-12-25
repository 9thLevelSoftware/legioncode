use super::*;

pub(crate) async fn execute_release_check(
    root: &Path,
    argv: &[String],
    identity: &CheckLaunchIdentity,
) -> Result<ReleaseCheckOutput, WorkflowBoardRequestError> {
    let output = execute_frozen_check(root, argv, identity).await?.output;
    Ok(ReleaseCheckOutput {
        exit_code: output.exit_code,
        stdout_digest: output.stdout_digest,
        stdout_excerpt: output
            .stdout_excerpt
            .map(|text| text.chars().take(256).collect()),
        stderr_excerpt: output
            .stderr_excerpt
            .map(|text| text.chars().take(256).collect()),
    })
}

pub(super) async fn execute_captured_check(
    ws_root: &Path,
    argv: &[String],
    manual: Option<&manual_claim::ManualCheck<'_>>,
) -> Result<CheckExecution, WorkflowBoardRequestError> {
    let launched_at = Instant::now();
    let (execution, runner_digest) = match CheckLaunchIdentity::capture(ws_root, &argv[0]) {
        Ok(identity) => (
            execute_argv_with_claim(ws_root, argv, &identity, manual).await,
            Some(identity.digest),
        ),
        Err(error) => (Err(error), None),
    };
    let (output, launch_failure) = match execution {
        Ok(output) => (output, None),
        Err(error) if error.code == WorkflowBoardRequestErrorCode::LaunchFailed => {
            let stderr_scrubbed = scrub_feedback_text(&error.message, &[], 16_384).text;
            let output = ScrubbedExecOutput {
                exit_code: None,
                stdout_digest: None,
                stdout_scrubbed: String::new(),
                stderr_excerpt: bound_excerpt(&stderr_scrubbed),
                stderr_scrubbed,
                stdout_excerpt: None,
                duration_ms: i64::try_from(launched_at.elapsed().as_millis()).unwrap_or(i64::MAX),
            };
            (output, Some(error))
        }
        Err(error) => return Err(error),
    };
    Ok(CheckExecution {
        output,
        launch_failure,
        runner_digest,
    })
}

pub(super) async fn execute_argv_with_claim(
    root: &Path,
    argv: &[String],
    identity: &CheckLaunchIdentity,
    manual: Option<&manual_claim::ManualCheck<'_>>,
) -> Result<ScrubbedExecOutput, WorkflowBoardRequestError> {
    let Some(manual) = manual else {
        return execute_argv_scrubbed(root, argv, identity, None).await;
    };
    // A refusal must come before the claim: a claim with no observed process locks the checkout.
    identity.launch_directory(root, &argv[1..])?;
    let lifecycle = CheckLifecycle::new();
    let claim = manual.claim(argv, &identity.digest)?;
    let outcome = execute_argv_scrubbed(root, argv, identity, Some(&lifecycle)).await;
    manual.settle(&claim, &lifecycle)?;
    outcome
}

pub(super) async fn execute_frozen_check(
    root: &Path,
    argv: &[String],
    identity: &CheckLaunchIdentity,
) -> Result<CheckExecution, WorkflowBoardRequestError> {
    Ok(CheckExecution {
        output: execute_argv_scrubbed(root, argv, identity, None).await?,
        launch_failure: None,
        runner_digest: Some(identity.digest.clone()),
    })
}

pub(super) async fn execute_argv_scrubbed(
    ws_root: &Path,
    argv: &[String],
    identity: &CheckLaunchIdentity,
    lifecycle: Option<&CheckLifecycle>,
) -> Result<ScrubbedExecOutput, WorkflowBoardRequestError> {
    if !is_valid_argv_command(argv) {
        return Err(WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::InvalidInput,
            "Planned check command must be a valid non-shell argv list",
        ));
    }
    let directory = identity.launch_directory(ws_root, &argv[1..])?;
    let started = Instant::now();
    let mut cmd = Command::new(&identity.program);
    #[cfg(unix)]
    cmd.arg0(&argv[0]);
    cmd.args(&argv[1..])
        .current_dir(directory)
        .env_clear()
        .kill_on_drop(true)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    cmd.envs(identity.environment.iter().map(|(key, value)| (key, value)));

    let execution_error = |detail| {
        WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::LaunchFailed,
            format!("Failed to execute planned check `{}`: {detail}", argv[0]),
        )
    };
    let mut process = match lifecycle {
        Some(lifecycle) => OwnedCheckProcess::spawn_observed(&mut cmd, lifecycle),
        None => OwnedCheckProcess::spawn(&mut cmd),
    }
    .map_err(|error| execution_error(error.to_string()))?;
    let (owned_job, child) = process.parts();
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| execution_error("stdout pipe unavailable".to_owned()))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| execution_error("stderr pipe unavailable".to_owned()))?;
    let collected = crate::workflow_board_check_process::collect(
        owned_job.wait(child),
        async {
            tokio::try_join!(
                read_check_output(stdout, "stdout"),
                read_check_output(stderr, "stderr"),
            )
        },
        || owned_job.terminate(),
    )
    .await;
    if collected.is_err() && lifecycle.is_some() {
        let _ = process.finish_cleanup().await;
    }
    let (status, stdout, stderr) = collected.map_err(|error| execution_error(error.to_string()))?;
    let duration_ms = i64::try_from(started.elapsed().as_millis()).unwrap_or(i64::MAX);
    let stdout_scrubbed = scrub_feedback_text(&String::from_utf8_lossy(&stdout), &[], 16_384).text;
    let stderr_scrubbed = scrub_feedback_text(&String::from_utf8_lossy(&stderr), &[], 16_384).text;
    let stdout_excerpt = bound_excerpt(&stdout_scrubbed);
    let stderr_excerpt = bound_excerpt(&stderr_scrubbed);

    Ok(ScrubbedExecOutput {
        exit_code: status.code().map(i64::from),
        stdout_digest: Some(legion_workflows::sha256_prefixed(&stdout)),
        stdout_scrubbed,
        stderr_scrubbed,
        stdout_excerpt,
        stderr_excerpt,
        duration_ms,
    })
}

pub(super) async fn read_check_output(
    stream: impl AsyncRead + Unpin,
    name: &str,
) -> io::Result<Vec<u8>> {
    let mut capture = Vec::new();
    let received = stream
        .take(MAX_CHECK_STREAM_BYTES + 1)
        .read_to_end(&mut capture)
        .await?;
    if received as u64 > MAX_CHECK_STREAM_BYTES {
        return Err(io::Error::other(format!(
            "{name} exceeded its {MAX_CHECK_STREAM_BYTES}-byte output limit"
        )));
    }
    Ok(capture)
}

pub(super) fn bound_excerpt(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut out: String = trimmed.chars().take(MAX_EXCERPT_CHARS).collect();
    if trimmed.chars().count() > MAX_EXCERPT_CHARS {
        out.push_str("\n...[truncated]");
    }
    Some(out)
}

pub(super) fn write_scrubbed_check_log(
    card_dir: &Path,
    check_id: &str,
    receipt_id: &str,
    source_inputs: &str,
    runner_digest: Option<&str>,
    exec_out: &ScrubbedExecOutput,
    immutable: Option<&legion_contracts::workflow_board::WorkflowBoardImmutableCheckCandidate>,
) -> Result<String, WorkflowBoardRequestError> {
    let safe_check = check_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect::<String>();
    let rel = format!("logs/{safe_check}-{receipt_id}.log");
    let target = card_dir
        .join("logs")
        .join(format!("{safe_check}-{receipt_id}.log"));
    let safe_target = ensure_confined_deliverable_target(card_dir, &target, true)?;
    let mut content = format!(
        "effective_assurance: {}\nexit_code: {:?}\nduration_ms: {}\nsource_input_digest: {source_inputs}\ncheck_runner_digest: {}\nassurance: mutable-source endpoint comparison\nsource_boundary: Git tracked and nonignored files, or non-Git files within 64000-entry and 768-MiB capture budgets; Git and workflow metadata excluded\nlimitations: ignored dependencies, external inputs, indirect toolchain dependencies, transient reverted edits and process isolation are outside this capture\n\n=== STDOUT ===\n{}\n\n=== STDERR ===\n{}\n",
        serde_json::to_string(&crate::workflow_board_assurance::successful_check_profile(
            immutable.is_some()
        ))
        .map_err(|e| internal(e.to_string()))?,
        exec_out.exit_code,
        exec_out.duration_ms,
        runner_digest.unwrap_or("unavailable"),
        exec_out.stdout_scrubbed,
        exec_out.stderr_scrubbed
    );
    if let Some(candidate) = immutable {
        content.insert_str(0, &format!("immutable_input: {}\nimmutable_boundary: private copied read-only candidate file; host /usr interpreter and toolchain remain mutable; no workspace or credential bind; nonzero results are unverified\n", serde_json::to_string(candidate).map_err(|e| internal(e.to_string()))?));
    }
    fs::write(&safe_target, content)
        .map_err(|e| internal(format!("Failed writing check log `{rel}`: {e}")))?;
    Ok(rel)
}
