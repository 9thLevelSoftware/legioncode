use super::{JournaledWriteSpec, execute_journaled_writes};
use crate::workflow_board_recovery::reconcile_incomplete_write_journal;
use crate::workflow_board_types::{internal, map_repo_err};
use legion_persistence::{
    sqlite::SqliteStore,
    workflow_board_repo::{self as repo, CreateCardInput, UpdateSpecInput},
};
use legion_workflows::sha256_prefixed;
use std::{
    fs,
    os::windows::fs::OpenOptionsExt as _,
    path::{Path, PathBuf},
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const CARD: &str = "journal-boundary";
const OLD: &[u8] = b"# Spec\n\nOriginal authored bytes\n";
const NEW: &[u8] = b"# Spec\n\nDurably accepted revised bytes\n";
const NOW: &str = "2026-11-29T10:00:00Z";
#[test]
fn committed_artifact_rename_failure_recovers_or_preserves_external_conflict_after_cold_reopen()
-> Result<()> {
    for external_edit in [false, true] {
        prove_case(external_edit)?;
    }
    Ok(())
}
fn prove_case(external_edit: bool) -> Result<()> {
    let temp = tempfile::TempDir::new()?;
    let path = temp.path().join("journal.sqlite");
    let workspace = temp.path().join("workspace");
    let card_dir = workspace.join(".legion/workflows").join(CARD);
    fs::create_dir_all(&card_dir)?;
    // The server journals canonical paths; a short Windows TEMP (`RUNNER~1`) is not one.
    let card_dir = card_dir.canonicalize()?;
    let target = card_dir.join("spec.md");
    fs::write(&target, OLD)?;
    let store = SqliteStore::open(&path)?;
    seed(store.connection(), &workspace)?;
    let staged = force_rename_failure(store.connection(), &card_dir, &target)?;
    assert_metadata(store.connection())?;
    assert_eq!(fs::read(&target)?, OLD);
    assert_eq!(fs::read(&staged)?, NEW);
    store.close()?;
    if external_edit {
        fs::write(&target, b"Unmanaged external edit")?;
    }
    let reopened = SqliteStore::open(&path)?;
    assert_metadata(reopened.connection())?;
    let recovered =
        reconcile_incomplete_write_journal(reopened.connection(), "2026-11-29T10:01:00Z")?;
    if external_edit {
        assert_eq!(recovered.conflicts, 1);
        assert_eq!(recovered.committed, 0);
        assert_eq!(recovered.rolled_back, 0);
        assert_eq!(fs::read(&target)?, b"Unmanaged external edit");
        assert_eq!(fs::read(&staged)?, NEW);
        let pending = repo::list_incomplete_journal_entries(reopened.connection(), Some(CARD))?;
        assert_eq!(pending.len(), 1);
        assert!(
            pending[0]
                .last_error
                .as_deref()
                .is_some_and(|error| error.contains("changed since staging"))
        );
        fs::write(&target, OLD)?;
        let restored =
            reconcile_incomplete_write_journal(reopened.connection(), "2026-11-29T10:02:00Z")?;
        assert_eq!(restored.committed, 1);
        assert_eq!(restored.conflicts, 0);
    } else {
        assert_eq!(recovered.committed, 1);
        assert_eq!(recovered.conflicts, 0);
    }
    assert_eq!(fs::read(&target)?, NEW);
    assert!(!staged.exists());
    assert_metadata(reopened.connection())?;
    let second = reconcile_incomplete_write_journal(reopened.connection(), "2026-11-29T10:03:00Z")?;
    assert_eq!(
        second,
        crate::workflow_board_recovery::WriteJournalRecoveryReport::default()
    );
    let (status, count): (String, i64) = reopened.connection().query_row(
        "SELECT status,COUNT(*) FROM workflow_board_write_journal WHERE card_id=?1",
        [CARD],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    assert_eq!(status, "committed");
    assert_eq!(count, 1);
    eprintln!(
        "ARTIFACT_JOURNAL_FAULT_PROOF actual Windows rename failure after committed revision; cold reopen exact recovery; externalConflict={external_edit}; no rollback of accepted bytes"
    );
    Ok(())
}
fn force_rename_failure(
    conn: &rusqlite::Connection,
    card_dir: &Path,
    target: &Path,
) -> Result<PathBuf> {
    let writes = [JournaledWriteSpec {
        key: "spec.md".into(),
        bytes: NEW.to_vec(),
        expected_digest: sha256_prefixed(NEW),
        revision: Some(2),
    }];
    let mut deny_delete = None;
    let result = execute_journaled_writes(conn, CARD, card_dir, &writes, NOW, |conn| {
        repo::update_spec(conn,&UpdateSpecInput {card_id:CARD,revision_id:"journal-rev-2",expected_revision:1,title:None,brief:Some("Durably accepted revised bytes"),intake_goal:None,input_paths_json:None,spec_json:Some(r#"{"constraints":["Preserve accepted bytes"],"acceptanceCriteria":[{"id":"AC-1","text":"Cold recovery preserves authored bytes"}]}"#),spec_digest:Some(&sha256_prefixed(NEW)),wireframes_digest:None,clear_wireframes_digest:false},NOW).map_err(map_repo_err)?;
        // Windows reads remain shareable, but replacement must fail while DELETE sharing is denied.
        deny_delete = Some(
            fs::OpenOptions::new()
                .read(true)
                .share_mode(0x3)
                .open(target)
                .map_err(|error| internal(error.to_string()))?,
        );
        Ok(())
    });
    let error = result.expect_err("the real target rename must fail after metadata commits");
    assert!(
        error
            .message
            .contains("Could not publish staged workflow artifact"),
        "{error:?}"
    );
    let rows = repo::list_incomplete_journal_entries(conn, Some(CARD))?;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].status, "staged");
    assert_eq!(
        rows[0].expected_digest.as_deref(),
        Some(sha256_prefixed(NEW).as_str())
    );
    assert_eq!(
        rows[0].previous_digest.as_deref(),
        Some(sha256_prefixed(OLD).as_str())
    );
    assert!(
        rows[0]
            .last_error
            .as_deref()
            .is_some_and(|value| value.contains("Could not publish"))
    );
    let staged = PathBuf::from(rows[0].staging_path.as_ref().ok_or("staging path")?);
    drop(deny_delete);
    Ok(staged)
}
fn assert_metadata(conn: &rusqlite::Connection) -> Result<()> {
    let detail = repo::get_card_detail(conn, CARD)?;
    assert_eq!(detail.card.revision, 2);
    assert_eq!(
        detail.card.spec_digest.as_deref(),
        Some(sha256_prefixed(NEW).as_str())
    );
    assert_eq!(detail.card.brief, "Durably accepted revised bytes");
    Ok(())
}
fn seed(conn: &rusqlite::Connection, workspace: &Path) -> Result<()> {
    legion_persistence::project_store::ensure_project_store_schema(conn)?;
    legion_persistence::project_store::create_project(
        conn,
        &legion_persistence::project_store::CreateProjectInput::new(
            workspace.to_str().ok_or("workspace path")?,
        )
        .with_project_id("journal-project"),
    )?;
    repo::create_card(
        conn,
        &CreateCardInput {
            card_id: CARD,
            revision_id: "journal-rev-1",
            project_id: "journal-project",
            title: "Journal boundary",
            brief: "Original authored bytes",
            intake_goal: None,
            brief_path: None,
            brief_digest: None,
            input_paths_json: None,
            source_type: "idea",
            assistance_mode: "balanced",
            workspace_strategy_json: r#"{"type":"root"}"#,
            worktree_path: None,
            branch: None,
            model_selection_json: None,
            runtime_mode: None,
            interaction_mode: None,
            spec_json: r#"{"constraints":[],"acceptanceCriteria":[]}"#,
            spec_digest: Some(&sha256_prefixed(OLD)),
            wireframes_digest: None,
        },
        NOW,
    )?;
    Ok(())
}
