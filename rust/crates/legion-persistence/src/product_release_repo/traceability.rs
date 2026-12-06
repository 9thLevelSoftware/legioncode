use std::collections::BTreeMap;

use legion_contracts::workflow_board::product::{ProductRequirement, ProductTargetRevision};
use legion_contracts::workflow_board::release::{
    ProductReleaseCandidate, ProductReleaseObservationKind, ProductReleaseObservationResult,
    ProductReleasePhase, ProductReleaseSubjectKind, ProductRequirementCriterionTrace,
    ProductRequirementPlanCriterionRef, ProductRequirementReleaseTrace, ProductRequirementTrace,
    ProductRequirementTraceCursor, ProductRequirementTraceStatus as Status,
    ProductRequirementTraceability, ProductRequirementWorkTrace,
};
use rusqlite::{Connection, OptionalExtension, params};

use crate::product_target_repo::decision_links;
use crate::workflow_board_repo::{
    WorkflowBoardRepoError, product_governance::validate_approval_product_governance,
};

use super::{Result, invalid, latest_observation, real_passed, receipt_current};

const REQUIREMENT_LIMIT: usize = 32;
const DESIGN_LINK_LIMIT: usize = 256;
const WORK_LIMIT: usize = 8;
const PLAN_CRITERION_LIMIT: usize = 8;
const NATIVE_CHECK_LIMIT: usize = 256;
#[path = "traceability_design.rs"]
mod design_dependencies;
#[cfg(test)]
#[path = "traceability_design_tests.rs"]
mod design_tests;
#[path = "traceability_outcomes.rs"]
mod outcomes;
#[cfg(test)]
#[path = "traceability_tests.rs"]
mod tests;

pub(super) fn read(
    conn: &Connection,
    project: &str,
    baseline: &ProductTargetRevision,
    candidate: Option<&ProductReleaseCandidate>,
    after_requirement_id: Option<&str>,
) -> Result<ProductRequirementTraceability> {
    let requirements = &baseline.target.requirements;
    let start = match after_requirement_id {
        Some(id) => {
            requirements
                .iter()
                .position(|r| r.id == id)
                .ok_or_else(|| {
                    invalid("requirement trace cursor is not in the accepted baseline")
                })?
                + 1
        }
        None => 0,
    };
    let end = (start + REQUIREMENT_LIMIT).min(requirements.len());
    let page = &requirements[start..end];
    if page.is_empty() {
        return Ok(ProductRequirementTraceability {
            rows: Vec::new(),
            truncated: false,
            design_truncated: false,
            next_cursor: None,
        });
    }
    let mut rows = Vec::with_capacity(page.len());
    let passive_decisions =
        decision_links::is_portable_restore(conn, project, &baseline.baseline_id)?;
    let mut work = BTreeMap::new();
    let (mut design, design_truncated) = design_links(conn, project, baseline, page)?;
    let dependencies = design_dependencies::read(conn, project, baseline)?;
    let stale = candidate
        .map(|candidate| candidate_stale(conn, project, baseline, candidate))
        .transpose()?
        .unwrap_or(false);

    for requirement in page {
        let direct = design.remove(&requirement.id).unwrap_or_default();
        let (dependency_ids, dependencies_omitted) =
            dependencies.project(&direct, design_truncated);
        let capability = &requirement.capability_id;
        let (cards, work_truncated) = match work.entry(capability) {
            std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::btree_map::Entry::Vacant(entry) => entry.insert(linked_work(
                conn,
                project,
                &baseline.baseline_id,
                capability,
            )?),
        };
        rows.push(ProductRequirementTrace {
            requirement_id: requirement.id.clone(),
            capability_id: capability.clone(),
            decision_links: decision_links::trace(
                conn,
                project,
                &requirement.decision_links,
                passive_decisions,
            )?,
            design_artifact_ids: direct,
            design_dependency_artifact_ids: dependency_ids,
            design_dependencies_omitted: dependencies_omitted,
            work: cards.clone(),
            work_truncated: *work_truncated,
            release: release_trace(candidate, requirement, stale),
        });
    }
    let next_cursor = page
        .last()
        .filter(|_| end < requirements.len())
        .map(|last| ProductRequirementTraceCursor {
            baseline_id: baseline.baseline_id.clone(),
            after_requirement_id: last.id.clone(),
        });
    Ok(ProductRequirementTraceability {
        rows,
        truncated: next_cursor.is_some(),
        design_truncated,
        next_cursor,
    })
}

fn design_links(
    conn: &Connection,
    project: &str,
    baseline: &ProductTargetRevision,
    page: &[ProductRequirement],
) -> Result<(BTreeMap<String, Vec<String>>, bool)> {
    let mut statement = conn.prepare_cached(
        "SELECT link.value, json_extract(artifact.value, '$.id')
         FROM product_design_state state
         JOIN product_design_revisions design ON design.project_id = state.project_id
             AND design.design_id = state.accepted_design_id
         JOIN json_each(design.content_json, '$.artifacts') artifact
         JOIN json_each(artifact.value, '$.requirementIds') link
         WHERE state.project_id = ?1 AND design.baseline_id = ?2
             AND design.baseline_digest = ?3 AND design.accepted_at IS NOT NULL
             AND link.value IN (SELECT value FROM json_each(?4))
         ORDER BY link.value, json_extract(artifact.value, '$.id') LIMIT ?5",
    )?;
    let page_ids: Vec<&str> = page
        .iter()
        .map(|requirement| requirement.id.as_str())
        .collect();
    let pairs: Vec<(String, String)> = statement
        .query_map(
            params![
                project,
                baseline.baseline_id,
                baseline.digest,
                serde_json::to_string(&page_ids)?,
                DESIGN_LINK_LIMIT + 1
            ],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?
        .collect::<rusqlite::Result<_>>()?;
    let truncated = pairs.len() > DESIGN_LINK_LIMIT;
    let mut links = BTreeMap::<_, Vec<_>>::new();
    for (requirement, artifact) in pairs.into_iter().take(DESIGN_LINK_LIMIT) {
        links.entry(requirement).or_default().push(artifact);
    }
    Ok((links, truncated))
}

fn linked_work(
    conn: &Connection,
    project: &str,
    baseline: &str,
    capability: &str,
) -> Result<(Vec<ProductRequirementWorkTrace>, bool)> {
    let mut statement = conn.prepare_cached(
        "SELECT links.card_id
         FROM product_baseline_members member
         JOIN product_card_capabilities links ON links.project_id = member.project_id
             AND links.capability_id = member.member_id AND links.capability_digest = member.digest
         JOIN workflow_board_cards card ON card.card_id = links.card_id
             AND card.project_id = links.project_id
         WHERE member.project_id = ?1 AND member.baseline_id = ?2 AND member.kind = 'capability'
             AND member.member_id = ?3 AND card.archived_at IS NULL
         ORDER BY links.card_id LIMIT ?4",
    )?;
    let cards: Vec<String> = statement
        .query_map(
            params![project, baseline, capability, WORK_LIMIT + 1],
            |row| row.get(0),
        )?
        .collect::<rusqlite::Result<_>>()?;
    let truncated = cards.len() > WORK_LIMIT;
    let work = cards
        .into_iter()
        .take(WORK_LIMIT)
        .map(|card| plan_trace(conn, card))
        .collect::<Result<_>>()?;
    Ok((work, truncated))
}

fn plan_trace(conn: &Connection, card_id: String) -> Result<ProductRequirementWorkTrace> {
    let mut work = ProductRequirementWorkTrace {
        card_id,
        plan_approval_id: None,
        plan_criterion_refs: Vec::new(),
        plan_outcome_refs: Vec::new(),
        plan_trace_gaps: Vec::new(),
        truncated: false,
    };
    let approval: Option<(String, String)> = conn
        .prepare_cached(
            "SELECT approval.id, approval.metadata_json
             FROM workflow_board_approvals approval
             JOIN workflow_board_cards card ON card.card_id = approval.card_id
             WHERE card.card_id = ?1 AND approval.gate = 'plan' AND approval.status = 'valid'
                 AND approval.plan_digest = card.plan_digest AND approval.tasks_digest = card.tasks_digest
             ORDER BY approval.revision DESC, approval.id LIMIT 1",
        )?
        .query_row([&work.card_id], |row| Ok((row.get(0)?, row.get(1)?)))
        .optional()?;
    let Some((id, metadata)) = approval else {
        let prior: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM workflow_board_approvals WHERE card_id=?1 AND gate='plan')",[&work.card_id],|row|row.get(0))?;
        outcomes::gap(
            &mut work,
            if prior {
                outcomes::Gap::StalePlanApproval
            } else {
                outcomes::Gap::MissingCurrentPlanApproval
            },
            None,
        );
        return Ok(work);
    };
    match validate_approval_product_governance(conn, &work.card_id, &metadata) {
        Ok(()) => {}
        Err(WorkflowBoardRepoError::PreconditionFailed(_)) => {
            outcomes::gap(&mut work, outcomes::Gap::StaleProductGovernance, None);
            return Ok(work);
        }
        Err(error) => return Err(error.into()),
    }
    let mut statement = conn.prepare_cached(
        "SELECT DISTINCT task.task_id, criterion.criterion_id
         FROM workflow_board_tasks task
         JOIN json_each(task.acceptance_ids_json) reference
         JOIN workflow_board_ac_evidence criterion ON criterion.card_id = task.card_id
             AND criterion.criterion_id = reference.value
         WHERE task.card_id = ?1
         ORDER BY task.task_id, criterion.criterion_id LIMIT ?2",
    )?;
    work.plan_criterion_refs = statement
        .query_map(params![work.card_id, PLAN_CRITERION_LIMIT + 1], |row| {
            Ok(ProductRequirementPlanCriterionRef {
                task_id: row.get(0)?,
                criterion_id: row.get(1)?,
                check_ids: Vec::new(),
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let (native, native_truncated) = native_plan_refs(conn, &work.card_id)?;
    let mut refs = BTreeMap::new();
    for reference in work.plan_criterion_refs.into_iter().chain(native) {
        let ids: &mut Vec<String> = refs
            .entry((reference.task_id, reference.criterion_id))
            .or_default();
        ids.extend(reference.check_ids);
        ids.sort();
        ids.dedup();
        work.truncated |= ids.len() > PLAN_CRITERION_LIMIT;
        ids.truncate(PLAN_CRITERION_LIMIT);
    }
    work.plan_criterion_refs = refs
        .into_iter()
        .map(
            |((task_id, criterion_id), check_ids)| ProductRequirementPlanCriterionRef {
                task_id,
                criterion_id,
                check_ids,
            },
        )
        .collect();
    work.plan_approval_id = Some(id);
    work.truncated |= native_truncated || work.plan_criterion_refs.len() > PLAN_CRITERION_LIMIT;
    work.plan_criterion_refs.truncate(PLAN_CRITERION_LIMIT);
    outcomes::append(conn, &mut work)?;
    Ok(work)
}

fn native_plan_refs(
    conn: &Connection,
    card: &str,
) -> Result<(Vec<ProductRequirementPlanCriterionRef>, bool)> {
    use crate::workflow_board_repo::product_governance::validate_current_plan_product_governance;
    match validate_current_plan_product_governance(conn, card) {
        Ok(()) => {}
        Err(WorkflowBoardRepoError::PreconditionFailed(_)) => return Ok((Vec::new(), false)),
        Err(error) => return Err(error.into()),
    }
    let raw: Option<String> = conn.query_row("SELECT CASE WHEN length(CAST(plan_json AS BLOB)) <= 1048576 THEN plan_json END FROM workflow_board_cards WHERE card_id=?1",[card],|row|row.get(0))?;
    let Some(plan) = raw.and_then(|raw| {
        serde_json::from_str::<legion_contracts::workflow_board::WorkflowBoardPlanDocument>(&raw)
            .ok()
    }) else {
        return Ok((Vec::new(), false));
    };
    if plan.checks.len() > NATIVE_CHECK_LIMIT {
        return Ok((Vec::new(), true));
    }
    let current: bool = conn.query_row("SELECT COALESCE(plan_digest IS NOT NULL AND plan_digest=?2 AND tasks_digest IS NOT NULL AND tasks_digest=?3,0) FROM workflow_board_cards WHERE card_id=?1",params![card,plan.plan_digest,plan.tasks_digest],|row|row.get(0))?;
    if !current {
        return Ok((Vec::new(), false));
    }
    native_relational_refs(conn, card, &plan)
}

fn native_relational_refs(
    conn: &Connection,
    card: &str,
    plan: &legion_contracts::workflow_board::WorkflowBoardPlanDocument,
) -> Result<(Vec<ProductRequirementPlanCriterionRef>, bool)> {
    let ids: Vec<_> = plan.checks.iter().map(|check| &check.id).collect();
    let mut statement=conn.prepare_cached("SELECT checks.check_id,checks.owner_task_id,checks.argv_json,task.verification_commands_json,evidence.criterion_id FROM workflow_board_planned_checks checks JOIN workflow_board_tasks task ON task.card_id=checks.card_id AND task.task_id=checks.owner_task_id JOIN workflow_board_ac_evidence evidence ON evidence.card_id=checks.card_id AND evidence.method='automated' JOIN json_each(CASE WHEN json_valid(evidence.check_ids_json) THEN evidence.check_ids_json ELSE '[]' END) reference ON reference.value=checks.check_id WHERE checks.card_id=?1 AND checks.check_id IN (SELECT value FROM json_each(?2)) AND length(CAST(checks.argv_json AS BLOB))<=65536 AND length(CAST(task.verification_commands_json AS BLOB))<=65536 ORDER BY checks.check_id,evidence.criterion_id LIMIT ?3")?;
    let rows: Vec<(String, String, String, String, String)> = statement
        .query_map(
            params![card, serde_json::to_string(&ids)?, NATIVE_CHECK_LIMIT + 1],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            },
        )?
        .collect::<rusqlite::Result<_>>()?;
    let truncated = rows.len() > NATIVE_CHECK_LIMIT;
    let refs = rows
        .into_iter()
        .take(NATIVE_CHECK_LIMIT)
        .filter_map(|(id, owner, argv, commands, criterion)| {
            if [&id, &owner, &criterion]
                .iter()
                .any(|value| value.len() > 256)
            {
                return None;
            }
            let check = plan.checks.iter().find(|check| {
                check.id == id
                    && check.owner_task_id.as_deref() == Some(owner.as_str())
                    && check.criterion_id.as_deref() == Some(criterion.as_str())
            })?;
            let argv: Vec<String> = serde_json::from_str(&argv).ok()?;
            let commands: Vec<Vec<String>> = serde_json::from_str(&commands).ok()?;
            let task = plan.tasks.iter().find(|task| task.task_id == owner)?;
            if argv != check.argv
                || !commands.contains(&argv)
                || !task
                    .verification_commands
                    .as_ref()
                    .is_some_and(|commands| commands.contains(&argv))
            {
                return None;
            }
            Some(ProductRequirementPlanCriterionRef {
                task_id: owner,
                criterion_id: criterion,
                check_ids: vec![id],
            })
        })
        .collect();
    Ok((refs, truncated))
}

fn candidate_stale(
    conn: &Connection,
    project: &str,
    baseline: &ProductTargetRevision,
    candidate: &ProductReleaseCandidate,
) -> Result<bool> {
    if !candidate.baseline_current
        || candidate.baseline_id != baseline.baseline_id
        || candidate.baseline_digest != baseline.digest
    {
        return Ok(true);
    }
    for receipt in &candidate.content.accepted_change_receipt_ids {
        if !receipt_current(conn, project, receipt)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn release_trace(
    candidate: Option<&ProductReleaseCandidate>,
    requirement: &ProductRequirement,
    stale: bool,
) -> ProductRequirementReleaseTrace {
    let Some(candidate) = candidate else {
        return ProductRequirementReleaseTrace {
            status: Status::MissingCandidate,
            candidate_id: None,
            criteria: Vec::new(),
        };
    };
    let in_scope = candidate
        .content
        .capability_ids
        .contains(&requirement.capability_id);
    let criteria: Vec<_> = candidate
        .content
        .criteria
        .iter()
        .filter(|criterion| {
            criterion.subject_kind == ProductReleaseSubjectKind::Requirement
                && criterion.subject_id == requirement.id
        })
        .map(|criterion| {
            let observation = latest_observation(
                candidate,
                ProductReleaseObservationKind::Verification,
                Some(&criterion.id),
            );
            let status = match observation {
                _ if stale => Status::Stale,
                None => Status::Pending,
                Some(_) if !super::access::verification_current(candidate, criterion) => {
                    Status::Stale
                }
                Some(o) if o.input.result == ProductReleaseObservationResult::Pending => {
                    Status::Pending
                }
                Some(o)
                    if real_passed(o)
                        && candidate.integration_verified
                        && super::access::verification_current(candidate, criterion)
                        && (criterion.access_setup.is_some() || criterion.access_ready)
                        && (criterion.phase == ProductReleasePhase::PreDelivery
                            || candidate.delivery_observed) =>
                {
                    Status::Verified
                }
                Some(_) => Status::Unverified,
            };
            ProductRequirementCriterionTrace {
                criterion_id: criterion.id.clone(),
                observation_id: observation.map(|value| value.observation_id.clone()),
                status,
            }
        })
        .collect();
    let status = if stale {
        Status::Stale
    } else if !in_scope {
        Status::OutsideCandidate
    } else if criteria.is_empty() {
        Status::MissingCriterion
    } else if criteria
        .iter()
        .any(|criterion| criterion.status == Status::Stale)
    {
        Status::Stale
    } else if criteria
        .iter()
        .any(|criterion| criterion.status == Status::Unverified)
    {
        Status::Unverified
    } else if criteria
        .iter()
        .any(|criterion| criterion.status == Status::Pending)
    {
        Status::Pending
    } else {
        Status::Verified
    };
    ProductRequirementReleaseTrace {
        status,
        candidate_id: Some(candidate.candidate_id.clone()),
        criteria,
    }
}
