use super::{WorkflowBoardRepoError as Error, invalidation_digests::compute_prefixed_sha256};
use legion_contracts::workflow_board::product::ProductRequirement;
use rusqlite::{Connection, OptionalExtension as _, params};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

type Result<T> = std::result::Result<T, Error>;
fn blocked() -> Error {
    Error::PreconditionFailed("Requirement source decisions changed or lack a locally reviewed immutable basis. Save, submit and accept a new Product proposal before approving or dispatching dependent work.".into())
}
fn sql(source: rusqlite::Error) -> Error {
    Error::Sqlite {
        operation: "product_requirement_decision_sources",
        source,
    }
}
fn encode(value: &impl Serialize) -> Result<String> {
    serde_json::to_string(value).map_err(|source| Error::Json {
        operation: "product_requirement_decision_sources",
        source,
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Binding {
    requirement_id: String,
    capability_id: String,
    card_id: String,
    decision_id: String,
    status: String,
    answer: Option<String>,
    commitment_epoch: i64,
    graph_digest: Option<String>,
    resolution_epoch: Option<i64>,
    graph_current: bool,
    native_commitment: bool,
}

fn capture(conn: &Connection, project: &str, baseline: &str) -> Result<Vec<Binding>> {
    let requirements:Vec<String> = conn.prepare_cached("SELECT v.content_json FROM product_baseline_members m JOIN product_member_versions v ON v.project_id=m.project_id AND v.kind=m.kind AND v.member_id=m.member_id AND v.digest=m.digest WHERE m.project_id=?1 AND m.baseline_id=?2 AND m.kind='requirement' ORDER BY m.member_id").map_err(sql)?.query_map(params![project,baseline],|row|row.get(0)).map_err(sql)?.collect::<rusqlite::Result<_>>().map_err(sql)?;
    let mut bindings = vec![];
    let previous = frozen(conn, project, baseline)?;
    let mut sources = BTreeMap::<(String, String), Binding>::new();
    for raw in requirements {
        let requirement: ProductRequirement = serde_json::from_str(&raw).map_err(|_| blocked())?;
        for link in requirement.decision_links {
            if bindings.len() == 256 {
                return Err(blocked());
            }
            let key = (link.card_id.clone(), link.decision_id.clone());
            if let Some(source) = sources.get(&key) {
                let mut binding = source.clone();
                binding.requirement_id.clone_from(&requirement.id);
                binding.capability_id.clone_from(&requirement.capability_id);
                bindings.push(binding);
                continue;
            }
            let (status,answer,epoch,mut native_commitment):(String,Option<String>,i64,bool)=conn.query_row("SELECT d.status,d.answer,COALESCE(e.epoch,0),i.card_id IS NULL OR COALESCE(e.epoch,0)>0 OR COALESCE(d.last_action='edit' AND d.round_index IS NOT NULL AND julianday(d.updated_at)>julianday(i.last_synced_at),0) FROM workflow_board_decisions d JOIN workflow_board_cards c ON c.card_id=d.card_id LEFT JOIN workflow_board_decision_commitment_epochs e ON e.card_id=d.card_id AND e.decision_id=d.decision_id LEFT JOIN workflow_board_cli_imports i ON i.card_id=d.card_id WHERE c.project_id=?1 AND c.archived_at IS NULL AND d.card_id=?2 AND d.decision_id=?3 AND (d.answer IS NULL OR length(CAST(d.answer AS BLOB))<=65536)",params![project,link.card_id,link.decision_id],|row|Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?))).optional().map_err(sql)?.ok_or_else(blocked)?;
            native_commitment |= previous.as_ref().is_some_and(|rows| {
                rows.iter().any(|row| {
                    row.native_commitment
                        && row.card_id == link.card_id
                        && row.decision_id == link.decision_id
                        && row.status == status
                        && row.answer == answer
                        && row.commitment_epoch == epoch
                })
            });
            let graph = super::decision_graph::get(conn, &link.card_id)?;
            let (resolution_epoch, graph_current) = if graph.is_some() {
                let epoch=conn.query_row("SELECT resolution_revision FROM workflow_board_decision_graph_resolutions WHERE card_id=?1 AND decision_id=?2",params![link.card_id,link.decision_id],|row|row.get(0)).optional().map_err(sql)?;
                (
                    epoch,
                    super::decision_graph::resolution_current(
                        conn,
                        &link.card_id,
                        &link.decision_id,
                    )?,
                )
            } else {
                (None, true)
            };
            let binding = Binding {
                requirement_id: requirement.id.clone(),
                capability_id: requirement.capability_id.clone(),
                card_id: link.card_id,
                decision_id: link.decision_id,
                status,
                answer,
                commitment_epoch: epoch,
                graph_digest: graph.map(|record| record.digest),
                resolution_epoch,
                graph_current,
                native_commitment,
            };
            sources.insert(key, binding.clone());
            bindings.push(binding);
        }
    }
    if encode(&bindings)?.len() > 2 * 1024 * 1024 {
        return Err(blocked());
    }
    Ok(bindings)
}

fn frozen(conn: &Connection, project: &str, baseline: &str) -> Result<Option<Vec<Binding>>> {
    let row:Option<(String,String)>=conn.query_row("SELECT digest,bindings_json FROM product_requirement_decision_bindings WHERE project_id=?1 AND baseline_id=?2",params![project,baseline],|row|Ok((row.get(0)?,row.get(1)?))).optional().map_err(sql)?;
    row.map(|(digest, raw)| {
        if raw.len() > 2 * 1024 * 1024 || compute_prefixed_sha256(raw.as_bytes()) != digest {
            return Err(blocked());
        }
        serde_json::from_str::<Vec<Binding>>(&raw).map_err(|_| blocked())
    })
    .transpose()
}

pub(super) fn revision_basis(
    conn: &Connection,
    project: &str,
    card: &str,
    decision: &str,
) -> Result<Option<(String, String, String, String)>> {
    let baseline: Option<(String, String)> = conn.query_row("SELECT b.baseline_id,b.digest FROM product_target_state s JOIN product_intent_baselines b ON b.project_id=s.project_id AND b.baseline_id=s.accepted_baseline_id WHERE s.project_id=?1", [project], |r| Ok((r.get(0)?,r.get(1)?))).optional().map_err(sql)?;
    let Some((baseline, digest)) = baseline else {
        return Ok(None);
    };
    let Some(previous) = frozen(conn, project, &baseline)? else {
        return Ok(None);
    };
    let Some(binding) = previous
        .iter()
        .find(|b| b.card_id == card && b.decision_id == decision)
    else {
        return Ok(None);
    };
    if !matches!(binding.status.as_str(), "accepted" | "resolved") || !binding.native_commitment {
        return Ok(None);
    }
    let answer = binding
        .answer
        .clone()
        .filter(|a| !a.trim().is_empty())
        .ok_or_else(blocked)?;
    let current = capture(conn, project, &baseline)?;
    if current != previous || !binding.graph_current {
        return Err(blocked());
    }
    Ok(Some((
        baseline,
        digest,
        answer,
        compute_prefixed_sha256(encode(&previous)?.as_bytes()),
    )))
}

pub(crate) fn freeze_submission(conn: &Connection, project: &str, baseline: &str) -> Result<()> {
    let raw = encode(&capture(conn, project, baseline)?)?;
    conn.execute("INSERT INTO product_requirement_decision_bindings(project_id,baseline_id,digest,bindings_json) VALUES(?1,?2,?3,?4)",params![project,baseline,compute_prefixed_sha256(raw.as_bytes()),raw]).map_err(sql)?;
    Ok(())
}

pub(crate) fn require_submission(conn: &Connection, project: &str, baseline: &str) -> Result<()> {
    reviewed_binding(conn, project, baseline).map(|_| ())
}

fn reviewed_binding(conn: &Connection, project: &str, baseline: &str) -> Result<Vec<Binding>> {
    let current = capture(conn, project, baseline)?;
    if current.is_empty() {
        return Ok(current);
    }
    if frozen(conn, project, baseline)?.as_ref() != Some(&current) {
        return Err(blocked());
    }
    Ok(current)
}

pub(crate) fn require_current(conn: &Connection, project: &str, baseline: &str) -> Result<()> {
    if reviewed_binding(conn, project, baseline)?
        .iter()
        .any(|binding| {
            !matches!(binding.status.as_str(), "resolved" | "accepted")
                || binding
                    .answer
                    .as_deref()
                    .is_none_or(|answer| answer.trim().is_empty())
                || !binding.graph_current
                || !binding.native_commitment
        })
    {
        return Err(blocked());
    }
    Ok(())
}

pub(crate) fn commitment_changed(
    conn: &Connection,
    card: &str,
    decision: &str,
    now: &str,
) -> Result<()> {
    conn.execute("INSERT INTO workflow_board_decision_commitment_epochs(card_id,decision_id,epoch) VALUES(?1,?2,1) ON CONFLICT(card_id,decision_id) DO UPDATE SET epoch=epoch+1",params![card,decision]).map_err(sql)?;
    source_basis_changed(conn, card, now)
}

pub(crate) fn source_basis_changed(conn: &Connection, card: &str, now: &str) -> Result<()> {
    let project: String = conn
        .query_row(
            "SELECT project_id FROM workflow_board_cards WHERE card_id=?1",
            [card],
            |row| row.get(0),
        )
        .map_err(sql)?;
    let baseline: Option<String> = conn
        .query_row(
            "SELECT accepted_baseline_id FROM product_target_state WHERE project_id=?1",
            [&project],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql)?
        .flatten();
    let Some(baseline) = baseline else {
        return Ok(());
    };
    let current = capture(conn, &project, &baseline)?;
    if current.is_empty() {
        return Ok(());
    }
    let previous = frozen(conn, &project, &baseline)?;
    let referenced = current.iter().any(|binding| binding.card_id == card);
    if referenced && previous.as_ref() != Some(&current) {
        super::product_governance::invalidate_linked_product_dependencies(
            conn,
            &project,
            "product_requirement_decision_changed",
            now,
        )?;
    }
    Ok(())
}
