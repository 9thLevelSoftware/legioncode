use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WholeFileKnowledge {
    pub id: String,
    pub statement: String,
    pub source: WholeFileKnowledgeSource,
    pub acceptance_ids: Vec<String>,
    pub task_ids: Vec<String>,
    pub depends_on: Vec<String>,
    pub check_ids: Vec<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WholeFileKnowledgeSource {
    pub path: String,
}
fn id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value.as_bytes()[0].is_ascii_lowercase()
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
pub fn exact_whole_file_knowledge(plan: &Value) -> Result<Option<WholeFileKnowledge>, String> {
    let fail = || {
        "Only one reciprocal selector-free whole-file knowledge unit on the sole validator is supported".to_owned()
    };
    let units = plan["knowledge"].as_array().ok_or_else(fail)?;
    let validators = plan["validators"].as_array().ok_or_else(fail)?;
    if units.is_empty() {
        if validators.iter().any(|v| {
            v["inputUnitIds"]
                .as_array()
                .is_none_or(|ids| !ids.is_empty())
        }) {
            return Err(fail());
        }
        return Ok(None);
    }
    if units.len() != 1 || validators.len() != 1 {
        return Err(fail());
    }
    let unit: WholeFileKnowledge = serde_json::from_value(units[0].clone()).map_err(|_| fail())?;
    let validator = &validators[0];
    let tasks = plan["taskIds"].as_array().ok_or_else(fail)?;
    let criteria = plan["acceptanceIds"].as_array().ok_or_else(fail)?;
    if !id(&unit.id)
        || unit.statement.trim().is_empty()
        || unit.statement.len() > 16384
        || !unit.depends_on.is_empty()
        || unit.acceptance_ids.len() != 1
        || validator["acceptanceIds"] != serde_json::json!(unit.acceptance_ids)
        || !criteria.contains(&serde_json::json!(unit.acceptance_ids[0]))
        || unit.task_ids.is_empty()
        || unit
            .task_ids
            .iter()
            .any(|task| !tasks.contains(&serde_json::json!(task)))
        || unit
            .task_ids
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len()
            != unit.task_ids.len()
        || unit.check_ids.len() != 1
        || validator["id"] != unit.check_ids[0]
        || validator["inputUnitIds"] != serde_json::json!([unit.id])
        || !validator["inputFiles"]
            .as_array()
            .is_some_and(|paths| paths.contains(&serde_json::json!(unit.source.path)))
    {
        return Err(fail());
    }
    Ok(Some(unit))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WholeFileKnowledgeObservation {
    pub unit_id: String,
    pub path: String,
    pub mode: String,
    pub observed_file_digest: String,
    pub syntax_digest: String,
    pub projection_format: String,
    pub parser_version: Option<String>,
}

pub fn validate_whole_file_knowledge_observations(
    inputs: &[WholeFileKnowledgeObservation],
) -> Result<(), String> {
    let sha = |value: &str| {
        value.len() == 64
            && value
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    };
    if inputs.len() > 1
        || inputs.iter().any(|unit| {
            !id(&unit.unit_id)
                || unit.parser_version.is_some()
                || unit.projection_format != "legion-knowledge-bytes/v1"
                || !sha(&unit.syntax_digest)
                || !sha(&unit.observed_file_digest)
                || unit.path.is_empty()
                || unit.path.len() > 4096
                || unit.path.contains(['\\', ':'])
                || unit
                    .path
                    .split('/')
                    .any(|s| s.is_empty() || s == "." || s == "..")
                || !(matches!(unit.mode.as_str(), "100644" | "100755")
                    || unit.mode.strip_prefix("native:").is_some_and(|mode| {
                        (3..=6).contains(&mode.len())
                            && mode.bytes().all(|b| (b'0'..=b'7').contains(&b))
                    }))
        })
    {
        return Err("Invalid exact whole-file knowledge provenance".into());
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::exact_whole_file_knowledge;
    use serde_json::json;
    #[test]
    fn whole_file_knowledge_requires_exact_original_reciprocal_scope() {
        let plan = json!({"acceptanceIds":["AC-1"],"taskIds":["task"],"knowledge":[{"id":"product-bytes","statement":"Reviewed product bytes.","source":{"path":"data/product.json"},"acceptanceIds":["AC-1"],"taskIds":["task"],"dependsOn":[],"checkIds":["product-check"]}],"validators":[{"id":"product-check","acceptanceIds":["AC-1"],"inputUnitIds":["product-bytes"],"inputFiles":["data/product.json"]}]});
        assert!(exact_whole_file_knowledge(&plan).is_ok_and(|unit| unit.is_some()));
        for (pointer, value) in [
            (
                "/knowledge/0/source/selector",
                json!({"kind":"function","qualifiedName":"product"}),
            ),
            ("/knowledge/0/dependsOn", json!(["missing"])),
            ("/knowledge/0/checkIds", json!(["other-check"])),
            ("/knowledge/0/acceptanceIds", json!(["foreign-criterion"])),
            ("/knowledge/0/taskIds", json!(["foreign-task"])),
            ("/knowledge/0/source/path", json!("data/other.json")),
            ("/validators/0/inputUnitIds", json!([])),
        ] {
            let mut changed = plan.clone();
            if pointer.ends_with("selector") {
                changed["knowledge"][0]["source"]["selector"] = value;
            } else {
                *changed.pointer_mut(pointer).expect("fixture field") = value;
            }
            assert!(exact_whole_file_knowledge(&changed).is_err(), "{pointer}");
        }
        let mut expanded = plan.clone();
        expanded["knowledge"]
            .as_array_mut()
            .expect("units")
            .push(plan["knowledge"][0].clone());
        assert!(exact_whole_file_knowledge(&expanded).is_err());
        let mut plural = plan.clone();
        plural["validators"]
            .as_array_mut()
            .expect("validators")
            .push(plan["validators"][0].clone());
        assert!(exact_whole_file_knowledge(&plural).is_err());
    }
}
