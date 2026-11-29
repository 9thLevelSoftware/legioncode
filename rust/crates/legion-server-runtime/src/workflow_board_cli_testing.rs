use std::collections::BTreeSet;

use legion_contracts::workflow_board::{
    WorkflowBoardCliImportPreparationReview as Review,
    WorkflowBoardCliTestingEvidenceBoundary as Boundary, WorkflowBoardCliTestingMethod as Method,
    WorkflowBoardCliTestingMethodPreview as Preview,
};

use crate::workflow_board_cli_scan::ScannedTask;

fn diagnostic(
    diagnostics: &mut Vec<String>,
    index: usize,
    code: &str,
    message: impl std::fmt::Display,
) {
    if diagnostics.len() < 64 {
        diagnostics.push(format!("testingMethods[{index}]: [{code}] {message}"));
    } else if diagnostics.len() == 64 {
        diagnostics.push("[diagnostic_limit] Additional testing method diagnostics omitted".into());
    }
}

pub(crate) fn inspect(review: &Review, tasks: &[ScannedTask]) -> Option<Preview> {
    let source = review.source_document.get("testingMethods")?;
    let mut preview = Preview {
        methods: vec![],
        diagnostics: vec![],
        evidence_boundary: Boundary::DeclaredMethodology,
    };
    let Some(entries) = source.as_array().filter(|entries| {
        entries.len() <= 512
            && serde_json::to_vec(source).is_ok_and(|bytes| bytes.len() <= 128 * 1024)
    }) else {
        preview.diagnostics.push(
            "[method_structure] Testing methods must be an array within 512 entries and 128 KiB; original source retained".into(),
        );
        return Some(preview);
    };
    let task_ids: BTreeSet<_> = tasks
        .iter()
        .filter(|task| task.source_spec_id.as_deref() == Some(&review.assessment.spec_id))
        .map(|task| task.id.as_str())
        .collect();
    let mut declared = BTreeSet::new();
    for (index, entry) in entries.iter().enumerate() {
        let method = match serde_json::from_value::<Method>(entry.clone()) {
            Ok(method) => method,
            Err(error) => {
                diagnostic(&mut preview.diagnostics, index, "method_structure", error);
                continue;
            }
        };
        if !task_ids.contains(method.task_id.trim()) {
            diagnostic(
                &mut preview.diagnostics,
                index,
                "unknown_task",
                &method.task_id,
            );
        }
        if !declared.insert(method.task_id.trim().to_owned()) {
            diagnostic(
                &mut preview.diagnostics,
                index,
                "duplicate_task",
                &method.task_id,
            );
        }
        if [&method.task_id, &method.behavior, &method.test_interface]
            .into_iter()
            .chain(method.limitations.iter())
            .any(|text| text.trim().is_empty())
        {
            diagnostic(
                &mut preview.diagnostics,
                index,
                "blank_text",
                "Task, behavior, test interface and declared limitations require nonblank source text",
            );
        }
        preview.methods.push(method);
    }
    Some(preview)
}
