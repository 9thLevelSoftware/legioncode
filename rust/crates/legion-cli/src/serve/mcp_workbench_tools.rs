//! Workbench MCP tool schemas.

use serde_json::{Value, json};

/// Returns the JSON tool definitions for the three `legion_workbench_*` MCP tools.
pub(in crate::serve) fn list_workbench_tools(
    name: &dyn Fn(&str) -> String,
    read_only_only: bool,
) -> Vec<Value> {
    let mut tools = vec![json!({
        "name": name("workbench_read_context_pack"),
        "description": "Read or refresh the scoped ContextPackReport (repo map budget, skills loaded, exposed MCP tools count, BaselineManifest digest, stale sources, and poisoning warnings).",
        "inputSchema": {
            "type": "object",
            "properties": {
                "projectId": { "type": "string" },
                "cardId": { "type": "string" },
                "runId": { "type": "string" },
                "refresh": { "type": "boolean" },
                "repoMapBudgetLines": { "type": "integer", "minimum": 1 }
            }
        }
    })];
    if !read_only_only {
        tools.push(json!({
            "name": name("workbench_propose_lesson"),
            "description": "Submit a reviewable Codify LessonProposal (unified diff targeting AGENTS.md, oxlint_rule, aegis_policy, aegis_fixture, skill, or eval_case). Never promotes or writes files without human approval.",
            "inputSchema": {
                "type": "object",
                "required": ["title", "summary", "targetKind", "targetPath", "proposedDiff"],
                "properties": {
                    "projectId": { "type": "string" },
                    "lessonId": { "type": "string" },
                    "title": { "type": "string" },
                    "summary": { "type": "string" },
                    "targetKind": {
                        "type": "string",
                        "enum": ["agents_md", "oxlint_rule", "aegis_policy", "aegis_fixture", "skill", "eval_case"]
                    },
                    "targetPath": { "type": "string" },
                    "proposedDiff": { "type": "string" },
                    "sourceRefs": { "type": "array", "items": { "type": "string" } },
                    "incidentIds": { "type": "array", "items": { "type": "string" } },
                    "recurrenceCount": { "type": "integer", "minimum": 1 }
                }
            }
        }));
        tools.push(json!({
            "name": name("workbench_report_sensor"),
            "description": "Report a computational or inferential sensor status summary into the project Harness Health registry.",
            "inputSchema": {
                "type": "object",
                "required": ["sensorId", "label", "kind", "sensorStatus"],
                "properties": {
                    "projectId": { "type": "string" },
                    "sensorId": { "type": "string" },
                    "label": { "type": "string" },
                    "kind": { "type": "string", "enum": ["computational", "inferential"] },
                    "sensorStatus": { "type": "string", "enum": ["idle", "running", "passed", "failed", "skipped", "unavailable"] },
                    "detail": { "type": "string" }
                }
            }
        }));
    }
    tools
}
