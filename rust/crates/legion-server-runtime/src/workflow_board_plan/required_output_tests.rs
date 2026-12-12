use super::*;

#[test]
fn task_updates_preserve_omitted_contract_fields_and_allow_explicit_clear()
-> Result<(), serde_json::Error> {
    let testing_intent = serde_json::json!({
        "behavior":"Preserve the last saved view after restart.",
        "testInterface":"Open the saved-session fixture through the app.",
        "orderEvidence":{"checkId":"CHK-order","testPaths":["src/test.ts"],"implementationPaths":["src/result.txt"]}
    });
    let task = serde_json::json!({"taskId":"TSK-1","title":"Produce output","filesAllowed":["src/result.txt","src/test.ts"],"testingMethod":"test-first",
        "testingIntent":testing_intent,
        "requiredOutputs":[{"path":"src/result.txt","change":"newOrChanged","content":"nonempty"}]});
    let input: WorkflowBoardUpdatePlanInput = serde_json::from_value(
        serde_json::json!({"cardId":"card-output","expectedRevision":1,"tasks":[task]}),
    )?;
    let prior = build_merged_plan_doc(None, &input, "2026-01-01T00:00:00Z");
    assert_eq!(
        serde_json::to_value(&prior.tasks[0])?["testingIntent"],
        testing_intent
    );
    let mut updated = serde_json::to_value(&input)?;
    let fields = updated["tasks"][0].as_object_mut().expect("task object");
    fields.remove("requiredOutputs");
    fields.remove("testingIntent");
    let omitted = serde_json::from_value(updated.clone())?;
    let preserved = build_merged_plan_doc(Some(&prior), &omitted, "2026-01-02T00:00:00Z");
    assert_eq!(
        preserved.tasks[0].required_outputs,
        prior.tasks[0].required_outputs
    );
    assert_eq!(
        serde_json::to_value(&preserved.tasks[0])?["testingIntent"],
        testing_intent
    );
    updated["tasks"][0]["requiredOutputs"] = serde_json::json!([]);
    updated["tasks"][0]["testingIntent"] = serde_json::json!({});
    let clear = serde_json::from_value(updated.clone())?;
    let cleared = build_merged_plan_doc(Some(&prior), &clear, "2026-01-03T00:00:00Z");
    assert_eq!(
        cleared.tasks[0].required_outputs.as_deref(),
        Some([].as_slice())
    );
    assert_eq!(
        serde_json::to_value(&cleared.tasks[0])?["testingIntent"],
        serde_json::json!({"orderEvidence":testing_intent["orderEvidence"]})
    );
    assert!(
        crate::workflow_board_render_plan::render_plan_markdown("card-output", "Output", &cleared)
            .contains("CHK-order")
    );
    assert!(
        crate::workflow_board_render_plan::render_task_contract_markdown(
            "card-output",
            &cleared.tasks[0]
        )
        .contains("CHK-order")
    );
    updated["tasks"][0]["testingIntent"] = serde_json::json!({"behavior":"Updated behavior"});
    let narrative = serde_json::from_value(updated.clone())?;
    let narrative = build_merged_plan_doc(Some(&prior), &narrative, "2026-01-04T00:00:00Z");
    assert_eq!(
        serde_json::to_value(&narrative.tasks[0])?["testingIntent"]["orderEvidence"],
        testing_intent["orderEvidence"]
    );
    updated["tasks"][0]["testingIntent"] = serde_json::json!({"orderEvidence":null});
    let clear_order = serde_json::from_value(updated)?;
    let clear_order = build_merged_plan_doc(Some(&prior), &clear_order, "2026-01-05T00:00:00Z");
    assert_eq!(
        serde_json::to_value(&clear_order.tasks[0])?["testingIntent"],
        serde_json::json!({})
    );
    Ok(())
}
