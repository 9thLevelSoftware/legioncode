//! Project decision pages over the existing card decision authority.

use legion_contracts::ids::WorkflowCardId;
use legion_contracts::workflow_board::{
    WorkflowBoardExploreStepInput, WorkflowBoardExploreStepResult,
    WorkflowBoardListDecisionsCursor, WorkflowBoardListDecisionsInput,
    WorkflowBoardListDecisionsResult, WorkflowBoardProjectDecision, WorkflowBoardRequestError,
    WorkflowBoardRequestErrorCode, WorkflowDecisionDelegation, WorkflowDecisionDelegationAction,
    WorkflowDecisionDelegations, WorkflowDecisionDelegationsInput,
};
use legion_persistence::workflow_board_repo::decision_delegation::{
    self, DecisionPrincipal, DelegatedDecision,
};
use legion_persistence::workflow_board_repo::decision_queries::{
    DECISION_PAGE_SIZE, list_project_decisions,
};

use crate::ProjectWorkflowBoardService;
use crate::outbox_state::utc_now_iso;
use crate::workflow_board_explore_challenge::explore_with_authority;
use crate::workflow_board_hydration_m2::hydrate_decision;
use crate::workflow_board_types::{db_lock_err, internal, map_repo_err, parse_enum};

impl ProjectWorkflowBoardService {
    pub async fn set_decision_graph(
        &self,
        input: &legion_contracts::workflow_board::WorkflowBoardSetDecisionGraphInput,
        actor: DecisionPrincipal<'_>,
    ) -> Result<
        legion_contracts::workflow_board::WorkflowDecisionGraphRecord,
        WorkflowBoardRequestError,
    > {
        self.set_decision_graph_impl(input, actor, None, None).await
    }

    pub async fn map_cli_decisions(
        &self,
        input: &legion_persistence::workflow_board_repo::cli_adoption_decision_mapping::MapCliDecisionsInput,
        actor: DecisionPrincipal<'_>,
    ) -> Result<
        legion_contracts::workflow_board::WorkflowDecisionGraphRecord,
        WorkflowBoardRequestError,
    > {
        self.set_decision_graph_impl(&input.graph, actor, Some(input), None)
            .await
    }

    pub(crate) async fn map_cli_decisions_admitted(
        &self,
        input:&legion_persistence::workflow_board_repo::cli_adoption_decision_mapping::MapCliDecisionsInput,
        actor: DecisionPrincipal<'_>,
        admission: &legion_contracts::workflow_board::WorkflowBoardAdoptCliDecisionGraphInput,
    ) -> Result<
        legion_contracts::workflow_board::WorkflowDecisionGraphRecord,
        WorkflowBoardRequestError,
    > {
        self.set_decision_graph_impl(&input.graph, actor, Some(input), Some(admission))
            .await
    }

    async fn set_decision_graph_impl(
        &self,
        input: &legion_contracts::workflow_board::WorkflowBoardSetDecisionGraphInput,
        actor: DecisionPrincipal<'_>,
        mapping: Option<&legion_persistence::workflow_board_repo::cli_adoption_decision_mapping::MapCliDecisionsInput>,
        admission: Option<
            &legion_contracts::workflow_board::WorkflowBoardAdoptCliDecisionGraphInput,
        >,
    ) -> Result<
        legion_contracts::workflow_board::WorkflowDecisionGraphRecord,
        WorkflowBoardRequestError,
    > {
        let orchestrator = self.orchestrator_ref();
        let card = input.card_id.as_str();
        let _guard = crate::workflow_board_locks::acquire_card_lock(orchestrator, card).await;
        let now = utc_now_iso();
        let conn = orchestrator.sink().db().lock().map_err(|_| db_lock_err())?;
        preflight_graph_or_mapping(&conn, input, actor, mapping, &now)?;
        if let Some(admission) = admission {
            crate::workflow_board_cli_decision_adoption::verify_admission(&conn, admission)?;
        }
        if crate::workflow_board_recovery::reconcile_card_external_edits(&conn, card, &now)? {
            let planning =
                legion_persistence::workflow_board_repo::get_card_planning_detail(&conn, card)
                    .map_err(map_repo_err)?;
            self.notify_project_change(&planning.card_detail.card.project_id);
        }
        preflight_graph_or_mapping(&conn, input, actor, mapping, &now)?;
        if let Some(admission) = admission {
            crate::workflow_board_cli_decision_adoption::verify_admission(&conn, admission)?;
        }
        let planning =
            legion_persistence::workflow_board_repo::get_card_planning_detail(&conn, card)
                .map_err(map_repo_err)?;
        let proposed_digest = legion_workflows::sha256_prefixed(
            &serde_json::to_vec(&input.graph).map_err(|error| internal(error.to_string()))?,
        );
        let prior_graph = legion_persistence::workflow_board_repo::decision_graph::get(&conn, card)
            .map_err(map_repo_err)?;
        let _product_guard = crate::workflow_board_product_source_admission::admit(
            orchestrator,
            &conn,
            &planning.card_detail.card,
            prior_graph
                .as_ref()
                .is_none_or(|record| record.digest != proposed_digest),
        )?;
        crate::workflow_board_types::check_revision(
            card,
            planning.card_detail.card.revision,
            input.expected_revision,
        )?;
        let root = crate::workflow_board_fs::resolve_card_workspace_root(
            &conn,
            &planning.card_detail.card,
        )?;
        let directory = crate::workflow_board_fs::ensure_confined_card_dir(&root, card)?;
        let mut writes = crate::workflow_board_explore_challenge::render_next_card_json_write(
            &planning,
            &now,
            |_| {},
        )?;
        let bytes =
            serde_json::to_vec_pretty(&input.graph).map_err(|error| internal(error.to_string()))?;
        writes.push(crate::workflow_board_journal::JournaledWriteSpec {
            key: "decision-graph.json".into(),
            expected_digest: legion_workflows::sha256_prefixed(&bytes),
            bytes,
            revision: Some(
                planning
                    .card_detail
                    .card
                    .revision
                    .checked_add(1)
                    .ok_or_else(|| internal("Card revision overflow"))?,
            ),
        });
        let id = uuid::Uuid::new_v4().to_string();
        let record = crate::workflow_board_journal::execute_journaled_writes(
            &conn,
            card,
            &directory,
            &writes,
            &now,
            |tx| record_graph_or_mapping(tx, input, actor, mapping, &id, &now, admission),
        )?;
        self.notify_project_change(&planning.card_detail.card.project_id);
        Ok(record)
    }

    pub fn get_decision_graph(
        &self,
        input: &legion_contracts::workflow_board::WorkflowBoardGetCardInput,
    ) -> Result<
        Option<legion_contracts::workflow_board::WorkflowDecisionGraphRecord>,
        WorkflowBoardRequestError,
    > {
        self.get_card_detail(input)?;
        let conn = self
            .orchestrator_ref()
            .sink()
            .db()
            .lock()
            .map_err(|_| db_lock_err())?;
        legion_persistence::workflow_board_repo::decision_graph::get(&conn, input.card_id.as_str())
            .map_err(map_repo_err)
    }

    pub fn get_decision_delegations(
        &self,
        input: &WorkflowDecisionDelegationsInput,
        actor: DecisionPrincipal<'_>,
    ) -> Result<WorkflowDecisionDelegations, WorkflowBoardRequestError> {
        let conn = self
            .orchestrator_ref()
            .sink()
            .db()
            .lock()
            .map_err(|_| db_lock_err())?;
        decision_delegation::list(&conn, input, actor, &utc_now_iso()).map_err(map_repo_err)
    }

    pub fn manage_decision_delegation(
        &self,
        action: &WorkflowDecisionDelegationAction,
        actor: DecisionPrincipal<'_>,
    ) -> Result<WorkflowDecisionDelegation, WorkflowBoardRequestError> {
        let conn = self
            .orchestrator_ref()
            .sink()
            .db()
            .lock()
            .map_err(|_| db_lock_err())?;
        let id = uuid::Uuid::new_v4().to_string();
        decision_delegation::manage(&conn, action, actor, &id, &utc_now_iso()).map_err(map_repo_err)
    }

    pub async fn apply_delegated_decision(
        &self,
        card_id: WorkflowCardId,
        expected_revision: u64,
        delegation: DelegatedDecision<'_>,
    ) -> Result<WorkflowBoardExploreStepResult, WorkflowBoardRequestError> {
        let input = WorkflowBoardExploreStepInput {
            card_id,
            expected_revision,
            action: None,
            continue_round: None,
            answers: None,
        };
        explore_with_authority(self.orchestrator_ref(), &input, Some(delegation), |pid| {
            self.notify_project_change(pid);
        })
        .await
    }
    /// Reads one bounded decision page from the selected project in this environment.
    pub fn list_decisions(
        &self,
        input: &WorkflowBoardListDecisionsInput,
    ) -> Result<WorkflowBoardListDecisionsResult, WorkflowBoardRequestError> {
        let conn = self
            .orchestrator_ref()
            .sink()
            .db()
            .lock()
            .map_err(|_| db_lock_err())?;
        let exists = conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM projection_projects WHERE project_id = ?1 AND deleted_at IS NULL)",
            [input.project_id.as_str()], |row| row.get::<_, bool>(0),
        ).map_err(|error| internal(error.to_string()))?;
        if !exists {
            return Err(WorkflowBoardRequestError::new(
                WorkflowBoardRequestErrorCode::ProjectNotFound,
                "The project is unavailable in this environment.",
            ));
        }
        let rows = list_project_decisions(&conn, input).map_err(map_repo_err)?;
        let more = rows.len() > DECISION_PAGE_SIZE;
        let decisions = rows
            .into_iter()
            .take(DECISION_PAGE_SIZE)
            .map(|entry| {
                Ok(WorkflowBoardProjectDecision {
                    card_id: WorkflowCardId::new(entry.decision.card_id.clone())
                        .map_err(|error| internal(error.to_string()))?,
                    card_title: entry.card_title,
                    stage: parse_enum(&entry.stage, "stage")?,
                    decision: hydrate_decision(&entry.decision)?,
                })
            })
            .collect::<Result<Vec<_>, WorkflowBoardRequestError>>()?;
        let next_cursor =
            decisions
                .last()
                .filter(|_| more)
                .map(|entry| WorkflowBoardListDecisionsCursor {
                    updated_at: entry.decision.updated_at.clone(),
                    card_id: entry.card_id.clone(),
                    decision_id: entry.decision.id.clone(),
                });
        Ok(WorkflowBoardListDecisionsResult {
            decisions,
            next_cursor,
        })
    }
}

fn preflight_graph_or_mapping(
    conn: &rusqlite::Connection,
    input: &legion_contracts::workflow_board::WorkflowBoardSetDecisionGraphInput,
    actor: DecisionPrincipal<'_>,
    mapping: Option<&legion_persistence::workflow_board_repo::cli_adoption_decision_mapping::MapCliDecisionsInput>,
    now: &str,
) -> Result<(), WorkflowBoardRequestError> {
    match mapping {
        Some(mapping) => {
            legion_persistence::workflow_board_repo::cli_adoption_decision_mapping::preflight(
                conn, mapping, actor, now,
            )
        }
        None => legion_persistence::workflow_board_repo::decision_graph::preflight(
            conn, input, actor, now,
        ),
    }
    .map_err(map_repo_err)
}

fn record_graph_or_mapping(
    conn: &rusqlite::Connection,
    input: &legion_contracts::workflow_board::WorkflowBoardSetDecisionGraphInput,
    actor: DecisionPrincipal<'_>,
    mapping:Option<&legion_persistence::workflow_board_repo::cli_adoption_decision_mapping::MapCliDecisionsInput>,
    id: &str,
    now: &str,
    admission: Option<&legion_contracts::workflow_board::WorkflowBoardAdoptCliDecisionGraphInput>,
) -> Result<legion_contracts::workflow_board::WorkflowDecisionGraphRecord, WorkflowBoardRequestError>
{
    if let Some(admission) = admission {
        return crate::workflow_board_cli_decision_adoption::with_admission(
            conn,
            admission,
            |tx| record_graph_or_mapping(tx, input, actor, mapping, id, now, None),
        );
    }
    if let Some(mapping) = mapping {
        legion_persistence::workflow_board_repo::cli_adoption_decision_mapping::record(
            conn, mapping, actor, id, now,
        )
        .map_err(map_repo_err)?;
        return legion_persistence::workflow_board_repo::decision_graph::get(
            conn,
            input.card_id.as_str(),
        )
        .map_err(map_repo_err)?
        .ok_or_else(|| internal("Mapped graph is unavailable"));
    }
    legion_persistence::workflow_board_repo::decision_graph::record(conn, input, actor, id, now)
        .map_err(map_repo_err)
}
