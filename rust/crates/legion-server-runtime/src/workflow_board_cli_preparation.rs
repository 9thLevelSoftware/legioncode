//! Read-only integrity diagnostics for preserved policy-2 preparation.
use legion_contracts::workflow_board::{
    WorkflowBoardCliImportPreparationArtifact as Artifact,
    WorkflowBoardCliImportPreparationReview as Review, is_valid_input_path,
};
use legion_workflows::sha256_prefixed;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Read;
use std::path::Path;
const STAGES: [&str; 8] = [
    "context",
    "requirements",
    "user-experience",
    "functional-design",
    "architecture",
    "nfr-design",
    "infrastructure-design",
    "delivery-handoff",
];
#[cfg(test)]
#[path = "workflow_board_preparation_knowledge_capture_tests.rs"]
mod knowledge_capture_tests;
#[derive(Default)]
struct Diagnostics(Vec<String>);
impl Diagnostics {
    fn add(&mut self, field: &str, code: &str, message: impl std::fmt::Display) {
        if self.0.len() < 64 {
            self.0.push(format!("{field}: [{code}] {message}"));
        } else if self.0.len() == 64 {
            self.0
                .push("additional preparation diagnostics omitted after 64 items".into());
        }
    }
}
struct Located<'a> {
    artifact: &'a Artifact,
    field: String,
}
pub(crate) fn inspect_preparation(
    root: &Path,
    cli: &str,
    source: &str,
    review: &Review,
    digest_parts: &mut Vec<(String, Vec<u8>)>,
) -> Option<String> {
    let mut diagnostics = Diagnostics::default();
    let artifacts: Vec<_> = review
        .spec_artifacts
        .iter()
        .enumerate()
        .map(|(i, a)| Located {
            artifact: a,
            field: format!("specArtifacts[{i}]"),
        })
        .chain(
            review
                .plan_artifacts
                .iter()
                .enumerate()
                .map(|(i, a)| Located {
                    artifact: a,
                    field: format!("planArtifacts[{i}]"),
                }),
        )
        .collect();
    if artifacts.len() > 128
        || artifacts
            .iter()
            .map(|a| a.artifact.inputs.len())
            .sum::<usize>()
            > 512
        || review.assessment.stage_decisions.len() > 64
    {
        diagnostics.add("assessment","inspection_limit","Preparation exceeds 128 artifacts, 512 inputs or 64 stage decisions; reduce the record before inspection");
    } else {
        inspect_artifact_graph(cli, review, &artifacts, &mut diagnostics);
        inspect_applicability(cli, review, &artifacts, &mut diagnostics);
        inspect_freshness(root, review, &artifacts, digest_parts, &mut diagnostics);
        inspect_input_fingerprint(review, &mut diagnostics);
    }
    if diagnostics.0.is_empty() {
        None
    } else {
        Some(
            diagnostics
                .0
                .into_iter()
                .map(|message| format!("{source}#{message}"))
                .collect::<Vec<_>>()
                .join("\n"),
        )
    }
}
fn inspect_input_fingerprint(review: &Review, d: &mut Diagnostics) {
    let inputs = review
        .spec_artifacts
        .iter()
        .flat_map(|artifact| artifact.inputs.iter())
        .map(|input| (input.path.as_str(), input.digest.as_str()));
    match legion_contracts::workflow_board::preparation_input_fingerprint(inputs) {
        Ok(expected) if expected == review.assessment.input_fingerprint => {}
        Ok(_) => d.add(
            "assessment.inputFingerprint",
            "input_identity",
            "Preparation input fingerprint does not match its captured inputs",
        ),
        Err(error) => d.add(
            "assessment.inputFingerprint",
            "unsupported_input_collation",
            error,
        ),
    }
}
fn key(path: &str) -> String {
    path.split('/')
        .map(|part| part.trim_end_matches(['.', ' ']).to_ascii_lowercase())
        .collect::<Vec<_>>()
        .join("/")
}
pub(crate) fn safe_path(path: &str) -> bool {
    is_valid_input_path(path)
        && path == path.trim()
        && !path.contains(['*', '?', '[', ']'])
        && path.split('/').all(|part| {
            let lower = part.to_ascii_lowercase();
            part == part.trim_end_matches(['.', ' '])
                && ![
                    "node_modules",
                    ".venv",
                    "venv",
                    "vendor",
                    "target",
                    ".ssh",
                    ".aws",
                    ".azure",
                    ".gcloud",
                ]
                .contains(&lower.as_str())
                && !part.split_once('~').is_some_and(|(stem, tail)| {
                    stem.len() <= 6 && !tail.is_empty() && tail.bytes().all(|b| b.is_ascii_digit())
                })
        })
}
fn valid_digest(digest: &str) -> bool {
    digest.len() == 64
        && digest
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn inspect_artifact_graph(
    cli: &str,
    review: &Review,
    artifacts: &[Located<'_>],
    d: &mut Diagnostics,
) {
    let mut paths = BTreeMap::new();
    let mut stages = BTreeMap::new();
    let mut inputs = BTreeMap::new();
    for (index, located) in artifacts.iter().enumerate() {
        let a = located.artifact;
        let field = &located.field;
        if !STAGES.contains(&a.stage.as_str()) {
            d.add(&format!("{field}.stage"), "unknown_stage", &a.stage);
        }
        if let Some(previous) = stages.insert(a.stage.as_str(), index) {
            d.add(
                &format!("{field}.stage"),
                "duplicate_stage",
                format!(
                    "Stage {} also occurs at {}",
                    a.stage, artifacts[previous].field
                ),
            );
        }
        let governing = ["context", "requirements"].contains(&a.stage.as_str());
        if field.starts_with("specArtifacts") != governing {
            d.add(field,"wrong_gate","Context and requirements belong to specArtifacts; downstream design belongs to planArtifacts");
        }
        let base = if governing {
            format!("{cli}/specs/{}/preparation/", review.assessment.spec_id)
        } else {
            format!("{cli}/plans/{}/", review.assessment.spec_id)
        };
        if !safe_path(&a.path) || !key(&a.path).starts_with(&key(&base)) {
            d.add(
                &format!("{field}.path"),
                "cross_spec_artifact",
                format!("Artifact must remain under {base}"),
            );
        }
        if let Some(previous) = paths.insert(key(&a.path), index) {
            d.add(
                &format!("{field}.path"),
                "duplicate_artifact_path",
                format!(
                    "Artifact path also belongs to {}",
                    artifacts[previous].field
                ),
            );
        }
        for (i, input) in a.inputs.iter().enumerate() {
            let at = format!("{field}.inputs[{i}]");
            let normalized = key(&input.path);
            if !safe_path(&input.path) {
                d.add(&at, "unsafe_input", &input.path);
            }
            if normalized.starts_with(&format!("{}/specs/", key(cli)))
                && normalized.ends_with("/spec.md")
            {
                d.add(&at,"authority_input","SPEC.md is separately approval-bound and cannot be a byte-bound preparation input");
            }
            if let Some(old) = inputs.insert(normalized, input.digest.as_str())
                && old != input.digest
            {
                d.add(
                    &at,
                    "conflicting_digest",
                    format!("Conflicting declared input digests for {}", input.path),
                );
            }
        }
    }
    let mut edges = vec![Vec::new(); artifacts.len()];
    for (index, located) in artifacts.iter().enumerate() {
        for (i, input) in located.artifact.inputs.iter().enumerate() {
            let field = format!("{}.inputs[{i}]", located.field);
            if key(&input.path) == key(&located.artifact.path) {
                d.add(
                    &field,
                    "self_dependency",
                    format!("Artifact cannot consume itself: {}", input.path),
                );
            } else if let Some(&producer) = paths.get(&key(&input.path)) {
                if artifacts[producer].artifact.digest != input.digest {
                    d.add(
                        &field,
                        "stale_dependency",
                        format!(
                            "Input does not match declared artifact {}",
                            artifacts[producer].field
                        ),
                    );
                }
                edges[index].push((producer, field));
            }
        }
    }
    let mut colors = vec![0_u8; artifacts.len()];
    for i in 0..artifacts.len() {
        visit(i, &edges, &mut colors, d);
    }
}
fn visit(index: usize, edges: &[Vec<(usize, String)>], states: &mut [u8], d: &mut Diagnostics) {
    if states[index] != 0 {
        return;
    }
    states[index] = 1;
    for (next, field) in &edges[index] {
        if states[*next] == 1 {
            d.add(
                field,
                "dependency_cycle",
                "Preparation artifact dependencies contain a cycle",
            );
        } else {
            visit(*next, edges, states, d);
        }
    }
    states[index] = 2;
}
fn inspect_applicability(
    cli: &str,
    review: &Review,
    artifacts: &[Located<'_>],
    d: &mut Diagnostics,
) {
    let mut bound: BTreeSet<String> = artifacts
        .iter()
        .flat_map(|a| {
            std::iter::once(key(&a.artifact.path))
                .chain(a.artifact.inputs.iter().map(|input| key(&input.path)))
        })
        .collect();
    if let Some(knowledge) = review
        .source_document
        .get("knowledge")
        .and_then(serde_json::Value::as_array)
    {
        for input in knowledge {
            if let Some(path) = input.get("path").and_then(serde_json::Value::as_str) {
                bound.insert(key(path));
            }
        }
    }
    let decisions = inspect_decisions(cli, review, &bound, d);
    for stage in STAGES {
        let Some(decision) = decisions.get(stage) else {
            d.add(
                "assessment.stageDecisions",
                "missing_applicability",
                format!("Assess {stage}"),
            );
            continue;
        };
        let producer = artifacts.iter().find(|a| a.artifact.stage == stage);
        if ["context", "requirements"].contains(&stage) && decision.decision != "required" {
            d.add(
                "assessment.stageDecisions",
                "mandatory_stage",
                format!("{stage} cannot be not_applicable"),
            );
        }
        if decision.decision == "not_applicable" && producer.is_some() {
            d.add(
                "assessment.stageDecisions",
                "contradictory_applicability",
                format!("{stage} is not_applicable but supplies an artifact"),
            );
        }
        if decision.decision == "required" && producer.is_none() {
            d.add(
                "assessment.stageDecisions",
                "missing_artifact",
                format!("Required {stage} has no artifact"),
            );
        }
        if !["context", "requirements"].contains(&stage)
            && let Some(located) = producer
        {
            for governing in &review.spec_artifacts {
                if !located.artifact.inputs.iter().any(|input| {
                    key(&input.path) == key(&governing.path) && input.digest == governing.digest
                }) {
                    d.add(
                        &format!("{}.inputs", located.field),
                        "missing_current_spec_input",
                        format!(
                            "{} must consume current {} artifact {} at its declared digest",
                            stage, governing.stage, governing.path
                        ),
                    );
                }
            }
        }
    }
}
fn inspect_decisions<'a>(
    cli: &str,
    review: &'a Review,
    bound: &BTreeSet<String>,
    d: &mut Diagnostics,
) -> BTreeMap<&'a str, &'a legion_contracts::workflow_board::WorkflowBoardCliImportPreparationStage>
{
    let mut decisions = BTreeMap::new();
    for (i, decision) in review.assessment.stage_decisions.iter().enumerate() {
        let field = format!("assessment.stageDecisions[{i}]");
        if decisions
            .insert(decision.stage.as_str(), decision)
            .is_some()
        {
            d.add(&field, "duplicate_stage_decision", &decision.stage);
        }
        if !STAGES.contains(&decision.stage.as_str())
            || !["required", "not_applicable"].contains(&decision.decision.as_str())
        {
            d.add(
                &field,
                "invalid_applicability",
                "Unknown stage or applicability disposition",
            );
        }
        if decision.rationale.trim().is_empty() || decision.evidence_refs.is_empty() {
            d.add(
                &field,
                "ungrounded_applicability",
                "Applicability needs a rationale and bound evidence or a labeled assumption",
            );
        }
        for (j, reference) in decision.evidence_refs.iter().enumerate() {
            let at = format!("{field}.evidenceRefs[{j}]");
            let reference = reference.trim();
            if reference
                .get(..11)
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case("assumption:"))
                && !reference[11..].trim().is_empty()
            {
                continue;
            }
            let path = reference.split('#').next().unwrap_or("");
            if key(path) == "spec.md"
                || key(path)
                    == key(&format!(
                        "{cli}/specs/{}/SPEC.md",
                        review.assessment.spec_id
                    ))
            {
                continue;
            }
            if !safe_path(path) || !bound.contains(&key(path)) {
                d.add(
                    &at,
                    "unbound_evidence",
                    format!("Bind evidence {reference} or label it as an assumption"),
                );
            }
        }
    }
    decisions
}

struct Observations<'a> {
    root: &'a Path,
    remaining: u64,
    cache: BTreeMap<String, Result<String, String>>,
    parts: &'a mut Vec<(String, Vec<u8>)>,
    forbidden_knowledge: BTreeSet<String>,
}
impl Observations<'_> {
    fn verify(&mut self, path: &str, expected: &str, field: &str, kind: &str, d: &mut Diagnostics) {
        if self.forbidden_knowledge.contains(&key(path)) || !safe_path(path) {
            d.add(field, "unsafe_input", path);
            return;
        }
        if !valid_digest(expected) {
            d.add(
                field,
                "invalid_digest",
                "Source digest must be 64 lowercase hexadecimal characters",
            );
            return;
        }
        let normalized = key(path);
        if !self.cache.contains_key(&normalized) {
            let observed = if self.cache.len() >= 128 {
                Err("Preparation references more than 128 distinct files".into())
            } else {
                read_observed(self.root, path, &mut self.remaining, self.parts)
            };
            self.parts.push((
                format!("preparation-observation:{normalized}"),
                format!("{observed:?}").into_bytes(),
            ));
            self.cache.insert(normalized.clone(), observed);
        }
        match &self.cache[&normalized] {
            Ok(observed) if observed != expected => {
                d.add(field, kind, format!("Referenced file changed: {path}"));
            }
            Err(error) => d.add(
                field,
                "missing_input",
                format!("Cannot inspect {path}: {error}"),
            ),
            _ => {}
        }
    }
}
fn inspect_freshness(
    root: &Path,
    review: &Review,
    artifacts: &[Located<'_>],
    parts: &mut Vec<(String, Vec<u8>)>,
    d: &mut Diagnostics,
) {
    let mut observed = Observations {
        root,
        remaining: 16 * 1024 * 1024,
        cache: BTreeMap::new(),
        parts,
        forbidden_knowledge: review
            .source_document
            .get("knowledge")
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|source| source["path"].as_str())
            .filter(|path| {
                !legion_contracts::workflow_board::is_valid_preparation_knowledge_path(path)
            })
            .map(key)
            .collect(),
    };
    for a in artifacts {
        observed.verify(
            &a.artifact.path,
            &a.artifact.digest,
            &format!("{}.digest", a.field),
            "stale_artifact",
            d,
        );
        for (i, input) in a.artifact.inputs.iter().enumerate() {
            observed.verify(
                &input.path,
                &input.digest,
                &format!("{}.inputs[{i}]", a.field),
                "stale_input",
                d,
            );
        }
    }
    if let Some(knowledge) = review
        .source_document
        .get("knowledge")
        .and_then(serde_json::Value::as_array)
    {
        if knowledge.len() > 128 {
            d.add(
                "knowledge",
                "inspection_limit",
                "At most 128 knowledge inputs can be inspected",
            );
            return;
        }
        for (i, input) in knowledge.iter().enumerate() {
            let field = format!("knowledge[{i}]");
            match (
                input.get("path").and_then(serde_json::Value::as_str),
                input.get("digest").and_then(serde_json::Value::as_str),
            ) {
                (Some(path), Some(digest)) => {
                    observed.verify(path, digest, &field, "stale_input", d);
                    if crate::workflow_board_preparation::knowledge::is_wiki(path)
                        && !observed.parts.iter().any(|(captured, bytes)| {
                            captured == path
                                && crate::workflow_board_preparation::knowledge::validate_reviewed(
                                    bytes,
                                )
                                .is_ok()
                        })
                    {
                        d.add(&field,"unreviewed_knowledge","Wiki knowledge lacks valid reviewed provenance on its exact captured bytes");
                    }
                }
                _ => d.add(
                    &field,
                    "invalid_input",
                    "Knowledge requires an exact path/digest pair",
                ),
            }
        }
    }
}
pub(crate) fn read_observed(
    root: &Path,
    path: &str,
    remaining: &mut u64,
    parts: &mut Vec<(String, Vec<u8>)>,
) -> Result<String, String> {
    let mut full = root.to_path_buf();
    for segment in path.split('/') {
        full.push(segment);
        let metadata = fs::symlink_metadata(&full)
            .map_err(|error| format!("unavailable ({:?})", error.kind()))?;
        if crate::workflow_board_fs::is_symlink_or_reparse_point(&metadata) {
            return Err("linked inputs are not inspected".into());
        }
    }
    let metadata = fs::metadata(&full).map_err(|_| "metadata unavailable")?;
    if !metadata.is_file() || metadata.len() > 4 * 1024 * 1024 || metadata.len() > *remaining {
        return Err("not a regular bounded input (4 MiB/file, 16 MiB total)".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if metadata.nlink() != 1 {
            return Err("aliased inputs are not inspected".into());
        }
    }
    let mut bytes = Vec::new();
    fs::File::open(&full)
        .and_then(|file| {
            file.take((4 * 1024 * 1024 + 1).min(*remaining + 1))
                .read_to_end(&mut bytes)
        })
        .map_err(|_| "read unavailable")?;
    if bytes.len() as u64 > 4 * 1024 * 1024 || bytes.len() as u64 > *remaining {
        return Err("input grew beyond inspection budget".into());
    }
    *remaining -= bytes.len() as u64;
    let digest = sha256_prefixed(&bytes)
        .trim_start_matches("sha256:")
        .to_owned();
    parts.push((path.into(), bytes));
    Ok(digest)
}
