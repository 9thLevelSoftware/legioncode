use super::*;
use serde_json::json;
#[test]
fn assurance_source_preserves_sole_choice_and_exact_scope() -> Result<()> {
    let subject = legion_contracts::workflow_board::WorkflowBoardComponentAssuranceSourceSubject {
        source_digest: String::new(),
        assurance_manifest_digest: String::new(),
        spec_manifest_digest: String::new(),
        source_plan_path: String::new(),
        source_plan_sha256: String::new(),
        source_method_key: String::new(),
        source_method_sha256: String::new(),
        criterion_id: "AC".into(),
        method_id: "price".into(),
        validator_id: "native-price".into(),
        asset_entry_id: String::new(),
        asset_entry_digest: String::new(),
    };
    let original = json!({"criterionId":"AC","taskIds":["task"],"methods":[{"id":"price","kind":"assurance","validatorId":"native-price","expectedObservation":"original observation"}]});
    let (tasks, method) = source_method(&original, &subject)?;
    assert_eq!(tasks, ["task"]);
    assert_eq!(method["expectedObservation"], "original observation");
    let mut sole = original.clone();
    sole["methodSelection"] = json!("sole_method");
    assert!(source_method(&sole, &subject).is_ok());
    sole["methodSelection"] = json!("explicit_method");
    assert!(source_method(&sole, &subject).is_ok());
    let mut alternatives = original.clone();
    alternatives["methodSelection"] = json!("explicit_method");
    alternatives["methods"] = json!([
        {"id":"check","kind":"task_check","taskId":"task","command":"git diff --exit-code","expectedObservation":"Input preserved"},
        original["methods"][0]
    ]);
    assert_eq!(
        source_method(&alternatives, &subject)?.1,
        &original["methods"][0]
    );
    alternatives["methodSelection"] = json!("sole_method");
    assert!(source_method(&alternatives, &subject).is_err());
    for change in [
        "wrong-kind",
        "foreign-validator",
        "duplicate-task",
        "unknown",
        "conditional",
        "alternative",
    ] {
        let mut changed = original.clone();
        match change {
            "wrong-kind" => changed["methods"][0]["kind"] = json!("external"),
            "foreign-validator" => changed["methods"][0]["validatorId"] = json!("foreign"),
            "duplicate-task" => changed["taskIds"] = json!(["task", "task"]),
            "unknown" => changed["pass"] = json!(true),
            "conditional" => changed["notApplicableWhen"] = json!("locally ignored"),
            "alternative" => {
                changed["methods"] = json!([original["methods"][0], original["methods"][0]]);
            }
            _ => return Err(blocked("Unknown fixture mutation")),
        }
        assert!(source_method(&changed, &subject).is_err(), "{change}");
    }
    Ok(())
}
