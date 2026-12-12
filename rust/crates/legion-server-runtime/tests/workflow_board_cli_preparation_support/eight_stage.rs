use super::plan_mapping::{assert_approved_plan_mapping, read_mapping, use_mapped_plan};
use super::{TestResult, digest, preview_input, setup_m2_board, write_preparation};
use legion_contracts::workflow_board::{
    WorkflowBoardAdoptCliDraftInput, WorkflowBoardCliAdoptionPhaseStatus as Status,
    WorkflowBoardPreparationStage, WorkflowBoardStage,
};
use legion_persistence::workflow_board_repo::{
    cli_adoption_plan_mapping as mapping, cli_adoption_spec_mapping as spec_mapping,
    decision_delegation::DecisionPrincipal,
};
use serde_json::{Value, json};
use std::{fs, path::Path};

const SPEC: &str = ".legion-cli/specs/spec-integrity";
const DESIGN_FIELDS: [&str; 4] = [
    "decision",
    "interfaces",
    "failureCompatibility",
    "verification",
];
const PLAN_STAGES: [(&str, &[&str]); 6] = [
    ("user-experience", &DESIGN_FIELDS),
    ("functional-design", &DESIGN_FIELDS),
    ("architecture", &DESIGN_FIELDS),
    ("nfr-design", &DESIGN_FIELDS),
    ("infrastructure-design", &DESIGN_FIELDS),
    (
        "delivery-handoff",
        &["installation", "recovery", "externalChecks", "operator"],
    ),
];

pub(super) fn reference_fingerprint(
    spec_artifacts: &Value,
) -> Result<String, Box<dyn std::error::Error>> {
    let mut inputs: Vec<(String, String)> = spec_artifacts
        .as_array()
        .ok_or("specArtifacts")?
        .iter()
        .flat_map(|artifact| artifact["inputs"].as_array().into_iter().flatten())
        .map(|input| {
            Ok((
                input["path"].as_str().ok_or("path")?.to_owned(),
                input["digest"].as_str().ok_or("digest")?.to_owned(),
            ))
        })
        .collect::<Result<_, Box<dyn std::error::Error>>>()?;
    inputs.sort();
    inputs.dedup();
    let canonical = Value::Array(
        inputs
            .into_iter()
            .map(|(path, digest)| json!({"digest": digest, "path": path}))
            .collect(),
    );
    Ok(digest(serde_json::to_string(&canonical)?.as_bytes()))
}

fn source(root: &Path, spec_refs: [&str; 2]) -> Result<Value, Box<dyn std::error::Error>> {
    let mut source = super::plan_mapping::source_document(root)?;
    let context =
        json!({"path": format!("{SPEC}/preparation/context.md"), "digest": digest(b"context")});
    let requirements = json!({"path": format!("{SPEC}/preparation/requirements.md"), "digest": digest(b"requirements")});
    let mut plan_artifacts = Vec::new();
    for (stage, fields) in PLAN_STAGES {
        let path = format!(".legion-cli/plans/spec-integrity/{stage}.md");
        let full = root.join(&path);
        fs::create_dir_all(full.parent().ok_or("parent")?)?;
        fs::write(full, stage)?;
        let fields: serde_json::Map<String, Value> = fields
            .iter()
            .map(|field| {
                (
                    (*field).to_owned(),
                    json!(format!("{stage} {field} for exact local scope")),
                )
            })
            .collect();
        plan_artifacts.push(json!({"stage": stage, "path": path, "digest": digest(stage.as_bytes()), "inputs": [context, requirements], "fields": fields}));
    }
    source["planArtifacts"] = Value::Array(plan_artifacts);
    let evidence = |stage: &str| match stage {
        "context" => spec_refs[0].to_owned(),
        "requirements" => spec_refs[1].to_owned(),
        _ => format!(
            "{}#outcomes",
            requirements["path"].as_str().unwrap_or_default()
        ),
    };
    source["assessment"]["stageDecisions"] = Value::Array(
        ["context", "requirements"]
            .into_iter()
            .chain(PLAN_STAGES.map(|(stage, _)| stage))
            .map(|stage| json!({"stage": stage, "decision": "required", "rationale": "Required for this governed change", "evidenceRefs": [evidence(stage)]}))
            .collect(),
    );
    source["assessment"]["inputFingerprint"] =
        json!(reference_fingerprint(&source["specArtifacts"])?);
    write_preparation(root, &source)?;
    Ok(source)
}

pub(super) async fn prove_all_eight_required(spec_refs: [&str; 2]) -> TestResult {
    let (_temp, orch, board, root) = setup_m2_board()?;
    let written = source(Path::new(&root), spec_refs)?;
    assert_eq!(
        written["assessment"]["inputFingerprint"],
        "91f5b5dd981ff3abc03d7908889309f6a3c6bb44db4305d9645b35b64a865302",
        "Single-input reference vector from the CLI at 86c115ce"
    );
    Box::pin(approve_written_source(&orch, &board)).await
}

/// A source written by legion-cli 86c115ce's own serializers (block YAML, schema defaults).
pub(super) async fn prove_cli_written_source() -> TestResult {
    let (_temp, orch, board, root) = setup_m2_board()?;
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/cli-86c-eight-stage");
    copy_tree(&fixture, Path::new(&root))?;
    Box::pin(approve_written_source(&orch, &board)).await?;
    let detail = board.get_card_detail(&serde_json::from_value(
        json!({"cardId":"cli-spec-integrity","projectId":"proj-board-1"}),
    )?)?;
    let criterion = &detail.spec.acceptance_criteria[0];
    assert_eq!(
        (criterion.kind, criterion.priority),
        (
            Some(legion_contracts::workflow_board::WorkflowBoardAcceptanceCriterionKind::Behavior),
            Some(legion_contracts::workflow_board::WorkflowBoardAcceptancePriority::P0)
        )
    );
    let manifest = serde_json::to_value(
        detail
            .cli_import
            .as_ref()
            .and_then(|import| import.adoption.as_ref())
            .ok_or("adoption")?,
    )?;
    let carried = |phase: &str, key: &str| {
        manifest[phase]["obligations"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|row| row["key"] == key)
            .map(|row| row["payload"].clone())
    };
    assert_eq!(
        carried("specObligations", "selectedSpec/personas"),
        Some(json!(["Operator"]))
    );
    assert_eq!(
        carried("specObligations", "selectedSpec/status"),
        Some(json!("draft"))
    );
    let task = carried("planObligations", "tasks/0:task").ok_or("task row")?;
    assert_eq!(
        (&task["type"], &task["priority"], &task["assignee"]),
        (&json!("feature"), &json!("P1"), &json!("agent"))
    );
    Ok(())
}

fn copy_tree(from: &Path, to: &Path) -> TestResult {
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            fs::create_dir_all(&target)?;
            copy_tree(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

async fn approve_written_source(
    orch: &std::sync::Arc<legion_orchestrator::Orchestrator>,
    board: &legion_server_runtime::ProjectWorkflowBoardService,
) -> TestResult {
    let preview = board.preview_cli_import(&preview_input()?)?;
    let review = preview.spec_manifest[0]
        .preparation_review
        .as_ref()
        .ok_or("preparation review")?;
    let proposal = review
        .native_preparation_proposal
        .clone()
        .ok_or_else(|| format!("No native proposal: {review:?}"))?;
    let spec_producers: Vec<_> = proposal
        .spec_preparation_obligations
        .as_ref()
        .ok_or("Spec obligations")?
        .spec_artifacts
        .iter()
        .map(|artifact| (artifact.path.clone(), artifact.id.clone(), artifact.version))
        .collect();
    let human = super::knowledge_mapping::issue_human(orch)?;
    let adopted = board.adopt_cli_draft_authenticated(
        &WorkflowBoardAdoptCliDraftInput {
            source: serde_json::from_value(json!({"projectId":"proj-board-1","specId":"spec-integrity","expectedSourceDigest":preview.source_digest,"modelSelection":super::support::replay_model()}))?,
            preparation_proposal: proposal,
        },
        &human.subject,
        &human.session_id,
    )?;
    let draft = adopted
        .card
        .cli_import
        .as_ref()
        .and_then(|import| import.adoption.as_ref())
        .ok_or("draft")?;
    let actor = DecisionPrincipal {
        subject: &human.subject,
        session: &human.session_id,
    };
    let spec = spec_mapping::ConfirmSpecMappingInput {
        receipt_id: "spec-for-plan".into(),
        card_id: adopted.card_id.to_string(),
        expected_revision: i64::try_from(adopted.revision)?,
        expected_spec_digest: adopted.card.spec.spec_digest.clone().ok_or("Spec digest")?,
        expected_manifest_digest: draft
            .spec_obligations
            .as_ref()
            .ok_or("Spec manifest")?
            .digest
            .clone(),
        predecessor_receipt_id: None,
    };
    let before = read_mapping(board, &adopted.card_id)?;
    assert_eq!(
        before.spec.status,
        Status::Confirmable,
        "{:#?}",
        before.spec
    );
    board.confirm_cli_spec_mapping(&spec, actor).await?;
    let spec_approved = board
        .approve_spec_authenticated(
            &serde_json::from_value(json!({"cardId":adopted.card_id,"expectedRevision":adopted.revision,"expectedDigest":spec.expected_spec_digest}))?,
            &human.subject,
            &human.session_id,
        )
        .await?;
    Box::pin(approve_mapped_plan(
        board,
        orch,
        &adopted.card_id,
        spec_approved.revision,
        draft,
        actor,
        &spec_producers,
    ))
    .await
}

async fn approve_mapped_plan(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    orch: &legion_orchestrator::Orchestrator,
    card: &legion_contracts::ids::WorkflowCardId,
    spec_revision: u64,
    draft: &legion_contracts::workflow_board::WorkflowBoardCliAdoptionDraft,
    actor: DecisionPrincipal<'_>,
    spec_producers: &[(String, String, u32)],
) -> TestResult {
    let input = use_mapped_plan(board, card, spec_revision)?;
    assert_plan_consumes_both_spec_producers(&input, spec_producers)?;
    let updated = Box::pin(board.update_plan(&input)).await?;
    assert_eq!(read_mapping(board, card)?.plan.status, Status::Confirmable);
    let plan = mapping::ConfirmPlanMappingInput {
        receipt_id: "eight-stage-plan".into(),
        card_id: card.to_string(),
        expected_revision: i64::try_from(updated.revision)?,
        expected_plan_digest: updated.plan_digest.clone().ok_or("Plan digest")?,
        expected_manifest_digest: draft
            .plan_obligations
            .as_ref()
            .ok_or("Plan manifest")?
            .digest
            .clone(),
        predecessor_receipt_id: None,
        spec_receipt_id: "spec-for-plan".into(),
    };
    board.confirm_cli_plan_mapping(&plan, actor).await?;
    let approved = board
        .approve_plan_authenticated(
            &serde_json::from_value(json!({"cardId":card,"expectedRevision":updated.revision}))?,
            actor.subject,
            actor.session,
        )
        .await?;
    assert_eq!(approved.card.summary.stage, WorkflowBoardStage::Execute);
    assert_approved_plan_mapping(orch, card, draft, &plan)
}

fn assert_plan_consumes_both_spec_producers(
    input: &legion_contracts::workflow_board::WorkflowBoardUpdatePlanInput,
    spec_producers: &[(String, String, u32)],
) -> TestResult {
    let artifacts = input
        .preparation_artifacts
        .as_ref()
        .ok_or("mapped Plan artifacts")?;
    assert_eq!(artifacts.len(), 6);
    let stages: Vec<_> = artifacts.iter().map(|artifact| artifact.stage).collect();
    assert!(!stages.contains(&WorkflowBoardPreparationStage::Context));
    for artifact in artifacts {
        assert_eq!(artifact.inputs.len(), 2, "{:?}", artifact.stage);
        for (input, (path, bytes)) in artifact.inputs.iter().zip([
            (
                format!("{SPEC}/preparation/context.md"),
                b"context".as_slice(),
            ),
            (
                format!("{SPEC}/preparation/requirements.md"),
                b"requirements".as_slice(),
            ),
        ]) {
            assert_eq!(input.path, path);
            assert_eq!(input.digest.trim_start_matches("sha256:"), digest(bytes));
            let producer = input.producer.as_ref().ok_or("mapped native producer")?;
            let (_, id, version) = spec_producers
                .iter()
                .find(|(spec_path, _, _)| *spec_path == path)
                .ok_or("approved Spec producer")?;
            assert_eq!((&producer.artifact_id, producer.version), (id, *version));
        }
    }
    Ok(())
}
