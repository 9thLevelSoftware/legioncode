//! Fits a card's diff into the Review brief without letting one file hide the others.

use std::cmp::Reverse;
use std::fmt::Write as _;

use legion_contracts::workflow_board::{WorkflowBoardDiffChangeType, WorkflowBoardDiffFileEntry};

const MAX_EXCERPT_CHARS: usize = 8_000;
/// With many changed files, showing some usefully beats showing a few characters of each.
const MIN_FILE_CHARS: usize = 400;
const MAX_NAMED_FILES: usize = 40;

const LOCKFILES: [&str; 5] = [
    "package-lock.json",
    "npm-shrinkwrap.json",
    "pnpm-lock.yaml",
    "bun.lockb",
    "go.sum",
];
const GENERATED_DIRS: [&str; 7] = [
    "node_modules",
    "vendor",
    "dist",
    "coverage",
    "generated",
    "_generated",
    "__snapshots__",
];
const GENERATED_SUFFIXES: [&str; 6] = [".lock", ".min.js", ".min.css", ".map", ".snap", ".pb.go"];
const DOC_SUFFIXES: [&str; 5] = [".md", ".mdx", ".markdown", ".rst", ".adoc"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum FileClass {
    Source,
    Test,
    Docs,
    Generated,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct ReviewExcerpt {
    pub diff: String,
    /// What the excerpt leaves out, and where to read it. Empty when every change is shown.
    pub notes: String,
}

/// `more_files` says the diff itself stopped before listing every changed file.
pub(super) fn review_excerpt(
    files: &[WorkflowBoardDiffFileEntry],
    more_files: bool,
) -> ReviewExcerpt {
    let mut ordered: Vec<_> = files
        .iter()
        .map(|file| {
            let deleted = file.change_type == WorkflowBoardDiffChangeType::Deleted;
            ((classify(&file.path), deleted, file.path.as_str()), file)
        })
        .collect();
    ordered.sort_by_key(|(rank, _)| *rank);

    let mut diff = String::new();
    let (mut shortened, mut omitted, mut without_text) = (Vec::new(), Vec::new(), Vec::new());
    let mut remaining = MAX_EXCERPT_CHARS;
    // Source and tests share the budget first. Docs, then generated files, get what is left.
    for group in
        ordered.chunk_by(|(left, _), (right, _)| budget_group(left.0) == budget_group(right.0))
    {
        let mut shown = Vec::new();
        for (_, file) in group {
            match file.patch.as_deref().filter(|patch| patch.contains("\n@@")) {
                Some(patch) => shown.push((file.path.as_str(), patch)),
                None => without_text.push(file.path.clone()),
            }
        }
        let fitting = (remaining / MIN_FILE_CHARS).min(shown.len());
        omitted.extend(shown.drain(fitting..).map(|(path, _)| path.to_owned()));
        let allowances = share(remaining, &shown);
        for ((path, patch), allowance) in shown.into_iter().zip(allowances) {
            let kept = whole_lines(patch, allowance);
            if !shows_a_change(kept) {
                omitted.push(path.to_owned());
                continue;
            }
            remaining -= kept.chars().count();
            diff.push_str(kept);
            if kept.len() < patch.len() {
                shortened.push(format!(
                    "{path} (first {} of {} diff lines)",
                    kept.lines().count(),
                    patch.lines().count()
                ));
            }
        }
    }

    let mut notes = String::new();
    if more_files {
        let _ = writeln!(
            notes,
            "- Only the first {} changed files are listed. Run `git status` in the worktree to see the rest.",
            files.len()
        );
    }
    name_files(&mut notes, "Shortened here", &shortened);
    name_files(&mut notes, "Left out of this excerpt", &omitted);
    name_files(
        &mut notes,
        "Changed without a text diff (binary, empty, or mode only)",
        &without_text,
    );
    if !notes.is_empty() {
        notes.insert_str(
            0,
            "This excerpt is incomplete. Open these files in the worktree and review them there before giving a verdict. A renamed file appears as one deleted file and one new file.\n\n",
        );
    }
    ReviewExcerpt { diff, notes }
}

const fn budget_group(class: FileClass) -> u8 {
    match class {
        FileClass::Source | FileClass::Test => 0,
        FileClass::Docs => 1,
        FileClass::Generated => 2,
    }
}

fn classify(path: &str) -> FileClass {
    let path = path.to_lowercase();
    let mut parts: Vec<&str> = path.split('/').collect();
    let name = parts.pop().unwrap_or_default();
    if LOCKFILES.contains(&name)
        || GENERATED_SUFFIXES
            .iter()
            .any(|suffix| name.ends_with(suffix))
        || name.contains(".gen.")
        || name.contains(".generated.")
        || parts.iter().any(|part| GENERATED_DIRS.contains(part))
    {
        return FileClass::Generated;
    }
    if DOC_SUFFIXES.iter().any(|suffix| name.ends_with(suffix))
        || ["readme", "license", "changelog"].contains(&name.trim_end_matches(".txt"))
    {
        return FileClass::Docs;
    }
    if name.contains(".test.")
        || name.contains(".spec.")
        || name.contains("_test.")
        || name.starts_with("test_")
        || parts
            .iter()
            .any(|part| ["test", "tests", "__tests__", "spec"].contains(part))
    {
        return FileClass::Test;
    }
    FileClass::Source
}

/// Splits `budget` evenly, passing on what the shorter patches do not need.
fn share(budget: usize, patches: &[(&str, &str)]) -> Vec<usize> {
    let mut by_length: Vec<(usize, usize)> = patches
        .iter()
        .enumerate()
        .map(|(index, (_, patch))| (index, patch.chars().count()))
        .collect();
    by_length.sort_by_key(|&(index, length)| (Reverse(length), index));
    let mut remaining = budget;
    let mut allowances = vec![0; patches.len()];
    while let Some(&(index, length)) = by_length.last() {
        allowances[index] = length.min(remaining / by_length.len());
        remaining -= allowances[index];
        by_length.pop();
    }
    allowances
}

fn whole_lines(patch: &str, max_chars: usize) -> &str {
    let mut chars = 0;
    let mut end = 0;
    for line in patch.split_inclusive('\n') {
        chars += line.chars().count();
        if chars > max_chars {
            break;
        }
        end += line.len();
    }
    &patch[..end]
}

fn shows_a_change(patch: &str) -> bool {
    patch
        .lines()
        .skip_while(|line| !line.starts_with("@@"))
        .any(|line| line.starts_with(['+', '-']))
}

fn name_files(notes: &mut String, label: &str, files: &[String]) {
    if files.is_empty() {
        return;
    }
    let _ = writeln!(notes, "- {label}:");
    for file in files.iter().take(MAX_NAMED_FILES) {
        let _ = writeln!(notes, "  - {file}");
    }
    if files.len() > MAX_NAMED_FILES {
        let _ = writeln!(
            notes,
            "  - and {} more, all named under Changed Files Under Review",
            files.len() - MAX_NAMED_FILES
        );
    }
}

#[cfg(test)]
#[path = "workflow_board_review_excerpt_tests.rs"]
mod tests;
