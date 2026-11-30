use crate::{
    ProjectWorkflowBoardService,
    workflow_board_types::{db_lock_err, internal, map_repo_err},
};
use legion_contracts::workflow_board::{
    WorkflowBoardAdoptCliDecisionGraphInput as Adopt,
    WorkflowBoardAdoptCliDecisionGraphResult as Output, WorkflowBoardCliAdoptionBlocker,
    WorkflowBoardCliDecisionAdoptionPreview as Preview,
    WorkflowBoardCliDecisionAdoptionVerdict as Verdict, WorkflowBoardCliPlanningAuthority,
    WorkflowBoardPreviewCliDecisionAdoptionInput as Input, WorkflowBoardRequestError as Error,
    WorkflowBoardRequestErrorCode as Code,
};
use legion_persistence::workflow_board_repo::{
    self as repo,
    cli_adoption_decision_mapping::{self as mapping, MapCliDecisionsInput},
    decision_delegation::DecisionPrincipal,
};
use rusqlite::Connection;

impl ProjectWorkflowBoardService {
    pub fn preview_cli_decision_adoption(&self, input: &Input) -> Result<Preview, Error> {
        let conn = self
            .orchestrator_ref()
            .sink()
            .db()
            .lock()
            .map_err(|_| db_lock_err())?;
        preview(&conn, input)
    }

    pub async fn adopt_cli_decision_graph(
        &self,
        input: &Adopt,
        actor: DecisionPrincipal<'_>,
    ) -> Result<Output, Error> {
        {
            let conn = self
                .orchestrator_ref()
                .sink()
                .db()
                .lock()
                .map_err(|_| db_lock_err())?;
            crate::workflow_board_approvals::require_approval_session(
                &conn,
                actor.subject,
                Some(actor.session),
            )?;
        }
        let proposed = self.preview_cli_decision_adoption(&Input {
            project_id: input.project_id.clone(),
            card_id: input.card_id.clone(),
        })?;
        require_match(&proposed, input)?;
        let graph = proposed
            .proposal
            .ok_or_else(|| internal("Decision source proposal unavailable"))?
            .graph;
        let mapping = MapCliDecisionsInput {
            graph: legion_contracts::workflow_board::WorkflowBoardSetDecisionGraphInput {
                card_id: input.card_id.clone(),
                expected_revision: input.expected_revision,
                graph,
            },
            expected_manifest_digest: input.expected_spec_manifest_digest.clone(),
        };
        let record = self
            .map_cli_decisions_admitted(&mapping, actor, input)
            .await?;
        Ok(Output {
            project_id: input.project_id.clone(),
            card_id: input.card_id.clone(),
            revision: record.card_revision,
            graph_digest: record.digest,
            manifest_digest: input.expected_spec_manifest_digest.clone(),
            recorded_by: record.recorded_by,
            recorded_at: record.recorded_at,
        })
    }
}

fn add(result: &mut Preview, field: &str, message: &str) {
    result.blockers.push(WorkflowBoardCliAdoptionBlocker {
        field: field.into(),
        code: "decision_adoption_blocked".into(),
        message: message.chars().take(512).collect(),
    });
}

pub(crate) fn preview(conn: &Connection, input: &Input) -> Result<Preview, Error> {
    crate::workflow_board_cli_spec_mapping::require_mapping_project(
        conn,
        input.card_id.as_str(),
        Some(&input.project_id),
    )?;
    let detail = repo::get_card_detail(conn, input.card_id.as_str()).map_err(map_repo_err)?;
    let (source_digest, spec_manifest_digest, proposal) =
        mapping::preview_source(conn, input.card_id.as_str()).map_err(map_repo_err)?;
    let graph_digest = proposal
        .as_ref()
        .map(|p| {
            serde_json::to_vec(&p.graph).map(|bytes| legion_workflows::sha256_prefixed(&bytes))
        })
        .transpose()
        .map_err(|e| internal(e.to_string()))?;
    let mut result = Preview {
        schema_version: "legioncode-cli-decision-adoption/v1".into(),
        project_id: input.project_id.clone(),
        card_id: input.card_id.clone(),
        card_revision: u64::try_from(detail.card.revision).map_err(|e| internal(e.to_string()))?,
        source_digest,
        spec_manifest_digest,
        existing_graph_digest: None,
        mapped_graph_digest: mapping::mapped_graph_digest(conn, input.card_id.as_str())
            .map_err(map_repo_err)?,
        authority: WorkflowBoardCliPlanningAuthority::UnverifiedSource,
        requires_native_resolution: proposal
            .as_ref()
            .is_some_and(|p| p.graph.nodes.iter().any(|n| n.blocking)),
        proposal,
        graph_digest,
        comparisons: vec![],
        comparison_mapping_digest: None,
        comparison_selections: vec![],
        verdict: Verdict::Blocked,
        blockers: vec![],
        adoption_digest: String::new(),
    };
    match repo::decision_graph::get(conn, input.card_id.as_str()) {
        Ok(graph) => result.existing_graph_digest = graph.map(|g| g.digest),
        Err(error) => add(&mut result, "nativeGraph", &error.to_string()),
    }
    if detail.card.stage != "spec"
        || !matches!(detail.card.status.as_str(), "active" | "blocked")
        || detail.card.archived_at.is_some()
    {
        add(
            &mut result,
            "card",
            "Decision source adoption requires an active draft Spec",
        );
    }
    let root = crate::workflow_board_fs::resolve_card_workspace_root(conn, &detail.card)?;
    if let Err(error) =
        crate::workflow_board_cli_source_guard::require_current(conn, input.card_id.as_str(), &root)
    {
        add(&mut result, "source", &error.message);
    }
    crate::workflow_board_cli_comparisons_adoption::populate(conn, &mut result)?;
    validate_candidate(conn, &mut result);
    if serde_json::to_vec(&result)
        .map_err(|e| internal(e.to_string()))?
        .len()
        > 512 * 1024
    {
        result.proposal = None;
        result.comparisons.clear();
        result.comparison_selections.clear();
        add(
            &mut result,
            "source",
            "Decision preview exceeds the bounded native adoption descriptor",
        );
    }
    if result.blockers.is_empty() {
        result.verdict = Verdict::Adoptable;
    }
    result.adoption_digest = legion_workflows::sha256_prefixed(
        &serde_json::to_vec(&result).map_err(|e| internal(e.to_string()))?,
    );
    Ok(result)
}

fn validate_candidate(conn: &Connection, result: &mut Preview) {
    let Some(proposal) = &result.proposal else {
        add(
            result,
            "source",
            "No supported structured source decisions are available",
        );
        return;
    };
    let input = MapCliDecisionsInput {
        graph: legion_contracts::workflow_board::WorkflowBoardSetDecisionGraphInput {
            card_id: result.card_id.clone(),
            expected_revision: result.card_revision,
            graph: proposal.graph.clone(),
        },
        expected_manifest_digest: result.spec_manifest_digest.clone(),
    };
    if let Err(error) = mapping::validate_preview(conn, &input) {
        add(result, "nativeGraph", &error.to_string());
    }
}

fn require_match(preview: &Preview, input: &Adopt) -> Result<(), Error> {
    if preview.verdict != Verdict::Adoptable
        || preview.card_revision != input.expected_revision
        || preview.spec_manifest_digest != input.expected_spec_manifest_digest
        || preview.adoption_digest != input.expected_adoption_digest
    {
        return Err(Error::new(
            Code::ContractConflict,
            "Decision adoption preview is blocked or stale; inspect the exact source proposal again",
        ));
    }
    Ok(())
}

pub(crate) fn verify_admission(conn: &Connection, input: &Adopt) -> Result<(), Error> {
    require_match(
        &preview(
            conn,
            &Input {
                project_id: input.project_id.clone(),
                card_id: input.card_id.clone(),
            },
        )?,
        input,
    )
}

pub(crate) fn with_admission<T>(
    conn: &Connection,
    input: &Adopt,
    commit: impl FnOnce(&Connection) -> Result<T, Error>,
) -> Result<T, Error> {
    crate::workflow_board_cli_spec_mapping::require_mapping_project(
        conn,
        input.card_id.as_str(),
        Some(&input.project_id),
    )?;
    let card = repo::get_card_detail(conn, input.card_id.as_str()).map_err(map_repo_err)?;
    let root = crate::workflow_board_fs::resolve_card_workspace_root(conn, &card.card)?;
    crate::workflow_board_cli_source_guard::with_current(
        conn,
        input.card_id.as_str(),
        &root,
        |tx| {
            verify_admission(tx, input)?;
            commit(tx)
        },
    )
}
