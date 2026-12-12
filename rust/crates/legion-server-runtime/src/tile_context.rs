use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use legion_contracts::ids::{ProjectId, WorkflowCardId};
use legion_persistence::project_store::find_project_by_id_or_workspace;
use legion_persistence::workflow_board_repo::execution_queries::get_card_execution_context;
use legion_persistence::workflow_board_repo::list_project_cards;
use rusqlite::{Connection, OptionalExtension as _};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

use crate::architecture_service::ArchitectureService;
use crate::workflow_board_hydration_m3::to_card_detail_from_execution;

#[path = "tile_context/graph.rs"]
mod graph;
#[cfg(test)]
#[path = "tile_context/tests.rs"]
mod tests;

const MAX_CONTEXT_BYTES: usize = 8 * 1024 * 1024;
const MAX_SOURCE_BYTES: usize = 128 * 1024;

#[derive(Clone)]
pub struct TileContextService {
    db: Arc<Mutex<Connection>>,
    architecture: ArchitectureService,
    cancellation: Option<Arc<AtomicBool>>,
}

impl TileContextService {
    #[must_use]
    pub fn new(db: Arc<Mutex<Connection>>, cache_root: PathBuf) -> Self {
        Self {
            architecture: ArchitectureService::new(Arc::clone(&db), cache_root),
            db,
            cancellation: None,
        }
    }

    pub(crate) fn with_cancellation(mut self, cancellation: Arc<AtomicBool>) -> Self {
        self.architecture = self
            .architecture
            .with_cancellation(Arc::clone(&cancellation));
        self.cancellation = Some(cancellation);
        self
    }

    fn require_active(&self) -> Result<(), String> {
        if self
            .cancellation
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::Relaxed))
        {
            Err("cancelled: Tile context capture was cancelled.".into())
        } else {
            Ok(())
        }
    }

    pub fn snapshot(&self, input: &Value) -> Result<Value, String> {
        self.capture(input, true)
    }

    fn capture(&self, input: &Value, for_model: bool) -> Result<Value, String> {
        self.require_active()?;
        let project_id = project_id(input)?;
        let selected_card = (if input["tile"]["kind"] == "feature" {
            input["tile"]["id"].as_str()
        } else {
            input["tile"]["cardId"].as_str()
        })
        .map(WorkflowCardId::new)
        .transpose()
        .map_err(|error| error.to_string())?;
        let mut result = self.workflow(&project_id, input)?;
        let mut limitations = Vec::new();
        let root = self.architecture.project_root(&project_id, None);
        let architecture = match &root {
            Ok(root) => match self.architecture.current_root_snapshot(root) {
                Ok(snapshot) => {
                    if snapshot.coverage.limited
                        || snapshot.coverage.skipped_files > 0
                        || snapshot.coverage.unsupported_files > 0
                        || snapshot.coverage.unresolved_imports > 0
                    {
                        limitations.push(json!("Architecture analysis has unsupported, skipped, or unresolved source inputs. See coverage for details."));
                    }
                    compact_architecture(snapshot.as_ref())
                }
                Err(error) => {
                    limitations.push(json!(format!(
                        "Architecture is unavailable: {}",
                        error.message
                    )));
                    Value::Null
                }
            },
            Err(error) => {
                limitations.push(json!(format!(
                    "Architecture is unavailable: {}",
                    error.message
                )));
                Value::Null
            }
        };
        self.require_active()?;
        let feature_architecture = if let Some(card_id) = selected_card {
            match self.architecture.project_root(&project_id, Some(&card_id)) {
                Ok(feature_root) if root.as_ref().is_ok_and(|root| *root == feature_root) => {
                    architecture.clone()
                }
                Ok(feature_root) => match self.architecture.current_root_snapshot(&feature_root) {
                    Ok(snapshot) => compact_architecture(snapshot.as_ref()),
                    Err(error) => {
                        limitations.push(json!(format!(
                            "The selected feature's architecture is unavailable: {}",
                            error.message
                        )));
                        Value::Null
                    }
                },
                Err(error) => {
                    limitations.push(json!(format!(
                        "The selected feature's architecture is unavailable: {}",
                        error.message
                    )));
                    Value::Null
                }
            }
        } else {
            Value::Null
        };
        self.require_active()?;
        let (nodes, edges, isolated) = graph::project(&result);
        let mut identity = result.clone();
        prune(&mut identity);
        identity["architectureRevision"] = architecture["sourceRevision"].clone();
        identity["featureArchitectureRevision"] = feature_architecture["sourceRevision"].clone();
        let revision = fingerprint(&identity)?;
        result["architecture"] = architecture;
        result["featureArchitecture"] = feature_architecture;
        result["nodes"] = Value::Array(nodes);
        result["edges"] = Value::Array(edges);
        result["isolated"] = Value::Array(isolated);
        result["revision"] = json!(revision);
        result["limitations"] = Value::Array(limitations);
        result["stages"] = json!(["spec", "plan", "execute", "ship", "architecture"]);
        if for_model {
            prune(&mut result);
        }
        if serde_json::to_vec(&identity)
            .map_err(|error| error.to_string())?
            .len()
            > MAX_CONTEXT_BYTES
        {
            return Err("This project's context exceeds the assistant's 8 MiB limit. No project nodes were silently omitted.".into());
        }
        Ok(result)
    }

    pub(crate) fn validation_snapshot(&self, input: &Value) -> Result<Value, String> {
        let snapshot = self.capture(input, false)?;
        if input["proposal"]["revision"] != snapshot["revision"] {
            return Err("stale_context: The project changed. Refine this proposal against the current workspace.".into());
        }
        Ok(snapshot)
    }

    pub(crate) fn draft_base(
        snapshot: &Value,
        card_ids: &[String],
        product: bool,
        design: bool,
    ) -> Result<Value, String> {
        let requested: BTreeSet<&str> = card_ids.iter().map(String::as_str).collect();
        let cards = snapshot["cards"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|card| {
                card["cardId"]
                    .as_str()
                    .is_some_and(|id| requested.contains(id))
            })
            .cloned()
            .collect::<Vec<_>>();
        if cards.len() != requested.len() {
            return Err("One or more proposed features are unavailable in this project.".into());
        }
        let mut base = json!({"cards": cards});
        if product && !snapshot["product"].is_null() {
            base["product"] = snapshot["product"].clone();
        }
        if design && !snapshot["design"].is_null() {
            base["design"] = snapshot["design"].clone();
        }
        Ok(base)
    }

    pub fn read_source(
        &self,
        project_id: &ProjectId,
        card_id: Option<&WorkflowCardId>,
        path: &str,
    ) -> Result<Value, String> {
        let root = self
            .architecture
            .project_root(project_id, card_id)
            .map_err(|error| error.message)?;
        let (content, digest) = crate::workflow_board_fs::read_confined_input_file(&root, path)
            .map_err(|error| error.to_string())?;
        let mut end = content.len().min(MAX_SOURCE_BYTES);
        while !content.is_char_boundary(end) {
            end -= 1;
        }
        Ok(json!({
            "path": path, "digest": digest, "content": &content[..end],
            "limited": end != content.len(), "totalBytes": content.len(),
        }))
    }

    fn workflow(&self, project_id: &ProjectId, input: &Value) -> Result<Value, String> {
        let db = self
            .db
            .lock()
            .map_err(|_| "The project database is unavailable.")?;
        let project = find_project_by_id_or_workspace(&*db, project_id.as_str())
            .map_err(|error| error.to_string())?
            .filter(|project| project.id == project_id.as_str())
            .ok_or("The selected project is unavailable.")?;
        let release =
            legion_persistence::product_release_repo::get_release(&db, project_id.as_str())
                .map_err(|error| error.to_string())?;
        // The release reader owns a transaction, so capture it before the shared read snapshot.
        let tx = db
            .unchecked_transaction()
            .map_err(|error| error.to_string())?;
        let release_revision = legion_persistence::product_release_repo::get_release_revision(
            &tx,
            project_id.as_str(),
        )
        .map_err(|error| error.to_string())?;
        let release = serde_json::to_value(release).map_err(|error| error.to_string())?;
        if release["revision"].as_u64() != Some(release_revision) {
            return Err(
                "The release changed while reading project context. Retry the request.".into(),
            );
        }
        let product =
            legion_persistence::product_target_repo::get_product(&tx, project_id.as_str())
                .map_err(|error| error.to_string())?;
        let design = legion_persistence::product_design_repo::get_design(&tx, project_id.as_str())
            .map_err(|error| error.to_string())?;
        let summaries =
            list_project_cards(&tx, project_id.as_str()).map_err(|error| error.to_string())?;
        let mut cards = Vec::with_capacity(summaries.len());
        let mut captured_bytes = 0usize;
        for summary in summaries {
            self.require_active()?;
            let execution = get_card_execution_context(&tx, &summary.card_id)
                .map_err(|error| error.to_string())?;
            let detail = to_card_detail_from_execution(&execution, &[], Vec::new())
                .map_err(|error| error.to_string())?;
            let card = serde_json::to_value(detail).map_err(|error| error.to_string())?;
            captured_bytes = captured_bytes.saturating_add(
                serde_json::to_vec(&card)
                    .map_err(|error| error.to_string())?
                    .len(),
            );
            if captured_bytes > MAX_CONTEXT_BYTES {
                return Err("This project's context exceeds the assistant's 8 MiB limit. No project nodes were silently omitted.".into());
            }
            cards.push(card);
        }
        cards.sort_by(|a, b| a["cardId"].as_str().cmp(&b["cardId"].as_str()));
        let objective: Option<String> = tx.query_row(
            "SELECT snapshot_json FROM workflow_execution_objectives WHERE project_id=?1 ORDER BY rowid DESC LIMIT 1",
            [project_id.as_str()], |row| row.get(0),
        ).optional().map_err(|error| error.to_string())?;
        tx.commit().map_err(|error| error.to_string())?;
        let result = json!({
            "project": {"id": project.id, "title": project.title, "workspaceRoot": project.workspace_root},
            "cards": cards, "product": product, "design": design, "release": release,
            "drafts": input.get("drafts").cloned().unwrap_or_else(|| json!({})),
            "objective": objective.map(|raw| serde_json::from_str::<Value>(&raw)).transpose().map_err(|error| error.to_string())?,
        });
        validate_drafts(&result)?;
        if serde_json::to_vec(&result)
            .map_err(|error| error.to_string())?
            .len()
            > MAX_CONTEXT_BYTES
        {
            return Err("This project's context exceeds the assistant's 8 MiB limit. No project nodes were silently omitted.".into());
        }
        self.require_active()?;
        Ok(result)
    }
}

fn project_id(input: &Value) -> Result<ProjectId, String> {
    ProjectId::new(
        input["projectId"]
            .as_str()
            .ok_or("A project is required.")?,
    )
    .map_err(|error| error.to_string())
}

fn validate_drafts(snapshot: &Value) -> Result<(), String> {
    if let Some(features) = snapshot["drafts"]["features"].as_object() {
        for (id, draft) in features {
            let card = snapshot["cards"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|card| card["cardId"].as_str() == Some(id));
            let Some(card) = card else {
                return Err("A local feature draft does not belong to this project.".into());
            };
            if draft["baseRevision"]
                .as_u64()
                .is_some_and(|revision| card["revision"].as_u64() != Some(revision))
            {
                return Err(
                    "A local feature draft is stale. Reconcile it before asking the assistant."
                        .into(),
                );
            }
        }
    }
    for (name, field) in [("product", "baselineId"), ("design", "currentBaselineId")] {
        let version = &snapshot["drafts"]["versions"][name];
        if version["revision"]
            .as_u64()
            .is_some_and(|revision| snapshot[name]["revision"].as_u64() != Some(revision))
        {
            return Err(format!(
                "The local {name} draft is stale. Reconcile it before asking the assistant."
            ));
        }
        let current = if name == "product" {
            &snapshot[name]["accepted"][field]
        } else {
            &snapshot[name][field]
        };
        if let Some(expected) = version.get(field)
            && expected != current
        {
            return Err(format!(
                "The local {name} draft's baseline changed. Reconcile it before asking the assistant."
            ));
        }
    }
    Ok(())
}

fn prune(value: &mut Value) {
    match value {
        Value::Object(fields) => {
            for key in [
                "revisions",
                "stdoutExcerpt",
                "stderrExcerpt",
                "generatedAt",
                "stageUsage",
                "modelSelection",
                "runtimeMode",
                "interactionMode",
                "cliAdoptionReview",
                "recoveryState",
            ] {
                fields.remove(key);
            }
            for value in fields.values_mut() {
                prune(value);
            }
        }
        Value::Array(values) => values.iter_mut().for_each(prune),
        _ => {}
    }
}

fn compact_architecture(snapshot: &legion_architecture::ArchitectureSnapshot) -> Value {
    json!({
        "sourceRevision": snapshot.source_revision,
        "coverage": snapshot.coverage,
        "nodes": snapshot.nodes.iter().map(|node| json!({
            "id": node.id, "kind": node.kind, "name": node.name,
            "path": node.path, "parentId": node.parent_id,
        })).collect::<Vec<_>>(),
        "edges": snapshot.edges.iter().map(|edge| json!({
            "source": edge.source, "target": edge.target, "kind": edge.kind,
        })).collect::<Vec<_>>(),
    })
}

fn fingerprint(value: &Value) -> Result<String, String> {
    let mut canonical = value.clone();
    canonicalize(&mut canonical);
    let bytes = serde_json::to_vec(&canonical).map_err(|error| error.to_string())?;
    Ok(format!("sha256:{:x}", Sha256::digest(bytes)))
}

fn canonicalize(value: &mut Value) {
    match value {
        Value::Object(fields) => {
            fields.sort_keys();
            for value in fields.values_mut() {
                canonicalize(value);
            }
        }
        Value::Array(values) => values.iter_mut().for_each(canonicalize),
        _ => {}
    }
}
