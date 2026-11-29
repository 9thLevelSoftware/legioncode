use crate::workflow_board_cli_scan::ScannedCliProject;
use legion_contracts::workflow_board::{
    WorkflowBoardCardStatus, WorkflowBoardCliAdoptionBlocker, WorkflowBoardCliAdoptionDraft,
    WorkflowBoardCliAdoptionSchema, WorkflowBoardCliNativePreparationProposal,
    WorkflowBoardRequestError as Error, WorkflowBoardRequestErrorCode as Code, WorkflowBoardStage,
};
use rusqlite::Connection;

pub(crate) struct AdoptionAuthority<'a> {
    pub actor: &'a str,
    pub session: &'a str,
    pub proposal: &'a WorkflowBoardCliNativePreparationProposal,
    pub expected_compatibility_digest: Option<&'a str>,
}
impl AdoptionAuthority<'_> {
    pub(crate) fn validate_existing(
        existing: Option<&legion_persistence::workflow_board_repo::CliImportRow>,
        scan: &ScannedCliProject,
    ) -> Result<(), Error> {
        let Some(existing) = existing else {
            return Ok(());
        };
        let prior: legion_contracts::workflow_board::WorkflowBoardCliImportProvenance =
            serde_json::from_str(&existing.import_provenance_json)
                .map_err(|_| conflict("Existing CLI provenance cannot be safely adopted"))?;
        if existing.source_digest != scan.source_digest
            || prior
                .adoption
                .as_ref()
                .map(|draft| &draft.preparation_proposal_digest)
                != scan
                    .adoption
                    .as_ref()
                    .map(|draft| &draft.preparation_proposal_digest)
        {
            return Err(conflict(
                "Draft adoption cannot replace an existing native or imported card; reconcile its original state",
            ));
        }
        Ok(())
    }

    pub(crate) fn require(&self, conn: &Connection) -> Result<(), Error> {
        crate::workflow_board_approvals::require_approval_session(
            conn,
            self.actor,
            Some(self.session),
        )
    }

    pub(crate) fn prepare(&self, scan: &mut ScannedCliProject, now: &str) -> Result<(), Error> {
        if let Some(expected) = self.expected_compatibility_digest {
            let assessment = crate::workflow_board_cli_adoption_compatibility::assess(scan)?
                .ok_or_else(|| conflict("Whole-source compatibility assessment is unavailable"))?;
            if assessment.compatibility_digest!=expected || !matches!(assessment.verdict,legion_contracts::workflow_board::WorkflowBoardCliAdoptionCompatibilityVerdict::SupportedDraft|legion_contracts::workflow_board::WorkflowBoardCliAdoptionCompatibilityVerdict::NeedsNativeInput) {
                return Err(conflict("Whole-source draft compatibility is unsupported or changed; preview the exact source again"));
            }
        }
        let proposal = scan
            .spec_manifest
            .iter()
            .find(|entry| entry.spec_id == scan.spec_id)
            .and_then(|entry| entry.preparation_review.as_ref())
            .and_then(|review| review.native_preparation_proposal.as_ref())
            .ok_or_else(|| {
                conflict("A captured native preparation proposal is required for draft adoption")
            })?;
        if proposal != self.proposal
            || proposal.source.policy_version != 2
            || proposal.source.spec_id != scan.spec_id
            || proposal.spec_preparation_obligations.is_none()
        {
            return Err(conflict(
                "The reviewed native preparation proposal changed or cannot supply a typed native draft",
            ));
        }
        let bytes = serde_json::to_vec(proposal)
            .map_err(|_| conflict("The preparation proposal cannot be bound"))?;
        if bytes.len() > 512 * 1024 {
            return Err(conflict("The preparation proposal exceeds 512 KiB"));
        }
        let digest = legion_workflows::sha256_prefixed(&bytes);
        let mut blockers = vec![WorkflowBoardCliAdoptionBlocker {
            field: "preparation".into(), code: "native_semantic_review_required".into(),
            message: "Review and map the source decision, acceptance, testing, strategy and preparation obligations before native approval or execution".into(),
        }];
        blockers.extend(proposal.diagnostics.iter().take(64).map(|diagnostic| {
            WorkflowBoardCliAdoptionBlocker {
                field: diagnostic.field.clone(),
                code: diagnostic.code.clone(),
                message: diagnostic.message.clone(),
            }
        }));
        let authority =
            serde_json::to_vec(&(self.actor, self.session, &scan.source_digest, &digest))
                .map_err(|_| conflict("The draft adoption authority cannot be bound"))?;
        let spec_obligations =
            crate::workflow_board_cli_spec_obligations::build(scan, proposal, &digest)?;
        let plan_obligations =
            crate::workflow_board_cli_plan_obligations::build(scan, proposal, &digest)?;
        let historical_method_choices = crate::workflow_board_cli_method_history::capture(scan)?;
        scan.adoption = Some(WorkflowBoardCliAdoptionDraft {
            assurance_source: crate::workflow_board_cli_assurance_source::capture(scan)?,
            historical_method_choices: Some(historical_method_choices),
            plan_obligations: Some(plan_obligations),
            spec_obligations: Some(spec_obligations),
            schema_version: WorkflowBoardCliAdoptionSchema::V1,
            source_digest: scan.source_digest.clone(),
            preparation_proposal_digest: digest,
            preparation_source: proposal.source.clone(),
            artifact_identity_rule: proposal.artifact_identity_rule.clone(),
            adopted_by: self.actor.into(),
            adopted_at: now.into(),
            authority_digest: legion_workflows::sha256_prefixed(&authority),
            blockers,
        });
        scan.stage = WorkflowBoardStage::Spec;
        scan.status = WorkflowBoardCardStatus::Blocked;
        scan.execution_state.blocker = Some("CLI draft adoption requires exact native semantic mappings before approval or execution".into());
        Ok(())
    }
}
pub(crate) fn conflict(message: &str) -> Error {
    Error::new(Code::ContractConflict, message)
}
