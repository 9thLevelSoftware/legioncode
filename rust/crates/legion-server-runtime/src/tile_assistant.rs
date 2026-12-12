//! Ephemeral tile proposals. Saving a draft always uses the normal board commands.
use crate::tile_context::TileContextService;
use legion_contracts::ids::{ProjectId, WorkflowCardId};
use legion_contracts::policy::ManagedPolicySummary;
use rusqlite::Connection;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use validation::Reference;

#[cfg(test)]
mod tests;
mod validation;

const INSTRUCTIONS: &str = include_str!("tile_assistant/prompt.txt");
const MAX_PROMPT: usize = 384 * 1024;

fn array(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

fn prompt_context(
    snapshot: &Value,
    input: &Value,
    limits: &mut Vec<Value>,
) -> Result<Value, String> {
    let workspace = if snapshot["featureArchitecture"].is_null() {
        &snapshot["architecture"]
    } else {
        &snapshot["featureArchitecture"]
    };
    let mut context = json!({
        "project":snapshot["project"],"objective":snapshot["objective"],"stages":snapshot["stages"],
        "product":snapshot["product"],"design":snapshot["design"],"release":snapshot["release"],
        "nodes":snapshot["nodes"],"edges":snapshot["edges"],"isolated":snapshot["isolated"],
        "drafts":snapshot["drafts"],"architecture":workspace
    });
    if workspace["sourceRevision"] != snapshot["architecture"]["sourceRevision"] {
        context["projectArchitecture"] = json!({"sourceRevision":snapshot["architecture"]["sourceRevision"],"coverage":snapshot["architecture"]["coverage"],"files":array(&snapshot["architecture"]["nodes"]).iter().filter(|n|n["kind"]=="file").filter_map(|n|n["path"].as_str()).take(500).collect::<Vec<_>>()});
    }
    if context.to_string().len() > MAX_PROMPT / 2 {
        let arch = workspace;
        let tile = &input["tile"];
        let inventory = array(&arch["nodes"])
            .iter()
            .filter(|n| n["kind"] == "file" || n["id"] == tile["id"])
            .filter_map(|n| n["path"].as_str())
            .take(1500)
            .collect::<Vec<_>>();
        let selected = array(&arch["nodes"]).iter().find(|n| n["id"] == tile["id"]);
        let links = array(&arch["edges"])
            .iter()
            .filter(|e| e["source"] == tile["id"] || e["target"] == tile["id"])
            .take(128)
            .collect::<Vec<_>>();
        context["architecture"] = json!({"files":inventory,"selected":selected,"links":links,"coverage":arch["coverage"]});
        limits.push(json!(
            "Large project. Architecture is summarized with selected links and up to 1,500 files."
        ));
    }
    if context.to_string().len() > MAX_PROMPT / 2 {
        let selected = Reference::from_node(&input["tile"]);
        for n in context["nodes"]
            .as_array_mut()
            .ok_or("No workflow inventory.")?
        {
            if Reference::from_node(n) != selected
                && let Some(fields) = n.as_object_mut()
            {
                fields.remove("content");
            }
        }
        for key in ["product", "design", "release", "drafts"] {
            if context[key].to_string().len() > 16384 {
                context[key] = json!("See node inventory");
            }
        }
        limits.push(json!("Large project. All workflow nodes and links are indexed. Detailed content is available by lookup."));
    }
    context["limitations"] = Value::Array(limits.clone());
    Ok(context)
}

fn lookup(
    service: &TileContextService,
    input: &Value,
    context: &Value,
    request: &Value,
) -> Result<Value, String> {
    let project = ProjectId::new(input["projectId"].as_str().ok_or("Missing project.")?)
        .map_err(|e| e.to_string())?;
    let tile = &input["tile"];
    let card = if tile["kind"] == "feature" {
        &tile["id"]
    } else {
        &tile["cardId"]
    };
    let card = card
        .as_str()
        .map(WorkflowCardId::new)
        .transpose()
        .map_err(|e| e.to_string())?;
    let mut sources = Vec::new();
    for path in array(&request["paths"])
        .iter()
        .take(4)
        .filter_map(Value::as_str)
    {
        let mut source = service
            .read_source(&project, card.as_ref(), path)
            .unwrap_or_else(|_| json!({"path":path,"unavailable":true}));
        if let Some(text) = source["content"].as_str().filter(|s| s.len() > 16384) {
            source["content"] = json!(&text[..text.floor_char_boundary(16384)]);
            source["limited"] = json!(true);
        }
        sources.push(source);
    }
    let nodes = array(&request["nodes"])
        .iter()
        .take(8)
        .filter_map(|v| {
            let r = Reference::from_node(v)?;
            array(&context["nodes"])
                .iter()
                .find(|n| Reference::from_node(n).as_ref() == Some(&r))
        })
        .collect::<Vec<_>>();
    Ok(json!({"sources":sources,"nodes":nodes}))
}

fn decode(text: &str) -> Result<Value, String> {
    let trimmed = text.trim();
    let json = trimmed
        .strip_prefix("```json")
        .or_else(|| trimmed.strip_prefix("```"))
        .and_then(|s| s.strip_suffix("```"))
        .unwrap_or(trimmed);
    if json.len() > 256 * 1024 {
        return Err("provider_failed: Response exceeds the tile proposal limit.".into());
    }
    let mut answer: Value = serde_json::from_str(json).map_err(|_|"provider_failed: The model did not return a JSON proposal. Retry or choose a different model.")?;
    if !answer.is_object() {
        return Err("provider_failed: Expected a JSON proposal object.".into());
    }
    if let Some(operations) = answer.get_mut("operations").and_then(Value::as_array_mut) {
        for op in operations {
            if let Some(fields) = op.as_object_mut() {
                fields.retain(|key, value| {
                    !value.is_null() || !matches!(key.as_str(), "source" | "relation" | "fields")
                });
                for key in ["source", "target"] {
                    if let Some(reference) = fields.get_mut(key).and_then(Value::as_object_mut) {
                        reference.retain(|name, value| name != "cardId" || !value.is_null());
                    }
                }
            }
        }
    }
    Ok(answer)
}

async fn generate(
    service: TileContextService,
    settings: PathBuf,
    input: Value,
    context: Value,
    policy: Option<ManagedPolicySummary>,
) -> Result<Value, String> {
    let mut limits = array(&context["limitations"]).to_vec();
    let mut request = json!({
        "stage":input["stage"],"tile":input["tile"],"label":input["label"],
        "messages":input["messages"],"previous":input["previous"],
        "context":prompt_context(&context,&input,&mut limits)?,"lookupAvailable":true
    });
    for pass in 0..2 {
        let prompt = format!("{INSTRUCTIONS}\n{request}");
        if prompt.len() > MAX_PROMPT {
            return Err("Project inventory and conversation exceed the prompt limit. No partial inventory was sent.".into());
        }
        let project = input["projectId"].as_str().ok_or("Missing project.")?;
        let response = crate::tile_provider::generate(
            &settings,
            project,
            &input["modelSelection"],
            &prompt,
            policy.as_ref(),
        )
        .await
        .map_err(|e| format!("provider_failed: {e}"))?;
        let answer = decode(&response)?;
        if pass == 0
            && let Some(details) = answer.get("lookup")
        {
            let (svc, data, snap, details) = (
                service.clone(),
                input.clone(),
                context.clone(),
                details.clone(),
            );
            request["lookupResult"] =
                blocking(move || lookup(&svc, &data, &snap, &details)).await?;
            request["lookupAvailable"] = json!(false);
            continue;
        }
        validation::check(&answer, &context, &input["tile"])?;
        return Ok(json!({
            "summary":answer["summary"],"operations":answer["operations"],"revision":context["revision"],
            "nodeCount":array(&context["nodes"]).len(),"edgeCount":array(&context["edges"]).len(),
            "isolatedCount":array(&context["isolated"]).len(),"limitations":limits
        }));
    }
    Err("provider_failed: The model did not finish its proposal.".into())
}

async fn blocking(
    f: impl FnOnce() -> Result<Value, String> + Send + 'static,
) -> Result<Value, String> {
    static CAPTURES: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
    let permit = CAPTURES
        .acquire()
        .await
        .map_err(|_| "internal_error: Tile context capture is unavailable.")?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        f()
    })
    .await
    .map_err(|_| "internal_error: Could not read tile context.")?
}

pub async fn run(
    db: Arc<Mutex<Connection>>,
    cache_root: PathBuf,
    settings_path: PathBuf,
    validate: bool,
    payload: Value,
    policy: Option<ManagedPolicySummary>,
) -> Result<Value, String> {
    if !payload["drafts"].is_object()
        || Reference::from_node(&payload["tile"]).is_none()
        || !matches!(
            payload["stage"].as_str(),
            Some("spec" | "plan" | "execute" | "ship")
        )
        || payload.to_string().len() > 2 * 1024 * 1024
    {
        return Err("Invalid or oversized tile request.".into());
    }
    struct Cancellation(Arc<AtomicBool>);
    impl Drop for Cancellation {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Relaxed);
        }
    }
    let cancellation = Cancellation(Arc::new(AtomicBool::new(false)));
    let service =
        TileContextService::new(db, cache_root).with_cancellation(Arc::clone(&cancellation.0));
    tokio::time::timeout(Duration::from_secs(240), async move {
        if validate {
            return blocking(move || {
                let snapshot = service.validation_snapshot(&payload)?;
                let proposal = &payload["proposal"];
                let owners = validation::check(proposal, &snapshot, &payload["tile"])?;
                TileContextService::draft_base(
                    &snapshot,
                    &owners.cards,
                    owners.product,
                    owners.design,
                )
            })
            .await;
        }
        let messages = array(&payload["messages"]);
        if messages.is_empty()
            || messages.iter().any(|v| {
                !v.as_str()
                    .is_some_and(|s| !s.trim().is_empty() && s.len() <= 32768)
            })
            || !payload["modelSelection"]["instanceId"].is_string()
            || !payload["modelSelection"]["model"].is_string()
        {
            return Err("Choose a model and enter a request.".into());
        }
        let svc = service.clone();
        let data = payload.clone();
        let snapshot = blocking(move || svc.snapshot(&data)).await?;
        generate(service, settings_path, payload, snapshot, policy).await
    })
    .await
    .map_err(|_| "provider_failed: The tile request timed out.")?
}
