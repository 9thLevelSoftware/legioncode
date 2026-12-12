use super::*;

#[test]
fn requirement_trace_binds_exact_local_decisions_and_keeps_restored_links_passive() -> R {
    let dir = tempfile::tempdir()?;
    let store = SqliteStore::open(dir.path().join("decision-trace.sqlite"))?;
    let c = store.connection();
    c.execute("INSERT INTO workflow_board_cards(card_id,project_id,title,stage,status,created_at,updated_at) VALUES('spec','p','Decision','spec','active',?1,?1),('foreign','destination','Decision','spec','active',?1,?1),('imported','p','Imported','spec','active',?1,?1)",[NOW])?;
    c.execute("INSERT INTO workflow_board_decisions(card_id,decision_id,status,answer,last_action,created_at,updated_at) VALUES('spec','choice','resolved','yes','edit',?1,?1),('spec','pending','resolved','suggestion','recommend',?1,?1),('foreign','choice','accepted','yes',NULL,?1,?1),('imported','choice','accepted','old answer','edit',?1,?1)",[NOW])?;
    c.execute("INSERT INTO workflow_board_cli_imports(card_id,project_id,source_cli_spec_id,source_cli_dir,source_digest,last_imported_revision,import_provenance_json,imported_at,last_synced_at) VALUES('imported','p','old','specs','digest',1,'{}',?1,?1)",[NOW])?;
    let target = |links| {
        serde_json::from_value(json!({
            "title":"App", "purpose":"Invite", "users":["Teams"], "outcomes":["Join"],
            "constraints":[], "exclusions":[], "finishConditions":["Join works"],
            "capabilities":[{"id":"invite","title":"Invite","outcome":"Join"}], "journeys":[],
            "requirements":[{"id":"join","capabilityId":"invite","statement":"Guest can join",
                "expectedObservation":"Guest joins","decisionLinks":links}]
        }))
    };
    let product = |project: &str, revision, action| ProductTargetCommand {
        project_id: project.into(),
        command_id: format!("product-{revision}"),
        actor_id: "owner".into(),
        session_id: "session".into(),
        expected_revision: revision,
        expected_baseline_id: None,
        action,
    };
    let foreign = target(json!([{"cardId":"foreign","decisionId":"choice"}]))?;
    assert!(matches!(
        apply_product_command(
            c,
            &product("p", 0, ProductTargetAction::SaveDraft { target: foreign }),
            NOW
        ),
        Err(ProductTargetError::InvalidInput(_))
    ));
    let links = json!([{"cardId":"spec","decisionId":"pending"},{"cardId":"spec","decisionId":"choice"},{"cardId":"imported","decisionId":"choice"}]);
    let draft = apply_product_command(
        c,
        &product(
            "p",
            0,
            ProductTargetAction::SaveDraft {
                target: target(links)?,
            },
        ),
        NOW,
    )?
    .draft
    .ok_or("draft")?;
    let baseline_id = draft.baseline_id;
    apply_product_command(
        c,
        &product(
            "p",
            1,
            ProductTargetAction::SubmitDraft {
                baseline_id: baseline_id.clone(),
            },
        ),
        NOW,
    )?;
    apply_product_command(
        c,
        &product(
            "p",
            2,
            ProductTargetAction::AcceptBaseline {
                baseline_id,
                digest: draft.digest,
            },
        ),
        NOW,
    )?;
    let read = |project| -> RTrace {
        Ok(serde_json::to_value(get_release(c, project)?)?["targetCompletion"]["requirementTraceability"]["rows"][0]["decisionLinks"].clone())
    };
    assert_eq!(
        read("p")?,
        json!([{"cardId":"imported","decisionId":"choice","status":"unavailable"},{"cardId":"spec","decisionId":"choice","status":"accepted"},{"cardId":"spec","decisionId":"pending","status":"open"}])
    );
    let bundle = export_product_intent(c, "p")?.ok_or("bundle")?;
    legion_persistence::product_target_repo::restore_product_intent(c, "destination", &bundle)?;
    c.execute(
        "UPDATE workflow_board_cards SET project_id='destination' WHERE card_id='spec'",
        [],
    )?;
    assert_eq!(
        read("destination")?,
        json!([{"cardId":"imported","decisionId":"choice","status":"unavailable"},{"cardId":"spec","decisionId":"choice","status":"unavailable"},{"cardId":"spec","decisionId":"pending","status":"unavailable"}])
    );
    assert_eq!(read("p")?, read("destination")?);
    Ok(())
}

#[test]
fn requirement_trace_cursor_covers_later_accepted_requirements() -> R {
    let dir = tempfile::tempdir()?;
    let store = SqliteStore::open(dir.path().join("trace-pages.sqlite"))?;
    let c = store.connection();
    let requirements: Vec<_> = (1..=35).map(|number| json!({
        "id":format!("REQ-{number:02}"), "capabilityId":"invite",
        "statement":format!("Guest can complete path {number}"), "expectedObservation":"Guest joins"
    })).collect();
    let target = serde_json::from_value(json!({
        "title":"App", "purpose":"Invite", "users":["Teams"], "outcomes":["Join"],
        "constraints":[], "exclusions":[], "finishConditions":["Join works"],
        "capabilities":[{"id":"invite","title":"Invite","outcome":"Join"}], "journeys":[],
        "requirements":requirements
    }))?;
    let product = |expected_revision, action| ProductTargetCommand {
        project_id: "p".into(),
        command_id: format!("product-{expected_revision}"),
        actor_id: "owner".into(),
        session_id: "session".into(),
        expected_revision,
        expected_baseline_id: None,
        action,
    };
    let saved = apply_product_command(
        c,
        &product(0, ProductTargetAction::SaveDraft { target }),
        NOW,
    )?
    .draft
    .ok_or("draft")?;
    apply_product_command(
        c,
        &product(
            1,
            ProductTargetAction::SubmitDraft {
                baseline_id: saved.baseline_id.clone(),
            },
        ),
        NOW,
    )?;
    apply_product_command(
        c,
        &product(
            2,
            ProductTargetAction::AcceptBaseline {
                baseline_id: saved.baseline_id.clone(),
                digest: saved.digest,
            },
        ),
        NOW,
    )?;
    let first =
        serde_json::to_value(get_release(c, "p")?)?["targetCompletion"]["requirementTraceability"]
            .clone();
    assert_eq!(first["rows"].as_array().ok_or("rows")?.len(), 32);
    assert_eq!(
        first["nextCursor"],
        json!({ "baselineId":saved.baseline_id, "afterRequirementId":"REQ-32" })
    );
    let mut request =
        legion_contracts::workflow_board::release::WorkflowBoardGetRequirementTracePageInput {
            project_id: legion_contracts::ids::ProjectId::new("p")?,
            expected_baseline_id: saved.baseline_id,
            after_requirement_id: "REQ-32".into(),
        };
    let page = legion_persistence::product_release_repo::get_requirement_trace_page(c, &request)?;
    assert_eq!(
        page.rows
            .iter()
            .map(|row| row.requirement_id.as_str())
            .collect::<Vec<_>>(),
        ["REQ-33", "REQ-34", "REQ-35"]
    );
    assert!(!page.truncated);
    assert!(page.next_cursor.is_none());
    request.after_requirement_id = "Unknown".into();
    assert!(matches!(
        legion_persistence::product_release_repo::get_requirement_trace_page(c, &request),
        Err(ProductTargetError::InvalidInput(_))
    ));
    request.expected_baseline_id = "prior-baseline".into();
    assert!(matches!(
        legion_persistence::product_release_repo::get_requirement_trace_page(c, &request),
        Err(ProductTargetError::BaselineConflict { .. })
    ));
    Ok(())
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "Exercises one dependency from setup through observation and revalidation"
)]
fn structured_release_access_requires_current_real_validation() -> R {
    let dir = tempfile::tempdir()?;
    let store = SqliteStore::open(dir.path().join("access.sqlite"))?;
    let c = store.connection();
    let target = serde_json::from_value(json!({
        "title":"App", "purpose":"Invite", "users":["Teams"], "outcomes":["Join"],
        "constraints":[], "exclusions":[], "finishConditions":["Join works"],
        "capabilities":[{"id":"invite","title":"Invite","outcome":"Join"}], "journeys":[],
        "requirements":[{"id":"live","capabilityId":"invite","statement":"Works live","expectedObservation":"Guest joins"}]
    }))?;
    let product = |id: &str, expected_revision, action| ProductTargetCommand {
        project_id: "p".into(),
        command_id: id.into(),
        actor_id: "owner".into(),
        session_id: "s".into(),
        expected_revision,
        expected_baseline_id: None,
        action,
    };
    let saved = apply_product_command(
        c,
        &product("save", 0, ProductTargetAction::SaveDraft { target }),
        NOW,
    )?
    .draft
    .ok_or("draft")?;
    apply_product_command(
        c,
        &product(
            "submit",
            1,
            ProductTargetAction::SubmitDraft {
                baseline_id: saved.baseline_id.clone(),
            },
        ),
        NOW,
    )?;
    apply_product_command(
        c,
        &product(
            "accept",
            2,
            ProductTargetAction::AcceptBaseline {
                baseline_id: saved.baseline_id.clone(),
                digest: saved.digest,
            },
        ),
        NOW,
    )?;
    c.execute("INSERT INTO workflow_board_cards(card_id,project_id,title,stage,status,created_at,updated_at) VALUES('card','p','Change','ship','shipped',?1,?1)",[NOW])?;
    c.execute("INSERT INTO workflow_board_delivery_receipts(id,card_id,status,card_revision,product_snapshot_digest,approved_by,approved_at,created_at,updated_at) VALUES('accepted','card','shipped',1,'snap','human',?1,?1,?1)",[NOW])?;
    let apply = |id: &str, action: serde_json::Value| -> Result<_, Box<dyn std::error::Error>> {
        let command = ProductReleaseCommandInput {
            project_id: legion_contracts::ids::ProjectId::new("p")?,
            command_id: id.into(),
            expected_revision: legion_persistence::product_release_repo::get_release_revision(
                c, "p",
            )?,
            expected_baseline_id: Some(saved.baseline_id.clone()),
            action: serde_json::from_value(action)?,
        };
        Ok(apply_release_command(
            c, &command, "operator", "session", NOW,
        )?)
    };
    let candidate = apply("create", json!({"type":"createCandidate", "content":{
        "title":"Staging", "acceptedChangeReceiptIds":["accepted"], "capabilityIds":["invite"],
        "artifactIdentity":"build:A", "sourceIdentity":"commit:A", "destination":"staging", "criteria":[{
            "id":"live", "subjectKind":"requirement", "subjectId":"live", "phase":"preDelivery",
            "procedure":"Invite a guest", "expectedObservation":"Guest joins", "accessReady":true,
            "accessSetup":{"capability":"mail sandbox tenant", "environment":"test mail service", "owner":"release operator",
                "setupAction":"Create a test tenant", "validationProcedure":"Sign in to the requested tenant", "expectedObservation":"Tenant can receive mail"}
        }]
    }}))?.current_candidate.ok_or("candidate")?;
    assert_eq!(
        serde_json::to_value(&candidate)?["accessDependencies"][0]["status"],
        "pending"
    );
    let record = |id: &str, kind: &str, boundary: &str, result: &str, procedure: &str| {
        apply(
            id,
            json!({"type":"recordObservation", "candidateId":candidate.candidate_id,"candidateDigest":candidate.digest,
                "observation":{"kind":kind, "criterionId":(kind != "integration").then_some("live"), "artifactIdentity":"build:A",
                    "sourceIdentity":"commit:A", "destination":"staging", "boundary":boundary, "result":result,
                    "procedure":procedure, "observationSummary":"Observed the candidate in staging", "limitations":"Staging only",
                    "integratedReceiptIds":if kind == "integration" { vec!["accepted"] } else { Vec::new() }}}
            ),
        )
    };
    record(
        "integration",
        "integration",
        "real",
        "passed",
        "Confirm package contents",
    )?;
    assert!(
        record(
            "unready",
            "verification",
            "real",
            "passed",
            "Invite a guest"
        )
        .is_err()
    );
    assert!(
        record(
            "wrong",
            "accessValidation",
            "real",
            "passed",
            "Other validation"
        )
        .is_err()
    );
    let validation = "Sign in to the requested tenant";
    let simulated = record(
        "simulated",
        "accessValidation",
        "simulated",
        "passed",
        validation,
    )?
    .current_candidate
    .ok_or("candidate")?;
    assert!(!simulated.pre_delivery_ready);
    assert_eq!(
        serde_json::to_value(&simulated)?["accessDependencies"][0]["status"],
        "simulated"
    );
    let ready = record("validate", "accessValidation", "real", "passed", validation)?
        .current_candidate
        .ok_or("candidate")?;
    assert!(!ready.pre_delivery_ready);
    assert_eq!(
        serde_json::to_value(&ready)?["accessDependencies"][0]["status"],
        "validated"
    );
    assert!(
        record(
            "verified",
            "verification",
            "real",
            "passed",
            "Invite a guest"
        )?
        .current_candidate
        .ok_or("candidate")?
        .pre_delivery_ready
    );
    let failed = record("failed", "accessValidation", "real", "failed", validation)?
        .current_candidate
        .ok_or("candidate")?;
    assert!(!failed.pre_delivery_ready);
    assert_eq!(
        serde_json::to_value(&failed)?["accessDependencies"][0]["status"],
        "failed"
    );
    assert!(
        !record(
            "revalidate",
            "accessValidation",
            "real",
            "passed",
            validation
        )?
        .current_candidate
        .ok_or("candidate")?
        .pre_delivery_ready
    );
    assert!(
        record(
            "reverify",
            "verification",
            "real",
            "passed",
            "Invite a guest"
        )?
        .current_candidate
        .ok_or("candidate")?
        .pre_delivery_ready
    );
    Ok(())
}
