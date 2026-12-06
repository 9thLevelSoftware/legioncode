use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum NativeGuard {
    WindowsJobCommitted,
    UnixAddressSpace,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExpectedComponentHost {
    pub host_sha256: String,
    pub host_bytes: u64,
    pub version: String,
    pub abi: String,
    pub target: String,
    pub settings_digest: String,
    pub guard: NativeGuard,
    pub guard_verified: bool,
}
#[derive(Debug, Clone)]
pub struct TrustedComponentAssets {
    pub host_path: PathBuf,
    pub component_path: PathBuf,
    pub component_sha256: String,
    pub identity: ExpectedComponentHost,
}
#[derive(Debug, Clone)]
pub struct DeclaredComponentFile {
    pub path: String,
    pub mode: String,
    pub bytes: Vec<u8>,
}
#[derive(Debug, Clone)]
pub struct ComponentInput {
    pub project_check_id: String,
    pub acceptance_ids: Vec<String>,
    pub configuration: serde_json::Value,
    pub files: Vec<DeclaredComponentFile>,
    pub knowledge: Option<legion_contracts::workflow_board::WholeFileKnowledge>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ComponentStatus {
    Passed,
    Failed,
    Unavailable,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ComponentLifecycle {
    NotStarted,
    Settled,
    Unobserved,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ValidatorStatus {
    Passed,
    Failed,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ObservationStatus {
    Passed,
    Failed,
    Error,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ValidatorOutput {
    pub schema_version: String,
    pub check_id: String,
    pub status: ValidatorStatus,
    pub observations: Vec<ComponentObservation>,
    #[serde(default)]
    pub recommendations: Vec<ComponentRecommendation>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComponentObservation {
    pub id: String,
    pub status: ObservationStatus,
    pub code: String,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub detail: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComponentRecommendation {
    pub title: String,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub priority: Option<String>,
    #[serde(rename = "type")]
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub kind: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub detail: Option<String>,
}
fn present<'de, D, T>(decoder: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::Deserialize<'de>,
{
    T::deserialize(decoder).map(Some)
}
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ComponentCollection {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub knowledge_inputs: Vec<KnowledgeObservation>,
    pub status: ComponentStatus,
    pub lifecycle: ComponentLifecycle,
    pub output: Option<ValidatorOutput>,
    pub packet_digest: Option<String>,
    pub module_sha256: Option<String>,
    pub runtime: Option<ExpectedComponentHost>,
    pub output_digest: Option<String>,
    pub reason: Option<String>,
    pub limitations: String,
}
impl ComponentCollection {
    pub(super) fn unavailable(reason: &str) -> Self {
        Self {
            knowledge_inputs: vec![],
            status: ComponentStatus::Unavailable,
            lifecycle: ComponentLifecycle::NotStarted,
            output: None,
            packet_digest: None,
            module_sha256: None,
            runtime: None,
            output_digest: None,
            reason: Some(reason.into()),
            limitations: super::LIMITATIONS.into(),
        }
    }
}
pub use legion_contracts::workflow_board::WholeFileKnowledgeObservation as KnowledgeObservation;
