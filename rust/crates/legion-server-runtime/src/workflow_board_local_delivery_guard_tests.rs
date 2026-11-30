use super::*;
#[test]
fn ordinary_release_action_honors_its_transaction_guard()
-> std::result::Result<(), Box<dyn std::error::Error>> {
    let tmp = tempfile::TempDir::new()?;
    let store = legion_persistence::sqlite::SqliteStore::open_in_memory()?;
    legion_persistence::project_store::ensure_project_store_schema(store.connection())?;
    legion_persistence::project_store::create_project(
        store.connection(),
        &legion_persistence::project_store::CreateProjectInput::new(
            tmp.path().to_str().ok_or("path")?,
        )
        .with_project_id("guard-project"),
    )?;
    let service = ProjectWorkflowBoardService::new(
        std::sync::Arc::new(legion_orchestrator::Orchestrator::from_sqlite_store(store)),
        tmp.path().join("worktrees"),
        None,
        legion_contracts::ids::EnvironmentId::new("guard-env")?,
        None,
    );
    let input = Command {
        project_id: ProjectId::new("guard-project")?,
        command_id: "guard-revoke".into(),
        expected_revision: 0,
        expected_baseline_id: None,
        action: Action::RevokeDelivery {
            operation_id: "missing".into(),
            operation_digest: "missing".into(),
        },
    };
    let error = service
        .apply_release_command_guarded("local", "local", &input, &|_| {
            Err(
                legion_persistence::product_target_repo::ProductTargetError::InvalidInput(
                    "exact guard refusal".into(),
                ),
            )
        })
        .expect_err("ordinary action must call guard before baseline or mutation");
    assert!(error.message.contains("exact guard refusal"));
    assert_eq!(service.get_release(&input.project_id)?.revision, 0);
    Ok(())
}
