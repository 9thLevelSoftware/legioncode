use legion_persistence::project_store::{CreateProjectInput, create_project};
use legion_persistence::sqlite::SqliteStore;
use legion_persistence::workflow_board_repo::{CreateCardInput, create_card};

use super::*;

#[test]
fn tile_context_keeps_qualified_disconnected_and_draft_nodes_across_stages() {
    let snapshot = json!({
        "project": {"id": "project", "title": "Planner"},
        "product": {"draft": {"target": {
            "capabilities": [{"id": "save", "title": "Save"}, {"id": "offline", "title": "Offline"}],
            "journeys": [], "requirements": [{"id": "persist", "capabilityId": "save", "statement": "Persist"}],
        }}, "coverage": []},
        "design": {"draft": {"content": {"artifacts": [
            {"id": "storage", "title": "Storage", "requirementIds": ["persist"], "sourceRefs": ["src/store.ts"]}
        ]}}},
        "cards": [
            {"cardId": "first", "title": "First", "stage": "spec", "revision": 1,
             "spec": {"acceptanceCriteria": [{"id": "AC-1", "text": "Original"}]},
             "plan": {"tasks": [{"taskId": "TSK-1", "title": "Persist"}], "checks": [{"id": "save-check", "ownerTaskId": "TSK-1", "criterionId": "AC-1"}]}},
            {"cardId": "second", "title": "Second", "stage": "ship", "revision": 3,
             "spec": {"acceptanceCriteria": [{"id": "AC-1", "text": "Other feature"}]},
             "plan": {"tasks": [{"taskId": "TSK-1", "title": "Unrelated task"}]}}
        ],
        "drafts": {"features": {"first": {"baseRevision": 1,
            "spec": {"title": "Draft title", "acceptanceCriteria": [{"id": "AC-1", "text": "Draft criterion"}]},
            "plan": {"tasks": [{"taskId": "TSK-1", "title": "Edited task"}, {"taskId": "TSK-2", "title": "Additional task", "dependsOn": ["TSK-1"]}], "checks": [{"id": "draft-check", "ownerTaskId": "TSK-2", "criterionId": "AC-1"}]}
        }}}
    });
    let (nodes, edges, isolated) = graph::project(&snapshot);
    let find = |kind, id, card| {
        nodes.iter().find(|node| {
            node["kind"] == kind && node["id"] == id && node["cardId"].as_str() == card
        })
    };
    assert_eq!(
        find("feature", "first", None).map(|node| &node["label"]),
        Some(&json!("Draft title"))
    );
    assert_eq!(
        find("criterion", "AC-1", Some("first")).map(|node| &node["label"]),
        Some(&json!("Draft criterion"))
    );
    assert_eq!(
        find("criterion", "AC-1", Some("second")).map(|node| &node["label"]),
        Some(&json!("Other feature"))
    );
    assert!(find("task", "TSK-2", Some("first")).is_some());
    assert!(find("task", "TSK-1", Some("second")).is_some());
    assert!(edges.iter().any(|edge| edge["kind"] == "design"
        && edge["source"]["id"] == "persist"
        && edge["target"]["id"] == "storage"));
    assert!(edges.iter().any(|edge| edge["kind"] == "depends"
        && edge["source"] == json!({"kind":"task","id":"TSK-1","cardId":"first"})
        && edge["target"] == json!({"kind":"task","id":"TSK-2","cardId":"first"})));
    assert!(isolated.contains(&json!({"kind":"capability","id":"offline"})));
    assert!(validate_drafts(&snapshot).is_ok());
    let mut stale = snapshot.clone();
    stale["drafts"]["features"]["first"]["baseRevision"] = json!(0);
    assert!(validate_drafts(&stale).is_err());
    assert_eq!(
        fingerprint(&json!({"a": 1, "b": {"c": 2, "d": 3}})).expect("identity"),
        fingerprint(&json!({"b": {"d": 3, "c": 2}, "a": 1})).expect("identity")
    );
    stale["drafts"]["features"]["unknown"] = json!({"baseRevision": 1});
    assert!(validate_drafts(&stale).is_err());
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "Exercises source identity, draft bases and cross-project confinement in one captured fixture"
)]
fn tile_context_reads_without_reconciling_and_rejects_stale_or_cross_project_application()
-> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("workspace");
    std::fs::create_dir_all(root.join("src"))?;
    std::fs::write(root.join("src/store.ts"), "export const value = 42;\n")?;
    std::fs::write(root.join(".env"), "PRIVATE=value")?;
    let store = SqliteStore::open_in_memory()?;
    let conn = store.into_connection();
    create_project(
        &conn,
        &CreateProjectInput::new(root.to_string_lossy()).with_project_id("project"),
    )?;
    create_project(
        &conn,
        &CreateProjectInput::new(temp.path().join("other").to_string_lossy())
            .with_project_id("other"),
    )?;
    for (id, project) in [("first", "project"), ("other-card", "other")] {
        create_card(
            &conn,
            &CreateCardInput {
                card_id: id,
                revision_id: &format!("revision-{id}"),
                project_id: project,
                title: id,
                brief: "Preserve existing behavior",
                intake_goal: None,
                brief_path: None,
                brief_digest: None,
                input_paths_json: None,
                source_type: "idea",
                assistance_mode: "balanced",
                workspace_strategy_json: "{\"type\":\"root\"}",
                worktree_path: None,
                branch: None,
                model_selection_json: None,
                runtime_mode: None,
                interaction_mode: None,
                spec_json: "{}",
                spec_digest: None,
                wireframes_digest: None,
            },
            "2026-12-11T12:00:00.000Z",
        )?;
    }
    let db = Arc::new(Mutex::new(conn));
    let service = TileContextService::new(Arc::clone(&db), temp.path().join("cache"));
    let mut input = json!({"projectId":"project","stage":"plan","tile":{"kind":"feature","id":"first"},"drafts":{"features":{}}});
    let changes = db
        .lock()
        .map_err(|error| error.to_string())?
        .total_changes();
    let first = service.snapshot(&input)?;
    assert_eq!(first["cards"].as_array().map(Vec::len), Some(1));
    assert_eq!(first["architecture"], first["featureArchitecture"]);
    assert!(
        first["cards"][0]["history"]
            .as_array()
            .is_none_or(Vec::is_empty)
    );
    assert!(
        first["cards"]
            .as_array()
            .into_iter()
            .flatten()
            .all(|card| card["cardId"] != "other-card")
    );
    assert!(
        first["architecture"]["nodes"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|node| node["path"] == "src/store.ts")
    );
    input["stage"] = json!("ship");
    assert_eq!(first["revision"], service.snapshot(&input)?["revision"]);
    assert_eq!(
        changes,
        db.lock()
            .map_err(|error| error.to_string())?
            .total_changes()
    );
    input["proposal"] = json!({"revision":first["revision"]});
    let snapshot = service.validation_snapshot(&input)?;
    let base = TileContextService::draft_base(&snapshot, &["first".into()], true, true)?;
    assert_eq!(base["cards"][0]["revisions"], json!([]));
    assert!(
        TileContextService::draft_base(&snapshot, &["other-card".into()], false, false).is_err()
    );
    let project = ProjectId::new("project")?;
    assert_eq!(
        service.read_source(&project, None, "src/store.ts")?["content"],
        "export const value = 42;\n"
    );
    assert!(service.read_source(&project, None, "../outside").is_err());
    assert!(service.read_source(&project, None, ".env").is_err());
    let other_card = WorkflowCardId::new("other-card")?;
    assert!(
        service
            .read_source(&project, Some(&other_card), "src/store.ts")
            .is_err()
    );
    std::fs::write(root.join("src/store.ts"), "export const value = 43;\n")?;
    let changed_source = service.snapshot(&input)?;
    assert_ne!(first["revision"], changed_source["revision"]);
    assert!(service.validation_snapshot(&input).is_err());
    input["proposal"]["revision"] = changed_source["revision"].clone();
    db.lock().map_err(|error| error.to_string())?.execute(
        "UPDATE workflow_board_cards SET revision=revision+1 WHERE card_id='first'",
        [],
    )?;
    assert!(service.validation_snapshot(&input).is_err());
    let cancelled = Arc::new(AtomicBool::new(true));
    let cancelled = service.with_cancellation(cancelled);
    assert!(
        cancelled
            .snapshot(&input)
            .expect_err("cancelled capture")
            .starts_with("cancelled:")
    );
    Ok(())
}

#[test]
fn tile_inventory_includes_execution_agents_and_release_checks() {
    let snapshot = json!({"project":{"id":"p"},"cards":[{"cardId":"a","stage":"execute","tasks":[{"taskId":"t"}],"taskExecutions":[{"taskId":"t","threadId":"agent"}]}],"release":{"currentCandidate":{"candidateId":"candidate","content":{"criteria":[{"id":"check"}]}}}});
    let (_, edges, _) = graph::project(&snapshot);
    for (from, to) in [("t", "agent"), ("candidate", "check")] {
        assert!(
            edges
                .iter()
                .any(|edge| edge["source"]["id"] == from && edge["target"]["id"] == to)
        );
    }
}
