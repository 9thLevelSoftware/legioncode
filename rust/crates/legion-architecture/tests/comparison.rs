use std::fs;
use std::path::Path;
use std::process::Command;

use legion_architecture::{AnalysisOptions, analyze, compare, compare_snapshot};

fn write(root: &Path, path: &str, content: &str) {
    let file = root.join(path);
    fs::create_dir_all(file.parent().expect("parent")).expect("fixture directory");
    fs::write(file, content).expect("fixture source");
}

fn git(root: &Path, args: &[&str]) -> Vec<u8> {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .env("GIT_AUTHOR_NAME", "Architecture Test")
        .env("GIT_COMMITTER_NAME", "Architecture Test")
        .env("GIT_AUTHOR_EMAIL", "architecture@example.test")
        .env("GIT_COMMITTER_EMAIL", "architecture@example.test")
        .output()
        .expect("fixture git");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

fn commit(root: &Path) {
    git(root, &["add", "."]);
    git(
        root,
        &[
            "-c",
            "core.hooksPath=",
            "commit",
            "--no-gpg-sign",
            "-m",
            "Fixture baseline",
        ],
    );
}

#[test]
fn compares_symbols_imports_and_deleted_dependents_without_mutating_git() {
    let root = tempfile::tempdir().expect("repository");
    let cache = tempfile::tempdir().expect("cache");
    git(root.path(), &["init", "--initial-branch=main"]);
    write(
        root.path(),
        "service.ts",
        "export function value() { return 1; }\nexport function untouched() { return 7; }\nexport function removed() {}\n",
    );
    write(
        root.path(),
        "app.ts",
        "import {value} from './service';\nexport function app() { return value(); }\n",
    );
    write(root.path(), "deleted.ts", "export function obsolete() {}\n");
    write(
        root.path(),
        "consumer.ts",
        "import {obsolete} from './deleted';\nexport function consume() { obsolete(); }\n",
    );
    write(
        root.path(),
        "tsconfig.json",
        r#"{"compilerOptions":{"paths":{"@/*":["src/*"]}}}"#,
    );
    write(
        root.path(),
        "src/service.ts",
        "export function aliased() {}\n",
    );
    write(
        root.path(),
        "alias.ts",
        "import {aliased} from '@/service';\naliased();\n",
    );
    commit(root.path());
    let baseline = String::from_utf8(git(root.path(), &["rev-parse", "HEAD"]))
        .expect("revision")
        .trim()
        .to_owned();
    write(
        root.path(),
        "service.ts",
        "\nexport function value() { return 2; }\nexport function untouched() { return 7; }\nexport function added() {}\n",
    );
    write(
        root.path(),
        "app.ts",
        "import { value, added } from './service';\nexport function app() { return value(); }\n",
    );
    write(root.path(), "new.ts", "export function newFeature() {}\n");
    write(
        root.path(),
        "tsconfig.json",
        r#"{"compilerOptions":{"paths":{"@/*":["next/*"]}}}"#,
    );
    write(
        root.path(),
        "next/service.ts",
        "export function aliased() {}\n",
    );
    fs::remove_file(root.path().join("deleted.ts")).expect("remove fixture source");
    let options = AnalysisOptions {
        cache_dir: Some(cache.path().to_owned()),
        ..AnalysisOptions::default()
    };
    let current = analyze(root.path(), &options).expect("current snapshot");
    write(
        root.path(),
        "service.ts",
        "export function value() { return 1; }\nexport function untouched() { return 7; }\nexport function removed() {}\n",
    );
    write(
        root.path(),
        "app.ts",
        "import {value} from './service';\nexport function app() { return value(); }\n",
    );
    write(
        root.path(),
        "tsconfig.json",
        r#"{"compilerOptions":{"paths":{"@/*":["src/*"]}}}"#,
    );
    let status = git(
        root.path(),
        &["--no-optional-locks", "status", "--porcelain=v1", "-z"],
    );
    let index = fs::read(root.path().join(".git/index")).expect("index");

    let comparison =
        compare_snapshot(root.path(), &baseline, &current, &options).expect("comparison");
    assert_eq!(comparison.baseline_revision, baseline);
    assert_eq!(comparison.source_revision, current.source_revision);
    assert!(
        comparison
            .added_nodes
            .iter()
            .any(|node| node.id == "symbol:service.ts:added:function")
    );
    assert!(
        comparison
            .added_nodes
            .iter()
            .any(|node| node.id == "file:new.ts")
    );
    assert!(
        comparison
            .modified_nodes
            .iter()
            .any(|node| node.id == "symbol:service.ts:value:function")
    );
    assert!(
        comparison
            .modified_nodes
            .iter()
            .all(|node| node.id != "symbol:service.ts:untouched:function")
    );
    assert!(
        comparison
            .removed_nodes
            .iter()
            .any(|node| node.id == "symbol:service.ts:removed:function")
    );
    assert!(
        comparison
            .removed_nodes
            .iter()
            .any(|node| node.id == "file:deleted.ts")
    );
    assert!(
        comparison
            .modified_edges
            .iter()
            .any(|edge| edge.source == "file:app.ts"
                && edge.target == "file:service.ts"
                && edge.kind == "imports")
    );
    assert!(
        comparison
            .removed_edges
            .iter()
            .any(|edge| edge.source == "file:alias.ts" && edge.target == "file:src/service.ts")
    );
    assert!(
        comparison
            .added_edges
            .iter()
            .any(|edge| edge.source == "file:alias.ts" && edge.target == "file:next/service.ts")
    );
    assert!(
        comparison
            .impact
            .affected_node_ids
            .contains(&"file:consumer.ts".to_owned())
    );
    assert_eq!(comparison.impact.unresolved_paths, Vec::<String>::new());
    assert_eq!(
        fs::read(root.path().join(".git/index")).expect("index"),
        index
    );
    assert_eq!(
        git(
            root.path(),
            &["--no-optional-locks", "status", "--porcelain=v1", "-z"]
        ),
        status
    );
    assert_eq!(
        String::from_utf8(git(root.path(), &["rev-parse", "HEAD"]))
            .expect("revision")
            .trim(),
        baseline
    );
}

#[test]
fn comparison_handles_project_subdirectories_and_rejects_option_baselines() {
    let root = tempfile::tempdir().expect("repository");
    git(root.path(), &["init", "--initial-branch=main"]);
    write(root.path(), "outside.ts", "export function outside() {}\n");
    write(
        root.path(),
        "project/main.py",
        "def main():\n    return 1\n",
    );
    commit(root.path());
    write(
        root.path(),
        "project/main.py",
        "def main():\n    return 2\n",
    );
    let project = root.path().join("project");
    let comparison =
        compare(&project, "HEAD", &AnalysisOptions::default()).expect("nested comparison");
    assert!(
        comparison
            .modified_nodes
            .iter()
            .any(|node| node.id == "symbol:main.py:main:function")
    );
    assert!(
        comparison
            .added_nodes
            .iter()
            .chain(&comparison.modified_nodes)
            .chain(&comparison.removed_nodes)
            .all(|node| node.path.as_deref() != Some("outside.ts"))
    );
    assert!(compare(&project, "--help", &AnalysisOptions::default()).is_err());
    assert!(compare(&project, "HEAD\n--help", &AnalysisOptions::default()).is_err());
}
