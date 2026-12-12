#[path = "portability_records.rs"]
mod records;
use records::read_baseline;

use std::collections::{BTreeMap, BTreeSet};

use legion_contracts::workflow_board::product::{ProductTargetContent, ProductTargetSnapshot};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use super::manifest::{
    MANIFEST_SCHEMA_VERSION, PreparedManifest, append_member, canonical_digest, prepare_manifest,
    store_manifest, validate_submission,
};
use super::{ProductTargetError, Result, State, WriteTx, read_snapshot, require_text, state};
use crate::product_release_repo::portability::PortableReleaseEvidence;

const BUNDLE_VERSION: u32 = 1;
#[path = "acceptance_history.rs"]
pub(super) mod acceptance_history;
#[path = "cli_adoption_history.rs"]
pub(super) mod cli_adoption_history;
#[path = "decision_provenance.rs"]
pub(super) mod decision_provenance;

/// Versioned portable product intent. The checksum covers the complete payload and version.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductIntentBundle {
    schema_version: u32,
    checksum: String,
    intent: PortableIntent,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PortableIntent {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cli_adoption_history: Option<cli_adoption_history::Manifest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    acceptance_history: Option<acceptance_history::Manifest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    decision_provenance:
        Option<legion_contracts::workflow_board::product::ProductDecisionProvenance>,
    source_project_id: String,
    accepted_baseline_id: Option<String>,
    accepted_history: Vec<PortableBaseline>,
    draft: Option<PortableBaseline>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    design: Option<crate::product_design_repo::portability::PortableDesign>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    release_evidence: Option<crate::product_release_repo::portability::PortableReleaseEvidence>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PortableBaseline {
    baseline_id: String,
    parent_baseline_id: Option<String>,
    schema_version: i64,
    digest: String,
    header_json: String,
    members: Vec<PortableMember>,
    created_by: String,
    created_at: String,
    source_project_id: String,
    submission: Option<HistoricalDecision>,
    acceptance: Option<HistoricalDecision>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PortableMember {
    kind: String,
    member_id: String,
    digest: String,
    content_json: String,
    created_by: String,
    created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct HistoricalDecision {
    actor_id: String,
    session_id: String,
    command_id: String,
    recorded_at: String,
    source_project_id: String,
    accepted_digest: Option<String>,
}

/// Exports exact intent, accepted ancestry, and historical attribution from a consistent read.
pub fn export_product_intent(
    conn: &Connection,
    source_project_id: &str,
) -> Result<Option<ProductIntentBundle>> {
    require_text("source project ID", source_project_id)?;
    if !conn.is_autocommit() {
        return read_bundle(conn, source_project_id);
    }
    let tx = conn.unchecked_transaction()?;
    let bundle = read_bundle(&tx, source_project_id)?;
    tx.commit()?;
    Ok(bundle)
}

fn read_bundle(conn: &Connection, project_id: &str) -> Result<Option<ProductIntentBundle>> {
    let State {
        accepted, draft, ..
    } = state(conn, project_id)?;
    if accepted.is_none() && draft.is_none() {
        return Ok(None);
    }
    let mut parent = accepted.clone();
    let mut visited = BTreeSet::new();
    let mut accepted_history = Vec::new();
    while let Some(id) = parent.take() {
        if !visited.insert(id.clone()) {
            return Err(invalid("accepted baseline ancestry contains a cycle"));
        }
        let baseline = read_baseline(conn, project_id, id)?;
        parent.clone_from(&baseline.parent_baseline_id);
        accepted_history.push(baseline);
    }
    accepted_history.reverse();
    let draft = draft
        .map(|id| read_baseline(conn, project_id, id))
        .transpose()?;
    let mut intent = PortableIntent {
        cli_adoption_history: None,
        acceptance_history: None,
        decision_provenance: None,
        source_project_id: project_id.to_owned(),
        accepted_baseline_id: accepted,
        accepted_history,
        draft,
        design: crate::product_design_repo::portability::export(conn, project_id)?,
        release_evidence: crate::product_release_repo::portability::export(conn, project_id)?,
    };
    intent.decision_provenance = decision_provenance::export(conn, project_id, &intent)?;
    intent.acceptance_history = acceptance_history::export(conn, project_id, &intent)?;
    intent.cli_adoption_history = cli_adoption_history::export(conn, project_id)?;
    validate_intent(&intent)?;
    let cli_version = intent
        .cli_adoption_history
        .as_ref()
        .map(cli_adoption_history::portable_version)
        .transpose()?;
    let schema_version = if intent
        .decision_provenance
        .as_ref()
        .is_some_and(|value| value.settled_revisions.is_some())
    {
        15
    } else if let Some(version) = cli_version.filter(|version| *version >= 10) {
        version
    } else if intent
        .release_evidence
        .as_ref()
        .is_some_and(PortableReleaseEvidence::has_integration_ref_history)
    {
        9
    } else if let Some(history) = &intent.cli_adoption_history {
        cli_adoption_history::portable_version(history)?
    } else if intent.acceptance_history.is_some() {
        5
    } else if intent.decision_provenance.is_some() {
        4
    } else if intent.release_evidence.is_some() {
        3
    } else if intent.design.is_some() {
        2
    } else {
        BUNDLE_VERSION
    };
    let checksum = bundle_checksum(schema_version, &intent)?;
    Ok(Some(ProductIntentBundle {
        schema_version,
        checksum,
        intent,
    }))
}

fn bundle_checksum(version: u32, intent: &PortableIntent) -> Result<String> {
    let settled = intent
        .decision_provenance
        .as_ref()
        .is_some_and(|value| value.settled_revisions.is_some());
    if settled {
        if version != 15 {
            return Err(invalid(
                "settled decision history requires portable bundle version 15",
            ));
        }
        if let Some(history) = &intent.cli_adoption_history {
            cli_adoption_history::portable_version(history)?;
        }
        return canonical_digest(&(version, intent));
    }
    if version == 15 {
        return Err(invalid(
            "portable bundle version 15 requires settled decision history",
        ));
    }

    let required = intent
        .cli_adoption_history
        .as_ref()
        .map(cli_adoption_history::portable_version)
        .transpose()?
        .filter(|version| *version >= 10);
    if let Some(required) = required {
        return if version == required {
            canonical_digest(&(version, intent))
        } else {
            Err(invalid(&format!(
                "CLI history requires portable bundle version {required}"
            )))
        };
    }
    if matches!(version, 10..=14) {
        return Err(invalid(
            "New portable version requires its corresponding typed CLI history",
        ));
    }
    let sets = intent.cli_adoption_history.as_ref().is_some_and(|history| {
        cli_adoption_history::portable_version(history).is_ok_and(|version| version == 9)
    });
    if sets
        || intent
            .release_evidence
            .as_ref()
            .is_some_and(PortableReleaseEvidence::has_integration_ref_history)
    {
        return if version == 9 {
            canonical_digest(&(version, intent))
        } else {
            Err(invalid(
                "Integration ref history requires portable bundle version 9",
            ))
        };
    }
    if let Some(history) = &intent.cli_adoption_history {
        return if version == cli_adoption_history::portable_version(history)? {
            canonical_digest(&(version, intent))
        } else {
            Err(invalid(
                "CLI adoption history requires its exact portable version",
            ))
        };
    }
    match (
        version,
        intent.design.is_some(),
        intent.release_evidence.is_some(),
        intent.decision_provenance.is_some(),
        intent.acceptance_history.is_some(),
    ) {
        (1, false, false, false, false)
        | (2, true, false, false, false)
        | (3, _, true, false, false)
        | (4, _, _, true, false)
        | (5, _, _, _, true) => canonical_digest(&(version, intent)),
        _ => Err(invalid(
            "unsupported version or incompatible portable intent payload",
        )),
    }
}

#[derive(Clone, Copy)]
enum DecisionKind {
    Submission,
    Acceptance,
}

fn validate_intent(intent: &PortableIntent) -> Result<()> {
    if let Some(history) = &intent.cli_adoption_history {
        cli_adoption_history::validate(history)?;
    }
    if let Some(manifest) = &intent.acceptance_history {
        acceptance_history::validate(intent, manifest)?;
    }
    if let Some(manifest) = &intent.decision_provenance {
        decision_provenance::validate(intent, manifest)?;
    }
    require_text("source project ID", &intent.source_project_id)?;
    if intent.accepted_history.is_empty() && intent.draft.is_none() {
        return Err(invalid("bundle contains no intent"));
    }
    let mut parent = None;
    let mut visited = BTreeSet::new();
    let mut member_versions = BTreeMap::new();
    for baseline in intent.accepted_history.iter().chain(intent.draft.iter()) {
        if !visited.insert(baseline.baseline_id.as_str()) {
            return Err(invalid("duplicate baseline identity"));
        }
        require_text("baseline ID", &baseline.baseline_id)?;
        require_text("creation project ID", &baseline.source_project_id)?;
        require_text("creation actor", &baseline.created_by)?;
        require_text("creation time", &baseline.created_at)?;
        for member in &baseline.members {
            require_text("member creation actor", &member.created_by)?;
            require_text("member creation time", &member.created_at)?;
            let key = (&member.kind, &member.member_id, &member.digest);
            if let Some(previous) = member_versions.insert(key, member)
                && previous != member
            {
                return Err(invalid(
                    "member version has inconsistent attribution or bytes",
                ));
            }
        }
        for decision in baseline.submission.iter().chain(baseline.acceptance.iter()) {
            require_text("decision project ID", &decision.source_project_id)?;
            require_text("decision actor", &decision.actor_id)?;
            require_text("decision session ID", &decision.session_id)?;
            require_text("decision command ID", &decision.command_id)?;
            require_text("decision time", &decision.recorded_at)?;
        }
        if baseline
            .submission
            .as_ref()
            .is_some_and(|decision| decision.accepted_digest.is_some())
        {
            return Err(invalid("submission carries an acceptance digest"));
        }
    }
    for baseline in &intent.accepted_history {
        if baseline.parent_baseline_id.as_deref() != parent
            || baseline.submission.is_none()
            || baseline
                .acceptance
                .as_ref()
                .and_then(|receipt| receipt.accepted_digest.as_deref())
                != Some(baseline.digest.as_str())
        {
            return Err(invalid(
                "accepted ancestry or approval binding is incomplete",
            ));
        }
        parent = Some(baseline.baseline_id.as_str());
    }
    if intent.accepted_baseline_id.as_deref() != parent {
        return Err(invalid(
            "accepted pointer differs from the accepted history tip",
        ));
    }
    if let Some(draft) = &intent.draft
        && (draft.parent_baseline_id.as_deref() != parent || draft.acceptance.is_some())
    {
        return Err(invalid(
            "draft does not descend from current accepted intent",
        ));
    }
    Ok(())
}

fn verify_manifest(baseline: &PortableBaseline) -> Result<PreparedManifest> {
    if baseline.schema_version != MANIFEST_SCHEMA_VERSION {
        return Err(invalid("unsupported baseline schema version"));
    }
    let mut target: ProductTargetContent = serde_json::from_str(&baseline.header_json)?;
    for member in &baseline.members {
        append_member(&mut target, &member.kind, &member.content_json)?;
    }
    let manifest = prepare_manifest(baseline.parent_baseline_id.as_deref(), &target)?;
    if manifest.digest != baseline.digest
        || manifest.header_json != baseline.header_json
        || manifest.members.len() != baseline.members.len()
        || manifest
            .members
            .iter()
            .zip(&baseline.members)
            .any(|(expected, recorded)| {
                expected.kind != recorded.kind
                    || expected.member_id != recorded.member_id
                    || expected.digest != recorded.digest
                    || expected.content_json != recorded.content_json
            })
    {
        return Err(invalid(
            "manifest digest or exact member bytes do not match",
        ));
    }
    if baseline.submission.is_some() {
        validate_submission(&target)?;
    }
    Ok(manifest)
}

/// Restores historical intent atomically into a project without product state.
pub fn restore_product_intent(
    conn: &Connection,
    destination_project_id: &str,
    bundle: &ProductIntentBundle,
) -> Result<ProductTargetSnapshot> {
    require_text("destination project ID", destination_project_id)?;
    if bundle.checksum != bundle_checksum(bundle.schema_version, &bundle.intent)? {
        return Err(invalid("schema version or bundle checksum does not match"));
    }
    let intent = &bundle.intent;
    validate_intent(intent)?;
    let baselines = intent.accepted_history.iter().chain(intent.draft.iter());
    let manifests = baselines
        .clone()
        .map(verify_manifest)
        .collect::<Result<Vec<_>>>()?;
    let tx = WriteTx::begin(conn)?;
    let exists: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM product_target_state WHERE project_id = ?1)
         OR EXISTS (SELECT 1 FROM product_intent_baselines WHERE project_id = ?1)
         OR EXISTS (SELECT 1 FROM product_design_state WHERE project_id = ?1)
         OR EXISTS (SELECT 1 FROM product_design_revisions WHERE project_id = ?1)
         OR EXISTS (SELECT 1 FROM product_release_state WHERE project_id = ?1)
         OR EXISTS (SELECT 1 FROM product_release_candidates WHERE project_id = ?1)
         OR EXISTS (SELECT 1 FROM product_release_evidence_archives WHERE project_id = ?1)
         OR EXISTS (SELECT 1 FROM product_decision_provenance_archives WHERE project_id = ?1)
         OR EXISTS (SELECT 1 FROM product_acceptance_history_archives WHERE project_id = ?1)
         OR EXISTS (SELECT 1 FROM product_cli_adoption_archives WHERE project_id = ?1)",
        [destination_project_id],
        |row| row.get(0),
    )?;
    if exists {
        return Err(ProductTargetError::InvalidTransition(
            "the destination already has product intent".to_owned(),
        ));
    }
    for (baseline, manifest) in baselines.zip(manifests) {
        write_historical_baseline(conn, destination_project_id, baseline, manifest)?;
    }
    if let Some(design) = &bundle.intent.design {
        crate::product_design_repo::portability::restore(conn, destination_project_id, design)?;
    }
    if let Some(evidence) = &intent.release_evidence {
        crate::product_release_repo::portability::restore(conn, destination_project_id, evidence)?;
    }
    if let Some(provenance) = &intent.decision_provenance {
        decision_provenance::restore(conn, destination_project_id, provenance)?;
    }
    if let Some(history) = &intent.acceptance_history {
        acceptance_history::restore(conn, destination_project_id, history)?;
    }
    if let Some(history) = &intent.cli_adoption_history {
        cli_adoption_history::restore(conn, destination_project_id, history)?;
    }
    let state = State {
        revision: 1,
        accepted: intent.accepted_baseline_id.clone(),
        draft: intent
            .draft
            .as_ref()
            .map(|baseline| baseline.baseline_id.clone()),
    };
    conn.execute(
        "INSERT INTO product_target_state (project_id, revision, accepted_baseline_id, draft_baseline_id)
         VALUES (?1, ?2, ?3, ?4)",
        params![destination_project_id, state.revision, state.accepted, state.draft],
    )?;
    let snapshot = read_snapshot(conn, destination_project_id, &state)?;
    tx.commit()?;
    Ok(snapshot)
}

fn write_historical_baseline(
    conn: &Connection,
    project_id: &str,
    baseline: &PortableBaseline,
    manifest: PreparedManifest,
) -> Result<()> {
    let baseline_id = &baseline.baseline_id;
    for member in &baseline.members {
        conn.execute(
            "INSERT INTO product_member_versions (project_id, kind, member_id, digest, content_json, created_by, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT (project_id, kind, member_id, digest) DO NOTHING",
            params![project_id, member.kind, member.member_id, member.digest, member.content_json,
                member.created_by, member.created_at],
        )?;
    }
    store_manifest(
        conn,
        project_id,
        baseline_id,
        baseline.parent_baseline_id.as_deref(),
        &baseline.created_by,
        &baseline.created_at,
        manifest,
    )?;
    write_origin(
        conn,
        project_id,
        baseline_id,
        "creation",
        &baseline.source_project_id,
    )?;
    if let Some(receipt) = &baseline.submission {
        conn.execute(
            "INSERT INTO product_baseline_submissions (project_id, baseline_id, actor_id, session_id, command_id, submitted_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![project_id, baseline_id, receipt.actor_id, receipt.session_id, receipt.command_id, receipt.recorded_at],
        )?;
        write_origin(
            conn,
            project_id,
            baseline_id,
            "submission",
            &receipt.source_project_id,
        )?;
    }
    if let Some(receipt) = &baseline.acceptance {
        conn.execute(
            "INSERT INTO product_baseline_acceptances (project_id, baseline_id, digest, actor_id, session_id, command_id, accepted_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![project_id, baseline_id, receipt.accepted_digest, receipt.actor_id, receipt.session_id,
                receipt.command_id, receipt.recorded_at],
        )?;
        write_origin(
            conn,
            project_id,
            baseline_id,
            "acceptance",
            &receipt.source_project_id,
        )?;
    }
    Ok(())
}

fn write_origin(
    conn: &Connection,
    project_id: &str,
    baseline_id: &str,
    kind: &str,
    source_project_id: &str,
) -> Result<()> {
    conn.execute(
        "INSERT INTO product_intent_origins (project_id, baseline_id, record_kind, source_project_id)
         VALUES (?1, ?2, ?3, ?4)",
        params![project_id, baseline_id, kind, source_project_id],
    )?;
    Ok(())
}

fn invalid(message: &str) -> ProductTargetError {
    ProductTargetError::InvalidInput(format!("invalid intent bundle: {message}"))
}

#[cfg(test)]
#[path = "portability/tests.rs"]
mod tests;

#[cfg(test)]
#[path = "decision_portability_tests.rs"]
mod decision_portability_tests;
#[cfg(test)]
#[path = "integration_ref_history_tests.rs"]
mod integration_ref_history_tests;
