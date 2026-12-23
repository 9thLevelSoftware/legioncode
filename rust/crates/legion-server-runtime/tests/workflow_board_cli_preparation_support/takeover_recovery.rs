use super::{TestResult, plan_mapping, preview_input, setup_m2_board, support};
use legion_contracts::{
    ids::EnvironmentId,
    workflow_board::{
        WorkflowBoardAdoptAssessedCliDraftInput as Input,
        WorkflowBoardApplyCliImportResult as Adopted,
    },
};
use legion_orchestrator::Orchestrator;
use legion_persistence::{
    sqlite::SqliteStore,
    workflow_board_repo::{self as repo, CliImportRow},
};
use legion_server_runtime::ProjectWorkflowBoardService;
#[cfg(windows)]
use legion_server_runtime::reconcile_incomplete_write_journal;
use serde_json::json;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};
const CARD: &str = "cli-spec-integrity";
type SourceFiles = BTreeMap<PathBuf, Vec<u8>>;
fn request(board: &ProjectWorkflowBoardService) -> Result<Input, Box<dyn std::error::Error>> {
    let preview = board.preview_cli_import(&preview_input()?)?;
    Ok(Input {
        expected_compatibility_digest: preview
            .adoption_compatibility
            .as_ref()
            .ok_or("assessment")?
            .compatibility_digest
            .clone(),
        draft: serde_json::from_value(
            json!({"source":{"projectId":"proj-board-1","specId":"spec-integrity","expectedSourceDigest":preview.source_digest,"modelSelection":support::replay_model()},"preparationProposal":preview.spec_manifest[0].preparation_review.as_ref().and_then(|value|value.native_preparation_proposal.clone()).ok_or("proposal")?}),
        )?,
    })
}
fn human(
    orch: &Orchestrator,
) -> Result<legion_persistence::auth_mutations::IssuedSession, Box<dyn std::error::Error>> {
    let conn = orch.sink().db().lock().map_err(|_| "db")?;
    Ok(legion_persistence::auth_mutations::issue_scoped_session(
        &conn,
        legion_persistence::auth_mutations::IssueSessionInput::default()
            .with_subject("takeover-fault-operator"),
    )?)
}
fn adopt(
    board: &ProjectWorkflowBoardService,
    input: &Input,
    human: &legion_persistence::auth_mutations::IssuedSession,
) -> Result<Adopted, legion_contracts::workflow_board::WorkflowBoardRequestError> {
    board.adopt_assessed_cli_draft_authenticated(input, &human.subject, &human.session_id)
}
pub(super) fn before_commit() -> TestResult {
    let (temp, orch, board, root) = setup_m2_board()?;
    let root = Path::new(&root);
    plan_mapping::source(root)?;
    let source = source_files(root)?;
    let input = request(&board)?;
    let operator = human(&orch)?;
    {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        conn.execute_batch("CREATE TRIGGER takeover_before_commit BEFORE INSERT ON workflow_board_write_journal WHEN NEW.target_path LIKE '%import-provenance.json' BEGIN SELECT RAISE(ABORT,'takeover-before-commit'); END;")?;
    }
    let error = adopt(&board, &input, &operator)
        .expect_err("second journal insert must abort before takeover commit");
    assert!(
        error.message.contains("takeover-before-commit"),
        "{error:?}"
    );
    {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        for table in [
            "workflow_board_cards",
            "workflow_board_cli_imports",
            "workflow_board_tasks",
            "workflow_board_revisions",
            "workflow_board_write_journal",
        ] {
            let count: i64 =
                conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                    row.get(0)
                })?;
            assert_eq!(count, 0, "partial takeover left {table}");
        }
        conn.execute_batch("DROP TRIGGER takeover_before_commit")?;
    }
    assert_eq!(source_files(root)?, source);
    assert!(!root.join(".legion-cli/index/engine.lock").exists());
    assert_eq!(
        fs::read_dir(root.join(".legion/workflows").join(CARD))?.count(),
        0
    );
    drop(board);
    drop(orch);
    let (cold, board) = reopen(temp.path())?;
    assert_eq!(
        board
            .preview_cli_import(&preview_input()?)?
            .existing_card_id,
        None
    );
    let adopted = adopt(&board, &input, &operator)?;
    assert!(adopted.created);
    let owner = one_owner(&cold, &input)?;
    assert_stable_replay(&board, &cold, &input, &operator, &owner)?;
    assert_eq!(source_files(root)?, source);
    eprintln!(
        "TAKEOVER_FAULT_PROOF before-commit abort left no card/mapping/owner/journal; cold retry created one stable native owner; source files unchanged"
    );
    Ok(())
}
#[cfg(windows)]
pub(super) fn partial_projection() -> TestResult {
    use std::os::windows::fs::OpenOptionsExt as _;
    let (temp, orch, board, root) = setup_m2_board()?;
    let root = Path::new(&root);
    plan_mapping::source(root)?;
    let source = source_files(root)?;
    let input = request(&board)?;
    let operator = human(&orch)?;
    let card_dir = root.join(".legion/workflows").join(CARD);
    fs::create_dir_all(&card_dir)?;
    let provenance = card_dir.join("import-provenance.json");
    fs::write(&provenance, b"Previous projection bytes")?;
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(0x3)
        .open(&provenance)?;
    let error = adopt(&board, &input, &operator)
        .expect_err("provenance rename must fail after native ownership commit");
    assert!(
        error
            .message
            .contains("Could not publish staged workflow artifact"),
        "{error:?}"
    );
    let owner = one_owner(&orch, &input)?;
    let rows = {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        let rows = repo::list_incomplete_journal_entries(&conn, Some(CARD))?;
        let published:i64=conn.query_row("SELECT COUNT(*) FROM workflow_board_write_journal WHERE card_id=?1 AND status='committed'",[CARD],|row|row.get(0))?;
        assert_eq!(published, 1);
        assert!(rows.len() >= 4);
        for row in &rows {
            let path = row.staging_path.as_ref().ok_or("stage")?;
            assert_eq!(
                legion_workflows::sha256_prefixed(&fs::read(path)?),
                row.expected_digest.as_ref().ok_or("digest")?.as_str()
            );
        }
        rows
    };
    assert!(card_dir.join("card.json").is_file());
    assert_eq!(fs::read(&provenance)?, b"Previous projection bytes");
    assert_eq!(source_files(root)?, source);
    assert!(!root.join(".legion-cli/index/engine.lock").exists());
    drop(held);
    drop(board);
    drop(orch);
    let (cold, board) = reopen(temp.path())?;
    assert_eq!(one_owner(&cold, &input)?, owner);
    {
        let conn = cold.sink().db().lock().map_err(|_| "db")?;
        let report = reconcile_incomplete_write_journal(&conn, "2026-11-29T12:00:00Z")?;
        assert_eq!(report.committed, rows.len());
        assert_eq!(report.rolled_back, 0);
        assert_eq!(report.conflicts, 0);
        for row in &rows {
            assert_eq!(
                legion_workflows::sha256_prefixed(&fs::read(&row.target_path)?),
                row.expected_digest.as_ref().ok_or("digest")?.as_str()
            );
            assert!(!Path::new(row.staging_path.as_ref().ok_or("stage")?).exists());
        }
    }
    assert_stable_replay(&board, &cold, &input, &operator, &owner)?;
    assert_eq!(source_files(root)?, source);
    eprintln!(
        "TAKEOVER_FAULT_PROOF metadata+owner committed before partial projection rename failure; cold native recovery and exact reimport kept one source/card/task identity; source unchanged"
    );
    Ok(())
}
fn one_owner(
    orch: &Orchestrator,
    input: &Input,
) -> Result<CliImportRow, Box<dyn std::error::Error>> {
    let conn = orch.sink().db().lock().map_err(|_| "db")?;
    let owner =
        repo::find_cli_import_by_spec(&conn, "proj-board-1", "spec-integrity")?.ok_or("owner")?;
    assert_eq!(owner.card_id, CARD);
    assert_eq!(owner.ownership_owner, "legioncode");
    assert_eq!(
        Some(&owner.source_digest),
        input.draft.source.expected_source_digest.as_ref()
    );
    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM workflow_board_cli_imports",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(count, 1);
    let planning = repo::get_card_planning_detail(&conn, CARD)?;
    assert_eq!(planning.card_detail.card.status, "blocked");
    assert_eq!(planning.card_detail.card.stage, "spec");
    assert_eq!(
        planning
            .tasks
            .iter()
            .map(|task| task.task_id.as_str())
            .collect::<Vec<_>>(),
        vec!["task"]
    );
    assert_eq!(planning.card_detail.approvals.len(), 0);
    Ok(owner)
}
fn assert_stable_replay(
    board: &ProjectWorkflowBoardService,
    orch: &Orchestrator,
    input: &Input,
    human: &legion_persistence::auth_mutations::IssuedSession,
    owner: &CliImportRow,
) -> TestResult {
    let before = {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        conn.query_row(
            "SELECT COUNT(*) FROM workflow_board_write_journal",
            [],
            |row| row.get::<_, i64>(0),
        )?
    };
    let reused = adopt(board, input, human)?;
    assert!(!reused.created);
    assert_eq!(reused.card_id.as_str(), CARD);
    assert_eq!(&one_owner(orch, input)?, owner);
    let conn = orch.sink().db().lock().map_err(|_| "db")?;
    assert_eq!(
        conn.query_row(
            "SELECT COUNT(*) FROM workflow_board_write_journal",
            [],
            |row| row.get::<_, i64>(0)
        )?,
        before
    );
    assert_eq!(
        repo::list_incomplete_journal_entries(&conn, Some(CARD))?.len(),
        0
    );
    Ok(())
}
fn reopen(
    home: &Path,
) -> Result<(Arc<Orchestrator>, ProjectWorkflowBoardService), Box<dyn std::error::Error>> {
    let paths = legion_persistence::paths::ServerDerivedPaths::derive(home, false, true);
    let orch = Arc::new(Orchestrator::from_sqlite_store(SqliteStore::open(
        paths.db_path,
    )?));
    let board = ProjectWorkflowBoardService::new(
        Arc::clone(&orch),
        paths.worktrees_dir,
        Some(paths.settings_path),
        EnvironmentId::new("env-board-test")?,
        None,
    );
    Ok((orch, board))
}
fn source_files(root: &Path) -> Result<SourceFiles, Box<dyn std::error::Error>> {
    let mut files = BTreeMap::new();
    collect(root, &root.join(".legion-cli"), &mut files)?;
    files.insert(
        PathBuf::from("intent.md"),
        fs::read(root.join("intent.md"))?,
    );
    Ok(files)
}
fn collect(root: &Path, path: &Path, files: &mut SourceFiles) -> TestResult {
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_dir() {
            collect(root, &entry.path(), files)?;
        } else if kind.is_file() {
            files.insert(
                entry.path().strip_prefix(root)?.to_path_buf(),
                fs::read(entry.path())?,
            );
        } else {
            return Err("unsupported fixture source entry".into());
        }
    }
    Ok(())
}
