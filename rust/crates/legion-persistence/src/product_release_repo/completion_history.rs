use std::collections::BTreeSet;

use legion_contracts::workflow_board::release::ProductReleaseCandidate;
use rusqlite::{Connection, params};

use super::super::{Result, read_candidate};

const HISTORY_LIMIT: usize = 64;

pub(super) struct History {
    pub candidates: Vec<ProductReleaseCandidate>,
    pub truncated: bool,
}

pub(super) fn read(
    conn: &Connection,
    project: &str,
    current: Option<&ProductReleaseCandidate>,
) -> Result<History> {
    let mut history = History {
        candidates: Vec::new(),
        truncated: false,
    };
    let Some(current) = current.filter(|value| value.baseline_current) else {
        return Ok(history);
    };
    let Some(profile) = profile(current)? else {
        return Ok(history);
    };
    let mut query = conn.prepare_cached(
        "SELECT candidate_id FROM product_release_candidates
        WHERE project_id=?1 AND baseline_id=?2 AND baseline_digest=?3 AND candidate_id<>?4
          AND json_extract(content_json,'$.artifactIdentity')=?5
          AND json_extract(content_json,'$.sourceIdentity')=?6
          AND json_extract(content_json,'$.destination')=?7
        ORDER BY rowid DESC LIMIT ?8",
    )?;
    let ids = query
        .query_map(
            params![
                project,
                current.baseline_id,
                current.baseline_digest,
                current.candidate_id,
                current.content.artifact_identity,
                current.content.source_identity,
                current.content.destination,
                HISTORY_LIMIT + 1
            ],
            |row| row.get::<_, String>(0),
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    history.truncated = ids.len() > HISTORY_LIMIT;
    for id in ids.into_iter().take(HISTORY_LIMIT) {
        let candidate = read_candidate(conn, project, &id, Some(&current.baseline_id))?;
        if self::profile(&candidate)?.as_ref() == Some(&profile) {
            history.candidates.push(candidate);
        }
    }
    Ok(history)
}

fn profile(candidate: &ProductReleaseCandidate) -> Result<Option<BTreeSet<String>>> {
    if candidate
        .content
        .criteria
        .iter()
        .any(|criterion| !criterion.access_ready && criterion.access_setup.is_none())
    {
        return Ok(None);
    }
    candidate
        .content
        .criteria
        .iter()
        .filter_map(|criterion| criterion.access_setup.as_ref())
        .map(serde_json::to_string)
        .collect::<std::result::Result<BTreeSet<_>, _>>()
        .map(Some)
        .map_err(Into::into)
}
