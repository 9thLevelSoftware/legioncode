use legion_contracts::workflow_board::product::ProductTargetAction;
use legion_contracts::workflow_board::release::{ProductReleaseAction, ProductReleaseCommandInput};
use legion_persistence::SqliteStore;
use legion_persistence::product_release_repo::{
    apply_release_command, get_release, get_release_revision,
};
use legion_persistence::product_target_repo::{
    ProductTargetCommand, apply_product_command, export_product_intent,
};
use serde_json::{Value, json};

type R<T = ()> = Result<T, Box<dyn std::error::Error>>;
const NOW: &str = "2026-11-28T23:00:00Z";
const OPERATION: &str = "Deliver exact staging package";

struct Fixture {
    store: SqliteStore,
    _dir: tempfile::TempDir,
    baseline: String,
    candidate: Value,
}

impl Fixture {
    fn new(allow: bool) -> R<Self> {
        let dir = tempfile::tempdir()?;
        let store = SqliteStore::open(dir.path().join("exceptions.sqlite"))?;
        let conn = store.connection();
        let mut target = json!({"title":"App","purpose":"Invite","users":["Teams"],"outcomes":["Join"],"constraints":[],"exclusions":[],"finishConditions":["Join works"],"capabilities":[{"id":"invite","title":"Invite","outcome":"Join"}],"journeys":[],"requirements":[{"id":"live","capabilityId":"invite","statement":"Works live","expectedObservation":"Guest joins"}]});
        if allow {
            target["requirements"][0]["allowReleaseException"] = true.into();
        }
        let command = |id: &str, revision, action| ProductTargetCommand {
            project_id: "p".into(),
            command_id: id.into(),
            actor_id: "product-owner".into(),
            session_id: "product-session".into(),
            expected_revision: revision,
            expected_baseline_id: None,
            action,
        };
        let draft = apply_product_command(
            conn,
            &command(
                "save",
                0,
                ProductTargetAction::SaveDraft {
                    target: serde_json::from_value(target)?,
                },
            ),
            NOW,
        )?
        .draft
        .ok_or("draft")?;
        apply_product_command(
            conn,
            &command(
                "submit",
                1,
                ProductTargetAction::SubmitDraft {
                    baseline_id: draft.baseline_id.clone(),
                },
            ),
            NOW,
        )?;
        apply_product_command(
            conn,
            &command(
                "accept",
                2,
                ProductTargetAction::AcceptBaseline {
                    baseline_id: draft.baseline_id.clone(),
                    digest: draft.digest,
                },
            ),
            NOW,
        )?;
        conn.execute("INSERT INTO workflow_board_cards(card_id,project_id,title,stage,status,created_at,updated_at) VALUES('card','p','Change','ship','shipped',?1,?1)",[NOW])?;
        conn.execute("INSERT INTO workflow_board_delivery_receipts(id,card_id,status,card_revision,product_snapshot_digest,approved_by,approved_at,created_at,updated_at) VALUES('accepted','card','shipped',1,'snap','human',?1,?1,?1)",[NOW])?;
        let mut fixture = Self {
            _dir: dir,
            store,
            baseline: draft.baseline_id,
            candidate: Value::Null,
        };
        let created = fixture.apply("candidate",json!({"type":"createCandidate","content":{
            "title":"Current","acceptedChangeReceiptIds":["accepted"],"capabilityIds":["invite"],"artifactIdentity":"build:A","sourceIdentity":"commit:A","destination":"staging",
            "criteria":[{"id":"live-check","subjectKind":"requirement","subjectId":"live","phase":"preDelivery","procedure":"Check guest invitation","expectedObservation":"Guest joins","accessReady":true},
            {"id":"finish-check","subjectKind":"finishCondition","subjectId":"1","phase":"postDelivery","procedure":"Observe installed journey","expectedObservation":"Join works","accessReady":true}]
        }}))?;
        fixture.candidate = created["currentCandidate"].clone();
        Ok(fixture)
    }

    fn apply(&self, id: &str, action: Value) -> R<Value> {
        let conn = self.store.connection();
        let input = ProductReleaseCommandInput {
            project_id: legion_contracts::ids::ProjectId::new("p")?,
            command_id: id.into(),
            expected_revision: get_release_revision(conn, "p")?,
            expected_baseline_id: Some(self.baseline.clone()),
            action: serde_json::from_value(action)?,
        };
        Ok(serde_json::to_value(apply_release_command(
            conn,
            &input,
            "release-owner",
            "release-session",
            NOW,
        )?)?)
    }

    fn exception(&self) -> Value {
        json!({"type":"authorizeException","candidateId":self.candidate["candidateId"],"candidateDigest":self.candidate["digest"],"requirementId":"live","criterionId":"live-check","operation":OPERATION,"reason":"The bounded release is needed before this observation is available","consequences":"The invitation behavior remains unverified","owner":"Release operator","revisitCondition":"Before production promotion","compensatingMeasures":"Limit the staging audience"})
    }

    fn authorize_delivery(&self) -> Value {
        json!({"type":"authorizeDelivery","candidateId":self.candidate["candidateId"],"candidateDigest":self.candidate["digest"],"operation":OPERATION,"procedure":"Install exact package and retain recovery artifact"})
    }

    fn integrate(&self) -> R<Value> {
        self.apply("integration",json!({"type":"recordObservation","candidateId":self.candidate["candidateId"],"candidateDigest":self.candidate["digest"],"observation":{"kind":"integration","criterionId":null,"integratedReceiptIds":["accepted"],"artifactIdentity":"build:A","sourceIdentity":"commit:A","destination":"staging","result":"passed","boundary":"real","observationSummary":"Exact accepted receipt is included","procedure":"Inspect integrated receipt membership","limitations":"Staging only"}}))
    }
}

fn current_exception(snapshot: &Value) -> R<&Value> {
    snapshot["currentCandidate"]["releaseExceptions"]
        .as_array()
        .and_then(|items| items.last())
        .ok_or_else(|| "exception record absent".into())
}

fn current_operation(snapshot: &Value) -> R<&Value> {
    snapshot["deliveryOperations"]
        .as_array()
        .and_then(|items| items.last())
        .ok_or_else(|| "operation absent".into())
}

#[test]
fn exceptions_require_explicit_accepted_product_permission() -> R {
    let fixture = Fixture::new(false)?;
    assert_eq!(
        fixture.candidate["requiredExceptionCriterionIds"],
        json!([])
    );
    let parsed = serde_json::from_value::<ProductReleaseAction>(fixture.exception());
    assert!(
        parsed.is_ok(),
        "native exception authorization contract must exist: {parsed:?}"
    );
    fixture.integrate()?;
    assert!(
        fixture
            .apply("strict-exception", fixture.exception())
            .is_err()
    );
    assert!(
        fixture
            .apply("strict-delivery", fixture.authorize_delivery())
            .is_err()
    );
    Ok(())
}

#[test]
fn allowed_exception_permits_only_delivery_and_keeps_proof_incomplete() -> R {
    let fixture = Fixture::new(true)?;
    assert_eq!(
        fixture.candidate["requiredExceptionCriterionIds"],
        json!(["live-check"])
    );
    let authorized = fixture.apply("exception", fixture.exception())?;
    let exception = current_exception(&authorized)?;
    assert_eq!(exception["authorizedBy"], "release-owner");
    assert_eq!(exception["authorizedSession"], "release-session");
    assert!(
        fixture
            .apply("no-integration", fixture.authorize_delivery())
            .is_err()
    );
    fixture.integrate()?;
    let mut unrelated_operation = fixture.authorize_delivery();
    unrelated_operation["operation"] = "A different delivery operation".into();
    assert!(
        fixture
            .apply("wrong-operation", unrelated_operation)
            .is_err()
    );
    let authorized = fixture.apply("delivery", fixture.authorize_delivery())?;
    assert_eq!(authorized["currentCandidate"]["preDeliveryReady"], false);
    let operation = current_operation(&authorized)?;
    assert_eq!(operation["exceptionIds"], json!([exception["exceptionId"]]));
    fixture.apply("start",json!({"type":"startDelivery","operationId":operation["operationId"],"operationDigest":operation["digest"]}))?;
    let delivered=fixture.apply("delivered",json!({"type":"recordDeliveryOutcome","operationId":operation["operationId"],"operationDigest":operation["digest"],"outcome":"delivered","artifactIdentity":"build:A","sourceIdentity":"commit:A","destination":"staging","procedure":operation["procedure"],"observationSummary":"Installed exact staging artifact","limitations":"Requirement remains unverified","remoteIdentity":null}))?;
    assert_eq!(delivered["currentCandidate"]["scopeVerified"], false);
    assert_eq!(delivered["targetCompletion"]["status"], "incomplete");
    let finished = fixture.apply("finish-proof",json!({"type":"recordObservation","candidateId":fixture.candidate["candidateId"],"candidateDigest":fixture.candidate["digest"],"observation":{"kind":"verification","criterionId":"finish-check","artifactIdentity":"build:A","sourceIdentity":"commit:A","destination":"staging","result":"passed","boundary":"real","observationSummary":"Installed journey finish condition observed","procedure":"Observe installed journey","limitations":"Exception requirement remains unverified"}}))?;
    assert_eq!(finished["currentCandidate"]["scopeVerified"], false);
    assert_eq!(finished["targetCompletion"]["status"], "incomplete");
    assert_ne!(
        finished["targetCompletion"]["requirementTraceability"]["rows"][0]["release"]["status"],
        "verified"
    );
    let revoked=fixture.apply("revoke-after-delivery",json!({"type":"revokeException","exceptionId":exception["exceptionId"],"exceptionDigest":exception["digest"]}))?;
    assert_eq!(
        current_operation(&revoked)?["exceptionIds"],
        operation["exceptionIds"]
    );
    assert_eq!(current_operation(&revoked)?["status"], "delivered");
    assert_eq!(revoked["targetCompletion"]["status"], "incomplete");
    assert_passive_exception_archive(&fixture, exception, operation)?;
    Ok(())
}

fn assert_passive_exception_archive(fixture: &Fixture, exception: &Value, operation: &Value) -> R {
    let bundle = serde_json::to_value(
        export_product_intent(fixture.store.connection(), "p")?.ok_or("exported bundle")?,
    )?;
    assert_eq!(bundle["schemaVersion"], 3);
    let evidence = &bundle["intent"]["releaseEvidence"];
    let candidate = &evidence["candidates"][0];
    let commitment = &candidate["releaseExceptions"][0];
    for key in [
        "exceptionId",
        "digest",
        "requirementId",
        "criterionId",
        "authorizedBy",
        "authorizedSession",
        "authorizedAt",
    ] {
        assert_eq!(commitment[key], exception[key], "{key}");
    }
    assert_eq!(commitment["revokedBy"], "release-owner");
    assert_eq!(commitment["revokedSession"], "release-session");
    assert_eq!(commitment["revokedAt"], NOW);
    for key in ["payloadDigest", "operationDigest"] {
        assert!(
            commitment[key]
                .as_str()
                .is_some_and(|value| value.starts_with("sha256:"))
        );
    }
    assert!(commitment.get("reason").is_none());
    assert!(
        !evidence
            .to_string()
            .contains("The invitation behavior remains unverified")
    );
    assert_eq!(
        candidate["operations"][0]["exceptionIds"],
        operation["exceptionIds"]
    );
    let dir = tempfile::tempdir()?;
    let store = SqliteStore::open(dir.path().join("restored-exceptions.sqlite"))?;
    let restore = ProductTargetCommand {
        project_id: "restored".into(),
        command_id: "restore".into(),
        actor_id: "restoring-owner".into(),
        session_id: "restoring-session".into(),
        expected_revision: 0,
        expected_baseline_id: None,
        action: ProductTargetAction::RestoreIntent {
            bundle: bundle.clone(),
        },
    };
    let restored = apply_product_command(store.connection(), &restore, NOW)?;
    let snapshot = get_release(store.connection(), "restored")?;
    assert_eq!(snapshot.revision, 0);
    assert!(snapshot.current_candidate.is_none());
    assert_eq!(snapshot.delivery_operations, vec![]);
    for table in [
        "product_release_exceptions",
        "product_release_delivery_operations",
    ] {
        let count: u64 =
            store
                .connection()
                .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                    row.get(0)
                })?;
        assert_eq!(count, 0);
    }
    let reexport = serde_json::to_value(
        export_product_intent(store.connection(), "restored")?.ok_or("re-export")?,
    )?;
    assert_eq!(reexport["intent"]["releaseEvidence"], *evidence);
    let activate = ProductReleaseCommandInput {
        project_id: legion_contracts::ids::ProjectId::new("restored")?,
        command_id: "activate-history".into(),
        expected_revision: 0,
        expected_baseline_id: restored.accepted.map(|baseline| baseline.baseline_id),
        action: serde_json::from_value(
            json!({"type":"startDelivery","operationId":operation["operationId"],"operationDigest":operation["digest"]}),
        )?,
    };
    assert!(
        apply_release_command(
            store.connection(),
            &activate,
            "restoring-owner",
            "restoring-session",
            NOW
        )
        .is_err()
    );
    Ok(())
}

#[test]
fn exception_replacement_invalidates_unstarted_delivery_authorization() -> R {
    let fixture = Fixture::new(true)?;
    fixture.integrate()?;
    let first = fixture.apply("exception", fixture.exception())?;
    let exception = current_exception(&first)?;
    let authorized = fixture.apply("delivery", fixture.authorize_delivery())?;
    let operation = current_operation(&authorized)?;
    let start = json!({"type":"startDelivery","operationId":operation["operationId"],"operationDigest":operation["digest"]});
    fixture.apply("revoke",json!({"type":"revokeException","exceptionId":exception["exceptionId"],"exceptionDigest":exception["digest"]}))?;
    assert!(fixture.apply("start-revoked", start.clone()).is_err());
    let replacement = fixture.apply("replacement", fixture.exception())?;
    assert_ne!(
        current_exception(&replacement)?["exceptionId"],
        exception["exceptionId"]
    );
    assert!(fixture.apply("start-rebound", start).is_err());
    let replacement = fixture.apply("new-delivery", fixture.authorize_delivery())?;
    let operation = current_operation(&replacement)?;
    fixture.apply("start-current",json!({"type":"startDelivery","operationId":operation["operationId"],"operationDigest":operation["digest"]}))?;
    Ok(())
}

#[test]
fn exception_does_not_waive_changed_accepted_receipt_readiness() -> R {
    let fixture = Fixture::new(true)?;
    fixture.integrate()?;
    fixture.apply("exception", fixture.exception())?;
    let authorized = fixture.apply("delivery", fixture.authorize_delivery())?;
    let operation = current_operation(&authorized)?;
    fixture.store.connection().execute(
        "UPDATE workflow_board_delivery_receipts SET status='stale' WHERE id='accepted'",
        [],
    )?;
    assert!(
        fixture
            .apply("stale-authorization", fixture.authorize_delivery())
            .is_err()
    );
    assert!(fixture.apply("stale-start",json!({"type":"startDelivery","operationId":operation["operationId"],"operationDigest":operation["digest"]})).is_err());
    Ok(())
}

#[test]
fn exception_identity_does_not_cover_unrelated_or_historical_criteria() -> R {
    let fixture = Fixture::new(true)?;
    for (field, value) in [
        ("requirementId", "unknown"),
        ("criterionId", "finish-check"),
        ("candidateDigest", "sha256:wrong"),
    ] {
        let mut request = fixture.exception();
        request[field] = value.into();
        assert!(fixture.apply(field, request).is_err());
    }
    let mut content = fixture.candidate["content"].clone();
    content["title"] = "Replacement".into();
    content["criteria"][0]["phase"] = "postDelivery".into();
    let replacement = fixture.apply(
        "replacement-candidate",
        json!({"type":"createCandidate","content":content}),
    )?;
    assert!(
        fixture
            .apply("historical-candidate", fixture.exception())
            .is_err()
    );
    let mut post_delivery = fixture.exception();
    post_delivery["candidateId"] = replacement["currentCandidate"]["candidateId"].clone();
    post_delivery["candidateDigest"] = replacement["currentCandidate"]["digest"].clone();
    assert!(
        fixture
            .apply("post-delivery-exception", post_delivery)
            .is_err()
    );
    Ok(())
}

#[test]
fn classified_verification_blocks_an_old_exception_and_delivery_authorization() -> R {
    for result in ["error", "inconclusive"] {
        let fixture = Fixture::new(true)?;
        fixture.integrate()?;
        fixture.apply("exception", fixture.exception())?;
        let authorized = fixture.apply("delivery", fixture.authorize_delivery())?;
        let operation = current_operation(&authorized)?;
        let invalid_route = json!({"type":"recordObservation","candidateId":fixture.candidate["candidateId"],"candidateDigest":fixture.candidate["digest"],"observation":{"kind":"integration","criterionId":null,"integratedReceiptIds":["accepted"],"artifactIdentity":fixture.candidate["content"]["artifactIdentity"],"sourceIdentity":fixture.candidate["content"]["sourceIdentity"],"destination":fixture.candidate["content"]["destination"],"boundary":"real","result":result,"procedure":"Observe the integrated artifact","observationSummary":"Procedure did not establish an outcome","limitations":"Staging only"}});
        assert!(
            fixture
                .apply("wrong-kind", invalid_route)
                .err()
                .ok_or("non-verification must refuse classification")?
                .to_string()
                .contains("verification-only")
        );
        let observed=fixture.apply("classified",json!({"type":"recordObservation","candidateId":fixture.candidate["candidateId"],"candidateDigest":fixture.candidate["digest"],"observation":{"kind":"verification","criterionId":"live-check","integratedReceiptIds":[],"artifactIdentity":fixture.candidate["content"]["artifactIdentity"],"sourceIdentity":fixture.candidate["content"]["sourceIdentity"],"destination":fixture.candidate["content"]["destination"],"boundary":"real","result":result,"procedure":"Check guest invitation","observationSummary":"The approved procedure could not establish the result","limitations":"Staging procedure observation only"}}))?;
        assert_eq!(observed["currentCandidate"]["scopeVerified"], false);
        assert!(
            fixture
                .apply("new-delivery", fixture.authorize_delivery())
                .is_err()
        );
        assert!(fixture.apply("start-old",json!({"type":"startDelivery","operationId":operation["operationId"],"operationDigest":operation["digest"]})).is_err());
    }
    Ok(())
}
