use super::{Connection, Result, digest};
use legion_contracts::workflow_board::design::{
    ProductDesignArtifactChange as Change, ProductDesignArtifactChangeKind as Kind,
    ProductDesignArtifactImpact as Impact, ProductDesignContent,
    validate_design_artifact_dependencies,
};
use rusqlite::OptionalExtension as _;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
const MAX_CONTENT: usize = 1024 * 1024;
const MAX_OUTPUT: usize = 128 * 1024;
fn unavailable(message: &str) -> Impact {
    Impact {
        changes: vec![],
        affected_artifact_ids: vec![],
        affected_requirement_ids: vec![],
        non_artifact_content_changed: false,
        complete: false,
        diagnostic: Some(message.chars().take(1024).collect()),
    }
}
fn read(
    conn: &Connection,
    project: &str,
    id: &str,
    accepted: bool,
) -> Result<Option<ProductDesignContent>> {
    let row:Option<(Option<String>,String,String,String)>=conn.query_row("SELECT CASE WHEN octet_length(content_json)<=?3 THEN content_json END,baseline_id,baseline_digest,digest FROM product_design_revisions WHERE project_id=?1 AND design_id=?2 AND (?4=0 OR accepted_at IS NOT NULL)",rusqlite::params![project,id,MAX_CONTENT,accepted],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional()?;
    let Some((Some(raw), baseline, baseline_digest, expected)) = row else {
        return Ok(None);
    };
    let Ok(content) = serde_json::from_str::<ProductDesignContent>(&raw) else {
        return Ok(None);
    };
    if digest(&(&baseline, &baseline_digest, &content))? != expected {
        return Ok(None);
    }
    Ok(Some(content))
}
pub(super) fn capture(
    conn: &Connection,
    project: &str,
    proposed: &str,
    accepted: &str,
) -> Result<Impact> {
    let Some(old) = read(conn, project, accepted, true)? else {
        return Ok(unavailable(
            "Accepted artifact comparison content is unavailable, oversized or differs from its immutable digest",
        ));
    };
    let Some(new) = read(conn, project, proposed, false)? else {
        return Ok(unavailable(
            "Proposed artifact comparison content is unavailable, oversized or differs from its immutable digest",
        ));
    };
    Ok(compare(&old, &new).unwrap_or_else(|message| unavailable(&message)))
}
fn compare(
    old: &ProductDesignContent,
    new: &ProductDesignContent,
) -> std::result::Result<Impact, String> {
    validate_design_artifact_dependencies(&old.artifacts)?;
    validate_design_artifact_dependencies(&new.artifacts)?;
    let map = |content: &ProductDesignContent| {
        content
            .artifacts
            .iter()
            .map(|a| {
                Ok((
                    a.id.clone(),
                    digest(a)
                        .map_err(|_| "Artifact identity encoding is unavailable".to_owned())?,
                ))
            })
            .collect::<std::result::Result<BTreeMap<_, _>, String>>()
    };
    let before = map(old)?;
    let after = map(new)?;
    let ids = before
        .keys()
        .chain(after.keys())
        .cloned()
        .collect::<BTreeSet<_>>();
    if ids.iter().any(|id| id.len() > 1024) {
        return Err("Artifact impact identifiers exceed the bounded presentation".into());
    }
    let changes = ids
        .iter()
        .filter_map(|id| match (before.get(id), after.get(id)) {
            (None, Some(_)) => Some((id, Kind::Added)),
            (Some(_), None) => Some((id, Kind::Removed)),
            (Some(a), Some(b)) if a != b => Some((id, Kind::Modified)),
            _ => None,
        })
        .map(|(id, change)| Change {
            artifact_id: id.clone(),
            change,
        })
        .collect::<Vec<_>>();
    let roots = changes
        .iter()
        .map(|c| c.artifact_id.clone())
        .collect::<BTreeSet<_>>();
    let mut impacted = reverse_reachable(old, &roots);
    impacted.extend(reverse_reachable(new, &roots));
    let affected_artifact_ids = impacted.difference(&roots).cloned().collect::<Vec<_>>();
    let mut requirements = BTreeSet::new();
    for artifact in old
        .artifacts
        .iter()
        .chain(&new.artifacts)
        .filter(|a| impacted.contains(&a.id))
    {
        for requirement in &artifact.requirement_ids {
            if requirement.len() > 1024
                || requirements.len() >= 200 && !requirements.contains(requirement)
            {
                return Err("Artifact impact exceeds 200 bounded requirement references".into());
            }
            requirements.insert(requirement.clone());
        }
    }
    let common_order = |content: &ProductDesignContent| {
        content
            .artifacts
            .iter()
            .filter(|a| before.contains_key(&a.id) && after.contains_key(&a.id))
            .map(|a| a.id.clone())
            .collect::<Vec<_>>()
    };
    let result = Impact {
        changes,
        affected_artifact_ids,
        affected_requirement_ids: requirements.into_iter().collect(),
        non_artifact_content_changed: old.title != new.title
            || old.areas != new.areas
            || common_order(old) != common_order(new),
        complete: true,
        diagnostic: None,
    };
    if serde_json::to_vec(&result)
        .map_err(|_| "Artifact impact encoding is unavailable".to_owned())?
        .len()
        > MAX_OUTPUT
    {
        return Err("Artifact impact exceeds its 128 KiB presentation budget".into());
    }
    Ok(result)
}
fn reverse_reachable(
    content: &ProductDesignContent,
    changed: &BTreeSet<String>,
) -> BTreeSet<String> {
    let mut reverse: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for artifact in &content.artifacts {
        for dependency in &artifact.depends_on_artifact_ids {
            reverse
                .entry(dependency.as_str())
                .or_default()
                .push(artifact.id.as_str());
        }
    }
    let mut reached = content
        .artifacts
        .iter()
        .filter(|a| changed.contains(&a.id))
        .map(|a| a.id.as_str())
        .collect::<BTreeSet<_>>();
    let mut queue = reached.iter().copied().collect::<VecDeque<_>>();
    while let Some(id) = queue.pop_front() {
        if let Some(consumers) = reverse.get(id) {
            for consumer in consumers {
                if reached.insert(*consumer) {
                    queue.push_back(*consumer);
                }
            }
        }
    }
    reached.into_iter().map(str::to_owned).collect()
}

#[cfg(test)]
#[path = "artifact_impact_tests.rs"]
mod tests;
