use super::super::tests_core::{assert_err_tag, assert_ok};
use super::*;
use std::{
    io::Write as _,
    process::{Command, Stdio},
};

fn git(root: &Path, args: &[&str]) {
    let output = Command::new("git")
        .current_dir(root)
        .args(args)
        .output()
        .expect("git");
    assert!(
        output.status.success(),
        "git failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}
fn indexed_root() -> tempfile::TempDir {
    let temp = tempfile::tempdir().expect("temp");
    git(temp.path(), &["init"]);
    temp
}
#[tokio::test]
async fn unavailable_content_source_is_an_error_not_a_complete_empty_result() {
    let temp = tempfile::tempdir().expect("temp");
    let missing = temp.path().join("unavailable");
    let result = search_contents(json!({"cwd":missing,"query":"needle","limit":9})).await;
    let error = assert_err_tag(
        result,
        "ProjectSearchContentsError",
        "unavailable content root",
    );
    assert_eq!(error["failure"], "workspace_root_not_found");
    assert_eq!(error["limit"], 9);
}
#[tokio::test]
async fn capped_collection_cannot_report_complete_negative_name_search() {
    let temp = indexed_root();
    let mut child = Command::new("git")
        .current_dir(temp.path())
        .args(["update-index", "--index-info"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("index writer");
    {
        let mut input = child.stdin.take().expect("stdin");
        for index in 0..15_001 {
            writeln!(
                input,
                "100644 e69de29bb2d1d6434b8b29ae775ad8c2e48c5391\tentry-{index:05}.txt"
            )
            .expect("index input");
        }
    }
    assert!(child.wait_with_output().expect("index").status.success());
    let result = assert_ok(
        search_entries(json!({"cwd":temp.path(),"query":"not-indexed","limit":10})).await,
        "capped names",
    );
    assert_eq!(result["entries"], json!([]));
    assert_eq!(result["truncated"], true);
}
#[tokio::test]
async fn unavailable_indexed_file_reports_partial_and_keeps_later_matches() {
    let temp = indexed_root();
    fs::write(temp.path().join("a-missing.txt"), "needle").expect("write");
    fs::write(temp.path().join("z-readable.txt"), "needle").expect("write");
    git(temp.path(), &["add", "a-missing.txt", "z-readable.txt"]);
    fs::remove_file(temp.path().join("a-missing.txt")).expect("remove owned fixture");
    let result = assert_ok(
        search_contents(json!({"cwd":temp.path(),"query":"needle","limit":10})).await,
        "partial content",
    );
    assert_eq!(result["matches"][0]["path"], "z-readable.txt");
    assert_eq!(result["truncated"], true);
}
#[tokio::test]
async fn intentional_ignored_and_binary_filters_do_not_mark_search_incomplete() {
    let temp = indexed_root();
    fs::write(temp.path().join(".gitignore"), "ignored.txt\n").expect("ignore");
    fs::write(temp.path().join("ignored.txt"), "needle").expect("ignored");
    fs::write(temp.path().join("binary.bin"), b"needle\0").expect("binary");
    let large = fs::File::create(temp.path().join("oversized.txt")).expect("open oversized file");
    large
        .set_len(MAX_SEARCH_CONTENT_FILE_BYTES + 1)
        .expect("size oversized file");
    fs::write(temp.path().join("readable.txt"), "Needle").expect("readable");
    let result = assert_ok(
        search_contents(
            json!({"cwd":temp.path(),"query":"needle","caseSensitive":true,"limit":10}),
        )
        .await,
        "case sensitive",
    );
    assert_eq!(result["matches"], json!([]));
    assert_eq!(result["truncated"], false);
    let result = assert_ok(
        search_contents(json!({"cwd":temp.path(),"query":"needle","limit":10})).await,
        "normal content",
    );
    assert_eq!(result["matches"].as_array().expect("matches").len(), 1);
    assert_eq!(result["matches"][0]["path"], "readable.txt");
    assert_eq!(result["truncated"], false);
}

#[test]
fn bounded_content_read_keeps_similar_paths_in_their_workspace() {
    let temp = tempfile::tempdir().expect("temp");
    let first = temp.path().join("first").join("same-project");
    let second = temp.path().join("second").join("same-project");
    fs::create_dir_all(&first).expect("first workspace");
    fs::create_dir_all(&second).expect("second workspace");
    let second_file = second.join("same.txt");
    fs::write(first.join("same.txt"), b"first source").expect("first content");
    fs::write(&second_file, b"second source").expect("second content");
    let first = fs::canonicalize(first).expect("first root");
    let second = fs::canonicalize(second).expect("second root");
    assert_eq!(
        read_search_file(&first, "same.txt").expect("first read"),
        Some(b"first source".to_vec())
    );
    assert_eq!(
        read_search_file(&second, "same.txt").expect("second read"),
        Some(b"second source".to_vec())
    );
    assert!(read_search_file(&first, &second_file.to_string_lossy()).is_err());
}
