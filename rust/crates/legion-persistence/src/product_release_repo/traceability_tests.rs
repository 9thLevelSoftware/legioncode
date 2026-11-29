use super::*;
use crate::sqlite::SqliteStore;
use serde_json::json;

fn source(conn: &Connection) -> Result<serde_json::Value> {
    let plan = json!({"lenses":[],"alternatives":[],"alternativesRevisionCount":0,"selectedAlternativeId":null,"selectionRationale":null,"strategy":null,"strategyRationale":null,"strategyMetadata":null,"granularity":null,"tasks":[{"taskId":"responsible-task","title":"Retain behavior","filesAllowed":["src/output.rs"],"testingMethod":"existing-checks","verificationCommands":[["git","diff","--exit-code"]]}],"checks":[{"id":"exact-check","ownerTaskId":"responsible-task","criterionId":"AC-card","argv":["git","diff","--exit-code"]}],"acMappings":[{"criterionId":"AC-card","method":"automated","checkIds":["exact-check"]}],"planDigest":"plan","tasksDigest":"tasks","updatedAt":"now"});
    conn.execute("INSERT INTO workflow_board_cards(card_id,project_id,title,stage,status,plan_digest,tasks_digest,plan_json,created_at,updated_at) VALUES('card','project','Trace','plan','active','plan','tasks',?1,'now','now')",[plan.to_string()])?;
    conn.execute("INSERT INTO workflow_board_approvals(id,card_id,gate,status,revision,artifact_digest,plan_digest,tasks_digest,approved_at) VALUES('approval','card','plan','valid',1,'plan','plan','tasks','now')",[])?;
    conn.execute("INSERT INTO workflow_board_tasks(card_id,task_id,title,verification_commands_json,created_at,updated_at) VALUES('card','responsible-task','Retain behavior','[[\"git\",\"diff\",\"--exit-code\"]]','now','now')",[])?;
    conn.execute("INSERT INTO workflow_board_planned_checks(card_id,check_id,owner_task_id,argv_json,updated_at) VALUES('card','exact-check','responsible-task','[\"git\",\"diff\",\"--exit-code\"]','now')",[])?;
    conn.execute("INSERT INTO workflow_board_ac_evidence(card_id,criterion_id,method,check_ids_json,updated_at) VALUES('card','AC-card','automated','[\"exact-check\"]','now')",[])?;
    Ok(plan)
}

#[test]
fn native_trace_requires_exact_authored_owner_argv_and_operative_criterion_link() -> Result<()> {
    let store = SqliteStore::open_in_memory().expect("database");
    let conn = store.connection();
    let plan = source(conn)?;
    let expected = ProductRequirementPlanCriterionRef {
        task_id: "responsible-task".into(),
        criterion_id: "AC-card".into(),
        check_ids: vec!["exact-check".into()],
    };
    assert_eq!(
        plan_trace(conn, "card".into())?.plan_criterion_refs,
        vec![expected]
    );
    for mutation in [
        "UPDATE workflow_board_planned_checks SET owner_task_id=NULL",
        "UPDATE workflow_board_planned_checks SET owner_task_id='AC-card'",
        "UPDATE workflow_board_planned_checks SET argv_json='[\"different\"]'",
        "UPDATE workflow_board_tasks SET verification_commands_json='[]'",
        "UPDATE workflow_board_ac_evidence SET check_ids_json='[]'",
        "UPDATE workflow_board_ac_evidence SET criterion_id='another-criterion'",
        "UPDATE workflow_board_cards SET plan_digest='new-plan'",
        "UPDATE workflow_board_approvals SET status='stale'",
        "UPDATE workflow_board_approvals SET metadata_json='{\"productGovernance\":{\"baselineId\":\"old\",\"linkSetDigest\":\"old\"}}'",
    ] {
        conn.execute_batch("SAVEPOINT mismatch")?;
        conn.execute(mutation, [])?;
        assert_eq!(
            plan_trace(conn, "card".into())?.plan_criterion_refs,
            [],
            "{mutation}"
        );
        conn.execute_batch("ROLLBACK TO mismatch; RELEASE mismatch")?;
    }
    for pointer in ["/checks/0/ownerTaskId", "/checks/0/criterionId"] {
        let mut missing = plan.clone();
        missing["checks"][0]
            .as_object_mut()
            .expect("check")
            .remove(pointer.rsplit('/').next().expect("field"));
        conn.execute(
            "UPDATE workflow_board_cards SET plan_json=?1",
            [missing.to_string()],
        )?;
        assert_eq!(plan_trace(conn, "card".into())?.plan_criterion_refs, []);
    }
    let mut absent_digest = plan.clone();
    absent_digest["planDigest"] = json!(null);
    conn.execute(
        "UPDATE workflow_board_cards SET plan_json=?1",
        [absent_digest.to_string()],
    )?;
    assert_eq!(plan_trace(conn, "card".into())?.plan_criterion_refs, []);
    conn.execute("UPDATE workflow_board_cards SET plan_json=NULL", [])?;
    assert_eq!(plan_trace(conn, "card".into())?.plan_criterion_refs, []);
    conn.execute(
        "UPDATE workflow_board_tasks SET acceptance_ids_json='[\"AC-card\"]'",
        [],
    )?;
    let legacy = plan_trace(conn, "card".into())?;
    assert_eq!(
        legacy.plan_criterion_refs,
        vec![ProductRequirementPlanCriterionRef {
            task_id: "responsible-task".into(),
            criterion_id: "AC-card".into(),
            check_ids: vec![]
        }]
    );
    assert!(
        serde_json::to_value(&legacy)?["planCriterionRefs"][0]
            .get("checkIds")
            .is_none()
    );
    Ok(())
}

#[test]
fn native_check_ids_are_deduplicated_bounded_and_report_truncation() -> Result<()> {
    let store = SqliteStore::open_in_memory().expect("database");
    let conn = store.connection();
    let mut plan = source(conn)?;
    let mut checks = vec![];
    let mut ids = vec![];
    for index in 0..10 {
        let id = format!("check-{index}");
        let mut check = plan["checks"][0].clone();
        check["id"] = json!(id);
        checks.push(check);
        conn.execute("INSERT INTO workflow_board_planned_checks(card_id,check_id,owner_task_id,argv_json,updated_at) VALUES('card',?1,'responsible-task','[\"git\",\"diff\",\"--exit-code\"]','now')",[&id])?;
        ids.push(id);
    }
    plan["checks"] = json!(checks);
    conn.execute(
        "UPDATE workflow_board_cards SET plan_json=?1",
        [plan.to_string()],
    )?;
    let mut repeated = ids.clone();
    repeated.extend(ids[..2].iter().cloned());
    conn.execute(
        "UPDATE workflow_board_ac_evidence SET check_ids_json=?1",
        [serde_json::to_string(&repeated)?],
    )?;
    let work = plan_trace(conn, "card".into())?;
    assert!(work.truncated);
    assert_eq!(work.plan_criterion_refs.len(), 1);
    assert_eq!(
        work.plan_criterion_refs[0].check_ids,
        ids[..PLAN_CRITERION_LIMIT]
    );
    Ok(())
}

#[test]
fn exact_outcome_groups_trace_manual_and_external_tasks_without_inventing_checks() -> Result<()> {
    let store = SqliteStore::open_in_memory().expect("database");
    let conn = store.connection();
    outcome_source(conn)?;
    let work = plan_trace(conn, "card".into())?;
    assert_eq!(work.plan_outcome_refs.len(), 2);
    assert_eq!(work.plan_outcome_refs[0].task_ids, ["responsible-task"]);
    assert_eq!(work.plan_outcome_refs[1].task_ids, ["external-task"]);
    assert_eq!(work.plan_outcome_refs[0].criterion_ids, ["AC-card"]);
    assert_eq!(work.plan_outcome_refs[1].criterion_ids, ["AC-external"]);
    assert_eq!(work.plan_criterion_refs, []);
    assert_eq!(work.plan_trace_gaps, []);
    for (sql, kind, target) in [
        (
            "DELETE FROM workflow_board_approvals",
            "missingCurrentPlanApproval",
            None,
        ),
        (
            "DELETE FROM workflow_board_tasks WHERE task_id='external-task'",
            "missingOperativeTask",
            Some("external-task"),
        ),
        (
            "DELETE FROM workflow_board_ac_evidence WHERE criterion_id='AC-external'",
            "missingOperativeCriterion",
            Some("AC-external"),
        ),
        (
            "UPDATE workflow_board_approvals SET status='stale'",
            "stalePlanApproval",
            None,
        ),
        (
            "UPDATE workflow_board_cards SET plan_json=NULL",
            "unavailableAuthoredPlan",
            None,
        ),
        (
            "UPDATE workflow_board_cards SET plan_json=json_set(plan_json,'$.planDigest','other')",
            "authoredPlanIdentityMismatch",
            None,
        ),
        (
            "UPDATE workflow_board_cards SET plan_json=json_set(plan_json,'$.strategyMetadata.outcomes[1].taskIds[0]','unknown-task')",
            "invalidOutcomeCoverage",
            None,
        ),
        (
            "UPDATE workflow_board_approvals SET metadata_json='{\"productGovernance\":{\"baselineId\":\"old\",\"linkSetDigest\":\"old\"}}'",
            "staleProductGovernance",
            None,
        ),
    ] {
        conn.execute_batch("SAVEPOINT trace_gap")?;
        conn.execute(sql, [])?;
        let actual = plan_trace(conn, "card".into())?;
        assert!(
            actual
                .plan_outcome_refs
                .iter()
                .all(|r| r.outcome_id != "external-outcome"),
            "{sql}"
        );
        let gap = serde_json::to_value(&actual.plan_trace_gaps)?;
        assert!(
            gap.as_array()
                .expect("gaps")
                .iter()
                .any(|g| g["kind"] == kind && g["targetId"].as_str() == target),
            "{sql}: {gap}"
        );
        conn.execute_batch("ROLLBACK TO trace_gap; RELEASE trace_gap")?;
    }
    Ok(())
}

fn outcome_source(conn: &Connection) -> Result<serde_json::Value> {
    let mut plan = source(conn)?;
    plan["checks"] = json!([]);
    plan["strategy"] = json!("outcomes");
    plan["tasks"][0]["verificationCommands"] = json!([]);
    let mut second = plan["tasks"][0].clone();
    second["taskId"] = json!("external-task");
    plan["tasks"].as_array_mut().expect("tasks").push(second);
    plan["acMappings"] = json!([
        {"criterionId":"AC-card","method":"manual","procedure":"Inspect current output"},
        {"criterionId":"AC-external","method":"external","externalRef":"external-observation"}]);
    plan["strategyMetadata"] = json!({"outcomes":[
        {"id":"manual-outcome","statement":"Current output is accepted","criterionIds":["AC-card"],"taskIds":["responsible-task"]},
        {"id":"external-outcome","statement":"External boundary is observed","criterionIds":["AC-external"],"taskIds":["external-task"]}]});
    conn.execute(
        "UPDATE workflow_board_cards SET plan_json=?1",
        [plan.to_string()],
    )?;
    conn.execute_batch("DELETE FROM workflow_board_planned_checks;
        UPDATE workflow_board_tasks SET verification_commands_json='[]';
        INSERT INTO workflow_board_tasks(card_id,task_id,title,created_at,updated_at) VALUES('card','external-task','External boundary','now','now');
        UPDATE workflow_board_ac_evidence SET method='manual',check_ids_json='[]';
        INSERT INTO workflow_board_ac_evidence(card_id,criterion_id,method,updated_at) VALUES('card','AC-external','external','now');")?;
    Ok(plan)
}

#[test]
fn outcome_trace_bounds_preserve_whole_groups_and_report_omissions() -> Result<()> {
    let store = SqliteStore::open_in_memory().expect("database");
    let conn = store.connection();
    let mut plan = outcome_source(conn)?;
    let groups: Vec<_> = (0..10)
        .map(|index| {
            json!({"id":format!("outcome-{index}"),"statement":"Explicit same scope",
        "criterionIds":["AC-card","AC-external"],"taskIds":["responsible-task","external-task"]})
        })
        .collect();
    plan["strategyMetadata"]["outcomes"] = json!(groups);
    conn.execute(
        "UPDATE workflow_board_cards SET plan_json=?1",
        [plan.to_string()],
    )?;
    let bounded = plan_trace(conn, "card".into())?;
    assert!(bounded.truncated);
    assert_eq!(bounded.plan_outcome_refs.len(), 8);
    assert!(
        bounded
            .plan_outcome_refs
            .iter()
            .all(|group| group.task_ids == ["responsible-task", "external-task"])
    );
    let mut tasks = vec!["responsible-task".to_owned(), "external-task".to_owned()];
    for index in 0..126 {
        let id = format!("task-{index}-{}", "x".repeat(230));
        let mut task = plan["tasks"][0].clone();
        task["taskId"] = json!(id);
        plan["tasks"].as_array_mut().expect("tasks").push(task);
        conn.execute("INSERT INTO workflow_board_tasks(card_id,task_id,title,created_at,updated_at) VALUES('card',?1,'Bounded group','now','now')",[&id])?;
        tasks.push(id);
    }
    plan["strategyMetadata"]["outcomes"] = json!([{"id":"large-whole-group","statement":"Explicit large scope",
        "criterionIds":["AC-card","AC-external"],"taskIds":tasks}]);
    conn.execute(
        "UPDATE workflow_board_cards SET plan_json=?1",
        [plan.to_string()],
    )?;
    let bounded = plan_trace(conn, "card".into())?;
    assert!(bounded.truncated);
    assert_eq!(bounded.plan_outcome_refs, []);
    assert_eq!(bounded.plan_trace_gaps, []);
    Ok(())
}
