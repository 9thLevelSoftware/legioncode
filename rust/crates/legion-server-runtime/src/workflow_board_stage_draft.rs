use crate::{ManagedSpecMcp, NativeStageDraftAuthority, ProjectWorkflowBoardService};
use legion_contracts::workflow_board::{
    WorkflowBoardChallengeStepInput, WorkflowBoardChallengeStepResult,
    WorkflowBoardRequestError as Error, WorkflowBoardStageDraftAuthorization as View,
    WorkflowBoardStageDraftAuthorizationInput as Input, WorkflowBoardStageDraftStage as Stage,
    WorkflowBoardUpdatePlanInput, WorkflowBoardUpdatePlanResult, WorkflowBoardUpdateSpecInput,
    WorkflowBoardUpdateSpecResult,
};

#[derive(Clone, Copy)]
pub(crate) struct DraftGuard<'a> {
    pub broker: &'a ManagedSpecMcp,
    pub authority: &'a NativeStageDraftAuthority,
}
impl DraftGuard<'_> {
    pub(crate) fn require(self, conn: &rusqlite::Connection, card: &str) -> Result<(), Error> {
        self.require_stage(conn, card, Stage::Spec)
    }
    pub(crate) fn require_stage(
        self,
        conn: &rusqlite::Connection,
        card: &str,
        stage: Stage,
    ) -> Result<(), Error> {
        if self.authority.stage() != stage {
            return Err(denied());
        }
        self.broker
            .drafts
            .require(conn, self.authority, card)
            .map_err(|_| denied())
    }
}
fn denied() -> Error {
    Error::new(
        legion_contracts::workflow_board::WorkflowBoardRequestErrorCode::InvalidStageTransition,
        "Native stage draft authorization is unavailable or no longer current",
    )
}
pub(crate) fn guarded_commit<T>(
    conn: &rusqlite::Connection,
    card: &str,
    guard: Option<DraftGuard<'_>>,
    commit: impl FnOnce(&rusqlite::Connection) -> Result<T, Error>,
) -> Result<T, Error> {
    guarded_stage_commit(conn, card, guard, Stage::Spec, commit)
}
pub(crate) fn guarded_plan_commit<T>(
    conn: &rusqlite::Connection,
    card: &str,
    guard: Option<DraftGuard<'_>>,
    commit: impl FnOnce(&rusqlite::Connection) -> Result<T, Error>,
) -> Result<T, Error> {
    guarded_stage_commit(conn, card, guard, Stage::Plan, commit)
}
fn guarded_stage_commit<T>(
    conn: &rusqlite::Connection,
    card: &str,
    guard: Option<DraftGuard<'_>>,
    stage: Stage,
    commit: impl FnOnce(&rusqlite::Connection) -> Result<T, Error>,
) -> Result<T, Error> {
    let Some(guard) = guard else {
        return commit(conn);
    };
    let tx = rusqlite::Transaction::new_unchecked(conn, rusqlite::TransactionBehavior::Immediate)
        .map_err(|_| denied())?;
    guard.require_stage(&tx, card, stage)?;
    let result = commit(&tx)?;
    guard.require_stage(&tx, card, stage)?;
    tx.commit().map_err(|_| denied())?;
    Ok(result)
}
impl ProjectWorkflowBoardService {
    pub async fn update_plan_with_native_draft(
        &self,
        input: &WorkflowBoardUpdatePlanInput,
        broker: &ManagedSpecMcp,
        authority: &NativeStageDraftAuthority,
    ) -> Result<WorkflowBoardUpdatePlanResult, Error> {
        if input
            .tasks
            .as_ref()
            .is_some_and(|tasks| tasks.iter().any(|task| task.status.is_some()))
        {
            return Err(Error::new(
                legion_contracts::workflow_board::WorkflowBoardRequestErrorCode::InvalidInput,
                "Plan draft authority cannot set task execution status",
            ));
        }
        crate::workflow_board_plan::update_plan_guarded_impl(
            self.orchestrator_ref(),
            input,
            Some(DraftGuard { broker, authority }),
            |project| self.notify_project_change(project),
        )
        .await
    }
    pub async fn authorize_stage_draft(
        &self,
        input: &Input,
        actor: &str,
        session: &str,
        broker: &ManagedSpecMcp,
    ) -> Result<View, Error> {
        let _lock = crate::workflow_board_locks::acquire_card_lock(
            self.orchestrator_ref(),
            input.card_id.as_str(),
        )
        .await;
        let conn = self
            .orchestrator_ref()
            .sink()
            .db()
            .lock()
            .map_err(|_| denied())?;
        require_codex_provider(&conn, input, self.configured_settings_path())?;
        broker
            .drafts
            .authorize(&conn, input, actor, session)
            .map_err(|_| denied())
    }
    pub async fn get_stage_draft_authorization(
        &self,
        input: &Input,
        actor: &str,
        session: &str,
        broker: &ManagedSpecMcp,
    ) -> Result<View, Error> {
        self.inspect_stage_draft(input, actor, session, broker, false)
            .await
    }
    pub async fn revoke_stage_draft_authorization(
        &self,
        input: &Input,
        actor: &str,
        session: &str,
        broker: &ManagedSpecMcp,
    ) -> Result<View, Error> {
        self.inspect_stage_draft(input, actor, session, broker, true)
            .await
    }
    async fn inspect_stage_draft(
        &self,
        input: &Input,
        actor: &str,
        session: &str,
        broker: &ManagedSpecMcp,
        revoke: bool,
    ) -> Result<View, Error> {
        let _lock = crate::workflow_board_locks::acquire_card_lock(
            self.orchestrator_ref(),
            input.card_id.as_str(),
        )
        .await;
        let conn = self
            .orchestrator_ref()
            .sink()
            .db()
            .lock()
            .map_err(|_| denied())?;
        broker
            .drafts
            .inspect(&conn, input, actor, session, revoke)
            .map_err(|_| denied())
    }
    pub async fn update_spec_with_native_draft(
        &self,
        input: &WorkflowBoardUpdateSpecInput,
        broker: &ManagedSpecMcp,
        authority: &NativeStageDraftAuthority,
    ) -> Result<WorkflowBoardUpdateSpecResult, Error> {
        crate::workflow_board_mutations::update_spec_with_draft(
            self.orchestrator_ref(),
            input,
            DraftGuard { broker, authority },
            |pid| self.notify_project_change(pid),
        )
        .await
    }
    pub async fn challenge_with_native_draft(
        &self,
        input: &WorkflowBoardChallengeStepInput,
        broker: &ManagedSpecMcp,
        authority: &NativeStageDraftAuthority,
    ) -> Result<WorkflowBoardChallengeStepResult, Error> {
        crate::workflow_board_challenge::challenge_with_draft(
            self.orchestrator_ref(),
            input,
            Some(DraftGuard { broker, authority }),
            |pid| self.notify_project_change(pid),
        )
        .await
    }
}

fn require_codex_provider(
    conn: &rusqlite::Connection,
    input: &Input,
    settings: Option<&std::path::Path>,
) -> Result<(), Error> {
    let unavailable = || {
        Error::new(
            legion_contracts::workflow_board::WorkflowBoardRequestErrorCode::InvalidStageTransition,
            "Native draft authorization requires an identified Codex app-server provider for the current stage thread",
        )
    };
    let instance:String=conn.query_row("SELECT run.provider_instance_id FROM workflow_board_stage_runs run JOIN orchestration_v2_projection_threads thread ON thread.thread_id=run.thread_id WHERE run.id=?1 AND run.thread_id=?2 AND thread.provider_instance_id=run.provider_instance_id",rusqlite::params![input.stage_run_id,input.thread_id.as_str()],|r|r.get(0)).map_err(|_|unavailable())?;
    let context = crate::outbox_state::LoadedThreadContext::load(conn, &input.thread_id)
        .map_err(|_| unavailable())?;
    let run = context
        .runs
        .iter()
        .max_by_key(|run| run.ordinal)
        .filter(|run| run.provider_instance_id.as_str() == instance)
        .ok_or_else(unavailable)?;
    let mode = crate::driver_resolver::resolve_dynamic_driver(
        &instance,
        run,
        context.thread.runtime_mode,
        settings,
    )
    .map_err(|_| unavailable())?;
    if !matches!(mode, crate::ProviderDriverMode::CodexAppServer(_)) {
        return Err(unavailable());
    }
    Ok(())
}
