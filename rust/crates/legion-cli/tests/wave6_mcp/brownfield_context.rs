use super::{TestResult, boot, issue_mcp_tok, mcp_post, seed_card_stage_thread};
use legion_persistence::SqliteStore;
use legion_persistence::project_store::{
    CreateProjectInput, create_project, ensure_project_store_schema,
};
use reqwest::Client;
use serde_json::{Value, json};

#[tokio::test]
async fn scoped_spec_proposal_adds_captured_brownfield_context_without_replacing_draft()
-> TestResult {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("repo");
    std::fs::create_dir(&root)?;
    std::fs::write(root.join("README.md"), "Observed existing account storage")?;
    let server = boot(&tmp.path().join("host")).await?;
    let token = {
        let store = SqliteStore::open(server.paths().db_path.clone())?;
        let conn = store.connection();
        ensure_project_store_schema(conn)?;
        create_project(
            conn,
            &CreateProjectInput::new(&*root.to_string_lossy()).with_project_id("proj-mcp-wb"),
        )?;
        seed_card_stage_thread(
            conn,
            "brownfield-card",
            "brownfield-run",
            "spec",
            "brownfield-thread",
        )?;
        conn.execute(
            "UPDATE workflow_board_cards SET intake_goal='change' WHERE card_id='brownfield-card'",
            [],
        )?;
        issue_mcp_tok(conn, "thread:brownfield-thread")?
    };
    let context = json!({
        "observations":[{"id":"OBS-STORAGE","statement":"Account storage is documented","sourcePaths":["README.md"],"limitations":"Source inspection only"}],
        "preservation":[{"id":"KEEP-STORAGE","statement":"Preserve existing account storage","observationIds":["OBS-STORAGE"]}],
        "intendedChanges":[],
        "uncertainties":[{"id":"UNKNOWN-RETENTION","question":"What retention period is required?","investigation":"Ask the product owner","owner":"Product owner","revisitWhen":"Before selecting a retention policy"}]
    });
    let http = Client::new();
    let result = propose(
        &http,
        server.origin(),
        &token,
        json!({"stage":"spec","expectedRevision":1,"brownfieldContext":context}),
    )
    .await?;
    assert_eq!(result["result"]["isError"], false, "{result}");
    let saved = &result["result"]["structuredContent"]["card"]["spec"]["brownfieldContext"];
    assert_eq!(saved["observations"], context["observations"]);
    assert_eq!(saved["preservation"], context["preservation"]);
    assert_eq!(saved["uncertainties"], context["uncertainties"]);
    assert_eq!(saved["sources"][0]["path"], "README.md");
    assert!(
        saved["sources"][0]["digest"]
            .as_str()
            .is_some_and(|digest| digest.starts_with("sha256:"))
    );
    let appended = verify_append_behavior(&http, server.origin(), &token, &result).await?;
    verify_refusals(&http, server.origin(), &token, &appended).await?;
    std::fs::write(root.join("README.md"), "Source changed after inspection")?;
    let refused=propose(&http,server.origin(),&token,json!({"stage":"spec","expectedRevision":appended["result"]["structuredContent"]["revision"],"brownfieldContext":context})).await?;
    assert_eq!(
        refused["result"]["isError"], true,
        "stale observations must retain their earlier source identity: {refused}"
    );
    let store = SqliteStore::open(server.paths().db_path.clone())?;
    let stored: String = store.connection().query_row(
        "SELECT spec_json FROM workflow_board_cards WHERE card_id='brownfield-card'",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(
        serde_json::from_str::<Value>(&stored)?["brownfieldContext"],
        appended["result"]["structuredContent"]["card"]["spec"]["brownfieldContext"]
    );
    server.shutdown().await?;
    Ok(())
}

async fn verify_append_behavior(
    http: &Client,
    origin: &str,
    token: &str,
    first: &Value,
) -> Result<Value, Box<dyn std::error::Error>> {
    let additions = json!({"observations":[{"id":"OBS-RELOAD","statement":"The readme identifies stored account behavior","sourcePaths":["README.md"],"limitations":"Runtime reload was not exercised"}],"preservation":[{"id":"KEEP-READS","statement":"Keep existing documented reads","observationIds":["OBS-STORAGE"]}],"intendedChanges":[{"id":"CHANGE-RETENTION","statement":"Propose an explicit retention policy after the owner responds"}],"uncertainties":[]});
    let revision = &first["result"]["structuredContent"]["revision"];
    let missing = propose(
        http,
        origin,
        token,
        json!({"stage":"spec","brownfieldContext":additions}),
    )
    .await?;
    assert_eq!(missing["result"]["isError"], true);
    let next = propose(
        http,
        origin,
        token,
        json!({"stage":"spec","expectedRevision":revision,"brownfieldContext":additions}),
    )
    .await?;
    assert_eq!(next["result"]["isError"], false, "{next}");
    let saved = &next["result"]["structuredContent"]["card"]["spec"]["brownfieldContext"];
    let prior = &first["result"]["structuredContent"]["card"]["spec"]["brownfieldContext"];
    assert_eq!(
        saved["observations"]
            .as_array()
            .ok_or("observations")?
            .len(),
        2
    );
    assert_eq!(saved["observations"][0], prior["observations"][0]);
    assert_eq!(saved["preservation"][0], prior["preservation"][0]);
    assert_eq!(saved["uncertainties"], prior["uncertainties"]);
    assert_eq!(saved["sources"], prior["sources"]);
    assert!(next["result"]["structuredContent"]["card"]["specApproval"].is_null());
    let repeated=propose(http,origin,token,json!({"stage":"spec","expectedRevision":next["result"]["structuredContent"]["revision"],"brownfieldContext":additions})).await?;
    assert_eq!(repeated["result"]["isError"], false, "{repeated}");
    assert_eq!(
        repeated["result"]["structuredContent"]["card"]["spec"]["brownfieldContext"],
        *saved
    );
    let stale = propose(
        http,
        origin,
        token,
        json!({"stage":"spec","expectedRevision":revision,"brownfieldContext":additions}),
    )
    .await?;
    assert_eq!(stale["result"]["isError"], true);
    Ok(repeated)
}

async fn verify_refusals(http: &Client, origin: &str, token: &str, current: &Value) -> TestResult {
    let context = &current["result"]["structuredContent"]["card"]["spec"]["brownfieldContext"];
    let base = json!({"stage":"spec","expectedRevision":current["result"]["structuredContent"]["revision"],"brownfieldContext":{"observations":[],"preservation":[],"intendedChanges":[],"uncertainties":[]}});
    let mut altered = base.clone();
    altered["brownfieldContext"]["observations"] = json!([context["observations"][0]]);
    altered["brownfieldContext"]["observations"][0]["statement"] =
        json!("Replace the user's existing record");
    let mut unsafe_path = base.clone();
    unsafe_path["brownfieldContext"]["observations"] = json!([{"id":"OBS-UNSAFE","statement":"Attempt unsafe source","sourcePaths":["../outside.txt"],"limitations":"Attempt"}]);
    let mut claimed_sources = base.clone();
    claimed_sources["brownfieldContext"]["sources"] =
        json!([{"path":"README.md","digest":"agent-issued"}]);
    let mut self_approval = base.clone();
    self_approval["approveSpec"] = json!(true);
    let mut wrong_card = base.clone();
    wrong_card["cardId"] = json!("another-card");
    let mut wrong_kind = base;
    wrong_kind["kind"] = json!("explore");
    for args in [
        altered,
        unsafe_path,
        claimed_sources,
        self_approval,
        wrong_card,
        wrong_kind,
    ] {
        let refused = propose(http, origin, token, args).await?;
        assert_eq!(refused["result"]["isError"], true, "{refused}");
    }
    Ok(())
}

#[tokio::test]
async fn scoped_brownfield_context_requires_existing_intake_and_unapproved_spec() -> TestResult {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("repo");
    std::fs::create_dir(&root)?;
    std::fs::write(root.join("README.md"), "Existing behavior")?;
    let server = boot(&tmp.path().join("host")).await?;
    let http = Client::new();
    for (mode, allowed) in [
        ("maintenance", true),
        ("audit", true),
        ("codebase", true),
        ("greenfield", false),
        ("approved", false),
        ("invalid-draft", false),
    ] {
        let (token, revision) = {
            let store = SqliteStore::open(server.paths().db_path.clone())?;
            let conn = store.connection();
            ensure_project_store_schema(conn)?;
            if mode == "maintenance" {
                create_project(
                    conn,
                    &CreateProjectInput::new(&*root.to_string_lossy())
                        .with_project_id("proj-mcp-wb"),
                )?;
            }
            seed_card_stage_thread(
                conn,
                mode,
                &format!("run-{mode}"),
                "spec",
                &format!("thread-{mode}"),
            )?;
            if matches!(mode, "maintenance" | "audit") {
                conn.execute(
                    "UPDATE workflow_board_cards SET intake_goal=?2 WHERE card_id=?1",
                    [mode, mode],
                )?;
            }
            if mode == "codebase" {
                conn.execute(
                    "UPDATE workflow_board_cards SET source_type='codebase' WHERE card_id=?1",
                    [mode],
                )?;
            }
            if mode == "invalid-draft" {
                conn.execute("UPDATE workflow_board_cards SET intake_goal='change', spec_json=?1 WHERE card_id='invalid-draft'",[r#"{"brownfieldContext":{"legacy-invalid":true}}"#])?;
            }
            let revision = if mode == "approved" {
                legion_persistence::workflow_board_repo::approve_spec(
                    conn,
                    &legion_persistence::workflow_board_repo::ApproveSpecInput {
                        card_id: mode,
                        revision_id: "human-spec-revision",
                        approval_id: "human-spec-approval",
                        expected_revision: 1,
                        expected_spec_digest: None,
                        wireframes_digest: None,
                        approved_by: "human",
                    },
                    super::TS,
                )?
                .card
                .revision
            } else {
                1
            };
            (
                issue_mcp_tok(conn, &format!("thread:thread-{mode}"))?,
                revision,
            )
        };
        let args = json!({"stage":"spec","expectedRevision":revision,"intakeGoal":"change","brownfieldContext":{"observations":[{"id":"OBS","statement":"Existing behavior is documented","sourcePaths":["README.md"],"limitations":"Source inspection only"}],"preservation":[],"intendedChanges":[],"uncertainties":[]}});
        let result = propose(&http, server.origin(), &token, args).await?;
        assert_eq!(result["result"]["isError"], !allowed, "{mode}: {result}");
        if !allowed {
            let store = SqliteStore::open(server.paths().db_path.clone())?;
            let (current_revision, spec_json): (i64, String) = store.connection().query_row(
                "SELECT revision,spec_json FROM workflow_board_cards WHERE card_id=?1",
                [mode],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            assert_eq!(current_revision, revision);
            if mode == "invalid-draft" {
                assert_eq!(
                    serde_json::from_str::<Value>(&spec_json)?,
                    json!({"brownfieldContext":{"legacy-invalid":true}})
                );
            } else {
                assert!(
                    serde_json::from_str::<Value>(&spec_json)?
                        .get("brownfieldContext")
                        .is_none()
                );
            }
        }
    }
    server.shutdown().await?;
    Ok(())
}

async fn propose(
    http: &Client,
    origin: &str,
    token: &str,
    arguments: Value,
) -> Result<Value, Box<dyn std::error::Error>> {
    Ok(mcp_post(http,origin,token,None,json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"legion_workflow_board_propose","arguments":arguments}})).await?.1)
}
