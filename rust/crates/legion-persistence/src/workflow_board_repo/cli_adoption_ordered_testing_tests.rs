use super::*;
use serde_json::json;

#[test]
fn ordered_roles_require_exact_owned_check_and_literal_permitted_files() {
    let value = json!({"lenses":[],"alternatives":[],"alternativesRevisionCount":0,"selectedAlternativeId":null,"selectionRationale":null,"strategy":null,"strategyRationale":null,"strategyMetadata":null,"granularity":null,"tasks":[{"taskId":"task","title":"Task","filesAllowed":["src/input.rs","tests/input.mjs"],"filesForbidden":[],"verificationCommands":[["node","tests/input.mjs"]],"testingMethod":"test-first","testingIntent":{"behavior":"Retain output","testInterface":"Local process","orderEvidence":{"checkId":"check","testPaths":["tests/input.mjs"],"implementationPaths":["src/input.rs"]}}}],"checks":[{"id":"check","ownerTaskId":"task","criterionId":"AC-01","argv":["node","tests/input.mjs"]}],"acMappings":[],"planDigest":null,"tasksDigest":null,"updatedAt":"now"});
    let plan: Plan = serde_json::from_value(value.clone()).expect("Plan");
    validate(&plan, &plan.tasks[0], false).expect("exact declaration");
    for (path, change) in [
        ("/checks/0/ownerTaskId", json!("foreign")),
        ("/checks/0/argv", json!(["node", "different.mjs"])),
        (
            "/tasks/0/testingIntent/orderEvidence/testPaths",
            json!(["src/input.rs"]),
        ),
        (
            "/tasks/0/testingIntent/orderEvidence/implementationPaths",
            json!(["unowned.rs"]),
        ),
        ("/tasks/0/filesForbidden", json!(["src/input.rs"])),
        ("/tasks/0/filesAllowed", json!(["**"])),
    ] {
        let mut altered = value.clone();
        *altered.pointer_mut(path).expect("pointer") = change;
        if let Ok(plan) = serde_json::from_value::<Plan>(altered) {
            assert!(validate(&plan, &plan.tasks[0], false).is_err(), "{path}");
        }
    }
    let mut pending = plan;
    pending.tasks[0]
        .testing_intent
        .as_mut()
        .expect("intent")
        .order_evidence = legion_contracts::orchestration::PatchValue::Absent;
    assert!(validate(&pending, &pending.tasks[0], false).is_err());
    validate(&pending, &pending.tasks[0], true).expect("only prospective source declaration");
    assert_eq!(limitations(&[]).expect("absent"), None);
    assert_eq!(
        limitations(&["Local only".into()]).expect("single"),
        Some("Local only")
    );
    assert!(limitations(&["One".into(), "Two".into()]).is_err());
}
