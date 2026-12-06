//! Product scope bound to a linked workflow plan approval.

use legion_contracts::workflow_board::{
    WorkflowBoardPlanDocument, WorkflowBoardPlanningStrategy, WorkflowBoardStrategyMetadata,
};
use rusqlite::{Connection, OptionalExtension as _, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::WorkflowBoardRepoError;
use super::invalidate_plan_approval;
use super::invalidation_digests::compute_prefixed_sha256;

/// Requires current whole-system Design for explicitly governed greenfield construction.
pub fn validate_greenfield_system_design(
    conn: &Connection,
    planning: &super::types_m2::CardPlanningDetail,
    task_id: &str,
) -> Result<(), WorkflowBoardRepoError> {
    let card = &planning.card_detail.card;
    let marked = system_design_required(conn, &card.card_id)?;
    if !marked
        && (card.intake_goal.as_deref() != Some("greenfield")
            || current_product_governance_binding(conn, &card.card_id)?.is_none())
    {
        return Ok(());
    }
    if bounded_pre_design_probe(planning, task_id).is_some() {
        return Ok(());
    }
    let design = crate::product_design_repo::get_design(conn, &card.project_id)
        .map_err(|error| WorkflowBoardRepoError::InvalidStateTransition(format!(
            "Cannot verify system design. Open Design and resolve its state before starting this task: {error}"
        )))?;
    if design.accepted.is_some_and(|accepted| {
        accepted.baseline_current
            && accepted.status
                == legion_contracts::workflow_board::product::ProductTargetStatus::Accepted
            && accepted.structural_issues.is_empty()
            && accepted.review.is_some()
    }) {
        return Ok(());
    }
    Err(WorkflowBoardRepoError::InvalidStateTransition(
        "Greenfield construction requires accepted system design for the current product baseline. Open Design, complete the applicable coverage and review, and accept it before starting this task.".to_owned(),
    ))
}

fn bounded_pre_design_probe(
    planning: &super::types_m2::CardPlanningDetail,
    task_id: &str,
) -> Option<()> {
    let card = &planning.card_detail.card;
    let plan: WorkflowBoardPlanDocument = serde_json::from_str(card.plan_json.as_deref()?).ok()?;
    let metadata = plan.strategy_metadata.as_ref()?;
    let relational = planning.plan_design.as_ref()?;
    let relational_metadata: WorkflowBoardStrategyMetadata =
        serde_json::from_str(&relational.strategy_metadata_json).ok()?;
    if plan.strategy != Some(WorkflowBoardPlanningStrategy::RiskFirst)
        || relational.strategy != "risk-first"
        || &relational_metadata != metadata
        || plan.plan_digest.is_none()
        || plan.plan_digest != card.plan_digest
        || metadata.probe_task_id.as_deref() != Some(task_id)
        || metadata
            .uncertainty
            .as_deref()
            .is_none_or(|text| text.trim().is_empty())
    {
        return None;
    }
    let exit = metadata.probe_exit_criterion()?;
    let check = plan
        .checks
        .iter()
        .find(|candidate| candidate.id == exit.check_id)?;
    let stored = planning
        .planned_checks
        .iter()
        .find(|candidate| candidate.check_id == exit.check_id)?;
    let argv: Vec<String> = serde_json::from_str(&stored.argv_json).ok()?;
    let mut owners = plan.tasks.iter().filter(|task| {
        task.verification_commands
            .as_ref()
            .is_some_and(|commands| commands.contains(&argv))
    });
    (exit.expected_exit_code == 0
        && argv == check.argv
        && check
            .owner_task_id
            .as_deref()
            .is_none_or(|owner| owner == task_id)
        && owners.next().is_some_and(|owner| owner.task_id == task_id)
        && owners.next().is_none())
    .then_some(())
}

fn system_design_required(
    conn: &Connection,
    card_id: &str,
) -> Result<bool, WorkflowBoardRepoError> {
    conn.query_row(
        "SELECT system_design_required FROM workflow_board_cards WHERE card_id = ?1",
        [card_id],
        |row| row.get(0),
    )
    .map_err(sql_error("load_system_design_requirement"))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductGovernanceBinding {
    pub baseline_id: String,
    pub link_set_digest: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct CapabilityLink<'a> {
    capability_id: &'a str,
    capability_digest: &'a str,
}

/// Captures current accepted intent and links, or `None` for an unlinked legacy card.
pub fn current_product_governance_binding(
    conn: &Connection,
    card_id: &str,
) -> Result<Option<ProductGovernanceBinding>, WorkflowBoardRepoError> {
    let project_id: String = conn
        .query_row(
            "SELECT project_id FROM workflow_board_cards WHERE card_id = ?1",
            [card_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql_error("load_product_governance_project"))?
        .ok_or_else(|| WorkflowBoardRepoError::CardNotFound {
            card_id: card_id.to_owned(),
        })?;
    let accepted_baseline_id: Option<String> = conn
        .query_row(
            "SELECT accepted_baseline_id FROM product_target_state WHERE project_id = ?1",
            [&project_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql_error("load_product_governance_baseline"))?
        .flatten();
    let mut statement = conn
        .prepare_cached(
            "SELECT capability_id, capability_digest FROM product_card_capabilities
             WHERE project_id = ?1 AND card_id = ?2 ORDER BY capability_id",
        )
        .map_err(sql_error("prepare_product_governance_links"))?;
    let links = statement
        .query_map(params![project_id, card_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(sql_error("query_product_governance_links"))?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(sql_error("read_product_governance_links"))?;
    if links.is_empty()
        && (!system_design_required(conn, card_id)? || accepted_baseline_id.is_none())
    {
        return Ok(None);
    }
    let baseline_id = accepted_baseline_id.ok_or_else(|| {
        WorkflowBoardRepoError::PreconditionFailed(
            "linked product scope has no accepted baseline; relink before plan approval".to_owned(),
        )
    })?;
    for (capability_id, digest) in &links {
        let current_member: bool = conn
            .query_row(
                "SELECT EXISTS (
                   SELECT 1 FROM product_baseline_members
                   WHERE project_id = ?1 AND baseline_id = ?2 AND kind = 'capability'
                     AND member_id = ?3 AND digest = ?4
                 )",
                params![project_id, baseline_id, capability_id, digest],
                |row| row.get(0),
            )
            .map_err(sql_error("validate_product_governance_link"))?;
        if !current_member {
            return Err(WorkflowBoardRepoError::PreconditionFailed(format!(
                "linked capability `{capability_id}` is stale against accepted product baseline; relink it before plan approval"
            )));
        }
    }
    super::product_decision_dependencies::require_current(conn, &project_id, &baseline_id)?;
    let canonical_links = links
        .iter()
        .map(|(capability_id, capability_digest)| CapabilityLink {
            capability_id,
            capability_digest,
        })
        .collect::<Vec<_>>();
    let link_json =
        serde_json::to_vec(&canonical_links).map_err(|source| WorkflowBoardRepoError::Json {
            operation: "serialize_product_governance_links",
            source,
        })?;
    Ok(Some(ProductGovernanceBinding {
        baseline_id,
        link_set_digest: compute_prefixed_sha256(&link_json),
    }))
}

/// Rejects a plan approval when its accepted baseline or capability links have changed.
pub fn validate_approval_product_governance(
    conn: &Connection,
    card_id: &str,
    metadata_json: &str,
) -> Result<(), WorkflowBoardRepoError> {
    let metadata: Value =
        serde_json::from_str(metadata_json).map_err(|source| WorkflowBoardRepoError::Json {
            operation: "parse_plan_product_governance",
            source,
        })?;
    let approved = match metadata.get("productGovernance") {
        Some(value) => serde_json::from_value::<Option<ProductGovernanceBinding>>(value.clone())
            .map_err(|source| WorkflowBoardRepoError::Json {
                operation: "decode_plan_product_governance",
                source,
            })?,
        None => None,
    };
    let current = current_product_governance_binding(conn, card_id)?;
    if approved != current {
        return Err(WorkflowBoardRepoError::PreconditionFailed(
            "product baseline or capability links changed after plan approval; return to Plan and reapprove before dispatch or acceptance".to_owned(),
        ));
    }
    Ok(())
}

pub fn is_requirement_decision_source(
    conn: &Connection,
    card: &str,
) -> Result<bool, WorkflowBoardRepoError> {
    conn.query_row("SELECT EXISTS(SELECT 1 FROM workflow_board_cards c JOIN product_target_state s ON s.project_id=c.project_id JOIN product_baseline_members m ON m.project_id=s.project_id AND m.baseline_id=s.accepted_baseline_id AND m.kind='requirement' JOIN product_member_versions v ON v.project_id=m.project_id AND v.kind=m.kind AND v.member_id=m.member_id AND v.digest=m.digest JOIN json_each(v.content_json,'$.decisionLinks') link WHERE c.card_id=?1 AND json_extract(link.value,'$.cardId')=c.card_id)",[card],|row|row.get(0)).map_err(sql_error("requirement_source_dispatch_scope"))
}

/// Validates the latest live plan approval at a task or Ship receipt write boundary.
pub fn validate_current_plan_product_governance(
    conn: &Connection,
    card_id: &str,
) -> Result<(), WorkflowBoardRepoError> {
    super::cli_adoption_plan_mapping::require_approved(conn, card_id)?;
    super::decision_graph::require_approved(conn, card_id)?;
    let current = current_product_governance_binding(conn, card_id)?;
    let metadata_json: Option<String> = conn
        .query_row(
            "SELECT metadata_json FROM workflow_board_approvals
             WHERE card_id = ?1 AND gate = 'plan' AND status = 'valid'
             ORDER BY revision DESC LIMIT 1",
            [card_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql_error("load_current_plan_product_governance"))?;
    match (current, metadata_json) {
        (None, None) => require_no_prior_linked_plan(conn, card_id),
        (_, Some(metadata)) => validate_approval_product_governance(conn, card_id, &metadata),
        (Some(_), None) => Err(WorkflowBoardRepoError::PreconditionFailed(
            "linked product scope requires a current plan approval before dispatch or acceptance"
                .to_owned(),
        )),
    }
}

pub fn approval_metadata_with_product_governance(
    conn: &Connection,
    card_id: &str,
    metadata: Value,
) -> Result<Value, WorkflowBoardRepoError> {
    let binding = current_product_governance_binding(conn, card_id)?;
    if binding.is_none() {
        require_no_prior_linked_plan(conn, card_id)?;
    }
    let mut metadata = metadata;
    let fields = metadata.as_object_mut().ok_or_else(|| {
        WorkflowBoardRepoError::InvalidInput(
            "plan approval metadata must be a JSON object".to_owned(),
        )
    })?;
    fields.insert("productGovernance".to_owned(), json!(binding));
    Ok(metadata)
}

fn require_no_prior_linked_plan(
    conn: &Connection,
    card_id: &str,
) -> Result<(), WorkflowBoardRepoError> {
    let prior_metadata: Option<String> = conn
        .query_row(
            "SELECT metadata_json FROM workflow_board_approvals
             WHERE card_id = ?1 AND gate = 'plan' ORDER BY revision DESC LIMIT 1",
            [card_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql_error("load_prior_plan_product_governance"))?;
    if prior_metadata
        .as_deref()
        .map(approval_binding_from_metadata)
        .transpose()?
        .flatten()
        .is_some()
    {
        return Err(WorkflowBoardRepoError::PreconditionFailed(
            "a previously linked product scope cannot be cleared by unlinking; relink its capability before plan approval, dispatch, or acceptance".to_owned(),
        ));
    }
    Ok(())
}

fn approval_binding_from_metadata(
    metadata_json: &str,
) -> Result<Option<ProductGovernanceBinding>, WorkflowBoardRepoError> {
    let metadata: Value =
        serde_json::from_str(metadata_json).map_err(|source| WorkflowBoardRepoError::Json {
            operation: "parse_prior_plan_product_governance",
            source,
        })?;
    match metadata.get("productGovernance") {
        Some(value) => serde_json::from_value::<Option<ProductGovernanceBinding>>(value.clone())
            .map_err(|source| WorkflowBoardRepoError::Json {
                operation: "decode_prior_plan_product_governance",
                source,
            }),
        None => Ok(None),
    }
}

fn sql_error(operation: &'static str) -> impl FnOnce(rusqlite::Error) -> WorkflowBoardRepoError {
    move |source| WorkflowBoardRepoError::Sqlite { operation, source }
}

/// Stales affected plans and evaluated downstream evidence inside the product acceptance tx.
pub fn invalidate_linked_product_governance(
    conn: &Connection,
    project_id: &str,
    now_iso: &str,
) -> Result<(), WorkflowBoardRepoError> {
    invalidate_linked_product_dependencies(conn, project_id, "product_baseline_changed", now_iso)
}

pub(crate) fn invalidate_linked_product_dependencies(
    conn: &Connection,
    project_id: &str,
    reason: &str,
    now_iso: &str,
) -> Result<(), WorkflowBoardRepoError> {
    let mut statement = conn
        .prepare_cached(
            "SELECT c.card_id FROM workflow_board_cards c
             WHERE c.project_id = ?1 AND c.archived_at IS NULL
               AND (c.system_design_required = 1 OR EXISTS (
                   SELECT 1 FROM product_card_capabilities l WHERE l.card_id = c.card_id AND l.project_id = c.project_id
               )) ORDER BY c.card_id",
        )
        .map_err(sql_error("prepare_linked_product_governance"))?;
    let card_ids = statement
        .query_map([project_id], |row| row.get::<_, String>(0))
        .map_err(sql_error("query_linked_product_governance"))?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(sql_error("read_linked_product_governance"))?;
    drop(statement);
    for card_id in card_ids {
        invalidate_plan_approval(conn, &card_id, reason, now_iso)?;
    }
    Ok(())
}
