use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
};

use tao::event_loop::EventLoopProxy;

use super::{BaseDirOrigin, DesktopLaunchConfig, DesktopSidecarPolicy, DesktopUserEvent};

const PHASES: [&str; 8] = [
    "mainRendererReady",
    "board",
    "product",
    "design",
    "designSaveRequested",
    "designSaved",
    "overviewCard",
    "designReopened",
];
thread_local! {
    static PHASE_LOG: RefCell<Option<Vec<String>>> = const { RefCell::new(None) };
    static DIAGNOSTICS: RefCell<Vec<serde_json::Value>> = const { RefCell::new(Vec::new()) };
    static NAVIGATION_REQUESTED: Cell<bool> = const { Cell::new(false) };
}

pub(super) fn active() -> bool {
    PHASE_LOG.with(|log| log.borrow().is_some())
}

pub(super) fn receive(body: &str, proxy: &EventLoopProxy<DesktopUserEvent>) -> bool {
    if !active() || body.len() > 512 {
        return false;
    }
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return false;
    };
    if value["method"] == "test.nativeRenderer.navigate" {
        let ready = PHASE_LOG.with(|log| {
            log.borrow()
                .as_ref()
                .is_some_and(|v| v.as_slice() == ["mainRendererReady"])
        });
        if ready && !NAVIGATION_REQUESTED.with(|requested| requested.replace(true)) {
            let _ = proxy.send_event(DesktopUserEvent::RendererProofNavigate);
        }
        return true;
    }
    if value["method"] == "test.nativeRenderer.diagnostic" {
        let safe = serde_json::json!({
            "scriptStarted": value["scriptStarted"] == true,
            "domReady": value["domReady"] == true,
            "desktopBridgePresent": value["desktopBridgePresent"] == true,
            "rootMounted": value["rootMounted"] == true,
            "sidebarBoardPresent": value["sidebarBoardPresent"] == true,
            "boardTabPresent": value["boardTabPresent"] == true,
        });
        DIAGNOSTICS.with(|log| {
            let mut log = log.borrow_mut();
            if log.len() < 8 && log.last() != Some(&safe) {
                log.push(safe);
            }
        });
        return true;
    }
    if value["method"] != "test.nativeRenderer.phase" {
        return false;
    }
    PHASE_LOG.with(|log| {
        let mut log = log.borrow_mut();
        let Some(phases) = log.as_mut() else { return };
        if phases.len() >= PHASES.len() {
            return;
        }
        if value["phase"].as_str() == PHASES.get(phases.len()).copied() {
            phases.push(PHASES[phases.len()].into());
        } else {
            phases.push("invalidPhase".into());
        }
        if phases.len() >= PHASES.len() || phases.last().is_some_and(|v| v == "invalidPhase") {
            let _ = proxy.send_event(DesktopUserEvent::SmokeComplete);
        }
    });
    true
}

pub(super) const SCRIPT: &str = include_str!("window_host_renderer_proof.js");
pub(super) const NAVIGATION_SCRIPT: &str = r"location.hash = '/projects/a143f08e-ca39-420b-96d7-b45bb65fadd6%3Ad%3A%5Ct3code-realignment-evidence%5Clive-web-proof-project-20261129/board?env=a143f08e-ca39-420b-96d7-b45bb65fadd6&projectId=99794e95-ba14-4a64-97bf-17530cd89a91';";

fn inputs() -> Result<Option<(String, PathBuf)>, String> {
    if std::env::var("LEGION_TEST_NATIVE_RENDERER_PROOF").as_deref()
        != Ok("Q02_DISPOSABLE_DESIGN_DRAFT")
    {
        return Ok(None);
    }
    let origin = std::env::var("LEGION_TEST_NATIVE_RENDERER_ORIGIN")
        .map_err(|_| "Explicit disposable loopback origin required")?;
    let uri: http::Uri = origin.parse().map_err(|_| "Invalid proof origin")?;
    if uri.scheme_str() != Some("http")
        || uri.host() != Some("127.0.0.1")
        || uri.port_u16().is_none_or(|port| port == 0)
        || uri.path() != "/"
        || uri.query().is_some()
        || uri
            .authority()
            .is_none_or(|authority| authority.as_str().contains('@'))
    {
        return Err("Only an explicit pure HTTP loopback origin is supported".into());
    }
    let home = PathBuf::from(
        std::env::var("LEGION_TEST_NATIVE_RENDERER_HOME")
            .map_err(|_| "Fresh disposable proof home required")?,
    );
    if !home.is_absolute() || home.exists() {
        return Err(
            "Proof home must be a new absolute directory; existing profiles are forbidden".into(),
        );
    }
    if std::env::var("LEGIONCODE_DEV_AUTH_TOKEN").is_err() {
        return Err("The ordinary disposable native bootstrap must be supplied".into());
    }
    Ok(Some((origin, home)))
}

#[test]
fn native_main_renderer_authenticates_and_saves_design_draft() -> Result<(), String> {
    let Some((origin, home)) = inputs()? else {
        eprintln!("NOT RUN: opt-in disposable Windows native renderer proof");
        return Ok(());
    };
    std::fs::create_dir(&home).map_err(|_| "Cannot create fresh proof home")?;
    let profile = home.join("webview-data");
    PHASE_LOG.with(|log| *log.borrow_mut() = Some(Vec::new()));
    DIAGNOSTICS.with(|log| log.borrow_mut().clear());
    NAVIGATION_REQUESTED.with(|requested| requested.set(false));
    let result = super::launch_desktop_window(&DesktopLaunchConfig {
        base_dir: home.clone(),
        base_dir_origin: BaseDirOrigin::Explicit,
        dev_url: Some(origin),
        web_data_dir: Some(profile),
        allow_any_thread: true,
        sidecar_policy: DesktopSidecarPolicy::Disabled,
        enable_control_server: false,
        smoke_timeout_ms: 60_000,
        ..DesktopLaunchConfig::default()
    });
    let phases = PHASE_LOG.with(|log| log.borrow_mut().take().unwrap_or_default());
    let diagnostics = DIAGNOSTICS.with(|log| std::mem::take(&mut *log.borrow_mut()));
    let report = result.map_err(|_| "Native renderer launch failed")?;
    let passed = phases == PHASES && report.checks.webview_loaded && report.passed;
    let evidence = serde_json::json!({"schemaVersion":"native-main-renderer-proof/v2",
        "passed":passed,"phases":phases,"diagnostics":diagnostics,"webviewLoaded":report.checks.webview_loaded,
        "modelTurnsStarted":0,"mutationsRequested":usize::from(phases.iter().any(|phase| phase == "designSaveRequested")),
        "entryMode":"fixedSameOriginHashRoute",
        "sidebarExercised":false});
    std::fs::write(
        home.join("renderer-proof.json"),
        serde_json::to_vec_pretty(&evidence).map_err(|_| "Cannot encode proof evidence")?,
    )
    .map_err(|_| "Cannot retain proof evidence")?;
    if !passed {
        return Err("Main renderer did not complete the disposable Design draft journey".into());
    }
    Ok(())
}
