use super::{
    BTreeSet, CandidateSelection, Draft, DraftSelection, Kind, SourceSelection, codec,
    draft_selection, files, method, retained_payload, validate_adopted_manifest,
    validate_record_scope, validate_tasks,
};
use super::{
    CandidateValues, Capture, CatalogEntry, Manifest, Record, SourceCandidate, build_candidate,
    record, validate_manifest,
};
use serde_json::Value;
use std::{collections::BTreeMap, path::Path};
pub fn candidates(
    root: &Path,
    draft: &Draft,
    manifest: &Manifest,
    capture: &Capture,
    selected: &[(CandidateSelection, CatalogEntry)],
) -> Result<Vec<SourceCandidate>, String> {
    validate_manifest(draft, manifest, capture)?;
    validate_record_scope(manifest)?;
    let expected = draft_selections(draft)?;
    if expected.len() != selected.len()
        || expected.iter().zip(selected).any(|(a, (b, _))| {
            a.plan_key != b.plan_key
                || a.method_key != b.method_key
                || a.criterion_id != b.criterion_id
                || a.method_id != b.method_id
                || a.validator_id != b.validator_id
        })
    {
        return Err("Complete ordered source selection required".into());
    }
    let root = files::root(root)?;
    let rows = selected
        .iter()
        .flat_map(|(selection, _)| {
            [
                (&selection.plan_key, Kind::Plan),
                (&selection.method_key, Kind::AcceptanceMethod),
            ]
        })
        .map(|(key, kind)| record(manifest, key, kind))
        .collect::<Result<Vec<_>, _>>()?;
    let cache = original_cache(&root, &rows, capture)?;
    let mut output = Vec::new();
    for (selection, catalog) in selected {
        let plan = record(manifest, &selection.plan_key, Kind::Plan)?;
        let mapping = record(manifest, &selection.method_key, Kind::AcceptanceMethod)?;
        if plan.source_spec.is_none()
            || plan.source_spec != mapping.source_spec
            || plan.source_spec.as_ref().is_none_or(|source| {
                capture.files.iter().filter(|file| *file == source).count() != 1
            })
        {
            return Err("Original selected Spec is not uniquely captured".into());
        }
        let plan_value = cached(&cache, plan)?;
        let mapping_value = cached(&cache, mapping)?;
        output.push(build_candidate(
            CandidateValues {
                root: root.clone(),
                current: manifest,
                capture,
                plan,
                mapping,
                plan_value,
                mapping_value,
            },
            selection.clone(),
            catalog,
        )?);
    }
    Ok(output)
}
fn original_cache(
    root: &Path,
    rows: &[&Record],
    capture: &Capture,
) -> Result<BTreeMap<String, Value>, String> {
    let mut output = BTreeMap::new();
    let mut total = 0usize;
    for row in rows {
        if output.contains_key(&row.source_path) {
            continue;
        }
        let identity = row.source.as_ref().ok_or("Source identity unavailable")?;
        if identity.path != row.source_path
            || capture
                .files
                .iter()
                .filter(|file| *file == identity)
                .count()
                != 1
        {
            return Err("Uncaptured original identity".into());
        }
        let file = files::read(root, &identity.path, 2 * 1024 * 1024)?;
        total = total.saturating_add(file.bytes.len());
        if total > 8 * 1024 * 1024 || output.len() >= 17 {
            return Err("Complete Assurance preview exceeds aggregate source I/O bounds".into());
        }
        if legion_workflows::sha256_prefixed(&file.bytes) != identity.digest {
            return Err("Original Assurance source drifted".into());
        }
        let text = std::str::from_utf8(&file.bytes).map_err(|_| "Source UTF8 unavailable")?;
        let value = crate::workflow_board_cli_yaml::parse_yaml_str(text, &identity.path)
            .map_err(|_| "Original YAML malformed")?;
        output.insert(identity.path.clone(), value);
    }
    Ok(output)
}
fn cached<'a>(cache: &'a BTreeMap<String, Value>, row: &Record) -> Result<&'a Value, String> {
    let whole = cache
        .get(&row.source_path)
        .ok_or("Original source not captured")?;
    let value = if row.source_pointer.is_empty() {
        whole
    } else {
        whole
            .pointer(&row.source_pointer)
            .ok_or("Original pointer unavailable")?
    };
    let bytes = serde_json::to_vec(value).map_err(|_| "Source encoding failed")?;
    if row.payload.as_ref() != Some(value)
        || row.payload_digest.as_deref() != Some(legion_workflows::sha256_prefixed(&bytes).as_str())
    {
        return Err("Original source payload differs".into());
    }
    Ok(value)
}
pub fn draft_selections(draft: &Draft) -> Result<Vec<DraftSelection>, String> {
    let manifest = draft
        .assurance_source
        .as_ref()
        .ok_or("No original Assurance source")?;
    validate_adopted_manifest(draft, manifest)?;
    validate_record_scope(manifest)?;
    let plan = manifest
        .records
        .iter()
        .find(|row| row.kind == Kind::Plan)
        .ok_or("No original Plan")?;
    let value = retained_payload(plan)?;
    let validators = value["validators"]
        .as_array()
        .ok_or("Original validators unavailable")?;
    if validators.len() == 1 {
        return draft_selection(draft).map(|selection| vec![selection]);
    }
    if !(2..=16).contains(&validators.len()) {
        return Err("Two to sixteen independent validators supported".into());
    }
    let mappings: Vec<_> = manifest
        .records
        .iter()
        .filter(|row| row.kind == Kind::AcceptanceMethod)
        .collect();
    if mappings.len() != validators.len() {
        return Err("Every validator requires its exact original sole method".into());
    }
    let mut criteria = BTreeSet::new();
    let mut ids = BTreeSet::new();
    let mut output = Vec::new();
    let plan_bytes = serde_json::to_vec(value).map_err(|_| "Plan encoding failed")?;
    for validator in validators {
        let id = validator["id"]
            .as_str()
            .ok_or("Validator identity unavailable")?;
        let accepted = validator["acceptanceIds"]
            .as_array()
            .filter(|values| values.len() == 1)
            .ok_or("Only distinct single-criterion validators supported")?;
        let criterion = accepted[0]
            .as_str()
            .ok_or("Criterion identity unavailable")?;
        if !criteria.insert(criterion.to_owned()) || !ids.insert(id) {
            return Err("Overlapping or duplicate validators unsupported".into());
        }
        let matching = mappings
            .iter()
            .filter(|row| {
                row.payload
                    .as_ref()
                    .is_some_and(|raw| raw["criterionId"] == criterion)
            })
            .collect::<Vec<_>>();
        if matching.len() != 1 {
            return Err("Original criterion method coverage is incomplete".into());
        }
        let mapping = *matching[0];
        output.push(selected_draft(
            plan,
            mapping,
            validator,
            value,
            manifest,
            &plan_bytes,
        )?);
    }
    let declared: Vec<String> = serde_json::from_value(value["acceptanceIds"].clone())
        .map_err(|_| "Plan acceptance scope unavailable")?;
    if declared.len() != criteria.len()
        || declared.iter().cloned().collect::<BTreeSet<_>>() != criteria
    {
        return Err("All original Plan criteria must have exactly one supported validator".into());
    }
    Ok(output)
}

fn selected_draft(
    plan: &Record,
    mapping: &Record,
    validator: &Value,
    value: &Value,
    manifest: &Manifest,
    plan_bytes: &[u8],
) -> Result<DraftSelection, String> {
    let id = validator["id"].as_str().ok_or("Validator id unavailable")?;
    let criterion = validator["acceptanceIds"][0]
        .as_str()
        .ok_or("Criterion id unavailable")?;
    if plan.source_spec.is_none()
        || plan.source_spec != mapping.source_spec
        || plan.source.is_none()
        || mapping.source.is_none()
    {
        return Err("Original selected Spec identity unavailable".into());
    }
    let raw = retained_payload(mapping)?;
    let selection = CandidateSelection {
        plan_key: plan.key.clone(),
        method_key: mapping.key.clone(),
        criterion_id: criterion.into(),
        method_id: raw["methods"][0]["id"]
            .as_str()
            .ok_or("Method id unavailable")?
            .into(),
        validator_id: id.into(),
        asset_entry_id: String::new(),
    };
    let original = method(raw, &selection)?;
    validate_tasks(raw, value)?;
    let method_bytes = serde_json::to_vec(original).map_err(|_| "Method encoding failed")?;
    super::super::source::validate_definition(
        plan_bytes,
        &method_bytes,
        &SourceSelection {
            spec_id: manifest.spec_id.clone(),
            criterion_id: criterion.into(),
            validator_id: id.into(),
            method_id: selection.method_id.clone(),
            plan_sha256: codec::hash(plan_bytes),
            method_sha256: codec::hash(&method_bytes),
            catalog_sha256: String::new(),
        },
    )?;
    let paths: Vec<String> = serde_json::from_value(validator["inputFiles"].clone())
        .map_err(|_| "File scope unavailable")?;
    for path in &paths {
        files::product_path(path)?;
    }
    Ok(DraftSelection {
        plan_key: selection.plan_key,
        method_key: selection.method_key,
        criterion_id: selection.criterion_id,
        method_id: selection.method_id,
        validator_id: selection.validator_id,
        phase: "awaitingNativeAssetBinding",
    })
}
