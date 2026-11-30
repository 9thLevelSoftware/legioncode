use crate::{
    ProjectWorkflowBoardService,
    workflow_board_types::{db_lock_err, map_repo_err},
};
use legion_contracts::workflow_board::{
    VerificationOutputReceipt as Receipt, WorkflowBoardCliVerificationOutputHistory as History,
    WorkflowBoardCliVerificationOutputPreview as Preview,
    WorkflowBoardGetCliVerificationOutputInput as GetInput, WorkflowBoardRequestError as Error,
    WorkflowBoardRequestErrorCode as Code, WorkflowBoardRunCliVerificationOutputInput as RunInput,
};
use legion_persistence::workflow_board_repo::{
    self as repo, cli_verification_output as store, decision_delegation::DecisionPrincipal,
    planned_check_claims,
};
use rusqlite::Connection;
use serde::Serialize;
#[path = "workflow_board_cli_verification_output_finish.rs"]
mod finish;
#[path = "workflow_board_cli_verification_output_prepare.rs"]
mod preparation;
type Result<T> = std::result::Result<T, Error>;
fn denied(message: impl Into<String>) -> Error {
    Error::new(Code::InvalidStageTransition, message)
}
fn digest(value: &impl Serialize) -> Result<String> {
    Ok(legion_workflows::sha256_prefixed(
        &serde_json::to_vec(value).map_err(|_| denied("Output operation cannot encode"))?,
    ))
}
fn project(conn: &Connection, project: &str, card: &str) -> Result<()> {
    if repo::get_card_detail(conn, card)
        .map_err(map_repo_err)?
        .card
        .project_id
        != project
    {
        return Err(denied("Output card belongs to another project"));
    }
    Ok(())
}
fn authority(conn: &Connection, actor: DecisionPrincipal<'_>) -> Result<()> {
    if !legion_persistence::auth_records::active_human_session_grants(
        conn,
        actor.subject,
        actor.session,
        legion_contracts::permissions::EnvironmentScope::OrchestrationOperate,
        crate::http_auth::now_unix_ms(),
    )
    .map_err(|_| denied("Output authority unavailable"))?
    {
        return Err(denied(
            "A current authenticated human operate grant is required",
        ));
    }
    Ok(())
}
impl ProjectWorkflowBoardService {
    pub fn preview_cli_verification_output(&self, input: &GetInput) -> Result<Preview> {
        let conn = self
            .orchestrator_ref()
            .sink()
            .db()
            .lock()
            .map_err(|_| db_lock_err())?;
        project(&conn, input.project_id.as_str(), input.card_id.as_str())?;
        let row = repo::get_card_detail(&conn, input.card_id.as_str())
            .map_err(map_repo_err)?
            .card;
        let root = crate::workflow_board_fs::resolve_card_workspace_root(&conn, &row)?;
        crate::workflow_board_cli_source_guard::require_current(
            &conn,
            input.card_id.as_str(),
            &root,
        )?;
        let source =
            store::derive(&conn, input.card_id.as_str(), &input.check_id).map_err(map_repo_err)?;
        Ok(Preview {
            source_subject_digest: digest(&source)?,
            source,
        })
    }
    pub fn get_cli_verification_output_history(
        &self,
        input: &legion_contracts::workflow_board::WorkflowBoardGetCardInput,
    ) -> Result<History> {
        let conn = self
            .orchestrator_ref()
            .sink()
            .db()
            .lock()
            .map_err(|_| db_lock_err())?;
        project(
            &conn,
            input
                .project_id
                .as_ref()
                .ok_or_else(|| denied("Explicit project scope is required for output history"))?
                .as_str(),
            input.card_id.as_str(),
        )?;
        store::history(&conn, input.card_id.as_str()).map_err(map_repo_err)
    }
    pub async fn run_cli_verification_output(
        &self,
        input: &RunInput,
        actor: DecisionPrincipal<'_>,
    ) -> Result<Receipt> {
        if input.command_id.trim().is_empty()
            || input.command_id.len() > 256
            || input.command_id.chars().any(char::is_control)
        {
            return Err(denied("An explicit bounded commandId is required"));
        }
        let card = crate::workflow_board_fs::validate_safe_card_id(input.card_id.as_str())?;
        let _card_guard =
            crate::workflow_board_locks::acquire_card_lock(self.orchestrator_ref(), card).await;
        let request = digest(&(
            input,
            actor.subject,
            legion_workflows::sha256_prefixed(actor.session.as_bytes()),
        ))?;
        let id = format!(
            "verification-output:{}",
            digest(&(
                &input.project_id,
                &input.card_id,
                &input.command_id,
                actor.subject
            ))?
            .trim_start_matches("sha256:")
        );
        let root = {
            let conn = self
                .orchestrator_ref()
                .sink()
                .db()
                .lock()
                .map_err(|_| db_lock_err())?;
            authority(&conn, actor)?;
            project(&conn, input.project_id.as_str(), card)?;
            if let Some(prior) = store::read(&conn, &id).map_err(map_repo_err)? {
                if prior.input.command_id != input.command_id
                    || prior.input.request_digest != request
                {
                    return Err(denied(
                        "Command identity was reused with changed input or authorization",
                    ));
                }
                return Ok(prior);
            }
            if let Some(prior) = planned_check_claims::read(&conn, &id).map_err(map_repo_err)? {
                return Err(denied(if prior.settlement.is_some() {
                    "The previous attempt ended without output evidence; use a fresh explicit commandId"
                } else {
                    "The previous attempt is unobserved and its checkout remains fenced"
                }));
            }
            crate::workflow_board_fs::resolve_card_workspace_root(
                &conn,
                &repo::get_card_detail(&conn, card)
                    .map_err(map_repo_err)?
                    .card,
            )?
        };
        let checkout = crate::workflow_board_execute_admission::checkout_identity(
            root.to_str()
                .ok_or_else(|| denied("Checkout identity unavailable"))?,
        )
        .ok_or_else(|| denied("Checkout identity unavailable"))?;
        let _checkout_guard = crate::workflow_board_locks::acquire_checkout_dispatch(
            self.orchestrator_ref(),
            &checkout,
        )
        .await;
        let prepared = preparation::prepare(self, input, actor, root, checkout, id, request)?;
        let manual = crate::workflow_board_checks::manual_claim::ManualCheck {
            orchestrator: self.orchestrator_ref(),
            card_id: card,
            check_id: &input.check_id,
            receipt_id: &prepared.id,
            checkout: &prepared.checkout,
            card_revision: prepared.source.card_revision,
            snapshot: &prepared.product,
            source: &prepared.inputs,
        };
        let execution = crate::workflow_board_checks::execute_owned_output_check(
            &prepared.root,
            &prepared.argv,
            &prepared.runner,
            &manual,
            || preparation::revalidate_claimed(self, input, actor, &prepared),
        )
        .await?;
        let result = if execution.exit_code == Some(0) {
            finish::finish(self, input, actor, &prepared, &execution, &manual)
        } else {
            Err(denied(
                "The owned command ended unsuccessfully; no output evidence was admitted",
            ))
        };
        if result.is_err() {
            manual.settle(&execution.owner, &execution.lifecycle)?;
        }
        result.inspect(|_| self.notify_project_change(input.project_id.as_str()))
    }
}
