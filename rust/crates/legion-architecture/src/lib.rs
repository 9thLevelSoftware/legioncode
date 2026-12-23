#![forbid(unsafe_code)]

mod comparison;
mod discovery;
mod git_source;
mod model;
mod parser;
mod resolver;

pub use comparison::{compare, compare_snapshot};
pub use model::*;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use parser::ParsedFile;

const VERSION: u32 = 1;
const CACHE_VERSION: u32 = 3;

#[derive(Debug, thiserror::Error)]
pub enum ArchitectureError {
    #[error("Architecture source is unavailable: {0}")]
    Source(#[from] std::io::Error),
    #[error("Architecture source must be a directory")]
    NotDirectory,
    #[error("Architecture baseline is unavailable: {0}")]
    Baseline(String),
    #[error("Architecture analysis was cancelled")]
    Cancelled,
}

#[derive(Serialize, Deserialize)]
struct Cache {
    version: u32,
    root: String,
    files: BTreeMap<String, ParsedFile>,
    all_files: BTreeMap<String, String>,
    git_hashes: BTreeMap<String, (String, String)>,
}

pub fn analyze(
    root: &Path,
    options: &AnalysisOptions,
) -> Result<ArchitectureSnapshot, ArchitectureError> {
    analyze_with_progress(root, options, |_| {})
}

pub fn analyze_with_progress(
    root: &Path,
    options: &AnalysisOptions,
    mut progress: impl FnMut(AnalysisProgress),
) -> Result<ArchitectureSnapshot, ArchitectureError> {
    let data = analyze_data(root, options, &mut progress, &|| false)?;
    Ok(scope_snapshot(&data.snapshot, options.scope.as_deref()))
}

pub fn analyze_with_cancellation(
    root: &Path,
    options: &AnalysisOptions,
    cancelled: &dyn Fn() -> bool,
) -> Result<ArchitectureSnapshot, ArchitectureError> {
    let data = analyze_data(root, options, &mut |_| {}, cancelled)?;
    Ok(scope_snapshot(&data.snapshot, options.scope.as_deref()))
}

/// Changes when a file the analysis covers is added, removed or written. A write that keeps both
/// the size and the modification time goes unnoticed.
pub fn source_fingerprint(
    root: &Path,
    options: &AnalysisOptions,
) -> Result<String, ArchitectureError> {
    Ok(discovery::fingerprint(&root.canonicalize()?, options))
}

struct AnalysisData {
    snapshot: ArchitectureSnapshot,
    files: BTreeMap<String, ParsedFile>,
    all_files: BTreeMap<String, String>,
    git_hashes: BTreeMap<String, (String, String)>,
}

fn analyze_data(
    root: &Path,
    options: &AnalysisOptions,
    progress: &mut impl FnMut(AnalysisProgress),
    cancelled: &dyn Fn() -> bool,
) -> Result<AnalysisData, ArchitectureError> {
    if cancelled() {
        return Err(ArchitectureError::Cancelled);
    }
    let root = root.canonicalize()?;
    if !root.is_dir() {
        return Err(ArchitectureError::NotDirectory);
    }
    let root_key = root.to_string_lossy().to_string();
    let cache_path = options
        .cache_dir
        .as_ref()
        .map(|cache| cache.join(format!("{}.json", hash(root_key.as_bytes()))));
    let previous = cache_path
        .as_ref()
        .and_then(|path| fs::read(path).ok())
        .and_then(|bytes| serde_json::from_slice::<Cache>(&bytes).ok())
        .filter(|cache| cache.version == CACHE_VERSION && cache.root == root_key);
    let discovery::DiscoveredFiles {
        coverage,
        files,
        all_files,
        git_hashes,
    } = discovery::discover(&root, options, previous.as_ref(), progress, cancelled);
    if cancelled() {
        return Err(ArchitectureError::Cancelled);
    }
    let source_revision = hash(&serde_json::to_vec(&all_files).expect("file hashes serialize"));
    progress(AnalysisProgress {
        phase: "resolving".to_owned(),
        completed: 0,
        total: files.len(),
    });
    let mut snapshot = build_snapshot(&root, &all_files, &files, source_revision, coverage);
    resolver::connect(&root, &files, &mut snapshot);
    if cancelled() {
        return Err(ArchitectureError::Cancelled);
    }
    if let Some(path) = cache_path {
        // Cache files are disposable; cache write failures must not hide a valid analysis.
        #[derive(Serialize)]
        struct CacheView<'a> {
            version: u32,
            root: &'a str,
            files: &'a BTreeMap<String, ParsedFile>,
            all_files: &'a BTreeMap<String, String>,
            git_hashes: &'a BTreeMap<String, (String, String)>,
        }
        let cache = CacheView {
            version: CACHE_VERSION,
            root: &root_key,
            files: &files,
            all_files: &all_files,
            git_hashes: &git_hashes,
        };
        if let Some(parent) = path.parent()
            && fs::create_dir_all(parent).is_ok()
            && let Ok(bytes) = serde_json::to_vec(&cache)
        {
            let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
            if fs::write(&temporary, bytes).is_ok() {
                let _ = fs::rename(temporary, path);
            }
        }
    }
    progress(AnalysisProgress {
        phase: "complete".to_owned(),
        completed: snapshot.coverage.analyzed_files,
        total: snapshot.coverage.files,
    });
    snapshot.nodes.sort_by(|a, b| a.id.cmp(&b.id));
    snapshot.edges.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(AnalysisData {
        snapshot,
        files,
        all_files,
        git_hashes,
    })
}

fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn git_hashes(bytes: &[u8]) -> (String, String) {
    let header = format!("blob {}\0", bytes.len());
    let mut sha1 = sha1::Sha1::new();
    sha1.update(header.as_bytes());
    sha1.update(bytes);
    let mut sha256 = Sha256::new();
    sha256.update(header.as_bytes());
    sha256.update(bytes);
    (
        format!("{:x}", sha1.finalize()),
        format!("{:x}", sha256.finalize()),
    )
}

fn build_snapshot(
    root: &Path,
    all_files: &BTreeMap<String, String>,
    files: &BTreeMap<String, ParsedFile>,
    source_revision: String,
    coverage: AnalysisCoverage,
) -> ArchitectureSnapshot {
    let mut snapshot = empty_snapshot(root, all_files, source_revision, coverage);
    let mut directories = BTreeSet::new();
    let mut symbol_ids = BTreeSet::new();
    for (path, digest) in all_files {
        let mut parent = Path::new(path).parent();
        while let Some(directory) = parent.filter(|p| !p.as_os_str().is_empty()) {
            directories.insert(directory.to_string_lossy().replace('\\', "/"));
            parent = directory.parent();
        }
        let parsed = files.get(path);
        let node = ArchitectureNode {
            id: format!("file:{path}"),
            parent_id: Some(parent_id(path)),
            kind: "file".to_owned(),
            name: Path::new(path)
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string(),
            path: Some(path.clone()),
            language: parsed.map(|p| p.language.clone()),
            symbol_kind: None,
            source: Some(SourceReference {
                path: path.clone(),
                start_line: 1,
                end_line: parsed.map_or(1, |p| p.lines),
                content_hash: digest.clone(),
            }),
            expandable: parsed.is_some_and(|p| !p.declarations.is_empty()),
        };
        containment(&node, &mut snapshot.edges);
        snapshot.nodes.push(node);
        if let Some(parsed) = parsed {
            for declaration in &parsed.declarations {
                let id = format!(
                    "symbol:{path}:{}:{}",
                    declaration.qualified_name, declaration.kind
                );
                if !symbol_ids.insert(id.clone()) {
                    continue;
                }
                let node = ArchitectureNode {
                    id,
                    parent_id: Some(format!("file:{path}")),
                    kind: "symbol".to_owned(),
                    name: declaration.name.clone(),
                    path: Some(path.clone()),
                    language: Some(parsed.language.clone()),
                    symbol_kind: Some(declaration.kind.clone()),
                    source: Some(SourceReference {
                        path: path.clone(),
                        start_line: declaration.start,
                        end_line: declaration.end,
                        content_hash: digest.clone(),
                    }),
                    expandable: false,
                };
                containment(&node, &mut snapshot.edges);
                snapshot.nodes.push(node);
            }
        }
    }
    for path in directories {
        let node = ArchitectureNode {
            id: format!("component:{path}"),
            parent_id: Some(parent_id(&path)),
            kind: "component".to_owned(),
            name: Path::new(&path)
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string(),
            path: Some(path),
            language: None,
            symbol_kind: None,
            source: None,
            expandable: true,
        };
        containment(&node, &mut snapshot.edges);
        snapshot.nodes.push(node);
    }
    snapshot
}

fn empty_snapshot(
    root: &Path,
    all_files: &BTreeMap<String, String>,
    source_revision: String,
    coverage: AnalysisCoverage,
) -> ArchitectureSnapshot {
    ArchitectureSnapshot {
        version: VERSION,
        source_revision,
        coverage,
        edges: Vec::new(),
        nodes: vec![ArchitectureNode {
            id: "project".to_owned(),
            parent_id: None,
            kind: "project".to_owned(),
            name: root
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string(),
            path: None,
            language: None,
            symbol_kind: None,
            source: None,
            expandable: !all_files.is_empty(),
        }],
    }
}

fn parent_id(path: &str) -> String {
    Path::new(path)
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map_or_else(
            || "project".to_owned(),
            |p| format!("component:{}", p.to_string_lossy().replace('\\', "/")),
        )
}

fn containment(node: &ArchitectureNode, edges: &mut Vec<ArchitectureEdge>) {
    if let Some(parent) = &node.parent_id {
        edges.push(edge(
            parent,
            &node.id,
            "contains",
            "confirmed",
            "filesystem",
            None,
        ));
    }
}

pub(crate) fn edge(
    source: &str,
    target: &str,
    kind: &str,
    confidence: &str,
    provenance: &str,
    source_ref: Option<SourceReference>,
) -> ArchitectureEdge {
    ArchitectureEdge {
        id: format!("{kind}:{source}:{target}"),
        source: source.to_owned(),
        target: target.to_owned(),
        kind: kind.to_owned(),
        confidence: confidence.to_owned(),
        provenance: provenance.to_owned(),
        source_ref,
    }
}

pub fn lookup(snapshot: &ArchitectureSnapshot, node_id: &str) -> Option<ArchitectureNode> {
    snapshot
        .nodes
        .iter()
        .find(|node| node.id == node_id)
        .cloned()
}

pub fn scope_snapshot(
    snapshot: &ArchitectureSnapshot,
    scope: Option<&str>,
) -> ArchitectureSnapshot {
    let Some(scope) = scope.filter(|s| !s.is_empty()) else {
        return snapshot.clone();
    };
    let selected = snapshot
        .nodes
        .iter()
        .find(|n| n.id == scope || n.path.as_deref() == Some(scope));
    let Some(selected) = selected else {
        return ArchitectureSnapshot {
            nodes: Vec::new(),
            edges: Vec::new(),
            ..snapshot.clone()
        };
    };
    let mut ids = BTreeSet::from([selected.id.clone()]);
    loop {
        let children: Vec<_> = snapshot
            .nodes
            .iter()
            .filter(|node| {
                node.parent_id.as_ref().is_some_and(|id| ids.contains(id))
                    && !ids.contains(&node.id)
            })
            .map(|n| n.id.clone())
            .collect();
        if children.is_empty() {
            break;
        }
        ids.extend(children);
    }
    let mut parent = selected.parent_id.clone();
    while let Some(id) = parent {
        ids.insert(id.clone());
        parent = snapshot
            .nodes
            .iter()
            .find(|n| n.id == id)
            .and_then(|n| n.parent_id.clone());
    }
    ArchitectureSnapshot {
        nodes: snapshot
            .nodes
            .iter()
            .filter(|n| ids.contains(&n.id))
            .cloned()
            .collect(),
        edges: snapshot
            .edges
            .iter()
            .filter(|e| ids.contains(&e.source) && ids.contains(&e.target))
            .cloned()
            .collect(),
        ..snapshot.clone()
    }
}

pub fn impact(snapshot: &ArchitectureSnapshot, changed_paths: &[String]) -> ArchitectureImpact {
    let changed_paths: BTreeSet<_> = changed_paths
        .iter()
        .map(|p| p.replace('\\', "/").trim_start_matches("./").to_owned())
        .collect();
    let mut changed = BTreeSet::new();
    let mut unresolved = changed_paths.clone();
    for node in &snapshot.nodes {
        if node
            .path
            .as_ref()
            .is_some_and(|path| changed_paths.contains(path))
        {
            changed.insert(node.id.clone());
            if let Some(path) = &node.path {
                unresolved.remove(path);
            }
        }
    }
    let mut affected = changed.clone();
    loop {
        let mut additions = BTreeSet::new();
        for edge in &snapshot.edges {
            if edge.kind != "contains"
                && edge.confidence != "unresolved"
                && affected.contains(&edge.target)
                && !affected.contains(&edge.source)
            {
                additions.insert(edge.source.clone());
            }
        }
        if additions.is_empty() {
            break;
        }
        affected.extend(additions);
    }
    affected.retain(|id| !changed.contains(id));
    ArchitectureImpact {
        source_revision: snapshot.source_revision.clone(),
        changed_node_ids: changed.into_iter().collect(),
        affected_node_ids: affected.into_iter().collect(),
        unresolved_paths: unresolved.into_iter().collect(),
    }
}

#[cfg(test)]
mod cancellation_tests {
    use super::*;
    #[test]
    fn cancelled_analysis_never_publishes_partial_results() -> Result<(), Box<dyn std::error::Error>>
    {
        let temporary = tempfile::tempdir()?;
        fs::write(temporary.path().join("input.ts"), "export const value = 1;")?;
        let options = AnalysisOptions {
            cache_dir: Some(temporary.path().join("cache")),
            ..Default::default()
        };
        let checkpoints = std::cell::Cell::new(0usize);
        let cancelled = analyze_with_cancellation(temporary.path(), &options, &|| {
            checkpoints.set(checkpoints.get() + 1);
            checkpoints.get() > 2
        });
        assert!(matches!(cancelled, Err(ArchitectureError::Cancelled)));
        assert!(!options.cache_dir.as_ref().ok_or("cache")?.exists());
        assert_eq!(
            analyze(temporary.path(), &options)?.coverage.analyzed_files,
            1
        );
        Ok(())
    }
}
