use std::collections::BTreeSet;

use legion_contracts::workflow_board::WorkflowBoardRequestError;
use legion_contracts::workflow_board::design::{
    ProductDesignArtifact, ProductDesignArtifactKind, ProductDesignSourceInput,
};
use legion_persistence::product_design_repo::{AcceptedDesignIdentity, get_design};
use legion_persistence::workflow_board_repo::types::CardRow;
use legion_workflows::scrub::scrub_feedback_text;
use legion_workflows::sha256_prefixed;
use rusqlite::Connection;
use serde::Serialize;
use serde_json::Value;

use crate::workflow_board_types::internal;

const MAX_ARTIFACTS: usize = 32;
const MAX_REQUIREMENTS: usize = 64;
const MAX_REFERENCES: usize = 20;
const MAX_CONTEXT_BYTES: usize = 64 * 1024;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct DesignContext {
    #[serde(skip)]
    closure_required: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    dependency_artifact_ids: Vec<String>,
    scope: &'static str,
    source_binding_scope: &'static str,
    source_binding_status: &'static str,
    artifact_digest_scope: &'static str,
    status: &'static str,
    identity_ref: &'static str,
    requirement_count: usize,
    requirement_ids: Vec<String>,
    omitted_requirement_count: usize,
    artifacts: Vec<ArtifactContext>,
    related_artifact_count: usize,
    omitted_artifact_count: usize,
    unresolved_requirement_count: usize,
    unresolved_requirement_ids: Vec<String>,
    omitted_unresolved_requirement_count: usize,
    truncated: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ArtifactContext {
    id: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    depends_on_artifact_ids: Vec<String>,
    artifact_digest: String,
    title: String,
    title_redacted: bool,
    kind: ProductDesignArtifactKind,
    requirement_ids: Vec<String>,
    omitted_requirement_count: usize,
    source_refs: Vec<String>,
    source_inputs: Vec<ProductDesignSourceInput>,
    unresolved_source_reference_digests: Vec<String>,
    unresolved_source_reference_count: usize,
    omitted_source_reference_count: usize,
    omitted_source_input_count: usize,
}

pub(super) fn build(
    conn: &Connection,
    card: &CardRow,
    identity: Option<&AcceptedDesignIdentity>,
    intent: Option<&Value>,
) -> Result<Option<DesignContext>, WorkflowBoardRequestError> {
    let Some(intent) = intent else {
        return Ok(None);
    };
    let requirements: BTreeSet<String> = intent["requirements"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|requirement| requirement["id"].as_str().map(str::to_owned))
        .collect();
    let mut context = base_context(&requirements);
    if requirements.is_empty() {
        context.status = if intent["capabilities"]
            .as_array()
            .is_some_and(|items| !items.is_empty())
        {
            "noRelatedRequirements"
        } else {
            "unresolvedRequirementScope"
        };
    } else if let Some(identity) = identity {
        let design = get_design(conn, &card.project_id)
            .map_err(|error| internal(error.to_string()))?
            .accepted;
        if let Some(design) = design.filter(|design| {
            design.baseline_current
                && design.design_id == identity.design_id
                && design.digest == identity.digest
                && design.baseline_id == identity.baseline_id
                && intent["baselineId"].as_str() == Some(&design.baseline_id)
                && intent["baselineDigest"].as_str() == Some(&design.baseline_digest)
        }) {
            capture_design(
                &mut context,
                &design.content.artifacts,
                &requirements,
                &identity.baseline_id,
            )?;
        } else {
            context.status = "acceptedDesignIdentityUnresolved";
        }
    }
    fit_context(&mut context)?;
    Ok(Some(context))
}

fn base_context(requirements: &BTreeSet<String>) -> DesignContext {
    DesignContext {
        closure_required: false,
        dependency_artifact_ids: Vec::new(),
        scope: "linkedCapabilityRequirements",
        source_binding_scope: "acceptedDesignRevision",
        source_binding_status: "acceptedHistorical",
        artifact_digest_scope: "canonicalAcceptedArtifact",
        status: "noAcceptedDesign",
        identity_ref: "acceptedDesign",
        requirement_count: requirements.len(),
        requirement_ids: bounded_ids(requirements),
        omitted_requirement_count: 0,
        artifacts: Vec::new(),
        related_artifact_count: 0,
        omitted_artifact_count: 0,
        unresolved_requirement_count: requirements.len(),
        unresolved_requirement_ids: bounded_ids(requirements),
        omitted_unresolved_requirement_count: 0,
        truncated: false,
    }
}

fn capture_design(
    context: &mut DesignContext,
    artifacts: &[ProductDesignArtifact],
    requirements: &BTreeSet<String>,
    baseline: &str,
) -> Result<(), WorkflowBoardRequestError> {
    context.status = "captured";
    let related = artifacts
        .iter()
        .filter(|artifact| {
            artifact
                .requirement_ids
                .iter()
                .any(|id| requirements.contains(id))
        })
        .collect::<Vec<_>>();
    let roots = related
        .iter()
        .map(|artifact| artifact.id.clone())
        .collect::<Vec<_>>();
    let selected = legion_contracts::workflow_board::design::design_artifact_dependency_closure(
        artifacts, &roots,
    )
    .map_err(internal)?;
    context.closure_required = related
        .iter()
        .any(|artifact| !artifact.depends_on_artifact_ids.is_empty());
    let related = selected
        .iter()
        .map(|position| &artifacts[*position])
        .collect::<Vec<_>>();
    context.dependency_artifact_ids = related
        .iter()
        .filter(|artifact| !roots.contains(&artifact.id))
        .map(|artifact| artifact.id.clone())
        .collect();
    context.related_artifact_count = related.len();
    if context.closure_required
        && (related.len() > MAX_ARTIFACTS
            || related
                .iter()
                .any(|artifact| artifact.id.len() > 1024 || artifact.title.len() > 1024))
    {
        return Err(internal(
            "Required accepted Design dependency closure cannot fit the frozen packet",
        ));
    }
    let covered = related
        .iter()
        .flat_map(|artifact| &artifact.requirement_ids)
        .filter(|id| requirements.contains(*id))
        .collect::<BTreeSet<_>>();
    let unresolved = requirements
        .iter()
        .filter(|id| !covered.contains(id))
        .cloned()
        .collect();
    context.unresolved_requirement_ids = bounded_ids(&unresolved);
    context.unresolved_requirement_count = unresolved.len();
    for artifact in related.into_iter().take(MAX_ARTIFACTS) {
        if artifact.id.len() <= 1024 && artifact.title.len() <= 1024 {
            context
                .artifacts
                .push(artifact_context(artifact, requirements, baseline)?);
        }
    }
    Ok(())
}

fn bounded_ids(ids: &BTreeSet<String>) -> Vec<String> {
    ids.iter()
        .filter(|id| id.len() <= 1024)
        .take(MAX_REQUIREMENTS)
        .cloned()
        .collect()
}

fn artifact_context(
    artifact: &ProductDesignArtifact,
    requirements: &BTreeSet<String>,
    baseline: &str,
) -> Result<ArtifactContext, WorkflowBoardRequestError> {
    let related = artifact
        .requirement_ids
        .iter()
        .filter(|id| requirements.contains(*id))
        .cloned()
        .collect::<BTreeSet<_>>();
    let requirement_ids = bounded_ids(&related);
    let mut source_refs = Vec::new();
    let mut unresolved = Vec::new();
    let mut unresolved_count = 0;
    for reference in &artifact.source_refs {
        if safe_reference(reference, artifact, requirements, baseline) {
            if source_refs.len() < MAX_REFERENCES {
                source_refs.push(reference.clone());
            }
        } else {
            unresolved_count += 1;
            if unresolved.len() < MAX_REFERENCES {
                unresolved.push(sha256_prefixed(reference.as_bytes()));
            }
        }
    }
    let source_inputs = artifact
        .source_inputs
        .iter()
        .filter(|input| safe_source_input(input))
        .take(MAX_REFERENCES)
        .cloned()
        .collect::<Vec<_>>();
    Ok(ArtifactContext {
        id: artifact.id.clone(),
        depends_on_artifact_ids: artifact.depends_on_artifact_ids.clone(),
        artifact_digest: sha256_prefixed(
            &serde_json::to_vec(artifact).map_err(|error| internal(error.to_string()))?,
        ),
        title: scrub_feedback_text(&artifact.title, &[], 1024).text,
        title_redacted: scrub_feedback_text(&artifact.title, &[], 1024).text != artifact.title,
        kind: artifact.kind.clone(),
        omitted_requirement_count: related.len() - requirement_ids.len(),
        requirement_ids,
        omitted_source_reference_count: artifact.source_refs.len()
            - source_refs.len()
            - unresolved.len(),
        omitted_source_input_count: artifact.source_inputs.len() - source_inputs.len(),
        source_refs,
        source_inputs,
        unresolved_source_reference_digests: unresolved,
        unresolved_source_reference_count: unresolved_count,
    })
}

fn safe_reference(
    reference: &str,
    artifact: &ProductDesignArtifact,
    requirements: &BTreeSet<String>,
    baseline: &str,
) -> bool {
    if reference.len() > 1024 || scrub_feedback_text(reference, &[], 1024).text != reference {
        return false;
    }
    artifact
        .source_inputs
        .iter()
        .any(|input| input.path == reference && safe_source_input(input))
        || ["intent:", "requirement:"].iter().any(|prefix| {
            reference
                .strip_prefix(prefix)
                .is_some_and(|id| requirements.contains(id))
        })
        || ["baseline:", "product:"]
            .iter()
            .any(|prefix| reference.strip_prefix(prefix) == Some(baseline))
}

fn fit_context(context: &mut DesignContext) -> Result<(), WorkflowBoardRequestError> {
    loop {
        context.omitted_requirement_count =
            context.requirement_count - context.requirement_ids.len();
        context.omitted_artifact_count = context.related_artifact_count - context.artifacts.len();
        context.omitted_unresolved_requirement_count =
            context.unresolved_requirement_count - context.unresolved_requirement_ids.len();
        context.truncated = context.omitted_requirement_count > 0
            || context.omitted_artifact_count > 0
            || context.omitted_unresolved_requirement_count > 0
            || context.artifacts.iter().any(|artifact| {
                artifact.omitted_requirement_count > 0
                    || artifact.omitted_source_reference_count > 0
                    || artifact.omitted_source_input_count > 0
            });
        if serde_json::to_vec(context)
            .map_err(|error| internal(error.to_string()))?
            .len()
            <= MAX_CONTEXT_BYTES
        {
            return Ok(());
        }
        if context.closure_required {
            return Err(internal(
                "Required accepted Design dependency closure exceeds the frozen packet byte budget",
            ));
        }
        if context.artifacts.pop().is_some()
            || context.unresolved_requirement_ids.pop().is_some()
            || context.requirement_ids.pop().is_some()
        {
            continue;
        }
        return Err(internal(
            "Accepted Design packet context exceeds its fixed metadata bound",
        ));
    }
}

fn safe_source_input(input: &ProductDesignSourceInput) -> bool {
    input.path.len() <= 1024
        && input
            .digest
            .strip_prefix("sha256:")
            .is_some_and(|hex| hex.len() == 64 && hex.bytes().all(|byte| byte.is_ascii_hexdigit()))
        && crate::workflow_board_fs::validate_artifact_key_strict(&input.path).is_ok()
        && !crate::workflow_board_snapshot::is_board_metadata_relpath(&input.path)
        && scrub_feedback_text(&input.path, &[], 1024).text == input.path
}

#[cfg(test)]
mod tests {
    use super::*;

    fn artifact(id: &str, requirements: Vec<String>) -> ProductDesignArtifact {
        ProductDesignArtifact {
            id: id.into(),
            title: "Reviewed interaction".into(),
            kind: ProductDesignArtifactKind::Document,
            content: "private design narrative must not be copied".into(),
            requirement_ids: requirements,
            source_refs: vec![
                "intent:REQ-A".into(),
                "intent:REQ-UNRELATED".into(),
                "docs/reviewed.md".into(),
                "https://user:secret@private.example/path?token=secret".into(),
            ],
            depends_on_artifact_ids: Vec::new(),
            source_inputs: vec![ProductDesignSourceInput {
                path: "docs/reviewed.md".into(),
                digest: format!("sha256:{}", "a".repeat(64)),
            }],
        }
    }

    #[test]
    fn typed_shared_contract_dependency_is_frozen_once() -> Result<(), WorkflowBoardRequestError> {
        let requirements = BTreeSet::from(["REQ-B".into()]);
        let mut consumer = serde_json::to_value(artifact("consumer", vec!["REQ-B".into()]))
            .map_err(|error| internal(error.to_string()))?;
        consumer["dependsOnArtifactIds"] = serde_json::json!(["authorization"]);
        let consumer: ProductDesignArtifact =
            serde_json::from_value(consumer).map_err(|error| internal(error.to_string()))?;
        let shared = artifact("authorization", vec!["REQ-A".into()]);
        let unrelated = artifact("unrelated", vec!["REQ-C".into()]);
        let expected = sha256_prefixed(
            &serde_json::to_vec(&shared).map_err(|error| internal(error.to_string()))?,
        );
        let mut context = base_context(&requirements);
        capture_design(
            &mut context,
            &[consumer, shared, unrelated],
            &requirements,
            "baseline",
        )?;
        fit_context(&mut context)?;
        assert_eq!(context.artifacts.len(), 2);
        let shared = context
            .artifacts
            .iter()
            .find(|row| row.id == "authorization")
            .ok_or_else(|| internal("missing shared authorization contract"))?;
        assert_eq!(shared.artifact_digest, expected);
        Ok(())
    }

    #[test]
    fn required_dependency_closure_refuses_omission_and_unavailable_targets() {
        let requirements = BTreeSet::from(["REQ-B".into()]);
        let mut consumer = artifact("consumer", vec!["REQ-B".into()]);
        consumer.depends_on_artifact_ids = vec!["missing".into()];
        assert!(
            capture_design(
                &mut base_context(&requirements),
                &[consumer.clone()],
                &requirements,
                "baseline"
            )
            .is_err()
        );
        consumer.depends_on_artifact_ids = vec!["oversized".into()];
        let mut oversized = artifact("oversized", Vec::new());
        oversized.title = "x".repeat(1025);
        assert!(
            capture_design(
                &mut base_context(&requirements),
                &[consumer.clone(), oversized],
                &requirements,
                "baseline"
            )
            .is_err()
        );
        let mut artifacts = vec![consumer];
        artifacts[0].depends_on_artifact_ids =
            (0..32).map(|index| format!("dependency-{index}")).collect();
        artifacts.extend((0..32).map(|index| artifact(&format!("dependency-{index}"), Vec::new())));
        assert!(
            capture_design(
                &mut base_context(&requirements),
                &artifacts,
                &requirements,
                "baseline"
            )
            .is_err()
        );
        let mut consumer = artifact("bounded-consumer", vec!["REQ-B".into()]);
        consumer.depends_on_artifact_ids = (0..24)
            .map(|index| format!("shared-{index}-{}", "x".repeat(900)))
            .collect();
        let mut artifacts = consumer
            .depends_on_artifact_ids
            .iter()
            .map(|id| {
                let mut shared = artifact(id, Vec::new());
                shared.title = id.clone();
                shared
            })
            .collect::<Vec<_>>();
        artifacts.insert(0, consumer);
        let mut context = base_context(&requirements);
        capture_design(&mut context, &artifacts, &requirements, "baseline")
            .expect("bounded artifact count");
        assert!(fit_context(&mut context).is_err());
    }

    #[test]
    fn related_design_packet_scopes_artifacts_and_retains_reviewed_source_bindings()
    -> Result<(), WorkflowBoardRequestError> {
        let requirements = BTreeSet::from(["REQ-A".into(), "REQ-MISSING".into()]);
        let related = artifact("related", vec!["REQ-A".into(), "REQ-UNRELATED".into()]);
        let unrelated = artifact("unrelated-hidden-marker", vec!["REQ-UNRELATED".into()]);
        let expected = sha256_prefixed(
            &serde_json::to_vec(&related).map_err(|error| internal(error.to_string()))?,
        );
        let mut context = base_context(&requirements);
        capture_design(
            &mut context,
            &[related, unrelated],
            &requirements,
            "baseline",
        )?;
        fit_context(&mut context)?;
        let value = serde_json::to_value(&context).map_err(|error| internal(error.to_string()))?;
        assert_eq!(context.artifacts.len(), 1);
        assert_eq!(context.artifacts[0].artifact_digest, expected);
        assert_eq!(context.artifacts[0].requirement_ids, ["REQ-A"]);
        assert_eq!(
            context.artifacts[0].source_inputs[0].digest,
            format!("sha256:{}", "a".repeat(64))
        );
        assert_eq!(
            context.artifacts[0].source_refs,
            ["intent:REQ-A", "docs/reviewed.md"]
        );
        assert_eq!(context.artifacts[0].unresolved_source_reference_count, 2);
        assert_eq!(context.unresolved_requirement_ids, ["REQ-MISSING"]);
        assert_eq!(context.source_binding_scope, "acceptedDesignRevision");
        assert!(!value.to_string().contains("private design narrative"));
        assert!(!value.to_string().contains("unrelated-hidden-marker"));
        assert!(!value.to_string().contains("REQ-UNRELATED"));
        assert!(!value.to_string().contains("token=secret"));
        Ok(())
    }

    #[test]
    fn related_design_packet_bounds_total_context_and_discloses_omissions()
    -> Result<(), WorkflowBoardRequestError> {
        let requirements = (0..130)
            .map(|index| format!("REQ-{index:03}"))
            .collect::<BTreeSet<_>>();
        let inputs = (0..20)
            .map(|index| ProductDesignSourceInput {
                path: format!("docs/{index}/{}.md", "a".repeat(900)),
                digest: format!("sha256:{}", "a".repeat(64)),
            })
            .collect::<Vec<_>>();
        let artifacts = (0..40)
            .map(|index| {
                let mut artifact = artifact(
                    &format!("artifact-{index:02}"),
                    requirements.iter().cloned().collect(),
                );
                artifact.source_inputs = inputs.clone();
                artifact.source_refs = inputs.iter().map(|input| input.path.clone()).collect();
                artifact
            })
            .collect::<Vec<_>>();
        let mut context = base_context(&requirements);
        capture_design(&mut context, &artifacts, &requirements, "baseline")?;
        fit_context(&mut context)?;
        assert!(
            serde_json::to_vec(&context)
                .map_err(|error| internal(error.to_string()))?
                .len()
                <= MAX_CONTEXT_BYTES
        );
        assert_eq!(context.related_artifact_count, 40);
        assert_eq!(context.omitted_artifact_count, 40 - context.artifacts.len());
        assert_eq!(
            context.omitted_requirement_count,
            130 - context.requirement_ids.len()
        );
        assert!(context.truncated);
        Ok(())
    }
}

pub(super) fn current_identity(
    conn: &Connection,
    project: &str,
    governed: bool,
) -> Result<Option<AcceptedDesignIdentity>, WorkflowBoardRequestError> {
    if !governed {
        return Ok(None);
    }
    legion_persistence::product_design_repo::get_current_accepted_design_identity(conn, project)
        .map_err(|error| internal(error.to_string()))
}
