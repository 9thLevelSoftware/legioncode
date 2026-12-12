use std::fs;
use std::sync::{Arc, Mutex};

use legion_contracts::ids::{ProjectId, WorkflowCardId};
use legion_persistence::project_store::{CreateProjectInput, create_project};
use legion_persistence::workflow_board_repo::types::CreateCardInput;
use legion_persistence::workflow_board_repo::{create_card, ensure_workflow_board_schema};
use legion_server_runtime::architecture_service::{
    ArchitectureImpactInput, ArchitectureService, ArchitectureSnapshotInput,
    ArchitectureSourceInput,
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
        scope: Some("src".into()),
    };
    let feature = service
        .snapshot(&ArchitectureSnapshotInput {
            project_id: project_id.clone(),
            card_id: Some(WorkflowCardId::new("feature")?),
            scope: Some("src".into()),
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
            scope: None,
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
                scope: Some(scope.into()),
            })
            .expect_err("out-of-scope architecture request must fail");
        assert_eq!(error.code, "invalid_input");
    }
    let error = service
        .snapshot(&ArchitectureSnapshotInput {
            project_id: ProjectId::new("missing")?,
            card_id: None,
            scope: None,
        })
        .expect_err("out-of-scope architecture request must fail");
    assert_eq!(error.code, "project_not_found");
    assert!(!workspace.join(".legion").exists());
    Ok(())
}
