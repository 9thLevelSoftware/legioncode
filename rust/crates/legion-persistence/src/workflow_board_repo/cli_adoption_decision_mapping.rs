use super::WorkflowBoardRepoError as Error;
use legion_contracts::workflow_board::{
    WorkflowBoardCliDiscussDecision as Decision, WorkflowBoardCliSourceObligationKind as Kind,
    WorkflowBoardCliSpecObligations as Manifest, WorkflowBoardSetDecisionGraphInput,
    WorkflowDecisionGraphNode as Node, WorkflowDecisionKind,
};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
type Result<T> = std::result::Result<T, Error>;
fn blocked(message: &str) -> Error {
    Error::PreconditionFailed(message.into())
}

fn source_node(decision: &Decision) -> Result<Node> {
    let planning = decision
        .planning
        .as_ref()
        .ok_or_else(|| blocked("Structured source planning decision is required"))?;
    if decision.id != planning.id
        || planning.question.trim().is_empty()
        || planning.name.trim().is_empty()
    {
        return Err(blocked(
            "Source decision identity or question is unavailable",
        ));
    }
    let kind = match planning.kind {
        legion_contracts::workflow_board::WorkflowBoardCliPlanningDecisionKind::Preference => {
            WorkflowDecisionKind::Preference
        }
        legion_contracts::workflow_board::WorkflowBoardCliPlanningDecisionKind::Fact => {
            WorkflowDecisionKind::Fact
        }
        legion_contracts::workflow_board::WorkflowBoardCliPlanningDecisionKind::Scope => {
            WorkflowDecisionKind::Scope
        }
        legion_contracts::workflow_board::WorkflowBoardCliPlanningDecisionKind::Design => {
            WorkflowDecisionKind::Design
        }
    };
    Ok(Node {
        decision_id: decision.id.clone(),
        kind,
        blocking: planning.blocking,
        prerequisite_ids: planning.prerequisite_ids.clone(),
    })
}

fn sql(source: rusqlite::Error) -> Error {
    Error::Sqlite {
        operation: "cli_decision_mapping",
        source,
    }
}

fn source_decisions(manifest: &Manifest) -> Result<BTreeMap<String, Decision>> {
    let mut decisions = BTreeMap::new();
    for row in &manifest.obligations {
        if row.kind == Kind::DecisionUnknown {
            return Err(blocked("Unknown source decision cannot be mapped"));
        }
        if row.kind != Kind::Decision {
            continue;
        }
        let value = row
            .payload
            .as_ref()
            .ok_or_else(|| blocked("Source decision payload is unavailable"))?;
        let decision: Decision = serde_json::from_value(value.clone())
            .map_err(|_| blocked("Unsupported source decision payload"))?;
        source_node(&decision)?;
        if !row.key.starts_with("decisions/selected/")
            && !row.key.starts_with("decisions/canonical/")
        {
            return Err(blocked("Unsupported source decision role"));
        }
        if decisions
            .insert(decision.id.clone(), decision.clone())
            .is_some_and(|prior| prior != decision)
        {
            return Err(blocked("Selected and canonical source decisions disagree"));
        }
    }
    Ok(decisions)
}

pub(super) fn validate_references(value: &serde_json::Value, manifest: &Manifest) -> Result<()> {
    if value.as_object().is_none_or(|object| {
        object.keys().any(|k| {
            !matches!(
                k.as_str(),
                "unresolvedBlockingIds" | "diagnostics" | "structurallyValid"
            )
        })
    }) {
        return Err(blocked("Unsupported source decision reference fields"));
    }
    let decisions = source_decisions(manifest)?;
    let ids = value["unresolvedBlockingIds"]
        .as_array()
        .ok_or_else(|| blocked("Source decision references unavailable"))?;
    let diagnostics = value["diagnostics"]
        .as_array()
        .ok_or_else(|| blocked("Source decision diagnostics unavailable"))?;
    if value["structurallyValid"] != true
        || ids.iter().any(|id| {
            id.as_str()
                .and_then(|id| decisions.get(id))
                .and_then(|d| d.planning.as_ref())
                .is_none_or(|p| !p.blocking)
        })
        || diagnostics.iter().any(|d| {
            if d["code"] == "authority_unknown" {
                return d["decisionIds"] != serde_json::json!([]);
            }
            if d["code"] != "blocking_unresolved" {
                return true;
            }
            d["decisionIds"].as_array().is_none_or(|diagnostic_ids| {
                diagnostic_ids.is_empty() || diagnostic_ids.iter().any(|id| !ids.contains(id))
            })
        })
    {
        return Err(blocked("Source decision references are unsupported"));
    }
    Ok(())
}

pub fn assess_source(
    draft: &legion_contracts::workflow_board::WorkflowBoardCliAdoptionDraft,
) -> Result<Option<legion_contracts::workflow_board::WorkflowBoardCliDecisionSourceProposal>> {
    let manifest = super::cli_adoption_spec_mapping::manifest(draft)?;
    let decisions = source_decisions(manifest)?;
    if decisions.is_empty() {
        return Ok(None);
    }
    if manifest
        .obligations
        .iter()
        .filter(|r| r.kind == Kind::DecisionReference)
        .count()
        != 1
    {
        return Err(blocked("Exact source decision references are required"));
    }
    let graph = legion_contracts::workflow_board::WorkflowDecisionGraph {
        schema_version: legion_contracts::workflow_board::WorkflowDecisionGraphSchemaVersion::V1,
        nodes: decisions.values().map(source_node).collect::<Result<_>>()?,
    };
    super::decision_graph::validate_proposed_graph(&graph)?;
    exact_source_graph(manifest, &graph)?;
    Ok(Some(
        legion_contracts::workflow_board::WorkflowBoardCliDecisionSourceProposal {
            graph,
            decisions: decisions.into_values().collect(),
        },
    ))
}

pub fn validate_pending_source_ids(
    draft: &legion_contracts::workflow_board::WorkflowBoardCliAdoptionDraft,
    ids: &[String],
) -> Result<()> {
    let manifest = super::cli_adoption_spec_mapping::manifest(draft)?;
    let assessment = manifest
        .obligations
        .iter()
        .find(|r| r.kind == Kind::Assessment && r.key == "assessment")
        .and_then(|r| r.payload.as_ref())
        .ok_or_else(|| blocked("Exact source decision assessment is unavailable"))?;
    let declared: Vec<String> =
        serde_json::from_value(assessment["unresolvedDecisions"].clone())
            .map_err(|_| blocked("Source unresolved decision IDs are malformed"))?;
    if declared != ids
        || ids.len() > 128
        || ids.iter().collect::<std::collections::BTreeSet<_>>().len() != ids.len()
    {
        return Err(blocked(
            "Native unresolved decision obligations differ from exact source",
        ));
    }
    if ids.is_empty() {
        return Ok(());
    }
    let proposal = assess_source(draft)?.ok_or_else(|| {
        blocked("Unresolved source IDs require an exact supported Decision Graph")
    })?;
    for id in ids {
        let decision = proposal
            .decisions
            .iter()
            .find(|d| &d.id == id)
            .and_then(|d| d.planning.as_ref())
            .ok_or_else(|| {
                blocked("Unresolved source ID is outside its declared Decision Graph")
            })?;
        if !decision.blocking || decision.resolution.as_ref().is_some_and(|r|r.disposition==legion_contracts::workflow_board::WorkflowBoardCliPlanningDisposition::Deferred) {return Err(blocked("Unresolved source IDs must name blocking non-deferred decisions"));}
    }
    Ok(())
}

pub fn require_resolved_source_ids(conn: &Connection, card: &str, ids: &[String]) -> Result<bool> {
    let Some(draft) = super::cli_adoption_spec_mapping::adoption(conn, card)? else {
        return Ok(false);
    };
    validate_pending_source_ids(&draft, ids)?;
    let manifest = super::cli_adoption_spec_mapping::manifest(&draft)?;
    if require_current(conn, card, manifest)?.is_none() {
        return Err(blocked(
            "Source decision obligations require current native mapping and answers",
        ));
    }
    Ok(true)
}

pub fn preview_source(
    conn: &Connection,
    card: &str,
) -> Result<(
    String,
    String,
    Option<legion_contracts::workflow_board::WorkflowBoardCliDecisionSourceProposal>,
)> {
    let draft = super::cli_adoption_spec_mapping::adoption(conn, card)?
        .ok_or_else(|| blocked("Card has no adopted CLI source"))?;
    let manifest = super::cli_adoption_spec_mapping::manifest(&draft)?;
    Ok((
        draft.source_digest.clone(),
        manifest.digest.clone(),
        assess_source(&draft)?,
    ))
}

pub fn validate_preview(conn: &Connection, input: &MapCliDecisionsInput) -> Result<()> {
    let (_, manifest, proposal) = preview_source(conn, input.graph.card_id.as_str())?;
    if manifest != input.expected_manifest_digest {
        return Err(blocked("Decision source manifest changed"));
    }
    let proposal = proposal.ok_or_else(|| blocked("Source contains no structured decisions"))?;
    if proposal.graph != input.graph.graph {
        return Err(blocked("Graph differs from exact source proposal"));
    }
    let ids = proposal
        .graph
        .nodes
        .iter()
        .map(|node| node.decision_id.clone())
        .collect();
    super::decision_graph::validate(conn, input.graph.card_id.as_str(), &proposal.graph, &ids)
}

pub(super) fn selected_payload_matches(value: &serde_json::Value, manifest: &Manifest) -> bool {
    let selected: Vec<_> = manifest
        .obligations
        .iter()
        .filter(|r| r.kind == Kind::Decision && r.key.starts_with("decisions/selected/"))
        .filter_map(|r| r.payload.clone())
        .collect();
    value == &serde_json::Value::Array(selected)
}

#[derive(Debug, Clone)]
pub struct MapCliDecisionsInput {
    pub graph: WorkflowBoardSetDecisionGraphInput,
    pub expected_manifest_digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CliDecisionMappingSubject {
    pub manifest_digest: String,
    pub graph_digest: String,
    pub mapping_revision: u64,
    pub recorded_by: String,
    pub recorded_by_session: String,
}

fn exact_source_graph(
    manifest: &Manifest,
    graph: &legion_contracts::workflow_board::WorkflowDecisionGraph,
) -> Result<BTreeMap<String, Decision>> {
    let decisions = source_decisions(manifest)?;
    if decisions.is_empty() || decisions.len() != graph.nodes.len() {
        return Err(blocked(
            "Explicit graph must cover exactly the source decision identities",
        ));
    }
    for node in &graph.nodes {
        if decisions
            .get(&node.decision_id)
            .map(source_node)
            .transpose()?
            .as_ref()
            != Some(node)
        {
            return Err(blocked(
                "Native graph changes source kind, blocking or prerequisites",
            ));
        }
    }
    for row in manifest
        .obligations
        .iter()
        .filter(|r| r.kind == Kind::DecisionReference)
    {
        validate_references(
            row.payload
                .as_ref()
                .ok_or_else(|| blocked("Source references unavailable"))?,
            manifest,
        )?;
    }
    Ok(decisions)
}

fn admitted_source_decisions(
    conn: &Connection,
    input: &MapCliDecisionsInput,
    actor: super::decision_delegation::DecisionPrincipal<'_>,
    now: &str,
) -> Result<BTreeMap<String, Decision>> {
    let card = input.graph.card_id.as_str();
    let draft = super::cli_adoption_spec_mapping::adoption(conn, card)?
        .ok_or_else(|| blocked("Decision mapping requires adopted source provenance"))?;
    let manifest = super::cli_adoption_spec_mapping::manifest(&draft)?;
    if manifest.digest != input.expected_manifest_digest {
        return Err(blocked("Decision source manifest changed"));
    }
    let decisions = exact_source_graph(manifest, &input.graph.graph)?;
    super::decision_graph::preflight_with_source_ids(
        conn,
        &input.graph,
        actor,
        now,
        &decisions.keys().cloned().collect(),
    )?;
    Ok(decisions)
}

pub fn preflight(
    conn: &Connection,
    input: &MapCliDecisionsInput,
    actor: super::decision_delegation::DecisionPrincipal<'_>,
    now: &str,
) -> Result<()> {
    admitted_source_decisions(conn, input, actor, now).map(drop)
}

pub fn record(
    conn: &Connection,
    input: &MapCliDecisionsInput,
    actor: super::decision_delegation::DecisionPrincipal<'_>,
    revision_id: &str,
    now: &str,
) -> Result<CliDecisionMappingSubject> {
    let tx = super::WriteTx::begin(conn)?;
    let card = input.graph.card_id.as_str();
    for decision in admitted_source_decisions(conn, input, actor, now)?.values() {
        let planning = decision
            .planning
            .as_ref()
            .ok_or_else(|| blocked("Structured planning is unavailable"))?;
        let prerequisites = serde_json::to_string(&planning.prerequisite_ids)
            .map_err(|_| blocked("Source decision prerequisites cannot be encoded"))?;
        conn.execute(
            "INSERT INTO workflow_board_decisions(card_id,decision_id,prompt,depends_on_json,status,created_at,updated_at)
             VALUES(?1,?2,?3,?4,'unresolved',?5,?5)
             ON CONFLICT(card_id,decision_id) DO UPDATE SET prompt=excluded.prompt",
            params![card, decision.id, planning.question, prerequisites, now],
        ).map_err(sql)?;
    }
    let graph = super::decision_graph::record(conn, &input.graph, actor, revision_id, now)?;
    conn.execute(
        "UPDATE workflow_board_decision_graph_resolutions SET invalidated=1 WHERE card_id=?1",
        [card],
    )
    .map_err(sql)?;
    let subject = CliDecisionMappingSubject {
        manifest_digest: input.expected_manifest_digest.clone(),
        graph_digest: graph.digest,
        mapping_revision: graph.card_revision,
        recorded_by: actor.subject.into(),
        recorded_by_session: actor.session.into(),
    };
    let raw = serde_json::to_string(&subject)
        .map_err(|_| blocked("Decision mapping cannot be encoded"))?;
    conn.execute("INSERT INTO workflow_board_cli_decision_mappings(card_id,subject_json) VALUES(?1,?2) ON CONFLICT(card_id) DO UPDATE SET subject_json=excluded.subject_json",params![card,raw]).map_err(sql)?;
    super::cli_adoption_comparison_mapping::record_mapping(conn, card, &subject, now)?;
    tx.commit()?;
    Ok(subject)
}

pub(super) fn mapping_subject(
    conn: &Connection,
    card: &str,
    manifest: &Manifest,
) -> Result<Option<CliDecisionMappingSubject>> {
    if source_decisions(manifest)?.is_empty() {
        return Ok(None);
    }
    let raw: Option<String> = conn
        .query_row(
            "SELECT subject_json FROM workflow_board_cli_decision_mappings WHERE card_id=?1",
            [card],
            |r| r.get(0),
        )
        .optional()
        .map_err(sql)?;
    let Some(raw) = raw else { return Ok(None) };
    let subject: CliDecisionMappingSubject =
        serde_json::from_str(&raw).map_err(|_| blocked("Native decision mapping malformed"))?;
    let graph = super::decision_graph::get(conn, card)?
        .ok_or_else(|| blocked("Native decision graph missing"))?;
    for decision in exact_source_graph(manifest, &graph.graph)?.values() {
        let prompt: String = conn
            .query_row(
                "SELECT prompt FROM workflow_board_decisions WHERE card_id=?1 AND decision_id=?2",
                params![card, decision.id],
                |r| r.get(0),
            )
            .map_err(sql)?;
        if decision
            .planning
            .as_ref()
            .is_none_or(|p| p.question != prompt)
        {
            return Err(blocked(
                "Native decision question differs from mapped source",
            ));
        }
    }
    if subject.manifest_digest != manifest.digest
        || subject.graph_digest != graph.digest
        || subject.mapping_revision > graph.card_revision
        || subject.recorded_by.trim().is_empty()
        || subject.recorded_by_session.trim().is_empty()
    {
        return Err(blocked("Native decision mapping is stale"));
    }
    Ok(Some(subject))
}

pub fn mapped_graph_digest(conn: &Connection, card: &str) -> Result<Option<String>> {
    let draft = super::cli_adoption_spec_mapping::adoption(conn, card)?
        .ok_or_else(|| blocked("Card has no adopted CLI source"))?;
    let manifest = super::cli_adoption_spec_mapping::manifest(&draft)?;
    match mapping_subject(conn, card, manifest) {
        Ok(subject) => Ok(subject.map(|s| s.graph_digest)),
        Err(Error::PreconditionFailed(_)) => Ok(None),
        Err(error) => Err(error),
    }
}

pub(super) fn require_current(
    conn: &Connection,
    card: &str,
    manifest: &Manifest,
) -> Result<Option<CliDecisionMappingSubject>> {
    let Some(subject) = mapping_subject(conn, card, manifest)? else {
        if source_decisions(manifest)?.is_empty() {
            return Ok(None);
        }
        return Err(blocked(
            "Explicit native source decision mapping is required",
        ));
    };
    let graph = super::decision_graph::get(conn, card)?
        .ok_or_else(|| blocked("Native decision graph missing"))?;
    super::decision_graph::require_spec_ready(conn, card)?;
    for node in graph.graph.nodes.iter().filter(|n| n.blocking) {
        let fresh:bool=conn.query_row("SELECT EXISTS(SELECT 1 FROM workflow_board_decision_graph_resolutions WHERE card_id=?1 AND decision_id=?2 AND invalidated=0 AND resolution_revision>?3)",params![card,node.decision_id,subject.mapping_revision],|r|r.get(0)).map_err(sql)?;
        if !fresh {
            return Err(blocked(
                "Source decision requires a fresh native resolution after mapping",
            ));
        }
    }
    Ok(Some(subject))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_source_preserves_graph_and_never_uses_historical_resolution() -> Result<()> {
        let decision: Decision = serde_json::from_value(serde_json::json!({
            "id":"D2","statement":"Historical choice","status":"accepted",
            "planning":{"id":"D2","name":"Storage","question":"Which store?","kind":"fact","blocking":true,"prerequisiteIds":["D1"],"evidence":[],"options":[{"id":"local","label":"Local","consequence":"One host"}],"resolution":{"disposition":"deferred","response":"Later","resolvedAt":"2026-11-28T01:02:03Z"}}
        })).map_err(|_| blocked("fixture"))?;
        let node = source_node(&decision)?;
        assert!(node.blocking);
        assert_eq!(
            node.kind,
            legion_contracts::workflow_board::WorkflowDecisionKind::Fact
        );
        assert_eq!(node.prerequisite_ids, ["D1"]);
        let mut missing = decision.clone();
        missing.planning = None;
        assert!(source_node(&missing).is_err());
        let mut mismatch = decision;
        mismatch.id = "foreign".into();
        assert!(source_node(&mismatch).is_err());
        Ok(())
    }
}
