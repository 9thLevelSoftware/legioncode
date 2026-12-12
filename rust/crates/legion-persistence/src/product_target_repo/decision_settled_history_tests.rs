use super::super::super::{
    ProductIntentBundle, bundle_checksum, export_product_intent, restore_product_intent,
};
use super::*;
use crate::SqliteStore;
use crate::product_target_repo::get_product;
use serde_json::json;
type TestResult<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

fn bundle() -> TestResult<(SqliteStore, ProductIntentBundle)> {
    let store = SqliteStore::open_in_memory()?;
    super::super::super::decision_portability_tests::accepted_source(store.connection())?;
    let mut bundle = export_product_intent(store.connection(), "source")?
        .ok_or_else(|| invalid("source bundle"))?;
    let baseline = bundle
        .intent
        .accepted_baseline_id
        .clone()
        .ok_or_else(|| invalid("baseline"))?;
    let baseline_digest = bundle
        .intent
        .accepted_history
        .last()
        .ok_or_else(|| invalid("baseline revision"))?
        .digest
        .clone();
    let mut record = Record {
        source_project_id: "source".into(),
        baseline_id: baseline,
        baseline_digest,
        card_id: "same-card".into(),
        decision_id: "accepted".into(),
        proposal_id: "settled-original".into(),
        source_revision: 3,
        status: Status::Accepted,
        previous_answer_digest: canonical_digest(&"original answer")?,
        proposed_answer_digest: canonical_digest(&"replacement answer")?,
        reason_digest: canonical_digest(&"private reason")?,
        source_binding_digest: canonical_digest(&"source binding")?,
        impact_digest: canonical_digest(&"impact")?,
        proposal_digest: canonical_digest(&"original proposal")?,
        proposed_by: "original operator".into(),
        proposed_at: "2026-01-03T00:00:00Z".into(),
        settled_by: "reviewer".into(),
        settled_at: "2026-01-04T00:00:00.123Z".into(),
        accepted_revision: Some(4),
        identity_digest: String::new(),
    };
    record.identity_digest = identity(&record)?;
    bundle
        .intent
        .decision_provenance
        .as_mut()
        .ok_or_else(|| invalid("provenance"))?
        .settled_revisions = Some(History {
        schema_version: 1,
        record_count: 1,
        records_truncated: false,
        omitted_record_count: 0,
        records: vec![record],
    });
    bundle.schema_version = 15;
    bundle.checksum = bundle_checksum(15, &bundle.intent)?;
    Ok((store, bundle))
}

#[test]
fn settled_history_rejects_recommitted_scope_disposition_bounds_and_preview_tampering()
-> TestResult<()> {
    let (_source, original) = bundle()?;
    for change in [
        "scope",
        "card",
        "before",
        "revision",
        "withdrawnRevision",
        "date",
        "offset",
        "precision",
        "count",
        "partial",
        "duplicate",
        "omissions",
        "identity",
    ] {
        let mut altered = original.clone();
        let history = altered
            .intent
            .decision_provenance
            .as_mut()
            .expect("fixture decision history")
            .settled_revisions
            .as_mut()
            .expect("fixture decision history");
        let record = &mut history.records[0];
        match change {
            "scope" => record.baseline_id = "foreign-baseline".into(),
            "card" => record.card_id = "foreign-card".into(),
            "before" => record
                .previous_answer_digest
                .clone_from(&record.proposed_answer_digest),
            "revision" => record.source_revision = MAX_SAFE + 1,
            "withdrawnRevision" => record.status = Status::Withdrawn,
            "date" => record.settled_at = "2026-02-30T00:00:00Z".into(),
            "offset" => record.settled_at = "2026-01-04T00:00:00+00:00".into(),
            "precision" => record.settled_at = "2026-01-04T00:00:00.1234Z".into(),
            "count" => history.record_count = 2,
            "partial" => history.records_truncated = true,
            "duplicate" => {
                history.records.push(history.records[0].clone());
                history.record_count = 2;
            }
            "omissions" => history.omitted_record_count = MAX_SAFE + 1,
            _ => record.identity_digest = canonical_digest(&"tampered")?,
        }
        if change != "identity" {
            for record in &mut history.records {
                record.identity_digest = identity(record)?;
            }
        }
        altered.checksum = bundle_checksum(15, &altered.intent)?;
        let destination = SqliteStore::open_in_memory()?;
        assert!(
            restore_product_intent(destination.connection(), "cold", &altered).is_err(),
            "{change}"
        );
        assert_eq!(get_product(destination.connection(), "cold")?.revision, 0);
    }
    Ok(())
}

#[test]
fn settled_history_strict_json_has_no_pending_private_or_missing_nullable_fields() -> TestResult<()>
{
    let (_source, bundle) = bundle()?;
    let original = serde_json::to_value(&bundle)?;
    for change in [
        "pending",
        "session",
        "subject",
        "nullable",
        "extraContainer",
    ] {
        let mut raw = original.clone();
        let record = &mut raw["intent"]["decisionProvenance"]["settledRevisions"]["records"][0];
        match change {
            "pending" => record["status"] = json!("pending"),
            "session" => record["actorSession"] = json!("private credential"),
            "subject" => record["subject"] = json!({"reason":"private raw text"}),
            "nullable" => {
                record
                    .as_object_mut()
                    .expect("fixture decision history")
                    .remove("acceptedRevision");
            }
            _ => raw["intent"]["decisionProvenance"]["private"] = json!("must reject"),
        }
        assert!(
            serde_json::from_value::<ProductIntentBundle>(raw).is_err(),
            "{change}"
        );
    }
    Ok(())
}

#[test]
fn settled_bundle_version_precedence_composes_all_existing_cli_histories() -> TestResult<()> {
    let (_source, base) = bundle()?;
    for version in 1..=9 {
        let mut mixed = base.clone();
        mixed.intent.cli_adoption_history = Some(
            super::super::super::cli_adoption_history::tests::unavailable_version_fixture(version)?,
        );
        mixed.checksum = bundle_checksum(15, &mixed.intent)?;
        let destination = SqliteStore::open_in_memory()?;
        restore_product_intent(destination.connection(), "cold", &mixed)?;
        let exported = export_product_intent(destination.connection(), "cold")?
            .ok_or_else(|| invalid("mixed re-export"))?;
        assert_eq!(exported.schema_version, 15);
        assert_eq!(
            serde_json::to_value(exported.intent.cli_adoption_history)?,
            serde_json::to_value(&mixed.intent.cli_adoption_history)?
        );
        mixed
            .intent
            .decision_provenance
            .as_mut()
            .expect("fixture decision history")
            .settled_revisions = None;
        assert!(bundle_checksum(15, &mixed.intent).is_err());
        assert!(bundle_checksum(u32::from(version) + 5, &mixed.intent).is_ok());
    }
    for version in 1..=14 {
        assert!(bundle_checksum(version, &base.intent).is_err());
    }
    Ok(())
}

#[test]
fn settled_history_empty_and_reordered_or_oversized_records_are_not_archives() -> TestResult<()> {
    let (_source, mut bundle) = bundle()?;
    let scopes = super::super::scopes(&bundle.intent, "", None)?;
    let history = bundle
        .intent
        .decision_provenance
        .as_mut()
        .expect("fixture decision history")
        .settled_revisions
        .as_mut()
        .expect("fixture decision history");
    let mut row = history.records[0].clone();
    row.status = Status::Withdrawn;
    row.accepted_revision = None;
    row.proposal_id = "withdrawn".into();
    row.identity_digest = identity(&row)?;
    history.records.push(row);
    history.record_count = 2;
    validate(history, &scopes)?;
    history.records.reverse();
    assert!(validate(history, &scopes).is_err());
    history.records.reverse();
    history.records[0].proposed_by = "x".repeat(257);
    history.records[0].identity_digest = identity(&history.records[0])?;
    assert!(validate(history, &scopes).is_err());
    history.records.clear();
    history.record_count = 0;
    assert!(validate(history, &scopes).is_err());
    history.omitted_record_count = 1;
    validate(history, &scopes)?;
    Ok(())
}

#[test]
fn settled_history_enforces_total_count_and_serialized_byte_budgets() -> TestResult<()> {
    let (_source, bundle) = bundle()?;
    let scopes = super::super::scopes(&bundle.intent, "", None)?;
    let mut history = bundle
        .intent
        .decision_provenance
        .expect("fixture decision history")
        .settled_revisions
        .expect("fixture decision history");
    let template = history.records[0].clone();
    history.records = (0..128)
        .map(|index| {
            let mut record = template.clone();
            record.proposal_id = format!("proposal-{index:03}");
            record.proposed_by = "a".repeat(256);
            record.settled_by = "b".repeat(256);
            record.identity_digest = identity(&record).expect("fixture decision history");
            record
        })
        .collect();
    history.record_count = 128;
    assert!(serde_json::to_vec(&history)?.len() > super::MAX_BYTES);
    assert!(validate(&history, &scopes).is_err());
    history.records.push(template);
    history.record_count = 129;
    assert!(validate(&history, &scopes).is_err());
    Ok(())
}
