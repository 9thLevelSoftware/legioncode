use super::super::verify_accepted_commit_source;
use std::fs;
use std::path::Path;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn git(root: &Path, args: &[&str]) -> TestResult<String> {
    let output = crate::git_checkpoints_cli::run_git(root, args, &[])?;
    Ok(String::from_utf8(output)?.trim().to_owned())
}

/// Commits `committed` byte for byte, then puts `on_disk` in its place with the edit hidden from
/// `git status`, so that only the content comparison can notice it.
fn checkout(
    autocrlf: &str,
    attributes: &str,
    committed: &[u8],
    on_disk: &[u8],
) -> TestResult<(tempfile::TempDir, String)> {
    let directory = tempfile::tempdir()?;
    let root = directory.path();
    git(root, &["init", "-q"])?;
    for (key, value) in [
        ("user.email", "test@legion.local"),
        ("user.name", "Legion Test"),
        ("core.autocrlf", "false"),
        ("core.safecrlf", "false"),
    ] {
        git(root, &["config", key, value])?;
    }
    fs::write(root.join("file.txt"), committed)?;
    git(root, &["add", "file.txt"])?;
    fs::write(root.join(".gitattributes"), attributes)?;
    git(root, &["add", ".gitattributes"])?;
    git(root, &["commit", "-qm", "work"])?;
    git(root, &["config", "core.autocrlf", autocrlf])?;
    git(root, &["update-index", "--assume-unchanged", "file.txt"])?;
    fs::write(root.join("file.txt"), on_disk)?;
    let head = git(root, &["rev-parse", "HEAD"])?;
    Ok((directory, head))
}

/// Name, `core.autocrlf`, `.gitattributes`, committed bytes, bytes on disk, and whether they agree.
type Case = (
    &'static str,
    &'static str,
    &'static str,
    &'static [u8],
    &'static [u8],
    bool,
);

const CASES: [Case; 12] = [
    (
        "autocrlf checkout",
        "true",
        "",
        b"a\nb\n",
        b"a\r\nb\r\n",
        true,
    ),
    (
        "eol attribute",
        "false",
        "* text eol=crlf\n",
        b"a\nb\n",
        b"a\r\nb\r\n",
        true,
    ),
    ("LF kept on disk", "true", "", b"a\nb\n", b"a\nb\n", true),
    (
        "mixed endings as committed",
        "true",
        "",
        b"a\r\nb\n",
        b"a\r\nb\n",
        true,
    ),
    (
        "mixed endings changed",
        "true",
        "",
        b"a\r\nb\n",
        b"a\r\nb\r\n",
        false,
    ),
    (
        "edited content",
        "true",
        "",
        b"a\nb\n",
        b"a\r\nc\r\n",
        false,
    ),
    (
        "commit holds CRLF",
        "true",
        "",
        b"a\r\nb\r\n",
        b"a\nb\n",
        false,
    ),
    (
        "conversion off",
        "false",
        "",
        b"a\nb\n",
        b"a\r\nb\r\n",
        false,
    ),
    (
        "input keeps CRLF out",
        "input",
        "",
        b"a\nb\n",
        b"a\r\nb\r\n",
        true,
    ),
    (
        "marked -text",
        "true",
        "*.txt -text\n",
        b"a\nb\n",
        b"a\r\nb\r\n",
        false,
    ),
    ("binary", "true", "", b"a\0b\n", b"a\0b\r\n", false),
    (
        "binary as committed",
        "true",
        "",
        b"a\0b\r\n",
        b"a\0b\r\n",
        true,
    ),
];

#[test]
fn only_content_git_would_store_as_the_commit_is_exact() -> TestResult {
    for (name, autocrlf, attributes, committed, on_disk, exact) in CASES {
        let (directory, head) = checkout(autocrlf, attributes, committed, on_disk)?;
        let verified = verify_accepted_commit_source(directory.path(), &head);
        assert_eq!(verified.is_ok(), exact, "{name}: {verified:?}");
        assert_eq!(
            fs::read(directory.path().join("file.txt"))?,
            on_disk,
            "{name}"
        );
    }
    Ok(())
}

#[test]
fn a_configured_filter_is_refused_without_running() -> TestResult {
    let (directory, head) = checkout("true", "*.txt filter=probe\n", b"a\n", b"other\n")?;
    let root = directory.path();
    git(
        root,
        &[
            "config",
            "filter.probe.clean",
            "echo ran >> .git/probe; echo a",
        ],
    )?;
    assert!(verify_accepted_commit_source(root, &head).is_err());
    assert!(!root.join(".git/probe").exists());
    // The probe is a working filter: Git itself runs it.
    git(root, &["hash-object", "file.txt"])?;
    assert!(root.join(".git/probe").exists());
    Ok(())
}
