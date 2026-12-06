use super::{CardRow, Connection, Result, digest, origins, state};
use legion_contracts::workflow_board::{
    WorkflowBoardReviewRemediationObligation as Obligation,
    WorkflowBoardReviewRemediationSnapshot as Snapshot,
};
fn summary(value: &str) -> Option<String> {
    if value
        .as_bytes()
        .windows(3)
        .any(|w| w[0].is_ascii_alphabetic() && w[1] == b':' && matches!(w[2], b'/' | b'\\'))
        || value
            .split_whitespace()
            .any(|word| word.starts_with('/') || word.starts_with("\\\\"))
    {
        return None;
    }
    Some(value.chars().take(1024).collect())
}
pub fn snapshot(
    conn: &Connection,
    card: &CardRow,
    source: &str,
    snapshot: &str,
) -> Result<Snapshot> {
    let context = state::context(conn, card, Some(source), Some(snapshot))?;
    let mut obligations = Vec::new();
    let mut identities = Vec::new();
    for origin in origins(conn, &card.card_id)? {
        let head = state::head(conn, &card.card_id, &origin.finding_id)?;
        let current = match &head {
            Some((fact, invalidated)) => {
                state::current(conn, card, &origin, &context, fact, *invalidated)?
            }
            None => false,
        };
        identities.push((
            digest(&origin)?,
            head.as_ref()
                .map(|(f, _)| f.qualification.qualification_digest.clone()),
            current,
        ));
        obligations.push(Obligation {
            finding_id: origin.finding_id,
            origin_review_id: origin.origin_review_id,
            origin_finding_digest: digest(&origin.finding_json)?,
            summary: summary(&origin.summary),
            severity: Some(origin.severity),
            status: if current {
                "qualified"
            } else if origin.recovery_reason.is_some() {
                "recoveryPending"
            } else {
                "pending"
            }
            .into(),
            reason: if current {
                None
            } else {
                origin.recovery_reason.or_else(|| {
                    Some(
                        "Explicit current remediation evidence or approved disposition is required"
                            .into(),
                    )
                })
            },
            qualification: head.map(|(fact, _)| fact.qualification),
        });
    }
    Ok(Snapshot {
        card_revision: u64::try_from(card.revision)
            .map_err(|_| super::blocked("Invalid card revision"))?,
        subject_digest: digest(&(context, identities))?,
        obligations,
    })
}
pub fn pending(conn: &Connection, card: &str) -> Result<Vec<(String, String)>> {
    let card = super::super::cards::load_card_row(conn, card)?;
    let context = state::inferred_context(conn, &card)?;
    let mut pending = Vec::new();
    for origin in origins(conn, &card.card_id)? {
        let current = match state::head(conn, &card.card_id, &origin.finding_id)? {
            Some((fact, invalidated)) => {
                state::current(conn, &card, &origin, &context, &fact, invalidated)?
            }
            None => false,
        };
        if !current {
            pending.push((origin.finding_id,origin.recovery_reason.unwrap_or_else(||"Native finding requires explicit current remediation evidence or approved disposition".into())));
        }
    }
    Ok(pending)
}
