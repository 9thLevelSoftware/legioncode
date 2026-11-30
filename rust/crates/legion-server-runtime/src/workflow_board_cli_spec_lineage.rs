use std::collections::BTreeSet;

use legion_contracts::workflow_board::{
    WorkflowBoardCliSourceInput as Source, WorkflowBoardCliSpecLineage as Lineage,
    WorkflowBoardCliSpecLineageNode as Node,
};

use crate::workflow_board_cli_scan::ScannedCliProject;

pub(super) fn capture(scan: &ScannedCliProject) -> (Lineage, Vec<Source>) {
    let mut specs = Vec::new();
    let mut references = Vec::new();
    let mut seen = BTreeSet::new();
    let mut next = Some(scan.spec_id.as_str());
    let blocker = loop {
        let Some(id) = next else { break None };
        if specs.len() >= 16 {
            break Some("Declared Spec lineage exceeds the native 16-Spec limit".into());
        }
        if !seen.insert(id) {
            break Some(format!("Declared Spec lineage is cyclic at {id}"));
        }
        match capture_node(scan, id) {
            Ok((node, predecessor)) => {
                references.push(node.spec.clone());
                references.extend(node.preparation.clone());
                specs.push(node);
                next = predecessor;
            }
            Err(message) => break Some(message),
        }
    };
    (Lineage { specs, blocker }, references)
}

fn capture_node<'a>(
    scan: &'a ScannedCliProject,
    id: &str,
) -> Result<(Node, Option<&'a str>), String> {
    let mut candidates = scan
        .spec_manifest
        .iter()
        .filter(|entry| entry.spec_id == id);
    let entry = candidates
        .next()
        .filter(|_| candidates.next().is_none())
        .ok_or_else(|| format!("Declared predecessor Spec {id} is missing or ambiguous"))?;
    let capture = |path: &str| {
        scan.source_input_manifest
            .files
            .iter()
            .find(|file| file.path == path)
            .cloned()
    };
    let spec = entry
        .spec_path
        .as_deref()
        .and_then(capture)
        .ok_or_else(|| format!("Exact Spec source bytes are unavailable for {id}"))?;
    let preparation = match entry.preparation_path.as_deref() {
        None => None,
        Some(path) => Some(
            capture(path)
                .filter(|item| Some(item.digest.as_str()) == entry.preparation_digest.as_deref())
                .filter(|_| entry.preparation_policy_version == Some(2))
                .filter(|_| entry.original_input_fingerprint.is_some())
                .ok_or_else(|| {
                    format!("Exact policy-2 predecessor preparation is unavailable for {id}")
                })?,
        ),
    };
    Ok((
        Node {
            spec_id: id.to_owned(),
            spec,
            predecessor_spec_id: entry.predecessor_spec_id.clone(),
            original_input_fingerprint: entry.original_input_fingerprint.clone(),
            preparation,
        },
        entry.predecessor_spec_id.as_deref(),
    ))
}
