use legion_contracts::workflow_board::{
    WorkflowBoardCliDiscussDecision as Decision, WorkflowBoardCliPlanningAuthority,
    WorkflowBoardCliPlanningDecisionPreview as Preview,
    WorkflowBoardCliPlanningDiagnostic as Diagnostic, WorkflowBoardCliPlanningSource as Source,
    WorkflowBoardCliPlanningSourceRole as Role,
};
use serde_json::Value;
use std::{collections::BTreeMap, path::Path};
#[cfg(test)]
#[path = "workflow_board_cli_planning_decisions_tests.rs"]
mod tests;
#[path = "workflow_board_cli_planning_validation.rs"]
mod validation;

pub(crate) struct Diagnostics {
    rows: Vec<Diagnostic>,
    valid: bool,
}
impl Diagnostics {
    fn new() -> Self {
        Self {
            rows: Vec::new(),
            valid: true,
        }
    }
    pub(super) fn add(
        &mut self,
        code: &str,
        ids: Vec<String>,
        message: impl Into<String>,
        invalid: bool,
    ) {
        self.valid &= !invalid;
        if self.rows.len() < 64 {
            self.rows.push(Diagnostic {
                code: code.into(),
                decision_ids: ids,
                message: message.into(),
            });
        } else if self.rows.len() == 64 {
            self.rows.push(Diagnostic {
                code: "diagnostics_truncated".into(),
                decision_ids: vec![],
                message: "Additional planning decision diagnostics omitted after 64 records".into(),
            });
        }
    }
}

pub(crate) fn inspect(
    root: &Path,
    cli: &str,
    spec_id: &str,
    spec_path: Option<&str>,
    parts: &mut Vec<(String, Vec<u8>)>,
) -> Preview {
    let mut diagnostics = Diagnostics::new();
    diagnostics.add("authority_unknown",vec![],"Source-authored evidence kinds and resolution timestamps do not establish native human/session approval or verified execution. This snapshot cannot authorize import, readiness or takeover.",false);
    let mut sources = vec![];
    let selected = if let Some(path) = spec_path {
        read_source(
            root,
            path,
            Role::SelectedSpec,
            spec_id,
            parts,
            &mut sources,
            &mut diagnostics,
        )
    } else {
        diagnostics.add(
            "selected_spec_missing",
            vec![],
            "Selected specification has no captured source path",
            true,
        );
        vec![]
    };
    let canonical = read_source(
        root,
        &format!("{cli}/discuss/DISCUSS.md"),
        Role::CanonicalDiscuss,
        spec_id,
        parts,
        &mut sources,
        &mut diagnostics,
    );
    let mut unresolved = vec![];
    validation::validate(&selected, &mut diagnostics, &mut unresolved);
    validation::validate(&canonical, &mut diagnostics, &mut vec![]);
    let canonical_by_id: BTreeMap<_, _> = canonical.iter().map(|row| (&row.id, row)).collect();
    for row in &selected {
        match canonical_by_id.get(&row.id) {
            Some(other) if *other!=row=>diagnostics.add("source_equivocation",vec![row.id.clone()],"Embedded selected-Spec decision and current canonical DISCUSS differ; neither is selected as governing authority",true),
            None=>diagnostics.add("canonical_decision_missing",vec![row.id.clone()],"Selected-Spec decision is absent from current canonical DISCUSS; no replacement is inferred",true),
            _=>{}
        }
    }
    Preview {
        authority: WorkflowBoardCliPlanningAuthority::UnverifiedSource,
        structurally_valid: diagnostics.valid,
        sources,
        selected_decisions: selected,
        canonical_decisions: canonical,
        unresolved_blocking_ids: unresolved,
        diagnostics: diagnostics.rows,
    }
}

fn read_source(
    root: &Path,
    path: &str,
    role: Role,
    spec_id: &str,
    parts: &mut Vec<(String, Vec<u8>)>,
    sources: &mut Vec<Source>,
    diagnostics: &mut Diagnostics,
) -> Vec<Decision> {
    if !crate::workflow_board_cli_preparation::safe_path(path) {
        diagnostics.add(
            "source_path_invalid",
            vec![],
            format!("Unsafe planning source path: {path}"),
            true,
        );
        return vec![];
    }
    let mut captured = vec![];
    let mut remaining = 256 * 1024;
    let digest = match crate::workflow_board_cli_preparation::read_observed(
        root,
        path,
        &mut remaining,
        &mut captured,
    ) {
        Ok(digest) => digest,
        Err(error) => {
            diagnostics.add(
                "source_unavailable",
                vec![],
                format!("{path}: bounded 256 KiB confined capture refused: {error}"),
                true,
            );
            return vec![];
        }
    };
    let bytes = &captured[0].1;
    let equivocal = parts
        .iter()
        .any(|(prior, data)| prior == path && data != bytes);
    if !parts
        .iter()
        .any(|(prior, data)| prior == path && data == bytes)
    {
        parts.extend(captured.clone());
    }
    let mut source = Source {
        path: path.into(),
        digest: format!("sha256:{digest}"),
        role,
        unparsed_decisions: vec![],
    };
    let result = parse_source(bytes, path, role, spec_id, &mut source, diagnostics);
    sources.push(source);
    if equivocal {
        diagnostics.add(
            "capture_equivocation",
            vec![],
            format!("{path} changed between source captures; no decision version is selected"),
            true,
        );
        return vec![];
    }
    result
}

fn parse_source(
    bytes: &[u8],
    path: &str,
    role: Role,
    spec_id: &str,
    source: &mut Source,
    diagnostics: &mut Diagnostics,
) -> Vec<Decision> {
    let parsed = std::str::from_utf8(bytes)
        .map_err(|error| error.to_string())
        .and_then(|text| crate::workflow_board_cli_yaml::parse_markdown_frontmatter(text, path))
        .and_then(|(front, _)| {
            front.ok_or_else(|| "Planning source requires YAML frontmatter".into())
        });
    let document = match parsed {
        Ok(value) => value,
        Err(error) => {
            diagnostics.add("source_malformed", vec![], format!("{path}: {error}"), true);
            return vec![];
        }
    };
    let expected = if role == Role::SelectedSpec {
        "legion-cli-spec/v1"
    } else {
        "legion-cli-discuss/v1"
    };
    if document["schemaVersion"].as_str() != Some(expected)
        || (role == Role::SelectedSpec
            && (document["id"].as_str() != Some(spec_id)
                || document["workflowPolicyVersion"].as_u64() != Some(2)))
    {
        diagnostics.add("source_identity_incompatible",vec![],format!("{path}: source schema, selected specification or explicit policy-2 identity is incompatible"),true);
        return vec![];
    }
    let Some(rows) = document.get("decisions").and_then(Value::as_array) else {
        diagnostics.add("decisions_missing",vec![],format!("{path}: explicit decisions array is missing; no empty or accepted status is inferred"),true);
        return vec![];
    };
    if rows.len() > 128 {
        diagnostics.add(
            "decision_limit",
            vec![],
            format!("{path}: exceeds 128 decisions"),
            true,
        );
        return vec![];
    }
    let mut decisions = vec![];
    for row in rows {
        match serde_json::from_value::<Decision>(row.clone()) {
            Ok(row) if validation::bounded(&row) => decisions.push(row),
            result => {
                let detail = result.err().map_or_else(
                    || "Bounded text, IDs, arrays, paths or digest validation failed".into(),
                    |error| error.to_string(),
                );
                diagnostics.add(
                    "decision_malformed",
                    row.get("id")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                        .into_iter()
                        .collect(),
                    format!("{path}: {detail}"),
                    true,
                );
                source.unparsed_decisions.push(row.clone());
            }
        }
    }
    decisions
}
