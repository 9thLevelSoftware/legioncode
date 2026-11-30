//! Design drafts, review records, and acceptance bound to exact product intent.

mod artifact_impact;
mod downstream_impact;
pub(crate) mod portability;
mod validation;

use legion_contracts::workflow_board::design::{
    ProductDesignAction, ProductDesignCommandInput, ProductDesignContent, ProductDesignReview,
    ProductDesignRevision, ProductDesignSnapshot,
};
use legion_contracts::workflow_board::product::ProductTargetStatus;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use uuid::Uuid;

use crate::product_target_repo::{ProductTargetError as Error, get_accepted_product_baseline};
use crate::workflow_board_repo::WriteTx;

type Result<T> = std::result::Result<T, Error>;

#[derive(Default)]
struct State {
    revision: u64,
    accepted: Option<String>,
    draft: Option<String>,
}

fn state(conn: &Connection, project: &str) -> Result<State> {
    Ok(conn.query_row(
        "SELECT revision, accepted_design_id, draft_design_id FROM product_design_state WHERE project_id = ?1",
        [project], |row| Ok(State { revision: row.get(0)?, accepted: row.get(1)?, draft: row.get(2)? }),
    ).optional()?.unwrap_or_default())
}

fn current_baseline(conn: &Connection, project: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT accepted_baseline_id FROM product_target_state WHERE project_id = ?1",
            [project],
            |row| row.get(0),
        )
        .optional()?
        .flatten())
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AcceptedDesignIdentity {
    pub design_id: String,
    pub digest: String,
    pub baseline_id: String,
}

pub fn get_current_accepted_design_identity(
    conn: &Connection,
    project: &str,
) -> Result<Option<AcceptedDesignIdentity>> {
    Ok(conn.query_row(
        "SELECT r.design_id, r.digest, r.baseline_id FROM product_design_state s
         JOIN product_design_revisions r ON r.project_id = s.project_id AND r.design_id = s.accepted_design_id
         JOIN product_target_state p ON p.project_id = s.project_id AND p.accepted_baseline_id = r.baseline_id
         WHERE s.project_id = ?1 AND r.accepted_at IS NOT NULL",
        [project], |row| Ok(AcceptedDesignIdentity {
            design_id: row.get(0)?, digest: row.get(1)?, baseline_id: row.get(2)?,
        }),
    ).optional()?)
}

pub fn get_design_revision(conn: &Connection, project: &str) -> Result<u64> {
    Ok(state(conn, project)?.revision)
}

pub fn get_design(conn: &Connection, project: &str) -> Result<ProductDesignSnapshot> {
    let tx = WriteTx::begin(conn)?;
    let state = state(conn, project)?;
    let baseline = current_baseline(conn, project)?;
    let result = ProductDesignSnapshot {
        project_id: project.to_owned(),
        revision: state.revision,
        accepted: state
            .accepted
            .as_deref()
            .map(|id| read_revision(conn, project, id, baseline.as_deref()))
            .transpose()?,
        draft: state
            .draft
            .as_deref()
            .map(|id| read_revision(conn, project, id, baseline.as_deref()))
            .transpose()?,
        downstream_impact: state
            .draft
            .as_deref()
            .map(|id| downstream_impact::capture(conn, project, id))
            .transpose()?,
        current_baseline_id: baseline,
    };
    tx.commit()?;
    Ok(result)
}

fn read_revision(
    conn: &Connection,
    project: &str,
    id: &str,
    current: Option<&str>,
) -> Result<ProductDesignRevision> {
    let mut revision = conn.query_row(
        "SELECT design_id, digest, baseline_id, baseline_digest, content_json, created_by, created_at,
                submitted_at, review_json, accepted_by, accepted_at
         FROM product_design_revisions WHERE project_id = ?1 AND design_id = ?2",
        params![project, id], |row| {
            let content: String = row.get(4)?;
            let review: Option<String> = row.get(8)?;
            let submitted: Option<String> = row.get(7)?;
            let accepted_at: Option<String> = row.get(10)?;
            Ok((ProductDesignRevision {
                design_id: row.get(0)?, digest: row.get(1)?, baseline_id: row.get(2)?, baseline_digest: row.get(3)?,
                baseline_current: false, status: if accepted_at.is_some() { ProductTargetStatus::Accepted } else if submitted.is_some() { ProductTargetStatus::InReview } else { ProductTargetStatus::Draft },
                content: ProductDesignContent { title: String::new(), areas: Vec::new(), artifacts: Vec::new() },
                structural_issues: Vec::new(), review: None, created_by: row.get(5)?, created_at: row.get(6)?,
                accepted_by: row.get(9)?, accepted_at,
            }, content, review))
        },
    )?;
    revision.0.content = serde_json::from_str(&revision.1)?;
    revision.0.review = revision
        .2
        .as_deref()
        .map(serde_json::from_str)
        .transpose()?;
    revision.0.baseline_current = current == Some(revision.0.baseline_id.as_str());
    let baseline = get_accepted_product_baseline(conn, project, &revision.0.baseline_id)?
        .ok_or_else(|| invalid("design product baseline is unavailable"))?;
    revision.0.structural_issues =
        validation::structural_issues(&revision.0.content, &baseline.target);
    Ok(revision.0)
}

pub fn apply_design_command(
    conn: &Connection,
    input: &ProductDesignCommandInput,
    actor: &str,
    session: &str,
    now: &str,
) -> Result<ProductDesignSnapshot> {
    apply_design_command_with_source_validation(conn, input, actor, session, now, &mut |content| {
        if content
            .artifacts
            .iter()
            .any(|artifact| !artifact.source_inputs.is_empty())
        {
            return Err(Error::InvalidInput(
                "Typed design source inputs require the owning workspace verifier".to_owned(),
            ));
        }
        Ok(())
    })
}

pub fn apply_design_command_with_source_validation(
    conn: &Connection,
    input: &ProductDesignCommandInput,
    actor: &str,
    session: &str,
    now: &str,
    verify: &mut dyn FnMut(&ProductDesignContent) -> Result<()>,
) -> Result<ProductDesignSnapshot> {
    for (name, value) in [
        ("command ID", input.command_id.as_str()),
        ("actor", actor),
        ("session", session),
        ("timestamp", now),
    ] {
        validation::require_text(name, value)?;
    }
    let request_digest = digest(&(input, actor, session))?;
    let project = input.project_id.as_str();
    let tx = WriteTx::begin(conn)?;
    if let Some((prior_digest, response)) = conn.query_row(
        "SELECT request_digest, response_json FROM product_design_command_receipts WHERE project_id = ?1 AND command_id = ?2",
        params![project, input.command_id], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
    ).optional()? {
        if prior_digest != request_digest { return Err(Error::CommandConflict { command_id: input.command_id.clone() }); }
        return Ok(serde_json::from_str(&response)?);
    }
    let mut state = state(conn, project)?;
    if state.revision != input.expected_revision {
        return Err(Error::RevisionConflict {
            expected_revision: input.expected_revision,
            actual_revision: state.revision,
        });
    }
    let baseline = current_baseline(conn, project)?;
    if baseline != input.expected_baseline_id {
        return Err(Error::BaselineConflict {
            expected_baseline_id: input.expected_baseline_id.clone(),
            actual_baseline_id: baseline,
        });
    }
    apply_action(
        conn,
        input,
        actor,
        now,
        &mut state,
        baseline.as_deref(),
        verify,
    )?;
    conn.execute(
        "INSERT INTO product_design_state (project_id, revision, accepted_design_id, draft_design_id) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(project_id) DO UPDATE SET revision = excluded.revision, accepted_design_id = excluded.accepted_design_id, draft_design_id = excluded.draft_design_id",
        params![project, state.revision + 1, state.accepted, state.draft],
    )?;
    let result = get_design(conn, project)?;
    conn.execute(
        "INSERT INTO product_design_command_receipts VALUES (?1, ?2, ?3, ?4)",
        params![
            project,
            input.command_id,
            request_digest,
            serde_json::to_string(&result)?
        ],
    )?;
    tx.commit()?;
    Ok(result)
}

fn apply_action(
    conn: &Connection,
    input: &ProductDesignCommandInput,
    actor: &str,
    now: &str,
    state: &mut State,
    baseline: Option<&str>,
    verify: &mut dyn FnMut(&ProductDesignContent) -> Result<()>,
) -> Result<()> {
    let project = input.project_id.as_str();
    if let ProductDesignAction::SaveDraft { content } = &input.action {
        validation::validate_bounds(content)?;
        let baseline = baseline
            .ok_or_else(|| invalid("accept a product baseline before drafting its design"))?;
        let target = get_accepted_product_baseline(conn, project, baseline)?
            .ok_or_else(|| invalid("accepted baseline is unavailable"))?;
        verify(content)?;
        let id = format!("design-{}", Uuid::new_v4().simple());
        conn.execute("INSERT INTO product_design_revisions (project_id, design_id, baseline_id, baseline_digest, digest, content_json, created_by, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)", params![project, id, baseline, target.digest, digest(&(baseline, &target.digest, content))?, serde_json::to_string(content)?, actor, now])?;
        state.draft = Some(id);
        return Ok(());
    }
    let (id, expected_digest) = match &input.action {
        ProductDesignAction::SubmitDraft { design_id } => (design_id, None),
        ProductDesignAction::RecordReview {
            design_id, digest, ..
        }
        | ProductDesignAction::AcceptDesign { design_id, digest } => (design_id, Some(digest)),
        ProductDesignAction::SaveDraft { .. } => unreachable!(),
    };
    if state.draft.as_ref() != Some(id) {
        return Err(invalid("only the current design draft can advance"));
    }
    let revision = read_revision(conn, project, id, baseline)?;
    if !revision.baseline_current {
        return Err(invalid(
            "the product baseline changed; save and review a revised design",
        ));
    }
    if expected_digest.is_some_and(|expected| expected != &revision.digest) {
        return Err(invalid("design digest changed; review the exact draft"));
    }
    verify(&revision.content)?;
    advance_revision(conn, input, actor, now, state, &revision)
}

fn advance_revision(
    conn: &Connection,
    input: &ProductDesignCommandInput,
    actor: &str,
    now: &str,
    state: &mut State,
    revision: &ProductDesignRevision,
) -> Result<()> {
    let project = input.project_id.as_str();
    let id = &revision.design_id;
    match &input.action {
        ProductDesignAction::SubmitDraft { .. } => {
            if revision.status != ProductTargetStatus::Draft {
                return Err(invalid("design is already submitted"));
            }
            if !revision.structural_issues.is_empty() {
                return Err(invalid(&revision.structural_issues.join("; ")));
            }
            conn.execute("UPDATE product_design_revisions SET submitted_by = ?3, submitted_at = ?4 WHERE project_id = ?1 AND design_id = ?2", params![project, id, actor, now])?;
        }
        ProductDesignAction::RecordReview {
            review,
            expected_downstream_impact_digest,
            ..
        } => {
            if revision.status != ProductTargetStatus::InReview {
                return Err(invalid("submit the design before recording review"));
            }
            validation::validate_review(review)?;
            let review = ProductDesignReview {
                content: review.clone(),
                reviewed_by: actor.to_owned(),
                reviewed_at: now.to_owned(),
                downstream_impact_digest: Some(downstream_impact::require_inspected(
                    conn,
                    project,
                    id,
                    expected_downstream_impact_digest.as_deref(),
                )?),
            };
            conn.execute("INSERT INTO product_design_reviews (project_id, design_id, command_id, review_json) VALUES (?1, ?2, ?3, ?4)", params![project, id, input.command_id, serde_json::to_string(&review)?])?;
            conn.execute("UPDATE product_design_revisions SET review_json = ?3 WHERE project_id = ?1 AND design_id = ?2", params![project, id, serde_json::to_string(&review)?])?;
        }
        ProductDesignAction::AcceptDesign { .. } => {
            if revision.status != ProductTargetStatus::InReview {
                return Err(invalid("only a submitted design can be accepted"));
            }
            let review = revision.review.as_ref().ok_or_else(|| {
                invalid("record a scoped semantic review before accepting the design")
            })?;
            if !revision.structural_issues.is_empty()
                || review
                    .content
                    .findings
                    .iter()
                    .any(|finding| finding.blocking)
            {
                return Err(invalid(
                    "resolve structural issues and blocking review findings before accepting the design",
                ));
            }
            downstream_impact::require_review_current(conn, project, id, review)?;
            conn.execute("UPDATE product_design_revisions SET accepted_by = ?3, accepted_at = ?4 WHERE project_id = ?1 AND design_id = ?2", params![project, id, actor, now])?;
            if state
                .accepted
                .as_deref()
                .is_some_and(|accepted| accepted != id)
            {
                invalidate_linked_design_plans(conn, project, now)?;
            }
            state.accepted = Some(id.clone());
            state.draft = None;
        }
        ProductDesignAction::SaveDraft { .. } => unreachable!(),
    }
    Ok(())
}

fn invalidate_linked_design_plans(conn: &Connection, project: &str, now: &str) -> Result<()> {
    let cards = conn
        .prepare_cached(
        "SELECT c.card_id FROM workflow_board_cards c
         WHERE c.project_id = ?1 AND c.archived_at IS NULL
           AND (c.system_design_required = 1 OR EXISTS (
               SELECT 1 FROM product_card_capabilities l WHERE l.card_id = c.card_id AND l.project_id = c.project_id
           )) ORDER BY c.card_id",
        )?
        .query_map([project], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for card in cards {
        crate::workflow_board_repo::invalidate_plan_approval(
            conn,
            &card,
            "product_design_changed",
            now,
        )?;
    }
    Ok(())
}

fn digest(value: &impl Serialize) -> Result<String> {
    Ok(
        crate::workflow_board_repo::invalidation_digests::compute_prefixed_sha256(
            &serde_json::to_vec(value)?,
        ),
    )
}

fn invalid(message: &str) -> Error {
    Error::InvalidTransition(message.to_owned())
}
