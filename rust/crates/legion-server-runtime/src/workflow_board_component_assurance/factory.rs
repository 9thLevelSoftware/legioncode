//! Server-owned source selection and confined fresh file capture, without workflow admission.
use super::{
    DeclaredComponentFile, codec,
    source::{PreparedSource, SourceSelection, ValidatedSource},
};
use crate::workflow_board_component_catalog::CatalogEntry;
use legion_contracts::workflow_board::{
    WorkflowBoardCliAdoptionDraft as Draft, WorkflowBoardCliAssuranceSource as Manifest,
    WorkflowBoardCliAssuranceSourceKind as Kind, WorkflowBoardCliAssuranceSourceRecord as Record,
    WorkflowBoardCliSourceInputManifest as Capture,
};
use serde_json::Value;
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};
#[path = "factory_files.rs"]
mod files;
#[path = "factory_set.rs"]
mod set;
pub use set::{candidates, draft_selections};

#[derive(Debug, Clone)]
pub struct CandidateSelection {
    pub plan_key: String,
    pub method_key: String,
    pub criterion_id: String,
    pub method_id: String,
    pub validator_id: String,
    pub asset_entry_id: String,
}
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftSelection {
    pub plan_key: String,
    pub method_key: String,
    pub criterion_id: String,
    pub method_id: String,
    pub validator_id: String,
    pub phase: &'static str,
}
pub fn draft_selection(draft: &Draft) -> Result<DraftSelection, String> {
    let manifest = draft
        .assurance_source
        .as_ref()
        .ok_or("No original Assurance source")?;
    validate_adopted_manifest(draft, manifest)?;
    validate_record_scope(manifest)?;
    if manifest
        .records
        .iter()
        .filter(|row| row.kind == Kind::AcceptanceMethod)
        .count()
        != 1
    {
        return Err("A complete ordered Assurance set is required".into());
    }
    let plan = manifest
        .records
        .iter()
        .find(|row| row.kind == Kind::Plan)
        .ok_or("No original Plan")?;
    let mapping = manifest
        .records
        .iter()
        .find(|row| row.kind == Kind::AcceptanceMethod)
        .ok_or("No original method")?;
    if plan.source_spec.is_none()
        || plan.source_spec != mapping.source_spec
        || plan.source.is_none()
        || mapping.source.is_none()
    {
        return Err("Original source identities remain unavailable".into());
    }
    let plan_value = retained_payload(plan)?;
    let mapping_value = retained_payload(mapping)?;
    validate_alternatives(draft, mapping_value)?;
    let text = |value: &Value| {
        value
            .as_str()
            .filter(|value| !value.trim().is_empty())
            .map(str::to_owned)
            .ok_or("Missing original method identity")
    };
    let original =
        legion_persistence::workflow_board_repo::cli_adoption_assurance_method::original_method(
            mapping_value,
        )
        .map_err(|error| error.to_string())?;
    let selected = CandidateSelection {
        plan_key: plan.key.clone(),
        method_key: mapping.key.clone(),
        criterion_id: text(&mapping_value["criterionId"])?,
        method_id: text(&original["id"])?,
        validator_id: text(&original["validatorId"])?,
        asset_entry_id: String::new(),
    };
    let method = method(mapping_value, &selected)?;
    validate_tasks(mapping_value, plan_value)?;
    let plan_bytes = serde_json::to_vec(plan_value).map_err(|_| "Plan encoding failed")?;
    let method_bytes = serde_json::to_vec(method).map_err(|_| "Method encoding failed")?;
    super::source::validate_definition(
        &plan_bytes,
        &method_bytes,
        &SourceSelection {
            spec_id: manifest.spec_id.clone(),
            criterion_id: selected.criterion_id.clone(),
            validator_id: selected.validator_id.clone(),
            method_id: selected.method_id.clone(),
            plan_sha256: codec::hash(&plan_bytes),
            method_sha256: codec::hash(&method_bytes),
            catalog_sha256: String::new(),
        },
    )?;
    let validators = plan_value["validators"]
        .as_array()
        .ok_or("Missing validators")?;
    if validators.len() != 1
        || validators[0]["acceptanceIds"] != serde_json::json!([selected.criterion_id])
    {
        return Err("Exact sole criterion scope required".into());
    }
    let paths: Vec<String> = serde_json::from_value(validators[0]["inputFiles"].clone())
        .map_err(|_| "Missing file scope")?;
    for path in &paths {
        files::product_path(path)?;
    }
    Ok(DraftSelection {
        plan_key: selected.plan_key,
        method_key: selected.method_key,
        criterion_id: selected.criterion_id,
        method_id: selected.method_id,
        validator_id: selected.validator_id,
        phase: "awaitingNativeAssetBinding",
    })
}
fn retained_payload(row: &Record) -> Result<&Value, String> {
    let value = row
        .payload
        .as_ref()
        .ok_or("Complete original payload unavailable")?;
    let bytes = serde_json::to_vec(value).map_err(|_| "Source encoding failed")?;
    if row.payload_digest.as_deref() != Some(legion_workflows::sha256_prefixed(&bytes).as_str()) {
        return Err("Original payload digest mismatch".into());
    }
    Ok(value)
}
#[derive(Debug)]
pub struct SourceCandidate {
    root: PathBuf,
    source: ValidatedSource,
    capture: Capture,
    input_files: Vec<String>,
    selection: CandidateSelection,
    source_digest: String,
    assurance_manifest_digest: String,
    source_plan_path: String,
    source_plan_sha256: String,
    source_method_sha256: String,
    historical_approval_count: usize,
    asset_entry_digest: String,
    spec_id: String,
}
#[derive(Debug)]
pub struct CapturedPacket {
    pub prepared: PreparedSource,
    pub source_snapshot_digest: String,
}
#[derive(Debug)]
pub struct SnapshotCheckpoint {
    source_snapshot_digest: String,
    packet_digest: String,
}
impl CapturedPacket {
    pub fn checkpoint(&self) -> SnapshotCheckpoint {
        SnapshotCheckpoint {
            source_snapshot_digest: self.source_snapshot_digest.clone(),
            packet_digest: self.prepared.packet_sha256(),
        }
    }
}
pub fn candidate(
    root: &Path,
    draft: &Draft,
    current: &Manifest,
    capture: &Capture,
    selected: CandidateSelection,
    catalog: &CatalogEntry,
) -> Result<SourceCandidate, String> {
    validate_manifest(draft, current, capture)?;
    validate_record_scope(current)?;
    let root = files::root(root)?;
    let plan = record(current, &selected.plan_key, Kind::Plan)?;
    let mapping = record(current, &selected.method_key, Kind::AcceptanceMethod)?;
    if plan.source_spec != mapping.source_spec
        || plan
            .source_spec
            .as_ref()
            .is_none_or(|spec| capture.files.iter().filter(|file| *file == spec).count() != 1)
    {
        return Err("Original selected Spec identity is not uniquely captured".into());
    }
    let plan_value = original(&root, plan, capture)?;
    let mapping_value = original(&root, mapping, capture)?;
    build_candidate(
        CandidateValues {
            root,
            current,
            capture,
            plan,
            mapping,
            plan_value: &plan_value,
            mapping_value: &mapping_value,
        },
        selected,
        catalog,
    )
}
struct CandidateValues<'a> {
    root: PathBuf,
    current: &'a Manifest,
    capture: &'a Capture,
    plan: &'a Record,
    mapping: &'a Record,
    plan_value: &'a Value,
    mapping_value: &'a Value,
}
fn build_candidate(
    values: CandidateValues<'_>,
    selected: CandidateSelection,
    catalog: &CatalogEntry,
) -> Result<SourceCandidate, String> {
    let CandidateValues {
        root,
        current,
        capture,
        plan,
        mapping,
        plan_value,
        mapping_value,
    } = values;
    let method = method(mapping_value, &selected)?;
    validate_tasks(mapping_value, plan_value)?;
    if plan_value["specId"] != current.spec_id
        || mapping.source_spec_id.as_deref() != Some(current.spec_id.as_str())
    {
        return Err("Selected assurance belongs to another source Spec".into());
    }
    let validators = plan_value["validators"]
        .as_array()
        .ok_or("Missing validators")?;
    let validator = validators
        .iter()
        .filter(|value| value["id"] == selected.validator_id)
        .collect::<Vec<_>>();
    if validator.len() != 1
        || validator[0]["acceptanceIds"] != serde_json::json!([selected.criterion_id])
    {
        return Err("Exact criterion-bound validator required".into());
    }
    let input_files: Vec<String> = serde_json::from_value(validator[0]["inputFiles"].clone())
        .map_err(|_| "Missing original file scope")?;
    for path in &input_files {
        files::product_path(path)?;
    }
    let plan_bytes = serde_json::to_vec(&plan_value).map_err(|_| "Plan encoding failed")?;
    let method_bytes = serde_json::to_vec(method).map_err(|_| "Method encoding failed")?;
    let source_method_sha256 = codec::hash(&method_bytes);
    let source = super::source::validate_source(
        &plan_bytes,
        &method_bytes,
        SourceSelection {
            spec_id: current.spec_id.clone(),
            criterion_id: selected.criterion_id.clone(),
            validator_id: selected.validator_id.clone(),
            method_id: selected.method_id.clone(),
            plan_sha256: codec::hash(&plan_bytes),
            method_sha256: source_method_sha256.clone(),
            catalog_sha256: catalog.digest.clone(),
        },
        &catalog.assets,
        &catalog.digest,
    )?;
    Ok(SourceCandidate {
        root,
        source,
        capture: capture.clone(),
        input_files,
        selection: selected,
        source_digest: current.source_digest.clone(),
        assurance_manifest_digest: current.digest.clone(),
        source_plan_path: plan.source_path.clone(),
        source_plan_sha256: plan
            .source
            .as_ref()
            .ok_or("Missing source identity")?
            .digest
            .clone(),
        source_method_sha256,
        historical_approval_count: current
            .records
            .iter()
            .filter(|row| row.kind == Kind::Approval)
            .count(),
        asset_entry_digest: catalog.digest.clone(),
        spec_id: current.spec_id.clone(),
    })
}
fn validate_tasks(mapping: &Value, plan: &Value) -> Result<(), String> {
    let tasks = mapping["taskIds"]
        .as_array()
        .ok_or("Source method tasks unavailable")?;
    let declared_tasks = plan["taskIds"]
        .as_array()
        .ok_or("Source Plan tasks unavailable")?;
    if tasks.is_empty()
        || tasks.iter().any(|task| !declared_tasks.contains(task))
        || tasks
            .iter()
            .filter_map(Value::as_str)
            .collect::<BTreeSet<_>>()
            .len()
            != tasks.len()
    {
        return Err("Exact nonempty unique source method tasks must belong to the Plan".into());
    }
    Ok(())
}
fn validate_record_scope(manifest: &Manifest) -> Result<(), String> {
    let plans = manifest
        .records
        .iter()
        .filter(|row| row.kind == Kind::Plan)
        .count();
    let methods = manifest
        .records
        .iter()
        .filter(|row| row.kind == Kind::AcceptanceMethod)
        .count();
    if plans != 1 || !(1..=16).contains(&methods) {
        return Err("One complete original Plan and bounded method mappings required".into());
    }
    if manifest.records.iter().any(|row| {
        !matches!(
            row.kind,
            Kind::Plan | Kind::AcceptanceMethod | Kind::Approval
        ) || row.source_spec_id.as_deref() != Some(manifest.spec_id.as_str())
    }) {
        return Err("Unmapped or cross-Spec assurance source remains blocking".into());
    }
    Ok(())
}
fn validate_manifest(draft: &Draft, current: &Manifest, capture: &Capture) -> Result<(), String> {
    validate_adopted_manifest(draft, current)?;
    if capture.source_digest != draft.source_digest
        || capture.capture_version != 1
        || capture.omitted_file_count != 0
        || capture.files.len() != capture.file_count
        || capture.files.is_empty()
        || capture.files.len() > 512
        || capture
            .files
            .iter()
            .map(|file| file.path.to_ascii_lowercase())
            .collect::<BTreeSet<_>>()
            .len()
            != capture.files.len()
    {
        return Err("Complete exact current source capture required".into());
    }
    Ok(())
}
fn validate_adopted_manifest(draft: &Draft, current: &Manifest) -> Result<(), String> {
    let mut unsigned = current.clone();
    unsigned.digest.clear();
    let bytes = serde_json::to_vec(&unsigned).map_err(|_| "Manifest encoding failed")?;
    let digest = legion_workflows::sha256_prefixed(&bytes);
    if draft.assurance_source.as_ref() != Some(current)
        || current.digest != digest
        || bytes.len() > 128 * 1024
        || current
            .records
            .iter()
            .any(|row| match serde_json::to_vec(row) {
                Ok(bytes) => bytes.len() > 16 * 1024,
                Err(_) => true,
            })
        || current.source_digest != draft.source_digest
        || current.spec_id != draft.preparation_source.spec_id
        || current.records.len() > 32
        || current.records.is_empty()
        || current.omitted_source_count != 0
        || current.unavailable_count != 0
        || current.omitted_sources_digest.is_some()
    {
        return Err("Exact complete adopted assurance source capture required".into());
    }
    Ok(())
}
fn record<'a>(manifest: &'a Manifest, key: &str, kind: Kind) -> Result<&'a Record, String> {
    let rows: Vec<_> = manifest
        .records
        .iter()
        .filter(|row| row.key == key)
        .collect();
    if rows.len() != 1 || rows[0].kind != kind {
        return Err("Ambiguous selected source record".into());
    }
    Ok(rows[0])
}
fn original(root: &Path, row: &Record, capture: &Capture) -> Result<Value, String> {
    let identity = row.source.as_ref().ok_or("Source identity unavailable")?;
    if identity.path != row.source_path
        || capture
            .files
            .iter()
            .filter(|file| *file == identity)
            .count()
            != 1
    {
        return Err("Uncaptured original source identity".into());
    }
    let bytes = files::read(root, &identity.path, 2 * 1024 * 1024)?.bytes;
    if legion_workflows::sha256_prefixed(&bytes) != identity.digest {
        return Err("Original assurance source drifted".into());
    }
    let text = std::str::from_utf8(&bytes).map_err(|_| "Source UTF8 unavailable")?;
    let value = crate::workflow_board_cli_yaml::parse_yaml_str(text, &row.source_path)
        .map_err(|_| "Original source YAML malformed")?;
    let payload = if row.source_pointer.is_empty() {
        &value
    } else {
        value
            .pointer(&row.source_pointer)
            .ok_or("Source pointer unavailable")?
    };
    let encoded = serde_json::to_vec(payload).map_err(|_| "Source encoding failed")?;
    if row.payload.as_ref() != Some(payload)
        || row.payload_digest.as_deref()
            != Some(legion_workflows::sha256_prefixed(&encoded).as_str())
    {
        return Err("Original source payload differs from capture".into());
    }
    Ok(payload.clone())
}
fn method<'a>(mapping: &'a Value, selected: &CandidateSelection) -> Result<&'a Value, String> {
    let object = mapping
        .as_object()
        .ok_or("Original mapping is not an object")?;
    if object.keys().any(|key| {
        !matches!(
            key.as_str(),
            "criterionId" | "taskIds" | "methods" | "methodSelection" | "notApplicableWhen"
        )
    }) || object
        .get("notApplicableWhen")
        .is_some_and(|value| !value.is_null())
        || mapping["taskIds"].as_array().is_none_or(|ids| {
            ids.iter()
                .any(|id| id.as_str().is_none_or(|id| id.trim().is_empty()))
        })
    {
        return Err("Unmapped original method semantics remain blocking".into());
    }
    let original =
        legion_persistence::workflow_board_repo::cli_adoption_assurance_method::original_method(
            mapping,
        )
        .map_err(|error| error.to_string())?;
    if mapping["criterionId"] != selected.criterion_id
        || original["id"] != selected.method_id
        || original["validatorId"] != selected.validator_id
    {
        return Err("Only the sole original exact Assurance method is supported".into());
    }
    Ok(original)
}
impl SourceCandidate {
    pub fn historical_approval_count(&self) -> usize {
        self.historical_approval_count
    }
    pub fn workspace_root(&self) -> &Path {
        &self.root
    }
    pub fn subject(
        &self,
        spec_manifest_digest: &str,
    ) -> legion_contracts::workflow_board::WorkflowBoardComponentAssuranceSourceSubject {
        legion_contracts::workflow_board::WorkflowBoardComponentAssuranceSourceSubject {
            source_digest: self.source_digest.clone(),
            assurance_manifest_digest: self.assurance_manifest_digest.clone(),
            spec_manifest_digest: spec_manifest_digest.into(),
            source_plan_path: self.source_plan_path.clone(),
            source_plan_sha256: self.source_plan_sha256.clone(),
            source_method_key: self.selection.method_key.clone(),
            source_method_sha256: self.source_method_sha256.clone(),
            criterion_id: self.selection.criterion_id.clone(),
            method_id: self.selection.method_id.clone(),
            validator_id: self.selection.validator_id.clone(),
            asset_entry_id: self.selection.asset_entry_id.clone(),
            asset_entry_digest: self.asset_entry_digest.clone(),
        }
    }
    pub fn spec_id(&self) -> &str {
        &self.spec_id
    }
    pub fn capture(&self) -> Result<CapturedPacket, String> {
        let mut identities = vec![];
        let mut total = 0;
        for expected in &self.capture.files {
            let file = files::read(&self.root, &expected.path, 2 * 1024 * 1024)?;
            total += file.bytes.len();
            if total > 16 * 1024 * 1024
                || legion_workflows::sha256_prefixed(&file.bytes) != expected.digest
            {
                return Err("Captured original source changed or exceeds bounds".into());
            }
            identities.push(serde_json::json!({"path":file.path,"mode":file.mode,"sha256":codec::hash(&file.bytes)}));
        }
        let mut inputs: Vec<DeclaredComponentFile> = vec![];
        for path in &self.input_files {
            let file = files::read(&self.root, path, 128 * 1024)?;
            identities.push(serde_json::json!({"path":file.path,"mode":file.mode,"sha256":codec::hash(&file.bytes)}));
            inputs.push(file);
        }
        identities.sort_by_key(|value| value["path"].as_str().unwrap_or_default().to_owned());
        let source_snapshot_digest = legion_workflows::sha256_prefixed(
            &serde_json::to_vec(&identities).map_err(|_| "Snapshot encoding failed")?,
        );
        Ok(CapturedPacket {
            prepared: self.source.clone().build(inputs)?,
            source_snapshot_digest,
        })
    }
    pub fn require_unchanged(&self, before: &SnapshotCheckpoint) -> Result<(), String> {
        let after = self.capture()?;
        if before.source_snapshot_digest != after.source_snapshot_digest
            || before.packet_digest != after.prepared.packet_sha256()
        {
            return Err("Component source or declared input changed during collection".into());
        }
        Ok(())
    }
}

pub(crate) fn capture_regular_file(
    root: &Path,
    path: &str,
    cap: u64,
) -> Result<DeclaredComponentFile, String> {
    files::read(root, path, cap)
}
pub(crate) fn physical_root(root: &Path) -> Result<PathBuf, String> {
    files::root(root)
}
pub(crate) fn bounded_product_path(path: &str) -> Result<(), String> {
    files::product_path(path)
}

fn validate_alternatives(draft: &Draft, mapping_value: &Value) -> Result<(), String> {
    if mapping_value["methods"]
        .as_array()
        .is_some_and(|methods| methods.len() > 1)
    {
        legion_persistence::workflow_board_repo::cli_adoption_method_completion::mixed_source_draft(
            draft, draft.plan_obligations.as_ref().ok_or("Original task source unavailable")?,
        ).map_err(|error| error.to_string())?;
    }
    Ok(())
}
