use super::*;

pub(super) fn read_spec_markdown_with_fallback(
    ctx: &mut ScanContext<'_>,
) -> Result<Option<SpecMarkdown>, WorkflowBoardRequestError> {
    let cli_rel = &ctx.cli_rel;
    let spec_id = &ctx.spec_id;
    let spec_primary_path = ctx.cli_root.join("specs").join(spec_id).join("SPEC.md");
    let spec_primary_rel = format!("{cli_rel}/specs/{spec_id}/SPEC.md");
    if let Some((frontmatter, body)) =
        read_markdown_file(&spec_primary_path, &spec_primary_rel, &mut ctx.digest_parts)?
    {
        ctx.preserved.push(spec_primary_rel.clone());
        return Ok(Some(SpecMarkdown {
            source_path: spec_primary_rel,
            frontmatter,
            body,
        }));
    }
    let prd_path = ctx.cli_root.join("specs").join(spec_id).join("prd.md");
    let prd_rel = format!("{cli_rel}/specs/{spec_id}/prd.md");
    Ok(
        read_markdown_file(&prd_path, &prd_rel, &mut ctx.digest_parts)?.map(
            |(frontmatter, body)| {
                ctx.preserved.push(prd_rel.clone());
                SpecMarkdown {
                    source_path: prd_rel,
                    frontmatter,
                    body,
                }
            },
        ),
    )
}

pub(super) fn read_plan_design_with_fallback(
    ctx: &mut ScanContext<'_>,
) -> Result<Option<String>, WorkflowBoardRequestError> {
    let cli_rel = &ctx.cli_rel;
    let spec_id = &ctx.spec_id;
    let design_primary_rel = format!("{cli_rel}/plans/{spec_id}/design.md");
    if let Some((_, body)) = read_markdown_file(
        &ctx.cli_root.join("plans").join(spec_id).join("design.md"),
        &design_primary_rel,
        &mut ctx.digest_parts,
    )? {
        ctx.preserved.push(design_primary_rel);
        return Ok(Some(body));
    }
    let fallback_rel = format!("{cli_rel}/plans/{spec_id}.md");
    if let Some((_, body)) = read_markdown_file(
        &ctx.cli_root.join("plans").join(format!("{spec_id}.md")),
        &fallback_rel,
        &mut ctx.digest_parts,
    )? {
        ctx.preserved.push(fallback_rel);
        return Ok(Some(body));
    }
    Ok(None)
}

pub(super) fn translate_selected_checks(
    ctx: &mut ScanContext<'_>,
    acceptance_criteria: &[WorkflowBoardAcceptanceCriterion],
    tasks: &[ScannedTask],
    root: &Path,
) {
    for entry in &mut ctx.spec_manifest {
        let preparation_source = entry
            .preparation_path
            .as_deref()
            .zip(entry.preparation_digest.as_deref());
        if entry.spec_id == ctx.spec_id
            && let Some(review) = &mut entry.preparation_review
        {
            review.comparison_preview = crate::workflow_board_cli_comparisons::inspect(
                root,
                &ctx.cli_rel,
                review,
                &mut ctx.digest_parts,
            );
            review.testing_method_preview =
                crate::workflow_board_cli_testing::inspect(review, tasks);
            review.strategy_preview = crate::workflow_board_cli_strategy::inspect(
                root,
                review,
                acceptance_criteria,
                tasks,
                &mut ctx.digest_parts,
            );
            crate::workflow_board_cli_check_translation::translate(
                review,
                entry.preparation_acceptance_mappings.as_deref(),
                acceptance_criteria,
                tasks,
                ctx.plan_apr_val.as_ref(),
                preparation_source,
            );
            review.native_preparation_proposal = preparation_source.map(|source| {
                native_preparation::propose(review, acceptance_criteria, source, &ctx.digest_parts)
            });
        }
    }
}

pub(super) fn scan_spec_content(
    ctx: &mut ScanContext<'_>,
) -> Result<ScannedSpecContent, WorkflowBoardRequestError> {
    let spec_file = read_spec_markdown_with_fallback(ctx)?;
    inspect_acceptance_receipt(ctx)?;
    let spec_id = &ctx.spec_id;
    extract_spec_content(
        spec_id,
        spec_file
            .as_ref()
            .map_or(spec_id.as_str(), |spec| spec.source_path.as_str()),
        spec_file
            .as_ref()
            .and_then(|spec| spec.frontmatter.as_ref()),
        spec_file.as_ref().map(|spec| spec.body.as_str()),
    )
}

pub(super) fn finish_scan_cli_project<T>(
    mut ctx: ScanContext<'_>,
    observe: impl FnOnce(&[(String, Vec<u8>)]) -> T,
) -> Result<(ScannedCliProject, T), WorkflowBoardRequestError> {
    let ScannedSpecContent {
        title,
        brief,
        acceptance_criteria,
        constraints,
        source_spec,
    } = scan_spec_content(&mut ctx)?;
    let cli_rel = &ctx.cli_rel;

    let (decisions, assumption_ids, mut dec_paths) =
        scan_decisions_and_assumptions(ctx.cli_root, cli_rel, &mut ctx.digest_parts)?;
    ctx.preserved.append(&mut dec_paths);

    let (mut tasks, mut task_paths) = scan_tasks(
        ctx.cli_root,
        cli_rel,
        &ctx.execution_state,
        ctx.exec_missing_note.as_ref(),
        &mut ctx.digest_parts,
    )?;
    ctx.preserved.append(&mut task_paths);
    ctx.warnings
        .extend(crate::workflow_board_cli_task_scope::contract_warnings(
            &tasks,
        ));

    let acceptance_criterion_ids = extract_ac_ids(ctx.plan_apr_val.as_ref(), &acceptance_criteria);
    crate::workflow_board_cli_task_scope::attribute_legacy(&mut tasks, &ctx.spec_manifest);
    let ws_root = ctx.ws_root;
    translate_selected_checks(&mut ctx, &acceptance_criteria, &tasks, ws_root);
    let (mut tasks, task_scope_refusals) =
        crate::workflow_board_cli_task_scope::select(tasks, &ctx.spec_id, &ctx.spec_manifest);
    ctx.warnings.extend(task_scope_refusals.iter().cloned());
    let missing_log_notes = collect_missing_log_notes(&mut tasks, ctx.exec_missing_note.take());

    let (approvals, mut historical_receipts) = build_historical_approvals(
        &ctx.spec_apr_rel,
        ctx.spec_apr_val.as_ref(),
        &ctx.plan_apr_rel,
        ctx.plan_apr_val.as_ref(),
    );
    if let Some(er) = ctx.exec_receipt.take() {
        historical_receipts.push(er);
    }

    let plan_design_markdown = read_plan_design_with_fallback(&mut ctx)?;
    let plan_review_markdown = read_plan_review(&mut ctx, &mut historical_receipts)?;
    let (stage, status) = derive_stage_and_status(&ctx, &tasks, plan_design_markdown.as_deref());
    let assistance_history = capture_assistance(&mut ctx);
    let cli_rel = &ctx.cli_rel;
    let source_digest = compute_source_digest(&mut ctx.digest_parts)?;
    let source_input_manifest = source_input_manifest(&ctx.digest_parts, cli_rel, &source_digest);
    let captured = observe(&ctx.digest_parts);
    let cfg_rel = format!("{cli_rel}/config.yaml");
    let mut source_refs = Vec::new();
    if ctx.preserved.iter().any(|p| p == &cfg_rel) {
        source_refs.push(cfg_rel);
    }
    Ok((
        ScannedCliProject {
            assistance_history,
            task_scope_refusals,
            adoption: None,
            source_cli_dir: ctx.cli_rel,
            source_digest,
            source_input_manifest,
            spec_id: ctx.spec_id,
            source_spec,
            source_plan_approval: ctx.plan_apr_val.clone(),
            spec_manifest: ctx.spec_manifest,
            title,
            brief,
            stage,
            status,
            acceptance_criteria,
            constraints,
            source_refs,
            decisions,
            assumption_ids,
            acceptance_criterion_ids,
            tasks,
            approvals,
            historical_receipts,
            unsupported_policies: ctx.unsupported_policies,
            assurance_policy_summary: ctx.assurance_policy_summary,
            assurance_policy_json: ctx.assurance_policy_json,
            missing_log_notes,
            active_locks: ctx.active_locks,
            stale_locks: ctx.stale_locks,
            preserved_artifact_paths: ctx.preserved,
            execution_state: ctx.execution_state,
            plan_design_markdown,
            plan_review_markdown,
            warnings: ctx.warnings,
        },
        captured,
    ))
}

pub(super) fn read_plan_review(
    ctx: &mut ScanContext<'_>,
    receipts: &mut Vec<WorkflowBoardCliImportHistoricalReceipt>,
) -> Result<Option<String>, WorkflowBoardRequestError> {
    let spec = &ctx.spec_id;
    let relative_path = format!("{}/plans/{spec}/review.md", ctx.cli_rel);
    let review = read_markdown_file(
        &ctx.cli_root.join("plans").join(spec).join("review.md"),
        &relative_path,
        &mut ctx.digest_parts,
    )?
    .map(|(_, content)| content);
    if review.is_some() {
        receipts.push(WorkflowBoardCliImportHistoricalReceipt {
            execution_evidence: None,
            id: "hist-review-1".to_owned(),
            kind: WorkflowBoardCliImportHistoricalReceiptKind::Review,
            status: WorkflowBoardCliImportHistoricalStatus::Historical,
            source_path: relative_path,
            recorded_at: None,
            recorded_by: None,
            summary: "Historical plan/task review note imported from .legion-cli".to_owned(),
            requires_native_revalidation: true,
        });
    }
    Ok(review)
}

pub(super) fn inspect_acceptance_receipt(
    ctx: &mut ScanContext<'_>,
) -> Result<(), WorkflowBoardRequestError> {
    let workflow = ctx.cli_root.join("workflow");
    if !ensure_real_directory_if_present(&workflow, &format!("{}/workflow", ctx.cli_rel))? {
        return Ok(());
    }
    let path = format!("{}/workflow/acceptance.yaml", ctx.cli_rel);
    let Some(bytes) = read_manifest_source_file(
        &workflow.join("acceptance.yaml"),
        &path,
        &mut ctx.digest_parts,
        512 * 1024,
    )?
    else {
        return Ok(());
    };
    let text = std::str::from_utf8(&bytes).map_err(|error| {
        WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::InvalidInput,
            format!("Invalid acceptance receipt UTF-8: {error}"),
        )
    })?;
    let value = crate::workflow_board_cli_yaml::parse_yaml_str(text, &path).map_err(|error| {
        WorkflowBoardRequestError::new(WorkflowBoardRequestErrorCode::InvalidInput, error)
    })?;
    if let Some(entry) = ctx
        .spec_manifest
        .iter_mut()
        .find(|entry| entry.spec_id == ctx.spec_id)
    {
        entry.acceptance_receipt = Some(crate::workflow_board_cli_acceptance::inspect(
            value,
            &path,
            sha256_prefixed(&bytes),
            &ctx.spec_id,
            entry.preparation_acceptance_mappings.as_deref(),
            ctx.plan_apr_val.as_ref(),
        ));
    }
    ctx.preserved.push(path);
    Ok(())
}

pub(super) fn collect_missing_log_notes(
    tasks: &mut [ScannedTask],
    mut exec_missing_note: Option<WorkflowBoardCliImportMissingLogNote>,
) -> Vec<WorkflowBoardCliImportMissingLogNote> {
    if let Some(ref mut note) = exec_missing_note
        && let Some(blocked_task) = tasks
            .iter()
            .find(|t| t.status == WorkflowBoardTaskStatus::Blocked)
    {
        note.task_id = Some(blocked_task.id.clone());
    }
    let mut missing_log_notes = Vec::new();
    for t in tasks {
        if t.status == WorkflowBoardTaskStatus::Blocked
            && let Some(ref note) = exec_missing_note
            && t.missing_log_notes.is_empty()
        {
            t.missing_log_notes.push(note.clone());
        }
        missing_log_notes.extend(t.missing_log_notes.iter().cloned());
    }
    if missing_log_notes.is_empty()
        && let Some(note) = exec_missing_note
    {
        missing_log_notes.push(note);
    }
    missing_log_notes
}

pub(super) fn derive_stage_and_status(
    ctx: &ScanContext<'_>,
    tasks: &[ScannedTask],
    plan_design_markdown: Option<&str>,
) -> (WorkflowBoardStage, WorkflowBoardCardStatus) {
    let stage = if ctx.plan_apr_val.is_some() || ctx.execution_state.status.is_some() {
        WorkflowBoardStage::Execute
    } else if !tasks.is_empty() || plan_design_markdown.is_some() {
        WorkflowBoardStage::Plan
    } else {
        WorkflowBoardStage::Spec
    };
    let has_blocked_task = tasks.iter().any(|t| {
        matches!(
            t.status,
            WorkflowBoardTaskStatus::Blocked | WorkflowBoardTaskStatus::Failed
        )
    });
    let status = if has_blocked_task || ctx.execution_state.status.as_deref() == Some("blocked") {
        WorkflowBoardCardStatus::Blocked
    } else {
        WorkflowBoardCardStatus::Active
    };
    (stage, status)
}

pub(super) fn compute_source_digest(
    digest_parts: &mut [(String, Vec<u8>)],
) -> Result<String, WorkflowBoardRequestError> {
    digest_parts.sort_by(|a, b| a.0.cmp(&b.0));
    if let Some(pair) = digest_parts
        .windows(2)
        .find(|pair| pair[0].0 == pair[1].0 && pair[0].1 != pair[1].1)
    {
        return Err(WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::ContractConflict,
            format!(
                "CLI source `{}` changed during capture. Preview the source again.",
                pair[0].0
            ),
        ));
    }
    Ok(captured_source_digest(digest_parts, None))
}

pub(crate) fn captured_source_digest(
    parts: &[(String, Vec<u8>)],
    replacement: Option<(&str, &[u8])>,
) -> String {
    let mut digest = Sha256::new();
    for (path, bytes) in parts {
        digest.update(path.as_bytes());
        digest.update([0]);
        digest.update(
            replacement
                .filter(|(selected, _)| *selected == path)
                .map_or(bytes.as_slice(), |(_, value)| value),
        );
        digest.update([0xff]);
    }
    format!("sha256:{:x}", digest.finalize())
}

pub(super) fn source_input_manifest(
    sorted_parts: &[(String, Vec<u8>)],
    cli_rel: &str,
    source_digest: &str,
) -> WorkflowBoardCliSourceInputManifest {
    const MAX_FILES: usize = 128;
    const MAX_SERIALIZED_BYTES: usize = 32 * 1024;

    let synthetic_spec_manifest = format!("{cli_rel}/.import-spec-manifest");
    let mut files = Vec::new();
    let mut file_count = 0;
    let mut remaining_bytes = MAX_SERIALIZED_BYTES - 256;
    let mut last_path = None;
    for (path, bytes) in sorted_parts {
        if last_path == Some(path.as_str()) {
            continue;
        }
        last_path = Some(path.as_str());
        if path == &synthetic_spec_manifest || path.starts_with("preparation-observation:") {
            continue;
        }
        file_count += 1;
        if files.len() == MAX_FILES || path.trim() != path || !is_valid_non_git_artifact_key(path) {
            continue;
        }
        let input = WorkflowBoardCliSourceInput {
            path: path.clone(),
            digest: sha256_prefixed(bytes),
        };
        let Ok(serialized) = serde_json::to_vec(&input) else {
            continue;
        };
        if let Some(remaining) = remaining_bytes.checked_sub(serialized.len() + 1) {
            remaining_bytes = remaining;
            files.push(input);
        }
    }
    WorkflowBoardCliSourceInputManifest {
        capture_version: SOURCE_CAPTURE_VERSION,
        source_digest: source_digest.to_owned(),
        file_count,
        omitted_file_count: file_count - files.len(),
        files,
    }
}

pub(super) fn extract_ac_ids(
    plan_apr_val: Option<&Value>,
    acceptance_criteria: &[WorkflowBoardAcceptanceCriterion],
) -> Vec<String> {
    let mut ids: Vec<String> = plan_apr_val
        .and_then(|v| v.get("acceptanceIds"))
        .and_then(Value::as_array)
        .map_or_default(|arr| {
            arr.iter()
                .filter_map(|x| {
                    x.as_str()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                })
                .collect()
        });
    if ids.is_empty() {
        ids = acceptance_criteria.iter().map(|c| c.id.clone()).collect();
    }
    ids
}

pub(super) fn capture_assistance(
    ctx: &mut ScanContext<'_>,
) -> Option<legion_contracts::workflow_board::WorkflowBoardCliAssistanceHistory> {
    let known = ctx
        .spec_manifest
        .iter()
        .map(|entry| entry.spec_id.clone())
        .collect::<Vec<_>>();
    let history = crate::workflow_board_cli_assistance::capture(
        ctx.ws_root,
        &ctx.cli_rel,
        &ctx.spec_id,
        &known,
        &mut ctx.digest_parts,
    );
    if let Some(history) = &history {
        ctx.preserved.extend(
            history
                .records
                .iter()
                .filter(|record| record.source_digest.is_some())
                .map(|record| record.source_path.clone()),
        );
    }
    history
}

pub(super) fn scan_execution_source(
    ws_root: &Path,
    cli_root: &Path,
    cli_rel: &str,
    digest_parts: &mut Vec<(String, Vec<u8>)>,
    preserved: &mut Vec<String>,
) -> Result<
    (
        ScannedExecutionState,
        Option<WorkflowBoardCliImportMissingLogNote>,
        Option<WorkflowBoardCliImportHistoricalReceipt>,
    ),
    WorkflowBoardRequestError,
> {
    let rel = format!("{cli_rel}/workflow/execution.yaml");
    let value = read_yaml_file(
        &cli_root.join("workflow/execution.yaml"),
        &rel,
        digest_parts,
    )?;
    if value.is_some() {
        preserved.push(rel.clone());
    }
    let (state, note, mut receipt) = parse_execution_state(ws_root, cli_rel, value.as_ref());
    attach_execution_evidence(ws_root, &rel, value.as_ref(), digest_parts, &mut receipt);
    Ok((state, note, receipt))
}
