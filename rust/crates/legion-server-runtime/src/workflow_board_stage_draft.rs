use crate::{ManagedSpecMcp, NativeStageDraftAuthority, ProjectWorkflowBoardService};
use legion_contracts::workflow_board::{
    WorkflowBoardChallengeStepInput, WorkflowBoardChallengeStepResult,
    WorkflowBoardRequestError as Error, WorkflowBoardStageDraftAuthorization as View,
    WorkflowBoardStageDraftAuthorizationInput as Input, WorkflowBoardStageDraftStage as Stage,
    WorkflowBoardUpdatePlanInput, WorkflowBoardUpdatePlanResult, WorkflowBoardUpdateSpecInput,
    WorkflowBoardUpdateSpecResult,
};

#[derive(Clone, Copy)]
pub(crate) struct StageStarter<'a> {
    pub actor: &'a str,
    pub session: &'a str,
    pub broker: &'a ManagedSpecMcp,
}

/// Best effort: a stage still starts for providers or sessions that cannot hold draft authority,
/// and the card then shows that drafts are not authorized.
pub(crate) fn authorize_started_stage(
    env: &crate::workflow_board_stage_prep::StageLaunchEnv<'_>,
    started: &legion_contracts::workflow_board::WorkflowBoardStartStageResult,
    project_id: &str,
    spec_digest: Option<&str>,
) {
    use legion_contracts::workflow_board::WorkflowBoardStageRunStage as RunStage;
    let Some(launcher) = env.starter else {
        return;
    };
    let (stage, expected_spec_digest) = match started.stage {
        RunStage::Spec => (Stage::Spec, None),
        RunStage::Plan => (Stage::Plan, spec_digest.map(str::to_owned)),
        _ => return,
    };
    let Ok(project_id) = legion_contracts::ids::ProjectId::new(project_id) else {
        return;
    };
    let input = Input {
        stage,
        expected_spec_digest,
        project_id,
        card_id: started.card_id.clone(),
        stage_run_id: started.stage_run_id.as_str().to_owned(),
        thread_id: started.thread_id.clone(),
        expected_revision: started.revision,
    };
    let Ok(conn) = env.orchestrator.sink().db().lock() else {
        return;
    };
    if require_codex_provider(
        &conn,
        &input,
        env.settings_path.map(std::path::PathBuf::as_path),
    )
    .is_ok()
    {
        let _ = launcher
            .broker
            .drafts
            .authorize(&conn, &input, launcher.actor, launcher.session);
    }
}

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
        let (view, idle) = {
            let conn = self
                .orchestrator_ref()
                .sink()
                .db()
                .lock()
                .map_err(|_| denied())?;
            require_codex_provider(&conn, input, self.configured_settings_path())?;
            let view = broker
                .drafts
                .authorize(&conn, input, actor, session)
                .map_err(|_| denied())?;
            let idle =
                !crate::native_stage_draft::thread_is_working(&conn, input.thread_id.as_str());
            (view, idle)
        };
        if idle && let Err(error) = self.start_draft_turn(input).await {
            let _ = self
                .orchestrator_ref()
                .sink()
                .db()
                .lock()
                .map(|conn| broker.drafts.inspect(&conn, input, actor, session, true));
            return Err(error);
        }
        Ok(view)
    }

    async fn start_draft_turn(&self, input: &Input) -> Result<(), Error> {
        use legion_contracts::ids::{CommandId, MessageId};
        use legion_contracts::orchestration::{
            CreationSource, DispatchMode, MessageDispatchCommand, OrchestrationActor,
            OrchestrationCommand,
        };
        let failed = |error: String| {
            Error::new(
                legion_contracts::workflow_board::WorkflowBoardRequestErrorCode::LaunchFailed,
                format!("Could not start a turn in the linked thread: {error}"),
            )
        };
        let stage = match input.stage {
            Stage::Spec => "Spec",
            Stage::Plan => "Plan",
        };
        let command = OrchestrationCommand::MessageDispatch(MessageDispatchCommand {
            notification: None,
            guest_message_id: None,
            created_by: OrchestrationActor::User,
            creation_source: CreationSource::Web,
            scheduled_task_id: None,
            sender_thread_id: None,
            linked_sender: None,
            idle_compaction: None,
            fresh_context: None,
            output_schema: None,
            command_id: CommandId::new(format!("board-draft-{}", uuid::Uuid::new_v4()))
                .map_err(|error| failed(error.to_string()))?,
            thread_id: input.thread_id.clone(),
            message_id: MessageId::new(format!("board-draft-{}", uuid::Uuid::new_v4()))
                .map_err(|error| failed(error.to_string()))?,
            text: format!(
                "You can save {stage} drafts to the board during this turn. Read the current brief, then submit the {stage} draft from this conversation. The user reviews and approves it in the board."
            ),
            context: None,
            attachments: Vec::new(),
            title_seed: None,
            model_selection: None,
            source_plan_ref: None,
            restart_continuation_of_run_id: None,
            usage_limit_continuation_of_run_id: None,
            manual_continuation_of_run_id: None,
            steer_follow_up_of_run_id: None,
            steer_follow_up_after_run_ordinal: None,
            usage_limit_recovery_request_id: None,
            delivery_intent: None,
            delegated_completion: None,
            dispatch_mode: DispatchMode::StartImmediately,
        });
        self.orchestrator_ref()
            .dispatch_now(&command)
            .await
            .map_err(|error| failed(error.to_string()))?;
        Ok(())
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
