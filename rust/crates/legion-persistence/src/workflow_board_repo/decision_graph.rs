use super::decision_delegation::DecisionPrincipal;
use super::invalidation::{
    RevisionWrite, insert_revision_ledger_with_actor, stale_approvals_for_gates,
    stale_downstream_evidence,
};
use super::invalidation_digests::compute_prefixed_sha256 as digest;
use super::{WorkflowBoardRepoError as Error, WriteTx};
use legion_contracts::permissions::EnvironmentScope;
use legion_contracts::workflow_board::{
    WorkflowBoardSetDecisionGraphInput as Input, WorkflowDecisionGraph as Graph,
    WorkflowDecisionGraphRecord as Record,
};
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::{BTreeMap, BTreeSet};

type Result<T> = std::result::Result<T, Error>;
fn invalid(message: impl Into<String>) -> Error {
    Error::PreconditionFailed(message.into())
}
fn sql(source: rusqlite::Error) -> Error {
    Error::Sqlite {
        operation: "decision_graph",
        source,
    }
}
fn encode<T: serde::Serialize>(value: &T) -> Result<String> {
    serde_json::to_string(value).map_err(|source| Error::Json {
        operation: "decision_graph",
        source,
    })
}

pub fn get(conn: &Connection, card: &str) -> Result<Option<Record>> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT record_json FROM workflow_board_decision_graphs WHERE card_id=?1",
            [card],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql)?;
    raw.map(|raw| {
        let record: Record = serde_json::from_str(&raw).map_err(|source| Error::Json {
            operation: "read_decision_graph",
            source,
        })?;
        if digest(encode(&record.graph)?.as_bytes()) != record.digest {
            return Err(invalid(
                "Decision graph digest does not match its persisted content",
            ));
        }
        validate(conn, card, &record.graph, &BTreeSet::new())?;
        Ok(record)
    })
    .transpose()
}

pub(super) fn validate(
    conn: &Connection,
    card: &str,
    graph: &Graph,
    proposed: &BTreeSet<String>,
) -> Result<()> {
    if graph.nodes.is_empty() || graph.nodes.len() > 128 || encode(graph)?.len() > 128 * 1024 {
        return Err(invalid("Decision graph requires 1–128 bounded nodes"));
    }
    let mut query = conn
        .prepare("SELECT decision_id FROM workflow_board_decisions WHERE card_id=?1")
        .map_err(sql)?;
    let mut ids: BTreeSet<String> = query
        .query_map([card], |row| row.get(0))
        .map_err(sql)?
        .collect::<std::result::Result<_, _>>()
        .map_err(sql)?;
    ids.extend(proposed.iter().cloned());
    validate_nodes(graph, &ids)
}

pub(super) fn validate_proposed_graph(graph: &Graph) -> Result<()> {
    let ids = graph.nodes.iter().map(|n| n.decision_id.clone()).collect();
    validate_nodes(graph, &ids)
}

fn validate_nodes(graph: &Graph, ids: &BTreeSet<String>) -> Result<()> {
    if graph.nodes.is_empty() || graph.nodes.len() > 128 || encode(graph)?.len() > 128 * 1024 {
        return Err(invalid("Decision graph requires 1–128 bounded nodes"));
    }
    let mut nodes = BTreeMap::new();
    let mut edges = 0;
    for node in &graph.nodes {
        if node.decision_id.is_empty()
            || node.decision_id.trim() != node.decision_id
            || node.decision_id.len() > 256
            || !ids.contains(&node.decision_id)
            || nodes.insert(node.decision_id.as_str(), node).is_some()
        {
            return Err(invalid(
                "Decision graph node IDs must identify unique existing same-card decisions",
            ));
        }
        let unique: BTreeSet<_> = node.prerequisite_ids.iter().collect();
        edges += unique.len();
        if unique.len() != node.prerequisite_ids.len()
            || node.prerequisite_ids.len() > 128
            || unique
                .iter()
                .any(|id| id.as_str() == node.decision_id || !ids.contains(*id))
        {
            return Err(invalid(
                "Decision prerequisites must be unique existing same-card decisions without self references",
            ));
        }
    }
    if nodes.len() != ids.len() || edges > 1024 {
        return Err(invalid(
            "Decision graph must cover every current decision within 1024 edges",
        ));
    }
    let mut done = BTreeSet::new();
    let mut active = BTreeSet::new();
    for id in nodes.keys() {
        visit(id, &nodes, &mut active, &mut done)?;
    }
    Ok(())
}

fn visit<'a>(
    id: &'a str,
    nodes: &BTreeMap<&'a str, &'a legion_contracts::workflow_board::WorkflowDecisionGraphNode>,
    active: &mut BTreeSet<&'a str>,
    done: &mut BTreeSet<&'a str>,
) -> Result<()> {
    if active.contains(id) {
        return Err(invalid("Decision prerequisites contain a cycle"));
    }
    if done.contains(id) {
        return Ok(());
    }
    active.insert(id);
    for prerequisite in &nodes[id].prerequisite_ids {
        visit(prerequisite, nodes, active, done)?;
    }
    active.remove(id);
    done.insert(id);
    Ok(())
}

pub fn preflight(
    conn: &Connection,
    input: &Input,
    actor: DecisionPrincipal<'_>,
    now: &str,
) -> Result<()> {
    preflight_with_source_ids(conn, input, actor, now, &BTreeSet::new())
}

pub(super) fn preflight_with_source_ids(
    conn: &Connection,
    input: &Input,
    actor: DecisionPrincipal<'_>,
    now: &str,
    proposed: &BTreeSet<String>,
) -> Result<()> {
    let millis = crate::ownership::parse_iso8601_utc_millis(now)
        .ok_or_else(|| invalid("Decision graph timestamp is invalid"))?;
    if !crate::auth_records::active_human_session_grants(
        conn,
        actor.subject,
        actor.session,
        EnvironmentScope::OrchestrationOperate,
        millis,
    )
    .map_err(|_| invalid("Decision graph authority cannot be verified"))?
    {
        return Err(invalid(
            "Decision graph requires a current authenticated human operate grant",
        ));
    }
    let card = super::cards::load_card_row(conn, input.card_id.as_str())?;
    let project_current:bool=conn.query_row("SELECT EXISTS(SELECT 1 FROM projection_projects WHERE project_id=?1 AND deleted_at IS NULL)",[&card.project_id],|row|row.get(0)).map_err(sql)?;
    if !project_current {
        return Err(invalid("Decision graph project is unavailable"));
    }
    if u64::try_from(card.revision).ok() != Some(input.expected_revision) {
        return Err(Error::RevisionConflict {
            card_id: card.card_id,
            expected_revision: i64::try_from(input.expected_revision).unwrap_or(i64::MAX),
            actual_revision: card.revision,
        });
    }
    if card.stage != "spec"
        || !matches!(card.status.as_str(), "active" | "blocked")
        || card.archived_at.is_some()
    {
        return Err(invalid(
            "Decision graph can only change on an active draft Spec",
        ));
    }
    validate(conn, input.card_id.as_str(), &input.graph, proposed)
}

pub fn record(
    conn: &Connection,
    input: &Input,
    actor: DecisionPrincipal<'_>,
    revision_id: &str,
    now: &str,
) -> Result<Record> {
    let tx = WriteTx::begin(conn)?;
    preflight(conn, input, actor, now)?;
    let card = super::cards::load_card_row(conn, input.card_id.as_str())?;
    let revision = card
        .revision
        .checked_add(1)
        .ok_or_else(|| invalid("Card revision overflow"))?;
    let record = Record {
        graph: input.graph.clone(),
        digest: digest(encode(&input.graph)?.as_bytes()),
        recorded_by: actor.subject.into(),
        recorded_by_session: actor.session.into(),
        recorded_at: now.into(),
        card_revision: u64::try_from(revision).map_err(|_| invalid("Card revision overflow"))?,
    };
    if get(conn, input.card_id.as_str())?.is_some_and(|prior| prior.digest != record.digest) {
        conn.execute(
            "UPDATE workflow_board_decision_graph_resolutions SET invalidated=1 WHERE card_id=?1",
            [input.card_id.as_str()],
        )
        .map_err(sql)?;
    }
    conn.execute("INSERT INTO workflow_board_decision_graphs(card_id,record_json) VALUES(?1,?2) ON CONFLICT(card_id) DO UPDATE SET record_json=excluded.record_json",params![input.card_id.as_str(),encode(&record)?]).map_err(sql)?;
    conn.execute(
        "UPDATE workflow_board_cards SET revision=?2,updated_at=?3 WHERE card_id=?1",
        params![input.card_id.as_str(), revision, now],
    )
    .map_err(sql)?;
    stale_approvals_for_gates(
        conn,
        input.card_id.as_str(),
        &["spec", "plan", "delivery"],
        "decision_graph_changed",
        now,
    )?;
    stale_downstream_evidence(conn, input.card_id.as_str(), "decision_graph_changed", now)?;
    super::product_decision_dependencies::source_basis_changed(conn, input.card_id.as_str(), now)?;
    insert_revision_ledger_with_actor(
        conn,
        &RevisionWrite {
            revision_id,
            card_id: input.card_id.as_str(),
            revision,
            stage: "spec",
            kind: "exploration_step",
            summary: "Updated decision prerequisite graph",
            spec_digest: card.spec_digest.as_deref(),
            plan_digest: card.plan_digest.as_deref(),
            payload_json: &encode(&record)?,
            now,
        },
        "client",
    )?;
    tx.commit()?;
    Ok(record)
}

fn accepted_answer(conn: &Connection, card: &str, id: &str) -> Result<Option<String>> {
    let row: Option<(String,String)> = conn.query_row("SELECT answer,COALESCE(last_action,'') FROM workflow_board_decisions WHERE card_id=?1 AND decision_id=?2 AND status IN ('resolved','accepted') AND length(trim(answer))>0",params![card,id],|row|Ok((row.get(0)?,row.get(1)?))).optional().map_err(sql)?;
    let Some((answer, action)) = row else {
        return Ok(None);
    };
    if action != "edit" {
        let native:bool=conn.query_row("SELECT EXISTS(SELECT 1 FROM workflow_board_decision_graph_resolutions WHERE card_id=?1 AND decision_id=?2 AND invalidated=0 AND answer_digest=?3)",params![card,id,digest(answer.trim().as_bytes())],|row|row.get(0)).map_err(sql)?;
        if !native {
            return Ok(None);
        }
    }
    Ok(Some(answer))
}

fn prerequisite_digest(
    conn: &Connection,
    card: &str,
    record: &Record,
    id: &str,
    memo: &mut BTreeMap<String, bool>,
) -> Result<Option<String>> {
    let node = record
        .graph
        .nodes
        .iter()
        .find(|node| node.decision_id == id)
        .ok_or_else(|| invalid("Decision is outside its governing graph"))?;
    let mut prerequisites = Vec::new();
    for prerequisite in &node.prerequisite_ids {
        if !current(conn, card, record, prerequisite, memo)? {
            return Ok(None);
        }
        let answer = accepted_answer(conn, card, prerequisite)?
            .ok_or_else(|| invalid("Prerequisite answer is unavailable"))?;
        let revision:i64=conn.query_row("SELECT resolution_revision FROM workflow_board_decision_graph_resolutions WHERE card_id=?1 AND decision_id=?2",params![card,prerequisite],|row|row.get(0)).map_err(sql)?;
        prerequisites.push((prerequisite, digest(answer.trim().as_bytes()), revision));
    }
    Ok(Some(digest(encode(&prerequisites)?.as_bytes())))
}

fn current(
    conn: &Connection,
    card: &str,
    record: &Record,
    id: &str,
    memo: &mut BTreeMap<String, bool>,
) -> Result<bool> {
    if let Some(current) = memo.get(id) {
        return Ok(*current);
    }
    let Some(answer) = accepted_answer(conn, card, id)? else {
        return Ok(false);
    };
    let Some(prerequisites) = prerequisite_digest(conn, card, record, id, memo)? else {
        return Ok(false);
    };
    let bound:Option<(String,String,String)>=conn.query_row("SELECT graph_digest,answer_digest,prerequisite_digest FROM workflow_board_decision_graph_resolutions WHERE card_id=?1 AND decision_id=?2 AND invalidated=0",params![card,id],|row|Ok((row.get(0)?,row.get(1)?,row.get(2)?))).optional().map_err(sql)?;
    let valid = bound
        == Some((
            record.digest.clone(),
            digest(answer.trim().as_bytes()),
            prerequisites,
        ));
    memo.insert(id.into(), valid);
    Ok(valid)
}

pub fn require_prerequisites(conn: &Connection, card: &str, id: &str) -> Result<()> {
    let Some(record) = get(conn, card)? else {
        return Ok(());
    };
    if prerequisite_digest(conn, card, &record, id, &mut BTreeMap::new())?.is_none() {
        return Err(invalid(format!(
            "Decision {id} requires current accepted prerequisite answers"
        )));
    }
    Ok(())
}

pub(crate) fn resolution_current(conn: &Connection, card: &str, id: &str) -> Result<bool> {
    let Some(record) = get(conn, card)? else {
        return Ok(true);
    };
    current(conn, card, &record, id, &mut BTreeMap::new())
}

pub fn bind_resolution(conn: &Connection, card: &str, id: &str) -> Result<()> {
    let Some(record) = get(conn, card)? else {
        return Ok(());
    };
    if current(conn, card, &record, id, &mut BTreeMap::new())? {
        return Ok(());
    }
    let prerequisites = prerequisite_digest(conn, card, &record, id, &mut BTreeMap::new())?
        .ok_or_else(|| invalid("Decision prerequisites became noncurrent"))?;
    let answer = accepted_answer(conn, card, id)?
        .ok_or_else(|| invalid("Decision answer is not a current native resolution"))?;
    let revision = super::cards::load_card_row(conn, card)?
        .revision
        .checked_add(1)
        .ok_or_else(|| invalid("Decision resolution revision overflow"))?;
    conn.execute("INSERT INTO workflow_board_decision_graph_resolutions(card_id,decision_id,graph_digest,answer_digest,prerequisite_digest,resolution_revision) VALUES(?1,?2,?3,?4,?5,?6) ON CONFLICT(card_id,decision_id) DO UPDATE SET graph_digest=excluded.graph_digest,answer_digest=excluded.answer_digest,prerequisite_digest=excluded.prerequisite_digest,resolution_revision=excluded.resolution_revision,invalidated=0",params![card,id,record.digest,digest(answer.trim().as_bytes()),prerequisites,revision]).map_err(sql)?;
    Ok(())
}

pub fn require_spec_ready(conn: &Connection, card: &str) -> Result<bool> {
    let Some(record) = get(conn, card)? else {
        return Ok(false);
    };
    let mut memo = BTreeMap::new();
    for node in record.graph.nodes.iter().filter(|node| node.blocking) {
        if !current(conn, card, &record, &node.decision_id, &mut memo)? {
            return Err(invalid(format!(
                "Blocking decision {} is open, deferred, historical or stale",
                node.decision_id
            )));
        }
    }
    Ok(true)
}

pub fn bind_approval(conn: &Connection, card: &str, approval: &str) -> Result<()> {
    if let Some(record) = get(conn, card)? {
        require_spec_ready(conn, card)?;
        conn.execute("INSERT INTO workflow_board_decision_graph_approvals(approval_id,card_id,graph_digest) VALUES(?1,?2,?3)",params![approval,card,record.digest]).map_err(sql)?;
    }
    Ok(())
}

pub fn require_approved(conn: &Connection, card: &str) -> Result<()> {
    let Some(record) = get(conn, card)? else {
        return Ok(());
    };
    require_spec_ready(conn, card)?;
    let bound:bool=conn.query_row("SELECT EXISTS(SELECT 1 FROM workflow_board_approvals a JOIN workflow_board_decision_graph_approvals g ON g.approval_id=a.id AND g.card_id=a.card_id WHERE a.card_id=?1 AND a.gate='spec' AND a.status='valid' AND g.graph_digest=?2 AND a.spec_digest=(SELECT spec_digest FROM workflow_board_cards WHERE card_id=?1))",params![card,record.digest],|row|row.get(0)).map_err(sql)?;
    if !bound {
        return Err(invalid(
            "Current Spec approval does not bind this decision graph",
        ));
    }
    Ok(())
}
