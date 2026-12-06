use crate::workflow_board_fs::read_confined_input_file;
use legion_contracts::workflow_board::{
    WorkflowBoardBrownfieldContext, WorkflowBoardBrownfieldInput, WorkflowBoardRequestError,
    WorkflowBoardRequestErrorCode, WorkflowBoardSourceInputDigest,
};
use std::{collections::BTreeSet, path::Path};
fn invalid(message: impl Into<String>) -> WorkflowBoardRequestError {
    WorkflowBoardRequestError::new(WorkflowBoardRequestErrorCode::InvalidInput, message)
}
fn text(value: &str) -> Result<(), WorkflowBoardRequestError> {
    if value.trim().is_empty() || value.len() > 8192 {
        Err(invalid(
            "Brownfield statements, limitations and investigation fields must contain 1–8192 bytes",
        ))
    } else {
        Ok(())
    }
}
fn validate_budget(input: &WorkflowBoardBrownfieldInput) -> Result<(), WorkflowBoardRequestError> {
    if input.observations.len()
        + input.preservation.len()
        + input.intended_changes.len()
        + input.uncertainties.len()
        > 100
        || serde_json::to_vec(input)
            .map_err(|error| invalid(error.to_string()))?
            .len()
            > 131_072
    {
        return Err(invalid("Brownfield context exceeds 100 records or 128 KiB"));
    }
    Ok(())
}
fn paths(
    input: &WorkflowBoardBrownfieldInput,
) -> Result<BTreeSet<&str>, WorkflowBoardRequestError> {
    validate_budget(input)?;
    let mut ids = BTreeSet::new();
    let mut observations = BTreeSet::new();
    let mut sources = BTreeSet::new();
    for observation in &input.observations {
        for value in [
            &observation.id,
            &observation.statement,
            &observation.limitations,
        ] {
            text(value)?;
        }
        if !ids.insert(&observation.id)
            || !observations.insert(&observation.id)
            || observation.source_paths.is_empty()
            || observation.source_paths.len() > 20
        {
            return Err(invalid(
                "Observations require unique IDs and 1–20 inspected source paths",
            ));
        }
        let mut unique = BTreeSet::new();
        for path in &observation.source_paths {
            if !unique.insert(path) {
                return Err(invalid("Observation source paths must be unique"));
            }
            sources.insert(path.as_str());
        }
    }
    for preservation in &input.preservation {
        for value in [&preservation.id, &preservation.statement] {
            text(value)?;
        }
        if !ids.insert(&preservation.id)
            || preservation.observation_ids.is_empty()
            || preservation.observation_ids.len() > 100
        {
            return Err(invalid(
                "Preservation obligations require unique IDs and supporting observations",
            ));
        }
        let mut unique = BTreeSet::new();
        for id in &preservation.observation_ids {
            if !observations.contains(id) || !unique.insert(id) {
                return Err(invalid(
                    "Preservation references an unknown or repeated observation",
                ));
            }
        }
    }
    for change in &input.intended_changes {
        for value in [&change.id, &change.statement] {
            text(value)?;
        }
        if !ids.insert(&change.id) {
            return Err(invalid("Brownfield record IDs must be unique"));
        }
    }
    for uncertainty in &input.uncertainties {
        for value in [
            &uncertainty.id,
            &uncertainty.question,
            &uncertainty.investigation,
            &uncertainty.owner,
            &uncertainty.revisit_when,
        ] {
            text(value)?;
        }
        if !ids.insert(&uncertainty.id) {
            return Err(invalid("Brownfield record IDs must be unique"));
        }
    }
    if sources.len() > 20 {
        return Err(invalid(
            "Brownfield context permits at most 20 distinct inspected source paths",
        ));
    }
    Ok(sources)
}
pub(crate) fn capture(
    root: &Path,
    input: &WorkflowBoardBrownfieldInput,
    previous: Option<&WorkflowBoardBrownfieldContext>,
) -> Result<Option<WorkflowBoardBrownfieldContext>, WorkflowBoardRequestError> {
    let paths = paths(input)?;
    if input.observations.is_empty()
        && input.preservation.is_empty()
        && input.intended_changes.is_empty()
        && input.uncertainties.is_empty()
    {
        return Ok(None);
    }
    // Only identical full-context resubmission explicitly refreshes unchanged observations.
    if let Some(previous) = previous
        && previous.content.observations == input.observations
        && previous.content != *input
    {
        return Ok(Some(WorkflowBoardBrownfieldContext {
            content: input.clone(),
            sources: previous.sources.clone(),
        }));
    }
    let mut sources = Vec::new();
    for path in paths {
        let (_, digest) = read_confined_input_file(root, path)?;
        sources.push(WorkflowBoardSourceInputDigest {
            path: path.to_owned(),
            digest,
        });
    }
    Ok(Some(WorkflowBoardBrownfieldContext {
        content: input.clone(),
        sources,
    }))
}

pub(crate) fn capture_appended(
    root: &Path,
    input: &WorkflowBoardBrownfieldInput,
    previous: Option<&WorkflowBoardBrownfieldContext>,
) -> Result<Option<WorkflowBoardBrownfieldContext>, WorkflowBoardRequestError> {
    let Some(previous) = previous else {
        return capture(root, input, None);
    };
    let mut sources = Vec::new();
    for path in paths(input)? {
        if let Some(source) = previous.sources.iter().find(|source| source.path == path) {
            sources.push(source.clone());
        } else {
            let (_, digest) = read_confined_input_file(root, path)?;
            sources.push(WorkflowBoardSourceInputDigest {
                path: path.to_owned(),
                digest,
            });
        }
    }
    Ok(Some(WorkflowBoardBrownfieldContext {
        content: input.clone(),
        sources,
    }))
}

pub(crate) fn merge_proposal(
    root: &Path,
    current: &legion_persistence::workflow_board_repo::types::CardDetail,
    additions: &WorkflowBoardBrownfieldInput,
) -> Result<WorkflowBoardBrownfieldInput, WorkflowBoardRequestError> {
    validate_budget(additions)?;
    if current.card.stage != "spec"
        || matches!(
            current.card.status.as_str(),
            "paused" | "completed" | "shipped"
        )
        || current.card.archived_at.is_some()
        || current
            .approvals
            .iter()
            .any(|approval| approval.gate == "spec" && approval.status == "valid")
    {
        return Err(invalid(
            "Brownfield proposals require an active unapproved Spec draft. Ask the user to revise accepted intent.",
        ));
    }
    if !matches!(
        current.card.intake_goal.as_deref(),
        Some("change" | "maintenance" | "audit")
    ) && current.card.source_type != "codebase"
    {
        return Err(invalid(
            "Brownfield proposals require an existing change, maintenance, audit, or codebase intake.",
        ));
    }
    let fields: crate::workflow_board_render::StoredSpecFields = serde_json::from_str(&current.card.spec_json)
        .map_err(|_| invalid("Existing Spec context is unreadable. Ask the user to reconcile the draft before adding observations."))?;
    let Some(previous) = fields.brownfield_context else {
        paths(additions)?;
        return Ok(additions.clone());
    };
    validate_current(root, Some(&previous))?;
    let content = &previous.content;
    let merged = WorkflowBoardBrownfieldInput {
        observations: append_records(&content.observations, &additions.observations, |record| {
            &record.id
        })?,
        preservation: append_records(&content.preservation, &additions.preservation, |record| {
            &record.id
        })?,
        intended_changes: append_records(
            &content.intended_changes,
            &additions.intended_changes,
            |record| &record.id,
        )?,
        uncertainties: append_records(
            &content.uncertainties,
            &additions.uncertainties,
            |record| &record.id,
        )?,
    };
    paths(&merged)?;
    Ok(merged)
}

fn append_records<T: Clone + PartialEq>(
    previous: &[T],
    additions: &[T],
    id: impl Fn(&T) -> &str,
) -> Result<Vec<T>, WorkflowBoardRequestError> {
    let mut merged = previous.to_vec();
    for addition in additions {
        if let Some(existing) = merged.iter().find(|record| id(record) == id(addition)) {
            if existing != addition {
                return Err(invalid(format!(
                    "Brownfield record `{}` already exists. Propose an additional observation or ask the user to revise it.",
                    id(addition)
                )));
            }
        } else {
            merged.push(addition.clone());
        }
    }
    Ok(merged)
}
pub(crate) fn validate_current(
    root: &Path,
    context: Option<&WorkflowBoardBrownfieldContext>,
) -> Result<(), WorkflowBoardRequestError> {
    let Some(context) = context else {
        return Ok(());
    };
    let expected = paths(&context.content)?;
    let actual: BTreeSet<_> = context
        .sources
        .iter()
        .map(|source| source.path.as_str())
        .collect();
    if expected != actual || actual.len() != context.sources.len() {
        return Err(invalid(
            "Brownfield captured source identities do not match observations; review and save the context again",
        ));
    }
    for source in &context.sources {
        let (_,digest)=read_confined_input_file(root,&source.path).map_err(|_|invalid(format!("Brownfield source `{}` is unavailable; investigate and save reviewed context before approval",source.path)))?;
        if digest != source.digest {
            return Err(invalid(format!(
                "Brownfield source `{}` changed since inspection; investigate and save reviewed context before approval",
                source.path
            )));
        }
    }
    Ok(())
}

pub(crate) fn render(context: &WorkflowBoardBrownfieldContext) -> String {
    use std::fmt::Write as _;
    let mut out = String::from(
        "## Brownfield context\n\nAuthored source inspection; runtime behavior is not verified by these statements.\n\n### Observations\n",
    );
    for observation in &context.content.observations {
        let _ = writeln!(
            out,
            "- **{}**: {}\n  Sources: {}\n  Limits: {}",
            observation.id,
            observation.statement,
            observation.source_paths.join(", "),
            observation.limitations
        );
    }
    out.push_str("\n### Required preservation\n");
    for preservation in &context.content.preservation {
        let _ = writeln!(
            out,
            "- **{}**: {} (observations: {})",
            preservation.id,
            preservation.statement,
            preservation.observation_ids.join(", ")
        );
    }
    out.push_str("\n### Intended changes\n");
    for change in &context.content.intended_changes {
        let _ = writeln!(out, "- **{}**: {}", change.id, change.statement);
    }
    out.push_str("\n### Uncertainty and investigation\n");
    for uncertainty in &context.content.uncertainties {
        let _ = writeln!(
            out,
            "- **{}**: {}\n  Investigate: {}\n  Owner: {}\n  Revisit: {}",
            uncertainty.id,
            uncertainty.question,
            uncertainty.investigation,
            uncertainty.owner,
            uncertainty.revisit_when
        );
    }
    out.push_str("\n### Inspected source identities\n");
    for source in &context.sources {
        let _ = writeln!(out, "- `{}`: `{}`", source.path, source.digest);
    }
    out.push('\n');
    out
}
