use super::WorkflowBoardRepoError;
use legion_contracts::workflow_board::{
    WorkflowBoardCliPlanObligations as Manifest, WorkflowBoardCliPlanSourceObligationKind as Kind,
    WorkflowBoardCliSourceInput as Source,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;
type Result<T> = std::result::Result<T, WorkflowBoardRepoError>;
fn blocked(message: &str) -> WorkflowBoardRepoError {
    WorkflowBoardRepoError::PreconditionFailed(message.into())
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IntegrationMethod {
    pub id: String,
    pub source_command: String,
    pub argv: Vec<String>,
    pub expected_observation: String,
    pub source_digest: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IntegrationCriterion {
    pub criterion_id: String,
    pub task_ids: Vec<String>,
    pub not_applicable_when: Option<String>,
    pub method_selection: String,
    pub methods: Vec<IntegrationMethod>,
    pub source_key: String,
    pub source_digest: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IntegrationSourceCatalog {
    pub source: Source,
    pub manifest_digest: String,
    pub criteria: Vec<IntegrationCriterion>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntegrationPlanSource {
    pub source: Source,
    pub commands: Vec<String>,
}
pub fn plan_binding(
    manifest: &Manifest,
    expected_path: &str,
    captured: &[Source],
) -> Result<IntegrationPlanSource> {
    let (source, payload) = source_identity(manifest, expected_path, captured)?;
    let document = &payload["document"];
    if document["specId"] != manifest.spec_id {
        return Err(blocked(
            "Integration source Plan belongs to another specification",
        ));
    }
    let commands = document["verificationCommands"]
        .as_array()
        .filter(|v| !v.is_empty() && v.len() <= 128)
        .ok_or_else(|| blocked("Exact integrated Plan commands are unavailable"))?;
    if commands.iter().any(|v| v.as_str().is_none()) {
        return Err(blocked("Integrated commands must preserve source strings"));
    }
    Ok(IntegrationPlanSource {
        source,
        commands: commands
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
    })
}

fn keys(value: &Value, allowed: &[&str]) -> Result<()> {
    if !value
        .as_object()
        .is_some_and(|object| object.keys().all(|key| allowed.contains(&key.as_str())))
    {
        return Err(blocked(
            "Unsupported integration source fields remain unmapped",
        ));
    }
    Ok(())
}
fn text(value: &Value, key: &str, limit: usize) -> Result<String> {
    value[key]
        .as_str()
        .filter(|s| !s.is_empty() && s.trim() == *s && s.len() <= limit)
        .map(str::to_owned)
        .ok_or_else(|| blocked("Exact bounded integration source text is required"))
}
/// This projection proves source membership only; it grants no native procedure or execution authority.
pub fn assess_source(
    manifest: &Manifest,
    expected_path: &str,
    captured: &[Source],
) -> Result<IntegrationSourceCatalog> {
    let binding = plan_binding(manifest, expected_path, captured)?;
    let source = binding.source;
    let commands = binding.commands;
    let mut criteria = vec![];
    let mut ids = BTreeSet::new();
    let mut count = 0;
    for row in manifest.obligations.iter().filter(|row| {
        row.kind == Kind::AcceptanceMethod && row.key.starts_with("acceptanceMappings/")
    }) {
        let raw = row
            .payload
            .as_ref()
            .ok_or_else(|| blocked("Integration source mapping payload unavailable"))?;
        keys(
            raw,
            &[
                "criterionId",
                "taskIds",
                "notApplicableWhen",
                "methodSelection",
                "methods",
            ],
        )?;
        let id = text(raw, "criterionId", 256)?;
        if !ids.insert(id.clone()) {
            return Err(blocked("Integration criteria must be distinct"));
        }
        let tasks: Vec<String> = serde_json::from_value(raw["taskIds"].clone())
            .map_err(|_| blocked("Exact integrated task scope unavailable"))?;
        validate_tasks(manifest, &tasks)?;
        let methods = methods(raw, &commands)?;
        let selection =
            super::cli_adoption_method_completion::source_selection(raw, methods.len())?.to_owned();
        count += methods.len();
        if !matches!(selection.as_str(), "sole_method" | "explicit_method")
            || (selection == "sole_method" && methods.len() != 1)
        {
            return Err(blocked("Integration one-of selection policy differs"));
        }
        let condition = raw
            .get("notApplicableWhen")
            .filter(|v| !v.is_null())
            .map(|v| {
                v.as_str()
                    .filter(|s| !s.trim().is_empty() && s.len() <= 8192)
                    .map(str::to_owned)
                    .ok_or_else(|| blocked("Integration applicability unavailable"))
            })
            .transpose()?;
        criteria.push(IntegrationCriterion {
            criterion_id: id,
            task_ids: tasks,
            not_applicable_when: condition,
            method_selection: selection,
            methods,
            source_key: row.key.clone(),
            source_digest: row.digest.clone(),
        });
    }
    if criteria.is_empty() || criteria.len() > 100 || count > 128 {
        return Err(blocked(
            "Complete integrated options exceed supported bounds",
        ));
    }
    Ok(IntegrationSourceCatalog {
        source,
        manifest_digest: manifest.digest.clone(),
        criteria,
    })
}
fn validate_tasks(manifest: &Manifest, tasks: &[String]) -> Result<()> {
    if tasks.is_empty()
        || tasks.len() > 100
        || tasks.iter().collect::<BTreeSet<_>>().len() != tasks.len()
    {
        return Err(blocked(
            "Integration responsible tasks must be exact and distinct",
        ));
    }
    for task in tasks {
        let matching: Vec<_> = manifest
            .obligations
            .iter()
            .filter(|row| row.kind == Kind::Task)
            .filter_map(|row| row.payload.as_ref())
            .filter(|raw| raw["id"] == *task && raw["specId"] == manifest.spec_id)
            .collect();
        if matching.len() != 1 {
            return Err(blocked(
                "Integration responsible task is missing, foreign or ambiguous",
            ));
        }
    }
    Ok(())
}
fn methods(raw: &Value, commands: &[String]) -> Result<Vec<IntegrationMethod>> {
    let methods = raw["methods"]
        .as_array()
        .filter(|v| !v.is_empty() && v.len() <= 8)
        .ok_or_else(|| blocked("Complete integration options unavailable"))?;
    let mut ids = BTreeSet::new();
    let mut result = vec![];
    for raw in methods {
        keys(raw, &["id", "kind", "command", "expectedObservation"])?;
        if raw["kind"] != "integration_check" {
            return Err(blocked(
                "Only complete integration-only options are supported",
            ));
        }
        let id = text(raw, "id", 256)?;
        let command = text(raw, "command", 8192)?;
        if !ids.insert(id.clone()) || commands.iter().filter(|v| v.as_str() == command).count() != 1
        {
            return Err(blocked(
                "Integration command must occur exactly once in the selected source Plan, never a task substitute",
            ));
        }
        let argv = legion_contracts::workflow_board::cli_literal_argv(&command)
            .ok_or_else(|| blocked("Integration command cannot map losslessly"))?;
        result.push(IntegrationMethod {
            id,
            source_command: command,
            argv,
            expected_observation: text(raw, "expectedObservation", 8192)?,
            source_digest: super::method_catalog::digest(raw)?,
        });
    }
    Ok(result)
}
fn source_identity<'a>(
    manifest: &'a Manifest,
    expected_path: &str,
    captured: &[Source],
) -> Result<(Source, &'a Value)> {
    let rows: Vec<_> = manifest
        .obligations
        .iter()
        .filter(|row| row.key == "integrationSource/planApproval")
        .collect();
    let [row] = rows.as_slice() else {
        return Err(blocked(
            "Exact integration source Plan capture is unavailable",
        ));
    };
    let payload = row
        .payload
        .as_ref()
        .ok_or_else(|| blocked("Integration source Plan payload is unavailable"))?;
    keys(payload, &["source", "document"])?;
    let source: Source = serde_json::from_value(payload["source"].clone())
        .map_err(|_| blocked("Integration source identity is unavailable"))?;
    if row.kind != Kind::AcceptanceMethod
        || captured
            .iter()
            .filter(|value| value.path == source.path)
            .count()
            != 1
        || source.path != expected_path
        || !source
            .digest
            .strip_prefix("sha256:")
            .is_some_and(|v| v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit()))
        || row
            .source_refs
            .iter()
            .filter(|value| **value == source)
            .count()
            != 1
        || captured.iter().filter(|v| **v == source).count() != 1
    {
        return Err(blocked(
            "Integration source path and digest must match the exact captured file",
        ));
    }
    Ok((source, payload))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn fixture() -> Result<(Manifest, Source)> {
        let source = Source {
            path: ".legion-cli/workflow/plan-approval.yaml".into(),
            digest: format!("sha256:{}", "a".repeat(64)),
        };
        let row = |kind, key: &str, payload: Value, refs: Vec<Source>| json!({"kind":kind,"key":key,"digest":"exact-row","payload":payload,"sourceRefs":refs,"blockers":[]});
        let manifest=serde_json::from_value(json!({"schemaVersion":"legioncode-cli-plan-obligations/v1","sourceDigest":"source","proposalDigest":"proposal","specId":"spec","selectedSpec":null,"unavailableCount":0,"digest":"manifest","obligations":[
          row("acceptance_method","integrationSource/planApproval",json!({"source":source,"document":{"specId":"spec","verificationCommands":["node integrate.js","node alternate.js"],"approvalId":"historical-only"}}),vec![source.clone()]),
          row("task","tasks/0:one",json!({"id":"one","specId":"spec","contract":{"verificationCommands":["node task.js"]}}),vec![]),
          row("task","tasks/1:two",json!({"id":"two","specId":"spec"}),vec![]),
          row("acceptance_method","acceptanceMappings/0",json!({"criterionId":"AC","taskIds":["one","two"],"methodSelection":"explicit_method","methods":[{"id":"integrated","kind":"integration_check","command":"node integrate.js","expectedObservation":"Components exchange output."},{"id":"alternate","kind":"integration_check","command":"node alternate.js","expectedObservation":"exit code 0"}]}),vec![])
        ]})).map_err(|_|blocked("fixture"))?;
        Ok((manifest, source))
    }
    #[test]
    fn exact_integrated_options_keep_source_scope_order_and_require_missing_native_qualifications()
    -> Result<()> {
        let (manifest, source) = fixture()?;
        let projected = assess_source(&manifest, &source.path, std::slice::from_ref(&source))?;
        assert_eq!(projected.criteria[0].task_ids, ["one", "two"]);
        assert_eq!(projected.criteria[0].methods[0].id, "integrated");
        assert_eq!(projected.criteria[0].methods[1].id, "alternate");
        assert_eq!(
            projected.criteria[0].methods[0].expected_observation,
            "Components exchange output."
        );
        let output = serde_json::to_value(projected).map_err(|_| blocked("fixture"))?;
        assert!(output.pointer("/criteria/0/methods/0/phase").is_none());
        assert!(output.pointer("/criteria/0/methods/0/boundary").is_none());
        let mut omitted = manifest.clone();
        omitted.obligations[3]
            .payload
            .as_mut()
            .and_then(Value::as_object_mut)
            .ok_or_else(|| blocked("fixture mapping"))?
            .remove("methodSelection");
        let inferred = assess_source(&omitted, &source.path, std::slice::from_ref(&source))?;
        assert_eq!(inferred.criteria[0].method_selection, "explicit_method");
        let raw = omitted.obligations[3]
            .payload
            .as_mut()
            .ok_or_else(|| blocked("fixture mapping"))?;
        raw["methods"]
            .as_array_mut()
            .ok_or_else(|| blocked("fixture methods"))?
            .truncate(1);
        let inferred = assess_source(&omitted, &source.path, std::slice::from_ref(&source))?;
        assert_eq!(inferred.criteria[0].method_selection, "sole_method");
        for (row, pointer, value) in [
            (0, "/document/specId", json!("foreign")),
            (0, "/document/verificationCommands", json!(["node task.js"])),
            (
                0,
                "/source/digest",
                json!(format!("sha256:{}", "b".repeat(64))),
            ),
            (0, "/source/path", json!("foreign.yaml")),
            (1, "/specId", json!("foreign")),
            (3, "/taskIds", json!(["one", "missing"])),
            (3, "/taskIds", json!(["one", "one"])),
            (3, "/methods/0/kind", json!("task_check")),
            (3, "/methods/0/command", json!("node task.js")),
            (3, "/methodSelection", json!("sole_method")),
        ] {
            let mut changed = manifest.clone();
            *changed.obligations[row]
                .payload
                .as_mut()
                .and_then(|p| p.pointer_mut(pointer))
                .ok_or_else(|| blocked("fixture pointer"))? = value;
            assert!(
                assess_source(&changed, &source.path, std::slice::from_ref(&source)).is_err(),
                "{row}:{pointer}"
            );
        }
        let mut changed = manifest.clone();
        changed.obligations[3]
            .payload
            .as_mut()
            .ok_or_else(|| blocked("fixture"))?["methods"][0]["taskId"] = json!("one");
        assert!(assess_source(&changed, &source.path, std::slice::from_ref(&source)).is_err());
        assert!(assess_source(&manifest, &source.path, &[]).is_err());
        Ok(())
    }
}
