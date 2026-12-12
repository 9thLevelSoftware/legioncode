use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;

use crate::{ArchitectureNode, ArchitectureSnapshot, SourceReference, edge, parser::ParsedFile};

pub(crate) fn connect(
    root: &Path,
    files: &BTreeMap<String, ParsedFile>,
    snapshot: &mut ArchitectureSnapshot,
) {
    connect_with_sources(root, files, snapshot, &BTreeMap::new());
}

pub(crate) fn connect_with_sources(
    root: &Path,
    files: &BTreeMap<String, ParsedFile>,
    snapshot: &mut ArchitectureSnapshot,
    sources: &BTreeMap<String, Option<String>>,
) {
    let modules = module_names(root, files, sources);
    let aliases = typescript_aliases(root, files, sources);
    let mut imports = BTreeMap::<String, Vec<String>>::new();
    let mut external_ids = BTreeSet::new();
    for (path, file) in files {
        for import in &file.imports {
            if matches!(file.language.as_str(), "go" | "swift")
                && let Some(targets) = modules
                    .get(&import.specifier)
                    .filter(|targets| !targets.is_empty())
            {
                for target in targets {
                    imports
                        .entry(path.clone())
                        .or_default()
                        .push(target.clone());
                    snapshot.edges.push(edge(
                        &format!("file:{path}"),
                        &format!("file:{target}"),
                        "imports",
                        "confirmed",
                        "static-module-import",
                        Some(SourceReference {
                            path: path.clone(),
                            start_line: import.start,
                            end_line: import.end,
                            content_hash: file.hash.clone(),
                        }),
                    ));
                }
                continue;
            }
            let resolved = resolve(
                path,
                &import.specifier,
                &file.language,
                files,
                &modules,
                &aliases,
            );
            let (target, confidence) = if let Some(target) = resolved {
                imports
                    .entry(path.clone())
                    .or_default()
                    .push(target.clone());
                (format!("file:{target}"), "confirmed")
            } else {
                snapshot.coverage.unresolved_imports += 1;
                let id = format!("external:{}:{}", file.language, import.specifier);
                if external_ids.insert(id.clone()) {
                    snapshot.nodes.push(ArchitectureNode {
                        id: id.clone(),
                        parent_id: None,
                        kind: "external".to_owned(),
                        name: import.specifier.clone(),
                        path: None,
                        language: Some(file.language.clone()),
                        symbol_kind: None,
                        source: None,
                        expandable: false,
                    });
                }
                (id, "unresolved")
            };
            snapshot.edges.push(edge(
                &format!("file:{path}"),
                &target,
                "imports",
                confidence,
                "static-import",
                Some(SourceReference {
                    path: path.clone(),
                    start_line: import.start,
                    end_line: import.end,
                    content_hash: file.hash.clone(),
                }),
            ));
        }
    }
    connect_calls(files, &imports, snapshot);
    snapshot.edges.sort_by(|a, b| a.id.cmp(&b.id));
    snapshot.edges.dedup_by(|a, b| a.id == b.id);
}

fn connect_calls(
    files: &BTreeMap<String, ParsedFile>,
    imports: &BTreeMap<String, Vec<String>>,
    snapshot: &mut ArchitectureSnapshot,
) {
    let mut symbols_by_name = BTreeMap::<&str, Vec<&ArchitectureNode>>::new();
    for node in snapshot.nodes.iter().filter(|node| node.kind == "symbol") {
        symbols_by_name.entry(&node.name).or_default().push(node);
    }
    for (path, file) in files {
        let mut search_paths = BTreeSet::from([path.as_str()]);
        search_paths.extend(imports.get(path).into_iter().flatten().map(String::as_str));
        for call in &file.calls {
            let call_name = call.name.rsplit(['.', ':']).next().unwrap_or(&call.name);
            let candidates: Vec<_> = symbols_by_name
                .get(call_name)
                .into_iter()
                .flatten()
                .filter(|node| {
                    node.path
                        .as_deref()
                        .is_some_and(|path| search_paths.contains(path))
                })
                .collect();
            if candidates.len() != 1 {
                continue;
            }
            let target = candidates[0].id.clone();
            let owner = file
                .declarations
                .iter()
                .filter(|d| d.start <= call.start && d.end >= call.end)
                .min_by_key(|d| d.end - d.start);
            let source = owner.map_or_else(
                || format!("file:{path}"),
                |d| format!("symbol:{path}:{}:{}", d.qualified_name, d.kind),
            );
            if source == target {
                continue;
            }
            snapshot.edges.push(edge(
                &source,
                &target,
                "references",
                "inferred",
                "static-call-name",
                Some(SourceReference {
                    path: path.clone(),
                    start_line: call.start,
                    end_line: call.end,
                    content_hash: file.hash.clone(),
                }),
            ));
        }
    }
}

fn normalize(path: &str) -> Option<String> {
    let mut normalized = PathBuf::new();
    for component in Path::new(path).components() {
        match component {
            Component::Normal(part) => normalized.push(part),
            Component::CurDir => {}
            Component::ParentDir if normalized.pop() => {}
            _ => return None,
        }
    }
    Some(normalized.to_string_lossy().replace('\\', "/"))
}

fn probe(path: &str, files: &BTreeMap<String, ParsedFile>) -> Option<String> {
    let path = normalize(path)?;
    if files.contains_key(&path) {
        return Some(path);
    }
    let stem = path
        .strip_suffix(".js")
        .or_else(|| path.strip_suffix(".mjs"))
        .or_else(|| path.strip_suffix(".cjs"))
        .unwrap_or(&path);
    let mut candidates = Vec::new();
    for extension in [
        "ts", "tsx", "js", "jsx", "mts", "cts", "rs", "py", "pyi", "go", "kt", "swift",
    ] {
        for candidate in [
            format!("{stem}.{extension}"),
            format!("{path}/index.{extension}"),
            format!("{path}/mod.{extension}"),
        ] {
            if files.contains_key(&candidate) {
                candidates.push(candidate);
            }
        }
    }
    if files.contains_key(&format!("{path}/__init__.py")) {
        candidates.push(format!("{path}/__init__.py"));
    }
    candidates.sort();
    candidates.dedup();
    if candidates.len() == 1 {
        candidates.pop()
    } else {
        None
    }
}

fn resolve(
    path: &str,
    specifier: &str,
    language: &str,
    files: &BTreeMap<String, ParsedFile>,
    modules: &BTreeMap<String, Vec<String>>,
    aliases: &[(String, String, String, bool)],
) -> Option<String> {
    let directory = Path::new(path)
        .parent()
        .unwrap_or(Path::new(""))
        .to_string_lossy()
        .replace('\\', "/");
    match language {
        "typescript" | "javascript" => {
            if specifier.starts_with('.') {
                return probe(
                    &Path::new(&directory).join(specifier).to_string_lossy(),
                    files,
                );
            }
            for (scope, prefix, target, exact) in aliases {
                if !scope.is_empty() && !path.starts_with(&format!("{scope}/")) {
                    continue;
                }
                if *exact && specifier != prefix {
                    continue;
                }
                if let Some(suffix) = specifier.strip_prefix(prefix)
                    && let Some(found) = probe(&format!("{target}{suffix}"), files)
                {
                    return Some(found);
                }
            }
            unique(modules.get(specifier))
        }
        "python" => {
            if specifier.starts_with('.') {
                let dots = specifier.chars().take_while(|c| *c == '.').count();
                let prefix = format!(
                    "{directory}/{}{}",
                    "../".repeat(dots.saturating_sub(1)),
                    specifier[dots..].replace('.', "/")
                );
                return probe(&prefix, files);
            }
            let module = specifier.replace('.', "/");
            probe(&module, files).or_else(|| probe(&format!("src/{module}"), files))
        }
        "rust" => {
            let mut parts: Vec<_> = specifier.split("::").filter(|part| *part != "*").collect();
            let prefix = if parts.first() == Some(&"crate") {
                parts.remove(0);
                crate_source_root(path)
            } else if parts.first() == Some(&"self") {
                parts.remove(0);
                rust_module_directory(path)
            } else if parts.first() == Some(&"super") {
                let mut prefix = PathBuf::from(rust_module_directory(path));
                while parts.first() == Some(&"super") {
                    parts.remove(0);
                    prefix.pop();
                }
                prefix.to_string_lossy().replace('\\', "/")
            } else {
                rust_module_directory(path)
            };
            while !parts.is_empty() {
                if let Some(found) = probe(&format!("{prefix}/{}", parts.join("/")), files) {
                    return Some(found);
                }
                parts.pop();
            }
            unique(modules.get(specifier.split("::").next().unwrap_or(specifier)))
        }
        "go" | "swift" | "kotlin" => unique(modules.get(specifier)).or_else(|| {
            if language == "kotlin" {
                let package = specifier
                    .rsplit_once('.')
                    .map_or(specifier, |(package, _)| package);
                unique(modules.get(package))
            } else {
                None
            }
        }),
        _ => None,
    }
}

fn unique(paths: Option<&Vec<String>>) -> Option<String> {
    paths
        .filter(|p| p.len() == 1)
        .and_then(|p| p.first())
        .cloned()
}

fn crate_source_root(path: &str) -> String {
    path.rsplit_once("/src/")
        .map_or_else(|| "src".to_owned(), |(prefix, _)| format!("{prefix}/src"))
}

fn rust_module_directory(path: &str) -> String {
    let p = Path::new(path);
    let parent = p.parent().unwrap_or(Path::new(""));
    if matches!(
        p.file_name().and_then(|n| n.to_str()),
        Some("lib.rs" | "main.rs" | "mod.rs")
    ) {
        parent.to_string_lossy().replace('\\', "/")
    } else {
        p.with_extension("").to_string_lossy().replace('\\', "/")
    }
}

fn module_names(
    root: &Path,
    files: &BTreeMap<String, ParsedFile>,
    sources: &BTreeMap<String, Option<String>>,
) -> BTreeMap<String, Vec<String>> {
    let mut modules = BTreeMap::<String, Vec<String>>::new();
    let mut manifests = BTreeMap::<PathBuf, Option<(String, String)>>::new();
    let mut exported_packages = BTreeSet::new();
    let package_pattern =
        Regex::new(r"(?m)^\s*package\s+([\w.]+)").expect("valid package expression");
    for (path, file) in files {
        if file.language == "swift" {
            let segments: Vec<_> = path.split('/').collect();
            if let Some(position) = segments
                .iter()
                .position(|segment| matches!(*segment, "Sources" | "Tests"))
                && let Some(module) = segments.get(position + 1)
            {
                modules
                    .entry((*module).to_owned())
                    .or_default()
                    .push(path.clone());
            }
        }
        if matches!(file.language.as_str(), "kotlin" | "go")
            && let Ok(content) = read_source(root, Path::new(path), sources)
            && let Some(package) = package_pattern.captures(&content)
        {
            modules
                .entry(package[1].to_owned())
                .or_default()
                .push(path.clone());
            for declaration in &file.declarations {
                modules
                    .entry(format!("{}.{}", &package[1], declaration.name))
                    .or_default()
                    .push(path.clone());
            }
        }
        let mut directory = Path::new(path).parent();
        while let Some(dir) = directory {
            let entry = manifests.entry(dir.to_owned()).or_insert_with(|| {
                ["package.json", "Cargo.toml", "go.mod", "Package.swift"]
                    .into_iter()
                    .find_map(|manifest| {
                        read_source(root, &dir.join(manifest), sources)
                            .ok()
                            .map(|content| (manifest.to_owned(), content))
                    })
            });
            if let Some((manifest, content)) = entry
                && let Some(name) = manifest_name(manifest, content)
            {
                if manifest == "go.mod" {
                    let relative = Path::new(path)
                        .parent()
                        .and_then(|p| p.strip_prefix(dir).ok())
                        .unwrap_or(Path::new(""));
                    let key = if relative.as_os_str().is_empty() {
                        name
                    } else {
                        format!("{name}/{}", relative.to_string_lossy().replace('\\', "/"))
                    };
                    modules.entry(key).or_default().push(path.clone());
                } else if exported_packages.insert(dir.to_owned()) {
                    if let Some(entry) = manifest_entry(manifest, content, dir, path, files) {
                        modules.entry(name.clone()).or_default().push(entry);
                    }
                    if manifest == "package.json" {
                        package_exports(content, dir, &name, files, &mut modules);
                    }
                }
            }
            directory = dir.parent();
        }
    }
    for entries in modules.values_mut() {
        entries.sort();
        entries.dedup();
    }
    modules
}

fn manifest_name(manifest: &str, content: &str) -> Option<String> {
    if manifest == "package.json" {
        serde_json::from_str::<serde_json::Value>(content)
            .ok()
            .and_then(|v| v["name"].as_str().map(str::to_owned))
    } else if manifest == "go.mod" {
        content
            .lines()
            .find_map(|line| line.strip_prefix("module ").map(|s| s.trim().to_owned()))
    } else {
        static NAME: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r#"(?:name\s*[:=]\s*)["']([^"']+)["']"#).expect("valid name expression")
        });
        NAME.captures(content).map(|c| c[1].to_owned())
    }
}

fn manifest_entry(
    manifest: &str,
    content: &str,
    dir: &Path,
    path: &str,
    files: &BTreeMap<String, ParsedFile>,
) -> Option<String> {
    if manifest == "package.json" {
        serde_json::from_str::<serde_json::Value>(content)
            .ok()
            .and_then(|v| {
                ["source", "module", "main"]
                    .into_iter()
                    .find_map(|key| v[key].as_str().map(str::to_owned))
            })
            .and_then(|entry| probe(&dir.join(entry).to_string_lossy(), files))
            .or_else(|| probe(&dir.join("src/index").to_string_lossy(), files))
            .or_else(|| probe(&dir.join("index").to_string_lossy(), files))
    } else if manifest == "Cargo.toml" {
        probe(&dir.join("src/lib").to_string_lossy(), files)
    } else {
        Some(path.to_owned())
    }
}

fn export_target(value: &serde_json::Value) -> Option<&str> {
    value.as_str().or_else(|| {
        ["source", "import", "default", "types"]
            .into_iter()
            .find_map(|key| value.get(key).and_then(export_target))
    })
}

fn package_exports(
    content: &str,
    dir: &Path,
    name: &str,
    files: &BTreeMap<String, ParsedFile>,
    modules: &mut BTreeMap<String, Vec<String>>,
) {
    let Ok(package) = serde_json::from_str::<serde_json::Value>(content) else {
        return;
    };
    let Some(exports) = package.get("exports") else {
        return;
    };
    if let Some(target) = export_target(exports)
        && let Some(path) = probe(&dir.join(target).to_string_lossy(), files)
    {
        modules.entry(name.to_owned()).or_default().push(path);
    }
    if let Some(exports) = exports.as_object() {
        for (key, value) in exports {
            if !key.starts_with('.') || key.contains('*') {
                continue;
            }
            if let Some(target) = export_target(value)
                && let Some(path) = probe(&dir.join(target).to_string_lossy(), files)
            {
                let specifier = if key == "." {
                    name.to_owned()
                } else {
                    format!("{name}/{}", key.trim_start_matches("./"))
                };
                modules.entry(specifier).or_default().push(path);
            }
        }
    }
}

fn typescript_aliases(
    root: &Path,
    files: &BTreeMap<String, ParsedFile>,
    sources: &BTreeMap<String, Option<String>>,
) -> Vec<(String, String, String, bool)> {
    let mut result = Vec::new();
    let mut directories = BTreeSet::new();
    for (path, file) in files {
        if !matches!(file.language.as_str(), "typescript" | "javascript") {
            continue;
        }
        let mut parent = Path::new(path).parent();
        while let Some(directory) = parent {
            directories.insert(directory.to_owned());
            parent = directory.parent();
        }
    }
    let paths_pattern = Regex::new(r#""paths"\s*:\s*\{([^}]+)\}"#).expect("valid paths expression");
    let alias_pattern =
        Regex::new(r#""([^"\n]+)"\s*:\s*\[\s*"([^"\n]+)""#).expect("valid alias expression");
    let base_pattern = Regex::new(r#""baseUrl"\s*:\s*"([^"\n]+)""#).expect("valid base expression");
    for directory in directories {
        let Ok(content) = read_source(root, &directory.join("tsconfig.json"), sources) else {
            continue;
        };
        let base = base_pattern
            .captures(&content)
            .map(|c| c[1].to_owned())
            .unwrap_or_default();
        let Some(paths) = paths_pattern.captures(&content) else {
            continue;
        };
        for captures in alias_pattern.captures_iter(&paths[1]) {
            let wildcard = captures[1].ends_with('*') && captures[2].ends_with('*');
            if captures[1].contains('*') && !wildcard {
                continue;
            }
            let prefix = captures[1].trim_end_matches('*').to_owned();
            let target = directory
                .join(&base)
                .join(captures[2].trim_end_matches('*'))
                .to_string_lossy()
                .replace('\\', "/");
            result.push((
                directory.to_string_lossy().replace('\\', "/"),
                prefix,
                target,
                !wildcard,
            ));
        }
    }
    result.sort_by_key(|(scope, prefix, _, _)| {
        (
            std::cmp::Reverse(scope.len()),
            std::cmp::Reverse(prefix.len()),
        )
    });
    result
}

fn read_source(
    root: &Path,
    path: &Path,
    sources: &BTreeMap<String, Option<String>>,
) -> std::io::Result<String> {
    let key = path.to_string_lossy().replace('\\', "/");
    if let Some(source) = sources.get(&key) {
        return source
            .clone()
            .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound));
    }
    std::fs::read_to_string(root.join(path))
}
