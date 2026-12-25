use super::{FrozenOutputScope, OutputDelta, VerificationOutputAnchor, capture, classify};
use legion_contracts::workflow_board::{WorkflowBoardPlannedCheck, WorkflowBoardTaskContract};
use serde_json::json;

/// macOS keeps its temporary directory behind the `/var` link, and exact evidence refuses links.
fn physical_tempdir() -> std::io::Result<tempfile::TempDir> {
    let parent = std::env::temp_dir();
    #[cfg(unix)]
    let parent = parent.canonicalize()?;
    tempfile::tempdir_in(parent)
}

fn fixture() -> (
    VerificationOutputAnchor,
    WorkflowBoardTaskContract,
    WorkflowBoardPlannedCheck,
) {
    let anchor = VerificationOutputAnchor {
        approval_id: "approval-exact".into(),
        plan_digest: format!("sha256:{}", "a".repeat(64)),
        policy_digest: format!("sha256:{}", "b".repeat(64)),
        runner_digest: format!("sha256:{}", "c".repeat(64)),
        execution_id: "execution-exact".into(),
    };
    let task = serde_json::from_value(json!({"taskId":"task","title":"Produce exact output","filesAllowed":["data/result.json"],"filesForbidden":["src/input.rs"],"expectedArtifacts":["data/result.json"],"verificationCommands":[["fixture-runner","--write-output"]],"testingMethod":"existing-checks"})).expect("task");
    let check = serde_json::from_value(
        json!({"id":"task-check","ownerTaskId":"task","argv":["fixture-runner","--write-output"]}),
    )
    .expect("check");
    (anchor, task, check)
}
#[test]
fn captures_exact_regular_output_and_refuses_undeclared_or_foreign_changes()
-> Result<(), Box<dyn std::error::Error>> {
    let temp = physical_tempdir()?;
    std::fs::create_dir(temp.path().join("data"))?;
    std::fs::create_dir(temp.path().join("src"))?;
    std::fs::write(temp.path().join("src/input.rs"), b"unchanged")?;
    let (anchor, task, check) = fixture();
    let scope = FrozenOutputScope::freeze(anchor.clone(), &task, &check, 0)?;
    let before = capture(temp.path(), &scope)?;
    assert!(matches!(
        classify(&scope, &before, &before)?,
        OutputDelta::Unchanged
    ));
    std::fs::write(temp.path().join("data/result.json"), b"{\"ok\":true}")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(
            temp.path().join("data/result.json"),
            std::fs::Permissions::from_mode(0o640),
        )?;
    }
    let after = capture(temp.path(), &scope)?;
    assert!(
        before.require_identical(&after).is_err(),
        "an allowed output change before spawn cannot be attributed to the command"
    );
    let OutputDelta::Observed(observed) = classify(&scope, &before, &after)? else {
        panic!("expected output observation")
    };
    assert!(observed.before.is_none());
    assert_eq!(
        observed.after.sha256,
        legion_workflows::sha256_prefixed(b"{\"ok\":true}")
    );
    assert_eq!(observed.after.bytes, 11);
    #[cfg(windows)]
    assert_eq!(observed.after.mode, "native:666");
    #[cfg(unix)]
    assert_eq!(observed.after.mode, "native:640");
    assert_eq!(observed.integrity, "untrusted");
    assert_eq!(observed.confidentiality, "sealed");
    let encoded = serde_json::to_string(&observed)?;
    assert!(!encoded.contains(temp.path().to_str().ok_or("root")?));
    assert!(!encoded.contains("fixture-runner"));
    assert!(!encoded.contains("{\\\"ok\\\":true}"));
    std::fs::write(temp.path().join("src/input.rs"), b"undeclared mutation")?;
    assert!(classify(&scope, &after, &capture(temp.path(), &scope)?).is_err());
    let mut foreign = anchor;
    foreign.approval_id = "foreign-approval".into();
    let foreign = FrozenOutputScope::freeze(foreign, &task, &check, 0)?;
    assert!(classify(&foreign, &before, &after).is_err());
    let other = physical_tempdir()?;
    std::fs::create_dir(other.path().join("data"))?;
    assert!(classify(&scope, &before, &capture(other.path(), &scope)?).is_err());
    Ok(())
}
#[test]
fn scope_requires_exact_task_command_and_output_without_assumed_defaults() {
    let (anchor, mut task, mut check) = fixture();
    assert!(FrozenOutputScope::freeze(anchor.clone(), &task, &check, 1).is_err());
    check.argv.push("substituted".into());
    assert!(FrozenOutputScope::freeze(anchor.clone(), &task, &check, 0).is_err());
    let (_, _, check) = fixture();
    task.files_forbidden = Some(vec!["DATA/RESULT.JSON".into()]);
    assert!(FrozenOutputScope::freeze(anchor.clone(), &task, &check, 0).is_err());
    task.files_forbidden = Some(vec!["src/input.rs".into()]);
    task.files_allowed = vec!["data/*".into()];
    assert!(FrozenOutputScope::freeze(anchor.clone(), &task, &check, 0).is_err());
    task.files_allowed = vec!["data/result.json".into()];
    task.expected_artifacts = Some(vec![]);
    assert!(FrozenOutputScope::freeze(anchor, &task, &check, 0).is_err());
}
#[test]
fn hardlinked_output_and_deletion_never_receive_regular_output_provenance()
-> Result<(), Box<dyn std::error::Error>> {
    let temp = physical_tempdir()?;
    std::fs::create_dir(temp.path().join("data"))?;
    let (anchor, task, check) = fixture();
    let scope = FrozenOutputScope::freeze(anchor, &task, &check, 0)?;
    std::fs::write(temp.path().join("data/result.json"), b"original")?;
    let before = capture(temp.path(), &scope)?;
    std::fs::remove_file(temp.path().join("data/result.json"))?;
    assert!(classify(&scope, &before, &capture(temp.path(), &scope)?).is_err());
    std::fs::write(temp.path().join("data/alias.json"), b"alias")?;
    std::fs::hard_link(
        temp.path().join("data/alias.json"),
        temp.path().join("data/result.json"),
    )?;
    assert!(capture(temp.path(), &scope).is_err());
    Ok(())
}

#[cfg(unix)]
#[test]
fn missing_output_below_a_linked_parent_is_not_a_confined_absence()
-> Result<(), Box<dyn std::error::Error>> {
    let temp = physical_tempdir()?;
    let outside = physical_tempdir()?;
    std::os::unix::fs::symlink(outside.path(), temp.path().join("data"))?;
    let (anchor, task, check) = fixture();
    let scope = FrozenOutputScope::freeze(anchor, &task, &check, 0)?;
    assert!(capture(temp.path(), &scope).is_err());
    Ok(())
}
