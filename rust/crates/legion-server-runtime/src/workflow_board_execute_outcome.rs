#![forbid(unsafe_code)]
//! Reads the structured task outcome an Execute agent reports at the end of its turn.

use legion_workflows::traits::{AgentEnding, AgentResult};
use serde::Deserialize;

use crate::workflow_board_reply_json::{ReplyObject, sole_object_with_key};

const REPORT_EXCERPT_CHARS: usize = 600;

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ExecuteOutcome {
    pub status: &'static str,
    /// The agent's own words, shown when the task does not complete.
    pub report: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReportedOutcome {
    #[serde(default)]
    task_id: Option<String>,
    outcome_status: String,
    #[serde(default)]
    summary: Option<String>,
}

pub(crate) fn parse_execute_outcome(res: &AgentResult, task_id: &str) -> ExecuteOutcome {
    if res.ending != AgentEnding::Completed {
        return ExecuteOutcome {
            status: "failed",
            report: Some(res.detail.clone()),
        };
    }
    let blocked = |reason: &str| ExecuteOutcome {
        status: "blocked",
        report: Some(format!(
            "The agent's task outcome could not be used: {reason}."
        )),
    };
    let reported = match (
        &res.output,
        sole_object_with_key(&res.reply, "outcomeStatus"),
    ) {
        (Some(output), _) if output.get("outcomeStatus").is_some() => {
            serde_json::from_value::<ReportedOutcome>(output.clone())
        }
        (_, ReplyObject::Found(raw)) => serde_json::from_str(raw),
        (_, ReplyObject::Ambiguous) => {
            return blocked("the reply does not contain exactly one well-formed outcome");
        }
        // Older threads and plain replies carry no outcome, so the file changes decide.
        (_, ReplyObject::Missing) => {
            return ExecuteOutcome {
                status: "completed",
                report: excerpt(&res.reply),
            };
        }
    };
    let reported = match reported {
        Ok(reported) => reported,
        Err(error) => return blocked(&error.to_string()),
    };
    if reported
        .task_id
        .as_deref()
        .is_some_and(|id| id.trim() != task_id)
    {
        return blocked("it names a different task");
    }
    let status = match reported.outcome_status.trim() {
        "completed" => "completed",
        "blocked" => "blocked",
        "failed" => "failed",
        _ => return blocked("`outcomeStatus` must be `completed`, `blocked`, or `failed`"),
    };
    ExecuteOutcome {
        status,
        report: reported.summary.as_deref().and_then(excerpt),
    }
}

fn excerpt(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let mut chars = text.chars();
    let mut out: String = chars.by_ref().take(REPORT_EXCERPT_CHARS).collect();
    if chars.next().is_some() {
        out.push('…');
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn execute_outcome_uses_one_valid_report_and_blocks_on_unusable_ones() {
        let outcome = |ending, reply: &str| {
            parse_execute_outcome(
                &AgentResult {
                    ending,
                    reply: reply.to_owned(),
                    detail: "provider exited".to_owned(),
                    output: None,
                },
                "T1",
            )
        };
        let cases = [
            (
                r#"{"taskId":"T1","outcomeStatus":"completed","summary":"Done"}"#,
                "completed",
            ),
            (
                "```json\n{\"outcomeStatus\":\"blocked\",\"summary\":\"No access\"}\n```",
                "blocked",
            ),
            (r#"{"taskId":"T1","outcomeStatus":"failed"}"#, "failed"),
            ("Implemented the change.", "completed"),
            (r#"{"taskId":"T2","outcomeStatus":"completed"}"#, "blocked"),
            (r#"{"taskId":"T1","outcomeStatus":"done"}"#, "blocked"),
            (
                r#"{"outcomeStatus":"completed"} {"outcomeStatus":"blocked"}"#,
                "blocked",
            ),
            (r#"{"outcomeStatus":"completed""#, "blocked"),
        ];
        for (reply, status) in cases {
            assert_eq!(
                outcome(AgentEnding::Completed, reply).status,
                status,
                "{reply}"
            );
        }
        let stopped = outcome(AgentEnding::Failed, r#"{"outcomeStatus":"completed"}"#);
        assert_eq!(stopped.status, "failed");
        assert_eq!(stopped.report.as_deref(), Some("provider exited"));
    }
}
