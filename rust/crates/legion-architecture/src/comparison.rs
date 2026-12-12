use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path};

use crate::{
    AnalysisCoverage, AnalysisData, AnalysisOptions, ArchitectureComparison, ArchitectureError,
    ArchitectureImpact, ArchitectureSnapshot, CACHE_VERSION, Cache, analyze_data, build_snapshot,
    git_source::GitSource, hash, impact, parser, resolver, scope_snapshot,
};

pub fn compare(
    root: &Path,
    baseline: &str,
    options: &AnalysisOptions,
) -> Result<ArchitectureComparison, ArchitectureError> {
    let root = root.canonicalize()?;
    let source = GitSource::open(&root, baseline, options)?;
    let current = analyze_data(&root, options, &mut |_| {}, &|| false)?;
    compare_data(&root, source, &current, options)
}

pub fn compare_snapshot(
    root: &Path,
    baseline: &str,
    snapshot: &ArchitectureSnapshot,
    options: &AnalysisOptions,
) -> Result<ArchitectureComparison, ArchitectureError> {
    let root = root.canonicalize()?;
    let source = GitSource::open(&root, baseline, options)?;
    let current = snapshot_data(&root, snapshot, options)?;
    compare_data(&root, source, &current, options)
}

fn snapshot_data(
    root: &Path,
    snapshot: &ArchitectureSnapshot,
    options: &AnalysisOptions,
) -> Result<AnalysisData, ArchitectureError> {
    let root_key = root.to_string_lossy().to_string();
    let cached = options
        .cache_dir
        .as_ref()
        .and_then(|directory| {
            fs::read(directory.join(format!("{}.json", hash(root_key.as_bytes())))).ok()
        })
        .and_then(|bytes| serde_json::from_slice::<Cache>(&bytes).ok())
        .filter(|cache| cache.version == CACHE_VERSION && cache.root == root_key);
    let mut files = BTreeMap::new();
    let mut all_files = BTreeMap::new();
    let mut git_hashes = BTreeMap::new();
    for node in snapshot.nodes.iter().filter(|node| node.kind == "file") {
        let Some(reference) = &node.source else {
            continue;
        };
        if !Path::new(&reference.path)
            .components()
            .all(|part| matches!(part, Component::Normal(_) | Component::CurDir))
        {
            return Err(ArchitectureError::Baseline(
                "Snapshot contains an invalid source path".to_owned(),
            ));
        }
        all_files.insert(reference.path.clone(), reference.content_hash.clone());
        if let Some(cache) = cached
            .as_ref()
            .filter(|cache| cache.all_files.get(&reference.path) == Some(&reference.content_hash))
            && let Some(hashes) = cache.git_hashes.get(&reference.path)
        {
            git_hashes.insert(reference.path.clone(), hashes.clone());
            if let Some(parsed) = cache.files.get(&reference.path) {
                files.insert(reference.path.clone(), parsed.clone());
            }
            continue;
        }
        let path = root.join(&reference.path).canonicalize()?;
        if !path.starts_with(root) || path.metadata()?.len() > options.max_file_bytes {
            return Err(ArchitectureError::Baseline(
                "Snapshot source is outside analysis bounds".to_owned(),
            ));
        }
        let bytes = fs::read(path)?;
        if hash(&bytes) != reference.content_hash {
            return Err(ArchitectureError::Baseline(
                "Current source changed after this snapshot; refresh the architecture map"
                    .to_owned(),
            ));
        }
        git_hashes.insert(reference.path.clone(), crate::git_hashes(&bytes));
        if let Ok(content) = std::str::from_utf8(&bytes)
            && let Ok(parsed) =
                parser::parse(&reference.path, content, reference.content_hash.clone())
        {
            files.insert(reference.path.clone(), parsed);
        }
    }
    Ok(AnalysisData {
        snapshot: snapshot.clone(),
        files,
        all_files,
        git_hashes,
    })
}

fn compare_data(
    root: &Path,
    source: GitSource,
    current: &AnalysisData,
    options: &AnalysisOptions,
) -> Result<ArchitectureComparison, ArchitectureError> {
    let mut files = BTreeMap::new();
    let mut all_files = BTreeMap::new();
    let baseline_paths: BTreeSet<_> = source.files.iter().map(|file| file.path.as_str()).collect();
    let mut sources: BTreeMap<String, Option<String>> = current
        .all_files
        .keys()
        .filter(|path| !baseline_paths.contains(path.as_str()))
        .map(|path| (path.clone(), None))
        .collect();
    for file in &source.files {
        let mut directory = Path::new(&file.path).parent();
        while let Some(dir) = directory {
            for name in [
                "package.json",
                "Cargo.toml",
                "go.mod",
                "Package.swift",
                "tsconfig.json",
            ] {
                let path = dir.join(name).to_string_lossy().replace('\\', "/");
                if !baseline_paths.contains(path.as_str()) {
                    sources.insert(path, None);
                }
            }
            directory = dir.parent();
        }
    }
    let mut coverage = AnalysisCoverage {
        limited: source.limited,
        ..AnalysisCoverage::default()
    };
    let mut reader = source.reader()?;
    for file in &source.files {
        coverage.files += 1;
        if file.size > options.max_file_bytes {
            coverage.skipped_files += 1;
            continue;
        }
        if !resolver_source(&file.path)
            && current
                .git_hashes
                .get(&file.path)
                .is_some_and(|(sha1, sha256)| file.oid == *sha1 || file.oid == *sha256)
            && let Some(digest) = current.all_files.get(&file.path)
        {
            all_files.insert(file.path.clone(), digest.clone());
            if let Some(parsed) = current.files.get(&file.path) {
                files.insert(file.path.clone(), parsed.clone());
                coverage.reused_files += 1;
            }
            continue;
        }
        let bytes = reader.read(file, options.max_file_bytes)?;
        let digest = hash(&bytes);
        all_files.insert(file.path.clone(), digest.clone());
        let content = String::from_utf8(bytes).ok();
        sources.insert(file.path.clone(), content.clone());
        if let Some(parsed) = current
            .files
            .get(&file.path)
            .filter(|parsed| parsed.hash == digest)
        {
            files.insert(file.path.clone(), parsed.clone());
            coverage.reused_files += 1;
        } else if let Some(content) = content
            && parser::language(&file.path).is_some()
            && let Ok(parsed) = parser::parse(&file.path, &content, digest)
        {
            coverage.limited |= parsed.syntax_errors;
            files.insert(file.path.clone(), parsed);
        }
    }
    coverage.analyzed_files = files.len();
    coverage.unsupported_files = all_files
        .keys()
        .filter(|path| parser::language(path).is_none())
        .count();
    coverage.languages = files
        .values()
        .map(|file| file.language.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let revision = hash(&serde_json::to_vec(&all_files).expect("file hashes serialize"));
    let mut baseline = build_snapshot(root, &all_files, &files, revision, coverage);
    resolver::connect_with_sources(root, &files, &mut baseline, &sources);
    let mut comparison = compare_graphs(
        &baseline,
        &current.snapshot,
        &files,
        &current.files,
        options.scope.as_deref(),
    );
    comparison.baseline_revision = source.baseline;
    Ok(comparison)
}

fn resolver_source(path: &str) -> bool {
    matches!(parser::language(path), Some("kotlin" | "go"))
        || matches!(
            Path::new(path).file_name().and_then(|name| name.to_str()),
            Some("package.json" | "Cargo.toml" | "go.mod" | "Package.swift" | "tsconfig.json")
        )
}

fn compare_graphs(
    before: &ArchitectureSnapshot,
    after: &ArchitectureSnapshot,
    before_files: &BTreeMap<String, parser::ParsedFile>,
    after_files: &BTreeMap<String, parser::ParsedFile>,
    scope: Option<&str>,
) -> ArchitectureComparison {
    let before_view = scope_snapshot(before, scope);
    let after_view = scope_snapshot(after, scope);
    let old_nodes: BTreeMap<_, _> = before_view
        .nodes
        .iter()
        .map(|node| (&node.id, node))
        .collect();
    let new_nodes: BTreeMap<_, _> = after_view
        .nodes
        .iter()
        .map(|node| (&node.id, node))
        .collect();
    let old_symbols = symbol_hashes(before_files);
    let new_symbols = symbol_hashes(after_files);
    let added_nodes: Vec<_> = new_nodes
        .iter()
        .filter(|(id, _)| !old_nodes.contains_key(*id))
        .map(|(_, node)| (*node).clone())
        .collect();
    let removed_nodes: Vec<_> = old_nodes
        .iter()
        .filter(|(id, _)| !new_nodes.contains_key(*id))
        .map(|(_, node)| (*node).clone())
        .collect();
    let modified_nodes: Vec<_> = new_nodes
        .iter()
        .filter(|(id, node)| {
            let Some(previous) = old_nodes.get(*id) else {
                return false;
            };
            if node.kind == "symbol" {
                old_symbols.get(id.as_str()) != new_symbols.get(id.as_str())
            } else if node.kind == "file" {
                previous.source.as_ref().map(|source| &source.content_hash)
                    != node.source.as_ref().map(|source| &source.content_hash)
            } else {
                false
            }
        })
        .map(|(_, node)| (*node).clone())
        .collect();
    let old_edges: BTreeMap<_, _> = before_view
        .edges
        .iter()
        .filter(|edge| edge.kind != "contains")
        .map(|edge| (&edge.id, edge))
        .collect();
    let new_edges: BTreeMap<_, _> = after_view
        .edges
        .iter()
        .filter(|edge| edge.kind != "contains")
        .map(|edge| (&edge.id, edge))
        .collect();
    let added_edges = new_edges
        .iter()
        .filter(|(id, _)| !old_edges.contains_key(*id))
        .map(|(_, edge)| (*edge).clone())
        .collect();
    let removed_edges = old_edges
        .iter()
        .filter(|(id, _)| !new_edges.contains_key(*id))
        .map(|(_, edge)| (*edge).clone())
        .collect();
    let modified_edges = new_edges
        .iter()
        .filter(|(id, edge)| {
            old_edges.get(*id).is_some_and(|old| {
                import_hashes(old, before_files) != import_hashes(edge, after_files)
            })
        })
        .map(|(_, edge)| (*edge).clone())
        .collect();
    let paths: Vec<_> = added_nodes
        .iter()
        .chain(&removed_nodes)
        .chain(&modified_nodes)
        .filter(|node| node.kind == "file")
        .filter_map(|node| node.path.clone())
        .collect();
    let impact = combined_impact(before, after, &paths);
    ArchitectureComparison {
        baseline_revision: String::new(),
        source_revision: after.source_revision.clone(),
        added_nodes,
        modified_nodes,
        removed_nodes,
        added_edges,
        modified_edges,
        removed_edges,
        impact,
    }
}

fn symbol_hashes(files: &BTreeMap<String, parser::ParsedFile>) -> BTreeMap<String, String> {
    files
        .iter()
        .flat_map(|(path, file)| {
            file.declarations.iter().map(move |declaration| {
                (
                    format!(
                        "symbol:{path}:{}:{}",
                        declaration.qualified_name, declaration.kind
                    ),
                    declaration.content_hash.clone(),
                )
            })
        })
        .collect()
}

fn import_hashes(
    edge: &crate::ArchitectureEdge,
    files: &BTreeMap<String, parser::ParsedFile>,
) -> Vec<String> {
    if edge.kind != "imports" {
        return Vec::new();
    }
    edge.source_ref
        .as_ref()
        .and_then(|source| files.get(&source.path).map(|file| (source, file)))
        .into_iter()
        .flat_map(|(source, file)| {
            file.imports
                .iter()
                .filter(move |import| {
                    import.start == source.start_line && import.end == source.end_line
                })
                .map(|import| import.content_hash.clone())
        })
        .collect()
}

fn combined_impact(
    before: &ArchitectureSnapshot,
    after: &ArchitectureSnapshot,
    paths: &[String],
) -> ArchitectureImpact {
    let previous = impact(before, paths);
    let current = impact(after, paths);
    let changed: BTreeSet<_> = previous
        .changed_node_ids
        .into_iter()
        .chain(current.changed_node_ids)
        .collect();
    let affected = previous
        .affected_node_ids
        .into_iter()
        .chain(current.affected_node_ids)
        .filter(|id| !changed.contains(id))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let unresolved: BTreeSet<_> = previous.unresolved_paths.into_iter().collect();
    ArchitectureImpact {
        source_revision: after.source_revision.clone(),
        changed_node_ids: changed.into_iter().collect(),
        affected_node_ids: affected,
        unresolved_paths: current
            .unresolved_paths
            .into_iter()
            .filter(|path| unresolved.contains(path))
            .collect(),
    }
}
