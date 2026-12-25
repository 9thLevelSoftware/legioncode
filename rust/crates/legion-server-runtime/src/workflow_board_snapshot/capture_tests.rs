use super::*;

#[test]
fn check_source_capture_enforces_byte_budget_and_refuses_linked_sources()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let root = directory.path();
    fs::write(root.join("source"), b"source")?;
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("outside-target", root.join("linked-input"))?;
        let error =
            capture_check_source_inputs(root).expect_err("linked source must remain unsupported");
        assert_eq!(
            error.code,
            WorkflowBoardRequestErrorCode::InputCaptureIncomplete
        );
        assert!(error.message.contains("linked source inputs"));
    }
    let other = tempfile::tempdir()?;
    fs::File::create(other.path().join("oversized"))?.set_len(MAX_CHECK_INPUT_BYTES + 1)?;
    let error =
        capture_check_source_inputs(other.path()).expect_err("oversized source must be incomplete");
    assert_eq!(
        error.code,
        WorkflowBoardRequestErrorCode::InputCaptureIncomplete
    );
    assert!(error.message.contains("byte budget"));
    Ok(())
}

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

const ADD_SOURCE: [&str; 4] = ["add", "-A", "--", ":(exclude).legion"];

/// Creates a repository with one commit, then leaves an edit, a new file and a deletion uncommitted.
fn repository_with_uncommitted_work() -> TestResult<tempfile::TempDir> {
    let directory = tempfile::tempdir()?;
    let root = directory.path();
    init(root)?;
    for name in ["edited.txt", "removed.txt", "hidden.txt"] {
        fs::write(root.join(name), "original\n")?;
    }
    run_git(root, &ADD_SOURCE, &[])?;
    run_git(root, &["commit", "-qm", "base"], &[])?;
    fs::write(root.join("edited.txt"), "accepted\n")?;
    fs::write(root.join("added.txt"), "accepted\r\n")?;
    fs::remove_file(root.join("removed.txt"))?;
    Ok(directory)
}

fn init(root: &Path) -> TestResult {
    run_git(root, &["init", "-q"], &[])?;
    for (key, value) in [
        ("user.email", "test@legion.local"),
        ("user.name", "Legion Test"),
        ("core.autocrlf", "true"),
    ] {
        run_git(root, &["config", key, value], &[])?;
    }
    fs::create_dir_all(root.join(".legion/workflows/card"))?;
    fs::write(root.join(".legion/workflows/card/card.json"), "{}")?;
    Ok(())
}

fn commit_source(root: &Path) -> TestResult {
    run_git(root, &ADD_SOURCE, &[])?;
    run_git(root, &["commit", "-qm", "work"], &[])?;
    Ok(())
}

#[test]
fn a_commit_of_exactly_the_snapshot_is_recognized() -> TestResult {
    let work = repository_with_uncommitted_work()?;
    let first = tempfile::tempdir()?;
    init(first.path())?;
    fs::write(first.path().join("first.txt"), "first\n")?;
    for root in [work.path(), first.path()] {
        let snapshot = compute_product_snapshot_digest(root);
        let source = capture_check_source_inputs(root)?;
        assert!(!head_commits_snapshot(root, &snapshot), "nothing committed");
        commit_source(root)?;
        assert_ne!(compute_product_snapshot_digest(root), snapshot);
        assert!(head_commits_snapshot(root, &snapshot));
        assert_eq!(capture_check_source_inputs(root)?, source);
    }

    // While `git commit` finishes, HEAD already names the commit but the index is still the old one.
    let root = work.path();
    let parent = resolve_commit_oid(root, "HEAD^").ok_or("parent")?;
    let snapshot = snapshot_digest_from_base(root, Some(&parent));
    run_git(root, &["read-tree", &parent], &[])?;
    assert!(head_commits_snapshot(root, &snapshot));
    Ok(())
}

#[test]
fn a_commit_that_differs_from_the_snapshot_is_refused() -> TestResult {
    type Step = fn(&Path) -> TestResult;
    let unchanged: Step = |_| Ok(());
    let cases: [(&str, Step, Step); 7] = [
        ("extra file", unchanged, |root| {
            fs::write(root.join("extra.txt"), "extra\n")?;
            commit_source(root)
        }),
        (
            "ignored file",
            |root| Ok(fs::write(root.join(".git/info/exclude"), "ignored.txt\n")?),
            |root| {
                fs::write(root.join("ignored.txt"), "ignored\n")?;
                run_git(root, &["add", "-f", "ignored.txt"], &[])?;
                commit_source(root)
            },
        ),
        ("partial commit", unchanged, |root| {
            run_git(root, &["commit", "-qm", "part", "--", "edited.txt"], &[])?;
            Ok(())
        }),
        ("hook rewrites the files", unchanged, |root| {
            let hook = root.join(".git/hooks/pre-commit");
            fs::create_dir_all(root.join(".git/hooks"))?;
            fs::write(
                &hook,
                "#!/bin/sh\necho formatted >> edited.txt\ngit add edited.txt\n",
            )?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;
                fs::set_permissions(&hook, fs::Permissions::from_mode(0o755))?;
            }
            commit_source(root)
        }),
        (
            "committed content differs from the files",
            unchanged,
            |root| {
                run_git(root, &ADD_SOURCE, &[])?;
                let original = resolve_blob(root, "HEAD:hidden.txt")?;
                let entry = format!("100644,{original},edited.txt");
                run_git(root, &["update-index", "--cacheinfo", &entry], &[])?;
                run_git(root, &["commit", "-qm", "other content"], &[])?;
                Ok(())
            },
        ),
        (
            "edit hidden from git is left out",
            |root| {
                run_git(
                    root,
                    &["update-index", "--assume-unchanged", "hidden.txt"],
                    &[],
                )?;
                Ok(fs::write(root.join("hidden.txt"), "hidden edit\n")?)
            },
            commit_source,
        ),
        ("edit after the commit", unchanged, |root| {
            commit_source(root)?;
            Ok(fs::write(root.join("edited.txt"), "later\n")?)
        }),
    ];
    for (name, before, change) in cases {
        let work = repository_with_uncommitted_work()?;
        let root = work.path();
        before(root)?;
        let snapshot = compute_product_snapshot_digest(root);
        change(root)?;
        assert_ne!(compute_product_snapshot_digest(root), snapshot, "{name}");
        assert!(!head_commits_snapshot(root, &snapshot), "{name}");
    }
    Ok(())
}

fn resolve_blob(root: &Path, revision: &str) -> TestResult<String> {
    let output = run_git(root, &["rev-parse", revision], &[])?;
    Ok(String::from_utf8(output)?.trim().to_owned())
}
