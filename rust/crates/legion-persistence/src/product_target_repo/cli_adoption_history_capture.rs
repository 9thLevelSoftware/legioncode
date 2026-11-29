use super::{
    Connection, HistoricalRow, Kind, MAX_BYTES, MAX_RECORDS, MAX_ROW_BYTES, Manifest, Result,
    Unavailable, canonical_digest, hash, identity, invalid,
};
use rusqlite::params;
const RECORDS: &str = r"WITH adopted AS (
 SELECT c.card_id FROM workflow_board_cards c JOIN workflow_board_cli_imports i ON i.card_id=c.card_id
 WHERE c.project_id=?1 AND CASE WHEN json_valid(i.import_provenance_json) THEN json_type(i.import_provenance_json,'$.adoption') IS NOT NULL ELSE 1 END
), records(card,kind,id,payload) AS (
 SELECT i.card_id,'sourceProvenance',i.card_id,i.import_provenance_json FROM workflow_board_cli_imports i JOIN adopted a ON a.card_id=i.card_id
 UNION ALL SELECT c.card_id,'nativeSubject','revision:'||c.revision,json_object('title',c.title,'brief',c.brief,'sourceStage',c.stage,'sourceStatus',c.status,'sourceRevision',c.revision,'specJson',c.spec_json,'planJson',c.plan_json,'specDigest',c.spec_digest,'planDigest',c.plan_digest,'tasksDigest',c.tasks_digest,'designDigest',c.design_digest,'importBindingJson',(SELECT json_object('projectId',i.project_id,'sourceCliSpecId',i.source_cli_spec_id,'sourceCliDir',i.source_cli_dir,'sourceDigest',i.source_digest,'lastImportedRevision',i.last_imported_revision,'ownershipOwner',i.ownership_owner,'importedAt',i.imported_at,'lastSyncedAt',i.last_synced_at) FROM workflow_board_cli_imports i WHERE i.card_id=c.card_id),'relationalPlanDesignJson',(SELECT json_object('lensesJson',p.lenses_json,'alternativesJson',p.alternatives_json,'selectedAlternativeId',p.selected_alternative_id,'selectionRationale',p.selection_rationale,'comparisonRevisionCount',p.comparison_revision_count,'strategy',p.strategy,'strategyRationale',p.strategy_rationale,'strategyMetadataJson',p.strategy_metadata_json,'granularity',p.granularity,'designDigest',p.design_digest) FROM workflow_board_plan_designs p WHERE p.card_id=c.card_id)) FROM workflow_board_cards c JOIN adopted a ON a.card_id=c.card_id
 UNION ALL SELECT r.card_id,'mappingReceipt',r.receipt_id,r.record_json FROM workflow_board_cli_mapping_receipts r JOIN adopted a ON a.card_id=r.card_id
 UNION ALL SELECT r.card_id,'sourceMappingHead',r.phase,json_object('phase',r.phase,'receiptId',r.receipt_id) FROM workflow_board_cli_mapping_heads r JOIN adopted a ON a.card_id=r.card_id
 UNION ALL SELECT r.card_id,'specConfirmation',r.receipt_id,json_object('receiptId',r.receipt_id,'receiptDigest',m.receipt_digest,'manifestDigest',m.manifest_digest) FROM workflow_board_cli_mapping_receipts r JOIN workflow_board_cli_spec_mapping_confirmations m ON m.receipt_id=r.receipt_id JOIN adopted a ON a.card_id=r.card_id
 UNION ALL SELECT r.card_id,'planConfirmation',r.receipt_id,json_object('receiptId',r.receipt_id,'receiptDigest',m.receipt_digest,'manifestDigest',m.manifest_digest) FROM workflow_board_cli_mapping_receipts r JOIN workflow_board_cli_plan_mapping_confirmations m ON m.receipt_id=r.receipt_id JOIN adopted a ON a.card_id=r.card_id
 UNION ALL SELECT r.card_id,'decisionSubject',r.card_id,r.subject_json FROM workflow_board_cli_decision_mappings r JOIN adopted a ON a.card_id=r.card_id
 UNION ALL SELECT r.card_id,'componentAssuranceBinding',r.binding_digest,json_object('bindingDigest',r.binding_digest,'commandId',r.command_id,'subject',json_extract(r.record_json,'$.input.subject'),'cardRevision',json_extract(r.record_json,'$.input.expectedRevision'),'recordedBy',json_extract(r.record_json,'$.recordedBy'),'recordedAt',json_extract(r.record_json,'$.recordedAt')) FROM workflow_board_component_assurance_bindings r JOIN adopted a ON a.card_id=r.card_id
 UNION ALL SELECT r.card_id,'componentAssuranceReceipt',r.claim_id,json_object('claimId',r.claim_id,'commandId',r.command_id,'bindingDigest',r.binding_digest,'subject',json_extract(r.record_json,'$.input.subject'),'phase','settled','result',json_extract(r.record_json,'$.outcome.result'),'evidenceDigest',json_extract(r.record_json,'$.outcome.evidenceDigest'),'recordedBy',json_extract(r.record_json,'$.recordedBy'),'claimedAt',json_extract(r.record_json,'$.claimedAt'),'settledAt',json_extract(r.record_json,'$.settledAt'),'knowledgeInputs',COALESCE(json_extract(r.record_json,'$.outcome.knowledgeInputs'),json('[]'))) FROM workflow_board_component_assurance_claims r JOIN adopted a ON a.card_id=r.card_id WHERE r.phase='settled'
 UNION ALL SELECT r.card_id,'componentAssuranceSet',r.set_digest,json_object('setDigest',r.set_digest,'commandId',r.command_id,'subjects',json_extract(r.record_json,'$.input.subjects'),'cardRevision',json_extract(r.record_json,'$.input.expectedRevision'),'members',json((SELECT json_group_array(json_object('ordinal',m.ordinal,'bindingDigest',m.binding_digest,'criterionId',m.criterion_id,'validatorId',m.validator_id)) FROM (SELECT * FROM workflow_board_component_assurance_set_members WHERE set_digest=r.set_digest ORDER BY ordinal) m)),'recordedBy',json_extract(r.record_json,'$.recordedBy'),'recordedAt',json_extract(r.record_json,'$.recordedAt')) FROM workflow_board_component_assurance_sets r JOIN adopted a ON a.card_id=r.card_id
 UNION ALL SELECT r.card_id,'comparisonSubject',r.mapping_digest,json_object('manifestDigest',r.manifest_digest,'graphSubjectJson',r.graph_subject_json,'comparisonsJson',r.comparisons_json,'mappingDigest',r.mapping_digest,'mappingRevision',r.mapping_revision,'recordedBy',r.recorded_by,'recordedBySession',r.recorded_by_session,'recordedAt',r.recorded_at) FROM workflow_board_cli_comparison_mappings r JOIN adopted a ON a.card_id=r.card_id
 UNION ALL SELECT r.card_id,'comparisonSelection',r.comparison_id||':'||r.resolution_revision,json_object('comparisonId',r.comparison_id,'mappingDigest',r.mapping_digest,'optionId',r.option_id,'rationale',r.rationale,'answer',r.answer,'resolutionRevision',r.resolution_revision,'recordedBy',r.recorded_by,'recordedBySession',r.recorded_by_session,'recordedAt',r.recorded_at) FROM workflow_board_cli_comparison_selections r JOIN adopted a ON a.card_id=r.card_id
 UNION ALL SELECT r.card_id,'methodCompletion',r.receipt_id,r.record_json FROM workflow_board_cli_method_completions r JOIN adopted a ON a.card_id=r.card_id
 UNION ALL SELECT r.card_id,'sourceMethodCompletionHead',r.card_id,json_object('receiptId',r.receipt_id) FROM workflow_board_cli_method_completion_heads r JOIN adopted a ON a.card_id=r.card_id
 UNION ALL SELECT r.card_id,'sourceRevisionReturn',r.command_id,json_patch(json_object('receipt',json(r.receipt_json),'sourceReview',json(g.receipt_json)),COALESCE((SELECT json_object('originalSourceRestoration',json(o.receipt_json)) FROM workflow_board_cli_source_custody_events e JOIN workflow_board_cli_source_custody_events p ON p.card_id=e.card_id AND p.genesis_review_command_id=e.genesis_review_command_id AND p.kind='restoration' AND p.sequence=(SELECT MAX(sequence) FROM workflow_board_cli_source_custody_events WHERE card_id=e.card_id AND genesis_review_command_id=e.genesis_review_command_id AND kind='restoration' AND sequence<e.sequence) JOIN workflow_board_cli_origin_restorations o ON o.card_id=p.card_id AND o.command_id=p.epoch_id AND json_extract(o.receipt_json,'$.receiptDigest')=p.receipt_digest WHERE e.card_id=r.card_id AND e.kind='return' AND e.epoch_id=r.command_id AND e.genesis_review_command_id=json_extract(r.receipt_json,'$.input.subject.genesisReviewCommandId') AND e.receipt_digest=json_extract(r.receipt_json,'$.receiptDigest')),json('{}'))) FROM workflow_board_cli_source_returns r JOIN adopted a ON a.card_id=r.card_id LEFT JOIN workflow_board_cli_source_reviews g ON g.command_id=json_extract(r.receipt_json,'$.input.subject.genesisReviewCommandId')
 UNION ALL SELECT r.card_id,'originalSourceRestoration',r.command_id,json_object('receipt',json(r.receipt_json),'sourceReview',json(g.receipt_json)) FROM workflow_board_cli_origin_restorations r JOIN adopted a ON a.card_id=r.card_id LEFT JOIN workflow_board_cli_source_reviews g ON g.command_id=json_extract(r.receipt_json,'$.input.subject.genesisReviewCommandId')
 UNION ALL SELECT r.card_id,'sourceRevisionReview',r.command_id,r.receipt_json FROM workflow_board_cli_source_reviews r JOIN adopted a ON a.card_id=r.card_id
 UNION ALL SELECT r.card_id,'sourceTitleReconciliation',r.command_id,r.receipt_json FROM workflow_board_cli_title_reconciliations r JOIN adopted a ON a.card_id=r.card_id
 UNION ALL SELECT r.card_id,'verificationOutputReceipt',r.receipt_id,json_object('receipt',json(r.record_json),'endedClaim',json(c.record_json)) FROM workflow_board_verification_output_receipts r JOIN adopted a ON a.card_id=r.card_id LEFT JOIN workflow_board_planned_check_claims c ON c.claim_id=r.claim_id
 UNION ALL SELECT r.card_id,'approvalBinding',r.id,json_object('approvalId',r.id,'gate',r.gate,'sourceStatus',r.status,'revision',r.revision,'artifactDigest',r.artifact_digest,'specDigest',r.spec_digest,'planDigest',r.plan_digest,'tasksDigest',r.tasks_digest,'metadataJson',r.metadata_json,'approvedBy',r.approved_by,'approvedAt',r.approved_at) FROM workflow_board_approvals r JOIN adopted a ON a.card_id=r.card_id
 UNION ALL SELECT r.card_id,'nativeMethodSelection',r.selection_id,r.record_json FROM workflow_board_method_selection_receipts r JOIN adopted a ON a.card_id=r.card_id
 UNION ALL SELECT r.card_id,'nativeProcedureObservation',r.observation_id,r.record_json FROM workflow_board_acceptance_observations r JOIN adopted a ON a.card_id=r.card_id
 UNION ALL SELECT r.card_id,'deliveryReceipt',r.id,json_object('receiptId',r.id,'approvalId',r.approval_id,'sourceStatus',r.status,'cardRevision',r.card_revision,'specDigest',r.spec_digest,'planDigest',r.plan_digest,'tasksDigest',r.tasks_digest,'checksDigest',r.checks_digest,'productSnapshotDigest',r.product_snapshot_digest,'commitSha',r.commit_sha,'diffDigest',r.diff_digest,'reviewId',r.review_id,'verdictsJson',r.ac_verdicts_summary_json,'deliveryNote',r.delivery_note,'approvedBy',r.approved_by,'approvedAt',r.approved_at) FROM workflow_board_delivery_receipts r JOIN adopted a ON a.card_id=r.card_id
 UNION ALL SELECT r.card_id,'exactCommitProof',r.id,json_object('receiptId',r.id,'proofVersion',p.proof_version,'boundary',p.boundary,'commitSha',p.commit_sha,'snapshotDigest',p.snapshot_digest,'sourceDigest',p.source_digest) FROM workflow_board_delivery_receipts r JOIN workflow_board_delivery_commit_proofs p ON p.receipt_id=r.id JOIN adopted a ON a.card_id=r.card_id
 ) ";
pub(super) fn append(conn: &Connection, project: &str, archive: &mut Manifest) -> Result<()> {
    let (total,comparisons,assurance,sets):(u64,bool,bool,bool)=conn.query_row(
        &format!("{RECORDS} SELECT COUNT(*),COALESCE(MAX(kind IN ('comparisonSubject','comparisonSelection')),0),COALESCE(MAX(kind IN ('componentAssuranceBinding','componentAssuranceReceipt')),0),COALESCE(MAX(kind='componentAssuranceSet'),0) FROM records"),
        [project],|row|Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?)))?;
    if total == 0 {
        return Ok(());
    }
    prepare_version(archive, comparisons, assurance, sets);
    let sql = format!(
        "{RECORDS} SELECT card,kind,id,length(CAST(payload AS BLOB)),CASE WHEN length(CAST(payload AS BLOB))<=?2 THEN payload ELSE NULL END FROM records ORDER BY card,CASE kind WHEN 'sourceProvenance' THEN 0 WHEN 'nativeSubject' THEN 1 WHEN 'sourceMappingHead' THEN 2 WHEN 'sourceMethodCompletionHead' THEN 2 WHEN 'specConfirmation' THEN 3 WHEN 'planConfirmation' THEN 3 WHEN 'approvalBinding' THEN 4 WHEN 'mappingReceipt' THEN CASE WHEN EXISTS(SELECT 1 FROM workflow_board_cli_mapping_heads h WHERE h.card_id=records.card AND h.receipt_id=records.id) THEN 3 ELSE 20 END WHEN 'methodCompletion' THEN CASE WHEN EXISTS(SELECT 1 FROM workflow_board_cli_method_completion_heads h WHERE h.card_id=records.card AND h.receipt_id=records.id) THEN 3 ELSE 15 END ELSE 5 END,kind,id LIMIT ?3"
    );
    let mut query = conn.prepare(&sql)?;
    let mut rows = query.query(params![
        project,
        MAX_ROW_BYTES as u64,
        (MAX_RECORDS + 1) as u64
    ])?;
    let mut used = serde_json::to_vec(archive)?.len();
    let mut seen = 0u64;
    let mut omitted = Vec::new();
    while let Some(row) = rows.next()? {
        seen += 1;
        let raw: Option<String> = row.get(4)?;
        let kind: String = row.get(1)?;
        let kind: Kind = serde_json::from_value(serde_json::Value::String(kind))?;
        let mut record = HistoricalRow {
            source_project_id: project.into(),
            card_id: row.get(0)?,
            kind,
            record_id: row.get(2)?,
            payload_byte_length: row.get(3)?,
            payload_digest: raw.as_ref().map(|raw| hash(raw.as_bytes())),
            unavailable_reason: raw.is_none().then_some(Unavailable::RecordPayloadTooLarge),
            payload_json: raw,
            identity_digest: String::new(),
        };
        if let Some(raw) = &record.payload_json {
            super::output::validate_capture(conn, &record, raw)?;
            super::title::validate_capture(conn, &record, raw)?;
            super::source_review::validate_capture(conn, &record, raw)?;
            super::source_return::validate_capture(conn, &record, raw)?;
            super::origin_restoration::validate_capture(conn, &record, raw)?;
        }
        record.identity_digest = identity(&record)?;
        if let Some(prior) = archive.records.iter().find(|prior| {
            prior.source_project_id == record.source_project_id
                && prior.card_id == record.card_id
                && prior.kind == record.kind
                && prior.record_id == record.record_id
        }) {
            if prior != &record {
                return Err(invalid(
                    "historical CLI record identity conflicts with local provenance",
                ));
            }
            continue;
        }
        if archive.records.len() >= MAX_RECORDS {
            omitted.push(record.identity_digest);
            continue;
        }
        let mut bytes = serde_json::to_vec(&record)?.len();
        if used + bytes > MAX_BYTES - 8192 {
            if record.payload_json.is_some() {
                record.payload_json = None;
                record.unavailable_reason = Some(Unavailable::ArchiveByteBudget);
                record.identity_digest = identity(&record)?;
                bytes = serde_json::to_vec(&record)?.len();
            }
            if used + bytes > MAX_BYTES - 8192 {
                omitted.push(record.identity_digest);
                continue;
            }
        }
        used += bytes;
        archive.records.push(record);
    }
    let uninspected = total.saturating_sub(seen);
    let count = uninspected + omitted.len() as u64;
    if count > 0 {
        archive.omitted_digest = Some(canonical_digest(
            &serde_json::json!({"priorDigest":archive.omitted_digest,"priorCount":archive.omitted_record_count,"sourceProjectId":project,"omittedIdentities":omitted,"uninspectedRecordCount":uninspected}),
        )?);
        archive.omitted_record_count = archive
            .omitted_record_count
            .checked_add(count)
            .ok_or_else(|| invalid("historical CLI omission count overflow"))?;
    }
    finalize_version(archive);
    Ok(())
}

fn prepare_version(archive: &mut Manifest, comparisons: bool, assurance: bool, sets: bool) {
    if !matches!(
        archive.schema_version.as_str(),
        "legioncode-cli-adoption-history/v5"
            | "legioncode-cli-adoption-history/v6"
            | "legioncode-cli-adoption-history/v7"
            | "legioncode-cli-adoption-history/v8"
            | "legioncode-cli-adoption-history/v9"
    ) {
        if sets || archive.schema_version == "legioncode-cli-adoption-history/v4" {
            archive.schema_version = "legioncode-cli-adoption-history/v4".into();
        } else if assurance {
            archive.schema_version = "legioncode-cli-adoption-history/v3".into();
        } else if comparisons && archive.schema_version == "legioncode-cli-adoption-history/v1" {
            archive.schema_version = "legioncode-cli-adoption-history/v2".into();
        }
    }
}

fn finalize_version(archive: &mut Manifest) {
    if archive.records.iter().any(|row| {
        row.kind == Kind::OriginalSourceRestoration
            || row
                .payload_json
                .as_ref()
                .is_some_and(|raw| super::source_return::has_restoration(row, raw).unwrap_or(false))
    }) {
        archive.schema_version = "legioncode-cli-adoption-history/v9".into();
    } else if archive
        .records
        .iter()
        .any(|row| row.kind == Kind::SourceRevisionReturn)
    {
        archive.schema_version = "legioncode-cli-adoption-history/v8".into();
    } else if archive
        .records
        .iter()
        .any(|row| row.kind == Kind::SourceRevisionReview)
    {
        archive.schema_version = "legioncode-cli-adoption-history/v7".into();
    } else if archive
        .records
        .iter()
        .any(|row| row.kind == Kind::SourceTitleReconciliation)
    {
        archive.schema_version = "legioncode-cli-adoption-history/v6".into();
    } else if archive
        .records
        .iter()
        .any(|row| row.kind == Kind::VerificationOutputReceipt)
    {
        archive.schema_version = "legioncode-cli-adoption-history/v5".into();
    }
}
