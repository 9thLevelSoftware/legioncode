use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};

use legion_contracts::ids::{ProjectId, WorkflowCardId};
use legion_persistence::project_store::{CreateProjectInput, create_project};
use legion_persistence::workflow_board_repo::types::CreateCardInput;
use legion_persistence::workflow_board_repo::{create_card, ensure_workflow_board_schema};
use legion_server_runtime::architecture_service::{
    ArchitectureImpactInput, ArchitectureImportsInput, ArchitectureService,
    ArchitectureSnapshotInput, ArchitectureSnapshotResult, ArchitectureSourceInput,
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
        worktree_path: None,
        scope: Some("src".into()),
        nodes_only: false,
        offset: 0,
        only_if_changed: false,
    };
    let feature = service
        .snapshot(&ArchitectureSnapshotInput {
            project_id: project_id.clone(),
            card_id: Some(WorkflowCardId::new("feature")?),
            worktree_path: None,
            scope: Some("src".into()),
            nodes_only: false,
            offset: 0,
            only_if_changed: false,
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
            worktree_path: None,
            scope: None,
            nodes_only: false,
            offset: 0,
            only_if_changed: false,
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
                worktree_path: None,
                scope: Some(scope.into()),
                nodes_only: false,
                offset: 0,
                only_if_changed: false,
            })
            .expect_err("out-of-scope architecture request must fail");
        assert_eq!(error.code, "invalid_input");
    }
    let error = service
        .snapshot(&ArchitectureSnapshotInput {
            project_id: ProjectId::new("missing")?,
            card_id: None,
            worktree_path: None,
            scope: None,
            nodes_only: false,
            offset: 0,
            only_if_changed: false,
        })
        .expect_err("out-of-scope architecture request must fail");
    assert_eq!(error.code, "project_not_found");
    assert!(!workspace.join(".legion").exists());
    Ok(())
}

fn git(directory: &Path, args: &[&str]) -> Result<(), Box<dyn std::error::Error>> {
    let output = std::process::Command::new("git")
        .current_dir(directory)
        .args(["-c", "user.name=Architecture Test"])
        .args(["-c", "user.email=architecture@example.invalid"])
        .args(args)
        .output()?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}

/// A project in a git repository, and another project whose thread works in `foreign`.
fn project_folders(root: &Path) -> Result<(Connection, ProjectId), Box<dyn std::error::Error>> {
    let workspace = root.join("workspace");
    let other = root.join("other");
    let folders = [
        (workspace.clone(), "main.ts"),
        (other.clone(), "other.ts"),
        (root.join("thread"), "thread.ts"),
        (root.join("foreign"), "foreign.ts"),
        (root.join("deleted"), "deleted.ts"),
    ];
    for (folder, file) in &folders {
        fs::create_dir_all(folder.join("src"))?;
        fs::write(folder.join("src").join(file), "export const value = 1;\n")?;
    }
    for repository in [&workspace, &other] {
        git(repository, &["init"])?;
        git(repository, &["add", "."])?;
        git(repository, &["commit", "-m", "baseline"])?;
    }
    let db = Connection::open_in_memory()?;
    let project = create_project(&db, &CreateProjectInput::new(workspace.to_string_lossy()))?;
    let foreign = create_project(&db, &CreateProjectInput::new(other.to_string_lossy()))?;
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS orchestration_v2_projection_threads (
           thread_id TEXT PRIMARY KEY, project_id TEXT NOT NULL, deleted_at TEXT, payload_json TEXT NOT NULL
         );",
    )?;
    for (folder, owner, deleted) in [
        ("thread", &project.id, None),
        ("foreign", &foreign.id, None),
        ("deleted", &project.id, Some("2026-12-22")),
    ] {
        db.execute(
            "INSERT INTO orchestration_v2_projection_threads (thread_id, project_id, deleted_at, payload_json)
             VALUES (?1, ?2, ?3, ?4)",
            rusqlite::params![
                folder,
                owner,
                deleted,
                serde_json::json!({ "worktreePath": root.join(folder) }).to_string()
            ],
        )?;
    }
    Ok((db, ProjectId::new(project.id)?))
}

fn map_input(project_id: &ProjectId, scope: Option<&str>) -> ArchitectureSnapshotInput {
    ArchitectureSnapshotInput {
        project_id: project_id.clone(),
        card_id: None,
        worktree_path: None,
        scope: scope.map(str::to_owned),
        nodes_only: true,
        offset: 0,
        only_if_changed: false,
    }
}

#[test]
fn code_map_rescans_only_when_a_file_changed() -> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let (db, project_id) = project_folders(directory.path())?;
    let service =
        ArchitectureService::new(Arc::new(Mutex::new(db)), directory.path().join("cache"));
    let input = ArchitectureSnapshotInput {
        only_if_changed: true,
        ..map_input(&project_id, Some("src"))
    };
    let source = directory.path().join("workspace/src");
    let has_added = || -> Result<bool, String> {
        let snapshot = service.snapshot(&input).map_err(|error| error.message)?;
        Ok(snapshot
            .nodes
            .iter()
            .any(|node| node.id == "file:src/added.ts"))
    };
    // A second scan reuses parsed files, so a count of zero means the first one still stands.
    let check = || {
        service
            .refresh(&input)
            .map(|snapshot| {
                (
                    snapshot.coverage.reused_files,
                    snapshot.source_revision.clone(),
                )
            })
            .map_err(|error| error.message)
    };

    assert!(!has_added()?);
    let first = check()?;
    assert_eq!(first.0, 0);
    fs::write(source.join("added.ts"), "export const added = 1;\n")?;
    assert!(!has_added()?);
    let added = check()?;
    assert_eq!(added.0, 1);
    assert!(has_added()?);
    fs::write(source.join("added.ts"), "export const added = 1234;\n")?;
    let edited = check()?;
    assert_ne!(edited.1, added.1);
    fs::remove_file(source.join("added.ts"))?;
    assert_eq!(check()?.1, first.1);
    assert!(!has_added()?);
    Ok(())
}

#[test]
fn code_map_reads_only_worktrees_of_its_project() -> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let root = directory.path();
    let (db, project_id) = project_folders(root)?;
    let workspace = root.join("workspace");
    git(
        &workspace,
        &["worktree", "add", "-b", "unused", "../unused"],
    )?;
    git(&workspace, &["worktree", "add", "--detach", "../detached"])?;
    git(&root.join("other"), &["worktree", "add", "../stranger"])?;
    fs::create_dir_all(root.join("unused/api"))?;
    fs::write(
        root.join("unused/api/index.ts"),
        "import { value } from '../src/main';\nimport 'react';\nexport const response = value;\n",
    )?;
    fs::write(
        root.join("unused/src/local.ts"),
        "import { value } from './main';\nexport const local = value;\n",
    )?;
    let service = ArchitectureService::new(Arc::new(Mutex::new(db)), root.join("cache"));
    let read = |path: String| {
        service.snapshot(&ArchitectureSnapshotInput {
            worktree_path: Some(path),
            ..map_input(&project_id, Some("src"))
        })
    };
    let path = |folder: &str| root.join(folder).to_string_lossy().into_owned();
    for (folder, file) in [
        ("thread", "thread.ts"),
        ("unused", "local.ts"),
        ("detached", "main.ts"),
        ("workspace", "main.ts"),
    ] {
        let snapshot = read(path(folder)).map_err(|error| error.message)?;
        let id = format!("file:src/{file}");
        assert!(snapshot.nodes.iter().any(|node| node.id == id), "{folder}");
        assert_eq!(snapshot.edges, []);
    }
    for refused in [
        path("foreign"),
        path("deleted"),
        path("other"),
        path("stranger"),
        path("missing"),
        path("unused/src"),
        path("unused/../other"),
        root.to_string_lossy().into_owned(),
        "../unused".to_owned(),
        String::new(),
    ] {
        let error = read(refused.clone()).expect_err("only the project's worktrees are readable");
        assert_eq!(error.code, "invalid_input", "{refused}");
        let error = service
            .imports(&ArchitectureImportsInput {
                project_id: project_id.clone(),
                worktree_path: Some(refused.clone()),
                node_id: "file:src/main.ts".into(),
            })
            .expect_err("only the project's worktrees are readable");
        assert_eq!(error.code, "invalid_input", "{refused}");
    }
    // Endpoints stay exact, and a folder leaves out imports between its own files.
    let edge = |from: &str| (format!("file:{from}"), "file:src/main.ts".to_owned());
    for (node, expected) in [
        ("file:api/index.ts", vec![edge("api/index.ts")]),
        ("component:src", vec![edge("api/index.ts")]),
        (
            "file:src/main.ts",
            vec![edge("api/index.ts"), edge("src/local.ts")],
        ),
    ] {
        let imports = service
            .imports(&ArchitectureImportsInput {
                project_id: project_id.clone(),
                worktree_path: Some(path("unused")),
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

#[test]
fn code_map_pages_large_folders_and_counts_files() -> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let (db, project_id) = project_folders(directory.path())?;
    let source = directory.path().join("workspace/src");
    for index in 0..501 {
        fs::write(source.join(format!("asset-{index}.txt")), "")?;
    }
    fs::create_dir_all(source.join("lib/deep"))?;
    fs::create_dir_all(source.join("lib-extra"))?;
    for file in ["lib/a.txt", "lib/deep/b.txt", "lib-extra/c.txt"] {
        fs::write(source.join(file), "")?;
    }
    let service =
        ArchitectureService::new(Arc::new(Mutex::new(db)), directory.path().join("cache"));
    let page = |scope, offset| {
        service
            .snapshot(&ArchitectureSnapshotInput {
                offset,
                ..map_input(&project_id, scope)
            })
            .map_err(|error| error.message)
    };
    let children = |parent: &str, page: &ArchitectureSnapshotResult| -> Vec<String> {
        page.nodes
            .iter()
            .filter(|node| node.parent_id.as_deref() == Some(parent))
            .map(|node| node.id.clone())
            .collect()
    };

    let root = page(None, 0)?;
    assert_eq!(root.remaining, Some(0));
    let counts = root.file_counts.expect("file counts");
    assert_eq!((counts["project"], counts["component:src"]), (505, 505));

    let first = page(Some("src"), 0)?;
    let counts = first.file_counts.as_ref().expect("file counts");
    assert_eq!(counts["component:src/lib"], 2);
    assert_eq!(counts["component:src/lib-extra"], 1);
    assert_eq!(first.remaining, Some(4));
    let mut seen = children("component:src", &first);
    assert_eq!(seen.len(), 500);
    assert_eq!(
        seen[..2],
        ["component:src/lib", "component:src/lib-extra"].map(String::from)
    );
    let second = page(Some("src"), 500)?;
    assert_eq!(second.remaining, Some(0));
    let last = children("component:src", &second);
    assert_eq!(
        last,
        ["asset-498.txt", "asset-499.txt", "asset-500.txt", "main.ts"]
            .map(|name| format!("file:src/{name}"))
    );
    seen.extend(last);
    assert_eq!(seen.len(), 504);
    seen.sort();
    seen.dedup();
    assert_eq!(seen.len(), 504);
    assert_eq!(
        children("component:src", &page(Some("src"), 9_000)?).len(),
        0
    );
    Ok(())
}
