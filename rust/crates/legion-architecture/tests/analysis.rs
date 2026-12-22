use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use legion_architecture::{
    AnalysisOptions, analyze, analyze_with_progress, impact, lookup, scope_snapshot,
};

fn write(root: &Path, path: &str, content: &str) {
    let target = root.join(path);
    fs::create_dir_all(target.parent().expect("parent")).expect("create fixture directory");
    fs::write(target, content).expect("write fixture");
}

fn language_fixtures() -> [(&'static str, &'static str); 14] {
    [
        (
            "web/service.ts",
            "export function greet() { return 'hello'; }\n",
        ),
        (
            "web/view.tsx",
            "import { greet } from './service.js';\nexport function View() { return <div>{greet()}</div>; }\n",
        ),
        (
            "web/client.js",
            "import { greet } from './service.js';\nexport function render() { return greet(); }\n",
        ),
        (
            "src/lib.rs",
            "pub mod service;\npub fn run() { service::greet(); }\n",
        ),
        (
            "src/service.rs",
            "pub fn greet() -> &'static str { \"hello\" }\n",
        ),
        ("python/service.py", "def greet():\n    return 'hello'\n"),
        (
            "python/client.py",
            "from .service import greet\ndef run():\n    return greet()\n",
        ),
        ("go.mod", "module example.com/app\n\ngo 1.24\n"),
        (
            "server/service.go",
            "package server\nfunc Greet() string { return \"hello\" }\n",
        ),
        (
            "cmd/main.go",
            "package main\nimport \"example.com/app/server\"\nfunc main() { server.Greet() }\n",
        ),
        (
            "android/Greeting.kt",
            "package app.service\nclass Greeting { fun message(): String = \"hello\" }\n",
        ),
        (
            "android/Main.kt",
            "package app.main\nimport app.service.Greeting\nfun main() { Greeting() }\n",
        ),
        (
            "Sources/Service/Greeting.swift",
            "public struct Greeting { public func message() -> String { return \"hello\" } }\n",
        ),
        (
            "Sources/App/main.swift",
            "import Service\nfunc run() { let value = Greeting() }\n",
        ),
    ]
}

#[test]
fn indexes_all_languages_and_resolves_source_backed_imports() {
    let root = tempfile::tempdir().expect("fixture");
    for (path, content) in language_fixtures() {
        write(root.path(), path, content);
    }
    let snapshot = analyze(root.path(), &AnalysisOptions::default()).expect("analysis");
    assert_eq!(
        snapshot.coverage.languages,
        [
            "go",
            "javascript",
            "kotlin",
            "python",
            "rust",
            "swift",
            "typescript"
        ]
    );
    assert_eq!(snapshot.coverage.analyzed_files, 13);
    assert_eq!(snapshot.coverage.unresolved_imports, 0);
    for (source, target) in [
        ("web/view.tsx", "web/service.ts"),
        ("web/client.js", "web/service.ts"),
        ("src/lib.rs", "src/service.rs"),
        ("python/client.py", "python/service.py"),
        ("cmd/main.go", "server/service.go"),
        ("android/Main.kt", "android/Greeting.kt"),
        ("Sources/App/main.swift", "Sources/Service/Greeting.swift"),
    ] {
        assert!(
            snapshot
                .edges
                .iter()
                .any(|edge| edge.source == format!("file:{source}")
                    && edge.target == format!("file:{target}")
                    && edge.kind == "imports"
                    && edge.confidence == "confirmed"),
            "missing {source} -> {target}"
        );
    }
    for language in &snapshot.coverage.languages {
        assert!(
            snapshot
                .nodes
                .iter()
                .any(|node| node.kind == "symbol" && node.language.as_ref() == Some(language)),
            "no symbols for {language}"
        );
    }
    let greeting = snapshot
        .nodes
        .iter()
        .find(|n| n.name == "greet" && n.path.as_deref() == Some("web/service.ts"))
        .expect("source symbol");
    let reference = greeting.source.as_ref().expect("source reference");
    assert_eq!((reference.start_line, reference.end_line), (1, 1));
    assert_eq!(reference.content_hash.len(), 64);
    let ids: BTreeSet<_> = snapshot.nodes.iter().map(|n| &n.id).collect();
    assert!(
        snapshot
            .edges
            .iter()
            .all(|edge| ids.contains(&edge.source) && ids.contains(&edge.target))
    );
    assert!(
        snapshot
            .edges
            .iter()
            .any(|edge| edge.kind == "references" && edge.confidence == "inferred")
    );
}

#[test]
fn refresh_reuses_unchanged_files_and_invalidates_modified_and_deleted_sources() {
    let root = tempfile::tempdir().expect("fixture");
    let cache = tempfile::tempdir().expect("cache");
    write(root.path(), "a.ts", "export function first() {}\n");
    write(root.path(), "b.ts", "export function second() {}\n");
    let options = AnalysisOptions {
        cache_dir: Some(cache.path().to_owned()),
        ..AnalysisOptions::default()
    };
    let first = analyze(root.path(), &options).expect("first");
    let second = analyze(root.path(), &options).expect("cached");
    assert_eq!(first.source_revision, second.source_revision);
    assert_eq!(second.coverage.reused_files, 2);
    write(root.path(), "a.ts", "export function replacement() {}\n");
    fs::remove_file(root.path().join("b.ts")).expect("delete fixture file");
    let third = analyze(root.path(), &options).expect("refreshed");
    assert_ne!(first.source_revision, third.source_revision);
    assert_eq!(third.coverage.reused_files, 0);
    assert!(third.nodes.iter().any(|n| n.name == "replacement"));
    assert!(
        third
            .nodes
            .iter()
            .all(|n| n.name != "first" && n.path.as_deref() != Some("b.ts"))
    );
    assert_eq!(
        analyze(root.path(), &options)
            .expect("cache updated")
            .coverage
            .reused_files,
        1
    );
}

#[test]
fn scopes_keep_ancestors_and_impact_follows_reverse_dependencies_without_containment() {
    let root = tempfile::tempdir().expect("fixture");
    write(root.path(), "src/core.ts", "export function core() {}\n");
    write(
        root.path(),
        "src/service.ts",
        "import {core} from './core';\nexport function service() { core(); }\n",
    );
    write(
        root.path(),
        "src/app.ts",
        "import {service} from './service';\nservice();\n",
    );
    write(root.path(), "other.ts", "export function other() {}\n");
    let full = analyze(root.path(), &AnalysisOptions::default()).expect("analysis");
    let scoped = scope_snapshot(&full, Some("file:src/core.ts"));
    assert!(lookup(&scoped, "project").is_some());
    assert!(lookup(&scoped, "component:src").is_some());
    assert!(lookup(&scoped, "file:other.ts").is_none());
    assert!(scoped.nodes.iter().any(|n| n.name == "core"));
    assert_eq!(scope_snapshot(&full, Some("missing")).nodes, []);
    let result = impact(&full, &["src\\core.ts".to_owned(), "deleted.ts".to_owned()]);
    assert!(
        result
            .changed_node_ids
            .contains(&"file:src/core.ts".to_owned())
    );
    assert!(
        result
            .affected_node_ids
            .contains(&"file:src/service.ts".to_owned())
    );
    assert!(
        result
            .affected_node_ids
            .contains(&"file:src/app.ts".to_owned())
    );
    assert!(
        !result
            .affected_node_ids
            .contains(&"file:other.ts".to_owned())
    );
    assert!(!result.affected_node_ids.contains(&"project".to_owned()));
    assert_eq!(result.unresolved_paths, ["deleted.ts"]);
}

#[test]
fn honors_ignores_bounds_binary_files_and_unknown_imports() {
    let root = tempfile::tempdir().expect("fixture");
    write(root.path(), ".gitignore", "ignored/\n");
    write(root.path(), "ignored/secret.ts", "function secret() {}\n");
    write(
        root.path(),
        "node_modules/dep/index.js",
        "function dependency() {}\n",
    );
    write(
        root.path(),
        ".repos/vendor/index.js",
        "function dependency() {}\n",
    );
    write(
        root.path(),
        "src/app.ts",
        "import thing from 'unavailable';\n// function imaginary() {}\nfunction real() {}\n",
    );
    write(root.path(), "notes.md", "Some text\n");
    fs::write(root.path().join("binary.ts"), [0xff, 0xfe]).expect("binary fixture");
    let mut phases = Vec::new();
    let snapshot = analyze_with_progress(root.path(), &AnalysisOptions::default(), |progress| {
        phases.push(progress.phase);
    })
    .expect("analysis");
    assert!(
        snapshot
            .nodes
            .iter()
            .all(|n| !matches!(n.name.as_str(), "secret" | "dependency" | "imaginary"))
    );
    assert_eq!(snapshot.coverage.unresolved_imports, 1);
    assert_eq!(snapshot.coverage.skipped_files, 1);
    assert!(
        snapshot
            .nodes
            .iter()
            .any(|n| n.kind == "external" && n.name == "unavailable")
    );
    assert_eq!(phases.first().map(String::as_str), Some("discovering"));
    assert_eq!(phases.last().map(String::as_str), Some("complete"));
    let limited = analyze(
        root.path(),
        &AnalysisOptions {
            max_files: 1,
            ..AnalysisOptions::default()
        },
    )
    .expect("bounded");
    assert!(limited.coverage.limited);
    assert_eq!(limited.coverage.files, 1);
}

#[test]
fn resolves_workspace_packages_aliases_and_does_not_invent_ambiguous_symbols() {
    let root = tempfile::tempdir().expect("fixture");
    write(
        root.path(),
        "tsconfig.json",
        r#"{"compilerOptions":{"baseUrl":".","paths":{"@/*":["src/*"]}}}"#,
    );
    write(
        root.path(),
        "packages/shared/package.json",
        r#"{"name":"@app/shared","source":"src/index.ts"}"#,
    );
    write(
        root.path(),
        "packages/shared/src/index.ts",
        "export function helper() {}\n",
    );
    write(root.path(), "src/local.ts", "export function local() {}\n");
    write(
        root.path(),
        "src/app.ts",
        "import {helper} from '@app/shared';\nimport {local} from '@/local';\nhelper(); local(); unknown();\n",
    );
    write(
        root.path(),
        "packages/shared/src/extra.ts",
        "export function extra() {}\n",
    );
    write(
        root.path(),
        "packages/shared/package.json",
        r#"{"name":"@app/shared","source":"src/index.ts","exports":{"./extra":{"types":"./src/extra.ts","default":"./src/extra.ts"}}}"#,
    );
    write(
        root.path(),
        "apps/web/tsconfig.json",
        "{ // local aliases\n \"compilerOptions\": {\"paths\": {\"~/*\": [\"./src/*\"]}} }",
    );
    write(
        root.path(),
        "apps/web/src/local.ts",
        "export function nested() {}\n",
    );
    write(
        root.path(),
        "apps/web/src/app.ts",
        "import {nested} from '~/local';\nimport {extra} from '@app/shared/extra';\nnested(); extra();\n",
    );
    let snapshot = analyze(root.path(), &AnalysisOptions::default()).expect("analysis");
    for target in ["file:packages/shared/src/index.ts", "file:src/local.ts"] {
        assert!(snapshot.edges.iter().any(|e| e.source == "file:src/app.ts"
            && e.target == target
            && e.confidence == "confirmed"));
    }
    assert!(snapshot.nodes.iter().all(|node| node.name != "unknown"));
    for target in [
        "file:apps/web/src/local.ts",
        "file:packages/shared/src/extra.ts",
    ] {
        assert!(
            snapshot
                .edges
                .iter()
                .any(|edge| edge.source == "file:apps/web/src/app.ts"
                    && edge.target == target
                    && edge.confidence == "confirmed")
        );
    }
    assert_eq!(snapshot.coverage.unresolved_imports, 0);
}

#[cfg(unix)]
#[test]
fn never_follows_source_symlinks() {
    let root = tempfile::tempdir().expect("fixture");
    let outside = tempfile::tempdir().expect("outside");
    write(outside.path(), "secret.ts", "export function secret() {}\n");
    std::os::unix::fs::symlink(outside.path(), root.path().join("linked")).expect("link fixture");
    let snapshot = analyze(root.path(), &AnalysisOptions::default()).expect("analysis");
    assert!(snapshot.nodes.iter().all(|node| node.name != "secret"));
}
