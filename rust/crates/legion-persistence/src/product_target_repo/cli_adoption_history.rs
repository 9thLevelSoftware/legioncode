use super::{Result, canonical_digest, invalid};
use crate::workflow_board_repo::invalidation_digests::compute_prefixed_sha256 as hash;
use legion_contracts::workflow_board::product::ProductCliAdoptionHistorySummary as Summary;
use rusqlite::{Connection, OptionalExtension as _, params};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
#[path = "cli_adoption_history_assurance.rs"]
mod assurance;
#[path = "cli_adoption_history_capture.rs"]
mod capture;
#[path = "cli_adoption_history_origin_restoration.rs"]
mod origin_restoration;
#[path = "cli_adoption_history_output.rs"]
mod output;
#[path = "cli_adoption_history_source_return.rs"]
mod source_return;
#[path = "cli_adoption_history_source_review.rs"]
mod source_review;
#[path = "cli_adoption_history_title.rs"]
mod title;
const MAX_RECORDS: usize = 512;
const MAX_BYTES: usize = 2 * 1024 * 1024;
const MAX_ROW_BYTES: usize = 512 * 1024;
const OMITTED: [&str; 8] = [
    "sourceFilesystemBytes",
    "credentials",
    "sessions",
    "workspaceBindings",
    "taskAndProviderRuns",
    "executionLogs",
    "activeHeadAndApprovalAuthority",
    "liveDecisionAnswersAndResolutionBindings",
];
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Manifest {
    schema_version: String,
    historical_only: bool,
    observation_boundary: String,
    restored_authority: String,
    omitted: Vec<String>,
    unavailable_record_count: u64,
    omitted_record_count: u64,
    // Commits omitted identities/counts; uncaptured payload bytes remain explicitly unavailable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    omitted_digest: Option<String>,
    records: Vec<HistoricalRow>,
    digest: String,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Kind {
    SourceProvenance,
    NativeSubject,
    MappingReceipt,
    SpecConfirmation,
    PlanConfirmation,
    DecisionSubject,
    MethodCompletion,
    ApprovalBinding,
    DeliveryReceipt,
    ExactCommitProof,
    SourceMappingHead,
    SourceMethodCompletionHead,
    NativeMethodSelection,
    NativeProcedureObservation,
    ComparisonSubject,
    ComparisonSelection,
    ComponentAssuranceBinding,
    ComponentAssuranceReceipt,
    ComponentAssuranceSet,
    VerificationOutputReceipt,
    SourceTitleReconciliation,
    SourceRevisionReview,
    SourceRevisionReturn,
    OriginalSourceRestoration,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct HistoricalRow {
    source_project_id: String,
    card_id: String,
    kind: Kind,
    record_id: String,
    payload_byte_length: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    payload_digest: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    payload_json: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    unavailable_reason: Option<Unavailable>,
    identity_digest: String,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Unavailable {
    RecordPayloadTooLarge,
    ArchiveByteBudget,
}
fn digest(value: &str) -> bool {
    value.strip_prefix("sha256:").is_some_and(|hex| {
        hex.len() == 64
            && hex
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    })
}
fn text(value: &str) -> bool {
    !value.trim().is_empty() && value.len() <= 256
}
fn identity(row: &HistoricalRow) -> Result<String> {
    let mut copy = row.clone();
    copy.identity_digest.clear();
    canonical_digest(&copy)
}
fn commitment(manifest: &Manifest) -> Result<String> {
    let mut copy = manifest.clone();
    copy.digest.clear();
    canonical_digest(&copy)
}
pub(super) fn validate(manifest: &Manifest) -> Result<()> {
    if !matches!(
        manifest.schema_version.as_str(),
        "legioncode-cli-adoption-history/v1"
            | "legioncode-cli-adoption-history/v2"
            | "legioncode-cli-adoption-history/v3"
            | "legioncode-cli-adoption-history/v4"
            | "legioncode-cli-adoption-history/v5"
            | "legioncode-cli-adoption-history/v6"
            | "legioncode-cli-adoption-history/v7"
            | "legioncode-cli-adoption-history/v8"
            | "legioncode-cli-adoption-history/v9"
    ) || !manifest.historical_only
        || manifest.observation_boundary != "exportSnapshot"
        || manifest.restored_authority != "none"
        || manifest.omitted != OMITTED.map(str::to_owned)
        || manifest.records.len() > MAX_RECORDS
        || serde_json::to_vec(manifest)?.len() > MAX_BYTES
        || manifest.digest != commitment(manifest)?
        || (manifest.omitted_record_count == 0) != manifest.omitted_digest.is_none()
        || manifest
            .omitted_digest
            .as_deref()
            .is_some_and(|value| !digest(value))
    {
        return Err(invalid(
            "invalid historical CLI archive boundary, commitment or bounds",
        ));
    }
    validate_class_versions(manifest)?;
    let mut keys = BTreeSet::new();
    let mut restoration_identities = BTreeMap::new();
    for row in &manifest.records {
        if (manifest.schema_version == "legioncode-cli-adoption-history/v1"
            && matches!(
                row.kind,
                Kind::ComparisonSubject
                    | Kind::ComparisonSelection
                    | Kind::ComponentAssuranceBinding
                    | Kind::ComponentAssuranceReceipt
                    | Kind::ComponentAssuranceSet
            ))
            || (manifest.schema_version == "legioncode-cli-adoption-history/v2"
                && matches!(
                    row.kind,
                    Kind::ComponentAssuranceBinding
                        | Kind::ComponentAssuranceReceipt
                        | Kind::ComponentAssuranceSet
                ))
            || [&row.source_project_id, &row.card_id, &row.record_id]
                .iter()
                .any(|value| !text(value))
            || !keys.insert((
                &row.source_project_id,
                &row.card_id,
                row.kind,
                &row.record_id,
            ))
            || row.identity_digest != identity(row)?
        {
            return Err(invalid("invalid historical CLI record identity"));
        }
        validate_payload(manifest, row, &mut restoration_identities)?;
    }
    if manifest.unavailable_record_count
        != manifest
            .records
            .iter()
            .filter(|row| row.payload_json.is_none())
            .count() as u64
    {
        return Err(invalid("historical CLI unavailable count differs"));
    }
    Ok(())
}
fn validate_payload(
    manifest: &Manifest,
    row: &HistoricalRow,
    restoration_identities: &mut BTreeMap<(String, String, String), String>,
) -> Result<()> {
    match (
        &row.payload_json,
        &row.payload_digest,
        row.unavailable_reason,
    ) {
        (Some(raw), Some(digest), None)
            if raw.len() <= MAX_ROW_BYTES
                && row.payload_byte_length == raw.len() as u64
                && *digest == hash(raw.as_bytes()) =>
        {
            assurance::validate(row.kind, raw)?;
            output::validate(row, raw)?;
            title::validate(row, raw)?;
            source_review::validate(row, raw)?;
            source_return::validate(row, raw)?;
            origin_restoration::validate(row, raw)?;
            if let Some(receipt) = origin_restoration::receipt_identity(row, raw)? {
                let key = (
                    row.source_project_id.clone(),
                    row.card_id.clone(),
                    receipt.input.command_id,
                );
                if restoration_identities
                    .insert(key, receipt.receipt_digest.clone())
                    .is_some_and(|prior| prior != receipt.receipt_digest)
                {
                    return Err(invalid(
                        "Conflicting historical restoration identity aliases",
                    ));
                }
            }
            if manifest.schema_version != "legioncode-cli-adoption-history/v9"
                && source_return::has_restoration(row, raw)?
            {
                return Err(invalid("Restoration ancestry requires history v9"));
            }
        }
        (None, None, Some(Unavailable::RecordPayloadTooLarge))
            if row.payload_byte_length > MAX_ROW_BYTES as u64 => {}
        (None, Some(value), Some(Unavailable::ArchiveByteBudget))
            if digest(value) && row.payload_byte_length <= MAX_ROW_BYTES as u64 => {}
        _ => {
            return Err(invalid(
                "historical CLI payload is missing, modified or outside its explicit boundary",
            ));
        }
    }
    Ok(())
}
fn validate_class_versions(manifest: &Manifest) -> Result<()> {
    let has = |kind| manifest.records.iter().any(|row| row.kind == kind);
    let version = manifest.schema_version.as_str();
    let has_restoration = has(Kind::OriginalSourceRestoration)
        || manifest.records.iter().any(|row| {
            row.payload_json
                .as_ref()
                .is_some_and(|raw| source_return::has_restoration(row, raw).unwrap_or(false))
        });
    if (version == "legioncode-cli-adoption-history/v9") != has_restoration
        || (version == "legioncode-cli-adoption-history/v8" && !has(Kind::SourceRevisionReturn))
        || (has(Kind::SourceRevisionReturn)
            && !matches!(
                version,
                "legioncode-cli-adoption-history/v8" | "legioncode-cli-adoption-history/v9"
            ))
        || (version == "legioncode-cli-adoption-history/v7" && !has(Kind::SourceRevisionReview))
        || (has(Kind::SourceRevisionReview)
            && !matches!(
                version,
                "legioncode-cli-adoption-history/v7"
                    | "legioncode-cli-adoption-history/v8"
                    | "legioncode-cli-adoption-history/v9"
            ))
        || (version == "legioncode-cli-adoption-history/v6"
            && !has(Kind::SourceTitleReconciliation))
        || (has(Kind::SourceTitleReconciliation)
            && !matches!(
                version,
                "legioncode-cli-adoption-history/v6"
                    | "legioncode-cli-adoption-history/v7"
                    | "legioncode-cli-adoption-history/v8"
                    | "legioncode-cli-adoption-history/v9"
            ))
        || (version == "legioncode-cli-adoption-history/v5"
            && !has(Kind::VerificationOutputReceipt))
        || (has(Kind::VerificationOutputReceipt)
            && !matches!(
                version,
                "legioncode-cli-adoption-history/v5"
                    | "legioncode-cli-adoption-history/v6"
                    | "legioncode-cli-adoption-history/v7"
                    | "legioncode-cli-adoption-history/v8"
                    | "legioncode-cli-adoption-history/v9"
            ))
        || (version == "legioncode-cli-adoption-history/v4" && !has(Kind::ComponentAssuranceSet))
        || (has(Kind::ComponentAssuranceSet)
            && !matches!(
                version,
                "legioncode-cli-adoption-history/v4"
                    | "legioncode-cli-adoption-history/v5"
                    | "legioncode-cli-adoption-history/v6"
                    | "legioncode-cli-adoption-history/v7"
                    | "legioncode-cli-adoption-history/v8"
                    | "legioncode-cli-adoption-history/v9"
            ))
    {
        return Err(invalid(
            "Source review, title reconciliation, verification output and ordered Assurance history require their exact typed archive version",
        ));
    }
    Ok(())
}

fn read_archive(conn: &Connection, project: &str) -> Result<Option<Manifest>> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT manifest_json FROM product_cli_adoption_archives WHERE project_id=?1",
            [project],
            |row| row.get(0),
        )
        .optional()?;
    raw.map(|raw| {
        if raw.len() > MAX_BYTES {
            return Err(invalid("historical CLI archive exceeds bounds"));
        }
        let archive = serde_json::from_str(&raw)?;
        validate(&archive)?;
        Ok(archive)
    })
    .transpose()
}
pub(super) fn export(conn: &Connection, project: &str) -> Result<Option<Manifest>> {
    let mut archive = read_archive(conn, project)?.unwrap_or(Manifest {
        schema_version: "legioncode-cli-adoption-history/v1".into(),
        historical_only: true,
        observation_boundary: "exportSnapshot".into(),
        restored_authority: "none".into(),
        omitted: OMITTED.map(str::to_owned).to_vec(),
        unavailable_record_count: 0,
        omitted_record_count: 0,
        omitted_digest: None,
        records: vec![],
        digest: String::new(),
    });
    capture::append(conn, project, &mut archive)?;
    if archive.records.is_empty() && archive.omitted_record_count == 0 {
        return Ok(None);
    }
    archive.unavailable_record_count = archive
        .records
        .iter()
        .filter(|row| row.payload_json.is_none())
        .count() as u64;
    archive.digest = commitment(&archive)?;
    validate(&archive)?;
    Ok(Some(archive))
}
fn summary(manifest: &Manifest) -> Summary {
    Summary {
        historical_only: true,
        observation_boundary: manifest.observation_boundary.clone(),
        restored_authority: manifest.restored_authority.clone(),
        record_count: manifest.records.len() as u64,
        card_count: manifest
            .records
            .iter()
            .map(|row| (&row.source_project_id, &row.card_id))
            .collect::<BTreeSet<_>>()
            .len() as u64,
        source_project_count: manifest
            .records
            .iter()
            .map(|row| &row.source_project_id)
            .collect::<BTreeSet<_>>()
            .len() as u64,
        unavailable_record_count: manifest.unavailable_record_count,
        omitted_record_count: manifest.omitted_record_count,
        digest: manifest.digest.clone(),
    }
}
pub(super) fn restore(conn: &Connection, project: &str, manifest: &Manifest) -> Result<()> {
    validate(manifest)?;
    conn.execute("INSERT INTO product_cli_adoption_archives(project_id,manifest_json,summary_json) VALUES(?1,?2,?3)",params![project,serde_json::to_string(manifest)?,serde_json::to_string(&summary(manifest))?])?;
    Ok(())
}
pub(in crate::product_target_repo) fn read_summary(
    conn: &Connection,
    project: &str,
) -> Result<Option<Summary>> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT summary_json FROM product_cli_adoption_archives WHERE project_id=?1",
            [project],
            |row| row.get(0),
        )
        .optional()?;
    raw.map(|raw| {
        if raw.len() > 4096 {
            return Err(invalid("historical CLI summary exceeds bounds"));
        }
        let summary: Summary = serde_json::from_str(&raw)?;
        if !summary.historical_only
            || summary.observation_boundary != "exportSnapshot"
            || summary.restored_authority != "none"
            || summary.record_count > MAX_RECORDS as u64
            || summary.card_count > summary.record_count
            || summary.source_project_count > summary.record_count
            || summary.unavailable_record_count > summary.record_count
            || !digest(&summary.digest)
        {
            return Err(invalid("historical CLI summary boundary is malformed"));
        }
        Ok(summary)
    })
    .transpose()
}

#[cfg(test)]
#[path = "cli_adoption_output_history_tests.rs"]
mod output_tests;
#[cfg(test)]
#[path = "cli_adoption_assurance_set_history_tests.rs"]
mod set_tests;
#[cfg(test)]
#[path = "cli_adoption_history_tests.rs"]
pub(super) mod tests;
#[cfg(test)]
#[path = "cli_adoption_title_history_tests.rs"]
mod title_tests;

pub(super) fn portable_version(manifest: &Manifest) -> Result<u32> {
    match manifest.schema_version.as_str() {
        "legioncode-cli-adoption-history/v1" => Ok(6),
        "legioncode-cli-adoption-history/v2" => Ok(7),
        "legioncode-cli-adoption-history/v3" => Ok(8),
        "legioncode-cli-adoption-history/v4" => Ok(9),
        "legioncode-cli-adoption-history/v5" => Ok(10),
        "legioncode-cli-adoption-history/v6" => Ok(11),
        "legioncode-cli-adoption-history/v7" => Ok(12),
        "legioncode-cli-adoption-history/v8" => Ok(13),
        "legioncode-cli-adoption-history/v9" => Ok(14),
        _ => Err(invalid("unsupported historical CLI archive schema")),
    }
}

#[cfg(test)]
#[path = "cli_adoption_source_review_history_tests.rs"]
mod source_review_tests;

#[cfg(test)]
#[path = "cli_adoption_source_return_history_tests.rs"]
mod source_return_tests;

#[cfg(test)]
#[path = "cli_adoption_origin_restoration_history_tests.rs"]
mod origin_restoration_tests;
