use super::*;
use std::process::Command;
fn git(root: &Path, args: &[&str]) {
    let result = Command::new("git")
        .current_dir(root)
        .args(args)
        .output()
        .expect("git");
    assert!(
        result.status.success(),
        "git failed: {}",
        String::from_utf8_lossy(&result.stderr)
    );
}
#[tokio::test]
async fn confirmed_git_failure_never_exposes_ignored_files_via_fallback() {
    let temp = tempfile::tempdir().expect("temp");
    git(temp.path(), &["init"]);
    fs::write(temp.path().join(".gitignore"), "private.txt\n").expect("ignore");
    fs::write(temp.path().join("private.txt"), "private fixture").expect("private");
    fs::write(temp.path().join(".git/index"), "not a Git index").expect("corrupt fixture");
    let (entries, incomplete, _) = collect_workspace_entries(temp.path()).await;
    assert!(
        incomplete,
        "a confirmed unavailable Git listing is incomplete"
    );
    assert!(entries.iter().all(|entry| entry["path"] != "private.txt"));
}
#[tokio::test]
async fn ordinary_non_git_folder_still_has_bounded_entry_projection() {
    let temp = tempfile::tempdir().expect("temp");
    fs::write(temp.path().join("visible.txt"), "visible").expect("visible");
    let (entries, incomplete, skipped) = collect_workspace_entries(temp.path()).await;
    assert_eq!(entries, vec![json!({"path":"visible.txt","kind":"file"})]);
    assert!(!incomplete);
    assert_eq!(skipped, 0);
}

#[cfg(unix)]
#[tokio::test]
async fn ordinary_walk_preserves_components_and_reports_unrepresentable_names() {
    use std::os::unix::ffi::OsStringExt as _;
    let temp = tempfile::tempdir().expect("temp");
    fs::write(temp.path().join("alias\\entry"), "different literal name")
        .expect("literal backslash");
    // macOS file systems refuse to create a name that is not UTF-8.
    let can_store_invalid_utf8 = !cfg!(target_os = "macos");
    if can_store_invalid_utf8 {
        fs::write(
            temp.path()
                .join(std::ffi::OsString::from_vec(b"bad\xff".to_vec())),
            "invalid filename",
        )
        .expect("invalid UTF8 name");
    }
    fs::create_dir(temp.path().join("z-directory")).expect("directory");
    fs::write(temp.path().join("z-directory/entry"), "visible").expect("visible");
    let (entries, incomplete, skipped) = collect_workspace_entries(temp.path()).await;
    assert_eq!(
        entries,
        vec![
            json!({"path":"z-directory","kind":"directory"}),
            json!({"path":"z-directory/entry","kind":"file","parentPath":"z-directory"})
        ]
    );
    assert!(incomplete);
    assert_eq!(skipped, 1 + usize::from(can_store_invalid_utf8));
}

#[test]
fn non_git_candidate_budget_is_shared_across_recursive_frames() {
    let temp = tempfile::tempdir().expect("temp");
    fs::create_dir(temp.path().join("node_modules")).expect("ignored directory");
    fs::create_dir(temp.path().join("a-directory")).expect("directory");
    fs::write(temp.path().join("a-directory/child"), "child").expect("child");
    fs::write(temp.path().join("z-file"), "file").expect("file");
    let mut out = vec![Value::Null; MAX_WALK_ENTRIES - 2];
    let mut skipped = 0;
    let mut incomplete = false;
    let mut pending = 0;
    walk_dir_recursive(
        temp.path(),
        temp.path(),
        &mut out,
        &mut skipped,
        &mut incomplete,
        &mut pending,
    );
    assert_eq!(out.len(), MAX_WALK_ENTRIES);
    assert_eq!(pending, 0);
    assert_eq!(skipped, 0);
    assert!(incomplete);
    assert_eq!(out[MAX_WALK_ENTRIES - 2]["path"], "a-directory");
    assert_eq!(out[MAX_WALK_ENTRIES - 1]["path"], "z-file");
}
#[test]
fn directory_candidates_retain_only_sorted_filtered_budget() {
    let temp = tempfile::tempdir().expect("temp");
    fs::create_dir(temp.path().join("node_modules")).expect("ignored directory");
    for name in ["c", "a", "b"] {
        fs::write(temp.path().join(name), "file").expect("file");
    }
    let mut skipped = 0;
    let mut incomplete = false;
    let entries = directory_candidates(temp.path(), 2, &mut skipped, &mut incomplete);
    assert_eq!(entries.len(), 2);
    assert!(incomplete);
    assert_eq!(skipped, 0);
    assert!(
        entries
            .windows(2)
            .all(|pair| pair[0].file_name() <= pair[1].file_name())
    );
    assert!(
        entries
            .iter()
            .all(|entry| entry.file_name() != "node_modules")
    );
}
