use crate::workflow_board_cli_scan::ScannedCliProject;
use legion_contracts::workflow_board::{
    WorkflowBoardCliAdoptionBlocker as Blocker, WorkflowBoardCliImportPreparationReview as Review,
    WorkflowBoardCliNativePreparationProposal as Proposal, WorkflowBoardCliSourceInput as Source,
    WorkflowBoardCliSourceObligation as Obligation, WorkflowBoardCliSourceObligationKind as Kind,
    WorkflowBoardCliSpecObligations as Manifest, WorkflowBoardRequestError as Error,
};
use legion_workflows::sha256_prefixed as hash;
use serde_json::{Value, json};
#[path = "workflow_board_cli_spec_lineage.rs"]
mod lineage;

fn encode(value: &impl serde::Serialize) -> Result<Vec<u8>, Error> {
    serde_json::to_vec(value).map_err(|_| {
        crate::workflow_board_cli_adoption::conflict("Source obligations cannot be encoded")
    })
}
fn blocker(key: &str, code: &str, message: &str) -> Blocker {
    Blocker {
        field: key.into(),
        code: code.into(),
        message: message.into(),
    }
}
struct Builder {
    rows: Vec<Obligation>,
    unavailable: usize,
    omitted: Vec<String>,
}
impl Builder {
    fn add(
        &mut self,
        kind: Kind,
        key: String,
        payload: Value,
        refs: &[Source],
        code: &str,
    ) -> Result<(), Error> {
        let bytes = encode(&payload)?;
        let digest = hash(&bytes);
        if self.rows.len() >= 255 {
            self.omitted.push(digest);
            return Ok(());
        }
        let mut blockers = vec![blocker(
            &key,
            code,
            "Exact source obligation requires explicit native mapping; source authority is unverified",
        )];
        let payload = if bytes.len() <= 16 * 1024 {
            Some(payload)
        } else {
            self.unavailable += 1;
            blockers.push(blocker(&key,"source_payload_unavailable","Source obligation exceeds 16 KiB; inspect its exact source path/digest before mapping"));
            None
        };
        self.rows.push(Obligation {
            kind,
            key,
            digest,
            source_refs: refs.to_vec(),
            payload,
            blockers,
        });
        Ok(())
    }
}

pub(crate) fn build(
    scan: &ScannedCliProject,
    proposal: &Proposal,
    proposal_digest: &str,
) -> Result<Manifest, Error> {
    let review = scan
        .spec_manifest
        .iter()
        .find(|e| e.spec_id == scan.spec_id)
        .and_then(|e| e.preparation_review.as_ref())
        .ok_or_else(|| {
            crate::workflow_board_cli_adoption::conflict("Exact selected preparation is required")
        })?;
    let selected_spec = scan
        .source_spec
        .get("path")
        .and_then(Value::as_str)
        .and_then(|path| {
            scan.source_input_manifest
                .files
                .iter()
                .find(|f| f.path == path)
        })
        .cloned();
    let mut refs = vec![Source {
        path: proposal.source.path.clone(),
        digest: proposal.source.digest.clone(),
    }];
    refs.extend(selected_spec.clone());
    let mut rows = Builder {
        rows: vec![],
        unavailable: 0,
        omitted: vec![],
    };
    add_preparation(&mut rows, review, proposal, &refs)?;
    if proposal.source.predecessor_spec_id.is_some() {
        let (chain, bindings) = lineage::capture(scan);
        let mut lineage_refs = refs.clone();
        for binding in bindings {
            if !lineage_refs.contains(&binding) {
                lineage_refs.push(binding);
            }
        }
        rows.add(
            Kind::AssessmentLineage,
            "assessment/lineage".into(),
            json!(chain),
            &lineage_refs,
            "native_spec_mapping_required",
        )?;
    }
    add_spec(&mut rows, scan, &refs)?;
    add_decisions(&mut rows, review, &refs)?;
    let mut manifest = Manifest {
        schema_version: legion_contracts::workflow_board::WorkflowBoardCliSpecObligationsSchema::V1,
        source_digest: scan.source_digest.clone(),
        proposal_digest: proposal_digest.into(),
        spec_id: scan.spec_id.clone(),
        selected_spec,
        obligations: rows.rows,
        unavailable_count: rows.unavailable,
        digest: String::new(),
    };
    if manifest.selected_spec.is_none() {
        manifest.unavailable_count += 1;
        manifest.obligations.push(Obligation {
            kind: Kind::SourceExtension,
            key: "selectedSpec".into(),
            digest: hash(b"unavailable"),
            source_refs: refs,
            payload: None,
            blockers: vec![blocker(
                "selectedSpec",
                "selected_spec_unavailable",
                "Selected Spec has no exact captured file identity",
            )],
        });
    }
    bound(&mut manifest, rows.omitted)?;
    manifest.digest = hash(&encode(&manifest)?);
    Ok(manifest)
}
fn add_preparation(
    rows: &mut Builder,
    review: &Review,
    proposal: &Proposal,
    refs: &[Source],
) -> Result<(), Error> {
    let source = &review.source_document;
    rows.add(
        Kind::Assessment,
        "assessment".into(),
        source.get("assessment").cloned().unwrap_or(
            serde_json::to_value(&review.assessment).map_err(|_| {
                crate::workflow_board_cli_adoption::conflict("Assessment unavailable")
            })?,
        ),
        refs,
        "native_assessment_required",
    )?;
    for (index, decision) in review.assessment.stage_decisions.iter().enumerate() {
        let value = source
            .pointer(&format!("/assessment/stageDecisions/{index}"))
            .cloned()
            .unwrap_or(serde_json::to_value(decision).map_err(|_| {
                crate::workflow_board_cli_adoption::conflict("Applicability unavailable")
            })?);
        rows.add(
            Kind::Applicability,
            format!("applicability/{}", decision.stage),
            value,
            refs,
            "native_applicability_required",
        )?;
    }
    if let Some(artifacts) = source.get("specArtifacts").and_then(Value::as_array) {
        for (index, artifact) in artifacts.iter().enumerate() {
            let path = artifact
                .get("path")
                .and_then(Value::as_str)
                .unwrap_or("unknown");
            let proposed = proposed_artifact(artifact, proposal);
            rows.add(
                Kind::Artifact,
                format!("specArtifacts/{index}:{path}"),
                json!({"source":artifact,"nativeProposal":proposed}),
                refs,
                "native_artifact_required",
            )?;
            if let Some(inputs) = artifact.get("inputs").and_then(Value::as_array) {
                for (input_index, input) in inputs.iter().enumerate() {
                    rows.add(
                        Kind::KnowledgeInput,
                        format!("specArtifacts/{index}/inputs/{input_index}"),
                        input.clone(),
                        refs,
                        "native_input_trust_required",
                    )?;
                }
            }
        }
    }
    if let Some(knowledge) = source.get("knowledge") {
        rows.add(
            Kind::KnowledgeInput,
            "knowledge".into(),
            knowledge.clone(),
            refs,
            "native_knowledge_trust_required",
        )?;
    }
    if let Some(fields) = source.as_object() {
        for (key, value) in fields.iter().filter(|(k, _)| {
            !matches!(
                k.as_str(),
                "schemaVersion" | "assessment" | "specArtifacts" | "planArtifacts" | "knowledge"
            )
        }) {
            rows.add(
                Kind::SourceExtension,
                format!("preparation/{key}"),
                value.clone(),
                refs,
                "unsupported_source_extension",
            )?;
        }
    }
    Ok(())
}
fn proposed_artifact<'a>(
    source: &Value,
    proposal: &'a Proposal,
) -> Option<&'a legion_contracts::workflow_board::WorkflowBoardPreparationArtifact> {
    let path = source.get("path")?.as_str()?;
    let stage = serde_json::from_value(source.get("stage")?.clone()).ok()?;
    let digest = format!("sha256:{}", source.get("digest")?.as_str()?);
    let mut candidates = proposal
        .spec_preparation_obligations
        .as_ref()?
        .spec_artifacts
        .iter()
        .filter(|a| a.path == path && a.stage == stage && a.digest == digest);
    let candidate = candidates.next()?;
    candidates.next().is_none().then_some(candidate)
}
fn add_spec(rows: &mut Builder, scan: &ScannedCliProject, refs: &[Source]) -> Result<(), Error> {
    let frontmatter = scan.source_spec.get("frontmatter").unwrap_or(&Value::Null);
    if let Some(criteria) = frontmatter.get("acceptance").and_then(Value::as_array) {
        for (index, criterion) in criteria.iter().enumerate() {
            let id = criterion
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("unknown");
            rows.add(
                Kind::Criterion,
                format!("acceptance/{index}:{id}"),
                criterion.clone(),
                refs,
                "native_criterion_applicability_required",
            )?;
        }
    } else {
        rows.add(Kind::Criterion,"acceptance/unavailable".into(),json!({"source":frontmatter.get("acceptance"),"parsedCriteria":scan.acceptance_criteria}),refs,"criterion_source_unavailable")?;
    }
    if let Some(fields) = frontmatter.as_object() {
        for (key, value) in fields.iter().filter(|(k, _)| k.as_str() != "acceptance") {
            rows.add(
                Kind::SourceExtension,
                format!("selectedSpec/{key}"),
                value.clone(),
                refs,
                "native_spec_field_review_required",
            )?;
        }
    }
    Ok(())
}
fn add_decisions(rows: &mut Builder, review: &Review, refs: &[Source]) -> Result<(), Error> {
    let Some(preview) = &review.planning_decision_preview else {
        return rows.add(
            Kind::DecisionUnknown,
            "decisions/unavailable".into(),
            Value::Null,
            refs,
            "structured_decisions_unavailable",
        );
    };
    let mut decision_refs = refs.to_vec();
    decision_refs.extend(preview.sources.iter().map(|s| Source {
        path: s.path.clone(),
        digest: s.digest.clone(),
    }));
    for (role, decisions) in [
        ("selected", &preview.selected_decisions),
        ("canonical", &preview.canonical_decisions),
    ] {
        for (index, decision) in decisions.iter().enumerate() {
            rows.add(
                Kind::Decision,
                format!("decisions/{role}/{index}:{}", decision.id),
                serde_json::to_value(decision).map_err(|_| {
                    crate::workflow_board_cli_adoption::conflict("Decision unavailable")
                })?,
                &decision_refs,
                "native_decision_graph_required",
            )?;
        }
    }
    for (index, source) in preview.sources.iter().enumerate() {
        for (unknown, value) in source.unparsed_decisions.iter().enumerate() {
            rows.add(
                Kind::DecisionUnknown,
                format!("decisions/unknown/{index}/{unknown}"),
                value.clone(),
                &decision_refs,
                "unsupported_source_decision",
            )?;
        }
    }
    rows.add(Kind::DecisionReference,"decisions/references".into(),json!({"unresolvedBlockingIds":preview.unresolved_blocking_ids,"diagnostics":preview.diagnostics,"structurallyValid":preview.structurally_valid}),&decision_refs,"native_decision_references_required")
}
fn bound(manifest: &mut Manifest, mut omitted: Vec<String>) -> Result<(), Error> {
    while manifest.obligations.len() > 255 || encode(manifest)?.len() > 192 * 1024 {
        if let Some(row) = manifest.obligations.pop() {
            if row.payload.is_none() {
                manifest.unavailable_count = manifest.unavailable_count.saturating_sub(1);
            }
            omitted.push(row.digest);
        } else {
            break;
        }
    }
    if !omitted.is_empty() {
        manifest.unavailable_count += omitted.len();
        let payload = json!({"omittedObligationCount":omitted.len(),"omittedDigest":hash(&encode(&omitted)?)});
        manifest.obligations.push(Obligation{kind:Kind::SourceExtension,key:"manifest/unavailable".into(),digest:hash(&encode(&payload)?),source_refs:manifest.selected_spec.clone().into_iter().collect(),payload:Some(payload),blockers:vec![blocker("manifest","source_obligations_unavailable","Manifest exceeds bounded provenance budget; exact source obligations remain unmapped")]});
    }
    if encode(manifest)?.len() > 256 * 1024 {
        return Err(crate::workflow_board_cli_adoption::conflict(
            "Source obligations exceed bounded provenance budget",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn oversized_source_payload_and_manifest_remain_explicitly_unavailable()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut rows = Builder {
            rows: vec![],
            unavailable: 0,
            omitted: vec![],
        };
        let value = json!({"raw":"x".repeat(17*1024)});
        rows.add(
            Kind::SourceExtension,
            "large".into(),
            value.clone(),
            &[],
            "unsupported",
        )?;
        assert!(rows.rows[0].payload.is_none());
        assert_eq!(rows.rows[0].digest, hash(&encode(&value)?));
        assert!(
            rows.rows[0]
                .blockers
                .iter()
                .any(|b| b.code == "source_payload_unavailable")
        );
        for index in 0..300 {
            rows.add(
                Kind::Criterion,
                format!("criterion/{index}"),
                json!({"index":index}),
                &[],
                "mapping_required",
            )?;
        }
        let mut manifest = Manifest {
            schema_version:
                legion_contracts::workflow_board::WorkflowBoardCliSpecObligationsSchema::V1,
            source_digest: hash(b"source"),
            proposal_digest: hash(b"proposal"),
            spec_id: "spec".into(),
            selected_spec: None,
            obligations: rows.rows,
            unavailable_count: rows.unavailable,
            digest: String::new(),
        };
        bound(&mut manifest, rows.omitted)?;
        assert!(manifest.obligations.len() <= 256);
        assert!(encode(&manifest)?.len() <= 256 * 1024);
        assert!(manifest.unavailable_count > 1);
        assert!(
            manifest
                .obligations
                .iter()
                .any(|o| o.key == "manifest/unavailable")
        );
        Ok(())
    }
    #[test]
    fn structured_and_unknown_decisions_keep_prerequisites_and_unresolved_references()
    -> Result<(), Box<dyn std::error::Error>> {
        let review: Review = serde_json::from_value(
            json!({"schemaVersion":"legion-cli-workflow-preparation/v1","assessment":{"schemaVersion":"legion-cli-workflow-assessment/v1","policyVersion":2,"specId":"spec","inputFingerprint":"source","stageDecisions":[],"unresolvedDecisions":["D0"]},"specArtifacts":[],"planArtifacts":[],"planningDecisionPreview":{"authority":"unverifiedSource","structurallyValid":false,"sources":[{"path":"SPEC.md","digest":hash(b"spec"),"role":"selectedSpec","unparsedDecisions":[{"extension":"unknown"}]}],"selectedDecisions":[{"id":"D1","statement":"Choose","status":"proposed","planning":{"id":"D1","name":"Choice","question":"Which","kind":"design","blocking":true,"prerequisiteIds":["D0"],"evidence":[],"options":[]}}],"canonicalDecisions":[],"unresolvedBlockingIds":["D1"],"diagnostics":[{"code":"missing_prerequisite","decisionIds":["D1","D0"],"message":"Unknown prerequisite"}]}}),
        )?;
        let mut rows = Builder {
            rows: vec![],
            unavailable: 0,
            omitted: vec![],
        };
        add_decisions(&mut rows, &review, &[])?;
        assert!(rows.rows.iter().any(|o| {
            o.kind == Kind::Decision
                && o.payload
                    .as_ref()
                    .is_some_and(|p| p.pointer("/planning/prerequisiteIds/0") == Some(&json!("D0")))
        }));
        assert!(rows.rows.iter().any(|o| o.kind == Kind::DecisionUnknown
            && o.payload == Some(json!({"extension":"unknown"}))));
        assert!(rows.rows.iter().any(|o| {
            o.kind == Kind::DecisionReference
                && o.payload
                    .as_ref()
                    .is_some_and(|p| p["unresolvedBlockingIds"] == json!(["D1"]))
        }));
        Ok(())
    }
}
