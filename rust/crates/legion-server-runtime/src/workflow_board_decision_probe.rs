use super::ProjectWorkflowBoardService;
use crate::outbox_state::utc_now_iso;
use crate::workflow_board_types::{db_lock_err, map_repo_err};
use legion_contracts::workflow_board::{
    WorkflowBoardDecisionInvestigationProbeState as State,
    WorkflowBoardGetDecisionInvestigationProbeStateInput as StateInput,
    WorkflowBoardRequestError as Error, WorkflowBoardRequestErrorCode as Code,
    WorkflowBoardRunDecisionInvestigationProbeInput as Input,
    WorkflowBoardRunDecisionInvestigationProbeResult as ResultBody,
    WorkflowDecisionInvestigationProbeView as View,
    WorkflowDecisionProbeSourceFreshness as Freshness,
};
use legion_persistence::workflow_board_repo::{
    WorkflowBoardRepoError, decision_delegation::DecisionPrincipal, decision_probe as repo,
    get_card_planning_detail,
};
fn result(view: View, replayed: bool) -> ResultBody {
    ResultBody {
        receipt: view.receipt,
        replayed,
        source_freshness: if replayed {
            Freshness::NotReassessed
        } else {
            Freshness::MeasuredAtReceipt
        },
        basis_state: view.basis_state,
        stale_reasons: view.stale_reasons,
    }
}
fn guard_projection(
    conn: &rusqlite::Connection,
    planning: &legion_persistence::workflow_board_repo::types_m2::CardPlanningDetail,
) -> Result<(), Error> {
    let card = &planning.card_detail.card;
    let root = crate::workflow_board_fs::resolve_card_workspace_root(conn, card)?;
    let directory =
        crate::workflow_board_fs::resolve_confined_card_dir_if_exists(&root, &card.card_id)?
            .ok_or_else(|| {
                Error::new(
                    Code::ExternalEditDetected,
                    "Card projection is missing; review native metadata before probing",
                )
            })?;
    let path = directory.join("card.json");
    if std::fs::symlink_metadata(&path).map_or(true, |meta| meta.len() > 8 * 1024 * 1024) {
        return Err(Error::new(
            Code::ExternalEditDetected,
            "Card projection is unavailable or outside its bounded metadata size",
        ));
    }
    let actual = crate::workflow_board_journal::read_confined_digest_if_file(&directory, &path)?;
    let fields = crate::workflow_board_render::parse_stored_spec_fields(&card.spec_json);
    let expected = legion_workflows::sha256_prefixed(
        crate::workflow_board_render::render_card_json(card, &fields)?.as_bytes(),
    );
    let committed = legion_persistence::workflow_board_repo::latest_journal_projection_digest(
        conn,
        &card.card_id,
        &path.to_string_lossy(),
    )
    .map_err(map_repo_err)?;
    if actual.as_deref() != Some(expected.as_str()) && (committed.is_none() || actual != committed)
    {
        return Err(Error::new(
            Code::ExternalEditDetected,
            "card.json differs from native metadata; review and restore or explicitly save the intended native changes before probing",
        ));
    }
    Ok(())
}
struct Measurement {
    assessment: legion_contracts::workflow_board::WorkflowBoardIntakeSourceAssessment,
    basis: crate::workflow_board_intake_sources::SourceBasis,
    pinned_root_binding: String,
    measured_at: String,
}
impl ProjectWorkflowBoardService {
    pub fn get_decision_investigation_probe_state(
        &self,
        input: &StateInput,
    ) -> Result<State, Error> {
        let conn = self
            .orchestrator_ref()
            .sink()
            .db()
            .lock()
            .map_err(|_| db_lock_err())?;
        repo::state(&conn, input).map_err(map_repo_err)
    }
    pub async fn run_decision_investigation_probe(
        &self,
        input: &Input,
        actor: DecisionPrincipal<'_>,
    ) -> Result<ResultBody, Error> {
        let orchestrator = self.orchestrator_ref();
        let _guard =
            crate::workflow_board_locks::acquire_card_lock(orchestrator, input.card_id.as_str())
                .await;
        let pinned_root_binding = {
            let conn = orchestrator.sink().db().lock().map_err(|_| db_lock_err())?;
            if let Some(view) =
                repo::replay(&conn, input, actor, &utc_now_iso()).map_err(map_repo_err)?
            {
                return Ok(result(view, true));
            }
            repo::preflight(&conn, input, actor, &utc_now_iso()).map_err(map_repo_err)?;
            if crate::workflow_board_recovery::reconcile_card_external_edits(
                &conn,
                input.card_id.as_str(),
                &utc_now_iso(),
            )? {
                self.notify_project_change(input.project_id.as_str());
            }
            let subject =
                repo::preflight(&conn, input, actor, &utc_now_iso()).map_err(map_repo_err)?;
            let planning =
                get_card_planning_detail(&conn, input.card_id.as_str()).map_err(map_repo_err)?;
            guard_projection(&conn, &planning)?;
            subject.root_binding
        };
        let query = legion_contracts::workflow_board::WorkflowBoardGetCardInput {
            card_id: input.card_id.clone(),
            project_id: Some(input.project_id.clone()),
        };
        let (assessment, basis) =
            crate::workflow_board_intake_sources::measure(orchestrator, &query)?;
        if assessment.sources.is_empty() {
            return Err(Error::new(
                Code::InputCaptureIncomplete,
                "This investigation has no captured automatic root sources to compare",
            ));
        }
        let measured_at = utc_now_iso();
        let conn = orchestrator.sink().db().lock().map_err(|_| db_lock_err())?;
        let subject = repo::preflight(&conn, input, actor, &measured_at).map_err(map_repo_err)?;
        if subject.root_binding != pinned_root_binding {
            return Err(Error::new(
                Code::RevisionConflict,
                "Investigation project root changed during measurement",
            )
            .with_current_revision(subject.revision));
        }
        basis.require_current(&conn)?;
        self.commit_probe(
            &conn,
            input,
            actor,
            Measurement {
                assessment,
                basis,
                pinned_root_binding,
                measured_at,
            },
        )
    }
    fn commit_probe(
        &self,
        conn: &rusqlite::Connection,
        input: &Input,
        actor: DecisionPrincipal<'_>,
        measurement: Measurement,
    ) -> Result<ResultBody, Error> {
        let Measurement {
            assessment,
            basis,
            pinned_root_binding,
            measured_at,
        } = measurement;
        let planning =
            get_card_planning_detail(conn, input.card_id.as_str()).map_err(map_repo_err)?;
        guard_projection(conn, &planning)?;
        let root = crate::workflow_board_fs::resolve_card_workspace_root(
            conn,
            &planning.card_detail.card,
        )?;
        let directory =
            crate::workflow_board_fs::ensure_confined_card_dir(&root, input.card_id.as_str())?;
        let writes = crate::workflow_board_explore_challenge::render_next_card_json_write(
            &planning,
            &measured_at,
            |_| {},
        )?;
        let revision_id = format!("rev-{}", uuid::Uuid::new_v4().simple());
        crate::workflow_board_journal::execute_journaled_writes(
            conn,
            input.card_id.as_str(),
            &directory,
            &writes,
            &measured_at,
            |tx| {
                repo::commit(
                    tx,
                    repo::CommitContext {
                        input,
                        actor,
                        revision_id: &revision_id,
                        now: &measured_at,
                        expected_root_binding: &pinned_root_binding,
                    },
                    assessment,
                    |revision| {
                        guard_projection(tx, &planning).map_err(|error| {
                            WorkflowBoardRepoError::PreconditionFailed(error.message)
                        })?;
                        basis.require_revision(tx, revision).map_err(|_| {
                            WorkflowBoardRepoError::RevisionConflict {
                                card_id: input.card_id.to_string(),
                                expected_revision: i64::try_from(revision).unwrap_or(i64::MAX),
                                actual_revision: i64::try_from(revision).unwrap_or(i64::MAX),
                            }
                        })?;
                        repo::require_authority(tx, actor, &utc_now_iso())
                    },
                )
                .map_err(map_repo_err)
            },
        )?;
        let view = repo::replay(conn, input, actor, &utc_now_iso())
            .map_err(map_repo_err)?
            .ok_or_else(|| {
                Error::new(
                    Code::InternalError,
                    "Committed investigation receipt missing",
                )
            })?;
        self.notify_project_change(input.project_id.as_str());
        Ok(result(view, false))
    }
}
