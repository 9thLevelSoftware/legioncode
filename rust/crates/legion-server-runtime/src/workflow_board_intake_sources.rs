#[path = "workflow_board_intake_source_reader.rs"]
mod reader;
use crate::workflow_board_fs::validate_safe_card_id;
use crate::workflow_board_intake::BROWNFIELD_PROBES;
use crate::workflow_board_types::internal;
use legion_contracts::ids::{ProjectId, WorkflowCardId};
use legion_contracts::workflow_board::{
    WorkflowBoardGetCardInput, WorkflowBoardIntakeSourceAssessment as Assessment,
    WorkflowBoardIntakeSourceAssessmentRow as Row, WorkflowBoardIntakeSourceBoundary as Boundary,
    WorkflowBoardIntakeSourceStatus as Status,
    WorkflowBoardIntakeSourceUnavailableReason as Reason, WorkflowBoardObservedSource,
    WorkflowBoardRequestError as Error, WorkflowBoardRequestErrorCode as Code,
};
use legion_orchestrator::Orchestrator;
use legion_persistence::project_store::find_project_by_id_or_workspace;
use rusqlite::OptionalExtension as _;
use std::collections::BTreeSet;
use std::path::PathBuf;
#[derive(Clone, PartialEq, Eq)]
struct Snapshot {
    project: String,
    revision: i64,
    spec_digest: Option<String>,
    spec_json: String,
    root: PathBuf,
}
fn snapshot(orchestrator: &Orchestrator, card: &str) -> Result<Snapshot, Error> {
    let conn = orchestrator
        .sink()
        .db()
        .lock()
        .map_err(|_| internal("Database lock poisoned"))?;
    snapshot_conn(&conn, card)
}
fn snapshot_conn(conn: &rusqlite::Connection, card: &str) -> Result<Snapshot, Error> {
    let (project_id,revision,spec_digest,spec_json):(String,i64,Option<String>,String)=conn.query_row("SELECT project_id,revision,spec_digest,spec_json FROM workflow_board_cards WHERE card_id=?1",[card],|row|Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?))).optional().map_err(|_|internal("Cannot load captured intake snapshot"))?.ok_or_else(||Error::new(Code::CardNotFound,"Intake card is missing"))?;
    let project = find_project_by_id_or_workspace(conn, &project_id)
        .map_err(|_| internal("Cannot resolve registered intake project"))?
        .ok_or_else(|| {
            Error::new(
                Code::ProjectNotFound,
                "Registered intake project is missing",
            )
        })?;
    if project.id != project_id || !project.is_active() {
        return Err(Error::new(
            Code::ProjectNotFound,
            "Exact active registered intake project is missing",
        ));
    }
    Ok(Snapshot {
        project: project_id,
        revision,
        spec_digest,
        spec_json,
        root: PathBuf::from(project.workspace_root),
    })
}
fn captured(raw: &str) -> Result<Vec<WorkflowBoardObservedSource>, Error> {
    let raw: serde_json::Value = serde_json::from_str(raw)
        .map_err(|_| Error::new(Code::InvalidInput, "Stored intake evidence is malformed"))?;
    let Some(analysis) = raw.get("intakeAnalysis").filter(|v| !v.is_null()) else {
        return Ok(vec![]);
    };
    if !analysis.is_object() {
        return Err(Error::new(
            Code::InvalidInput,
            "Stored intake evidence is malformed",
        ));
    }
    let Some(sources) = analysis.get("observedSources") else {
        return Ok(vec![]);
    };
    if sources.as_array().is_none_or(|rows| rows.len() > 6) {
        return Err(Error::new(
            Code::InvalidInput,
            "Stored intake evidence exceeds the six root probes",
        ));
    }
    let rows: Vec<WorkflowBoardObservedSource> = serde_json::from_value(sources.clone())
        .map_err(|_| Error::new(Code::InvalidInput, "Stored intake evidence is malformed"))?;
    let mut seen = BTreeSet::new();
    for row in &rows {
        if !BROWNFIELD_PROBES.contains(&row.path.as_str())
            || !seen.insert(&row.path)
            || !row.digest.strip_prefix("sha256:").is_some_and(|hex| {
                hex.len() == 64
                    && hex
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            })
        {
            return Err(Error::new(
                Code::InvalidInput,
                "Stored intake evidence has an invalid or duplicate root probe",
            ));
        }
    }
    Ok(rows)
}
pub(crate) fn assess(
    orchestrator: &Orchestrator,
    input: &WorkflowBoardGetCardInput,
) -> Result<Assessment, Error> {
    measure(orchestrator, input).map(|(assessment, _)| assessment)
}
pub(crate) struct SourceBasis {
    card: String,
    snapshot: Snapshot,
    root: Option<Result<reader::Root, Reason>>,
}
impl SourceBasis {
    pub(crate) fn require_current(&self, conn: &rusqlite::Connection) -> Result<(), Error> {
        self.require_revision(
            conn,
            u64::try_from(self.snapshot.revision)
                .map_err(|_| internal("Invalid capture revision"))?,
        )
    }
    pub(crate) fn require_revision(
        &self,
        conn: &rusqlite::Connection,
        revision: u64,
    ) -> Result<(), Error> {
        let mut expected = self.snapshot.clone();
        expected.revision =
            i64::try_from(revision).map_err(|_| internal("Invalid capture revision"))?;
        if snapshot_conn(conn, &self.card)? != expected
            || self
                .root
                .as_ref()
                .is_some_and(|r| r.as_ref().is_ok_and(|root| !root.unchanged()))
        {
            return Err(Error::new(
                Code::RevisionConflict,
                "Investigation source basis changed before receipt commit",
            )
            .with_current_revision(revision));
        }
        Ok(())
    }
}
pub(crate) fn measure(
    orchestrator: &Orchestrator,
    input: &WorkflowBoardGetCardInput,
) -> Result<(Assessment, SourceBasis), Error> {
    let card = validate_safe_card_id(input.card_id.as_str())?;
    let before = snapshot(orchestrator, card)?;
    if input
        .project_id
        .as_ref()
        .is_some_and(|project| project.as_str() != before.project)
    {
        return Err(Error::new(
            Code::CardNotFound,
            "Card does not belong to requested project",
        ));
    }
    let captured = captured(&before.spec_json)?;
    let uncaptured_probe_paths = BROWNFIELD_PROBES
        .iter()
        .filter(|path| !captured.iter().any(|source| source.path == **path))
        .map(|path| (*path).into())
        .collect();
    let root = (!captured.is_empty()).then(|| reader::Root::capture(&before.root));
    let mut sources: Vec<Row> = captured
        .into_iter()
        .map(|source| {
            let result = match &root {
                Some(Ok(root)) => reader::current(root, &source.path),
                Some(Err(reason)) => Err(*reason),
                None => Err(Reason::IoUnavailable),
            };
            let (current_digest, status, unavailable_reason) = match result {
                Ok(Some(digest)) => {
                    let status = if digest == source.digest {
                        Status::Unchanged
                    } else {
                        Status::Changed
                    };
                    (Some(digest), status, None)
                }
                Ok(None) => (None, Status::Missing, None),
                Err(reason) => (None, Status::Unavailable, Some(reason)),
            };
            Row {
                path: source.path,
                captured_digest: source.digest,
                current_digest,
                status,
                unavailable_reason,
            }
        })
        .collect();
    if root
        .as_ref()
        .is_some_and(|value| value.as_ref().is_ok_and(|root| !root.unchanged()))
    {
        for source in &mut sources {
            source.current_digest = None;
            source.status = Status::Unavailable;
            source.unavailable_reason = Some(Reason::UnstablePath);
        }
    }
    let after = snapshot(orchestrator, card)?;
    if after != before {
        return Err(Error::new(
            Code::RevisionConflict,
            "Card or registered project root changed during intake assessment",
        )
        .with_current_revision(
            u64::try_from(after.revision).map_err(|_| internal("Invalid card revision"))?,
        ));
    }
    let basis = SourceBasis {
        card: card.into(),
        snapshot: before,
        root,
    };
    Ok((
        Assessment {
            card_id: WorkflowCardId::new(card).map_err(|_| internal("Invalid card identity"))?,
            project_id: ProjectId::new(&basis.snapshot.project)
                .map_err(|_| internal("Invalid project identity"))?,
            revision: u64::try_from(basis.snapshot.revision)
                .map_err(|_| internal("Invalid card revision"))?,
            spec_digest: basis.snapshot.spec_digest.clone(),
            observation_boundary: Boundary::CurrentRegisteredProjectRoot,
            sources,
            uncaptured_probe_paths,
        },
        basis,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn captured_intake_probes_do_not_substitute_authored_evidence_or_accept_ambiguous_rows() {
        let digest = legion_workflows::sha256_prefixed(b"captured");
        assert_eq!(captured(&json!({"sourceInputDigests":[{"path":"README.md","digest":digest}],"brownfieldContext":{"observations":[{"sources":[{"path":"README.md","digest":digest}]}]}}).to_string()).expect("legacy"),Vec::<WorkflowBoardObservedSource>::new());
        let row = json!({"path":"README.md","digest":digest,"entryPoints":[]});
        assert_eq!(
            captured(&json!({"intakeAnalysis":{"observedSources":[row]}}).to_string())
                .expect("valid")
                .len(),
            1
        );
        for rows in [
            json!([row, row]),
            json!([{"path":"src/behavior.rs","digest":digest,"entryPoints":[]}]),
            json!([{"path":"README.md","digest":"unversioned","entryPoints":[]}]),
            json!([row, row, row, row, row, row, row]),
            serde_json::Value::Null,
        ] {
            assert_eq!(
                captured(&json!({"intakeAnalysis":{"observedSources":rows}}).to_string())
                    .expect_err("invalid capture")
                    .code,
                Code::InvalidInput
            );
        }
    }
}
