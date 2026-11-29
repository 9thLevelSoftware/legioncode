use super::{Result, digest, invalid, state, validation};
use legion_contracts::workflow_board::design::{ProductDesignContent, ProductDesignReview};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct PortableDesign {
    revision: u64,
    accepted_design_id: Option<String>,
    draft_design_id: Option<String>,
    revisions: Vec<DesignRevision>,
    reviews: Vec<DesignReview>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DesignRevision {
    design_id: String,
    baseline_id: String,
    baseline_digest: String,
    digest: String,
    content: ProductDesignContent,
    created_by: String,
    created_at: String,
    submitted_by: Option<String>,
    submitted_at: Option<String>,
    review: Option<ProductDesignReview>,
    accepted_by: Option<String>,
    accepted_at: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DesignReview {
    design_id: String,
    command_id: String,
    review: ProductDesignReview,
}

pub(crate) fn export(conn: &Connection, project: &str) -> Result<Option<PortableDesign>> {
    let state = state(conn, project)?;
    let mut statement=conn.prepare_cached("SELECT design_id,baseline_id,baseline_digest,digest,content_json,created_by,created_at,submitted_by,submitted_at,review_json,accepted_by,accepted_at FROM product_design_revisions WHERE project_id=?1 ORDER BY rowid")?;
    let revisions = statement
        .query_map([project], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, Option<String>>(7)?,
                row.get::<_, Option<String>>(8)?,
                row.get::<_, Option<String>>(9)?,
                row.get::<_, Option<String>>(10)?,
                row.get::<_, Option<String>>(11)?,
            ))
        })?
        .map(|row| {
            let (
                design_id,
                baseline_id,
                baseline_digest,
                digest,
                content,
                created_by,
                created_at,
                submitted_by,
                submitted_at,
                review,
                accepted_by,
                accepted_at,
            ) = row?;
            Ok(DesignRevision {
                design_id,
                baseline_id,
                baseline_digest,
                digest,
                content: serde_json::from_str(&content)?,
                created_by,
                created_at,
                submitted_by,
                submitted_at,
                review: review
                    .map(|review| serde_json::from_str(&review))
                    .transpose()?,
                accepted_by,
                accepted_at,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    if revisions.is_empty() {
        if state.revision != 0 {
            return Err(invalid("design state has no portable revisions"));
        }
        return Ok(None);
    }
    let mut statement=conn.prepare_cached("SELECT design_id,command_id,review_json FROM product_design_reviews WHERE project_id=?1 ORDER BY rowid")?;
    let reviews = statement
        .query_map([project], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?
        .map(|row| {
            let (design_id, command_id, review) = row?;
            Ok(DesignReview {
                design_id,
                command_id,
                review: serde_json::from_str(&review)?,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let value = PortableDesign {
        revision: state.revision,
        accepted_design_id: state.accepted,
        draft_design_id: state.draft,
        revisions,
        reviews,
    };
    validate(conn, project, &value)?;
    Ok(Some(value))
}

fn validate_review(review: &ProductDesignReview) -> Result<()> {
    if review
        .downstream_impact_digest
        .as_ref()
        .is_some_and(|value| {
            value.strip_prefix("sha256:").is_none_or(|hash| {
                hash.len() != 64
                    || !hash
                        .bytes()
                        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
            })
        })
    {
        return Err(invalid(
            "invalid historical Design downstream impact digest",
        ));
    }
    validation::require_text("review author", &review.reviewed_by)?;
    validation::require_text("review time", &review.reviewed_at)?;
    validation::validate_review(&review.content)
}

fn validate(conn: &Connection, project: &str, value: &PortableDesign) -> Result<()> {
    let minimum_revision = value.revisions.len()
        + value.reviews.len()
        + value
            .revisions
            .iter()
            .filter(|row| row.submitted_at.is_some())
            .count()
        + value
            .revisions
            .iter()
            .filter(|row| row.accepted_at.is_some())
            .count();
    if value.revision < u64::try_from(minimum_revision).unwrap_or(u64::MAX)
        || value.revisions.is_empty()
        || value.revisions.len() > 100
        || value.reviews.len() > 1000
        || serde_json::to_vec(value)?.len() > 16 * 1024 * 1024
    {
        return Err(invalid(
            "portable design exceeds bounded history or has no revision",
        ));
    }
    let accepted = value
        .revisions
        .iter()
        .rev()
        .find(|row| row.accepted_at.is_some())
        .map(|row| &row.design_id);
    let draft = value
        .revisions
        .last()
        .filter(|row| row.accepted_at.is_none())
        .map(|row| &row.design_id);
    if value.accepted_design_id.as_ref() != accepted || value.draft_design_id.as_ref() != draft {
        return Err(invalid(
            "portable design state does not match its ordered history",
        ));
    }
    let mut ids = BTreeSet::new();
    for row in &value.revisions {
        for text in [&row.design_id, &row.created_by, &row.created_at] {
            validation::require_text("design provenance", text)?;
        }
        if !ids.insert(&row.design_id) {
            return Err(invalid("duplicate portable design identity"));
        }
        validate_revision(conn, project, value, row)?;
    }
    let mut commands = BTreeSet::new();
    for review in &value.reviews {
        validation::require_text("review command ID", &review.command_id)?;
        if !ids.contains(&review.design_id) || !commands.insert(&review.command_id) {
            return Err(invalid(
                "portable review has unknown design or duplicate identity",
            ));
        }
        validate_review(&review.review)?;
    }
    if let Some(id) = &value.accepted_design_id
        && !value
            .revisions
            .iter()
            .any(|row| &row.design_id == id && row.accepted_at.is_some())
    {
        return Err(invalid("portable accepted design pointer is invalid"));
    }
    if let Some(id) = &value.draft_design_id
        && !value
            .revisions
            .iter()
            .any(|row| &row.design_id == id && row.accepted_at.is_none())
    {
        return Err(invalid("portable draft design pointer is invalid"));
    }
    Ok(())
}

fn validate_revision(
    conn: &Connection,
    project: &str,
    value: &PortableDesign,
    row: &DesignRevision,
) -> Result<()> {
    validation::validate_bounds(&row.content)?;
    let baseline =
        crate::product_target_repo::get_accepted_product_baseline(conn, project, &row.baseline_id)?
            .ok_or_else(|| invalid("portable design baseline is not accepted intent"))?;
    if baseline.digest != row.baseline_digest
        || row.digest != digest(&(&row.baseline_id, &row.baseline_digest, &row.content))?
    {
        return Err(invalid(
            "portable design content or baseline identity changed",
        ));
    }
    if row.submitted_by.is_some() != row.submitted_at.is_some()
        || row.accepted_by.is_some() != row.accepted_at.is_some()
    {
        return Err(invalid("incomplete portable design attribution"));
    }
    for text in [
        &row.submitted_by,
        &row.submitted_at,
        &row.accepted_by,
        &row.accepted_at,
    ]
    .into_iter()
    .flatten()
    {
        validation::require_text("design attribution", text)?;
    }
    let issues = validation::structural_issues(&row.content, &baseline.target);
    if row.submitted_at.is_some() && !issues.is_empty() {
        return Err(invalid("submitted portable design is structurally invalid"));
    }
    if let Some(review) = &row.review {
        validate_review(review)?;
        if row.submitted_at.is_none()
            || value
                .reviews
                .iter()
                .rev()
                .find(|review| review.design_id == row.design_id)
                .map(|review| &review.review)
                != Some(review)
        {
            return Err(invalid(
                "portable design review history does not match its revision",
            ));
        }
    } else if value
        .reviews
        .iter()
        .any(|review| review.design_id == row.design_id)
    {
        return Err(invalid("portable design omitted its latest review"));
    }
    if row.accepted_at.is_some()
        && (row.submitted_at.is_none()
            || row.review.as_ref().is_none_or(|review| {
                review
                    .content
                    .findings
                    .iter()
                    .any(|finding| finding.blocking)
            }))
    {
        return Err(invalid(
            "accepted portable design requires a nonblocking submitted review",
        ));
    }
    Ok(())
}

pub(crate) fn restore(conn: &Connection, project: &str, value: &PortableDesign) -> Result<()> {
    validate(conn, project, value)?;
    for row in &value.revisions {
        conn.execute("INSERT INTO product_design_revisions(project_id,design_id,baseline_id,baseline_digest,digest,content_json,created_by,created_at,submitted_by,submitted_at,review_json,accepted_by,accepted_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",params![project,row.design_id,row.baseline_id,row.baseline_digest,row.digest,serde_json::to_string(&row.content)?,row.created_by,row.created_at,row.submitted_by,row.submitted_at,row.review.as_ref().map(serde_json::to_string).transpose()?,row.accepted_by,row.accepted_at])?;
    }
    for review in &value.reviews {
        conn.execute("INSERT INTO product_design_reviews(project_id,design_id,command_id,review_json) VALUES(?1,?2,?3,?4)",params![project,review.design_id,review.command_id,serde_json::to_string(&review.review)?])?;
    }
    conn.execute("INSERT INTO product_design_state(project_id,revision,accepted_design_id,draft_design_id) VALUES(?1,?2,?3,?4)",params![project,value.revision,value.accepted_design_id,value.draft_design_id])?;
    Ok(())
}
