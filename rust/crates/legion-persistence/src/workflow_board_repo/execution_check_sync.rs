//! Automated AC evidence synchronization when snapshot-bound planned checks finish.

use rusqlite::{Connection, OptionalExtension as _, params};

use super::WorkflowBoardRepoError;
use super::acceptance_procedures::{AutomaticPredicate, automatic_predicate};

pub(crate) fn sync_automated_ac_evidence(
    conn: &Connection,
    card_id: &str,
    snapshot_digest: &str,
    now: &str,
) -> Result<(), WorkflowBoardRepoError> {
    let rows = automated_rows(conn, card_id)?;

    for (criterion_id, check_ids_json, procedure) in rows {
        if !super::method_catalog::checks_current(conn, card_id, &criterion_id, &check_ids_json)? {
            continue;
        }
        let predicate = automatic_predicate(procedure.as_deref())?;
        if matches!(predicate, AutomaticPredicate::CheckObservation) {
            continue;
        }
        if matches!(predicate, AutomaticPredicate::Unsupported) {
            conn.execute("UPDATE workflow_board_ac_evidence SET status='pending',observed_procedure_digest=NULL,observed_boundary=NULL WHERE card_id=?1 AND criterion_id=?2",params![card_id,criterion_id]).map_err(|source|WorkflowBoardRepoError::Sqlite{operation:"unsupported_acceptance_predicate",source})?;
            continue;
        }
        let check_ids: Vec<String> = serde_json::from_str(&check_ids_json).unwrap_or_default();
        if check_ids.is_empty() {
            continue;
        }
        let mut any_failed = false;
        let mut all_passed = true;
        for cid in &check_ids {
            let status = linked_check_status(conn, card_id, cid, snapshot_digest, &predicate)?;
            match status.as_deref() {
                Some("passed") => {}
                Some("failed") => {
                    any_failed = true;
                    all_passed = false;
                }
                _ => all_passed = false,
            }
        }
        let next_ac_status = if any_failed {
            Some("fail")
        } else if all_passed {
            Some("pass")
        } else {
            None
        };
        if let Some(next_status) = next_ac_status {
            let observation = match predicate {
                AutomaticPredicate::ExitCode => {
                    Some("Approved linked commands observed with explicit exit-code predicate")
                }
                AutomaticPredicate::StdoutDigest(_) if next_status == "pass" => Some(
                    "Linked checks exited zero and their complete stdout matched the approved bytes",
                ),
                AutomaticPredicate::StdoutDigest(_) => Some(
                    "A linked check exited nonzero or its complete stdout differed from the approved bytes",
                ),
                _ => None,
            };
            conn.execute(
                "UPDATE workflow_board_ac_evidence
                 SET status = ?3,
                     product_snapshot_digest = ?4,
                     stale_reason = NULL,
                     observed_by = 'automated_check',
                     observed_at = ?5,
                     updated_at = ?5,
                     observed_procedure_digest = procedure_digest,
                     observed_boundary = CASE WHEN acceptance_procedure_json IS NOT NULL THEN 'real' ELSE NULL END,
                     observation_note = COALESCE(?6, observation_note)
                 WHERE card_id = ?1 AND criterion_id = ?2",
                params![card_id, criterion_id, next_status, snapshot_digest, now, observation],
            )
            .map_err(|source| WorkflowBoardRepoError::Sqlite {
                operation: "update_automated_ac_status",
                source,
            })?;
            if procedure.is_some() {
                super::acceptance_procedures::append_fact(
                    conn,
                    card_id,
                    &criterion_id,
                    &format!("acceptance:{}", uuid::Uuid::new_v4().simple()),
                    "automated_check",
                    now,
                )?;
            }
        }
    }
    Ok(())
}

fn linked_check_status(
    conn: &Connection,
    card_id: &str,
    check_id: &str,
    snapshot_digest: &str,
    predicate: &AutomaticPredicate,
) -> Result<Option<String>, WorkflowBoardRepoError> {
    let result = if matches!(predicate, AutomaticPredicate::Legacy) {
        conn.query_row(
            "SELECT status FROM workflow_board_planned_checks
             WHERE card_id=?1 AND check_id=?2 AND COALESCE(product_snapshot_digest, '')=?3",
            params![card_id, check_id, snapshot_digest],
            |row| row.get(0),
        )
        .optional()
    } else {
        let expected_stdout = match predicate {
            AutomaticPredicate::StdoutDigest(digest) => Some(digest.as_str()),
            _ => None,
        };
        conn.query_row(
            "SELECT CASE
                WHEN ?4 IS NULL THEN p.status
                WHEN c.stdout_digest IS NULL OR r.exit_code IS NULL THEN NULL
                WHEN p.status='passed' AND c.stdout_digest!=?4 THEN 'failed'
                ELSE p.status
             END
             FROM workflow_board_planned_checks p
             JOIN workflow_board_check_receipts r
               ON r.id=p.last_receipt_id AND r.card_id=p.card_id AND r.check_id=p.check_id
             JOIN workflow_board_check_source_captures c ON c.receipt_id=r.id AND c.capture_version=1
             JOIN workflow_board_cards card ON card.card_id=p.card_id
             WHERE p.card_id=?1 AND p.check_id=?2 AND p.product_snapshot_digest=?3
               AND r.snapshot_digest=?3 AND r.argv_json=p.argv_json
               AND r.plan_digest=card.plan_digest AND r.spec_digest=card.spec_digest
               AND (p.status!='passed' OR r.exit_code=0)
               AND EXISTS(SELECT 1 FROM workflow_board_approvals a
                          WHERE a.card_id=card.card_id AND a.gate='plan' AND a.status='valid'
                            AND a.artifact_digest=card.plan_digest)",
            params![card_id, check_id, snapshot_digest, expected_stdout],
            |row| row.get::<_, Option<String>>(0),
        ).optional().map(Option::flatten)
    };
    result.map_err(|source| WorkflowBoardRepoError::Sqlite {
        operation: "lookup_linked_check_status",
        source,
    })
}

fn automated_rows(
    conn: &Connection,
    card_id: &str,
) -> Result<Vec<(String, String, Option<String>)>, WorkflowBoardRepoError> {
    let mut ac_stmt = conn
        .prepare(
            "SELECT criterion_id, check_ids_json, acceptance_procedure_json
             FROM workflow_board_ac_evidence
             WHERE card_id = ?1 AND method = 'automated'",
        )
        .map_err(|source| WorkflowBoardRepoError::Sqlite {
            operation: "prepare_automated_ac_sync",
            source,
        })?;
    ac_stmt
        .query_map(params![card_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
            ))
        })
        .map_err(|source| WorkflowBoardRepoError::Sqlite {
            operation: "query_automated_ac_sync",
            source,
        })?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|source| WorkflowBoardRepoError::Sqlite {
            operation: "collect_automated_ac_sync",
            source,
        })
}
