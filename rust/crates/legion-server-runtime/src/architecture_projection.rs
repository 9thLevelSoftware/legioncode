use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use legion_architecture::{ArchitectureNode, ArchitectureSnapshot};

use crate::architecture_service::{ArchitectureImportsResult, ArchitectureRequestError};

const MAX_EDGES: usize = 2_000;

pub(crate) fn node_imports(
    snapshot: &ArchitectureSnapshot,
    node_id: &str,
) -> ArchitectureImportsResult {
    let folder = node_id.strip_prefix("component:");
    let inside = |id: &str| {
        id == node_id
            || folder.is_some_and(|folder| {
                id.strip_prefix("file:")
                    .and_then(|path| path.strip_prefix(folder))
                    .is_some_and(|rest| rest.starts_with('/'))
            })
    };
    let mut edges: Vec<_> = snapshot
        .edges
        .iter()
        .filter(|edge| {
            edge.kind == "imports"
                && edge.confidence != "unresolved"
                && inside(&edge.source) != inside(&edge.target)
        })
        .take(MAX_EDGES + 1)
        .cloned()
        .collect();
    let limited = edges.len() > MAX_EDGES;
    edges.truncate(MAX_EDGES);
    ArchitectureImportsResult { edges, limited }
}

pub(crate) struct FolderPage {
    /// The folder or file, the cells above it, and one page of what it directly holds.
    pub snapshot: ArchitectureSnapshot,
    /// Files at any depth, by the id of the folder that holds them.
    pub file_counts: BTreeMap<String, usize>,
    /// Children after this page.
    pub remaining: usize,
}

const FOLDER_PAGE: usize = 500;

/// Digit runs compare as numbers and letters ignore case, as the map sorts each page.
fn name_order(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a, b);
    let digits = |text: &str| text.bytes().take_while(u8::is_ascii_digit).count();
    loop {
        let runs = (digits(a), digits(b));
        if runs.0 > 0 && runs.1 > 0 {
            let (left, right) = (
                a[..runs.0].trim_start_matches('0'),
                b[..runs.1].trim_start_matches('0'),
            );
            let order = left.len().cmp(&right.len()).then(left.cmp(right));
            if order.is_ne() {
                return order;
            }
            (a, b) = (&a[runs.0..], &b[runs.1..]);
            continue;
        }
        let (mut left, mut right) = (a.chars(), b.chars());
        match (left.next(), right.next()) {
            (Some(x), Some(y)) => {
                let order = x.to_lowercase().cmp(y.to_lowercase());
                if order.is_ne() {
                    return order;
                }
            }
            (x, y) => return x.cmp(&y),
        }
        (a, b) = (left.as_str(), right.as_str());
    }
}

/// Folders, then files by name, then a file's symbols from top to bottom.
fn display_order(a: &ArchitectureNode, b: &ArchitectureNode) -> Ordering {
    let line = |node: &ArchitectureNode| match (&node.source, node.kind.as_str()) {
        (Some(source), "symbol") => source.start_line,
        _ => 0,
    };
    (a.kind != "component", line(a))
        .cmp(&(b.kind != "component", line(b)))
        .then_with(|| name_order(&a.name, &b.name))
        .then_with(|| a.id.cmp(&b.id))
}

pub(crate) fn folder_page(
    snapshot: &ArchitectureSnapshot,
    scope: Option<&str>,
    offset: usize,
) -> Result<FolderPage, ArchitectureRequestError> {
    // The scanner sorts nodes by id.
    let find = |id: &str| {
        let index = snapshot
            .nodes
            .binary_search_by(|node| node.id.as_str().cmp(id));
        index.ok().map(|index| &snapshot.nodes[index])
    };
    let root = match scope {
        None => find("project"),
        Some(path) => find(&format!("component:{path}")).or_else(|| find(&format!("file:{path}"))),
    }
    .ok_or_else(|| {
        ArchitectureRequestError::new(
            "invalid_input",
            "The requested architecture scope is unavailable.",
        )
    })?;
    let mut children: Vec<_> = snapshot
        .nodes
        .iter()
        .filter(|node| node.parent_id.as_ref() == Some(&root.id))
        .collect();
    children.sort_by(|a, b| display_order(a, b));

    let folder = scope.map_or_else(String::new, |path| format!("{path}/"));
    let mut file_counts = BTreeMap::new();
    if root.kind != "file" {
        file_counts.insert(root.id.clone(), 0);
        for path in snapshot.nodes.iter().filter_map(|node| {
            let path = node.path.as_deref().filter(|_| node.kind == "file")?;
            path.strip_prefix(&folder)
        }) {
            *file_counts.entry(root.id.clone()).or_default() += 1;
            if let Some((child, _)) = path.split_once('/') {
                *file_counts
                    .entry(format!("component:{folder}{child}"))
                    .or_default() += 1;
            }
        }
    }

    let remaining = children.len().saturating_sub(offset + FOLDER_PAGE);
    let mut nodes: Vec<_> = children
        .into_iter()
        .skip(offset)
        .take(FOLDER_PAGE)
        .cloned()
        .collect();
    let mut above = Some(root);
    while let Some(node) = above {
        nodes.push(node.clone());
        above = node.parent_id.as_deref().and_then(find);
    }
    Ok(FolderPage {
        snapshot: ArchitectureSnapshot {
            version: snapshot.version,
            source_revision: snapshot.source_revision.clone(),
            coverage: snapshot.coverage.clone(),
            nodes,
            edges: Vec::new(),
        },
        file_counts,
        remaining,
    })
}

pub(crate) fn project_snapshot(
    snapshot: &ArchitectureSnapshot,
    scope: Option<&str>,
) -> Result<ArchitectureSnapshot, ArchitectureRequestError> {
    let root = scope.map_or_else(
        || "project".to_owned(),
        |path| {
            if snapshot
                .nodes
                .iter()
                .any(|node| node.id == format!("component:{path}"))
            {
                format!("component:{path}")
            } else {
                format!("file:{path}")
            }
        },
    );
    if !snapshot.nodes.iter().any(|node| node.id == root) {
        return Err(ArchitectureRequestError::new(
            "invalid_input",
            "The requested architecture scope is unavailable.",
        ));
    }
    let mut coverage = snapshot.coverage.clone();
    let parents: BTreeMap<_, _> = snapshot
        .nodes
        .iter()
        .map(|node| (node.id.clone(), node.parent_id.clone()))
        .collect();
    let mut children: Vec<_> = snapshot
        .nodes
        .iter()
        .filter(|node| node.parent_id.as_deref() == Some(&root))
        .map(|node| node.id.clone())
        .collect();
    children.sort();
    if children.len() > 500 {
        coverage.limited = true;
        children.truncate(500);
    }
    let mut visible: BTreeSet<_> = children.into_iter().collect();
    visible.insert(root.clone());
    let mut ancestor = parents.get(&root).and_then(Option::as_deref);
    while let Some(id) = ancestor {
        visible.insert(id.to_owned());
        ancestor = parents.get(id).and_then(Option::as_deref);
    }
    let nearest = |id: &str| -> Option<String> {
        let mut current = Some(id);
        while let Some(id) = current {
            if visible.contains(id) {
                return Some(id.to_owned());
            }
            current = parents.get(id).and_then(Option::as_deref);
        }
        None
    };
    let mut edges = BTreeMap::new();
    for edge in &snapshot.edges {
        let Some(source) = nearest(&edge.source) else {
            continue;
        };
        let Some(target) = nearest(&edge.target) else {
            continue;
        };
        if source == target {
            continue;
        }
        if edge.kind == "contains"
            && (!visible.contains(&edge.source) || !visible.contains(&edge.target))
        {
            continue;
        }
        let key = (
            source.clone(),
            target.clone(),
            edge.kind.clone(),
            edge.confidence.clone(),
        );
        edges.entry(key).or_insert_with(|| {
            let mut edge = edge.clone();
            edge.id = format!("{}:{}:{}:{}", edge.kind, edge.confidence, source, target);
            edge.source = source;
            edge.target = target;
            edge
        });
    }
    if edges.len() > MAX_EDGES {
        coverage.limited = true;
    }
    Ok(ArchitectureSnapshot {
        version: snapshot.version,
        source_revision: snapshot.source_revision.clone(),
        coverage,
        nodes: snapshot
            .nodes
            .iter()
            .filter(|node| visible.contains(&node.id))
            .cloned()
            .collect(),
        edges: edges.into_values().take(MAX_EDGES).collect(),
    })
}
