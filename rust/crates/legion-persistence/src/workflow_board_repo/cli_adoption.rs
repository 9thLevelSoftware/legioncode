use super::{WorkflowBoardRepoError as Error, types_m4::CliImportRow};
use legion_contracts::workflow_board::WorkflowBoardCliAdoptionDraft;
use rusqlite::Connection;

pub(crate) fn has_adoption(import: &CliImportRow) -> Result<bool, Error> {
    let value: serde_json::Value = serde_json::from_str(&import.import_provenance_json)
        .map_err(|_| blocked("CLI adoption provenance cannot be parsed"))?;
    if !value.is_object() {
        return Err(blocked(
            "CLI adoption provenance is not a structured record",
        ));
    }
    Ok(value.get("adoption").is_some())
}

pub fn require_mapped(conn: &Connection, card: &str) -> Result<(), Error> {
    let Some(import) = super::get_cli_import_by_card(conn, card)? else {
        return Ok(());
    };
    let value: serde_json::Value = serde_json::from_str(&import.import_provenance_json)
        .map_err(|_| blocked("CLI import provenance cannot be parsed"))?;
    if !value.is_object() {
        return Err(blocked("CLI import provenance is not a structured record"));
    }
    let Some(raw) = value.get("adoption") else {
        return Ok(());
    };
    let draft: WorkflowBoardCliAdoptionDraft =
        serde_json::from_value(raw.clone()).map_err(|_| {
            blocked("CLI adoption blockers are malformed or use an unsupported version")
        })?;
    if draft.source_digest != import.source_digest
        || draft.preparation_source.spec_id != import.source_cli_spec_id
        || !digest(&draft.preparation_proposal_digest)
        || !digest(&draft.authority_digest)
        || draft.adopted_by.trim().is_empty()
        || draft.adopted_at.trim().is_empty()
        || draft.artifact_identity_rule.trim().is_empty()
        || draft.blockers.is_empty()
        || draft.blockers.len() > 65
        || draft.blockers.iter().any(|blocker| {
            blocker.field.trim().is_empty()
                || blocker.code.trim().is_empty()
                || blocker.message.trim().is_empty()
        })
    {
        return Err(blocked(
            "CLI adoption blockers do not bind their source and reviewed proposal",
        ));
    }
    let first = &draft.blockers[0];
    Err(blocked(&format!(
        "CLI draft adoption requires native mapping for {} [{}]: {}",
        first.field, first.code, first.message
    )))
}

fn digest(value: &str) -> bool {
    value.strip_prefix("sha256:").is_some_and(|hex| {
        hex.len() == 64
            && hex
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    })
}
fn blocked(message: &str) -> Error {
    Error::PreconditionFailed(message.to_owned())
}
