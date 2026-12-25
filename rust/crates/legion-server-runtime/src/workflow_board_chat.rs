//! Creates a feature card from an ordinary chat and drafts its Spec and Plan in that same chat.
use std::path::Path;

use legion_contracts::orchestration::{AppThread, WorkspaceStrategy};
use legion_contracts::workflow_board::{
    WorkflowBoardCreateCardInput, WorkflowBoardRequestError as Error,
    WorkflowBoardRequestErrorCode as Code, WorkflowBoardStageRunStage as RunStage,
    WorkflowBoardStartStageInput, WorkflowBoardStartStageResult, WorkflowBoardUnlinkChatInput,
    WorkflowBoardUnlinkChatResult, WorkflowCardDetail,
};
use legion_persistence::workflow_board_repo::{
    chat_card_for_thread, chat_message_created_card, chat_thread_for_card, find_reusable_stage_run,
    link_chat_card, unlink_chat_card,
};
use rusqlite::Connection;
use serde_json::json;

use crate::native_stage_draft::{
    agent_writes_allowed, draftable_stage, ordinary_chat_project, thread_is_working,
};
use crate::outbox_state::{LoadedThreadContext, utc_now_iso};
use crate::workflow_board_stage_draft::StageStarter;
use crate::workflow_board_stage_prep::{StageLaunchEnv, internal_err};
use crate::workflow_board_types::map_repo_err;
use crate::{ChatFeatureAuthority, ManagedSpecMcp, ProjectWorkflowBoardService};

fn refused(message: &str) -> Error {
    Error::new(Code::InvalidStageTransition, message)
}

/// The chat's thread, when its latest turn ran on a provider that takes the planning tools.
pub(crate) fn planning_thread(
    conn: &Connection,
    thread_id: &legion_contracts::ids::ThreadId,
    settings: Option<&Path>,
) -> Option<AppThread> {
    let context = LoadedThreadContext::load(conn, thread_id).ok()?;
    let instance = context.thread.provider_instance_id.as_str().to_owned();
    let run = context
        .runs
        .iter()
        .max_by_key(|run| run.ordinal)
        .filter(|run| run.provider_instance_id.as_str() == instance)?;
    let mode = crate::driver_resolver::resolve_dynamic_driver(
        &instance,
        run,
        context.thread.runtime_mode,
        settings,
    )
    .ok()?;
    mode.takes_managed_tools().then_some(context.thread)
}

/// The linked chat that should run `stage`. A chat that is gone, cannot take the tools, or lost the
/// stage to a board thread leaves the stage to the board.
pub(crate) fn chat_for_stage(
    env: &StageLaunchEnv<'_>,
    card_id: &str,
    stage: RunStage,
) -> Result<Option<AppThread>, Error> {
    if env.starter.is_none() {
        return Ok(None);
    }
    let conn = env
        .orchestrator
        .sink()
        .db()
        .lock()
        .map_err(|_| internal_err("Database lock poisoned"))?;
    let Some(thread) = chat_thread_for_card(&conn, card_id).map_err(map_repo_err)? else {
        return Ok(None);
    };
    if ordinary_chat_project(&conn, &thread)
        .map_err(|error| internal_err(&error.to_string()))?
        .is_none()
    {
        return Ok(None);
    }
    let name = if stage == RunStage::Plan {
        "plan"
    } else {
        "spec"
    };
    if find_reusable_stage_run(&conn, card_id, name)
        .map_err(map_repo_err)?
        .and_then(|run| run.thread_id)
        .is_some_and(|other| other != thread)
    {
        return Ok(None);
    }
    let thread_id = legion_contracts::ids::ThreadId::new(&thread)
        .map_err(|error| internal_err(&error.to_string()))?;
    let settings = env.settings_path.map(std::path::PathBuf::as_path);
    let Some(chat) = planning_thread(&conn, &thread_id, settings) else {
        return Ok(None);
    };
    if thread_is_working(&conn, &thread) {
        return Err(refused(
            "This chat is still working. Wait for its reply to finish, then try again.",
        ));
    }
    Ok(Some(chat))
}

/// Runs the stage with the model and modes the chat already uses.
pub(crate) fn chat_launch_input(
    input: &WorkflowBoardStartStageInput,
    chat: &AppThread,
) -> WorkflowBoardStartStageInput {
    WorkflowBoardStartStageInput {
        model_selection: Some(chat.model_selection.clone()),
        runtime_mode: Some(chat.runtime_mode),
        interaction_mode: Some(chat.interaction_mode),
        ..input.clone()
    }
}

impl ProjectWorkflowBoardService {
    /// Whether ordinary chats on this server may create features at all.
    #[must_use]
    pub fn chat_features_enabled(&self) -> bool {
        self.workflow_manager_ref()
            .is_some_and(|manager| manager.engine().is_enabled())
    }

    /// Creates the one card `authority` allows and starts drafting its Spec in the same turn.
    pub async fn create_feature_from_chat(
        &self,
        broker: &ManagedSpecMcp,
        authority: &ChatFeatureAuthority,
        title: &str,
        description: &str,
    ) -> Result<WorkflowCardDetail, Error> {
        if !self.chat_features_enabled() {
            return Err(refused(legion_workflows::engine::WORKFLOWS_OFF_MESSAGE));
        }
        let thread_id = legion_contracts::ids::ThreadId::new(authority.thread_id())
            .map_err(|error| internal_err(&error.to_string()))?;
        let settings = self.configured_settings_path();
        let chat = {
            let conn = self.chat_conn()?;
            require_unused(&conn, broker, authority)?;
            planning_thread(&conn, &thread_id, settings)
                .ok_or_else(|| refused("Only a Codex or Claude chat can create a feature."))?
        };
        let worktree = chat
            .worktree_path
            .as_deref()
            .map(str::trim)
            .filter(|path| !path.is_empty());
        let strategy = match worktree {
            Some(path) => WorkspaceStrategy::ExistingWorktree {
                worktree_path: path.to_owned(),
                branch: chat.branch.clone(),
            },
            None => WorkspaceStrategy::Root { branch: None },
        };
        let input: WorkflowBoardCreateCardInput = serde_json::from_value(json!({
            "projectId": authority.project_id(),
            "title": title,
            "brief": description,
            "sourceType": "idea",
            "workspaceStrategy": strategy,
        }))
        .map_err(|error| Error::new(Code::InvalidInput, error.to_string()))?;
        let created = crate::workflow_board_create::create_card_with(
            self.orchestrator_ref(),
            &input,
            |project| self.notify_project_change(project),
            |tx, card_id| {
                require_unused(tx, broker, authority)?;
                link_chat_card(
                    tx,
                    card_id,
                    authority.thread_id(),
                    authority.message_id(),
                    &utc_now_iso(),
                )
                .map_err(map_repo_err)
            },
        )?;
        let start: WorkflowBoardStartStageInput = serde_json::from_value(json!({
            "cardId": created.summary.card_id,
            "expectedRevision": created.summary.revision,
            "stage": "spec",
        }))
        .map_err(|error| internal_err(&error.to_string()))?;
        self.start_spec_in_creating_turn(&start, &chat).await?;
        {
            let conn = self.chat_conn()?;
            let draft = draftable_stage(
                &conn,
                authority.thread_id(),
                created.summary.card_id.as_str(),
            )
            .ok()
            .flatten()
            .ok_or_else(|| refused("The new feature's Spec could not start in this chat."))?;
            broker
                .drafts
                .adopt_created_card(&conn, authority, &draft)
                .map_err(|_| refused("This turn can no longer draft the new feature."))?;
        }
        self.get_card_detail(
            &legion_contracts::workflow_board::WorkflowBoardGetCardInput {
                card_id: created.summary.card_id,
                project_id: None,
            },
        )
    }

    /// Lets the chat's next turn save drafts for the stage a person just started in it.
    pub(crate) async fn draft_in_chat(
        &self,
        stage: &WorkflowBoardStartStageResult,
        starter: StageStarter<'_>,
    ) -> Result<(), Error> {
        if !matches!(stage.stage, RunStage::Spec | RunStage::Plan) {
            return Ok(());
        }
        let (thread, card) = (stage.thread_id.as_str(), stage.card_id.as_str());
        let draft = {
            let conn = self.chat_conn()?;
            if chat_thread_for_card(&conn, card)
                .map_err(map_repo_err)?
                .as_deref()
                != Some(thread)
            {
                return Ok(());
            }
            draftable_stage(&conn, thread, card)
                .ok()
                .flatten()
                .ok_or_else(|| refused("This stage could not start in its chat."))?
        };
        self.authorize_stage_draft(&draft, starter.actor, starter.session, starter.broker)
            .await
            .map(|_| ())
    }

    /// Frees the chat for another feature. The card and its drafts stay on the board.
    pub async fn unlink_chat(
        &self,
        input: &WorkflowBoardUnlinkChatInput,
    ) -> Result<WorkflowBoardUnlinkChatResult, Error> {
        let card_id = crate::workflow_board_fs::validate_safe_card_id(input.card_id.as_str())?;
        let _lock =
            crate::workflow_board_locks::acquire_card_lock(self.orchestrator_ref(), card_id).await;
        let revision = i64::try_from(input.expected_revision)
            .map_err(|_| Error::new(Code::InvalidInput, "expectedRevision out of range"))?;
        let project = {
            let conn = self.chat_conn()?;
            unlink_chat_card(&conn, card_id, revision, &utc_now_iso()).map_err(map_repo_err)?;
            legion_persistence::workflow_board_repo::get_card_detail(&conn, card_id)
                .map_err(map_repo_err)?
                .card
                .project_id
        };
        self.notify_project_change(&project);
        Ok(WorkflowBoardUnlinkChatResult {
            card_id: input.card_id.clone(),
        })
    }

    fn chat_conn(&self) -> Result<std::sync::MutexGuard<'_, Connection>, Error> {
        self.orchestrator_ref()
            .sink()
            .db()
            .lock()
            .map_err(|_| internal_err("Database lock poisoned"))
    }
}

fn require_unused(
    conn: &Connection,
    broker: &ManagedSpecMcp,
    authority: &ChatFeatureAuthority,
) -> Result<(), Error> {
    if chat_card_for_thread(conn, authority.thread_id())
        .map_err(map_repo_err)?
        .is_some_and(|card| !card.finished)
        || chat_message_created_card(conn, authority.message_id()).map_err(map_repo_err)?
    {
        return Err(refused("This chat already has a feature."));
    }
    if !agent_writes_allowed(conn, authority.project_id()) {
        return Err(refused(
            "This project's autonomy mode is Manual or Assist, so agents cannot create features. Tell the user they can create the feature on the workflow board, or change the mode there.",
        ));
    }
    broker
        .drafts
        .require_chat(conn, authority)
        .map_err(|_| refused("This turn can no longer create a feature."))
}
