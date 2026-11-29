//! Pure source projection; neither imported approval nor a prepared packet grants authority.
use super::{ComponentInput, DeclaredComponentFile, TrustedComponentAssets, codec};
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeSet;

#[derive(Debug, Clone)]
pub struct SourceSelection {
    pub spec_id: String,
    pub criterion_id: String,
    pub validator_id: String,
    pub method_id: String,
    pub plan_sha256: String,
    pub method_sha256: String,
    pub catalog_sha256: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Plan {
    schema_version: String,
    spec_id: String,
    acceptance_ids: Vec<String>,
    task_ids: Vec<String>,
    security: Security,
    knowledge: Vec<Value>,
    validators: Vec<Validator>,
    delivery: Delivery,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Security {
    mode: String,
    sources: Vec<Value>,
    sinks: Vec<Value>,
    transformations: Vec<Value>,
    tasks: Vec<Value>,
    external_calls: Vec<Value>,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Delivery {
    artifacts: Vec<Value>,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Validator {
    id: String,
    extension_ref: String,
    extension_check_id: String,
    component_sha256: String,
    input_unit_ids: Vec<String>,
    input_files: Vec<String>,
    acceptance_ids: Vec<String>,
    configuration: Value,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Method {
    id: String,
    kind: String,
    validator_id: String,
    expected_observation: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Configuration {
    assertions: Vec<Assertion>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Assertion {
    id: String,
    predicate: Predicate,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Predicate {
    file: String,
    pointer: String,
    op: String,
    expected: Value,
}

#[derive(Debug, Clone)]
pub struct ValidatedSource {
    selection: SourceSelection,
    validator: Validator,
    knowledge: Option<legion_contracts::workflow_board::WholeFileKnowledge>,
    assets: TrustedComponentAssets,
}
#[derive(Debug)]
pub struct PreparedSource {
    source: ValidatedSource,
    input: ComponentInput,
    packet: Vec<u8>,
}
impl PreparedSource {
    pub fn selection(&self) -> &SourceSelection {
        &self.source.selection
    }
    pub fn packet(&self) -> &[u8] {
        &self.packet
    }
    pub fn packet_sha256(&self) -> String {
        codec::hash(&self.packet)
    }
    pub fn into_collector_input(self) -> (TrustedComponentAssets, ComponentInput) {
        (self.source.assets, self.input)
    }
}
fn decode<T: serde::de::DeserializeOwned>(bytes: &[u8], expected: &str) -> Result<T, String> {
    if !codec::sha(expected) || codec::hash(bytes) != expected || bytes.len() > 128 * 1024 {
        return Err("Exact bounded original source digest mismatch".into());
    }
    serde_json::from_value(codec::strict(bytes)?).map_err(|_| "Unsupported source fields".into())
}
fn identities(values: &[String]) -> bool {
    values.len() <= 256
        && values
            .iter()
            .all(|id| !id.is_empty() && id.len() <= 256 && !id.chars().any(char::is_control))
        && values.iter().collect::<BTreeSet<_>>().len() == values.len()
}
pub fn validate_source(
    plan_bytes: &[u8],
    method_bytes: &[u8],
    selection: SourceSelection,
    assets: &TrustedComponentAssets,
    trusted_catalog_sha256: &str,
) -> Result<ValidatedSource, String> {
    let (validator, knowledge) = definition(plan_bytes, method_bytes, &selection)?;
    super::assets::validate_identity(&assets.identity)?;
    if !codec::sha(&selection.catalog_sha256)
        || selection.catalog_sha256 != trusted_catalog_sha256
        || assets.component_sha256 != super::JSON_CONTRACT_SHA256
    {
        return Err("Pinned trusted catalog identity required".into());
    }
    Ok(ValidatedSource {
        selection,
        validator,
        knowledge,
        assets: assets.clone(),
    })
}
pub fn validate_definition(
    plan_bytes: &[u8],
    method_bytes: &[u8],
    selection: &SourceSelection,
) -> Result<(), String> {
    definition(plan_bytes, method_bytes, selection).map(|_| ())
}
fn definition(
    plan_bytes: &[u8],
    method_bytes: &[u8],
    selection: &SourceSelection,
) -> Result<
    (
        Validator,
        Option<legion_contracts::workflow_board::WholeFileKnowledge>,
    ),
    String,
> {
    let plan: Plan = decode(plan_bytes, &selection.plan_sha256)?;
    let knowledge =
        legion_contracts::workflow_board::exact_whole_file_knowledge(&codec::strict(plan_bytes)?)?;
    let method: Method = decode(method_bytes, &selection.method_sha256)?;
    validate_scope(&plan, &method, selection)?;
    let validator = plan
        .validators
        .into_iter()
        .find(|validator| validator.id == selection.validator_id)
        .ok_or("Missing validator")?;
    validate_configuration(&validator)?;
    if validator.extension_ref != "extension:json-contract"
        || validator.extension_check_id != "json-contract"
        || validator.component_sha256 != super::JSON_CONTRACT_SHA256
        || !codec::id(&validator.id)
        || validator.input_unit_ids
            != knowledge
                .as_ref()
                .map_or_else(Vec::new, |unit| vec![unit.id.clone()])
        || validator.input_files.is_empty()
        || validator.input_files.len() > 8
        || !identities(&validator.input_files)
        || !identities(&validator.acceptance_ids)
        || !validator.acceptance_ids.contains(&selection.criterion_id)
        || validator
            .acceptance_ids
            .iter()
            .any(|id| !plan.acceptance_ids.contains(id))
    {
        return Err("Unsupported exact validator scope".into());
    }
    Ok((validator, knowledge))
}
fn validate_configuration(validator: &Validator) -> Result<(), String> {
    if !codec::bounded(&validator.configuration, 0, &mut (16 * 1024)) {
        return Err("Configuration exceeds the bounded packet contract".into());
    }
    let config: Configuration = serde_json::from_value(validator.configuration.clone())
        .map_err(|_| "Only explicit leaf JSON predicates are supported")?;
    let mut ids = BTreeSet::new();
    if config.assertions.is_empty() || config.assertions.len() > 256 {
        return Err("Bounded explicit assertions required".into());
    }
    for assertion in config.assertions {
        let predicate = assertion.predicate;
        let scalar = matches!(
            predicate.expected,
            Value::Null | Value::Bool(_) | Value::String(_)
        ) || predicate.expected.as_f64().is_some_and(|n| {
            n.is_finite() && (n.fract() != 0.0 || n.abs() <= 9_007_199_254_740_991.0)
        });
        if !codec::id(&assertion.id)
            || !ids.insert(assertion.id)
            || !validator.input_files.contains(&predicate.file)
            || !scalar
            || !matches!(
                predicate.op.as_str(),
                "eq" | "ne" | "lt" | "le" | "gt" | "ge"
            )
            || (!matches!(predicate.op.as_str(), "eq" | "ne") && !predicate.expected.is_number())
            || !valid_pointer(&predicate.pointer)
        {
            return Err("Unsupported predicate or undeclared file identity".into());
        }
    }
    Ok(())
}
fn valid_pointer(pointer: &str) -> bool {
    if pointer.len() > 4096 || (!pointer.is_empty() && !pointer.starts_with('/')) {
        return false;
    }
    let mut bytes = pointer.bytes();
    while let Some(byte) = bytes.next() {
        if byte == b'~' && !matches!(bytes.next(), Some(b'0' | b'1')) {
            return false;
        }
    }
    true
}
fn validate_scope(plan: &Plan, method: &Method, selected: &SourceSelection) -> Result<(), String> {
    let security = &plan.security;
    if plan.schema_version != "legion-cli-assurance-plan/v1"
        || plan.spec_id != selected.spec_id
        || !identities(&plan.acceptance_ids)
        || !identities(&plan.task_ids)
        || !plan.acceptance_ids.contains(&selected.criterion_id)
        || plan.validators.is_empty()
        || plan.validators.len() > 16
        || plan
            .validators
            .iter()
            .filter(|validator| validator.id == selected.validator_id)
            .count()
            != 1
        || plan
            .validators
            .iter()
            .map(|validator| &validator.id)
            .collect::<BTreeSet<_>>()
            .len()
            != plan.validators.len()
        || method.id != selected.method_id
        || method.kind != "assurance"
        || method.validator_id != selected.validator_id
        || method.expected_observation.trim().is_empty()
        || method.expected_observation.len() > 4096
        || security.mode != "adapter-default"
        || !security.sources.is_empty()
        || !security.sinks.is_empty()
        || !security.transformations.is_empty()
        || !security.tasks.is_empty()
        || !security.external_calls.is_empty()
        || plan.knowledge.len() > 1
        || !plan.delivery.artifacts.is_empty()
    {
        return Err("Source requires unsupported semantics or differs from exact selection".into());
    }
    Ok(())
}
impl ValidatedSource {
    pub fn build(self, files: Vec<DeclaredComponentFile>) -> Result<PreparedSource, String> {
        let actual: BTreeSet<_> = files.iter().map(|file| file.path.as_str()).collect();
        let declared: BTreeSet<_> = self
            .validator
            .input_files
            .iter()
            .map(String::as_str)
            .collect();
        if actual != declared || files.len() != declared.len() {
            return Err(
                "Fresh file packet must contain exactly the selected declared paths".into(),
            );
        }
        let input = ComponentInput {
            project_check_id: self.validator.id.clone(),
            acceptance_ids: self.validator.acceptance_ids.clone(),
            configuration: self.validator.configuration.clone(),
            files,
            knowledge: self.knowledge.clone(),
        };
        let packet = codec::packet(input.clone())?;
        Ok(PreparedSource {
            source: self,
            input,
            packet,
        })
    }
}
