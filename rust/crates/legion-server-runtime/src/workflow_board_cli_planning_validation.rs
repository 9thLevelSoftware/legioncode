use super::{Decision, Diagnostics};
use legion_contracts::workflow_board::{
    WorkflowBoardCliPlanningDecision as Planning,
    WorkflowBoardCliPlanningDisposition as Disposition,
};
use std::collections::{BTreeMap, BTreeSet};

fn text(value: &str) -> bool {
    !value.trim().is_empty() && value.len() <= 8192
}
fn id(value: &str) -> bool {
    text(value) && value == value.trim() && value.len() <= 256
}
fn concrete_path(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 4096
        && !path.starts_with('/')
        && !path.contains([':', '\\', '*', '?', '[', ']'])
        && path.split('/').all(|segment| {
            let normalized = segment.trim_end_matches(['.', ' ']).to_ascii_lowercase();
            !normalized.is_empty()
                && !matches!(normalized.as_str(), "." | ".." | ".git")
                && !normalized.split_once('~').is_some_and(|(prefix, suffix)| {
                    !prefix.is_empty()
                        && prefix.len() <= 6
                        && !prefix.contains(['.', '~'])
                        && !suffix.is_empty()
                        && suffix.bytes().all(|byte| byte.is_ascii_digit())
                })
        })
}
pub(super) fn bounded(row: &Decision) -> bool {
    if !id(&row.id) || !text(&row.statement) {
        return false;
    }
    let Some(p) = &row.planning else { return true };
    id(&p.id)
        && text(&p.name)
        && text(&p.question)
        && p.prerequisite_ids.len() <= 128
        && p.prerequisite_ids.iter().all(|v| id(v))
        && p.evidence.len() <= 32
        && p.options.len() <= 32
        && p.options
            .iter()
            .all(|v| id(&v.id) && text(&v.label) && text(&v.consequence))
        && p.recommended_option_id.as_ref().is_none_or(|v| id(v))
        && p.resolution.as_ref().is_none_or(|r| {
            text(&r.response)
                && text(&r.resolved_at)
                && r.selected_option_id.as_ref().is_none_or(|v| id(v))
        })
        && p.evidence.iter().all(|e| {
            text(&e.statement)
                && e.path.as_ref().is_none_or(|path| concrete_path(path))
                && e.digest.as_ref().is_none_or(|hash| {
                    hash.len() == 64
                        && hash
                            .bytes()
                            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
                })
        })
}

pub(super) fn validate(
    rows: &[Decision],
    diagnostics: &mut Diagnostics,
    unresolved: &mut Vec<String>,
) {
    let mut ids = BTreeSet::new();
    let mut graph = BTreeMap::new();
    let mut evidence = BTreeMap::new();
    for row in rows {
        if !ids.insert(&row.id) {
            diagnostics.add(
                "duplicate_decision_id",
                vec![row.id.clone()],
                "Decision IDs must be unique within each source",
                true,
            );
        }
        let Some(p) = &row.planning else {
            diagnostics.add("unstructured_decision",vec![row.id.clone()],"Source decision has no typed planning snapshot; native decision authority is unknown",false);
            continue;
        };
        if p.id != row.id {
            diagnostics.add(
                "decision_identity_mismatch",
                vec![row.id.clone(), p.id.clone()],
                "Wrapper and planning IDs differ",
                true,
            );
        }
        graph.insert(row.id.as_str(), p);
        let options: BTreeSet<_> = p.options.iter().map(|option| option.id.as_str()).collect();
        if options.len() != p.options.len() {
            diagnostics.add(
                "duplicate_option_id",
                vec![row.id.clone()],
                "Planning option IDs must be unique",
                true,
            );
        }
        for option in p.recommended_option_id.iter().chain(
            p.resolution
                .iter()
                .filter_map(|r| r.selected_option_id.as_ref()),
        ) {
            if !options.contains(option.as_str()) {
                diagnostics.add(
                    "unknown_option",
                    vec![row.id.clone()],
                    format!("Unknown referenced option {option}"),
                    true,
                );
            }
        }
        let deferred = p
            .resolution
            .as_ref()
            .is_some_and(|r| r.disposition == Disposition::Deferred);
        if p.blocking && (p.resolution.is_none() || deferred) {
            if !unresolved.contains(&row.id) {
                unresolved.push(row.id.clone());
            }
            diagnostics.add("blocking_unresolved",vec![row.id.clone()],"Source blocking planning decision remains unresolved; this is not native readiness",false);
        }
        if p.blocking && deferred {
            diagnostics.add(
                "blocking_deferred",
                vec![row.id.clone()],
                "CLI PlanningDecision semantics prohibit deferring a blocking decision",
                true,
            );
        }
        for e in &p.evidence {
            if let (Some(path), Some(digest)) = (&e.path, &e.digest)
                && evidence
                    .insert(path, digest)
                    .is_some_and(|prior| prior != digest)
            {
                diagnostics.add("evidence_source_equivocation",vec![row.id.clone()],format!("Conflicting source-authored digests for evidence path {path}; neither establishes verified execution"),true);
            }
        }
    }
    validate_graph(&graph, diagnostics);
}

fn validate_graph(graph: &BTreeMap<&str, &Planning>, diagnostics: &mut Diagnostics) {
    for (id, p) in graph {
        let mut unique = BTreeSet::new();
        for dependency in &p.prerequisite_ids {
            if !unique.insert(dependency) {
                diagnostics.add(
                    "duplicate_prerequisite",
                    vec![(*id).into(), dependency.clone()],
                    "Duplicate planning prerequisite",
                    true,
                );
            }
            if !graph.contains_key(dependency.as_str()) {
                diagnostics.add(
                    "missing_prerequisite",
                    vec![(*id).into(), dependency.clone()],
                    "Referenced typed planning prerequisite is absent",
                    true,
                );
            }
        }
    }
    let mut seen = BTreeSet::new();
    let mut active = BTreeSet::new();
    for id in graph.keys() {
        visit(id, graph, &mut active, &mut seen, diagnostics);
    }
}

fn visit<'a>(
    id: &'a str,
    graph: &BTreeMap<
        &'a str,
        &'a legion_contracts::workflow_board::WorkflowBoardCliPlanningDecision,
    >,
    active: &mut BTreeSet<&'a str>,
    seen: &mut BTreeSet<&'a str>,
    diagnostics: &mut Diagnostics,
) {
    if active.contains(id) {
        diagnostics.add(
            "prerequisite_cycle",
            vec![id.into()],
            "Planning prerequisite graph contains a cycle",
            true,
        );
        return;
    }
    if seen.contains(id) {
        return;
    }
    let Some(p) = graph.get(id) else { return };
    active.insert(id);
    for dependency in &p.prerequisite_ids {
        visit(dependency, graph, active, seen, diagnostics);
    }
    active.remove(id);
    seen.insert(id);
}
