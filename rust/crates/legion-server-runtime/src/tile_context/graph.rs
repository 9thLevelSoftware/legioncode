use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};

#[derive(Default)]
struct Graph {
    nodes: BTreeMap<String, Value>,
    edges: BTreeMap<String, Value>,
}

fn reference(kind: &str, id: &str, card: Option<&str>) -> Value {
    let mut value = json!({"kind": kind, "id": id});
    if let Some(card) = card {
        value["cardId"] = json!(card);
    }
    value
}

fn key(reference: &Value) -> String {
    reference.to_string()
}

fn list<'a>(value: &'a Value, field: &str) -> impl Iterator<Item = &'a Value> {
    value[field].as_array().into_iter().flatten()
}

fn text<'a>(value: &'a Value, field: &str) -> &'a str {
    value[field].as_str().unwrap_or_default()
}

fn effective(draft: &Value, persisted: &Value, field: &str) -> Value {
    let mut value = persisted[field].clone();
    if let Some(fields) = draft[field].as_object() {
        if let Some(base) = value.as_object_mut() {
            base.extend(fields.clone());
        } else {
            value = draft[field].clone();
        }
    }
    value
}

impl Graph {
    fn add(
        &mut self,
        kind: &str,
        id: &str,
        card: Option<&str>,
        stage: &str,
        content: &Value,
    ) -> Value {
        let target = reference(kind, id, card);
        let mut node = target.clone();
        let label = [
            "title",
            "statement",
            "text",
            "prompt",
            "name",
            "description",
            "message",
        ]
        .into_iter()
        .find_map(|field| content[field].as_str())
        .unwrap_or(id);
        node["label"] = json!(label);
        node["stage"] = json!(stage);
        node["content"] = content.clone();
        if let Some(state) = content.get("status").or_else(|| content.get("state")) {
            node["state"] = state.clone();
        }
        if let Some(revision) = content.get("revision") {
            node["revision"] = revision.clone();
        }
        self.nodes.insert(key(&target), node);
        target
    }

    fn link(&mut self, source: Value, target: Value, kind: &str) {
        if source == target {
            return;
        }
        let mut edge = json!({"kind": kind});
        edge["source"] = source;
        edge["target"] = target;
        self.edges.insert(edge.to_string(), edge);
    }

    fn file(&mut self, path: &str) -> Option<Value> {
        if !legion_contracts::workflow_board::is_valid_input_path(path) {
            return None;
        }
        Some(self.add("file", path, None, "architecture", &json!({"path": path})))
    }
}

fn project_scope(graph: &mut Graph, snapshot: &Value) {
    graph.add(
        "project",
        text(&snapshot["project"], "id"),
        None,
        "spec",
        &snapshot["project"],
    );
    let drafts = &snapshot["drafts"];
    let target = drafts
        .get("product")
        .filter(|value| !value.is_null())
        .or_else(|| snapshot["product"]["draft"].get("target"))
        .or_else(|| snapshot["product"]["accepted"].get("target"))
        .unwrap_or(&Value::Null);
    for capability in list(target, "capabilities") {
        graph.add(
            "capability",
            text(capability, "id"),
            None,
            "spec",
            capability,
        );
    }
    for journey in list(target, "journeys") {
        let node = graph.add("journey", text(journey, "id"), None, "spec", journey);
        for capability in list(journey, "capabilityIds").filter_map(Value::as_str) {
            graph.link(
                node.clone(),
                reference("capability", capability, None),
                "uses",
            );
        }
    }
    for requirement in list(target, "requirements") {
        let node = graph.add(
            "requirement",
            text(requirement, "id"),
            None,
            "spec",
            requirement,
        );
        graph.link(
            reference("capability", text(requirement, "capabilityId"), None),
            node.clone(),
            "requires",
        );
        for decision in list(requirement, "decisionLinks") {
            graph.link(
                node.clone(),
                reference(
                    "decision",
                    text(decision, "decisionId"),
                    decision["cardId"].as_str(),
                ),
                "governs",
            );
        }
    }
    for coverage in list(&snapshot["product"], "coverage") {
        for card in list(coverage, "cardIds").filter_map(Value::as_str) {
            graph.link(
                reference("capability", text(coverage, "capabilityId"), None),
                reference("feature", card, None),
                "covers",
            );
        }
    }
}

pub(super) fn project(snapshot: &Value) -> (Vec<Value>, Vec<Value>, Vec<Value>) {
    let mut graph = Graph::default();
    project_scope(&mut graph, snapshot);
    let drafts = &snapshot["drafts"];
    let design = drafts
        .get("design")
        .filter(|value| !value.is_null())
        .or_else(|| snapshot["design"]["draft"].get("content"))
        .or_else(|| snapshot["design"]["accepted"].get("content"))
        .unwrap_or(&Value::Null);
    for artifact in list(design, "artifacts") {
        let node = graph.add("artifact", text(artifact, "id"), None, "plan", artifact);
        for requirement in list(artifact, "requirementIds").filter_map(Value::as_str) {
            graph.link(
                reference("requirement", requirement, None),
                node.clone(),
                "design",
            );
        }
        for dependency in list(artifact, "dependsOnArtifactIds").filter_map(Value::as_str) {
            graph.link(
                reference("artifact", dependency, None),
                node.clone(),
                "depends",
            );
        }
        for path in list(artifact, "sourceRefs")
            .filter_map(Value::as_str)
            .chain(list(artifact, "sourceInputs").filter_map(|source| source["path"].as_str()))
        {
            if let Some(file) = graph.file(path) {
                graph.link(node.clone(), file, "source");
            }
        }
    }
    for card in list(snapshot, "cards") {
        project_card(&mut graph, card, &drafts["features"][text(card, "cardId")]);
    }
    project_release(&mut graph, &snapshot["release"]);
    let nodes = graph.nodes.into_values().collect::<Vec<_>>();
    let identities: BTreeSet<String> = nodes
        .iter()
        .map(|node| {
            key(&reference(
                text(node, "kind"),
                text(node, "id"),
                node["cardId"].as_str(),
            ))
        })
        .collect();
    let edges = graph
        .edges
        .into_values()
        .filter(|edge| {
            identities.contains(&key(&edge["source"])) && identities.contains(&key(&edge["target"]))
        })
        .collect::<Vec<_>>();
    let connected: BTreeSet<String> = edges
        .iter()
        .flat_map(|edge| [key(&edge["source"]), key(&edge["target"])])
        .collect();
    let isolated = nodes
        .iter()
        .filter_map(|node| {
            let identity = reference(
                text(node, "kind"),
                text(node, "id"),
                node["cardId"].as_str(),
            );
            (!connected.contains(&key(&identity))).then_some(identity)
        })
        .collect();
    (nodes, edges, isolated)
}

fn project_card(graph: &mut Graph, card: &Value, draft: &Value) {
    let card_id = text(card, "cardId");
    let spec = effective(draft, card, "spec");
    let plan = effective(draft, card, "plan");
    let mut feature = card.clone();
    if let Some(title) = draft["spec"].get("title") {
        feature["title"] = title.clone();
    }
    feature["spec"] = spec.clone();
    feature["plan"] = plan.clone();
    let root = graph.add("feature", card_id, None, text(card, "stage"), &feature);
    for criterion in list(&spec, "acceptanceCriteria") {
        let node = graph.add(
            "criterion",
            text(criterion, "id"),
            Some(card_id),
            "spec",
            criterion,
        );
        graph.link(root.clone(), node, "acceptance");
    }
    for decision in list(&card["exploration"], "decisions") {
        let node = graph.add(
            "decision",
            text(decision, "id"),
            Some(card_id),
            "spec",
            decision,
        );
        graph.link(root.clone(), node.clone(), "asks");
        for dependency in list(decision, "dependsOn").filter_map(Value::as_str) {
            graph.link(
                reference("decision", dependency, Some(card_id)),
                node.clone(),
                "depends",
            );
        }
    }
    let tasks = plan
        .get("tasks")
        .filter(|value| value.is_array())
        .unwrap_or(&card["tasks"]);
    for task in tasks.as_array().into_iter().flatten() {
        let task_id = text(task, "taskId");
        let node = graph.add("task", task_id, Some(card_id), "plan", task);
        graph.link(
            task["parentId"]
                .as_str()
                .map_or_else(|| root.clone(), |id| reference("task", id, Some(card_id))),
            node.clone(),
            "contains",
        );
        for dependency in list(task, "dependsOn")
            .chain(list(task, "blockedBy"))
            .filter_map(Value::as_str)
        {
            graph.link(
                reference("task", dependency, Some(card_id)),
                node.clone(),
                "depends",
            );
        }
        for dependent in list(task, "blocks").filter_map(Value::as_str) {
            graph.link(
                node.clone(),
                reference("task", dependent, Some(card_id)),
                "depends",
            );
        }
        for path in list(task, "filesAllowed").filter_map(Value::as_str) {
            if let Some(file) = graph.file(path) {
                graph.link(node.clone(), file, "scope");
            }
        }
    }
    project_checks_and_runs(graph, card, &plan, &root);
}

fn project_checks_and_runs(graph: &mut Graph, card: &Value, plan: &Value, root: &Value) {
    let card_id = text(card, "cardId");
    let checks = plan
        .get("checks")
        .filter(|value| value.is_array())
        .unwrap_or(&card["checks"]);
    for check in checks.as_array().into_iter().flatten() {
        let node = graph.add("check", text(check, "id"), Some(card_id), "plan", check);
        graph.link(
            check["ownerTaskId"]
                .as_str()
                .map_or_else(|| root.clone(), |id| reference("task", id, Some(card_id))),
            node.clone(),
            "checks",
        );
        if let Some(id) = check["criterionId"].as_str() {
            graph.link(node, reference("criterion", id, Some(card_id)), "verifies");
        }
    }
    let mappings = plan
        .get("acMappings")
        .filter(|value| value.is_array())
        .unwrap_or(&card["acMappings"]);
    for mapping in mappings.as_array().into_iter().flatten() {
        for id in list(mapping, "checkIds").filter_map(Value::as_str) {
            graph.link(
                reference("check", id, Some(card_id)),
                reference("criterion", text(mapping, "criterionId"), Some(card_id)),
                "verifies",
            );
        }
    }
    for finding in list(&card["reviewReport"], "findings") {
        let node = graph.add(
            "finding",
            text(finding, "id"),
            Some(card_id),
            "ship",
            finding,
        );
        graph.link(
            finding["criterionId"].as_str().map_or_else(
                || root.clone(),
                |id| reference("criterion", id, Some(card_id)),
            ),
            node,
            "review",
        );
    }
    if let Some(thread) = card["activeThreadId"].as_str() {
        let node = graph.add(
            "agent",
            thread,
            None,
            "execute",
            &json!({"status":card["status"],"title":card["title"]}),
        );
        graph.link(root.clone(), node, "runs");
    }
    for execution in list(card, "taskExecutions") {
        if let Some(thread) = execution["threadId"].as_str() {
            let node = graph.add("agent", thread, None, "execute", execution);
            graph.link(
                reference("task", text(execution, "taskId"), Some(card_id)),
                node,
                "runs",
            );
        }
    }
    for run in list(card, "stageRuns") {
        if let Some(thread) = run["threadId"].as_str() {
            let node = graph.add("agent", thread, None, "execute", run);
            let source = run["taskId"]
                .as_str()
                .map_or_else(|| root.clone(), |id| reference("task", id, Some(card_id)));
            graph.link(source, node, "runs");
        }
    }
}

fn project_release(graph: &mut Graph, release: &Value) {
    let candidate = &release["currentCandidate"];
    let Some(id) = candidate["candidateId"].as_str() else {
        return;
    };
    let node = graph.add("release", id, None, "ship", &candidate["content"]);
    for criterion in list(&candidate["content"], "criteria") {
        let check = graph.add(
            "release-check",
            text(criterion, "id"),
            None,
            "ship",
            criterion,
        );
        graph.link(node.clone(), check, "checks");
    }
    for capability in list(&candidate["content"], "capabilityIds").filter_map(Value::as_str) {
        graph.link(
            reference("capability", capability, None),
            node.clone(),
            "includes",
        );
    }
    for receipt in list(release, "eligibleAcceptedChanges") {
        if list(&candidate["content"], "acceptedChangeReceiptIds").any(|id| id == &receipt["id"]) {
            graph.link(
                reference("feature", text(receipt, "cardId"), None),
                node.clone(),
                "includes",
            );
        }
    }
}
