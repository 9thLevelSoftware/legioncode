use legion_contracts::workflow_board::is_valid_input_path;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, Eq, PartialEq, Hash, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Reference {
    kind: String,
    id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    card_id: Option<String>,
}

impl Reference {
    pub(super) fn from_node(node: &Value) -> Option<Self> {
        Some(Self {
            kind: node["kind"].as_str()?.to_owned(),
            id: node["id"].as_str()?.to_owned(),
            card_id: node["cardId"].as_str().map(str::to_owned),
        })
    }

    fn scoped(kind: &str, id: &str) -> Self {
        Self {
            kind: kind.to_owned(),
            id: id.to_owned(),
            card_id: None,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Operation {
    op: String,
    target: Reference,
    source: Option<Reference>,
    relation: Option<String>,
    fields: Option<serde_json::Map<String, Value>>,
    reason: String,
}

#[derive(Default, Debug)]
pub(super) struct Owners {
    pub cards: Vec<String>,
    pub product: bool,
    pub design: bool,
}

fn field_names(kind: &str) -> Result<&'static [&'static str], String> {
    Ok(match kind {
        "feature" => &["title", "brief"],
        "criterion" => &["text"],
        "task" => &["title", "filesAllowed", "testingMethod", "testingIntent"],
        "artifact" => &["title", "kind", "content", "requirementIds", "sourceRefs"],
        "journey" => &[
            "title",
            "actor",
            "trigger",
            "steps",
            "successfulOutcome",
            "failurePaths",
            "capabilityIds",
        ],
        "capability" => &["title", "outcome"],
        "requirement" => &["statement", "expectedObservation", "capabilityId"],
        _ => return Err("This item cannot be edited directly.".into()),
    })
}

fn valid_path(s: &str) -> bool {
    is_valid_input_path(s) && crate::workflow_board_fs::validate_artifact_key_strict(s).is_ok()
}

fn valid_list(value: &Value, valid: impl Fn(&str) -> bool) -> bool {
    value.as_array().is_some_and(|items| {
        let mut seen = HashSet::new();
        items.len() <= 256
            && items.iter().all(|v| {
                v.as_str()
                    .is_some_and(|s| !s.trim().is_empty() && seen.insert(s) && valid(s))
            })
    })
}

fn validate_fields(op: &Operation, nodes: &HashSet<Reference>) -> Result<(), String> {
    let keys = field_names(&op.target.kind)?;
    let fields = op.fields.as_ref().ok_or("Missing proposal fields.")?;
    if fields.is_empty()
        || op.source.is_some()
        || op.relation.is_some()
        || (op.op == "create"
            && keys
                .iter()
                .any(|&k| k != "testingIntent" && !fields.contains_key(k)))
    {
        return Err("Incomplete tile proposal. Refine it with the missing details.".into());
    }
    let known = |kind: &str, id: &str| nodes.contains(&Reference::scoped(kind, id));
    for (key, value) in fields {
        let valid = keys.contains(&key.as_str())
            && match key.as_str() {
                "filesAllowed" => valid_list(value, valid_path) && value[0].is_string(),
                "sourceRefs" => valid_list(value, valid_path),
                "requirementIds" => valid_list(value, |id| known("requirement", id)),
                "capabilityIds" => valid_list(value, |id| known("capability", id)),
                "capabilityId" => value.as_str().is_some_and(|id| known("capability", id)),
                "steps" | "failurePaths" => valid_list(value, |_| true),
                "testingMethod" => matches!(
                    value.as_str(),
                    Some("test-first" | "regression-first" | "existing-checks")
                ),
                "testingIntent" => value.as_object().is_some_and(|f| {
                    !f.is_empty()
                        && f.iter().all(|(k, v)| {
                            matches!(k.as_str(), "behavior" | "testInterface")
                                && v.as_str().is_some_and(|s| !s.trim().is_empty())
                        })
                }),
                "kind" => matches!(
                    value.as_str(),
                    Some("document" | "interaction" | "schema" | "prototype")
                ),
                _ => value
                    .as_str()
                    .is_some_and(|s| !s.trim().is_empty() && !s.contains('\0')),
            };
        if !valid {
            return Err("Invalid or unsupported tile fields or references.".into());
        }
    }
    Ok(())
}

fn valid_pair(kind: &str, a: &Reference, b: &Reference) -> bool {
    match (kind, a.kind.as_str(), b.kind.as_str()) {
        ("depends", "task", "task") | ("verifies", "check", "criterion") => a.card_id == b.card_id,
        ("depends", "artifact", "artifact")
        | ("uses", "journey", "capability")
        | ("requires", "capability", "requirement")
        | ("design", "requirement", "artifact")
        | ("scope", "task", "file")
        | ("source", "artifact", "file")
        | ("governs", "requirement", "decision") => true,
        _ => false,
    }
}

type Edge = (Reference, Reference, String);
fn reachable(edges: &HashSet<Edge>, start: &Reference, end: &Reference) -> bool {
    let mut graph = HashMap::<_, Vec<_>>::new();
    for (a, b, k) in edges {
        if k == "depends" {
            graph.entry(a).or_default().push(b);
        }
    }
    let mut work = vec![start];
    let mut seen = HashSet::new();
    while let Some(node) = work.pop() {
        if node == end {
            return true;
        }
        if seen.insert(node)
            && let Some(children) = graph.get(node)
        {
            work.extend(children);
        }
    }
    false
}

fn change_edge(
    op: &Operation,
    nodes: &HashSet<Reference>,
    edges: &mut HashSet<Edge>,
) -> Result<(), String> {
    let a = op.source.as_ref().ok_or("Missing edge source.")?;
    let b = &op.target;
    let k = op.relation.as_deref().ok_or("Missing edge type.")?;
    let edge = (a.clone(), b.clone(), k.to_owned());
    if op.fields.is_some()
        || !nodes.contains(a)
        || !nodes.contains(b)
        || !valid_pair(k, a, b)
        || (op.op == "disconnect" && (k == "requires" || !edges.remove(&edge)))
        || (op.op == "connect"
            && ((k == "depends" && reachable(edges, b, a)) || !edges.insert(edge)))
    {
        return Err("Unknown, duplicate, cyclic or unsupported tile connection.".into());
    }
    Ok(())
}

fn inventory(context: &Value) -> Result<(HashSet<Reference>, HashSet<Edge>), String> {
    let mut nodes: HashSet<_> = context["nodes"]
        .as_array()
        .ok_or("Missing context.")?
        .iter()
        .filter_map(Reference::from_node)
        .collect();
    let architecture = if context["featureArchitecture"].is_null() {
        &context["architecture"]
    } else {
        &context["featureArchitecture"]
    };
    for file in super::array(&architecture["nodes"])
        .iter()
        .filter(|n| n["kind"] == "file")
    {
        if let Some(path) = file["path"].as_str().filter(|p| valid_path(p)) {
            nodes.insert(Reference::scoped("file", path));
        }
    }
    let edges = context["edges"]
        .as_array()
        .ok_or("Missing edges.")?
        .iter()
        .filter_map(|e| {
            Some((
                Reference::from_node(&e["source"])?,
                Reference::from_node(&e["target"])?,
                e["kind"].as_str()?.to_owned(),
            ))
        })
        .collect();
    Ok((nodes, edges))
}

pub(super) fn check(answer: &Value, context: &Value, selected: &Value) -> Result<Owners, String> {
    let (mut nodes, mut edges) = inventory(context)?;
    let mut owners = Owners::default();
    let mut new_cards = HashSet::new();
    let operations: Vec<Operation> = serde_json::from_value(answer["operations"].clone())
        .map_err(|_| "The provider returned malformed operations.")?;
    if operations.len() > 80
        || answer["summary"]
            .as_str()
            .is_none_or(|s| s.trim().is_empty())
    {
        return Err("Invalid proposal summary or operation count.".into());
    }
    let selected = Reference::from_node(selected).ok_or("Missing selected tile.")?;
    for op in operations {
        let b = &op.target;
        if op.reason.trim().is_empty() {
            return Err("Each change needs a reason.".into());
        }
        match op.op.as_str() {
            "create" => {
                if b.id.is_empty()
                    || b.id.len() > 128
                    || !b
                        .id
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"-_".contains(&c))
                    || matches!(b.id.as_str(), "__proto__" | "prototype" | "constructor")
                    || (matches!(b.kind.as_str(), "task" | "criterion") != b.card_id.is_some())
                    || b.card_id
                        .as_ref()
                        .is_some_and(|id| !nodes.contains(&Reference::scoped("feature", id)))
                    || !nodes.insert(b.clone())
                {
                    return Err("Duplicate, invalid or unscoped new tile.".into());
                }
                if b.kind == "feature" {
                    new_cards.insert(b.id.clone());
                }
                validate_fields(&op, &nodes)?;
            }
            "edit" if *b == selected && nodes.contains(b) => validate_fields(&op, &nodes)?,
            "connect" | "disconnect" => change_edge(&op, &nodes, &mut edges)?,
            _ => return Err("Unknown tile or unsupported operation.".into()),
        }
        if op.relation.as_deref() == Some("design") {
            owners.product = true;
        }
        if op.relation.as_deref() == Some("governs")
            && let Some(id) = &b.card_id
            && !owners.cards.contains(id)
        {
            owners.cards.push(id.clone());
        }
        let owner = match op.relation.as_deref() {
            Some("uses" | "governs" | "scope" | "source") => {
                op.source.as_ref().ok_or("Missing source.")?
            }
            _ => b,
        };
        match owner.kind.as_str() {
            "artifact" => owners.design = true,
            "journey" | "capability" | "requirement" => owners.product = true,
            _ => {
                let id = if owner.kind == "feature" {
                    &owner.id
                } else {
                    owner.card_id.as_ref().ok_or("Missing feature ID.")?
                };
                if !new_cards.contains(id) && !owners.cards.contains(id) {
                    owners.cards.push(id.clone());
                }
            }
        }
    }
    Ok(owners)
}
