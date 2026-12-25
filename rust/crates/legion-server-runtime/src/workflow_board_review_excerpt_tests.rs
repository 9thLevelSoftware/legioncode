use std::fmt::Write as _;

use legion_contracts::workflow_board::{WorkflowBoardDiffChangeType, WorkflowBoardDiffFileEntry};

use super::{MAX_EXCERPT_CHARS, ReviewExcerpt, review_excerpt};

fn entry(path: &str, diff: String) -> WorkflowBoardDiffFileEntry {
    WorkflowBoardDiffFileEntry {
        path: path.to_owned(),
        previous_path: None,
        change_type: WorkflowBoardDiffChangeType::New,
        additions: 0,
        deletions: 0,
        patch: Some(diff),
        contract_status: None,
    }
}

fn added(path: &str, lines: usize, text: &str) -> WorkflowBoardDiffFileEntry {
    let mut diff = format!(
        "diff --git a/{path} b/{path}\n--- /dev/null\n+++ b/{path}\n@@ -0,0 +1,{lines} @@\n"
    );
    for line in 0..lines {
        let _ = writeln!(diff, "+{line} {text}");
    }
    entry(path, diff)
}

fn position(excerpt: &ReviewExcerpt, path: &str) -> Option<usize> {
    excerpt.diff.find(&format!("+++ b/{path}\n"))
}

#[test]
fn long_readme_and_lockfile_cannot_hide_source_or_tests() {
    let files = [
        added("README.md", 900, "documentation"),
        added("package-lock.json", 900, "lock"),
        added("src/app.js", 40, "source"),
        added("test/app.test.js", 40, "test"),
    ];
    let excerpt = review_excerpt(&files, false);
    let source = position(&excerpt, "src/app.js");
    let test = position(&excerpt, "test/app.test.js");
    let readme = position(&excerpt, "README.md");
    assert!(
        source.is_some() && source < test && test < readme,
        "{}",
        excerpt.diff
    );
    assert!(excerpt.diff.contains("+39 source\n") && excerpt.diff.contains("+39 test\n"));
    assert!(excerpt.diff.chars().count() <= MAX_EXCERPT_CHARS);
    assert!(
        excerpt
            .notes
            .contains("Shortened here:\n  - README.md (first ")
    );
    assert!(
        excerpt
            .notes
            .contains("Left out of this excerpt:\n  - package-lock.json\n")
    );
    assert!(excerpt.notes.contains("Open these files in the worktree"));

    let mut reversed = files;
    reversed.reverse();
    assert_eq!(review_excerpt(&reversed, false), excerpt);
}

#[test]
fn one_huge_source_file_shares_the_budget_and_is_cut_between_lines() {
    let files = [
        added("src/a.rs", 2_000, "größe 漢字 🦀"),
        added("src/b.rs", 30, "small"),
    ];
    let excerpt = review_excerpt(&files, false);
    assert!(excerpt.diff.contains("+29 small\n"));
    assert!(excerpt.diff.chars().count() <= MAX_EXCERPT_CHARS);
    assert!(excerpt.diff.chars().count() > MAX_EXCERPT_CHARS * 9 / 10);
    for line in excerpt.diff.lines().filter(|line| line.contains("größe")) {
        assert!(line.ends_with("größe 漢字 🦀"), "{line}");
    }
    assert!(excerpt.notes.contains("src/a.rs (first ") && !excerpt.notes.contains("src/b.rs"));
}

#[test]
fn many_files_stay_bounded_and_unseen_ones_are_counted() {
    let files: Vec<_> = (0..250)
        .map(|index| added(&format!("src/f{index:03}.rs"), 100, "line"))
        .collect();
    let excerpt = review_excerpt(&files, true);
    assert!(excerpt.diff.chars().count() <= MAX_EXCERPT_CHARS);
    assert_eq!(excerpt.diff.matches("diff --git").count(), 20);
    assert!(
        excerpt
            .notes
            .contains("- Only the first 250 changed files are listed.")
    );
    assert!(excerpt.notes.contains("  - src/f020.rs\n"));
    assert!(excerpt.notes.contains("  - and 190 more"));
}

#[test]
fn deletions_binaries_and_unsplittable_lines_are_named() {
    let mut deleted = added("src/old.rs", 3, "gone");
    deleted.change_type = WorkflowBoardDiffChangeType::Deleted;
    let files = [
        entry("logo.png", String::new()),
        deleted,
        added("src/renamed.rs", 3, "kept"),
        added("src/one_line.js", 1, &"x".repeat(20_000)),
    ];
    let excerpt = review_excerpt(&files, false);
    assert!(position(&excerpt, "src/renamed.rs") < position(&excerpt, "src/old.rs"));
    assert!(excerpt.notes.contains("mode only):\n  - logo.png\n"));
    assert!(
        excerpt
            .notes
            .contains("Left out of this excerpt:\n  - src/one_line.js\n")
    );
    assert!(!excerpt.diff.contains("one_line.js"));
}

#[test]
fn complete_diff_needs_no_notes() {
    let excerpt = review_excerpt(&[added("src/app.js", 3, "source")], false);
    assert_eq!(excerpt.notes, "");
    assert_eq!(review_excerpt(&[], false), ReviewExcerpt::default());
}
