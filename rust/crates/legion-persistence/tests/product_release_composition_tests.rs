use legion_contracts::workflow_board::product::ProductTargetAction;
use legion_contracts::workflow_board::release::ProductReleaseCommandInput;
use legion_persistence::SqliteStore;
use legion_persistence::product_release_repo::{apply_release_command, get_release_revision};
use legion_persistence::product_target_repo::{
    ProductTargetCommand, apply_product_command, get_product_revision,
};
use serde_json::{Value, json};

type R<T = ()> = Result<T, Box<dyn std::error::Error>>;
const NOW: &str = "2026-11-28T23:00:00Z";

struct Fixture {
    store: SqliteStore,
    _dir: tempfile::TempDir,
    baseline: Option<String>,
}

impl Fixture {
    fn new() -> R<Self> {
        let dir = tempfile::tempdir()?;
        let store = SqliteStore::open(dir.path().join("composition.sqlite"))?;
        let mut fixture = Self {
            store,
            _dir: dir,
            baseline: None,
        };
        fixture.accept_target("Initial target")?;
        fixture.store.connection().execute("INSERT INTO workflow_board_cards(card_id,project_id,title,stage,status,created_at,updated_at) VALUES('card','p','Accepted change','ship','shipped',?1,?1)",[NOW])?;
        fixture.store.connection().execute("INSERT INTO workflow_board_delivery_receipts(id,card_id,status,card_revision,product_snapshot_digest,approved_by,approved_at,created_at,updated_at) VALUES('accepted','card','shipped',1,'snap','human',?1,?1,?1)",[NOW])?;
        Ok(fixture)
    }

    fn accept_target(&mut self, purpose: &str) -> R {
        let target = serde_json::from_value(
            json!({"title":"App","purpose":purpose,"users":["Operators"],"outcomes":["Both features work"],"constraints":[],"exclusions":[],"finishConditions":["A and B work together"],"capabilities":[{"id":"A","title":"Feature A","outcome":"A works"},{"id":"B","title":"Feature B","outcome":"B works"}],"journeys":[],"requirements":[{"id":"req-A","capabilityId":"A","statement":"A works","expectedObservation":"Observe A","allowReleaseException":true},{"id":"req-B","capabilityId":"B","statement":"B works","expectedObservation":"Observe B","allowReleaseException":true}]}),
        )?;
        let command = |action| -> R<_> {
            Ok(ProductTargetCommand {
                project_id: "p".into(),
                command_id: format!(
                    "product-{purpose}-{}",
                    get_product_revision(self.store.connection(), "p")?
                ),
                actor_id: "product-owner".into(),
                session_id: "product-session".into(),
                expected_revision: get_product_revision(self.store.connection(), "p")?,
                expected_baseline_id: self.baseline.clone(),
                action,
            })
        };
        let draft = apply_product_command(
            self.store.connection(),
            &command(ProductTargetAction::SaveDraft { target })?,
            NOW,
        )?
        .draft
        .ok_or("draft")?;
        apply_product_command(
            self.store.connection(),
            &command(ProductTargetAction::SubmitDraft {
                baseline_id: draft.baseline_id.clone(),
            })?,
            NOW,
        )?;
        apply_product_command(
            self.store.connection(),
            &command(ProductTargetAction::AcceptBaseline {
                baseline_id: draft.baseline_id.clone(),
                digest: draft.digest,
            })?,
            NOW,
        )?;
        self.baseline = Some(draft.baseline_id);
        Ok(())
    }

    fn apply(&self, action: Value) -> R<Value> {
        let revision = get_release_revision(self.store.connection(), "p")?;
        let input = ProductReleaseCommandInput {
            project_id: legion_contracts::ids::ProjectId::new("p")?,
            command_id: format!("release-{revision}"),
            expected_revision: revision,
            expected_baseline_id: self.baseline.clone(),
            action: serde_json::from_value(action)?,
        };
        Ok(serde_json::to_value(apply_release_command(
            self.store.connection(),
            &input,
            "release-owner",
            "release-session",
            NOW,
        )?)?)
    }

    fn create(
        &self,
        capabilities: &[&str],
        identity_change: Option<(&str, &str)>,
        setup: Option<Value>,
    ) -> R<Value> {
        let mut criteria:Vec<_>=capabilities.iter().map(|capability| json!({"id":format!("check-{capability}"),"subjectKind":"requirement","subjectId":format!("req-{capability}"),"phase":"preDelivery","procedure":format!("Inspect {capability}"),"expectedObservation":format!("Observe {capability}"),"accessReady":true})).collect();
        if capabilities.len() == 2 {
            criteria.push(json!({"id":"finish","subjectKind":"finishCondition","subjectId":"1","phase":"preDelivery","procedure":"Inspect combined A and B","expectedObservation":"A and B work together","accessReady":true}));
        }
        if let Some(setup) = setup {
            for criterion in &mut criteria {
                criterion["accessSetup"] = setup.clone();
            }
        }
        let mut content = json!({"title":format!("Scope {}",capabilities.join("+")),"acceptedChangeReceiptIds":["accepted"],"capabilityIds":capabilities,"artifactIdentity":"build:one","sourceIdentity":"commit:one","destination":"staging","criteria":criteria});
        if let Some((key, value)) = identity_change {
            content[key] = value.into();
        }
        Ok(
            self.apply(json!({"type":"createCandidate","content":content}))?["currentCandidate"]
                .clone(),
        )
    }

    fn observation(
        &self,
        candidate: &Value,
        kind: &str,
        criterion: Option<&str>,
        procedure: &str,
    ) -> R<Value> {
        self.apply(json!({"type":"recordObservation","candidateId":candidate["candidateId"],"candidateDigest":candidate["digest"],"observation":{"kind":kind,"criterionId":criterion,"integratedReceiptIds":if kind=="integration" {vec!["accepted"]} else {vec![]},"artifactIdentity":candidate["content"]["artifactIdentity"],"sourceIdentity":candidate["content"]["sourceIdentity"],"destination":candidate["content"]["destination"],"result":"passed","boundary":"real","observationSummary":"Observed exact candidate in its declared environment","procedure":procedure,"limitations":"No claim about a different candidate identity"}}))
    }

    fn prove(&self, candidate: &Value) -> R<Value> {
        for criterion in candidate["content"]["criteria"]
            .as_array()
            .ok_or("criteria")?
        {
            let id = criterion["id"].as_str().ok_or("criterion ID")?;
            if let Some(setup) = criterion.get("accessSetup") {
                self.observation(
                    candidate,
                    "accessValidation",
                    Some(id),
                    setup["validationProcedure"]
                        .as_str()
                        .ok_or("access procedure")?,
                )?;
            }
            self.observation(
                candidate,
                "verification",
                Some(id),
                criterion["procedure"].as_str().ok_or("procedure")?,
            )?;
        }
        self.deliver(candidate)
    }

    fn deliver(&self, candidate: &Value) -> R<Value> {
        self.observation(
            candidate,
            "integration",
            None,
            "Inspect exact integrated acceptance receipt",
        )?;
        let authorized=self.apply(json!({"type":"authorizeDelivery","candidateId":candidate["candidateId"],"candidateDigest":candidate["digest"],"operation":"Deliver exact package","procedure":"Install exact artifact with recovery retained"}))?;
        let operation = authorized["deliveryOperations"]
            .as_array()
            .and_then(|rows| rows.last())
            .ok_or("operation")?;
        self.apply(json!({"type":"startDelivery","operationId":operation["operationId"],"operationDigest":operation["digest"]}))?;
        self.apply(json!({"type":"recordDeliveryOutcome","operationId":operation["operationId"],"operationDigest":operation["digest"],"outcome":"delivered","artifactIdentity":operation["artifactIdentity"],"sourceIdentity":operation["sourceIdentity"],"destination":operation["destination"],"procedure":operation["procedure"],"observationSummary":"Observed exact artifact delivered","limitations":"Bound to this candidate and environment","remoteIdentity":null}))
    }
}

fn setup(environment: &str) -> Value {
    json!({"capability":"staging access","environment":environment,"owner":"Operator","setupAction":"Provide isolated account","validationProcedure":"Validate access to declared environment","expectedObservation":"Access is available"})
}

#[test]
fn compatible_prior_verified_partial_survives_new_unproven_candidate() -> R {
    let fixture = Fixture::new()?;
    let prior = fixture.create(&["A"], None, None)?;
    fixture.prove(&prior)?;
    let current = fixture.create(&["B"], None, None)?;
    let snapshot = serde_json::to_value(legion_persistence::product_release_repo::get_release(
        fixture.store.connection(),
        "p",
    )?)?;
    let completion = &snapshot["targetCompletion"];
    assert_eq!(completion["deliveredCapabilityIds"], json!(["A"]));
    assert_eq!(completion["verifiedCapabilityIds"], json!(["A"]));
    assert_eq!(completion["remainingCapabilityIds"], json!(["B"]));
    assert_eq!(completion["candidateId"], current["candidateId"]);
    assert_eq!(
        completion["evidenceCandidateIds"],
        json!([prior["candidateId"]])
    );
    assert_eq!(completion["status"], "incomplete");
    Ok(())
}

#[test]
fn bounded_history_reports_truncation_without_claiming_complete() -> R {
    let fixture = Fixture::new()?;
    let prior = fixture.create(&["A", "B"], None, None)?;
    fixture.prove(&prior)?;
    for index in 0..65 {
        fixture.store.connection().execute("INSERT INTO product_release_candidates(project_id,candidate_id,digest,baseline_id,baseline_digest,content_json,approved_by,approved_at) SELECT project_id,?1,digest,baseline_id,baseline_digest,content_json,approved_by,approved_at FROM product_release_candidates WHERE project_id='p' AND candidate_id=?2",rusqlite::params![format!("bounded-history-{index}"),prior["candidateId"].as_str().ok_or("prior candidate")?])?;
    }
    let current = fixture.create(&["A", "B"], None, None)?;
    let snapshot = fixture.prove(&current)?;
    assert_eq!(snapshot["currentCandidate"]["scopeVerified"], true);
    assert_eq!(snapshot["targetCompletion"]["evidenceTruncated"], true);
    assert_eq!(
        snapshot["targetCompletion"]["verifiedCapabilityIds"],
        json!(["A", "B"])
    );
    assert_eq!(snapshot["targetCompletion"]["status"], "incomplete");
    Ok(())
}

#[test]
fn incompatible_artifact_source_destination_and_access_profiles_do_not_compose() -> R {
    let fixture = Fixture::new()?;
    let prior = fixture.create(&["A"], None, None)?;
    fixture.prove(&prior)?;
    for change in [
        ("artifactIdentity", "build:other"),
        ("sourceIdentity", "commit:other"),
        ("destination", "production"),
    ] {
        let current = fixture.create(&["B"], Some(change), None)?;
        assert_eq!(current["baselineCurrent"], true);
        let snapshot =
            legion_persistence::product_release_repo::get_release(fixture.store.connection(), "p")?;
        assert_eq!(
            snapshot
                .target_completion
                .ok_or("completion")?
                .verified_capability_ids,
            Vec::<String>::new()
        );
    }
    let prior = fixture.create(&["A"], None, Some(setup("staging-account-one")))?;
    fixture.prove(&prior)?;
    fixture.create(&["B"], None, Some(setup("staging-account-one")))?;
    let compatible = serde_json::to_value(legion_persistence::product_release_repo::get_release(
        fixture.store.connection(),
        "p",
    )?)?;
    assert_eq!(
        compatible["targetCompletion"]["verifiedCapabilityIds"],
        json!(["A"])
    );
    fixture.create(&["B"], None, Some(setup("staging-account-two")))?;
    let snapshot = serde_json::to_value(legion_persistence::product_release_repo::get_release(
        fixture.store.connection(),
        "p",
    )?)?;
    assert_eq!(
        snapshot["targetCompletion"]["verifiedCapabilityIds"],
        json!([])
    );
    Ok(())
}

#[test]
fn newly_accepted_baseline_excludes_prior_candidate_progress() -> R {
    let mut fixture = Fixture::new()?;
    let prior = fixture.create(&["A"], None, None)?;
    fixture.prove(&prior)?;
    fixture.accept_target("Revised accepted target")?;
    fixture.create(&["B"], None, None)?;
    let snapshot = serde_json::to_value(legion_persistence::product_release_repo::get_release(
        fixture.store.connection(),
        "p",
    )?)?;
    assert_eq!(
        snapshot["targetCompletion"]["verifiedCapabilityIds"],
        json!([])
    );
    assert_eq!(
        snapshot["targetCompletion"]["deliveredCapabilityIds"],
        json!([])
    );
    assert_eq!(
        snapshot["targetCompletion"]["remainingCapabilityIds"],
        json!(["A", "B"])
    );
    Ok(())
}

#[test]
fn compatible_full_target_proof_survives_a_new_unproven_candidate() -> R {
    let fixture = Fixture::new()?;
    let prior = fixture.create(&["A", "B"], None, None)?;
    let proven = fixture.prove(&prior)?;
    assert_eq!(proven["targetCompletion"]["status"], "complete");
    fixture.create(&["B"], None, None)?;
    let snapshot = serde_json::to_value(legion_persistence::product_release_repo::get_release(
        fixture.store.connection(),
        "p",
    )?)?;
    assert_eq!(snapshot["targetCompletion"]["status"], "complete");
    assert_eq!(
        snapshot["targetCompletion"]["verifiedCapabilityIds"],
        json!(["A", "B"])
    );
    assert_eq!(
        snapshot["targetCompletion"]["finishConditions"][0]["status"],
        "verified"
    );
    Ok(())
}

#[test]
fn partial_union_requires_combined_full_target_finish_proof() -> R {
    let fixture = Fixture::new()?;
    let a = fixture.create(&["A"], None, None)?;
    fixture.prove(&a)?;
    let b = fixture.create(&["B"], None, None)?;
    let partials = fixture.prove(&b)?;
    assert_eq!(
        partials["targetCompletion"]["verifiedCapabilityIds"],
        json!(["A", "B"])
    );
    assert_eq!(
        partials["targetCompletion"]["remainingCapabilityIds"],
        json!([])
    );
    assert_eq!(partials["targetCompletion"]["status"], "incomplete");
    let full = fixture.create(&["A", "B"], None, None)?;
    let unproven = serde_json::to_value(legion_persistence::product_release_repo::get_release(
        fixture.store.connection(),
        "p",
    )?)?;
    assert_eq!(unproven["targetCompletion"]["status"], "incomplete");
    assert_ne!(
        unproven["targetCompletion"]["finishConditions"][0]["status"],
        "verified"
    );
    let complete = fixture.prove(&full)?;
    assert_eq!(complete["targetCompletion"]["status"], "complete");
    Ok(())
}

#[test]
fn exception_delivery_composes_delivery_but_not_unverified_capability_proof() -> R {
    let fixture = Fixture::new()?;
    let a = fixture.create(&["A"], None, None)?;
    fixture.apply(json!({"type":"authorizeException","candidateId":a["candidateId"],"candidateDigest":a["digest"],"requirementId":"req-A","criterionId":"check-A","operation":"Deliver exact package","reason":"Bounded staging release before proof","consequences":"A remains unverified","owner":"Operator","revisitCondition":"Before production","compensatingMeasures":null}))?;
    fixture.deliver(&a)?;
    fixture.create(&["B"], None, None)?;
    let snapshot = serde_json::to_value(legion_persistence::product_release_repo::get_release(
        fixture.store.connection(),
        "p",
    )?)?;
    assert_eq!(
        snapshot["targetCompletion"]["deliveredCapabilityIds"],
        json!(["A"])
    );
    assert_eq!(
        snapshot["targetCompletion"]["verifiedCapabilityIds"],
        json!([])
    );
    assert_eq!(snapshot["targetCompletion"]["status"], "incomplete");
    Ok(())
}
