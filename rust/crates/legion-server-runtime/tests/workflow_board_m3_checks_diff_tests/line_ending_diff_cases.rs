use super::*;

use legion_workflows::sha256_prefixed;

fn git(root: &Path, args: &[&str]) -> TestResult {
    let output = std::process::Command::new("git")
        .current_dir(root)
        .args(args)
        .output()?;
    if output.status.success() {
        return Ok(());
    }
    Err(String::from_utf8_lossy(&output.stderr).into_owned().into())
}

/// Git for Windows checks LF files out as CRLF and stores them as LF again.
#[tokio::test]
async fn a_card_diff_shows_line_endings_as_git_would_store_them() -> TestResult {
    let (_tmp, _orch, board, repo_str) = setup_m2_board()?;
    let root = Path::new(&repo_str);
    let lines: Vec<String> = (1..=30).map(|n| format!("line {n}\n")).collect();
    let lf = lines.concat();
    let crlf = lf.replace('\n', "\r\n");
    fs::write(root.join("lf.txt"), &lf)?;
    fs::write(root.join("crlf.txt"), &crlf)?;
    git(root, &["add", "lf.txt", "crlf.txt"])?;
    git(root, &["commit", "-m", "both line endings"])?;
    let (card_id, _) = setup_source_capture_card(&board, "node").await?;

    let edited = crlf.replace("line 15\r", "line fifteen\r");
    // (convert, file) -> lines Git would record as added and removed
    for (convert, name, changed) in [
        ("true", "lf.txt", 1),
        ("true", "crlf.txt", 1),
        ("false", "lf.txt", 30),
        ("false", "crlf.txt", 1),
    ] {
        git(root, &["config", "core.autocrlf", convert])?;
        fs::write(root.join(name), &edited)?;
        let diff = board.get_card_diff(&WorkflowBoardGetCardDiffInput {
            card_id: card_id.clone(),
            task_id: None,
            include_patches: Some(true),
        })?;
        let file = diff
            .files
            .iter()
            .find(|file| file.path == name)
            .ok_or("missing file")?;
        let case = format!("autocrlf={convert} {name}: {:?}", file.patch);
        assert_eq!(
            (file.additions, file.deletions),
            (changed, changed),
            "{case}"
        );
        let patch = file.patch.as_deref().ok_or("missing patch")?;
        assert_eq!(
            patch.matches("\n+line").count(),
            usize::try_from(changed)?,
            "{case}"
        );
        assert!(patch.contains("\n-line 15"), "{case}");

        // Acceptance records this digest, so it still counts the lines on disk.
        let on_disk = if name == "lf.txt" { 30 } else { 1 };
        assert_eq!(
            diff.diff_digest,
            Some(sha256_prefixed(
                format!("{name}:{on_disk}:{on_disk}").as_bytes()
            )),
            "{case}"
        );
        fs::write(root.join(name), if name == "lf.txt" { &lf } else { &crlf })?;
    }
    Ok(())
}
