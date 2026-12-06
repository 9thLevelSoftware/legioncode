use super::ProductDesignArtifact;
use std::collections::{BTreeMap, BTreeSet};

const MAX_ARTIFACTS: usize = 100;
const MAX_EDGES: usize = 256;
const MAX_DEPENDENCIES: usize = 32;

pub fn validate_design_artifact_dependencies(
    artifacts: &[ProductDesignArtifact],
) -> Result<(), String> {
    let roots = artifacts
        .iter()
        .map(|artifact| artifact.id.clone())
        .collect::<Vec<_>>();
    design_artifact_dependency_closure(artifacts, &roots).map(|_| ())
}

pub fn design_artifact_dependency_closure(
    artifacts: &[ProductDesignArtifact],
    roots: &[String],
) -> Result<Vec<usize>, String> {
    let index = validate_edges(artifacts)?;
    let mut state = vec![0_u8; artifacts.len()];
    for position in 0..artifacts.len() {
        visit(position, artifacts, &index, &mut state)?;
    }
    let mut selected = BTreeSet::new();
    for root in roots {
        let position = *index
            .get(root.as_str())
            .ok_or("Design dependency root is unavailable")?;
        select(position, artifacts, &index, &mut selected);
    }
    Ok((0..artifacts.len())
        .filter(|position| selected.contains(position))
        .collect())
}

fn validate_edges(artifacts: &[ProductDesignArtifact]) -> Result<BTreeMap<&str, usize>, String> {
    if artifacts.len() > MAX_ARTIFACTS
        || artifacts
            .iter()
            .map(|artifact| artifact.depends_on_artifact_ids.len())
            .sum::<usize>()
            > MAX_EDGES
    {
        return Err("Design dependency graph exceeds 100 artifacts or 256 edges".into());
    }
    let mut index = BTreeMap::new();
    for (position, artifact) in artifacts.iter().enumerate() {
        if index.insert(artifact.id.as_str(), position).is_some() {
            return Err("Design dependency artifact IDs must be unique".into());
        }
    }
    for artifact in artifacts {
        let mut edges = BTreeSet::new();
        if artifact.depends_on_artifact_ids.len() > MAX_DEPENDENCIES {
            return Err("Design artifact exceeds 32 dependencies".into());
        }
        for dependency in &artifact.depends_on_artifact_ids {
            if dependency.trim().is_empty()
                || dependency.len() > 1024
                || dependency.trim() != dependency
                || dependency.chars().any(char::is_control)
                || dependency == &artifact.id
                || !index.contains_key(dependency.as_str())
                || !edges.insert(dependency)
            {
                return Err(format!(
                    "Design artifact {} has a missing, self, duplicate or malformed dependency",
                    artifact.id
                ));
            }
        }
    }
    Ok(index)
}

fn visit(
    position: usize,
    artifacts: &[ProductDesignArtifact],
    index: &BTreeMap<&str, usize>,
    state: &mut [u8],
) -> Result<(), String> {
    if state[position] == 1 {
        return Err("Design artifact dependencies contain a cycle".into());
    }
    if state[position] == 2 {
        return Ok(());
    }
    state[position] = 1;
    for dependency in &artifacts[position].depends_on_artifact_ids {
        visit(index[dependency.as_str()], artifacts, index, state)?;
    }
    state[position] = 2;
    Ok(())
}

fn select(
    position: usize,
    artifacts: &[ProductDesignArtifact],
    index: &BTreeMap<&str, usize>,
    selected: &mut BTreeSet<usize>,
) {
    if selected.insert(position) {
        for dependency in &artifacts[position].depends_on_artifact_ids {
            select(index[dependency.as_str()], artifacts, index, selected);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn artifact(id: &str, edges: &[&str]) -> ProductDesignArtifact {
        serde_json::from_value(json!({"id":id,"title":id,"kind":"document","content":"Exact accepted contract","requirementIds":[],"sourceRefs":["intent:scope"],"dependsOnArtifactIds":edges})).expect("typed fixture")
    }

    #[test]
    fn dependency_graph_rejects_missing_self_duplicate_cycle_and_bounds() {
        for artifacts in [
            vec![artifact("consumer", &["missing"])],
            vec![artifact("consumer", &["consumer"])],
            vec![
                artifact("consumer", &["auth", "auth"]),
                artifact("auth", &[]),
            ],
            vec![
                artifact("consumer", &["auth"]),
                artifact("auth", &["consumer"]),
            ],
            vec![artifact("duplicate", &[]), artifact("duplicate", &[])],
            vec![artifact("consumer", &["foreign-project:auth"])],
        ] {
            assert!(validate_design_artifact_dependencies(&artifacts).is_err());
        }
        let ids = (0..33)
            .map(|index| format!("dependency-{index}"))
            .collect::<Vec<_>>();
        let mut artifacts = vec![artifact(
            "consumer",
            &ids.iter().map(String::as_str).collect::<Vec<_>>(),
        )];
        artifacts.extend(ids.iter().map(|id| artifact(id, &[])));
        assert!(validate_design_artifact_dependencies(&artifacts).is_err());
        let mut artifacts = (0..100)
            .map(|index| artifact(&format!("node-{index}"), &[]))
            .collect::<Vec<_>>();
        for artifact in artifacts.iter_mut().take(10) {
            artifact.depends_on_artifact_ids =
                (50..80).map(|index| format!("node-{index}")).collect();
        }
        assert!(validate_design_artifact_dependencies(&artifacts).is_err());
    }

    #[test]
    fn closure_is_transitive_deduplicated_and_preserves_declared_order() -> TestResult {
        let artifacts = vec![
            artifact("consumer", &["auth", "ownership"]),
            artifact("auth", &["ownership"]),
            artifact("ownership", &[]),
            artifact("unrelated", &[]),
        ];
        assert_eq!(
            design_artifact_dependency_closure(&artifacts, &["consumer".into()])?,
            [0, 1, 2]
        );
        Ok(())
    }

    #[test]
    fn omitted_or_explicit_empty_edges_preserve_legacy_canonical_bytes() -> TestResult {
        let legacy = json!({"id":"legacy","title":"Existing","kind":"document","content":"Accepted before typed edges","requirementIds":["r"],"sourceRefs":["intent:r"]});
        let original: ProductDesignArtifact = serde_json::from_value(legacy.clone())?;
        assert_eq!(serde_json::to_value(&original)?, legacy);
        let mut explicit = legacy.clone();
        explicit["dependsOnArtifactIds"] = json!([]);
        let explicit: ProductDesignArtifact = serde_json::from_value(explicit)?;
        assert_eq!(
            serde_json::to_vec(&explicit)?,
            serde_json::to_vec(&original)?
        );
        Ok(())
    }
}
