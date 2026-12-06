use super::{Draft, Kind, Manifest, Plan, Result, blocked, decode, field, json, keys, row};
use legion_contracts::workflow_board::WorkflowBoardPreparationArtifact as Artifact;
use std::collections::BTreeSet;
pub(super) fn validate(
    plan: &Plan,
    draft: &Draft,
    manifest: &Manifest,
    covered: &mut BTreeSet<String>,
) -> Result<()> {
    let spec = draft
        .spec_obligations
        .as_ref()
        .ok_or_else(|| blocked("Governed Spec artifacts unavailable"))?;
    let mut producers: Vec<Artifact> = spec
        .obligations
        .iter()
        .filter(|row| {
            row.kind
                == legion_contracts::workflow_board::WorkflowBoardCliSourceObligationKind::Artifact
        })
        .map(|row| {
            decode(
                &row.payload
                    .as_ref()
                    .ok_or_else(|| blocked("Spec artifact unavailable"))?["nativeProposal"],
            )
        })
        .collect::<Result<_>>()?;
    let knowledge = declared_knowledge(spec)?;
    let native = plan.preparation_artifacts.as_deref().unwrap_or_default();
    producers.extend_from_slice(native);
    let source: Vec<_> = manifest
        .obligations
        .iter()
        .filter(|row| row.kind == Kind::Artifact)
        .collect();
    if source.len() != native.len() || source.is_empty() {
        return Err(blocked("Exact source Plan artifact coverage unavailable"));
    }
    let mut ids = BTreeSet::new();
    for obligation in source {
        let payload = obligation
            .payload
            .as_ref()
            .ok_or_else(|| blocked("Plan artifact source unavailable"))?;
        keys(payload, &["source", "nativeProposals"])?;
        let raw = &payload["source"];
        keys(
            raw,
            &["stage", "path", "digest", "inputs", "fields", "version"],
        )?;
        let proposals: Vec<Artifact> = decode(&payload["nativeProposals"])?;
        if proposals.len() != 1 {
            return Err(blocked("Plan artifact proposal identity is ambiguous"));
        }
        let current = native
            .iter()
            .find(|artifact| artifact.id == proposals[0].id)
            .ok_or_else(|| blocked("Native Plan artifact unavailable"))?;
        if !ids.insert(&current.id)
            || current != &proposals[0]
            || current.version != 1
            || current.stage.is_spec()
            || raw["path"] != current.path
            || raw["stage"] != json!(current.stage)
            || raw["digest"]
                .as_str()
                .map(|value| format!("sha256:{value}"))
                != Some(current.digest.clone())
            || raw["fields"] != json!(current.fields)
            || raw
                .get("version")
                .is_some_and(|value| value != &json!(current.version))
        {
            return Err(blocked(
                "Native Plan artifact version, stage, content or fields differ",
            ));
        }
        inputs(
            raw,
            current,
            &producers,
            &knowledge,
            &obligation.key,
            manifest,
            covered,
        )?;
        for name in ["version", "inputs"] {
            let key = format!("{}/{name}", obligation.key);
            if row(manifest, &key)? != &field(raw.get(name)) {
                return Err(blocked("Artifact version/input absence differs"));
            }
            covered.insert(key);
        }
        covered.insert(obligation.key.clone());
    }

    Ok(())
}

fn declared_knowledge(
    spec: &legion_contracts::workflow_board::WorkflowBoardCliSpecObligations,
) -> Result<Vec<serde_json::Value>> {
    let sources: Vec<serde_json::Value> = spec
        .obligations
        .iter()
        .find(|row| row.key == "knowledge")
        .and_then(|row| row.payload.as_ref())
        .and_then(serde_json::Value::as_array)
        .cloned()
        .unwrap_or_default();
    if sources.iter().any(|source| {
        source["path"].as_str().is_none_or(|path| {
            !legion_contracts::workflow_board::is_valid_preparation_knowledge_path(path)
        })
    }) {
        return Err(blocked(
            "Preparation knowledge violates the source read policy",
        ));
    }
    Ok(sources)
}

fn inputs(
    raw: &serde_json::Value,
    current: &Artifact,
    producers: &[Artifact],
    knowledge: &[serde_json::Value],
    artifact_key: &str,
    manifest: &Manifest,
    covered: &mut BTreeSet<String>,
) -> Result<()> {
    let inputs = raw["inputs"]
        .as_array()
        .ok_or_else(|| blocked("Plan artifact inputs unavailable"))?;
    if inputs.len() != current.inputs.len() {
        return Err(blocked("Plan input coverage differs"));
    }
    for (index, (raw, input)) in inputs.iter().zip(&current.inputs).enumerate() {
        keys(raw, &["path", "digest"])?;
        let governed = if let Some(producer) = &input.producer {
            producers
                .iter()
                .filter(|artifact| {
                    artifact.id == producer.artifact_id
                        && artifact.version == producer.version
                        && artifact.path == input.path
                        && artifact.digest == input.digest
                })
                .count()
                == 1
        } else {
            knowledge.contains(raw)
                && !producers
                    .iter()
                    .any(|artifact| artifact.path.eq_ignore_ascii_case(&input.path))
        };
        if raw["path"] != input.path
            || raw["digest"]
                .as_str()
                .map(|value| format!("sha256:{value}"))
                != Some(input.digest.clone())
            || !governed
        {
            return Err(blocked("Plan input producer subject differs"));
        }
        let key = format!("{artifact_key}/inputs/{index}");
        if row(manifest, &key)? != raw {
            return Err(blocked("Plan input source coverage differs"));
        }
        covered.insert(key);
    }
    Ok(())
}
