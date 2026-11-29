use legion_contracts::workflow_board::product::ProductTargetAction;
use legion_contracts::workflow_board::release::{ProductReleaseAction, ProductReleaseCommandInput};
use legion_persistence::{
    SqliteStore,
    product_release_repo::{apply_release_command, get_release, get_release_revision},
    product_target_repo::{ProductTargetCommand, apply_product_command},
};
use serde_json::{Value, json};
type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;
const START: &str = "2026-11-28T00:00:00Z";
const END: &str = "2026-11-28T01:00:00Z";
fn setup(conn: &rusqlite::Connection) -> Result<String> {
    let target = serde_json::from_value(
        json!({"title":"App","purpose":"Observe","users":["Owners"],"outcomes":["Stable service"],"constraints":[],"exclusions":[],"finishConditions":["Stable for one hour"],"capabilities":[{"id":"service","title":"Service","outcome":"Available"}],"journeys":[],"requirements":[]}),
    )?;
    let command = |revision, action| ProductTargetCommand {
        project_id: "p".into(),
        command_id: format!("product-{revision}"),
        actor_id: "human".into(),
        session_id: "session".into(),
        expected_revision: revision,
        expected_baseline_id: None,
        action,
    };
    let draft = apply_product_command(
        conn,
        &command(0, ProductTargetAction::SaveDraft { target }),
        START,
    )?
    .draft
    .ok_or("draft")?;
    apply_product_command(
        conn,
        &command(
            1,
            ProductTargetAction::SubmitDraft {
                baseline_id: draft.baseline_id.clone(),
            },
        ),
        START,
    )?;
    apply_product_command(
        conn,
        &command(
            2,
            ProductTargetAction::AcceptBaseline {
                baseline_id: draft.baseline_id.clone(),
                digest: draft.digest,
            },
        ),
        START,
    )?;
    conn.execute("INSERT INTO workflow_board_cards(card_id,project_id,title,stage,status,created_at,updated_at) VALUES('change','p','Change','ship','shipped',?1,?1)",[START])?;
    conn.execute("INSERT INTO workflow_board_delivery_receipts(id,card_id,status,card_revision,product_snapshot_digest,approved_by,approved_at,created_at,updated_at) VALUES('accepted','change','shipped',1,'snapshot','human',?1,?1,?1)",[START])?;
    Ok(draft.baseline_id)
}
fn apply(
    conn: &rusqlite::Connection,
    baseline: &str,
    id: &str,
    action: Value,
    now: &str,
) -> Result<legion_contracts::workflow_board::release::ProductReleaseSnapshot> {
    Ok(apply_release_command(
        conn,
        &ProductReleaseCommandInput {
            project_id: legion_contracts::ids::ProjectId::new("p")?,
            command_id: id.into(),
            expected_revision: get_release_revision(conn, "p")?,
            expected_baseline_id: Some(baseline.into()),
            action: serde_json::from_value::<ProductReleaseAction>(action)?,
        },
        "human",
        "session",
        now,
    )?)
}
fn criterion() -> Value {
    json!({"id":"uptime","subjectKind":"finishCondition","subjectId":"1","phase":"ongoing","observationWindowSeconds":3600,"procedure":"Inspect actual service availability over the whole hour","expectedObservation":"Service remained available","accessReady":true})
}
fn content(criterion: &Value) -> Value {
    json!({"title":"Release","acceptedChangeReceiptIds":["accepted"],"capabilityIds":["service"],"artifactIdentity":"build:A","sourceIdentity":"commit:A","destination":"local-fixture","criteria":[criterion]})
}
fn observation(candidate: &Value, window: Option<Value>, boundary: &str) -> Value {
    let mut input = json!({"kind":"verification","criterionId":"uptime","artifactIdentity":"build:A","sourceIdentity":"commit:A","destination":"local-fixture","result":"passed","boundary":boundary,"observationSummary":"Actual retained availability measurements cover the hour","procedure":"Inspect actual service availability over the whole hour","limitations":"Fixture evidence; no production deployment"});
    if let Some(window) = window {
        input["observationWindow"] = window;
    }
    json!({"type":"recordObservation","candidateId":candidate["candidateId"],"candidateDigest":candidate["digest"],"observation":input})
}
fn delivered(conn: &rusqlite::Connection, baseline: &str, candidate: &Value) -> Result<Value> {
    apply(
        conn,
        baseline,
        "integration",
        json!({"type":"recordObservation","candidateId":candidate["candidateId"],"candidateDigest":candidate["digest"],"observation":{"kind":"integration","integratedReceiptIds":["accepted"],"artifactIdentity":"build:A","sourceIdentity":"commit:A","destination":"local-fixture","result":"passed","boundary":"real","observationSummary":"Exact accepted change was integrated","procedure":"Inspect actual integrated artifact","limitations":"Local fixture"}}),
        START,
    )?;
    let snapshot = apply(
        conn,
        baseline,
        "authorize",
        json!({"type":"authorizeDelivery","candidateId":candidate["candidateId"],"candidateDigest":candidate["digest"],"operation":"Install exact artifact locally","procedure":"Install and inspect identified artifact"}),
        START,
    )?;
    let operation = snapshot.delivery_operations.last().ok_or("operation")?;
    apply(
        conn,
        baseline,
        "start",
        json!({"type":"startDelivery","operationId":operation.operation_id,"operationDigest":operation.digest}),
        START,
    )?;
    apply(
        conn,
        baseline,
        "delivered",
        json!({"type":"recordDeliveryOutcome","operationId":operation.operation_id,"operationDigest":operation.digest,"outcome":"delivered","artifactIdentity":"build:A","sourceIdentity":"commit:A","destination":"local-fixture","procedure":"Install and inspect identified artifact","observationSummary":"Actual fixture operation completed","limitations":"Local fixture"}),
        START,
    )?;
    Ok(
        json!({"operationId":operation.operation_id,"operationDigest":operation.digest,"deliveredOutcomeSequence":1,"startedAt":START,"endedAt":END}),
    )
}
fn invalid_policies(conn: &rusqlite::Connection, baseline: &str) -> Result {
    for (id, phase, seconds) in [
        ("missing-window", "ongoing", Value::Null),
        ("zero-window", "ongoing", json!(0)),
        ("unbounded-window", "ongoing", json!(31_536_001)),
        ("pre-window", "preDelivery", json!(3600)),
        ("post-window", "postDelivery", json!(3600)),
    ] {
        let mut c = criterion();
        c["phase"] = json!(phase);
        c["observationWindowSeconds"] = seconds;
        assert!(
            apply(
                conn,
                baseline,
                id,
                json!({"type":"createCandidate","content":content(&c)}),
                START
            )
            .is_err(),
            "{id}"
        );
    }
    assert_eq!(get_release_revision(conn, "p")?, 0);
    Ok(())
}
fn archive_and_stale(
    conn: &rusqlite::Connection,
    baseline: &str,
    candidate: &Value,
    window: &Value,
) -> Result {
    let bundle = legion_persistence::product_target_repo::export_product_intent(conn, "p")?
        .ok_or("bundle")?;
    let value = serde_json::to_value(&bundle)?;
    let archived = &value["intent"]["releaseEvidence"]["candidates"][0];
    assert_eq!(archived["criteria"][0]["observationWindowSeconds"], 3600);
    assert!(
        archived["observations"]
            .as_array()
            .ok_or("observations")?
            .iter()
            .any(|o| o["observationWindow"] == *window)
    );
    legion_persistence::product_target_repo::restore_product_intent(conn, "restored", &bundle)?;
    assert!(get_release(conn, "restored")?.current_candidate.is_none());
    let target = legion_persistence::product_target_repo::get_accepted_product_baseline(
        conn, "p", baseline,
    )?
    .ok_or("accepted")?
    .target;
    let command = |revision, action| ProductTargetCommand {
        project_id: "p".into(),
        command_id: format!("new-product-{revision}"),
        actor_id: "human".into(),
        session_id: "session".into(),
        expected_revision: revision,
        expected_baseline_id: Some(baseline.into()),
        action,
    };
    let draft = apply_product_command(
        conn,
        &command(3, ProductTargetAction::SaveDraft { target }),
        END,
    )?
    .draft
    .ok_or("new draft")?;
    apply_product_command(
        conn,
        &command(
            4,
            ProductTargetAction::SubmitDraft {
                baseline_id: draft.baseline_id.clone(),
            },
        ),
        END,
    )?;
    apply_product_command(
        conn,
        &command(
            5,
            ProductTargetAction::AcceptBaseline {
                baseline_id: draft.baseline_id,
                digest: draft.digest,
            },
        ),
        END,
    )?;
    assert!(
        !get_release(conn, "p")?
            .current_candidate
            .ok_or("candidate")?
            .baseline_current
    );
    assert!(
        apply(
            conn,
            baseline,
            "stale-baseline",
            observation(candidate, Some(window.clone()), "real"),
            END
        )
        .is_err()
    );
    Ok(())
}
fn reject_wrong_windows(
    conn: &rusqlite::Connection,
    baseline: &str,
    candidate: &Value,
    window: &Value,
) -> Result {
    for (id, key, value) in [
        ("wrong-operation", "operationId", json!("other")),
        ("wrong-digest", "operationDigest", json!("other")),
        ("wrong-sequence", "deliveredOutcomeSequence", json!(2)),
        ("wrong-start", "startedAt", json!("2026-11-27T23:00:00Z")),
        ("short-window", "endedAt", json!("2026-11-28T00:59:59Z")),
    ] {
        let mut wrong = window.clone();
        wrong[key] = value;
        assert!(
            apply(
                conn,
                baseline,
                id,
                observation(candidate, Some(wrong), "real"),
                END
            )
            .is_err(),
            "{id}"
        );
    }
    assert!(
        apply(
            conn,
            baseline,
            "too-soon",
            observation(candidate, Some(window.clone()), "real"),
            "2026-11-28T00:59:59Z"
        )
        .is_err()
    );
    for field in ["artifactIdentity", "sourceIdentity", "destination"] {
        let mut wrong = observation(candidate, Some(window.clone()), "real");
        wrong["observation"][field] = json!("wrong-identity");
        assert!(apply(conn, baseline, field, wrong, END).is_err());
    }
    let mut pending = observation(candidate, Some(window.clone()), "real");
    pending["observation"]["result"] = json!("pending");
    assert!(
        !apply(conn, baseline, "pending", pending, END)?
            .current_candidate
            .ok_or("candidate")?
            .scope_verified
    );
    Ok(())
}
#[test]
fn ongoing_requires_exact_delivered_elapsed_window_and_real_evidence() -> Result {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("ongoing.sqlite");
    let store = SqliteStore::open(&path)?;
    let conn = store.connection();
    let baseline = setup(conn)?;
    invalid_policies(conn, &baseline)?;
    let snapshot = apply(
        conn,
        &baseline,
        "create",
        json!({"type":"createCandidate","content":content(&criterion())}),
        START,
    )?;
    let candidate = serde_json::to_value(snapshot.current_candidate.ok_or("candidate")?)?;
    assert!(!candidate["scopeVerified"].as_bool().ok_or("scope")?);
    let uncollected = json!({"type":"recordObservation","candidateId":candidate["candidateId"],"candidateDigest":candidate["digest"],"observation":{"kind":"integration","integratedReceiptIds":["accepted"],"artifactIdentity":"build:A","sourceIdentity":"commit:A","destination":"local-fixture","result":"passed","boundary":"real","observationSummary":"Uncollected Git claim","procedure":"Inspect Git commit inclusion","limitations":"No trusted collector proof","gitIntegrationAnchor":"0000000000000000000000000000000000000000"}});
    assert!(
        serde_json::from_value::<ProductReleaseAction>(uncollected.clone()).is_ok(),
        "explicit Git integration anchor must be typed independently of trusted proof collection"
    );
    assert!(
        apply(conn, &baseline, "uncollected-git", uncollected, START).is_err(),
        "uncollected Git integration claims must not enter the manual evidence route"
    );

    assert!(
        apply(
            conn,
            &baseline,
            "before-delivery",
            observation(&candidate, None, "real"),
            END
        )
        .is_err()
    );
    let window = delivered(conn, &baseline, &candidate)?;
    reject_wrong_windows(conn, &baseline, &candidate, &window)?;
    let simulated = apply(
        conn,
        &baseline,
        "simulated",
        observation(&candidate, Some(window.clone()), "simulated"),
        END,
    )?;
    assert!(
        !simulated
            .current_candidate
            .ok_or("candidate")?
            .scope_verified
    );
    let passed = apply(
        conn,
        &baseline,
        "real",
        observation(&candidate, Some(window.clone()), "real"),
        END,
    )?;
    assert!(passed.current_candidate.ok_or("candidate")?.scope_verified);
    for (index, result) in ["error", "inconclusive"].into_iter().enumerate() {
        let mut action = observation(&candidate, Some(window.clone()), "real");
        action["observation"]["result"] = json!(result);
        let snapshot = apply(conn, &baseline, &format!("classified-{index}"), action, END)?;
        let current = snapshot.current_candidate.ok_or("candidate")?;
        assert!(!current.scope_verified);
        assert!(current.delivery_observed);
        assert_eq!(
            serde_json::to_value(current.observations.last().ok_or("observation")?)?["input"]["result"],
            result
        );
    }
    apply(
        conn,
        &baseline,
        "restored-pass",
        observation(&candidate, Some(window.clone()), "real"),
        END,
    )?;
    drop(store);
    let reopened = SqliteStore::open(&path)?;
    assert!(
        get_release(reopened.connection(), "p")?
            .current_candidate
            .ok_or("candidate")?
            .scope_verified
    );
    archive_and_stale(reopened.connection(), &baseline, &candidate, &window)?;
    Ok(())
}
