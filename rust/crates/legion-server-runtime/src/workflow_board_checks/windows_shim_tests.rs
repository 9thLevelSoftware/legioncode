//! Planned checks whose command is a Windows batch launcher, such as `npm`.

use super::*;

type TestResult = Result<(), Box<dyn std::error::Error>>;

async fn run(
    root: &Path,
    argv: &[&str],
) -> (
    Result<ScrubbedExecOutput, WorkflowBoardRequestError>,
    CheckLifecycle,
) {
    let argv: Vec<String> = argv.iter().map(|&arg| arg.to_owned()).collect();
    let lifecycle = CheckLifecycle::new();
    let result = match CheckLaunchIdentity::capture(root, &argv[0]) {
        Ok(launch) => execute_argv_scrubbed(root, &argv, &launch, Some(&lifecycle)).await,
        Err(error) => Err(error),
    };
    (result, lifecycle)
}

#[tokio::test]
async fn npm_test_records_its_exit_code_output_and_ended_processes() -> TestResult {
    let workspace = tempfile::tempdir()?;
    // The board hands checks a canonical workspace, which Windows spells with a `\\?\` prefix.
    let root = workspace.path().canonicalize()?;
    for (script, expected) in [("console.log('ran')", 0), ("process.exit(3)", 3)] {
        fs::write(root.join("check.js"), script)?;
        fs::write(
            root.join("package.json"),
            r#"{"name":"shim","version":"1.0.0","scripts":{"test":"node check.js"}}"#,
        )?;
        let (result, lifecycle) = run(&root, &["npm", "test"]).await;
        let observed = lifecycle.snapshot()?;
        let output = result.map_err(|error| format!("{}: {observed:?}", error.message))?;
        assert_eq!(
            output.exit_code,
            Some(expected),
            "{}",
            output.stderr_scrubbed
        );
        assert_eq!(output.stdout_scrubbed.contains("ran"), expected == 0);
        assert!(observed.completion_proven(), "{observed:?}");
    }
    Ok(())
}

/// Runs `npm test` on `script`, which connects back once its processes are up.
async fn npm_test_with_connection(
    script: &str,
    on_connected: impl AsyncFnOnce(),
) -> Result<
    (
        Result<ScrubbedExecOutput, WorkflowBoardRequestError>,
        CheckLifecycle,
    ),
    Box<dyn std::error::Error>,
> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();
    let workspace = tempfile::tempdir()?;
    let root = workspace.path().canonicalize()?;
    fs::write(
        root.join("check.js"),
        script.replace("PORT", &port.to_string()),
    )?;
    fs::write(
        root.join("package.json"),
        r#"{"name":"shim","version":"1.0.0","scripts":{"test":"node check.js"}}"#,
    )?;
    let check = run(&root, &["npm", "test"]);
    tokio::pin!(check);
    let (mut connection, _) = tokio::select! {
        (result, _) = &mut check => {
            return Err(format!("check ended early: {:?}", result.map(|o| o.stderr_scrubbed)).into());
        }
        accepted = listener.accept() => accepted?,
    };
    on_connected().await;
    let finished = check.await;
    // Windows closes a process's sockets when it ends, so this read returns only once it is gone.
    let mut rest = Vec::new();
    let _ = connection.read_to_end(&mut rest).await;
    Ok(finished)
}

#[tokio::test]
async fn npm_test_over_its_time_limit_fails_with_every_process_ended() -> TestResult {
    let (result, lifecycle) = npm_test_with_connection(
        "require('net').connect(PORT, '127.0.0.1'); setInterval(() => {}, 60000);",
        async || {
            tokio::time::pause();
            tokio::time::advance(MAX_CHECK_DURATION).await;
            tokio::time::resume();
        },
    )
    .await?;
    let message = result.err().ok_or("a timed out check must fail")?.message;
    assert!(message.contains("runtime limit exceeded"), "{message}");
    let observed = lifecycle.snapshot()?;
    assert!(observed.completion_proven(), "{observed:?}");
    Ok(())
}

#[tokio::test]
async fn npm_test_ends_a_process_its_script_left_running() -> TestResult {
    let (result, lifecycle) = npm_test_with_connection(
        "const child = require('child_process').spawn(process.execPath, ['-e', \
         \"require('net').connect(PORT, '127.0.0.1', () => process.send('up')); setInterval(() => {}, 60000)\"], \
         { detached: true, stdio: ['ignore', 'ignore', 'ignore', 'ipc'] }); \
         child.on('message', () => process.exit(0));",
        async || {},
    )
    .await?;
    assert_eq!(result.map_err(|error| error.message)?.exit_code, Some(0));
    let observed = lifecycle.snapshot()?;
    assert!(observed.completion_proven(), "{observed:?}");
    Ok(())
}

#[tokio::test]
async fn batch_launcher_gets_literal_arguments_or_is_never_started() -> TestResult {
    let workspace = tempfile::tempdir()?;
    let root = workspace.path().canonicalize()?;
    fs::create_dir(root.join("bin"))?;
    // The same pair npm installs: a Unix script, and the launcher Windows can start.
    fs::write(root.join("bin/tool"), "#!/bin/sh\nexit 9\n")?;
    fs::write(root.join("bin/tool.cmd"), "@node \"%~dp0echo.js\" %*\r\n")?;
    fs::write(
        root.join("bin/echo.js"),
        "require('fs').writeFileSync('echo.json', JSON.stringify(process.argv.slice(2)))",
    )?;
    let literal = [
        "two words",
        "(x)",
        "a,b=c",
        r"C:\dir\",
        "größe",
        "*.js",
        "--flag=1",
    ];
    let argv: Vec<&str> = std::iter::once("bin/tool").chain(literal).collect();
    let (result, _) = run(&root, &argv).await;
    let output = result.map_err(|error| error.message)?;
    assert_eq!(output.exit_code, Some(0), "{}", output.stderr_scrubbed);
    // Written relative to the check's folder, so finding it here also proves where the check ran.
    let echoed: Vec<String> = serde_json::from_str(&fs::read_to_string(root.join("echo.json"))?)?;
    assert_eq!(echoed, literal);

    fs::copy(root.join("bin/tool.cmd"), root.join("bin/%x%.cmd"))?;
    let (result, lifecycle) = run(&root, &["bin/%x%"]).await;
    assert!(result.is_err());
    assert_eq!(lifecycle.snapshot()?.direct_pid, None);

    for unsafe_argument in [
        "%PATH%",
        "a&calc",
        "a|b",
        "^x",
        "say \"hi\"",
        "!x!",
        ">out",
        "<in",
    ] {
        let (result, lifecycle) = run(&root, &["bin/tool", unsafe_argument]).await;
        assert!(result.is_err(), "{unsafe_argument}");
        assert_eq!(lifecycle.snapshot()?.direct_pid, None, "{unsafe_argument}");
    }
    Ok(())
}
