use super::{
    CheckpointDiffBlob, CheckpointStore, ThreadId, compute_checkpoint_diff, verified_snapshot,
};
use crate::git_checkpoints_cli::capture_snapshot_commit;
use std::process::Command;

#[test]
fn legacy_linked_workspace_needs_its_own_alias_and_matching_saved_diff()
-> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let repo = temp.path().join("repo");
    std::fs::create_dir(&repo)?;
    let sibling = temp.path().join("sibling");
    for args in [
        vec!["init"],
        vec!["config", "user.name", "test"],
        vec!["config", "user.email", "test@example.com"],
        vec!["commit", "--allow-empty", "-m", "base"],
        vec![
            "worktree",
            "add",
            "-b",
            "sibling",
            sibling.to_str().ok_or("path")?,
        ],
    ] {
        assert!(
            Command::new("git")
                .current_dir(&repo)
                .args(args)
                .output()?
                .status
                .success()
        );
    }
    let db = legion_persistence::sqlite::SqliteStore::open_in_memory()?;
    let conn = db.connection();
    let t = ThreadId::new("legacy-thread")?;
    let alias = legion_scm::checkpoints::checkpoint_ref_for_turn(&t, 1)?;
    let old = "refs/legioncode/orchestration-v2/checkpoints/root/ordinal/1";
    let msg = "legioncode checkpoint scope=root ordinal=1";
    std::fs::write(sibling.join("note"), "legitimate")?;
    let expected = capture_snapshot_commit(&sibling, alias.as_str(), msg)?;
    let (_, diff) = compute_checkpoint_diff(&sibling, None, &expected)?;
    std::fs::write(repo.join("note"), "different")?;
    capture_snapshot_commit(&repo, old, msg)?;
    let verify = || verified_snapshot(conn, &sibling, &t, "cp-root-1", old);
    assert!(verify().is_err());
    CheckpointStore::new(conn).save_diff_blob(&CheckpointDiffBlob {
        thread_id: t.clone(),
        from_turn_count: 0,
        to_turn_count: 1,
        diff,
        created_at: "2026-12-11T00:00:00Z".into(),
    })?;
    assert_eq!(verify()?, expected);
    capture_snapshot_commit(&repo, alias.as_str(), msg)?;
    let error = verify().expect_err("changed alias cannot be trusted");
    assert!(error.to_string().contains("Restore is blocked"));
    Ok(())
}
