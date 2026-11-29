use std::collections::BTreeSet;

use legion_contracts::workflow_board::design::{
    ProductDesignArea as Area, ProductDesignContent, ProductDesignDisposition as Disposition,
    ProductDesignReviewInput,
};
use legion_contracts::workflow_board::product::ProductTargetContent;

use super::{Error, Result};

const AREAS: [Area; 7] = [
    Area::Product,
    Area::Ux,
    Area::Domain,
    Area::Architecture,
    Area::Interfaces,
    Area::Quality,
    Area::Operations,
];

pub(super) fn require_text(name: &str, value: &str) -> Result<()> {
    if value.trim().is_empty() || value.len() > 128 * 1024 {
        return Err(Error::InvalidInput(format!(
            "{name} must contain 1–131072 bytes"
        )));
    }
    Ok(())
}

pub(super) fn validate_bounds(content: &ProductDesignContent) -> Result<()> {
    if content.areas.len() > 7
        || content.artifacts.len() > 100
        || serde_json::to_vec(content)?.len() > 1024 * 1024
    {
        return Err(Error::InvalidInput(
            "design exceeds its 7 areas, 100 artifacts, or 1 MiB content budget".to_owned(),
        ));
    }
    legion_contracts::workflow_board::design::validate_design_artifact_dependencies(
        &content.artifacts,
    )
    .map_err(Error::InvalidInput)?;
    validate_source_inputs(content)?;
    let mut ids = BTreeSet::new();
    for artifact in &content.artifacts {
        require_text("artifact ID", &artifact.id)?;
        if !ids.insert(&artifact.id) {
            return Err(Error::InvalidInput(
                "artifact IDs must be unique".to_owned(),
            ));
        }
    }
    let mut areas = BTreeSet::new();
    for area in &content.areas {
        if !areas.insert(area.area) {
            return Err(Error::InvalidInput(
                "design areas must be unique".to_owned(),
            ));
        }
    }
    Ok(())
}

pub(super) fn structural_issues(
    content: &ProductDesignContent,
    target: &ProductTargetContent,
) -> Vec<String> {
    let mut issues = Vec::new();
    if let Err(error) =
        legion_contracts::workflow_board::design::validate_design_artifact_dependencies(
            &content.artifacts,
        )
    {
        issues.push(error);
    }
    if content.title.trim().is_empty() {
        issues.push("Name the design".to_owned());
    }
    for area in AREAS {
        let Some(entry) = content.areas.iter().find(|entry| entry.area == area) else {
            issues.push(format!("Assess design area {area:?}"));
            continue;
        };
        if entry.rationale.trim().is_empty() {
            issues.push(format!("Explain applicability of {area:?}"));
        }
        if entry.source_refs.is_empty()
            || entry
                .source_refs
                .iter()
                .any(|reference| reference.trim().is_empty())
        {
            issues.push(format!("Supply supporting references for {area:?}"));
        }
        match entry.disposition {
            Disposition::Unassessed => issues.push(format!("Assess design area {area:?}")),
            Disposition::Conditional => {
                if entry
                    .condition
                    .as_deref()
                    .is_none_or(|condition| condition.trim().is_empty())
                {
                    issues.push(format!("Name the condition for {area:?}"));
                }
                issues.push(format!(
                    "Resolve conditional applicability of {area:?} before whole-design acceptance"
                ));
            }
            Disposition::Required if entry.artifact_ids.is_empty() => {
                issues.push(format!("Link an artifact for {area:?}"));
            }
            _ => {}
        }
        for id in &entry.artifact_ids {
            if !content.artifacts.iter().any(|artifact| &artifact.id == id) {
                issues.push(format!("Artifact {id} linked by {area:?} is missing"));
            }
        }
    }
    for artifact in &content.artifacts {
        if artifact.title.trim().is_empty()
            || artifact.content.trim().is_empty()
            || artifact.source_refs.is_empty()
            || artifact
                .source_refs
                .iter()
                .any(|reference| reference.trim().is_empty())
        {
            issues.push(format!(
                "Artifact {} needs a title, substantive content, and provenance references",
                artifact.id
            ));
        }
        if !content
            .areas
            .iter()
            .any(|area| area.artifact_ids.contains(&artifact.id))
        {
            issues.push(format!("Artifact {} has no design-area link", artifact.id));
        }
        for id in &artifact.requirement_ids {
            if !target
                .requirements
                .iter()
                .any(|requirement| &requirement.id == id)
            {
                issues.push(format!(
                    "Artifact {} references unknown requirement {id}",
                    artifact.id
                ));
            }
        }
    }
    for requirement in &target.requirements {
        if !content
            .artifacts
            .iter()
            .any(|artifact| artifact.requirement_ids.contains(&requirement.id))
        {
            issues.push(format!(
                "Requirement {} has no design artifact",
                requirement.id
            ));
        }
    }
    issues
}

pub(super) fn validate_review(review: &ProductDesignReviewInput) -> Result<()> {
    require_text("review scope", &review.scope)?;
    require_text("review procedure", &review.procedure)?;
    require_text("review limitations", &review.limitations)?;
    if review.findings.len() > 100 || serde_json::to_vec(review)?.len() > 1024 * 1024 {
        return Err(Error::InvalidInput(
            "review exceeds its 100 findings or 1 MiB content budget".to_owned(),
        ));
    }
    let mut ids = BTreeSet::new();
    for finding in &review.findings {
        require_text("finding ID", &finding.id)?;
        require_text("finding summary", &finding.summary)?;
        if !ids.insert(&finding.id) {
            return Err(Error::InvalidInput("finding IDs must be unique".to_owned()));
        }
    }
    Ok(())
}

pub(super) fn validate_source_inputs(content: &ProductDesignContent) -> Result<()> {
    let mut all = std::collections::BTreeMap::new();
    for artifact in &content.artifacts {
        if artifact.source_inputs.len() > 20 {
            return Err(Error::InvalidInput(
                "At most 20 source inputs per design artifact".to_owned(),
            ));
        }
        let mut paths = BTreeSet::new();
        for source in &artifact.source_inputs {
            let hash = source.digest.strip_prefix("sha256:").unwrap_or("");
            if source.path.trim() != source.path
                || !legion_contracts::workflow_board::is_valid_input_path(&source.path)
                || hash.len() != 64
                || !hash
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
                || !paths.insert(&source.path)
            {
                return Err(Error::InvalidInput(format!(
                    "Invalid or duplicate design source input `{}`",
                    source.path
                )));
            }
            if all
                .insert(&source.path, &source.digest)
                .is_some_and(|prior| prior != &source.digest)
            {
                return Err(Error::InvalidInput(format!(
                    "Conflicting design source digests for `{}`",
                    source.path
                )));
            }
        }
    }
    if all.len() > 100 {
        return Err(Error::InvalidInput(
            "At most 100 distinct design source inputs".to_owned(),
        ));
    }
    Ok(())
}
