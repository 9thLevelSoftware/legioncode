use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};

use legion_contracts::ids::{ProjectId, ThreadId, WorkflowCardId};
use legion_persistence::project_store::{CreateProjectInput, create_project};
use legion_persistence::workflow_board_repo::types::CreateCardInput;
use legion_persistence::workflow_board_repo::{create_card, ensure_workflow_board_schema};
use legion_server_runtime::architecture_service::{
    ArchitectureImpactInput, ArchitectureImportsInput, ArchitectureService,
    ArchitectureSnapshotInput, ArchitectureSourceInput,
};
use rusqlite::Connection;

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "Exercises cached graph, source confinement and feature-root parity in one fixture"
)]
fn project_architecture_is_confined_cached_and_source_linked()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let workspace = directory.path().join("workspace");
    fs::create_dir_all(workspace.join("src"))?;
    fs::write(
        workspace.join("src/main.ts"),
        "import { value } from './value';\nexport const result = value;\n",
    )?;
    fs::write(workspace.join("src/value.ts"), "export const value = 42;\n")?;
    fs::create_dir_all(workspace.join("api"))?;
    fs::write(
        workspace.join("api/index.ts"),
        "import { value } from '../src/value';\nexport const response = value;\n",
    )?;
    for args in [
        vec!["init"],
        vec!["add", "."],
        vec![
            "-c",
            "user.name=Architecture Test",
            "-c",
            "user.email=architecture@example.invalid",
            "commit",
            "-m",
            "baseline",
        ],
    ] {
        let output = std::process::Command::new("git")
            .current_dir(&workspace)
            .args(args)
            .output()?;
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let db = Connection::open_in_memory()?;
    let project = create_project(&db, &CreateProjectInput::new(workspace.to_string_lossy()))?;
    let project_id = ProjectId::new(project.id)?;
    let worktree = directory.path().join("worktree");
    fs::create_dir_all(worktree.join("src"))?;
    fs::write(
        worktree.join("src/worktree_only.rs"),
        "pub fn isolated() {}\n",
    )?;
    ensure_workflow_board_schema(&db)?;
    create_card(
        &db,
        &CreateCardInput {
            card_id: "feature",
            revision_id: "revision",
            project_id: project_id.as_str(),
            title: "Feature",
            brief: "A scoped feature",
            intake_goal: None,
            brief_path: None,
            brief_digest: None,
            input_paths_json: None,
            source_type: "codebase",
            assistance_mode: "guided",
            workspace_strategy_json: "{\"type\":\"worktree\"}",
            worktree_path: Some(&worktree.to_string_lossy()),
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
    let service =
        ArchitectureService::new(Arc::new(Mutex::new(db)), directory.path().join("cache"));
    let request = ArchitectureSnapshotInput {
        project_id: project_id.clone(),
        card_id: None,
        thread_id: None,
        scope: Some("src".into()),
        nodes_only: false,
    };
    let feature = service
        .snapshot(&ArchitectureSnapshotInput {
            project_id: project_id.clone(),
            card_id: Some(WorkflowCardId::new("feature")?),
            thread_id: None,
            scope: Some("src".into()),
            nodes_only: false,
        })
        .map_err(|error| error.message)?;
    assert!(
        feature
            .nodes
            .iter()
            .any(|node| node.id == "file:src/worktree_only.rs")
    );
    assert!(
        !feature
            .nodes
            .iter()
            .any(|node| node.id == "file:src/main.ts")
    );
    let first = service.snapshot(&request).map_err(|error| error.message)?;
    assert!(first.nodes.iter().any(|node| node.id == "file:src/main.ts"));
    assert!(!first.nodes.iter().any(|node| node.kind == "symbol"));
    let root = service
        .snapshot(&ArchitectureSnapshotInput {
            project_id: project_id.clone(),
            card_id: None,
            thread_id: None,
            scope: None,
            nodes_only: false,
        })
        .map_err(|error| error.message)?;
    assert!(root.nodes.iter().any(|node| node.id == "component:src"));
    assert!(!root.nodes.iter().any(|node| node.kind == "file"));
    assert!(root.edges.iter().any(|edge| edge.kind == "imports"
        && edge.source == "component:api"
        && edge.target == "component:src"));
    let cached = service.snapshot(&request).map_err(|error| error.message)?;
    assert_eq!(cached.source_revision, first.source_revision);
    let refreshed = service.refresh(&request).map_err(|error| error.message)?;
    assert!(refreshed.coverage.reused_files > 0);
    let source = service
        .source(&ArchitectureSourceInput {
            project_id: project_id.clone(),
            card_id: None,
            node_id: "file:src/main.ts".into(),
        })
        .map_err(|error| error.message)?;
    assert_eq!(
        source
            .and_then(|node| node.source)
            .map(|source| source.path),
        Some("src/main.ts".into())
    );
    let impact = service
        .impact(&ArchitectureImpactInput {
            project_id: project_id.clone(),
            card_id: None,
            changed_paths: vec!["src/value.ts".into()],
            baseline_revision: None,
        })
        .map_err(|error| error.message)?;
    assert!(
        impact
            .changed_node_ids
            .iter()
            .any(|id| id == "file:src/value.ts")
    );
    fs::write(workspace.join("src/value.ts"), "export const value = 43;\n")?;
    let updated = service.refresh(&request).map_err(|error| error.message)?;
    assert_ne!(updated.source_revision, first.source_revision);
    let compared = service
        .impact(&ArchitectureImpactInput {
            project_id: project_id.clone(),
            card_id: None,
            changed_paths: vec!["src/value.ts".into()],
            baseline_revision: Some("HEAD".into()),
        })
        .map_err(|error| error.message)?;
    let comparison = compared.comparison.expect("baseline comparison");
    assert!(
        comparison
            .comparison
            .modified_nodes
            .iter()
            .any(|node| node.id == "file:src/value.ts")
    );
    for scope in ["../outside", "/etc", "C:/private", "src\\secret"] {
        let error = service
            .snapshot(&ArchitectureSnapshotInput {
                project_id: project_id.clone(),
                card_id: None,
                thread_id: None,
                scope: Some(scope.into()),
                nodes_only: false,
            })
            .expect_err("out-of-scope architecture request must fail");
        assert_eq!(error.code, "invalid_input");
    }
    let error = service
        .snapshot(&ArchitectureSnapshotInput {
            project_id: ProjectId::new("missing")?,
            card_id: None,
            thread_id: None,
            scope: None,
            nodes_only: false,
        })
        .expect_err("out-of-scope architecture request must fail");
    assert_eq!(error.code, "project_not_found");
    assert!(!workspace.join(".legion").exists());
    Ok(())
}

/// Two projects, one of them with a thread in its own worktree.
fn thread_folders(root: &Path) -> Result<(Connection, ProjectId), Box<dyn std::error::Error>> {
    let (workspace, other, worktree) = (
        root.join("workspace"),
        root.join("other"),
        root.join("worktree"),
    );
    for (root, file) in [
        (&workspace, "main.ts"),
        (&other, "other.ts"),
        (&worktree, "worktree.ts"),
    ] {
        fs::create_dir_all(root.join("src"))?;
        fs::write(root.join("src").join(file), "export const value = 1;\n")?;
    }
    fs::create_dir_all(worktree.join("api"))?;
    fs::write(
        worktree.join("api/index.ts"),
        "import { value } from '../src/worktree';\nimport 'react';\nexport const response = value;\n",
    )?;
    fs::write(
        worktree.join("src/local.ts"),
        "import { value } from './worktree';\nexport const local = value;\n",
    )?;
    let db = Connection::open_in_memory()?;
    let project = create_project(&db, &CreateProjectInput::new(workspace.to_string_lossy()))?;
    let foreign = create_project(&db, &CreateProjectInput::new(other.to_string_lossy()))?;
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS orchestration_v2_projection_threads (
           thread_id TEXT PRIMARY KEY, project_id TEXT NOT NULL, deleted_at TEXT, payload_json TEXT NOT NULL
         );",
    )?;
    for (thread, owner, path, deleted) in [
        ("local", &project.id, None, None),
        ("worktree", &project.id, Some(&worktree), None),
        ("foreign", &foreign.id, Some(&worktree), None),
        ("deleted", &project.id, Some(&worktree), Some("2026-12-22")),
    ] {
        db.execute(
            "INSERT INTO orchestration_v2_projection_threads (thread_id, project_id, deleted_at, payload_json)
             VALUES (?1, ?2, ?3, ?4)",
            rusqlite::params![
                thread,
                owner,
                deleted,
                serde_json::json!({ "worktreePath": path }).to_string()
            ],
        )?;
    }
    Ok((db, ProjectId::new(project.id)?))
}

#[test]
fn project_folder_map_keeps_the_last_scan_until_refreshed() -> Result<(), Box<dyn std::error::Error>>
{
    let directory = tempfile::tempdir()?;
    let (db, project_id) = thread_folders(directory.path())?;
    let service =
        ArchitectureService::new(Arc::new(Mutex::new(db)), directory.path().join("cache"));
    let input = ArchitectureSnapshotInput {
        project_id,
        card_id: None,
        thread_id: None,
        scope: Some("src".into()),
        nodes_only: true,
    };
    let has_added = |refresh: bool| {
        let snapshot = if refresh {
            service.refresh(&input)
        } else {
            service.snapshot(&input)
        };
        snapshot
            .map(|snapshot| {
                snapshot
                    .nodes
                    .iter()
                    .any(|node| node.id == "file:src/added.ts")
            })
            .map_err(|error| error.message)
    };
    assert!(!has_added(false)?);
    fs::write(
        directory.path().join("workspace/src/added.ts"),
        "export const added = 1;\n",
    )?;
    assert!(!has_added(false)?);
    assert!(has_added(true)?);
    assert!(has_added(false)?);
    Ok(())
}

#[test]
fn thread_architecture_reads_only_that_threads_folder() -> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let (db, project_id) = thread_folders(directory.path())?;
    let worktree = directory.path().join("worktree");
    let service =
        ArchitectureService::new(Arc::new(Mutex::new(db)), directory.path().join("cache"));
    let read = |thread: &str| {
        service.snapshot(&ArchitectureSnapshotInput {
            project_id: project_id.clone(),
            card_id: None,
            thread_id: Some(ThreadId::new(thread).expect("thread id")),
            scope: Some("src".into()),
            nodes_only: true,
        })
    };
    for (thread, file) in [("local", "main.ts"), ("worktree", "worktree.ts")] {
        let snapshot = read(thread).map_err(|error| error.message)?;
        assert!(
            snapshot
                .nodes
                .iter()
                .any(|node| node.id == format!("file:src/{file}"))
        );
        assert_eq!(snapshot.edges, []);
    }
    for thread in ["foreign", "deleted", "missing"] {
        let error = read(thread).expect_err("another project's thread must not be readable");
        assert_eq!(error.code, "invalid_input");
    }
    fs::write(worktree.join("src/added.ts"), "export const added = 1;\n")?;
    service
        .refresh(&ArchitectureSnapshotInput {
            project_id: project_id.clone(),
            card_id: None,
            thread_id: Some(ThreadId::new("worktree")?),
            scope: None,
            nodes_only: true,
        })
        .map_err(|error| error.message)?;
    assert!(
        read("worktree")
            .map_err(|error| error.message)?
            .nodes
            .iter()
            .any(|node| node.id == "file:src/added.ts")
    );
    // Endpoints stay exact, and a folder leaves out imports between its own files.
    let api_to_src = (
        "file:api/index.ts".to_owned(),
        "file:src/worktree.ts".to_owned(),
    );
    let local_to_src = (
        "file:src/local.ts".to_owned(),
        "file:src/worktree.ts".to_owned(),
    );
    for (node, expected) in [
        ("file:api/index.ts", vec![api_to_src.clone()]),
        ("component:src", vec![api_to_src.clone()]),
        ("file:src/worktree.ts", vec![api_to_src, local_to_src]),
    ] {
        let imports = service
            .imports(&ArchitectureImportsInput {
                project_id: project_id.clone(),
                thread_id: Some(ThreadId::new("worktree")?),
                node_id: node.into(),
            })
            .map_err(|error| error.message)?;
        let ends: Vec<_> = imports
            .edges
            .into_iter()
            .map(|edge| (edge.source, edge.target))
            .collect();
        assert_eq!(ends, expected, "{node}");
        assert!(!imports.limited);
    }
    Ok(())
}
