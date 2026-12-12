use super::*;

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "Exercises durable authorization, revocation, uncertain outcomes and late reconciliation"
)]
fn manual_delivery_requires_current_authority_and_reconciles_uncertain_outcomes() -> R {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("release.sqlite");
    let store = SqliteStore::open(&path)?;
    let c = store.connection();
    let target = serde_json::from_value(
        json!({"title":"App","purpose":"Invite","users":["Teams"],"outcomes":["Join"],"constraints":[],"exclusions":[],"finishConditions":["Join works"],"capabilities":[{"id":"invite","title":"Invite","outcome":"Join"}],"journeys":[{"id":"join","title":"Join","actor":"Guest","trigger":"Invitation","steps":["Accept"],"successfulOutcome":"Joined","failurePaths":[],"capabilityIds":["invite"]}],"requirements":[{"id":"live","capabilityId":"invite","statement":"Works live","expectedObservation":"Guest joins"}]}),
    )?;
    let pc = |id: &str, revision, action| ProductTargetCommand {
        project_id: "p".into(),
        command_id: id.into(),
        actor_id: "human".into(),
        session_id: "s".into(),
        expected_revision: revision,
        expected_baseline_id: None,
        action,
    };
    let saved = apply_product_command(
        c,
        &pc("save", 0, ProductTargetAction::SaveDraft { target }),
        NOW,
    )?
    .draft
    .ok_or("draft")?;
    apply_product_command(
        c,
        &pc(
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
        &pc(
            "accept",
            2,
            ProductTargetAction::AcceptBaseline {
                baseline_id: saved.baseline_id.clone(),
                digest: saved.digest.clone(),
            },
        ),
        NOW,
    )?;
    c.execute("INSERT INTO workflow_board_cards(card_id,project_id,title,stage,status,created_at,updated_at) VALUES('card','p','Change','ship','shipped',?1,?1)",[NOW])?;
    let trace = |snapshot| -> Result<serde_json::Value, serde_json::Error> {
        Ok(
            serde_json::to_value(snapshot)?["targetCompletion"]["requirementTraceability"]["rows"]
                [0]
            .clone(),
        )
    };
    let initial = trace(get_release(c, "p")?)?;
    assert_eq!(initial["requirementId"], "live");
    assert_eq!(initial["capabilityId"], "invite");
    assert_eq!(initial["release"]["status"], "missingCandidate");
    assert_eq!(initial["work"], json!([]));
    assert_eq!(initial["designArtifactIds"], json!([]));
    c.execute("INSERT INTO workflow_board_delivery_receipts(id,card_id,status,card_revision,product_snapshot_digest,approved_by,approved_at,created_at,updated_at) VALUES('accepted','card','shipped',1,'snap','human',?1,?1,?1)",[NOW])?;
    let command = |id: &str, revision, action| ProductReleaseCommandInput {
        project_id: legion_contracts::ids::ProjectId::new("p").expect("valid project ID"),
        command_id: id.into(),
        expected_revision: revision,
        expected_baseline_id: Some(saved.baseline_id.clone()),
        action,
    };
    let mut content: ProductReleaseContent = serde_json::from_value(
        json!({"title":"First","acceptedChangeReceiptIds":["accepted"],"capabilityIds":["invite"],"artifactIdentity":"build:A","sourceIdentity":"commit:A","destination":"staging","criteria":[{"id":"journey","subjectKind":"journey","subjectId":"join","phase":"preDelivery","procedure":"Exercise invitation and session","expectedObservation":"Guest joins the session","accessReady":true},{"id":"live","subjectKind":"requirement","subjectId":"live","phase":"postDelivery","procedure":"Install then join as guest","expectedObservation":"Guest joins the session","accessReady":true}]}),
    )?;
    content.criteria.push(serde_json::from_value(json!({
        "id": "finish", "subjectKind": "finishCondition", "subjectId": "1", "phase": "postDelivery",
        "procedure": "Verify the complete accepted membership journey", "expectedObservation": "Join works", "accessReady": true
    }))?);
    let mut invalid_finish = content.clone();
    invalid_finish
        .criteria
        .last_mut()
        .ok_or("finish criterion")?
        .subject_id = "2".into();
    assert!(
        apply_release_command(
            c,
            &command(
                "invalid-finish",
                0,
                ProductReleaseAction::CreateCandidate {
                    content: invalid_finish
                }
            ),
            "human",
            "s",
            NOW
        )
        .is_err()
    );
    let create = command(
        "candidate",
        0,
        ProductReleaseAction::CreateCandidate { content },
    );
    let snap = apply_release_command(c, &create, "human", "s", NOW)?;
    assert_eq!(apply_release_command(c, &create, "human", "s", NOW)?, snap);
    let candidate = snap.current_candidate.ok_or("candidate")?;

    let apply = |id: &str, action: serde_json::Value| -> Result<_, Box<dyn std::error::Error>> {
        let action = serde_json::from_value::<ProductReleaseAction>(action)?;
        let revision = legion_persistence::product_release_repo::get_release_revision(c, "p")?;
        Ok(apply_release_command(
            c,
            &command(id, revision, action),
            "operator",
            "session",
            NOW,
        )?)
    };
    let authorize = json!({"type":"authorizeDelivery","candidateId":candidate.candidate_id,"candidateDigest":candidate.digest,"operation":"Deploy identified package to staging","procedure":"Install the exact package, migrate, retain recovery artifact"});
    let parsed = serde_json::from_value::<ProductReleaseAction>(authorize.clone());
    assert!(
        parsed.is_ok(),
        "native manual delivery authorization must be supported: {parsed:?}"
    );
    assert!(apply("generic-before-authorization",json!({"type":"recordObservation","candidateId":candidate.candidate_id,"candidateDigest":candidate.digest,"observation":{"kind":"delivery","criterionId":null,"artifactIdentity":"build:A","sourceIdentity":"commit:A","destination":"staging","result":"passed","boundary":"real","observationSummary":"Claimed direct delivery","procedure":"Old client marked delivery done","limitations":"No managed authorization"}})).is_err());
    assert!(apply("premature", authorize.clone()).is_err());
    for (id, kind, criterion, procedure, receipts) in [
        (
            "journey",
            "verification",
            Some("journey"),
            "Exercise invitation and session",
            vec![],
        ),
        (
            "inclusion",
            "integration",
            None,
            "Inspect integrated receipt membership",
            vec!["accepted"],
        ),
    ] {
        apply(
            id,
            json!({"type":"recordObservation","candidateId":candidate.candidate_id,"candidateDigest":candidate.digest,"observation":{"kind":kind,"criterionId":criterion,"integratedReceiptIds":receipts,"artifactIdentity":"build:A","sourceIdentity":"commit:A","destination":"staging","result":"passed","boundary":"real","observationSummary":"Observed exact candidate inputs","procedure":procedure,"limitations":"Staging only"}}),
        )?;
    }
    let authorized = apply("authorize", authorize.clone())?;
    let op = authorized.delivery_operations.last().ok_or("operation")?;
    let start =
        json!({"type":"startDelivery","operationId":op.operation_id,"operationDigest":op.digest});
    apply(
        "revoke",
        json!({"type":"revokeDelivery","operationId":op.operation_id,"operationDigest":op.digest}),
    )?;
    assert!(apply("revoked-start", start).is_err());
    let authorized = apply("authorize-second", authorize.clone())?;
    let op = authorized.delivery_operations.last().ok_or("operation")?;
    let start =
        json!({"type":"startDelivery","operationId":op.operation_id,"operationDigest":op.digest});
    c.execute(
        "UPDATE workflow_board_delivery_receipts SET status='stale' WHERE id='accepted'",
        [],
    )?;
    assert!(apply("readiness-changed", start.clone()).is_err());
    c.execute(
        "UPDATE workflow_board_delivery_receipts SET status='shipped' WHERE id='accepted'",
        [],
    )?;
    let revision = legion_persistence::product_release_repo::get_release_revision(c, "p")?;
    let start_input = command(
        "wrong-session",
        revision,
        serde_json::from_value(start.clone())?,
    );
    assert!(apply_release_command(c, &start_input, "operator", "other-session", NOW).is_err());
    assert!(apply_release_command(c, &start_input, "different-operator", "session", NOW).is_err());
    let start_input = command("start", revision, serde_json::from_value(start.clone())?);
    let started = apply_release_command(c, &start_input, "operator", "session", NOW)?;
    assert_eq!(
        apply_release_command(c, &start_input, "operator", "session", NOW)?,
        started
    );
    let recovered = SqliteStore::open(&path)?;
    let durable = get_release(recovered.connection(), "p")?;
    assert_eq!(
        durable
            .delivery_operations
            .last()
            .ok_or("operation")?
            .status,
        legion_contracts::workflow_board::release::ProductReleaseDeliveryStatus::Started
    );
    drop(recovered);

    assert_eq!(
        started
            .delivery_operations
            .last()
            .ok_or("operation")?
            .started_by
            .as_deref(),
        Some("operator")
    );
    assert!(apply("repeat-start", start).is_err());
    assert!(apply("blind-repeat", authorize.clone()).is_err());
    let outcome = |result: &str, artifact: &str| json!({"type":"recordDeliveryOutcome","operationId":op.operation_id,"operationDigest":op.digest,"outcome":result,"artifactIdentity":artifact,"sourceIdentity":"commit:A","destination":"staging","procedure":op.procedure,"observationSummary":"Queried actual installation on staging","limitations":"No automatic remote reconciliation","remoteIdentity":"staging-install-1"});
    assert!(apply("wrong-artifact", outcome("delivered", "build:B")).is_err());
    apply("unknown", outcome("unknown", "build:A"))?;
    assert!(apply(
        "generic-delivery",
        json!({"type":"recordObservation","candidateId":candidate.candidate_id,"candidateDigest":candidate.digest,"observation":{"kind":"delivery","criterionId":null,"artifactIdentity":"build:A","sourceIdentity":"commit:A","destination":"staging","result":"passed","boundary":"real","observationSummary":"Claimed delivered separately from the managed operation","procedure":"Independent manual assertion","limitations":"Managed operation remains unresolved"}}),
    ).is_err());

    assert!(apply("still-blocked", authorize.clone()).is_err());
    let delivered = apply("current-delivered", outcome("delivered", "build:A"))?;
    assert_eq!(trace(delivered)?["release"]["status"], "pending");
    let awaiting_finish = apply(
        "post-install",
        json!({"type":"recordObservation","candidateId":candidate.candidate_id,"candidateDigest":candidate.digest,"observation":{"kind":"verification","criterionId":"live","artifactIdentity":"build:A","sourceIdentity":"commit:A","destination":"staging","result":"passed","boundary":"real","observationSummary":"Installed guest joins the staging session","procedure":"Install then join as guest","limitations":"Staging only"}}),
    )?;
    let requirement = trace(awaiting_finish.clone())?;
    assert_eq!(requirement["release"]["status"], "verified");
    assert_eq!(requirement["release"]["criteria"][0]["criterionId"], "live");
    assert!(requirement["release"]["criteria"][0]["observationId"].is_string());
    c.execute(
        "UPDATE workflow_board_delivery_receipts SET status='stale' WHERE id='accepted'",
        [],
    )?;
    let stale_requirement = trace(get_release(c, "p")?)?;
    assert_eq!(stale_requirement["release"]["status"], "stale");
    assert_eq!(
        stale_requirement["release"]["criteria"][0]["observationId"],
        requirement["release"]["criteria"][0]["observationId"]
    );
    c.execute(
        "UPDATE workflow_board_delivery_receipts SET status='shipped' WHERE id='accepted'",
        [],
    )?;
    let report = awaiting_finish
        .target_completion
        .ok_or("completion report")?;
    assert_eq!(report.status, ProductTargetCompletionStatus::Incomplete);
    assert_eq!(
        report.finish_conditions[0].status,
        ProductFinishConditionStatus::Pending
    );
    assert_eq!(report.delivered_capability_ids, ["invite"]);
    let verified = apply(
        "finish-observed",
        json!({"type":"recordObservation","candidateId":candidate.candidate_id,"candidateDigest":candidate.digest,"observation":{"kind":"verification","criterionId":"finish","artifactIdentity":"build:A","sourceIdentity":"commit:A","destination":"staging","result":"passed","boundary":"real","observationSummary":"The complete accepted membership flow works on the installed artifact","procedure":"Verify the complete accepted membership journey","limitations":"Staging only"}}),
    )?;
    let report = verified.target_completion.ok_or("completion report")?;
    assert_eq!(report.status, ProductTargetCompletionStatus::Complete);
    assert_eq!(
        report.finish_conditions[0].status,
        ProductFinishConditionStatus::Verified
    );
    assert!(report.finish_conditions[0].observation_id.is_some());
    assert_eq!(report.remaining_capability_ids, Vec::<String>::new());
    assert!(
        verified
            .current_candidate
            .ok_or("candidate")?
            .scope_verified
    );
    let third = apply("authorize-third", authorize.clone())?;
    let third = third.delivery_operations.last().ok_or("operation")?;
    apply(
        "start-third",
        json!({"type":"startDelivery","operationId":third.operation_id,"operationDigest":third.digest}),
    )?;
    let mut replacement = candidate.content.clone();
    replacement.artifact_identity = "build:B".into();
    let replaced = apply(
        "replacement",
        json!({"type":"createCandidate","content":replacement}),
    )?;
    assert_portable_release_history(c, &candidate, third)?;
    let active = replaced
        .current_candidate
        .as_ref()
        .ok_or("replacement candidate")?;
    assert_ne!(active.candidate_id, candidate.candidate_id);
    let history = replaced
        .candidate_history
        .as_ref()
        .ok_or("candidate history")?;
    assert!(!history.truncated);
    assert_eq!(history.candidates.len(), 1);
    let historical = history.candidates.first().ok_or("historical candidate")?;
    assert_eq!(historical.candidate_id, candidate.candidate_id);
    assert_eq!(historical.digest, candidate.digest);
    assert_eq!(historical.baseline_id, candidate.baseline_id);
    assert_eq!(historical.baseline_digest, candidate.baseline_digest);
    assert_eq!(historical.title, candidate.content.title);
    assert_eq!(historical.artifact_identity, "build:A");
    assert_eq!(historical.source_identity, "commit:A");
    assert_eq!(historical.destination, "staging");
    assert_eq!(historical.approved_by, "human");
    assert_eq!(historical.approved_at, NOW);
    assert!(historical.historical_only);
    let summary_json = serde_json::to_value(historical)?;
    assert!(summary_json.get("observations").is_none());
    assert!(summary_json.get("blockers").is_none());
    assert!(summary_json.get("acceptedChangeReceiptIds").is_none());
    let content_json = serde_json::to_string(&candidate.content)?;
    for index in 1..=21 {
        let history_id = format!("history-seed-{index:02}");
        let approved_at = format!("2026-11-{index:02}T00:00:00Z");
        c.execute(
            "INSERT INTO product_release_candidates(project_id,candidate_id,digest,baseline_id,baseline_digest,content_json,approved_by,approved_at) VALUES('p',?1,?2,?3,?4,?5,'seed',?6)",
            rusqlite::params![history_id, format!("digest-{index}"), candidate.baseline_id, candidate.baseline_digest, content_json, approved_at],
        )?;
    }
    let bounded = get_release(c, "p")?;
    let bounded_history = bounded
        .candidate_history
        .as_ref()
        .ok_or("bounded candidate history")?;
    assert!(bounded_history.truncated);
    assert_eq!(bounded_history.candidates.len(), 20);
    assert_eq!(
        bounded_history
            .candidates
            .first()
            .ok_or("most recent historical candidate")?
            .candidate_id,
        candidate.candidate_id
    );
    let mut late_outcome = outcome("delivered", "build:A");
    late_outcome["operationId"] = json!(third.operation_id);
    late_outcome["operationDigest"] = json!(third.digest);
    let late_command = command(
        "reconcile",
        legion_persistence::product_release_repo::get_release_revision(c, "p")?,
        serde_json::from_value(late_outcome)?,
    );
    let late = apply_release_command(c, &late_command, "reconciler", "new-session", NOW)?;
    assert_eq!(
        late.delivery_operations
            .last()
            .ok_or("operation")?
            .outcomes
            .last()
            .ok_or("outcome")?
            .observed_by,
        "reconciler"
    );
    assert!(!late.current_candidate.ok_or("candidate")?.delivery_observed);
    let report = late.target_completion.ok_or("completion report")?;
    assert_eq!(report.status, ProductTargetCompletionStatus::Incomplete);
    assert_eq!(report.remaining_capability_ids, ["invite"]);
    assert_eq!(
        late.delivery_operations
            .last()
            .ok_or("operation")?
            .outcomes
            .len(),
        1
    );
    c.execute(
        "INSERT INTO product_card_capabilities(project_id,card_id,capability_id,capability_digest)
         SELECT 'p','card',member_id,digest FROM product_baseline_members
         WHERE project_id='p' AND baseline_id=?1 AND kind='capability' AND member_id='invite'",
        [&saved.baseline_id],
    )?;
    c.execute(
        "INSERT INTO product_design_revisions(project_id,design_id,baseline_id,baseline_digest,digest,content_json,created_by,created_at,accepted_at)
         VALUES('p','design',?1,?2,'design-digest',?3,'human',?4,?4)",
        rusqlite::params![
            saved.baseline_id,
            saved.digest,
            json!({
                "title":"Accepted design", "areas":[],
                "artifacts":[{"id":"design-live","title":"Live use","kind":"document",
                              "content":"Use the invitation","requirementIds":["live"],"sourceRefs":[]}]
            }).to_string(),
            NOW
        ],
    )?;
    c.execute("INSERT INTO product_design_state(project_id,revision,accepted_design_id) VALUES('p',1,'design')", [])?;
    let linked = trace(get_release(c, "p")?)?;
    assert_eq!(linked["designArtifactIds"], json!(["design-live"]));
    assert_eq!(linked["work"][0]["cardId"], "card");
    assert_eq!(linked["work"][0]["planApprovalId"], serde_json::Value::Null);
    let governance =
        legion_persistence::workflow_board_repo::product_governance::current_product_governance_binding(c, "card")?;
    c.execute("UPDATE workflow_board_cards SET plan_digest='plan-digest',tasks_digest='tasks-digest' WHERE card_id='card'", [])?;
    c.execute(
        "INSERT INTO workflow_board_approvals(id,card_id,gate,status,revision,artifact_digest,plan_digest,tasks_digest,approved_at,metadata_json)
         VALUES('approval','card','plan','valid',1,'artifact','plan-digest','tasks-digest',?1,?2)",
        rusqlite::params![NOW, json!({"productGovernance":governance}).to_string()],
    )?;
    c.execute(
        "INSERT INTO workflow_board_tasks(card_id,task_id,title,acceptance_ids_json,created_at,updated_at)
         VALUES('card','work','Build live flow','[\"plan-criterion\"]',?1,?1)",
        [NOW],
    )?;
    c.execute(
        "INSERT INTO workflow_board_ac_evidence(card_id,criterion_id,method,updated_at)
         VALUES('card','plan-criterion','manual',?1)",
        [NOW],
    )?;
    let planned = trace(get_release(c, "p")?)?;
    assert_eq!(planned["work"][0]["planApprovalId"], "approval");
    assert_eq!(
        planned["work"][0]["planCriterionRefs"],
        json!([{"taskId":"work","criterionId":"plan-criterion"}])
    );
    let current_baseline =
        get_accepted_product_baseline(c, "p", &saved.baseline_id)?.ok_or("accepted baseline")?;
    let mut new_target = current_baseline.target;
    new_target.capabilities[0].id = "account".into();
    new_target.capabilities[0].title = "Account management".into();
    new_target.journeys.clear();
    new_target.requirements.clear();
    let revise_scope = |id: &str, revision, action| ProductTargetCommand {
        expected_baseline_id: Some(saved.baseline_id.clone()),
        ..pc(id, revision, action)
    };
    let draft = apply_product_command(
        c,
        &revise_scope(
            "scope-draft",
            3,
            ProductTargetAction::SaveDraft { target: new_target },
        ),
        NOW,
    )?
    .draft
    .ok_or("new scope draft")?;
    apply_product_command(
        c,
        &revise_scope(
            "scope-submit",
            4,
            ProductTargetAction::SubmitDraft {
                baseline_id: draft.baseline_id.clone(),
            },
        ),
        NOW,
    )?;
    apply_product_command(
        c,
        &revise_scope(
            "scope-accept",
            5,
            ProductTargetAction::AcceptBaseline {
                baseline_id: draft.baseline_id.clone(),
                digest: draft.digest,
            },
        ),
        NOW,
    )?;
    let report = get_release(c, "p")?
        .target_completion
        .ok_or("revised report")?;
    assert_eq!(report.baseline_id, draft.baseline_id);
    assert_eq!(
        report.previous_baseline_id.as_deref(),
        Some(saved.baseline_id.as_str())
    );
    assert_eq!(report.added_capability_ids, ["account"]);
    assert_eq!(report.removed_capability_ids, ["invite"]);
    assert_eq!(report.remaining_capability_ids, ["account"]);
    assert!(report.candidate_id.is_none());
    assert_eq!(report.verified_capability_ids, Vec::<String>::new());
    assert_eq!(report.status, ProductTargetCompletionStatus::Incomplete);
    drop(store);
    let reopened = SqliteStore::open(&path)?;
    let snapshot = get_release(reopened.connection(), "p")?;
    let historical = snapshot
        .candidate_history
        .as_ref()
        .and_then(|history| history.candidates.first())
        .ok_or("persisted candidate history")?;
    assert!(
        snapshot
            .candidate_history
            .as_ref()
            .ok_or("persisted candidate history")?
            .truncated
    );
    assert_eq!(historical.candidate_id, candidate.candidate_id);
    assert_eq!(historical.digest, candidate.digest);
    assert!(historical.historical_only);
    assert_eq!(snapshot.delivery_operations.len(), 3);
    assert_eq!(
        snapshot.delivery_operations[1]
            .outcomes
            .iter()
            .map(|o| o.sequence)
            .collect::<Vec<_>>(),
        vec![1, 2]
    );
    let mut historical = serde_json::to_value(&snapshot)?;
    for operation in historical["deliveryOperations"]
        .as_array_mut()
        .ok_or("operations")?
    {
        for outcome in operation["outcomes"].as_array_mut().ok_or("outcomes")? {
            outcome
                .as_object_mut()
                .ok_or("outcome object")?
                .remove("sequence");
        }
    }
    let replay: legion_contracts::workflow_board::release::ProductReleaseSnapshot =
        serde_json::from_value(historical)?;
    assert_eq!(
        replay.delivery_operations[1]
            .outcomes
            .iter()
            .map(|o| o.sequence)
            .collect::<Vec<_>>(),
        vec![1, 2]
    );

    assert_eq!(
        snapshot
            .delivery_operations
            .last()
            .ok_or("operation")?
            .status,
        legion_contracts::workflow_board::release::ProductReleaseDeliveryStatus::Delivered
    );
    Ok(())
}
