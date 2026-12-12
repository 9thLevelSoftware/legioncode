use super::{
    Connection, DecisionKind, HistoricalDecision, OptionalExtension, PortableBaseline,
    PortableMember, Result, params,
};

pub(super) fn read_baseline(
    conn: &Connection,
    project_id: &str,
    baseline_id: String,
) -> Result<PortableBaseline> {
    let (parent_baseline_id, schema_version, digest, header_json, created_by, created_at) = conn
        .query_row(
            "SELECT parent_baseline_id, schema_version, digest, target_json, created_by, created_at
             FROM product_intent_baselines WHERE project_id = ?1 AND baseline_id = ?2",
            params![project_id, baseline_id],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                ))
            },
        )?;
    let mut stmt = conn.prepare_cached(
        "SELECT v.kind, v.member_id, v.digest, v.content_json, v.created_by, v.created_at
         FROM product_baseline_members m
         JOIN product_member_versions v USING (project_id, kind, member_id, digest)
         WHERE m.project_id = ?1 AND m.baseline_id = ?2 ORDER BY v.kind, v.member_id",
    )?;
    let members = stmt
        .query_map(params![project_id, baseline_id], |row| {
            Ok(PortableMember {
                kind: row.get(0)?,
                member_id: row.get(1)?,
                digest: row.get(2)?,
                content_json: row.get(3)?,
                created_by: row.get(4)?,
                created_at: row.get(5)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let source_project_id = read_origin(conn, project_id, &baseline_id, "creation")?;
    let submission = read_decision(conn, project_id, &baseline_id, DecisionKind::Submission)?;
    let acceptance = read_decision(conn, project_id, &baseline_id, DecisionKind::Acceptance)?;
    Ok(PortableBaseline {
        baseline_id,
        parent_baseline_id,
        schema_version,
        digest,
        header_json,
        members,
        created_by,
        created_at,
        source_project_id,
        submission,
        acceptance,
    })
}

pub(super) fn read_decision(
    conn: &Connection,
    project_id: &str,
    baseline_id: &str,
    kind: DecisionKind,
) -> Result<Option<HistoricalDecision>> {
    let (kind, query) = match kind {
        DecisionKind::Submission => (
            "submission",
            "SELECT actor_id, session_id, command_id, submitted_at, NULL
             FROM product_baseline_submissions WHERE project_id = ?1 AND baseline_id = ?2",
        ),
        DecisionKind::Acceptance => (
            "acceptance",
            "SELECT actor_id, session_id, command_id, accepted_at, digest
             FROM product_baseline_acceptances WHERE project_id = ?1 AND baseline_id = ?2",
        ),
    };
    let source_project_id = read_origin(conn, project_id, baseline_id, kind)?;
    Ok(conn
        .query_row(query, params![project_id, baseline_id], |row| {
            Ok(HistoricalDecision {
                actor_id: row.get(0)?,
                session_id: row.get(1)?,
                command_id: row.get(2)?,
                recorded_at: row.get(3)?,
                source_project_id,
                accepted_digest: row.get(4)?,
            })
        })
        .optional()?)
}

pub(super) fn read_origin(
    conn: &Connection,
    project_id: &str,
    baseline_id: &str,
    kind: &str,
) -> Result<String> {
    Ok(conn
        .query_row(
            "SELECT source_project_id FROM product_intent_origins
         WHERE project_id = ?1 AND baseline_id = ?2 AND record_kind = ?3",
            params![project_id, baseline_id, kind],
            |row| row.get(0),
        )
        .optional()?
        .unwrap_or_else(|| project_id.to_owned()))
}
