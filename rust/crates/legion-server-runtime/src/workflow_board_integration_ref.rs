use super::git_integration::integration_ref::{Advance, Capture};
use crate::{
    ProjectWorkflowBoardService,
    workflow_board_execute_admission::{
        checkout_has_active_writer_excluding_key, checkout_identity,
    },
    workflow_board_locks::try_acquire_checkout_dispatch,
};
use legion_contracts::{
    ids::ProjectId,
    permissions::EnvironmentScope,
    workflow_board::{
        ProductAdvanceIntegrationRefInput as Input, ProductIntegrationRefPhase as Phase,
        ProductIntegrationRefPreview as Preview, ProductIntegrationRefPreviewInput as PreviewInput,
        ProductIntegrationRefReceipt as Receipt, ProductIntegrationRefSubject as Subject,
        ProductIntegrationRefTargetState as TargetState,
        product::{ProductTargetErrorCode as Code, ProductTargetRequestError as Error},
    },
};
use legion_persistence::product_release_repo::{
    integration_ref_authority::require_current, integration_ref_journal as journal,
};
use rusqlite::Connection;
use std::path::{Path, PathBuf};

type Result<T> = std::result::Result<T, Error>;

#[path = "workflow_board_integration_ref_recovery.rs"]
mod recovery;

fn invalid(message: impl Into<String>) -> Error {
    Error::new(Code::InvalidTransition, message)
}

fn store_error(error: &legion_persistence::product_target_repo::ProductTargetError) -> Error {
    invalid(error.to_string())
}

fn resolve_root(conn: &Connection, project: &ProjectId) -> Result<PathBuf> {
    let root: String = conn
        .query_row("SELECT workspace_root FROM projection_projects WHERE project_id=?1 AND deleted_at IS NULL",
            [project.as_str()], |row| row.get(0))
        .map_err(|_| invalid("Current project checkout is unavailable"))?;
    Path::new(&root)
        .canonicalize()
        .map_err(|_| invalid("Current project checkout is unavailable"))
}

fn require_grants(conn: &Connection, actor: &str, session: &str) -> Result<()> {
    for scope in [
        EnvironmentScope::OrchestrationOperate,
        EnvironmentScope::SourceControlWrite,
    ] {
        if !legion_persistence::auth_records::active_human_session_grants(
            conn,
            actor,
            session,
            scope,
            crate::http_auth::now_unix_ms(),
        )
        .map_err(|_| invalid("Current integration authority could not be verified"))?
        {
            return Err(invalid(
                "Managing an integration ref requires a current human session with workflow and source control write access",
            ));
        }
    }
    Ok(())
}

fn require_current_dispatch(
    conn: &Connection,
    project: &ProjectId,
    subject: &Subject,
    root: &Path,
    checkout: &str,
    actor: &str,
    session: &str,
) -> Result<()> {
    require_grants(conn, actor, session)?;
    let prepared = require_current(conn, project.as_str(), &subject.authority.candidate_id)
        .map_err(|error| store_error(&error))?;
    if prepared.authority != subject.authority
        || prepared.desired_commit != subject.desired_commit
        || resolve_root(conn, project)? != root
    {
        return Err(invalid(
            "The release candidate evidence or checkout changed before authorization",
        ));
    }
    if checkout_has_active_writer_excluding_key(conn, checkout, None)
        .map_err(|error| invalid(error.message))?
    {
        return Err(invalid(
            "A native writer still owns the integration checkout",
        ));
    }
    Ok(())
}

impl ProjectWorkflowBoardService {
    pub async fn preview_integration_ref(&self, input: &PreviewInput) -> Result<Preview> {
        let board = self.clone();
        let input = input.clone();
        tokio::task::spawn_blocking(move || {
            let (capture, subject, root) =
                board.capture_integration_ref(&input.project_id, &input.candidate_id)?;
            let conn = board
                .orchestrator_ref()
                .sink()
                .db()
                .lock()
                .map_err(|_| invalid("Integration ref state unavailable"))?;
            let prepared = require_current(&conn, input.project_id.as_str(), &input.candidate_id)
                .map_err(|error| store_error(&error))?;
            if prepared.authority != subject.authority
                || resolve_root(&conn, &input.project_id)? != root
            {
                return Err(invalid(
                    "Release candidate or checkout changed during inspection",
                ));
            }
            let current_claim =
                journal::current(&conn, &subject.repository_digest, &subject.target_ref)
                    .map_err(|error| store_error(&error))?;
            let latest_receipt =
                journal::latest(&conn, input.project_id.as_str(), &subject.target_ref)
                    .map_err(|error| store_error(&error))?;
            let target_state = capture.subject().target_state;
            let can_advance = current_claim.is_none() && target_state == TargetState::CanAdvance;
            Ok(Preview {
                subject,
                can_advance,
                target_state,
                current_claim,
                latest_receipt,
            })
        })
        .await
        .map_err(|_| invalid("Integration source inspection ended without an observation"))?
    }

    pub async fn advance_integration_ref(
        &self,
        input: &Input,
        actor: &str,
        session: &str,
    ) -> Result<Receipt> {
        let board = self.clone();
        let input = input.clone();
        let actor = actor.to_owned();
        let session = session.to_owned();
        tokio::task::spawn_blocking(move || board.advance_integration_ref_blocking(&input, &actor, &session))
            .await.map_err(|_| invalid("Integration effect outcome is unknown; inspect its existing claim before taking further action"))?
    }

    fn capture_integration_ref(
        &self,
        project: &ProjectId,
        candidate: &str,
    ) -> Result<(Capture, Subject, PathBuf)> {
        let (prepared, root) = {
            let conn = self
                .orchestrator_ref()
                .sink()
                .db()
                .lock()
                .map_err(|_| invalid("Integration ref state unavailable"))?;
            (
                require_current(&conn, project.as_str(), candidate)
                    .map_err(|error| store_error(&error))?,
                resolve_root(&conn, project)?,
            )
        };
        let capture = Capture::new(&root, project.as_str(), &prepared.desired_commit)?;
        let git = capture.subject();
        let subject = Subject {
            authority: prepared.authority,
            repository_digest: git.common_dir_digest.clone(),
            checkout_digest: git.checkout_digest.clone(),
            source_digest: git.source_digest.clone(),
            git_runner_digest: git.git_runner_digest.clone(),
            target_ref: git.target_ref.clone(),
            expected_old_commit: git.expected_old_oid.clone(),
            desired_commit: git.desired_oid.clone(),
        };
        Ok((capture, subject, root))
    }

    fn claim_integration_ref(
        &self,
        input: &Input,
        root: &Path,
        checkout: &str,
        actor: &str,
        session: &str,
    ) -> Result<journal::Admission> {
        let conn = self
            .orchestrator_ref()
            .sink()
            .db()
            .lock()
            .map_err(|_| invalid("Integration ref state unavailable"))?;
        require_current_dispatch(
            &conn,
            &input.project_id,
            &input.subject,
            root,
            checkout,
            actor,
            session,
        )?;
        journal::begin_at(
            &conn,
            input,
            actor,
            session,
            root,
            crate::http_auth::now_unix_ms(),
            &crate::outbox_state::utc_now_iso(),
        )
        .map_err(|error| store_error(&error))
    }

    fn advance_integration_ref_blocking(
        &self,
        input: &Input,
        actor: &str,
        session: &str,
    ) -> Result<Receipt> {
        {
            let conn = self
                .orchestrator_ref()
                .sink()
                .db()
                .lock()
                .map_err(|_| invalid("Integration ref state unavailable"))?;
            require_grants(&conn, actor, session)?;
            if let Some(replayed) = journal::replay(
                &conn,
                input,
                actor,
                session,
                crate::http_auth::now_unix_ms(),
            )
            .map_err(|error| store_error(&error))?
            {
                return Ok(replayed);
            }
        }
        let (capture, current, root) =
            self.capture_integration_ref(&input.project_id, &input.subject.authority.candidate_id)?;
        if current != input.subject || capture.subject().target_state != TargetState::CanAdvance {
            return Err(invalid(
                "The exact integration target is no longer eligible for advancement. Inspect the current ref.",
            ));
        }
        let checkout = root
            .to_str()
            .and_then(checkout_identity)
            .ok_or_else(|| invalid("The physical integration checkout is unavailable"))?;
        let _checkout = try_acquire_checkout_dispatch(self.orchestrator_ref(), &checkout)
            .map_err(|()| invalid("A native operation already owns the integration checkout"))?;
        let claim = match self.claim_integration_ref(input, &root, &checkout, actor, session)? {
            journal::Admission::New(claim) => claim,
            journal::Admission::Replay(receipt) => return Ok(receipt),
        };
        let (phase, observed, note) = match capture.advance_guarded(|| {
            self.orchestrator_ref()
                .sink()
                .db()
                .lock()
                .is_ok_and(|conn| {
                    require_current_dispatch(
                        &conn,
                        &input.project_id,
                        &current,
                        &root,
                        &checkout,
                        actor,
                        session,
                    )
                    .is_ok()
                })
        }) {
            Advance::Advanced => (
                Phase::Advanced,
                Some(current.desired_commit),
                "The exact local integration ref advanced to the verified candidate.",
            ),
            Advance::RefChanged(commit) => (
                Phase::RefChanged,
                commit,
                "The source or target changed before a Git write was started. Inspect the current ref.",
            ),
            Advance::Unavailable => (
                Phase::Unavailable,
                None,
                "Integration authority changed before a Git write was started.",
            ),
            Advance::InDoubt(commit) => (
                Phase::InDoubt,
                commit,
                "The attempted Git write did not establish a confirmed outcome. The integration ref remains reserved.",
            ),
        };
        let conn = self.orchestrator_ref().sink().db().lock().map_err(|_| {
            invalid("Integration effect observed but its receipt could not be opened")
        })?;
        let receipt = journal::finish(
            &conn,
            &claim,
            phase,
            observed.as_deref(),
            Some(note),
            &crate::outbox_state::utc_now_iso(),
        )
        .map_err(|error| store_error(&error))?;
        drop(conn);
        self.notify_project_change(input.project_id.as_str());
        Ok(receipt)
    }
}
