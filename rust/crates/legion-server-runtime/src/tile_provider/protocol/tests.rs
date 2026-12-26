use super::*;

#[test]
fn isolated_launch_covers_every_advertised_cli_driver() {
    let selection = json!({"instanceId":"chosen","model":"selected"});
    for spec in legion_providers::drivers::BUILTIN_DRIVER_SPECS
        .iter()
        .filter(|s| s.supports_text_generation)
    {
        let cfg = InstanceConfig {
            driver: spec.slug.to_owned(),
            binary_path: None,
            home_path: None,
            base_url: None,
            api_key: None,
            extra_args: vec![],
            env: BTreeMap::new(),
        };
        let launch = launch_spec(
            Path::new("settings.json"),
            &cfg,
            &selection,
            Path::new("isolated"),
        )
        .expect("supported adapter");
        assert_ne!(launch.executable, "");
        assert!(
            !launch
                .args
                .iter()
                .any(|arg| arg == "--always-approve" || arg == "--dangerously-skip-permissions")
        );
    }
}

fn fixture(source: &str) -> (tempfile::TempDir, ProviderLaunchSpec) {
    let directory = tempfile::tempdir().expect("fixture directory");
    let script = directory.path().join("provider.mjs");
    std::fs::write(&script, source).expect("fixture source");
    let spec = ProviderLaunchSpec {
        executable: "node".to_owned(),
        args: vec![script.to_string_lossy().into_owned()],
        env: BTreeMap::new(),
        removed_env_keys: vec![],
        cwd: None,
        cancel_behavior: "interrupt",
    };
    (directory, spec)
}

#[tokio::test]
async fn live_fixture_claude_runs_explicit_selection_without_tools() {
    let (directory, mut spec) = fixture(
        r#"
        import assert from 'node:assert/strict';
        const args = process.argv.slice(2);
        assert.equal(args[args.indexOf('--tools') + 1], '');
        assert.equal(args[args.indexOf('--permission-mode') + 1], 'dontAsk');
        assert.equal(args[args.indexOf('--model') + 1], 'chosen-model');
        assert.ok(args.includes('--no-session-persistence'));
        let input = ''; for await (const part of process.stdin) input += part;
        assert.equal(input, 'synthetic tile');
        process.stdout.write(JSON.stringify({is_error:false,result:'{"answer":"fixture"}'}));
    "#,
    );
    let result = claude(
        &mut spec,
        Some("chosen-model"),
        "synthetic tile",
        directory.path(),
    )
    .await
    .expect("headless response");
    assert_eq!(result, r#"{"answer":"fixture"}"#);
}

#[tokio::test]
async fn live_fixture_codex_disables_discovered_mcp_and_reads_final_message() {
    let (directory, mut spec) = fixture(
        r#"
        import assert from 'node:assert/strict'; import fs from 'node:fs';
        const args = process.argv.slice(2);
        if (args.includes('mcp')) {
            console.log(JSON.stringify([{name:'with.dot',enabled:true,transport:{type:'stdio'}}]));
        } else {
            assert.equal(args[0], 'exec');
            assert.equal(args[args.indexOf('--model') + 1], 'chosen-model');
            assert.equal(args[args.indexOf('--sandbox') + 1], 'read-only');
            assert.ok(args.includes('features.shell_tool=false'));
            assert.ok(args.includes('features.hooks=false'));
            assert.ok(args.includes('mcp_servers={"with.dot"={enabled=false,command="legion-disabled-mcp"}}'));
            assert.ok(args.includes('--ephemeral'));
            let text = ''; for await (const part of process.stdin) text += part;
            assert.equal(text, 'synthetic tile');
            fs.writeFileSync(args[args.indexOf('--output-last-message') + 1], 'fixture answer');
        }
    "#,
    );
    let script = &spec.args[0];
    let shim = directory.path().join(if cfg!(windows) {
        "provider.cmd"
    } else {
        "provider.sh"
    });
    if cfg!(windows) {
        std::fs::write(&shim, format!("@node \"{script}\" %*\r\n")).expect("fixture shim");
    } else {
        // Linux refuses to run a file open for writing, and a test forking on another thread can
        // inherit that handle. `install` writes the script outside this process.
        let source = directory.path().join("provider.txt");
        std::fs::write(
            &source,
            format!("#!/bin/sh\nexec node \"{script}\" \"$@\"\n"),
        )
        .expect("fixture shim");
        let installed = std::process::Command::new("install")
            .args(["-m", "700"])
            .args([&source, &shim])
            .status()
            .expect("install shim");
        assert!(installed.success());
    }
    spec.executable = shim.to_string_lossy().into_owned();
    spec.args.clear();
    assert_eq!(
        codex(
            &mut spec,
            Some("chosen-model"),
            "synthetic tile",
            directory.path()
        )
        .await
        .expect("codex response"),
        "fixture answer"
    );
}

#[tokio::test]
async fn live_fixture_cursor_uses_isolated_denials_and_explicit_model() {
    let (directory, mut spec) = fixture(
        r"
        import assert from 'node:assert/strict'; import fs from 'node:fs';
        const config = JSON.parse(fs.readFileSync(process.env.CURSOR_CONFIG_DIR + '/cli-config.json', 'utf8'));
        assert.deepEqual(config.permissions.allow, []);
        for (const tool of ['Read(*)','Write(*)','Shell(*)','Mcp(*)']) assert.ok(config.permissions.deny.includes(tool));
        assert.ok(process.argv.includes('chosen-model'));
        let input = ''; for await (const part of process.stdin) input += part;
        assert.equal(input, 'synthetic tile');
        process.stdout.write(JSON.stringify({type:'result',is_error:false,result:'fixture answer'}) + '\n');
    ",
    );
    assert_eq!(
        cursor(
            &mut spec,
            Some("chosen-model"),
            "synthetic tile",
            directory.path()
        )
        .await
        .expect("cursor response"),
        "fixture answer"
    );
}

#[tokio::test]
async fn live_fixture_pi_sets_model_and_collects_only_assistant_text() {
    let (directory, mut spec) = fixture(
        r"
        import assert from 'node:assert/strict'; import readline from 'node:readline';
        for (const flag of ['--no-tools','--no-extensions','--no-session']) assert.ok(process.argv.includes(flag));
        for await (const line of readline.createInterface({input:process.stdin})) {
            const m = JSON.parse(line);
            if (m.type === 'set_model') {
                assert.equal(m.provider, 'vendor'); assert.equal(m.modelId, 'chosen');
                console.log(JSON.stringify({id:m.id,type:'response',success:true}));
            } else if (m.type === 'prompt') {
                assert.equal(m.message, 'synthetic tile');
                console.log(JSON.stringify({type:'message_end',message:{role:'assistant',content:[{type:'thinking',text:'private'},{type:'text',text:'fixture answer'}]}}));
                console.log(JSON.stringify({type:'agent_end'}));
                break;
            }
        }
    ",
    );
    assert_eq!(
        pi(
            &mut spec,
            Some("vendor/chosen"),
            "synthetic tile",
            directory.path()
        )
        .await
        .expect("pi response"),
        "fixture answer"
    );
}

const ACP_FIXTURE: &str = r"
    import assert from 'node:assert/strict'; import readline from 'node:readline';
    for await (const line of readline.createInterface({input:process.stdin})) {
        const m = JSON.parse(line); let result = {};
        if (m.method === 'initialize') {
            assert.equal(m.params.clientCapabilities.fs.readTextFile, false);
            assert.equal(m.params.clientCapabilities.fs.writeTextFile, false);
            assert.equal(m.params.clientCapabilities.terminal, false);
        } else if (m.method === 'session/new') {
            assert.deepEqual(m.params.mcpServers, []);
            result = {sessionId:'fixture-session',models:{currentModelId:'old-model'},modes:{availableModes:[{id:'ask'}]}};
        } else if (m.method === 'session/set_config_option') {
            if (m.params.configId === 'model') {
                assert.equal(m.params.value, 'chosen-model');
                result = {configOptions:[{id:'model',currentValue:'chosen-model'}]};
            } else {
                assert.equal(m.params.configId, 'autopilot'); assert.equal(m.params.value, 'off');
            }
        } else if (m.method === 'session/set_model') {
            assert.equal(m.params.modelId, 'chosen-model');
        } else if (m.method === 'session/set_mode') {
            assert.equal(m.params.modeId, 'ask');
        } else if (m.method === 'session/prompt') {
            assert.equal(m.params.prompt[0].text, 'synthetic tile');
            console.log(JSON.stringify({jsonrpc:'2.0',method:'session/update',params:{update:{sessionUpdate:'agent_message_chunk',content:{type:'text',text:'fixture answer'}}}}));
            result = {stopReason:'end_turn'};
        }
        console.log(JSON.stringify({jsonrpc:'2.0',id:m.id,result}));
    }
";

#[tokio::test]
async fn live_fixture_acp_negotiates_denied_client_capabilities_for_each_driver() {
    for driver in ["grok", "opencode", "kiro", "antigravity"] {
        let (directory, spec) = fixture(ACP_FIXTURE);
        assert_eq!(
            acp(
                &spec,
                driver,
                Some("chosen-model"),
                "synthetic tile",
                directory.path()
            )
            .await
            .expect("acp response"),
            "fixture answer"
        );
    }
}

#[tokio::test]
async fn live_fixture_acp_rejects_tools_instead_of_granting_permission() {
    let source = ACP_FIXTURE.replace("assert.equal(m.params.prompt[0].text, 'synthetic tile');", "console.log(JSON.stringify({jsonrpc:'2.0',id:99,method:'session/request_permission',params:{}}));");
    let (directory, spec) = fixture(&source);
    let error = acp(
        &spec,
        "grok",
        Some("chosen-model"),
        "synthetic tile",
        directory.path(),
    )
    .await
    .expect_err("tools refused");
    assert!(error.contains("attempted to use a tool"));
}

#[tokio::test]
async fn live_fixture_failed_cli_cannot_return_a_successful_proposal() {
    let (directory, mut spec) = fixture(
        "process.stdin.resume(); process.stdin.on('end', () => {console.log(JSON.stringify({result:'pretend success'}));process.exitCode=1});",
    );
    assert!(
        claude(
            &mut spec,
            Some("chosen-model"),
            "synthetic tile",
            directory.path()
        )
        .await
        .is_err()
    );
}

#[tokio::test]
async fn live_fixture_oversized_output_is_rejected() {
    let (directory, mut spec) = fixture(
        "process.stdin.resume(); process.stdin.on('end', () => process.stdout.write('x'.repeat(2 * 1024 * 1024 + 1)));",
    );
    let error = claude(
        &mut spec,
        Some("chosen-model"),
        "synthetic tile",
        directory.path(),
    )
    .await
    .expect_err("output bound");
    assert!(error.contains("output limit"));
}
