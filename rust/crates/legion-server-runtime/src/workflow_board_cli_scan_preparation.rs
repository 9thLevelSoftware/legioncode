use super::*;

pub(super) fn inspect_selected_preparation(
    ws_root: &Path,
    cli_rel: &str,
    spec_id: &str,
    spec_manifest: &mut [WorkflowBoardCliImportSpecManifestEntry],
    digest_parts: &mut Vec<(String, Vec<u8>)>,
) {
    for entry in spec_manifest {
        if entry.spec_id != spec_id {
            entry.preparation_review = None;
        } else if let (Some(review), Some(source)) =
            (&entry.preparation_review, &entry.preparation_path)
        {
            entry.preparation_review_error =
                crate::workflow_board_cli_preparation::inspect_preparation(
                    ws_root,
                    cli_rel,
                    source,
                    review,
                    digest_parts,
                );
        }
        if entry.spec_id == spec_id
            && let Some(review) = &mut entry.preparation_review
        {
            review.planning_decision_preview =
                Some(crate::workflow_board_cli_planning_decisions::inspect(
                    ws_root,
                    cli_rel,
                    spec_id,
                    entry.spec_path.as_deref(),
                    digest_parts,
                ));
        }
    }
}

pub(super) fn select_cli_spec(
    spec_manifest: &[WorkflowBoardCliImportSpecManifestEntry],
    raw_spec_id: Option<&str>,
    bound_spec_ids: [Option<&str>; 3],
) -> Result<String, WorkflowBoardRequestError> {
    let bound_spec_ids: Vec<_> = bound_spec_ids.into_iter().flatten().collect();
    if let Some(first) = bound_spec_ids.first()
        && bound_spec_ids.iter().any(|spec_id| spec_id != first)
    {
        return Err(WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::ContractConflict,
            format!(
                "CLI execution and approval records identify different specifications: {}",
                bound_spec_ids.join(", ")
            ),
        ));
    }
    let explicit_spec_id = raw_spec_id.map(str::trim).filter(|id| !id.is_empty());
    let discovered_ids: Vec<&str> = spec_manifest
        .iter()
        .map(|entry| entry.spec_id.as_str())
        .collect();
    if spec_manifest.len() > 1 && explicit_spec_id.is_none() {
        return Err(WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::ContractConflict,
            format!(
                "Multiple CLI specifications require an explicit `specId` selection: {}",
                discovered_ids.join(", ")
            ),
        )
        .with_available_spec_ids(
            discovered_ids
                .iter()
                .map(|spec_id| (*spec_id).to_owned())
                .collect(),
        ));
    }
    let selected_spec_id = explicit_spec_id.or_else(|| bound_spec_ids.first().copied());
    if let Some(selected) = selected_spec_id {
        if !discovered_ids.is_empty() && !discovered_ids.contains(&selected) {
            return Err(WorkflowBoardRequestError::new(
                WorkflowBoardRequestErrorCode::ContractConflict,
                format!(
                    "Selected CLI specification `{selected}` was not discovered; available specifications: {}",
                    discovered_ids.join(", ")
                ),
            ));
        }
        if bound_spec_ids.iter().any(|bound| *bound != selected) {
            return Err(WorkflowBoardRequestError::new(
                WorkflowBoardRequestErrorCode::ContractConflict,
                format!(
                    "Selected CLI specification `{selected}` conflicts with source records bound to {}",
                    bound_spec_ids.join(", ")
                ),
            ));
        }
        Ok(selected.to_owned())
    } else {
        Ok(spec_manifest.first().map_or_else(
            || "legion-cli-project".to_owned(),
            |entry| entry.spec_id.clone(),
        ))
    }
}

pub(super) fn scan_spec_manifest(
    cli_root: &Path,
    cli_rel: &str,
    digest_parts: &mut Vec<(String, Vec<u8>)>,
    preserved: &mut Vec<String>,
) -> Result<Vec<WorkflowBoardCliImportSpecManifestEntry>, WorkflowBoardRequestError> {
    let specs_root = cli_root.join("specs");
    let workflow_root = cli_root.join("workflow");
    let spec_dirs = discover_spec_ids(&specs_root, &workflow_root, cli_rel)?;

    let mut manifest = Vec::with_capacity(spec_dirs.len());
    for spec_id in spec_dirs {
        let spec_dir = specs_root.join(&spec_id);
        let mut spec_path = None;
        if ensure_real_directory_if_present(&spec_dir, &format!("{cli_rel}/specs/{spec_id}"))? {
            for name in ["SPEC.md", "prd.md"] {
                let path = spec_dir.join(name);
                let relative = format!("{cli_rel}/specs/{spec_id}/{name}");
                if read_manifest_source_file(&path, &relative, digest_parts, 4 * 1024 * 1024)?
                    .is_some()
                {
                    spec_path = Some(relative.clone());
                    preserved.push(relative);
                    break;
                }
            }
        }

        let mut entry = WorkflowBoardCliImportSpecManifestEntry {
            acceptance_receipt: None,
            spec_id,
            spec_path,
            preparation_path: None,
            preparation_digest: None,
            preparation_policy_version: None,
            predecessor_spec_id: None,
            original_input_fingerprint: None,
            preparation_acceptance_mappings: None,
            preparation_review: None,
            preparation_review_error: None,
        };
        read_preparation_record(&mut entry, &workflow_root, cli_rel, digest_parts, preserved)?;
        manifest.push(entry);
    }

    let identity = serde_json::to_vec(
        &manifest
            .iter()
            .map(|entry| {
                (
                    entry.spec_id.as_str(),
                    entry.spec_path.as_deref(),
                    entry.preparation_path.as_deref(),
                    entry.preparation_digest.as_deref(),
                    entry.preparation_policy_version,
                )
            })
            .collect::<Vec<_>>(),
    )
    .map_err(|error| {
        crate::workflow_board_types::internal(format!(
            "Failed to serialize CLI spec manifest: {error}"
        ))
    })?;
    digest_parts.push((format!("{cli_rel}/.import-spec-manifest"), identity));
    Ok(manifest)
}

pub(super) fn discover_spec_ids(
    specs_root: &Path,
    workflow_root: &Path,
    cli_rel: &str,
) -> Result<BTreeSet<String>, WorkflowBoardRequestError> {
    let mut spec_ids = BTreeSet::new();
    for (root, name) in [(specs_root, "specs"), (workflow_root, "workflow")] {
        let relative = format!("{cli_rel}/{name}");
        if !ensure_real_directory_if_present(root, &relative)? {
            continue;
        }
        let directory_error = |error| {
            WorkflowBoardRequestError::new(
                WorkflowBoardRequestErrorCode::InvalidInput,
                format!("Failed to enumerate CLI specifications under `{relative}`: {error}"),
            )
        };
        for entry in fs::read_dir(root).map_err(directory_error)? {
            let entry = entry.map_err(directory_error)?;
            if !entry.file_type().map_err(directory_error)?.is_dir() {
                continue;
            }
            if name == "workflow" {
                match fs::symlink_metadata(entry.path().join("preparation.yaml")) {
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                    Err(error) => return Err(directory_error(error)),
                    Ok(_) => {}
                }
            }
            spec_ids.insert(entry.file_name().to_string_lossy().into_owned());
        }
    }
    Ok(spec_ids)
}

pub(super) fn read_preparation_record(
    entry: &mut WorkflowBoardCliImportSpecManifestEntry,
    workflow_root: &Path,
    cli_rel: &str,
    digest_parts: &mut Vec<(String, Vec<u8>)>,
    preserved: &mut Vec<String>,
) -> Result<(), WorkflowBoardRequestError> {
    let prep_dir = workflow_root.join(&entry.spec_id);
    let relative = format!("{cli_rel}/workflow/{}/preparation.yaml", entry.spec_id);
    if ensure_real_directory_if_present(&prep_dir, &relative)?
        && let Some(bytes) = read_manifest_source_file(
            &prep_dir.join("preparation.yaml"),
            &relative,
            digest_parts,
            1024 * 1024,
        )?
    {
        let parsed = std::str::from_utf8(&bytes)
            .map_err(|error| format!("Preparation is not UTF-8: {error}"))
            .and_then(|text| parse_yaml_str(text, &relative));
        let value = match parsed {
            Ok(value) => Some(value),
            Err(message) => {
                entry.preparation_review_error = Some(message);
                None
            }
        };
        entry.preparation_policy_version = value
            .as_ref()
            .and_then(|value| value.get("assessment")?.get("policyVersion")?.as_u64())
            .and_then(|version| u32::try_from(version).ok())
            .filter(|version| *version > 0);
        if entry.preparation_policy_version == Some(2) {
            entry.preparation_acceptance_mappings = value
                .as_ref()
                .and_then(|value| read_preparation_mappings(value, &entry.spec_id));
        }
        if let Some(value) = &value {
            match read_preparation_review(value, &entry.spec_id) {
                Ok(review) => {
                    entry
                        .predecessor_spec_id
                        .clone_from(&review.assessment.predecessor_spec_id);
                    entry.original_input_fingerprint =
                        Some(review.assessment.input_fingerprint.clone());
                    entry.preparation_review = Some(review);
                }
                Err(message) => entry.preparation_review_error = Some(message),
            }
        }
        entry.preparation_digest = Some(sha256_prefixed(&bytes));
        entry.preparation_path = Some(relative.clone());
        preserved.push(relative);
    }
    Ok(())
}

pub(super) fn read_preparation_review(
    value: &Value,
    spec_id: &str,
) -> Result<WorkflowBoardCliImportPreparationReview, String> {
    if value
        .pointer("/assessment/predecessorSpecId")
        .is_some_and(|id| {
            id.as_str()
                .is_none_or(|id| id.is_empty() || id.trim() != id)
        })
    {
        return Err("Preparation predecessor must be an exact nonempty Spec ID".to_owned());
    }
    let mut review: WorkflowBoardCliImportPreparationReview = serde_json::from_value(value.clone())
        .map_err(|error| format!("Preparation source structure could not be read: {error}"))?;
    if review.schema_version != "legion-cli-workflow-preparation/v1"
        || review.assessment.schema_version != "legion-cli-workflow-assessment/v1"
        || review.assessment.policy_version != 2
    {
        return Err("Preparation source format or policy version is unsupported".to_owned());
    }
    if review.assessment.spec_id != spec_id {
        return Err(format!(
            "Preparation belongs to `{}` instead of selected specification `{spec_id}`",
            review.assessment.spec_id
        ));
    }
    review.source_document = value.clone();
    Ok(review)
}

pub(super) fn read_preparation_mappings(
    value: &Value,
    spec_id: &str,
) -> Option<Vec<WorkflowBoardCliImportPreparationMapping>> {
    if value.get("schemaVersion")?.as_str()? != "legion-cli-workflow-preparation/v1"
        || value.get("assessment")?.get("specId")?.as_str()? != spec_id
    {
        return None;
    }
    let mappings =
        Vec::<SourceAcceptanceMapping>::deserialize(value.get("acceptanceMappings")?).ok()?;
    let mut criteria = BTreeSet::new();
    let mut summaries = Vec::with_capacity(mappings.len());
    for mapping in mappings {
        if mapping.criterion_id.trim().is_empty()
            || !criteria.insert(mapping.criterion_id.trim().to_owned())
            || mapping.methods.is_empty()
            || mapping.task_ids.iter().any(|id| id.trim().is_empty())
            || mapping
                .not_applicable_when
                .as_deref()
                .is_some_and(|value| value.trim().is_empty())
        {
            return None;
        }
        let mut methods = BTreeSet::new();
        if mapping.methods.iter().any(|method| {
            method.id.trim().is_empty()
                || !methods.insert(method.id.trim())
                || method.expected_observation.trim().is_empty()
                || [
                    &method.task_id,
                    &method.command,
                    &method.validator_id,
                    &method.procedure,
                ]
                .into_iter()
                .any(|value| value.as_deref().is_some_and(|text| text.trim().is_empty()))
        }) {
            return None;
        }
        let method_selection = if mapping.methods.len() == 1 {
            WorkflowBoardCliImportMethodSelection::SoleMethod
        } else {
            WorkflowBoardCliImportMethodSelection::ExplicitMethod
        };
        summaries.push(WorkflowBoardCliImportPreparationMapping {
            criterion_id: mapping.criterion_id,
            task_ids: mapping.task_ids,
            not_applicable_when: mapping.not_applicable_when,
            methods: mapping.methods,
            method_selection,
        });
    }
    Some(summaries)
}
