use super::WorkflowBoardRepoError as Error;
use legion_contracts::workflow_board::{
    WorkflowBoardCliAdoptionDraft as Draft, WorkflowBoardCliAssuranceSource as Manifest,
    WorkflowBoardCliImportUnsupportedPolicy as Policy, WorkflowBoardCliSourceInput as Source,
};
use rusqlite::Connection;
use serde_json::Value;
type Result<T> = std::result::Result<T, Error>;
fn blocked(message: &str) -> Error {
    Error::PreconditionFailed(message.into())
}
fn encode(value: &impl serde::Serialize) -> Result<Vec<u8>> {
    serde_json::to_vec(value).map_err(|_| blocked("Assurance source cannot be encoded"))
}
fn hash(value: &impl serde::Serialize) -> Result<String> {
    Ok(super::invalidation_digests::compute_prefixed_sha256(
        &encode(value)?,
    ))
}
fn missing() -> Error {
    blocked(
        "Selected or unresolved source assurance requires a real native asset, validator and current independently attested evidence; acknowledgement is not enforcement",
    )
}
pub(super) fn require_supported(
    conn: &Connection,
    card: &str,
    draft: &Draft,
) -> Result<Option<String>> {
    let import = super::get_cli_import_by_card(conn, card)?
        .ok_or_else(|| blocked("Assurance source import unavailable"))?;
    let provenance: Value = serde_json::from_str(&import.import_provenance_json)
        .map_err(|_| blocked("Assurance source provenance malformed"))?;
    let current: Vec<Policy> = serde_json::from_str(&import.unsupported_policies_json)
        .map_err(|_| blocked("Assurance source policies malformed"))?;
    let original: Vec<Policy> = serde_json::from_value(
        provenance
            .get("unsupportedPolicies")
            .cloned()
            .unwrap_or_else(|| serde_json::json!([])),
    )
    .map_err(|_| blocked("Original assurance policies malformed"))?;
    let policies: Vec<_> = current
        .iter()
        .chain(&original)
        .filter(|policy| policy.category == "assurance" || policy.key == "workflow.assurance")
        .collect();
    if policies.is_empty()
        && draft.assurance_source.is_none()
        && import.assurance_policy_json.is_none()
    {
        return Ok(None);
    }
    let captured: Vec<Source> = serde_json::from_value(
        provenance
            .pointer("/sourceInputManifest/files")
            .cloned()
            .ok_or_else(|| blocked("Assurance original source inventory unavailable"))?,
    )
    .map_err(|_| blocked("Assurance original source inventory malformed"))?;
    if policies.is_empty() && import.assurance_policy_json.is_some() {
        return Err(missing());
    }
    let all_foreign = policies.iter().all(|policy| {
        foreign_policy(
            policy,
            &draft.preparation_source.spec_id,
            &import.source_cli_dir,
            &captured,
        )
    });
    if !all_foreign
        || draft.assurance_source.as_ref().is_some_and(|source| {
            source.records.iter().any(|row| {
                row.source_spec_id.as_deref() == Some(draft.preparation_source.spec_id.as_str())
            })
        })
    {
        let source = draft.assurance_source.as_ref().ok_or_else(missing)?;
        validate_manifest(source, draft)?;
        let bindings = super::cli_component_assurance::current_bindings(conn, card)?;
        if bindings.is_empty() {
            return Err(missing());
        }
        super::cli_adoption_assurance_method::catalog_for_bindings(draft, &bindings)?;
        for binding in &bindings {
            let subject = &binding.input.subject;
            let spec = super::cli_adoption_spec_mapping::manifest(draft)?;
            if subject.source_digest != draft.source_digest
            || subject.assurance_manifest_digest != source.digest
            || subject.spec_manifest_digest != spec.digest
            || !source.records.iter().any(|row| {
                row.kind == legion_contracts::workflow_board::WorkflowBoardCliAssuranceSourceKind::Plan
                    && row.source_path == subject.source_plan_path
                    && row.source.as_ref().is_some_and(|file| file.digest == subject.source_plan_sha256)
            })
            || !source.records.iter().any(|row| {
                row.kind == legion_contracts::workflow_board::WorkflowBoardCliAssuranceSourceKind::AcceptanceMethod
                    && row.key == subject.source_method_key
                    && row.payload.as_ref().and_then(|raw| raw["criterionId"].as_str()) == Some(subject.criterion_id.as_str())
            })
            || policies.iter().any(|policy| {
                !source.records.iter().any(|row| row.source_path == policy.source_path && row.source_pointer.is_empty()
                    && foreign_record(row, &policies, &captured, &import.source_cli_dir))
            })
        {
            return Err(missing());
        }
        }
        return Ok(Some(
            super::cli_component_assurance::current_set(conn, card)?
                .map_or_else(|| bindings[0].binding_digest.clone(), |set| set.set_digest),
        ));
    }
    if let Some(source) = &draft.assurance_source {
        validate_manifest(source, draft)?;
        for record in &source.records {
            if !record.source_pointer.is_empty()
                || record.payload.is_none()
                || record.source.is_none()
            {
                return Err(missing());
            }
            if !foreign_record(record, &policies, &captured, &import.source_cli_dir) {
                return Err(missing());
            }
        }
    }
    Ok(None)
}
fn validate_manifest(source: &Manifest, draft: &Draft) -> Result<()> {
    let mut unsigned = source.clone();
    unsigned.digest.clear();
    if source.digest != hash(&unsigned)?
        || source.source_digest != draft.source_digest
        || source.spec_id != draft.preparation_source.spec_id
        || source.records.is_empty()
        || source.records.len() > 32
        || source.unavailable_count > 0
        || source.omitted_source_count > 0
        || source.omitted_sources_digest.is_some()
        || encode(source)?.len() > 128 * 1024
    {
        return Err(missing());
    }
    for record in &source.records {
        if encode(record)?.len() > 16 * 1024 {
            return Err(missing());
        }
    }
    Ok(())
}
fn foreign_policy(policy: &Policy, selected: &str, cli_dir: &str, captured: &[Source]) -> bool {
    if captured
        .iter()
        .filter(|source| source.path == policy.source_path)
        .count()
        != 1
    {
        return false;
    }
    let Some(raw) = policy
        .configured_value
        .as_deref()
        .filter(|raw| raw.len() <= 16 * 1024)
    else {
        return false;
    };
    let Ok(value) = serde_json::from_str::<Value>(raw) else {
        return false;
    };
    if !matches!(
        value["schemaVersion"].as_str(),
        Some(
            "legion-cli-assurance-plan/v1"
                | "legion-cli-assurance-approval/v1"
                | "legion-cli-assurance-execution/v1"
                | "legion-cli-check-evidence/v1"
        )
    ) {
        return false;
    }
    let Some(spec) = value["specId"].as_str().filter(|id| {
        !id.is_empty() && *id != selected && id.len() <= 256 && !id.contains(['/', '\\'])
    }) else {
        return false;
    };
    let root = cli_dir.trim_end_matches('/');
    [
        format!("{root}/specs/{spec}/SPEC.md"),
        format!("{root}/specs/{spec}/prd.md"),
    ]
    .iter()
    .flat_map(|path| captured.iter().filter(move |source| &source.path == path))
    .count()
        == 1
}

fn foreign_record(
    record: &legion_contracts::workflow_board::WorkflowBoardCliAssuranceSourceRecord,
    policies: &[&Policy],
    captured: &[Source],
    cli_dir: &str,
) -> bool {
    let Some(payload) = record.payload.as_ref() else {
        return false;
    };
    if record.schema_version.as_deref() != payload["schemaVersion"].as_str()
        || record.source_spec_id.as_deref() != payload["specId"].as_str()
    {
        return false;
    }
    let Some(identity) = record.source.as_ref() else {
        return false;
    };
    if identity.path != record.source_path
        || captured.iter().filter(|source| *source == identity).count() != 1
    {
        return false;
    }
    let Some(spec) = record.source_spec_id.as_deref() else {
        return false;
    };
    let Some(spec_source) = record.source_spec.as_ref() else {
        return false;
    };
    let base = cli_dir.trim_end_matches('/');
    if ![
        format!("{base}/specs/{spec}/SPEC.md"),
        format!("{base}/specs/{spec}/prd.md"),
    ]
    .contains(&spec_source.path)
        || captured
            .iter()
            .filter(|source| *source == spec_source)
            .count()
            != 1
    {
        return false;
    }
    let matches: Vec<_> = policies
        .iter()
        .filter(|policy| policy.source_path == record.source_path)
        .collect();
    !matches.is_empty()
        && matches.iter().all(|policy| {
            policy.configured_value.as_ref().is_some_and(|raw| {
                Some(super::invalidation_digests::compute_prefixed_sha256(
                    raw.as_bytes(),
                )) == record.payload_digest
                    && serde_json::from_str::<Value>(raw).ok().as_ref() == Some(payload)
            })
        })
}
