use std::collections::{BTreeMap, BTreeSet};

use legion_architecture::ArchitectureSnapshot;

use crate::architecture_service::ArchitectureRequestError;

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
    if edges.len() > 2_000 {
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
        edges: edges.into_values().take(2_000).collect(),
    })
}
