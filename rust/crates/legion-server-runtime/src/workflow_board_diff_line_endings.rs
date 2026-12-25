//! Shows edited files with the line endings Git would store.
use std::fs;
use std::path::Path;

use legion_contracts::workflow_board::{WorkflowBoardDiffChangeType, WorkflowBoardDiffFileEntry};

use super::run_git;

/// Git for Windows checks LF files out as CRLF, so comparing the bytes on disk with the commit
/// marks every line as changed. Git's own diff applies the project's and user's conversion rules
/// and keeps the line-ending changes it would store.
pub(super) fn show_as_git_stores(
    ws_root: &Path,
    head_sha: &str,
    files: &mut [WorkflowBoardDiffFileEntry],
) {
    for file in files {
        if file.change_type != WorkflowBoardDiffChangeType::Change
            || !fs::read(ws_root.join(&file.path))
                .is_ok_and(|bytes| bytes.windows(2).any(|pair| pair == b"\r\n"))
        {
            continue;
        }
        let Some(patch) = git_patch(ws_root, head_sha, &file.path) else {
            continue;
        };
        let changed = |sign: char| {
            patch
                .lines()
                .skip_while(|line| !line.starts_with("@@"))
                .filter(|line| line.starts_with(sign))
                .count()
        };
        file.additions = u64::try_from(changed('+')).unwrap_or(0);
        file.deletions = u64::try_from(changed('-')).unwrap_or(0);
        if file.patch.is_some() {
            file.patch = Some(patch);
        }
    }
}

fn git_patch(ws_root: &Path, head_sha: &str, path: &str) -> Option<String> {
    let output = run_git(
        ws_root,
        &[
            "--literal-pathspecs",
            "diff",
            "--no-renames",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            "--src-prefix=a/",
            "--dst-prefix=b/",
            "--unified=3",
            head_sha,
            "--",
            path,
        ],
        &[],
    )
    .ok()?;
    String::from_utf8(output)
        .ok()
        .filter(|patch| patch.contains("\n@@"))
}
