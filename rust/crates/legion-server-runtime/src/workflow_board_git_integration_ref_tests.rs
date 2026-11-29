use super::{Advance, Capture, TargetState};
use std::path::Path;
fn git(root: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .current_dir(root)
        .args(args)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .expect("fixture Git");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout)
        .expect("UTF8")
        .trim()
        .to_owned()
}
fn commit(root: &Path, text: &str) -> String {
    std::fs::write(root.join("file.txt"), text).expect("file");
    git(root, &["add", "file.txt"]);
    git(
        root,
        &[
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "-c",
            "core.hooksPath=/dev/null",
            "commit",
            "-m",
            text,
        ],
    );
    git(root, &["rev-parse", "HEAD"])
}
#[test]
fn direct_ref_fast_forward_cas_and_drift_are_exact() {
    let dir = tempfile::tempdir().expect("temp");
    let root = dir.path();
    git(root, &["init"]);
    let first = commit(root, "one");
    let hooks = tempfile::tempdir().expect("hooks");
    let hook = hooks.path().join("reference-transaction");
    std::fs::write(&hook, "#!/bin/sh\nexit 1\n").expect("rejecting hook");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).expect("mode");
    }
    git(
        root,
        &["config", "core.hooksPath", &hooks.path().to_string_lossy()],
    );
    let capture = Capture::new(root, "project/raw", &first).expect("capture");
    let target = capture.subject().target_ref.clone();
    assert_eq!(capture.subject().expected_old_oid, None);
    let refused = Capture::new(root, "project/raw", &first).expect("guarded capture");
    assert_eq!(refused.advance_guarded(|| false), Advance::Unavailable);
    assert_eq!(
        Capture::new(root, "project/raw", &first)
            .expect("no ref effect")
            .subject()
            .expected_old_oid,
        None
    );
    assert_eq!(capture.advance(), Advance::Advanced);
    let same = Capture::new(root, "project/raw", &first).expect("inspect current");
    assert_eq!(same.advance(), Advance::RefChanged(Some(first.clone())));
    git(root, &["config", "--unset", "core.hooksPath"]);
    let second = commit(root, "two");
    let capture = Capture::new(root, "project/raw", &second).expect("forward");
    git(root, &["update-ref", "-d", &target]);
    assert_eq!(capture.advance(), Advance::RefChanged(None));
    git(root, &["update-ref", &target, &first]);
    assert_eq!(
        Capture::new(root, "project/raw", &second)
            .expect("forward")
            .advance(),
        Advance::Advanced
    );
    git(root, &["checkout", "--detach", &first]);
    let divergent = Capture::new(root, "project/raw", &first).expect("inspect divergent target");
    assert_eq!(divergent.subject().target_state, TargetState::Diverged);
    assert_eq!(
        divergent.advance(),
        Advance::RefChanged(Some(second.clone()))
    );
    std::fs::write(root.join("side.txt"), "independent change").expect("side file");
    git(root, &["add", "side.txt"]);
    git(
        root,
        &[
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "commit",
            "-m",
            "side",
        ],
    );
    let side = git(root, &["rev-parse", "HEAD"]);
    git(
        root,
        &[
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "merge",
            "--no-edit",
            &second,
        ],
    );
    let combined = git(root, &["rev-parse", "HEAD"]);
    let merged = Capture::new(root, "project/raw", &combined).expect("inspect combined source");
    assert_eq!(merged.subject().target_state, TargetState::CanAdvance);
    assert_eq!(merged.subject().expected_old_oid, Some(second));
    git(root, &["merge-base", "--is-ancestor", &side, &combined]);
    assert_eq!(merged.advance(), Advance::Advanced);
    git(root, &["update-ref", "-d", &target]);
    git(root, &["symbolic-ref", &target, "refs/heads/missing"]);
    assert!(Capture::new(root, "project/raw", &combined).is_err());
}
