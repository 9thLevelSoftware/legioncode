use std::os::unix::fs::{PermissionsExt, symlink};

use super::*;

#[test]
fn dirty_tracked_link_target_and_executable_mode_change_snapshot()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let script = root.join("script");
    let link = root.join("link");
    run_git(root, &["init", "-q"], &[])?;
    run_git(root, &["config", "core.filemode", "true"], &[])?;
    fs::write(&script, b"original")?;
    fs::set_permissions(&script, fs::Permissions::from_mode(0o644))?;
    symlink("original-missing-target", &link)?;
    run_git(root, &["add", "script", "link"], &[])?;
    run_git(
        root,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.test",
            "commit",
            "-qm",
            "initial",
        ],
        &[],
    )?;

    fs::write(&script, b"dirty")?;
    fs::remove_file(&link)?;
    symlink("first-missing-target", &link)?;
    let dirty = compute_product_snapshot_digest(root);

    fs::remove_file(&link)?;
    symlink("second-missing-target", &link)?;
    let changed_link = compute_product_snapshot_digest(root);
    assert_ne!(changed_link, dirty);

    fs::set_permissions(&script, fs::Permissions::from_mode(0o755))?;
    assert_ne!(compute_product_snapshot_digest(root), changed_link);
    Ok(())
}
