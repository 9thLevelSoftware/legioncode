use super::{ProjectWorkflowBoardService, release_project_root, verify_accepted_commit_source};
#[path = "workflow_board_release_check_source.rs"]
pub(super) mod source_tree;
use crate::{
    workflow_board_check_identity::CheckLaunchIdentity,
    workflow_board_execute_admission::{
        checkout_has_active_writer_excluding_key, checkout_identity,
    },
    workflow_board_locks::try_acquire_checkout_dispatch,
};
use legion_contracts::workflow_board::{
    product::{ProductTargetErrorCode, ProductTargetRequestError},
    release::{
        ProductReleaseNativeCheck, ProductReleaseNativeCheckPhase,
        ProductReleaseNativeCheckReceipt, RunReleaseNativeCheckInput,
    },
};
use legion_persistence::{
    product_release_repo::native_check as repo, product_target_repo::ProductTargetError,
};
use std::path::PathBuf;
struct Capture {
    root: PathBuf,
    physical: PathBuf,
    checkout: String,
    anchor: String,
    check: ProductReleaseNativeCheck,
    identity: CheckLaunchIdentity,
    source_digest: String,
    source_identity: String,
}
impl Capture {
    fn new(
        root: PathBuf,
        checkout: String,
        check: ProductReleaseNativeCheck,
        source: String,
    ) -> Result<Self, ProductTargetRequestError> {
        let physical = root
            .canonicalize()
            .map_err(|_| invalid("Project checkout unavailable"))?;
        let anchor = source
            .strip_prefix("commit:")
            .ok_or_else(|| invalid("Exact candidate commit required"))?
            .to_owned();
        let source_digest = verify_accepted_commit_source(&root, &anchor)?;
        let identity = CheckLaunchIdentity::capture(&root, &check.argv[0])
            .map_err(|error| invalid(error.message))?;
        Ok(Self {
            root,
            physical,
            checkout,
            anchor,
            check,
            identity,
            source_digest,
            source_identity: source,
        })
    }
    fn receipt(
        &self,
        input: &RunReleaseNativeCheckInput,
        actor: &str,
    ) -> Result<ProductReleaseNativeCheckReceipt, ProductTargetRequestError> {
        Ok(ProductReleaseNativeCheckReceipt {
            receipt_id:format!("release-check-{}",uuid::Uuid::new_v4()), command_id:input.command_id.clone(),project_id:input.project_id.as_str().into(),candidate_id:input.candidate_id.clone(),candidate_digest:input.candidate_digest.clone(),baseline_id:input.expected_baseline_id.clone().ok_or_else(||invalid("Accepted baseline required"))?,criterion_id:input.criterion_id.clone(),check_digest:repo::check_digest(&self.check).map_err(super::super::product::map_error)?,
            source_identity:self.source_identity.clone(),checkout_digest:legion_workflows::sha256_prefixed(self.checkout.as_bytes()),source_digest:self.source_digest.clone(),runner_digest:self.identity.digest.clone(),authorized_by:actor.into(),claimed_at:crate::outbox_state::utc_now_iso(),phase:ProductReleaseNativeCheckPhase::Claimed,result:None,exit_code:None,stdout_digest:None,stdout_excerpt:None,stderr_excerpt:None,source_digest_after:None,runner_digest_after:None,completed_at:None,
            limitations:"Mutable checkout and direct executable/environment endpoint measurements only; ignored dependencies, external inputs and the whole toolchain are not immutable. Unobserved claims are never automatically retried; settled unavailable runs do not establish a verification result.".into(),
        })
    }
}
impl ProjectWorkflowBoardService {
    pub async fn run_release_native_check(
        &self,
        actor: &str,
        session: &str,
        input: &RunReleaseNativeCheckInput,
    ) -> Result<ProductReleaseNativeCheckReceipt, ProductTargetRequestError> {
        self.run_release_native_check_guarded(actor, session, input, &|_| Ok(()))
            .await
    }
    pub(crate) async fn run_release_native_check_guarded(
        &self,
        actor: &str,
        session: &str,
        input: &RunReleaseNativeCheckInput,
        guard: &(dyn Fn(&rusqlite::Connection) -> Result<(), ProductTargetError> + Send + Sync),
    ) -> Result<ProductReleaseNativeCheckReceipt, ProductTargetRequestError> {
        let (check, source, root) = {
            let conn = self
                .orchestrator
                .sink()
                .db()
                .lock()
                .map_err(|_| super::super::product::internal_error())?;
            super::super::product::require_project(&conn, &input.project_id)?;
            guard(&conn).map_err(super::super::product::map_error)?;
            repo::authority(&conn, actor, session, crate::http_auth::now_unix_ms())
                .map_err(super::super::product::map_error)?;
            if let Some(receipt) = repo::replay(&conn, input, actor, session)
                .map_err(super::super::product::map_error)?
            {
                return Ok(receipt);
            }
            let (check, source) =
                repo::prepare(&conn, input).map_err(super::super::product::map_error)?;
            (
                check,
                source,
                release_project_root(&conn, &input.project_id)?,
            )
        };
        let checkout = root
            .to_str()
            .and_then(checkout_identity)
            .ok_or_else(|| invalid("Physical checkout identity unavailable"))?;
        let _guard = try_acquire_checkout_dispatch(&self.orchestrator, &checkout)
            .map_err(|()| invalid("Checkout dispatch is already in progress"))?;
        let capture = Capture::new(root, checkout, check, source)?;
        let mut receipt = capture.receipt(input, actor)?;
        self.claim_release_native_check(actor, session, input, &receipt, &capture, guard)?;
        self.notify_project(input.project_id.as_str());
        let settled = collect(&capture, &mut receipt).await;
        let result = if settled {
            self.finish_release_native_check(
                actor,
                session,
                input,
                receipt.clone(),
                &capture,
                guard,
            )
        } else {
            Err(invalid(
                "Native collector lifecycle is unobserved; checkout remains fenced",
            ))
        };
        let result = match result {
            Ok(receipt) => receipt,
            Err(error) => {
                receipt.limitations =
                    format!("{} Unavailable: {}", receipt.limitations, error.message);
                let conn = self
                    .orchestrator
                    .sink()
                    .db()
                    .lock()
                    .map_err(|_| super::super::product::internal_error())?;
                repo::record_collector_unavailable(&conn, input, actor, session, receipt, settled)
                    .map_err(super::super::product::map_error)?
            }
        };
        self.notify_project(input.project_id.as_str());
        Ok(result)
    }
    fn claim_release_native_check(
        &self,
        actor: &str,
        session: &str,
        input: &RunReleaseNativeCheckInput,
        receipt: &ProductReleaseNativeCheckReceipt,
        capture: &Capture,
        guard: &(dyn Fn(&rusqlite::Connection) -> Result<(), ProductTargetError> + Send + Sync),
    ) -> Result<(), ProductTargetRequestError> {
        let conn = self
            .orchestrator
            .sink()
            .db()
            .lock()
            .map_err(|_| super::super::product::internal_error())?;
        if checkout_has_active_writer_excluding_key(&conn, &capture.checkout, None)
            .map_err(|error| invalid(error.message))?
        {
            return Err(invalid("Checkout has a queued or active native writer"));
        }
        if release_project_root(&conn, &input.project_id)?
            .canonicalize()
            .ok()
            .as_ref()
            != Some(&capture.physical)
        {
            return Err(invalid("Project checkout changed before Check claim"));
        }
        let tx = conn
            .unchecked_transaction()
            .map_err(|error| invalid(error.to_string()))?;
        guard(&tx).map_err(super::super::product::map_error)?;
        repo::claim(
            &conn,
            input,
            actor,
            session,
            receipt,
            crate::http_auth::now_unix_ms(),
        )
        .map_err(super::super::product::map_error)?;
        tx.commit().map_err(|error| invalid(error.to_string()))
    }
    fn finish_release_native_check(
        &self,
        actor: &str,
        session: &str,
        input: &RunReleaseNativeCheckInput,
        receipt: ProductReleaseNativeCheckReceipt,
        capture: &Capture,
        guard: &(dyn Fn(&rusqlite::Connection) -> Result<(), ProductTargetError> + Send + Sync),
    ) -> Result<ProductReleaseNativeCheckReceipt, ProductTargetRequestError> {
        let conn = self
            .orchestrator
            .sink()
            .db()
            .lock()
            .map_err(|_| super::super::product::internal_error())?;
        repo::complete(
            &conn,
            input,
            actor,
            session,
            receipt,
            crate::http_auth::now_unix_ms(),
            |conn| {
                guard(conn)?;
                if release_project_root(conn, &input.project_id)
                    .map_err(|error| ProductTargetError::InvalidInput(error.message))?
                    .canonicalize()
                    .ok()
                    .as_ref()
                    != Some(&capture.physical)
                {
                    return Err(ProductTargetError::InvalidInput(
                        "Project checkout changed during Check".into(),
                    ));
                }
                let source = verify_accepted_commit_source(&capture.root, &capture.anchor).ok();
                let runner = CheckLaunchIdentity::capture(&capture.root, &capture.check.argv[0])
                    .ok()
                    .map(|identity| identity.digest);
                repo::authority(conn, actor, session, crate::http_auth::now_unix_ms())?;
                guard(conn)?;
                Ok((source, runner))
            },
        )
        .map_err(super::super::product::map_error)
    }
}
async fn collect(capture: &Capture, receipt: &mut ProductReleaseNativeCheckReceipt) -> bool {
    match tokio::time::timeout(
        std::time::Duration::from_secs(30),
        crate::workflow_board_checks::execute_release_check(
            &capture.root,
            &capture.check.argv,
            &capture.identity,
        ),
    )
    .await
    {
        Ok(Ok(output)) => {
            receipt.exit_code = output.exit_code;
            receipt.stdout_digest = output.stdout_digest;
            receipt.stdout_excerpt = output.stdout_excerpt;
            receipt.stderr_excerpt = output.stderr_excerpt;
            receipt.completed_at = Some(crate::outbox_state::utc_now_iso());
            true
        }
        Ok(Err(error)) => {
            receipt.stderr_excerpt = Some(error.message);
            false
        }
        Err(_) => {
            receipt.stderr_excerpt=Some("Native release Check exceeded its 30 second limit; owned cleanup requested but process lifecycle is unobserved.".into());
            false
        }
    }
}
fn invalid(message: impl Into<String>) -> ProductTargetRequestError {
    ProductTargetRequestError::new(ProductTargetErrorCode::InvalidTransition, message.into())
}
