use super::{Plan, Result, blocked, hash};
use crate::workflow_board_repo::{
    self as repo,
    types_m2::{AcMappingInput, CardPlanningDetail},
};
use rusqlite::Connection;
use serde_json::{Value, json};
pub(super) fn validate(
    conn: &Connection,
    planning: &CardPlanningDetail,
    plan: &Plan,
    catalog_digest: &str,
) -> Result<()> {
    let card = &planning.card_detail.card.card_id;
    let entries = plan
        .acceptance_method_catalog
        .as_ref()
        .ok_or_else(|| blocked("Native method catalog unavailable"))?;
    if planning
        .ac_evidence
        .iter()
        .any(|r| !entries.iter().any(|e| e.criterion_id == r.criterion_id))
    {
        return Err(blocked(
            "Foreign active acceptance projection is not a source option",
        ));
    }
    for entry in entries {
        let rows: Vec<_> = planning
            .ac_evidence
            .iter()
            .filter(|r| r.criterion_id == entry.criterion_id)
            .collect();
        let selection = repo::method_catalog::selected(conn, card, &entry.criterion_id)?;
        let Some(selection) = selection else {
            if !rows.is_empty() {
                return Err(blocked(
                    "Imported or unselected methods cannot materialize current acceptance",
                ));
            }
            continue;
        };
        let option = entry
            .methods
            .iter()
            .find(|m| m.id == selection.method_id)
            .ok_or_else(|| blocked("Selected method is outside the completed catalog"))?;
        if selection.catalog_digest != catalog_digest
            || selection.method_digest != hash(option)?
            || rows.len() != 1
        {
            return Err(blocked(
                "Selected acceptance method differs from the confirmed catalog",
            ));
        }
        if option.kind == legion_contracts::workflow_board::AcceptanceMethodKind::Assurance {
            validate_assurance(rows[0])?;
            continue;
        }
        validate_mapping(conn, card, entry, option, rows[0])?;
    }
    Ok(())
}
fn validate_assurance(row: &repo::types_m2::AcEvidenceRow) -> Result<()> {
    if row.method != "automated"
        || row.command_argv_json.is_some()
        || row.acceptance_procedure_json.is_some()
        || row.procedure.is_some()
        || row.procedure_digest.is_some()
        || row.external_source.is_some()
        || serde_json::from_str::<Value>(&row.check_ids_json).ok() != Some(json!([]))
    {
        return Err(blocked(
            "Selected Assurance projection cannot substitute a Check or human procedure",
        ));
    }
    Ok(())
}

fn validate_mapping(
    conn: &Connection,
    card: &str,
    entry: &legion_contracts::workflow_board::AcceptanceMethodCatalogEntry,
    option: &legion_contracts::workflow_board::AcceptanceMethodOption,
    row: &repo::types_m2::AcEvidenceRow,
) -> Result<()> {
    let mapping = option.operational_mapping().map_err(blocked)?;
    let method = match mapping.method {
        legion_contracts::workflow_board::WorkflowBoardEvidenceMethod::Manual => "manual",
        legion_contracts::workflow_board::WorkflowBoardEvidenceMethod::External => "external",
        legion_contracts::workflow_board::WorkflowBoardEvidenceMethod::Automated
            if matches!(
                option.kind,
                legion_contracts::workflow_board::AcceptanceMethodKind::IntegrationCheck
                    | legion_contracts::workflow_board::AcceptanceMethodKind::TaskCheck
            ) =>
        {
            "automated"
        }
        legion_contracts::workflow_board::WorkflowBoardEvidenceMethod::Automated => {
            return Err(blocked("Selected route is unsupported"));
        }
    };
    let procedure = mapping
        .acceptance_procedure
        .as_ref()
        .ok_or_else(|| blocked("Selected explicit procedure is unavailable"))?;
    let checks: Vec<_> = mapping
        .check_ids
        .iter()
        .flatten()
        .map(String::as_str)
        .collect();
    let input = AcMappingInput {
        criterion_id: &entry.criterion_id,
        method,
        acceptance_procedure: Some(procedure),
        check_ids: &checks,
        command_argv: None,
        procedure: None,
        evidence_ref: None,
        external_source: mapping.external_source.as_deref(),
    };
    let expected = repo::acceptance_procedures::digest(conn, card, &input, procedure)?;
    if row.method != method
        || row.external_source != mapping.external_source
        || row.command_argv_json.is_some()
        || row.procedure.as_deref() != Some(procedure.procedure.trim())
        || row.procedure_digest.as_deref() != Some(expected.as_str())
        || row
            .acceptance_procedure_json
            .as_ref()
            .and_then(|r| serde_json::from_str::<Value>(r).ok())
            != Some(json!(procedure))
        || serde_json::from_str::<Value>(&row.check_ids_json).ok()
            != Some(json!(mapping.check_ids.as_deref().unwrap_or_default()))
    {
        return Err(blocked(
            "Active procedure projection differs from the fresh native selection",
        ));
    }
    Ok(())
}
