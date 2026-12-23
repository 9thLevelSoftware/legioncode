use std::collections::{BTreeMap, BTreeSet};

use legion_contracts::workflow_board::{WorkflowBoardRequestError, WorkflowCardDetail};
use serde_json::{Value, json};

use crate::workflow_board_types::internal;

const MAX_BYTES: usize = 64 * 1024;
const MAX_ROWS: usize = 32;
const MAX_ROW_BYTES: usize = 8 * 1024;

struct Budget(usize);
impl Budget {
    fn rows(&mut self, scope: &str, rows: Vec<Value>) -> Result<Value, WorkflowBoardRequestError> {
        let mut items = Vec::new();
        let mut omitted = Vec::new();
        for row in rows {
            let bytes = serde_json::to_vec(&row).map_err(|error| internal(error.to_string()))?;
            if items.len() == MAX_ROWS || bytes.len() > MAX_ROW_BYTES || bytes.len() > self.0 {
                omitted.push(legion_workflows::sha256_prefixed(&bytes));
            } else {
                self.0 -= bytes.len();
                items.push(row);
            }
        }
        Ok(
            json!({"scope":scope,"items":items,"omittedCount":omitted.len(),
            "omittedItemsDigest":if omitted.is_empty(){None}else{Some(legion_workflows::sha256_prefixed(&serde_json::to_vec(&omitted).map_err(|error|internal(error.to_string()))?))},
            "status":if omitted.is_empty(){"complete"}else{"contextGapRequiresRetrieval"}}),
        )
    }
}

fn task_links(
    plan: Option<&legion_contracts::workflow_board::WorkflowBoardPlanDocument>,
    task_id: &str,
) -> (BTreeMap<String, BTreeSet<String>>, Vec<Value>) {
    let mut criteria = BTreeMap::<String, BTreeSet<String>>::new();
    let mut outcomes = Vec::new();
    if let Some(plan) = plan {
        for outcome in plan
            .strategy_metadata
            .as_ref()
            .and_then(|metadata| metadata.outcomes())
            .unwrap_or(&[])
        {
            if outcome.task_ids.iter().any(|id| id == task_id) {
                for id in &outcome.criterion_ids {
                    criteria
                        .entry(id.clone())
                        .or_default()
                        .insert(format!("planOutcome:{}", outcome.id));
                }
                outcomes.push(json!(outcome));
            }
        }
        for entry in plan.acceptance_method_catalog.as_deref().unwrap_or(&[]) {
            for method in &entry.methods {
                if method.task_ids.iter().any(|id| id == task_id) {
                    criteria
                        .entry(entry.criterion_id.clone())
                        .or_default()
                        .insert(format!("acceptanceMethod:{}", method.id));
                }
            }
        }
        for check in &plan.checks {
            if check.owner_task_id.as_deref() == Some(task_id)
                && let Some(id) = &check.criterion_id
            {
                criteria
                    .entry(id.clone())
                    .or_default()
                    .insert(format!("ownedCheck:{}", check.id));
            }
        }
    }
    (criteria, outcomes)
}

pub(super) fn build(
    card: &WorkflowCardDetail,
    task_id: &str,
    intent: Option<&Value>,
    as_of: &Value,
) -> Result<Value, WorkflowBoardRequestError> {
    let mut budget = Budget(MAX_BYTES);
    let (criteria, outcomes) = task_links(card.plan.as_ref(), task_id);
    let criterion_link_status = if criteria.is_empty() {
        "noExplicitTaskCriterionLinks"
    } else {
        "explicitTaskCriterionLinks"
    };
    let outcome_status = if outcomes.is_empty() {
        "noDeclaredTaskOutcome"
    } else {
        "declaredTaskOutcomes"
    };
    let task = card
        .tasks
        .iter()
        .find(|task| task.task_id == task_id)
        .ok_or_else(|| internal("Frozen context task unavailable"))?;
    let task_criteria=criteria.into_iter().map(|(id,links)|match card.spec.acceptance_criteria.iter().find(|criterion|criterion.id==id) {
        Some(criterion)=>json!({"id":id,"text":criterion.text,"notApplicableWhen":criterion.not_applicable_when,"linkSources":links,"status":"resolved"}),
        None=>json!({"id":id,"linkSources":links,"status":"unresolvedCriterion"}),
    }).collect();
    let requirements = intent
        .and_then(|intent| intent["requirements"].as_array())
        .cloned()
        .unwrap_or_default();
    let decision_refs = requirements
        .iter()
        .flat_map(|requirement| {
            requirement["decisionLinks"]
                .as_array()
                .into_iter()
                .flatten()
                .map(move |reference|json!({"requirementId":requirement["id"],"cardId":reference["cardId"],"decisionId":reference["decisionId"]}))
        })
        .collect();
    let dependencies: BTreeSet<_> = task
        .depends_on
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .chain(task.blocked_by.as_deref().unwrap_or(&[]))
        .collect();
    let dependencies = dependencies
        .into_iter()
        .map(
            |id| match card.tasks.iter().find(|task| &task.task_id == id) {
                Some(task) => json!({"taskId":id,"title":task.title,"status":task.status}),
                None => json!({"taskId":id,"status":"unresolvedDependency"}),
            },
        )
        .collect();
    Ok(
        json!({"schemaVersion":1,"asOf":as_of,"taskCriterionLinkStatus":criterion_link_status,"taskOutcomeStatus":outcome_status,"productContextStatus":if intent.is_some(){"acceptedCardLinkedBaseline"}else{"noGovernedProductBinding"},
            "relationshipLimits":{"requirements":"card capability links; no native task-to-product-requirement relation exists","criteria":"explicit Plan outcomes, catalog responsible tasks and owned Checks only","decisions":"card exploration snapshot; no task-specific decision relation or new authority is inferred"},
            "taskCriteria":budget.rows("explicitApprovedTaskCriteria",task_criteria)?,
            "taskOutcomes":budget.rows("explicitApprovedPlanTaskOutcomes",outcomes)?,
            "taskBehavior":budget.rows("approvedTaskTestingIntent",task.testing_intent.as_ref().map_or_default(|intent|vec![json!({"behavior":intent.behavior,"testInterface":intent.test_interface})]))?,
            "planRationale":budget.rows("approvedPlanDeclaredRationale",card.plan.as_ref().map_or_default(|plan|vec![json!({"selectedAlternativeId":plan.selected_alternative_id,"selectionRationale":plan.selection_rationale,"strategy":plan.strategy,"strategyRationale":plan.strategy_rationale})]))?,
            "requirements":budget.rows("cardLinkedCapabilityRequirements",requirements)?,
            "capabilityOutcomes":budget.rows("cardLinkedAcceptedCapabilities",intent.and_then(|value|value["capabilities"].as_array()).cloned().unwrap_or_default())?,
            "nonGoals":budget.rows("acceptedProductExclusions",intent.and_then(|value|value["exclusions"].as_array()).cloned().unwrap_or_default())?,
            "requirementDecisionReferences":budget.rows("acceptedRequirementDecisionLinks",decision_refs)?,
            "decisions":budget.rows("cardExplorationAtDispatch",card.exploration.as_ref().map_or_default(|exploration|exploration.decisions.iter().map(|decision|json!({"id":decision.id,"prompt":decision.prompt,"status":decision.status,"answer":decision.answer,"explanation":decision.explanation,"dependsOn":decision.depends_on,"updatedAt":decision.updated_at})).collect()))?,
            "sourceReferences":budget.rows("approvedSpecReferencesNotDereferenced",card.spec.source_refs.iter().map(|reference|json!(reference)).collect())?,
            "dependencies":budget.rows("directDeclaredTaskDependenciesAtDispatch",dependencies)?,
            "retrievalLimits":{"maxRowsPerFamily":MAX_ROWS,"maxRowBytes":MAX_ROW_BYTES,"maxRetainedContentBytes":MAX_BYTES,"authoritativePacketReferences":["planApproval","acceptedIntent","acceptedDesignContext","taskContractDigest"],"historyIncluded":false,"missingContext":"Report unresolved or omitted context and request its stable authoritative reference before relying on it; do not replace it with memory."}
        }),
    )
}

pub(super) fn stop_recovery() -> Value {
    json!({
        "blockingConditions":["Required context is missing, omitted, ambiguous or contradicts the approved contract.","Necessary work exceeds allowed files, forbidden files, declared outputs or approved interfaces.","A Check fails, unexpected edits appear, approval/source identity changes, or a native guard refuses the action."],
        "report":{"required":["taskId and stageRunId","observed facts and exact source/Check references","files changed and attempted actions","unresolved outcome and requested decision"],"completion":"Submit the task outcome through the bound Execute proposal, or as the JSON outcome in the brief when that tool is unavailable. The host verifies the changed files before the task completes."},
        "scopeChange":{"control":"workflowBoard.proposeAmendment","authority":"authenticated operator; this packet grants no amendment or approval permission","procedure":"Stop the affected work, report the gap, and wait for a reviewed amendment before changing the contract."},
        "cancellation":{"control":"workflowBoard.pauseCard","terminationGuaranteed":false,"procedure":"The operator may pause; runtime requests workflow cancellation where a workflow manager is available. Preserve output and inspect actual process/workflow state before assuming writers stopped."},
        "uncertainOutcome":{"automaticRetryAllowed":false,"procedure":"Report uncertainty and preserve the attempt identity/output. Ask the operator to reconcile the existing workflow and thread before retrying; never start a duplicate attempt to guess whether an earlier one ran."},
        "recovery":{"controls":["workflowBoard.resumeCard","workflowBoard.retryStep"],"procedure":"Use current card revision and native eligibility checks after reconciliation. Resume reuses this attempt's frozen packet; a newly authorized attempt captures its own context."}
    })
}

pub(crate) fn append_stop_recovery(markdown: &mut String) {
    markdown.push_str("\n## Stop and recovery\n- Stop affected work when required context is missing, a Check fails, the approved scope is insufficient, or a native guard refuses an action. Report task/attempt identity, exact evidence, changed files and unresolved outcomes. Do not substitute remembered context or silently enlarge scope.\n- An authenticated operator can pause, request an amendment, resume, or retry using native controls. This brief grants none of those permissions. Pause requests cancellation where available; it does not prove every writer stopped. Preserve output and reconcile actual workflow/process state before retrying uncertain work. Never launch a duplicate attempt to guess whether the previous one ran.\n- Read packet.json taskContext and stopRecovery for the frozen as-of identities, explicit links, retrieval limits and control boundaries. Missing or omitted context is a gap to report, not approval.\n");
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn task_links_require_explicit_plan_relationships() -> Result<(), Box<dyn std::error::Error>> {
        let plan = serde_json::from_value(
            json!({"lenses":[],"alternatives":[],"alternativesRevisionCount":0,"selectedAlternativeId":null,"selectionRationale":null,"strategy":"outcomes","strategyRationale":null,"strategyMetadata":{"outcomes":[{"id":"deliver","statement":"Preserve the source behavior.","criterionIds":["AC-outcome"],"taskIds":["task"]}]},"granularity":null,"tasks":[],"checks":[
            {"id":"owned","ownerTaskId":"task","criterionId":"AC-check","argv":["test"]},
            {"id":"same-command","ownerTaskId":"other","criterionId":"AC-foreign","argv":["test"]},
            {"id":"unowned","criterionId":"AC-unowned","argv":["test"]}],
            "acceptanceMethodCatalog":[{"criterionId":"AC-catalog","methods":[{"id":"inspect","kind":"manual","taskIds":["task"],"mapping":{"criterionId":"AC-catalog","method":"manual","procedure":"Inspect exact output"}}]}],
            "acMappings":[],"planDigest":null,"tasksDigest":null,"updatedAt":"2026-11-29T00:00:00Z"}),
        )?;
        let (links, outcomes) = task_links(Some(&plan), "task");
        assert_eq!(
            links.keys().map(String::as_str).collect::<Vec<_>>(),
            ["AC-catalog", "AC-check", "AC-outcome"]
        );
        assert_eq!(outcomes[0]["statement"], "Preserve the source behavior.");
        let (links, outcomes) = task_links(Some(&plan), "unrelated");
        assert_eq!(links.len(), 0);
        assert_eq!(outcomes.len(), 0);
        Ok(())
    }
    #[test]
    fn context_omissions_are_explicit_and_committed_without_partial_wording()
    -> Result<(), WorkflowBoardRequestError> {
        let large = json!({"id":"too-large","statement":"x".repeat(MAX_ROW_BYTES+1)});
        let exact = json!({"id":"kept","statement":"Exact approved wording"});
        let mut budget = Budget(MAX_BYTES);
        let captured = budget.rows("approved", vec![large.clone(), exact.clone()])?;
        assert_eq!(captured["items"], json!([exact]));
        assert_eq!(captured["omittedCount"], 1);
        assert_eq!(captured["status"], "contextGapRequiresRetrieval");
        assert!(
            captured["omittedItemsDigest"]
                .as_str()
                .is_some_and(|value| value.starts_with("sha256:"))
        );
        let mut budget = Budget(0);
        let exhausted = budget.rows("approved", vec![large])?;
        assert_eq!(exhausted["items"], json!([]));
        assert_eq!(exhausted["omittedCount"], 1);
        Ok(())
    }
}
