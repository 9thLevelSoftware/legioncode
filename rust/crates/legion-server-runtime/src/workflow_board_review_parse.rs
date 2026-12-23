#![forbid(unsafe_code)]
//! Review payload parsing and shared severity normalization for background turn settlement.

use legion_contracts::workflow_board::normalize_review_finding_severity;
use legion_workflows::traits::{AgentEnding, AgentResult};
use serde::Deserialize;
use uuid::Uuid;

use crate::workflow_board_reply_json::{ReplyObject, sole_object_with_key};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ParsedReviewPayload {
    pub verdict: String,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub findings: Vec<ParsedReviewFinding>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ParsedReviewFinding {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub severity: String,
    #[serde(default)]
    pub criterion_id: Option<String>,
    #[serde(default)]
    pub file: Option<String>,
    #[serde(default)]
    pub line: Option<i64>,
    pub message: String,
}

pub(crate) fn parse_review_settlement(res: &AgentResult) -> ParsedReviewPayload {
    if res.ending != AgentEnding::Completed {
        return ParsedReviewPayload {
            verdict: "failed".to_owned(),
            summary: Some(format!("Review turn ended with `{}`", res.detail)),
            findings: Vec::new(),
        };
    }
    if let Some(ref val) = res.output
        && let Ok(parsed) = serde_json::from_value::<ParsedReviewPayload>(val.clone())
        && matches!(parsed.verdict.as_str(), "pass" | "findings" | "failed")
    {
        return normalize_review_payload(parsed);
    }
    let problem = match sole_object_with_key(&res.reply, "verdict") {
        ReplyObject::Found(raw) => match serde_json::from_str::<ParsedReviewPayload>(raw) {
            Ok(parsed) if matches!(parsed.verdict.as_str(), "pass" | "findings" | "failed") => {
                return normalize_review_payload(parsed);
            }
            Ok(parsed) => format!(
                "the reported verdict `{}` is not `pass`, `findings`, or `failed`",
                parsed.verdict
            ),
            Err(error) => format!("the review JSON is invalid: {error}"),
        },
        ReplyObject::Ambiguous => {
            "the reply does not contain exactly one well-formed review verdict".to_owned()
        }
        ReplyObject::Missing => {
            "unstructured reply without structured review JSON or `legion_workflow_board_propose`"
                .to_owned()
        }
    };
    ParsedReviewPayload {
        verdict: "failed".to_owned(),
        summary: Some(format!("Independent review failed: {problem}")),
        findings: Vec::new(),
    }
}

fn normalize_review_payload(mut parsed: ParsedReviewPayload) -> ParsedReviewPayload {
    for f in &mut parsed.findings {
        if f.id.trim().is_empty() {
            f.id = format!("fnd-{}", Uuid::new_v4().simple());
        } else {
            f.id = f.id.trim().to_owned();
        }
        f.severity = normalize_review_finding_severity(Some(&f.severity)).to_owned();
    }
    if parsed.verdict == "pass" && !parsed.findings.is_empty() {
        "findings".clone_into(&mut parsed.verdict);
    }
    parsed
}

#[cfg(test)]
mod tests {
    use super::*;

    const PASS: &str =
        r#"{"stage":"review","kind":"review","verdict":"pass","summary":"Clean","findings":[]}"#;
    const FINDINGS: &str = r#"{"verdict":"findings","summary":"One","findings":[{"severity":"blocking","message":"Fix {this}"}]}"#;

    fn verdict(reply: &str) -> String {
        parse_review_settlement(&AgentResult {
            ending: AgentEnding::Completed,
            reply: reply.to_owned(),
            detail: String::new(),
            output: None,
        })
        .verdict
    }

    #[test]
    fn review_reply_accepts_one_verdict_object_and_fails_closed_otherwise() {
        let fenced = format!(
            "The board tool is unavailable, so here is the review.\n\n```json\n{PASS}\n```\nDone."
        );
        let after_code = format!("Checked `if (x) {{ y }}` and {{\"other\":1}}.\n{FINDINGS}");
        let accepted = [
            (PASS, "pass"),
            (fenced.as_str(), "pass"),
            (after_code.as_str(), "findings"),
        ];
        for (reply, expected) in accepted {
            assert_eq!(verdict(reply), expected, "{reply}");
        }

        let conflicting = format!("{PASS}\n{FINDINGS}");
        let repeated = format!("{PASS}\n{PASS}");
        let malformed_first =
            format!("{{\"verdict\":\"findings\",\"summary\":\"a \"quoted\" word\"}}\n{PASS}");
        let rejected = [
            "Verdict: pass. No findings.",
            conflicting.as_str(),
            repeated.as_str(),
            malformed_first.as_str(),
            r#"{"verdict":"findings","verdict":"pass","findings":[]}"#,
            r#"{"verdict":"approved","findings":[]}"#,
            r#"{"verdict":"pass","findings":[{"severity":"minor"}]}"#,
            r#"{"review":{"verdict":"pass"}}"#,
        ];
        for reply in rejected {
            assert_eq!(verdict(reply), "failed", "{reply}");
        }
    }
}
