use super::{
    JournaledWriteSpec, PatchValue, Path, WorkflowBoardPlanDocument, WorkflowBoardRequestError,
    WorkflowBoardRequestErrorCode, WorkflowBoardTaskContract, WorkflowBoardUpdatePlanInput,
    internal, parse_stored_spec_fields, read_confined_digest_if_file, render_card_json,
    render_design_markdown, render_plan_markdown, render_task_contract_markdown, sha256_prefixed,
    verify_disk_task_contracts,
};

pub(crate) fn build_merged_plan_doc(
    prior: Option<&WorkflowBoardPlanDocument>,
    input: &WorkflowBoardUpdatePlanInput,
    now_iso: &str,
) -> WorkflowBoardPlanDocument {
    let mut doc = prior.cloned().unwrap_or_else(|| WorkflowBoardPlanDocument {
        required_preventive_controls: None,
        exclusive_resources: None,
        immutable_check_candidates: None,
        preparation_artifacts: None,
        acceptance_method_catalog: None,
        lenses: Vec::new(),
        alternatives: Vec::new(),
        alternatives_revision_count: 0,
        selected_alternative_id: None,
        selection_rationale: None,
        strategy: None,
        strategy_rationale: None,
        strategy_metadata: None,
        granularity: None,
        tasks: Vec::new(),
        checks: Vec::new(),
        ac_mappings: Vec::new(),
        plan_digest: None,
        tasks_digest: None,
        updated_at: now_iso.to_owned(),
    });
    if let Some(ref lenses) = input.lenses {
        doc.lenses.clone_from(lenses);
    }
    if let Some(ref alts) = input.alternatives {
        doc.alternatives.clone_from(alts);
        if let Some(ref sel) = doc.selected_alternative_id
            && !alts.iter().any(|a| a.id.trim() == sel.trim())
        {
            doc.selected_alternative_id = None;
            doc.selection_rationale = None;
        }
    }
    match &input.selected_alternative_id {
        PatchValue::Absent => {}
        PatchValue::Null => {
            doc.selected_alternative_id = None;
            doc.selection_rationale = None;
        }
        PatchValue::Set(id) => doc.selected_alternative_id = Some(id.clone()),
    }
    if let Some(ref rat) = input.selection_rationale {
        doc.selection_rationale = Some(rat.clone());
    }
    if input.revise_alternatives_feedback.is_some() {
        doc.alternatives_revision_count = (doc.alternatives_revision_count + 1).min(1);
    }
    if input.strategy.is_some() {
        doc.strategy = input.strategy;
    }
    if let Some(ref srat) = input.strategy_rationale {
        doc.strategy_rationale = Some(srat.clone());
    }
    if let Some(ref smeta) = input.strategy_metadata {
        doc.strategy_metadata = Some(crate::workflow_board_risk_probe::merge(
            doc.strategy_metadata.as_ref(),
            smeta,
        ));
    }
    if input.granularity.is_some() {
        doc.granularity = input.granularity;
    }
    if let Some(ref tasks) = input.tasks {
        doc.tasks = tasks
            .iter()
            .cloned()
            .map(|mut task| {
                if let Some(prior) = doc.tasks.iter().find(|prior| prior.task_id == task.task_id) {
                    if task.required_outputs.is_none() {
                        task.required_outputs.clone_from(&prior.required_outputs);
                    }
                    if task.testing_intent.is_none() {
                        task.testing_intent.clone_from(&prior.testing_intent);
                    }
                }
                merge_order_evidence(&mut task, &doc.tasks);
                task
            })
            .collect();
    }
    if let Some(ref checks) = input.checks {
        doc.checks.clone_from(checks);
    }
    if let Some(ref mappings) = input.ac_mappings {
        doc.ac_mappings.clone_from(mappings);
    }
    merge_optional_plan_contracts(&mut doc, input);
    now_iso.clone_into(&mut doc.updated_at);
    doc
}

pub(super) fn merge_optional_plan_contracts(
    doc: &mut WorkflowBoardPlanDocument,
    input: &WorkflowBoardUpdatePlanInput,
) {
    if let Some(controls) = &input.required_preventive_controls {
        doc.required_preventive_controls = Some(controls.clone());
    }
    if let Some(candidates) = &input.immutable_check_candidates {
        doc.immutable_check_candidates = Some(candidates.clone());
    }
    if let Some(catalog) = &input.acceptance_method_catalog {
        doc.acceptance_method_catalog = Some(catalog.clone());
    }
    if let Some(resources) = &input.exclusive_resources {
        doc.exclusive_resources = Some(resources.clone());
    }
    if let Some(artifacts) = &input.preparation_artifacts {
        doc.preparation_artifacts = Some(artifacts.clone());
    }
}

pub(super) fn merge_order_evidence(
    task: &mut WorkflowBoardTaskContract,
    prior_tasks: &[WorkflowBoardTaskContract],
) {
    let Some(intent) = &mut task.testing_intent else {
        return;
    };
    if intent.order_evidence.is_absent()
        && let Some(previous) = prior_tasks
            .iter()
            .find(|prior| prior.task_id == task.task_id)
            .and_then(|prior| prior.testing_intent.as_ref())
    {
        intent.order_evidence.clone_from(&previous.order_evidence);
    }
    if matches!(intent.order_evidence, PatchValue::Null) {
        intent.order_evidence = PatchValue::Absent;
    }
}

pub(crate) fn build_plan_writes(
    card_id: &str,
    current_card: &legion_persistence::workflow_board_repo::types::CardRow,
    merged_doc: &WorkflowBoardPlanDocument,
    now_iso: &str,
) -> Result<(String, String, String, Vec<JournaledWriteSpec>), WorkflowBoardRequestError> {
    if let Some(controls) = &merged_doc.required_preventive_controls {
        legion_contracts::workflow_board::validate_required_preventive_controls(
            controls,
            Some(&merged_doc.checks),
        )
        .map_err(crate::workflow_board_preparation::invalid)?;
    }
    if let Some(resources) = &merged_doc.exclusive_resources {
        legion_contracts::workflow_board::validate_workflow_board_resources(
            resources,
            Some(&merged_doc.tasks),
        )
        .map_err(crate::workflow_board_preparation::invalid)?;
    }
    for task in &merged_doc.tasks {
        crate::workflow_board_required_outputs::validate_task_outputs(task)?;
    }
    let design_md = render_design_markdown(card_id, &current_card.title, merged_doc);
    let design_digest = sha256_prefixed(design_md.as_bytes());
    let plan_md = render_plan_markdown(card_id, &current_card.title, merged_doc);
    let plan_digest = sha256_prefixed(plan_md.as_bytes());
    let mut final_doc = merged_doc.clone();
    final_doc.plan_digest = Some(plan_digest.clone());
    let plan_json = serde_json::to_string(&final_doc).map_err(|e| internal(e.to_string()))?;

    let mut next_card = current_card.clone();
    next_card.revision += 1;
    if matches!(next_card.stage.as_str(), "execute" | "ship") {
        "plan".clone_into(&mut next_card.stage);
        next_card.next_action = Some("revise_plan".to_owned());
    }
    next_card.design_digest = Some(design_digest.clone());
    next_card.plan_digest = Some(plan_digest.clone());
    next_card.plan_json = Some(plan_json.clone());
    now_iso.clone_into(&mut next_card.updated_at);
    let fields = parse_stored_spec_fields(&next_card.spec_json);
    let card_json = render_card_json(&next_card, &fields)?;

    let mut writes = vec![
        JournaledWriteSpec {
            key: "design.md".to_owned(),
            bytes: design_md.into_bytes(),
            expected_digest: design_digest.clone(),
            revision: Some(next_card.revision),
        },
        JournaledWriteSpec {
            key: "plan.md".to_owned(),
            bytes: plan_md.into_bytes(),
            expected_digest: plan_digest.clone(),
            revision: Some(next_card.revision),
        },
        JournaledWriteSpec {
            key: "card.json".to_owned(),
            bytes: card_json.as_bytes().to_vec(),
            expected_digest: sha256_prefixed(card_json.as_bytes()),
            revision: Some(next_card.revision),
        },
    ];
    for task in &merged_doc.tasks {
        let task_md = render_task_contract_markdown(card_id, task);
        let task_digest = sha256_prefixed(task_md.as_bytes());
        writes.push(JournaledWriteSpec {
            key: format!("tasks/{}.md", task.task_id),
            bytes: task_md.into_bytes(),
            expected_digest: task_digest,
            revision: Some(next_card.revision),
        });
    }
    Ok((plan_json, plan_digest, design_digest, writes))
}

pub(crate) fn verify_plan_artifacts_on_disk(
    card_dir: &Path,
    card_id: &str,
    planning: &legion_persistence::workflow_board_repo::types_m2::CardPlanningDetail,
) -> Result<(), WorkflowBoardRequestError> {
    let card = &planning.card_detail.card;
    for (file, expected) in [
        ("plan.md", card.plan_digest.as_deref()),
        ("design.md", card.design_digest.as_deref()),
    ] {
        if let Some(dg) = expected
            && read_confined_digest_if_file(card_dir, &card_dir.join(file))?.as_deref() != Some(dg)
        {
            return Err(WorkflowBoardRequestError::new(
                WorkflowBoardRequestErrorCode::DigestMismatch,
                format!("{file} on disk does not match persisted digest"),
            ));
        }
    }
    if !verify_disk_task_contracts(card_dir, card_id, planning) {
        return Err(WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::DigestMismatch,
            "Task contract markdown under tasks/*.md on disk does not match persisted plan",
        ));
    }
    Ok(())
}
