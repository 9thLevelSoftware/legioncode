use super::*;

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "Exercises immutable candidate identity, evidence and delivery facts through one persisted lifecycle"
)]
fn integrated_release_requires_exact_evidence_and_preserves_delivery_fact() -> R {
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
                digest: saved.digest,
            },
        ),
        NOW,
    )?;
    c.execute("INSERT INTO workflow_board_cards(card_id,project_id,title,stage,status,created_at,updated_at) VALUES('card','p','Change','ship','shipped',?1,?1)",[NOW])?;
    c.execute("INSERT INTO workflow_board_delivery_receipts(id,card_id,status,card_revision,product_snapshot_digest,approved_by,approved_at,created_at,updated_at) VALUES('accepted','card','shipped',1,'snap','human',?1,?1,?1)",[NOW])?;
    let command = |id: &str, revision, action| ProductReleaseCommandInput {
        project_id: legion_contracts::ids::ProjectId::new("p").expect("valid project ID"),
        command_id: id.into(),
        expected_revision: revision,
        expected_baseline_id: Some(saved.baseline_id.clone()),
        action,
    };
    let content = serde_json::from_value(
        json!({"title":"First","acceptedChangeReceiptIds":["accepted"],"capabilityIds":["invite"],"artifactIdentity":"build:A","sourceIdentity":"commit:A","destination":"staging","criteria":[{"id":"journey","subjectKind":"journey","subjectId":"join","phase":"preDelivery","procedure":"Exercise invitation and session","expectedObservation":"Guest joins the session","accessReady":true},{"id":"live","subjectKind":"requirement","subjectId":"live","phase":"postDelivery","procedure":"Install then join as guest","expectedObservation":"Guest joins the session","accessReady":true}]}),
    )?;
    let create = command(
        "candidate",
        0,
        ProductReleaseAction::CreateCandidate { content },
    );
    let snap = apply_release_command(c, &create, "human", "s", NOW)?;
    assert_eq!(apply_release_command(c, &create, "human", "s", NOW)?, snap);
    let candidate = snap.current_candidate.ok_or("candidate")?;
    c.execute(
        "UPDATE product_release_candidates SET managed_delivery_required=0 WHERE project_id='p'",
        [],
    )?;
    assert!(!candidate.pre_delivery_ready);
    assert!(!candidate.delivery_observed);
    assert!(!candidate.scope_verified);
    let observe = |kind, criterion_id: Option<&str>, result, artifact: &str| {
        ProductReleaseAction::RecordObservation {
            candidate_id: candidate.candidate_id.clone(),
            candidate_digest: candidate.digest.clone(),
            observation: ProductReleaseObservationInput {
                native_check_receipt_id: None,
                git_integration_anchor: None,
                observation_window: None,
                integrated_receipt_ids: Vec::new(),
                kind,
                criterion_id: criterion_id.map(str::to_owned),
                artifact_identity: artifact.into(),
                source_identity: "commit:A".into(),
                destination: "staging".into(),
                result,
                boundary: ProductReleaseObservationBoundary::Real,
                observation_summary: "Guest attempted the journey".into(),
                procedure: criterion_id
                    .and_then(|id| {
                        candidate
                            .content
                            .criteria
                            .iter()
                            .find(|criterion| criterion.id == id)
                    })
                    .map_or_else(
                        || "Observed real invocation".into(),
                        |criterion| criterion.procedure.clone(),
                    ),
                limitations: "Only staging".into(),
            },
        }
    };
    assert!(
        apply_release_command(
            c,
            &command(
                "wrong",
                1,
                observe(
                    ProductReleaseObservationKind::Verification,
                    Some("journey"),
                    ProductReleaseObservationResult::Passed,
                    "build:B"
                )
            ),
            "human",
            "s",
            NOW
        )
        .is_err()
    );
    let mut wrong_procedure = observe(
        ProductReleaseObservationKind::Verification,
        Some("journey"),
        ProductReleaseObservationResult::Passed,
        "build:A",
    );
    if let ProductReleaseAction::RecordObservation { observation, .. } = &mut wrong_procedure {
        observation.procedure = "Only inspect the invitation button".into();
    }
    assert!(
        apply_release_command(
            c,
            &command("wrong-procedure", 1, wrong_procedure),
            "human",
            "s",
            NOW
        )
        .is_err()
    );
    let failed = apply_release_command(
        c,
        &command(
            "fail",
            1,
            observe(
                ProductReleaseObservationKind::Verification,
                Some("journey"),
                ProductReleaseObservationResult::Failed,
                "build:A",
            ),
        ),
        "human",
        "s",
        NOW,
    )?
    .current_candidate
    .ok_or("candidate")?;
    assert!(!failed.pre_delivery_ready);
    let ready = apply_release_command(
        c,
        &command(
            "pass",
            2,
            observe(
                ProductReleaseObservationKind::Verification,
                Some("journey"),
                ProductReleaseObservationResult::Passed,
                "build:A",
            ),
        ),
        "human",
        "s",
        NOW,
    )?
    .current_candidate
    .ok_or("candidate")?;
    assert!(!ready.pre_delivery_ready);
    assert!(!ready.scope_verified);
    assert!(!ready.delivery_observed);
    assert!(!ready.integration_verified);
    let mut inclusion = observe(
        ProductReleaseObservationKind::Integration,
        None,
        ProductReleaseObservationResult::Passed,
        "build:A",
    );
    if let ProductReleaseAction::RecordObservation { observation, .. } = &mut inclusion {
        observation.integrated_receipt_ids = vec!["unrelated-receipt".into()];
    }
    assert!(
        apply_release_command(
            c,
            &command("wrong-inclusion", 3, inclusion.clone()),
            "human",
            "s",
            NOW
        )
        .is_err()
    );
    if let ProductReleaseAction::RecordObservation { observation, .. } = &mut inclusion {
        observation.integrated_receipt_ids = vec!["accepted".into()];
        observation.boundary = ProductReleaseObservationBoundary::Simulated;
    }
    let simulated = apply_release_command(
        c,
        &command("simulated-inclusion", 3, inclusion.clone()),
        "human",
        "s",
        NOW,
    )?
    .current_candidate
    .ok_or("candidate")?;
    assert!(!simulated.integration_verified);
    assert!(!simulated.pre_delivery_ready);
    if let ProductReleaseAction::RecordObservation { observation, .. } = &mut inclusion {
        observation.boundary = ProductReleaseObservationBoundary::Real;
    }
    let integrated = apply_release_command(
        c,
        &command("real-inclusion", 4, inclusion),
        "human",
        "s",
        NOW,
    )?
    .current_candidate
    .ok_or("candidate")?;
    assert!(integrated.integration_verified);
    assert!(integrated.pre_delivery_ready);
    assert!(!integrated.scope_verified);
    let observe_live_pass = || {
        observe(
            ProductReleaseObservationKind::Verification,
            Some("live"),
            ProductReleaseObservationResult::Passed,
            "build:A",
        )
    };
    assert!(
        apply_release_command(
            c,
            &command("early-live-observation", 5, observe_live_pass()),
            "human",
            "s",
            NOW
        )
        .is_err()
    );

    apply_release_command(
        c,
        &command(
            "deliver",
            5,
            observe(
                ProductReleaseObservationKind::Delivery,
                None,
                ProductReleaseObservationResult::Passed,
                "build:A",
            ),
        ),
        "human",
        "s",
        NOW,
    )?;
    let post = apply_release_command(
        c,
        &command(
            "post",
            6,
            observe(
                ProductReleaseObservationKind::Verification,
                Some("live"),
                ProductReleaseObservationResult::Failed,
                "build:A",
            ),
        ),
        "human",
        "s",
        NOW,
    )?
    .current_candidate
    .ok_or("candidate")?;
    assert!(post.delivery_observed);
    assert!(!post.scope_verified);
    assert_eq!(post.observations.len(), 6);
    let mut simulated = observe(
        ProductReleaseObservationKind::Verification,
        Some("live"),
        ProductReleaseObservationResult::Passed,
        "build:A",
    );
    if let ProductReleaseAction::RecordObservation { observation, .. } = &mut simulated {
        observation.boundary = ProductReleaseObservationBoundary::Simulated;
    }
    let pending =
        apply_release_command(c, &command("simulation", 7, simulated), "human", "s", NOW)?
            .current_candidate
            .ok_or("candidate")?;
    assert!(!pending.scope_verified);
    let verified = apply_release_command(
        c,
        &command("live-pass", 8, observe_live_pass()),
        "human",
        "s",
        NOW,
    )?
    .current_candidate
    .ok_or("candidate")?;
    assert!(verified.scope_verified);
    let report = serde_json::to_value(get_release(c, "p")?)?;
    assert_eq!(report["targetCompletion"]["status"], "incomplete");
    assert_eq!(
        report["targetCompletion"]["verifiedCapabilityIds"],
        json!(["invite"])
    );
    assert_eq!(
        report["targetCompletion"]["finishConditions"][0]["status"],
        "missingCriterion"
    );
    assert!(apply_release_command(c, &create, "different-human", "s", NOW).is_err());
    let mut omitted = candidate.content.clone();
    omitted.criteria.retain(|x| x.id == "live");
    let replacement = apply_release_command(
        c,
        &command(
            "replacement",
            9,
            ProductReleaseAction::CreateCandidate { content: omitted },
        ),
        "human",
        "s",
        NOW,
    )?;
    let replacement = replacement.current_candidate.ok_or("candidate")?;
    assert!(!replacement.pre_delivery_ready);
    assert!(
        replacement
            .blockers
            .iter()
            .any(|s| s.contains("Missing integrated journey"))
    );
    assert!(
        apply_release_command(
            c,
            &command(
                "old-candidate",
                10,
                observe(
                    ProductReleaseObservationKind::Delivery,
                    None,
                    ProductReleaseObservationResult::Passed,
                    "build:A"
                )
            ),
            "human",
            "s",
            NOW
        )
        .is_err()
    );
    let mut no_access = candidate.content.clone();
    no_access.criteria[1].access_ready = false;
    let setup = apply_release_command(
        c,
        &command(
            "setup-required",
            10,
            ProductReleaseAction::CreateCandidate { content: no_access },
        ),
        "human",
        "s",
        NOW,
    )?
    .current_candidate
    .ok_or("candidate")?;
    assert!(!setup.pre_delivery_ready);
    assert!(
        setup
            .blockers
            .iter()
            .any(|s| s.contains("Access setup required"))
    );
    c.execute(
        "UPDATE product_target_state SET accepted_baseline_id=NULL WHERE project_id='p'",
        [],
    )?;
    let stale = get_release(c, "p")?.current_candidate.ok_or("candidate")?;
    assert!(!stale.baseline_current);
    assert!(!stale.pre_delivery_ready);
    let historical_count: i64 =
        c.query_row("SELECT COUNT(*) FROM product_release_candidates", [], |r| {
            r.get(0)
        })?;
    assert_eq!(historical_count, 3);
    drop(store);
    let reopened = SqliteStore::open(&path)?;
    assert_eq!(get_release(reopened.connection(), "p")?.revision, 11);
    Ok(())
}
