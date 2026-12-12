use super::*;
use std::io::{Cursor, Write as _};
fn limits() -> Limits {
    Limits {
        entries: 3,
        bytes: 128,
        record: 8,
        duration: Duration::from_secs(10),
    }
}
#[tokio::test]
async fn stream_omits_long_and_unterminated_records_without_starving_valid_paths() {
    let bytes = b"long-long-long\0ok\0.git/x\0tail";
    let listing = read_records(
        Cursor::new(bytes),
        limits(),
        Instant::now() + Duration::from_secs(10),
    )
    .await;
    let (entries, incomplete, skipped) = listing.output();
    assert_eq!(
        entries,
        vec![serde_json::json!({"path":"ok","kind":"file"})]
    );
    assert!(incomplete);
    assert_eq!(skipped, 1);
}
#[tokio::test]
async fn actual_reads_and_materialized_ancestors_are_bounded() {
    let mut source = Cursor::new(b"ok\0abcdefghij\0more\0");
    let mut budget = limits();
    budget.bytes = 7;
    let listing = read_records(&mut source, budget, Instant::now() + budget.duration).await;
    assert_eq!(source.position(), 8);
    let (entries, incomplete, _) = listing.output();
    assert_eq!(entries.len(), 1);
    assert!(incomplete);
    let mut budget = limits();
    budget.entries = 2;
    budget.record = 128;
    let listing = read_records(
        Cursor::new(b"a/b/c\0later\0"),
        budget,
        Instant::now() + budget.duration,
    )
    .await;
    let (entries, incomplete, _) = listing.output();
    assert_eq!(entries, [] as [serde_json::Value; 0]);
    assert!(incomplete);
}
#[tokio::test(start_paused = true)]
async fn a_stalled_stream_returns_partial_at_its_shared_deadline() {
    use tokio::io::AsyncWriteExt as _;
    let (mut writer, reader) = tokio::io::duplex(128);
    writer.write_all(b"ok\0").await.expect("write");
    let budget = limits();
    let listing = read_records(reader, budget, Instant::now() + budget.duration).await;
    let (entries, incomplete, skipped) = listing.output();
    assert_eq!(entries.len(), 1);
    assert!(incomplete);
    assert_eq!(skipped, 1);
    drop(writer);
}
#[tokio::test]
async fn ignored_files_do_not_consume_the_small_git_entry_budget() {
    let temp = tempfile::tempdir().expect("temp");
    let output = std::process::Command::new("git")
        .current_dir(temp.path())
        .arg("init")
        .output()
        .expect("git");
    assert!(output.status.success());
    fs::write(temp.path().join(".gitignore"), "ignored-*\n").expect("ignore");
    for index in 0..30 {
        fs::write(
            temp.path().join(format!("ignored-{index}")),
            "private fixture",
        )
        .expect("ignored");
    }
    fs::write(temp.path().join("visible"), "visible").expect("visible");
    let budget = Limits {
        entries: 2,
        ..Limits::default()
    };
    let (entries, incomplete, skipped) = collect_with_limits(temp.path(), budget).await;
    assert_eq!(entries.len(), 2);
    assert!(entries.iter().any(|entry| entry["path"] == "visible"));
    assert!(!incomplete);
    assert_eq!(skipped, 0);
}
#[test]
fn producer_process_fixture() {
    if std::env::var_os("LEGIONCODE_TEST_GIT_PRODUCER_CHILD").is_none() {
        return;
    }
    let mut output = std::io::stdout().lock();
    while output.write_all(b"visible\0").is_ok() {}
}
#[tokio::test]
async fn stopping_at_output_cap_reaps_the_exact_owned_producer() {
    let mut command = Command::new(std::env::current_exe().expect("test image"));
    command
        .args([
            "--exact",
            "serve::rpc::workspace_walk::git::tests::producer_process_fixture",
            "--nocapture",
        ])
        .env("LEGIONCODE_TEST_GIT_PRODUCER_CHILD", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let mut child = process::OwnedGit::spawn(command)
        .await
        .expect("owned spawn");
    let stdout = child.child.stdout.take().expect("stdout");
    let mut budget = limits();
    budget.bytes = 32;
    let listing = read_records(stdout, budget, Instant::now() + budget.duration).await;
    assert!(listing.incomplete);
    child.stop().await.expect("owned kill and reap");
    assert!(child.child.try_wait().expect("settled child").is_some());
}

#[tokio::test]
async fn git_record_identity_never_aliases_backslashes_or_invalid_utf8() {
    let mut budget = limits();
    budget.entries = 20;
    budget.record = 128;
    let listing = read_records(
        Cursor::new(b"alias\\entry\0actual/entry\0bad\xff\0.git\\private\0"),
        budget,
        Instant::now() + budget.duration,
    )
    .await;
    let (entries, incomplete, skipped) = listing.output();
    assert_eq!(
        entries,
        vec![
            serde_json::json!({"path":"actual","kind":"directory"}),
            serde_json::json!({"path":"actual/entry","kind":"file","parentPath":"actual"})
        ]
    );
    assert!(incomplete);
    assert_eq!(skipped, 3);
}
