use serde::{Deserialize, Serialize};

use super::{WorkflowBoardAcEvidenceMapping, WorkflowCardDetail};
use crate::ids::WorkflowCardId;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AcceptanceMethodKind {
    TaskCheck,
    IntegrationCheck,
    Manual,
    External,
    Assurance,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AcceptanceMethodOption {
    pub id: String,
    pub kind: AcceptanceMethodKind,
    pub task_ids: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mapping: Option<WorkflowBoardAcEvidenceMapping>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assurance: Option<AssuranceMethodDefinition>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AssuranceMethodDefinition {
    pub expected_observation: String,
    pub phase: super::WorkflowBoardAcceptancePhase,
    pub boundary: super::WorkflowBoardAcceptanceBoundary,
    pub predicate: AssuranceResultPredicate,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum AssuranceResultPredicate {
    AssuranceResult {
        #[serde(rename = "validatorId")]
        validator_id: String,
        #[serde(rename = "assetEntryId")]
        asset_entry_id: String,
        #[serde(rename = "assetEntryDigest")]
        asset_entry_digest: String,
        #[serde(rename = "bindingDigest")]
        binding_digest: String,
    },
}
impl<'de> Deserialize<'de> for AcceptanceMethodOption {
    fn deserialize<D: serde::Deserializer<'de>>(decoder: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct Raw {
            id: String,
            kind: AcceptanceMethodKind,
            task_ids: Vec<String>,
            #[serde(default, deserialize_with = "present")]
            mapping: Option<WorkflowBoardAcEvidenceMapping>,
            #[serde(default, deserialize_with = "present")]
            assurance: Option<AssuranceMethodDefinition>,
        }
        let raw = Raw::deserialize(decoder)?;
        let valid = if raw.kind == AcceptanceMethodKind::Assurance {
            raw.mapping.is_none() && raw.assurance.is_some()
        } else {
            raw.mapping.is_some() && raw.assurance.is_none()
        };
        if !valid {
            return Err(serde::de::Error::custom(
                "Assurance requires its distinct collector predicate without an operational mapping; other kinds require only their ordinary mapping",
            ));
        }
        Ok(Self {
            id: raw.id,
            kind: raw.kind,
            task_ids: raw.task_ids,
            mapping: raw.mapping,
            assurance: raw.assurance,
        })
    }
}
impl AcceptanceMethodOption {
    pub fn operational_mapping(&self) -> Result<&WorkflowBoardAcEvidenceMapping, &'static str> {
        if self.kind == AcceptanceMethodKind::Assurance || self.assurance.is_some() {
            return Err("Assurance cannot use an ordinary human, external or Check mapping");
        }
        self.mapping
            .as_ref()
            .ok_or("Operational method mapping is unavailable")
    }
}

fn present<'de, D, T>(decoder: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(decoder).map(Some)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AcceptanceMethodCatalogEntry {
    pub criterion_id: String,
    pub methods: Vec<AcceptanceMethodOption>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SelectAcceptanceMethodInput {
    pub command_id: String,
    pub card_id: WorkflowCardId,
    pub expected_revision: u64,
    pub expected_plan_approval_id: String,
    pub catalog_digest: String,
    pub criterion_id: String,
    pub method_id: String,
    pub method_digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcceptanceMethodSelection {
    pub selection_id: String,
    pub criterion_id: String,
    pub method_id: String,
    pub catalog_digest: String,
    pub method_digest: String,
    pub plan_approval_id: String,
    pub card_revision: u64,
    pub selected_by: String,
    pub selected_session: String,
    pub selected_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcceptanceMethodIdentity {
    pub criterion_id: String,
    pub method_id: String,
    pub method_digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcceptanceMethodCatalogIdentity {
    pub catalog_digest: String,
    pub methods: Vec<AcceptanceMethodIdentity>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectAcceptanceMethodResult {
    pub selection: AcceptanceMethodSelection,
    pub card: WorkflowCardDetail,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn assurance_is_disjoint_from_operational_evidence() -> Result<(), Box<dyn std::error::Error>> {
        let raw = json!({"id":"validator","kind":"assurance","taskIds":["task"],"assurance":{
            "expectedObservation":"exact source text","phase":"preDelivery","boundary":"real",
            "predicate":{"kind":"assuranceResult","validatorId":"price","assetEntryId":"json-contract",
            "assetEntryDigest":"digest","bindingDigest":"binding"}}});
        let method: AcceptanceMethodOption = serde_json::from_value(raw.clone())?;
        assert!(method.mapping.is_none());
        assert!(method.operational_mapping().is_err());
        assert_eq!(serde_json::to_value(method)?, raw);
        for field in [json!(null), json!({"criterionId":"AC","method":"external"})] {
            let mut changed = raw.clone();
            changed["mapping"] = field;
            assert!(serde_json::from_value::<AcceptanceMethodOption>(changed).is_err());
        }
        let mut changed = raw;
        changed["kind"] = json!("external");
        assert!(serde_json::from_value::<AcceptanceMethodOption>(changed).is_err());
        let ordinary = json!({"id":"external","kind":"external","taskIds":[],"mapping":{"criterionId":"AC","method":"external","externalRef":"https://example.test/result"}});
        let method: AcceptanceMethodOption = serde_json::from_value(ordinary.clone())?;
        assert!(method.operational_mapping().is_ok());
        assert_eq!(serde_json::to_value(method)?, ordinary);
        Ok(())
    }
}
