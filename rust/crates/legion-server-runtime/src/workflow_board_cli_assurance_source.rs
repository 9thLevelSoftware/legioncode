use crate::workflow_board_cli_scan::ScannedCliProject;
use legion_contracts::workflow_board::{
    WorkflowBoardCliAdoptionBlocker as Blocker, WorkflowBoardCliAssuranceSource as Manifest,
    WorkflowBoardCliAssuranceSourceKind as Kind, WorkflowBoardCliAssuranceSourceRecord as Record,
    WorkflowBoardCliAssuranceSourceSchema as Schema,
    WorkflowBoardCliAssuranceValidatorSource as Validator, WorkflowBoardCliSourceInput as Source,
    WorkflowBoardRequestError as Error,
};
use serde_json::{Value, json};
const ROW_LIMIT: usize = 16 * 1024;
const TOTAL_LIMIT: usize = 128 * 1024;
fn encode(value: &impl serde::Serialize) -> Result<Vec<u8>, Error> {
    serde_json::to_vec(value).map_err(|_| {
        crate::workflow_board_cli_adoption::conflict("Assurance source cannot be encoded")
    })
}
fn hash(value: &impl serde::Serialize) -> Result<String, Error> {
    Ok(legion_workflows::sha256_prefixed(&encode(value)?))
}
fn blocker(field: &str, code: &str, message: &str) -> Blocker {
    Blocker {
        field: field.into(),
        code: code.into(),
        message: message.into(),
    }
}
fn gap(field: &str) -> Blocker {
    blocker(
        field,
        "native_assurance_execution_unavailable",
        "Source assurance remains unverified: no current independently attested native asset, validator host or execution evidence is established",
    )
}
fn schema(value: Option<&Value>) -> (Kind, Option<String>) {
    let schema = value
        .and_then(|v| v.get("schemaVersion"))
        .and_then(Value::as_str)
        .filter(|v| v.len() <= 256)
        .map(str::to_owned);
    let kind = match schema.as_deref() {
        Some("legion-cli-assurance-plan/v1") => Kind::Plan,
        Some("legion-cli-assurance-approval/v1") => Kind::Approval,
        Some("legion-cli-assurance-execution/v1") => Kind::Execution,
        Some("legion-cli-check-evidence/v1") => Kind::CheckEvidence,
        _ => Kind::Unknown,
    };
    (kind, schema)
}
struct Builder {
    manifest: Manifest,
    retained_bytes: usize,
    omitted: Vec<Value>,
    specs: Vec<(String, Source)>,
}
impl Builder {
    fn new(source_digest: &str, spec_id: &str, specs: Vec<(String, Source)>) -> Self {
        Self {
            manifest: Manifest {
                schema_version: Schema::V1,
                source_digest: source_digest.into(),
                spec_id: spec_id.into(),
                records: vec![],
                unavailable_count: 0,
                omitted_source_count: 0,
                omitted_sources_digest: None,
                digest: String::new(),
            },
            retained_bytes: 0,
            omitted: vec![],
            specs,
        }
    }
    fn add(
        &mut self,
        path: &str,
        pointer: &str,
        raw: Option<&str>,
        captured: &[Source],
        method: bool,
    ) -> Result<(), Error> {
        let key = format!("assurance/{}", self.manifest.records.len());
        let matches: Vec<_> = captured
            .iter()
            .filter(|source| source.path == path)
            .collect();
        let source = if matches.len() == 1 {
            Some(matches[0].clone())
        } else {
            None
        };
        let digest = raw.map(|value| legion_workflows::sha256_prefixed(value.as_bytes()));
        if self.manifest.records.len() >= 32 || self.retained_bytes + ROW_LIMIT > TOTAL_LIMIT - 4096
        {
            self.omitted.push(
                json!({"path":path,"pointer":pointer,"source":source,"payloadDigest":digest}),
            );
            return Ok(());
        }
        let value = raw
            .filter(|v| v.len() <= ROW_LIMIT)
            .and_then(|v| serde_json::from_str::<Value>(v).ok());
        let (mut kind, schema_version) = schema(value.as_ref());
        if method {
            kind = Kind::AcceptanceMethod;
        }
        let source_spec_id = if method {
            Some(self.manifest.spec_id.clone())
        } else if kind != Kind::Unknown {
            value
                .as_ref()
                .and_then(|v| v["specId"].as_str())
                .filter(|id| !id.is_empty() && id.len() <= 256)
                .map(str::to_owned)
        } else {
            None
        };
        let source_spec = source_spec_id
            .as_ref()
            .and_then(|id| self.specs.iter().find(|(spec, _)| spec == id))
            .map(|(_, source)| source.clone());
        let mut record = Record {
            key: key.clone(),
            source_path: path.into(),
            source,
            source_pointer: pointer.into(),
            source_spec_id,
            source_spec,
            kind,
            schema_version,
            payload_digest: digest,
            payload: value,
            validator_count: None,
            validators: vec![],
            methods: vec![],
            blockers: vec![gap(&key)],
        };
        if record.source.is_none() {
            record.blockers.push(blocker(
                &key,
                "assurance_source_identity_unavailable",
                "Exact source path and digest are not uniquely captured",
            ));
        }
        if record.kind == Kind::Unknown {
            record.blockers.push(blocker(
                &key,
                "unknown_assurance_source_schema",
                "Source assurance schema is unknown; no native control semantics are inferred",
            ));
        }
        source_fields(&mut record, &self.manifest.spec_id)?;
        if record.payload.is_none()
            || record.validator_count.is_some_and(|count| count > 128)
            || encode(&record)?.len() > ROW_LIMIT
        {
            record.payload = None;
            record.validators.clear();
            record.methods.clear();
            record.blockers.push(blocker(&key,"assurance_payload_unavailable","Complete assurance payload exceeds bounds or cannot be parsed; exact source identity and payload digest remain blocking"));
        }
        let size = encode(&record)?.len();
        if size > ROW_LIMIT {
            return Err(crate::workflow_board_cli_adoption::conflict(
                "Assurance source identity exceeds bounded provenance",
            ));
        }
        if record.payload.is_none() || record.source.is_none() {
            self.manifest.unavailable_count += 1;
        }
        self.retained_bytes += size;
        self.manifest.records.push(record);
        Ok(())
    }
    fn finish(mut self) -> Result<Option<Manifest>, Error> {
        if self.manifest.records.is_empty() && self.omitted.is_empty() {
            return Ok(None);
        }
        self.manifest.omitted_source_count = self.omitted.len();
        if !self.omitted.is_empty() {
            self.manifest.omitted_sources_digest = Some(hash(&self.omitted)?);
        }
        self.manifest.digest = hash(&self.manifest)?;
        if encode(&self.manifest)?.len() > TOTAL_LIMIT {
            return Err(crate::workflow_board_cli_adoption::conflict(
                "Assurance source manifest exceeds128KiB",
            ));
        }
        Ok(Some(self.manifest))
    }
}
fn source_fields(record: &mut Record, selected_spec: &str) -> Result<(), Error> {
    let key = record.key.clone();
    if let Some(value) = &record.payload {
        if record.kind == Kind::AcceptanceMethod {
            record.methods = value["methods"]
                .as_array()
                .into_iter()
                .flatten()
                .enumerate()
                .filter(|(_, method)| method["kind"] == "assurance")
                .map(|(index, method)| {
                    let text = |field: &str| method[field].as_str().map(str::to_owned);
                    Ok(
                        legion_contracts::workflow_board::WorkflowBoardCliAssuranceMethodSource {
                            index,
                            id: text("id"),
                            validator_id: text("validatorId"),
                            expected_observation: text("expectedObservation"),
                            payload_digest: hash(method)?,
                            blockers: vec![gap(&format!("{key}/methods/{index}"))],
                        },
                    )
                })
                .collect::<Result<_, Error>>()?;
        }

        record.validator_count = value
            .get("validators")
            .and_then(Value::as_array)
            .map(Vec::len);
        if let Some(validators) = value
            .get("validators")
            .and_then(Value::as_array)
            .filter(|v| v.len() <= 128)
        {
            record.validators = validators
                .iter()
                .enumerate()
                .map(|(index, v)| validator(index, v, &key))
                .collect::<Result<_, _>>()?;
        }
        if record.kind == Kind::Plan && value["specId"] != selected_spec {
            record.blockers.push(blocker(
                    &key,
                    "other_spec_assurance_source",
                    "Assurance Plan belongs to another source specification; its controls are not adopted for this change",
                ));
        }
    }
    Ok(())
}

fn validator(index: usize, value: &Value, key: &str) -> Result<Validator, Error> {
    let text = |field: &str| {
        value[field]
            .as_str()
            .filter(|v| v.len() <= 256)
            .map(str::to_owned)
    };
    let list = |field: &str| {
        value
            .get(field)
            .and_then(|v| serde_json::from_value::<Vec<String>>(v.clone()).ok())
    };
    let mut blockers = vec![gap(&format!("{key}/validators/{index}"))];
    for field in ["id", "extensionRef", "extensionCheckId", "componentSha256"] {
        if text(field).is_none() {
            blockers.push(blocker(
                &format!("{key}/validators/{index}/{field}"),
                "assurance_validator_source_field_unavailable",
                "Exact required validator source field is absent or unsupported",
            ));
        }
    }
    for field in ["inputUnitIds", "inputFiles", "acceptanceIds"] {
        if list(field).is_none() {
            blockers.push(blocker(
                &format!("{key}/validators/{index}/{field}"),
                "assurance_validator_source_field_unavailable",
                "Exact required validator source field is absent or unsupported",
            ));
        }
    }
    if !value.get("configuration").is_some_and(Value::is_object) {
        blockers.push(blocker(
            &format!("{key}/validators/{index}/configuration"),
            "assurance_validator_source_field_unavailable",
            "Validator configuration is not an explicit object",
        ));
    }
    Ok(Validator {
        index,
        id: text("id"),
        extension_ref: text("extensionRef"),
        extension_check_id: text("extensionCheckId"),
        component_digest: text("componentSha256"),
        input_unit_ids: list("inputUnitIds"),
        input_files: list("inputFiles"),
        acceptance_ids: list("acceptanceIds"),
        configuration: value.get("configuration").cloned(),
        payload_digest: hash(value)?,
        blockers,
    })
}
pub(crate) fn capture(scan: &ScannedCliProject) -> Result<Option<Manifest>, Error> {
    let specs = scan
        .spec_manifest
        .iter()
        .filter_map(|entry| {
            entry
                .spec_path
                .as_ref()
                .and_then(|path| {
                    scan.source_input_manifest
                        .files
                        .iter()
                        .find(|file| &file.path == path)
                })
                .map(|source| (entry.spec_id.clone(), source.clone()))
        })
        .collect();
    let mut rows = Builder::new(&scan.source_digest, &scan.spec_id, specs);
    for policy in scan
        .unsupported_policies
        .iter()
        .filter(|policy| policy.category == "assurance")
    {
        rows.add(
            &policy.source_path,
            "",
            policy.configured_value.as_deref(),
            &scan.source_input_manifest.files,
            false,
        )?;
    }
    if let Some(entry) = scan
        .spec_manifest
        .iter()
        .find(|entry| entry.spec_id == scan.spec_id)
        && let Some(review) = &entry.preparation_review
        && let Some(path) = &entry.preparation_path
    {
        if let Some(value) = review.source_document.get("assurance") {
            rows.add(
                path,
                "/assurance",
                Some(&serde_json::to_string(value).map_err(|_| {
                    crate::workflow_board_cli_adoption::conflict(
                        "Assurance source cannot be encoded",
                    )
                })?),
                &scan.source_input_manifest.files,
                false,
            )?;
        }
        if let Some(mappings) = review.source_document["acceptanceMappings"].as_array() {
            for (index, mapping) in mappings.iter().enumerate().filter(|(_, mapping)| {
                mapping["methods"].as_array().is_some_and(|methods| {
                    methods.iter().any(|method| method["kind"] == "assurance")
                })
            }) {
                rows.add(
                    path,
                    &format!("/acceptanceMappings/{index}"),
                    Some(&serde_json::to_string(mapping).map_err(|_| {
                        crate::workflow_board_cli_adoption::conflict(
                            "Assurance method cannot be encoded",
                        )
                    })?),
                    &scan.source_input_manifest.files,
                    true,
                )?;
            }
        }
    }
    rows.finish()
}
pub(crate) fn relevant_policy(
    scan: &ScannedCliProject,
    policy: &legion_contracts::workflow_board::WorkflowBoardCliImportUnsupportedPolicy,
) -> bool {
    if policy.category != "assurance" {
        return true;
    }
    if scan
        .source_input_manifest
        .files
        .iter()
        .filter(|source| source.path == policy.source_path)
        .count()
        != 1
    {
        return true;
    }
    let Some(raw) = policy
        .configured_value
        .as_deref()
        .filter(|raw| raw.len() <= ROW_LIMIT)
    else {
        return true;
    };
    let Ok(value) = serde_json::from_str::<Value>(raw) else {
        return true;
    };
    if schema(Some(&value)).0 == Kind::Unknown {
        return true;
    }
    let Some(spec) = value["specId"]
        .as_str()
        .filter(|id| !id.is_empty() && id.len() <= 256)
    else {
        return true;
    };
    if spec == scan.spec_id {
        return true;
    }
    scan.spec_manifest
        .iter()
        .filter(|entry| entry.spec_id == spec)
        .filter_map(|entry| entry.spec_path.as_ref())
        .filter(|path| {
            scan.source_input_manifest
                .files
                .iter()
                .filter(|file| &file.path == *path)
                .count()
                == 1
        })
        .count()
        != 1
}
#[cfg(test)]
mod tests {
    use super::*;
    fn policy() -> Value {
        json!({"schemaVersion":"legion-cli-assurance-plan/v1","specId":"spec","security":{"mode":"information-flow","externalCalls":[{"tool":"http-mcp","sinkId":"sink","authority":{"token":"source-placeholder"}}]},"knowledge":[{"id":"unit","source":{"path":"input.json"}}],"validators":[{"id":"validator","extensionRef":"extension:json-contract","extensionCheckId":"json-contract","componentSha256":"a".repeat(64),"inputUnitIds":["unit"],"inputFiles":["input.json"],"acceptanceIds":["AC"],"configuration":{"assertions":[{"id":"value","predicate":{"file":"input.json","pointer":"/value","op":"eq","expected":1}}]}}]})
    }
    #[test]
    fn assurance_capture_preserves_control_contract_and_validator_without_attesting_it()
    -> Result<(), Box<dyn std::error::Error>> {
        let value = policy();
        let raw = serde_json::to_string(&value)?;
        let source = Source {
            path: ".legion-cli/workflow/assurance-plan.yaml".into(),
            digest: legion_workflows::sha256_prefixed(raw.as_bytes()),
        };
        let spec = Source {
            path: ".legion-cli/specs/spec/SPEC.md".into(),
            digest: legion_workflows::sha256_prefixed(b"spec"),
        };
        let mut builder = Builder::new("source", "spec", vec![("spec".into(), spec.clone())]);
        builder.add(
            &source.path,
            "",
            Some(&raw),
            &[source.clone(), spec.clone()],
            false,
        )?;
        let captured = builder.finish()?.ok_or("capture")?;
        let record = &captured.records[0];
        assert_eq!(record.source, Some(source));
        assert_eq!(record.source_spec, Some(spec));
        assert_eq!(record.payload, Some(value.clone()));
        assert_eq!(record.validators[0].id.as_deref(), Some("validator"));
        assert_eq!(
            record.validators[0].input_unit_ids,
            Some(vec!["unit".into()])
        );
        assert_eq!(
            record.validators[0].configuration,
            Some(value["validators"][0]["configuration"].clone())
        );
        assert_eq!(
            record.validators[0].blockers[0].code,
            "native_assurance_execution_unavailable"
        );
        assert_eq!(
            record.payload_digest,
            Some(legion_workflows::sha256_prefixed(raw.as_bytes()))
        );
        let mut unsigned = captured.clone();
        unsigned.digest.clear();
        assert_eq!(captured.digest, hash(&unsigned)?);
        Ok(())
    }
    #[test]
    fn assurance_capture_bounds_keep_unavailable_and_omitted_source_identity_explicit()
    -> Result<(), Box<dyn std::error::Error>> {
        let raw = serde_json::to_string(
            &json!({"schemaVersion":"legion-cli-assurance-plan/v1","specId":"spec","oversized":"x".repeat(ROW_LIMIT)}),
        )?;
        let source = Source {
            path: ".legion-cli/workflow/assurance-plan.yaml".into(),
            digest: legion_workflows::sha256_prefixed(raw.as_bytes()),
        };
        let mut builder = Builder::new("source", "spec", vec![]);
        builder.add(
            &source.path,
            "",
            Some(&raw),
            std::slice::from_ref(&source),
            false,
        )?;
        let captured = builder.finish()?.ok_or("capture")?;
        let record = &captured.records[0];
        assert_eq!(record.payload, None);
        assert_eq!(record.source, Some(source.clone()));
        assert_eq!(
            record.payload_digest,
            Some(legion_workflows::sha256_prefixed(raw.as_bytes()))
        );
        assert_eq!(captured.unavailable_count, 1);
        assert_eq!(record.validators, []);
        let mut missing = Builder::new("source", "spec", vec![]);
        missing.add(&source.path, "", None, &[], false)?;
        let missing = missing.finish()?.ok_or("missing")?;
        assert_eq!(missing.records[0].source, None);
        assert_eq!(missing.records[0].payload_digest, None);
        assert_eq!(missing.unavailable_count, 1);
        let mut bounded = Builder::new("source", "spec", vec![]);
        let small = serde_json::to_string(&policy())?;
        for index in 0..40 {
            bounded.add(
                &format!("workflow/assurance-{index}.yaml"),
                "",
                Some(&small),
                &[],
                false,
            )?;
        }
        let bounded = bounded.finish()?.ok_or("bounded")?;
        assert_eq!(bounded.records.len(), 32);
        assert_eq!(bounded.omitted_source_count, 8);
        assert!(bounded.omitted_sources_digest.is_some());
        assert!(encode(&bounded)?.len() <= TOTAL_LIMIT);
        Ok(())
    }
    #[test]
    fn assurance_method_capture_keeps_exact_mapping_and_named_validator_reference()
    -> Result<(), Box<dyn std::error::Error>> {
        let mapping = json!({"criterionId":"AC","taskIds":["task"],"methods":[{"id":"manual","kind":"manual","procedure":"Inspect output.","expectedObservation":"Output matches."},{"id":"assured","kind":"assurance","validatorId":"validator","expectedObservation":"The validator finds no gaps."}],"methodSelection":"explicit_method"});
        let raw = serde_json::to_string(&mapping)?;
        let source = Source {
            path: ".legion-cli/workflow/spec/preparation.yaml".into(),
            digest: legion_workflows::sha256_prefixed(b"preparation"),
        };
        let mut builder = Builder::new("source", "spec", vec![]);
        builder.add(
            &source.path,
            "/acceptanceMappings/0",
            Some(&raw),
            std::slice::from_ref(&source),
            true,
        )?;
        let captured = builder.finish()?.ok_or("capture")?;
        assert_eq!(captured.records[0].payload, Some(mapping));
        assert_eq!(captured.records[0].methods[0].index, 1);
        assert_eq!(
            captured.records[0].methods[0].validator_id.as_deref(),
            Some("validator")
        );
        assert_eq!(
            captured.records[0].methods[0]
                .expected_observation
                .as_deref(),
            Some("The validator finds no gaps.")
        );
        assert_eq!(
            captured.records[0].methods[0].blockers[0].code,
            "native_assurance_execution_unavailable"
        );
        Ok(())
    }
}
