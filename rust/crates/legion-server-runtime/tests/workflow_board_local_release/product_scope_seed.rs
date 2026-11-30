use super::{ACTOR, PROJECT, TestResult, setup_m2_board};
use legion_contracts::ids::ProjectId;
use legion_contracts::workflow_board::{WorkflowBoardGetCardInput, WorkflowCardDetail};
use legion_server_runtime::ProjectWorkflowBoardService;
use serde_json::{Value, json};
use std::{fs, io::Write as _, path::Path};

fn target() -> Value {
    let capabilities: Vec<_> = [
        (
            "accounts",
            "Create accounts",
            "A new account is retained after reload",
        ),
        (
            "signin",
            "Sign in",
            "An existing account signs in and signs out",
        ),
        (
            "invites",
            "Invite members",
            "An invited member joins the intended team",
        ),
        (
            "roles",
            "Assign roles",
            "A team role restricts the intended operation",
        ),
        (
            "audit",
            "Audit activity",
            "An authorized operator reads the retained activity record",
        ),
        (
            "recovery",
            "Recover access",
            "A user regains access through the defined recovery procedure",
        ),
    ]
    .into_iter()
    .map(|(id, title, outcome)| json!({"id":id,"title":title,"outcome":outcome}))
    .collect();
    let requirements: Vec<_> = capabilities
        .iter()
        .map(|capability| {
            json!({
                "id":format!("REQ-{}",capability["id"].as_str().expect("fixture capability ID")),
                "capabilityId":capability["id"],"statement":capability["title"],
                "expectedObservation":capability["outcome"],
            })
        })
        .collect();
    json!({"title":"Six-capability team product","purpose":"Preserve the full accepted product while a first slice has work","users":["Team member","Team administrator"],"outcomes":["All six accepted team behaviors work"],"constraints":["A linked card is not delivered or verified behavior"],"exclusions":["No production or external delivery is claimed by this fixture"],"finishConditions":["All six accepted capabilities have compatible delivered and verified evidence"],"capabilities":capabilities,"requirements":requirements,"journeys":[],"milestones":[{"id":"first-two","title":"First usable slice","capabilityIds":["accounts","signin"]}]})
}

fn apply(
    board: &ProjectWorkflowBoardService,
    session: &str,
    command: &str,
    action: &Value,
) -> Result<
    legion_contracts::workflow_board::product::ProductTargetSnapshot,
    Box<dyn std::error::Error>,
> {
    let current = board.get_product_target(&ProjectId::new(PROJECT)?)?;
    Ok(board.apply_product_target_command(ACTOR,session,serde_json::from_value(json!({
        "projectId":PROJECT,"commandId":command,"expectedRevision":current.revision,
        "expectedBaselineId":current.accepted.map(|baseline|baseline.baseline_id),"action":action,
    }))?)?)
}

fn accept_six_target(
    board: &ProjectWorkflowBoardService,
    session: &str,
) -> Result<String, Box<dyn std::error::Error>> {
    let draft = apply(
        board,
        session,
        "six-save",
        &json!({"type":"saveDraft","target":target()}),
    )?
    .draft
    .ok_or("draft")?;
    apply(
        board,
        session,
        "six-submit",
        &json!({"type":"submitDraft","baselineId":draft.baseline_id}),
    )?;
    apply(
        board,
        session,
        "six-accept",
        &json!({"type":"acceptBaseline","baselineId":draft.baseline_id,"digest":draft.digest}),
    )?;
    Ok(draft.baseline_id)
}

fn linked_cards(
    board: &ProjectWorkflowBoardService,
    session: &str,
) -> Result<Vec<WorkflowCardDetail>, Box<dyn std::error::Error>> {
    let mut cards = Vec::new();
    for (capability, title) in [
        ("accounts", "Implement accounts"),
        ("signin", "Implement sign-in"),
    ] {
        let card=board.create_card(&serde_json::from_value(json!({"projectId":PROJECT,"title":title,"brief":"Plan only this explicitly linked capability; the other four remain accepted and uncovered. No implementation or verification is claimed.","sourceType":"idea","intakeGoal":"greenfield","assistanceMode":"direct","wireframesEnabled":false,"workspaceStrategy":{"type":"root"},"modelSelection":{"instanceId":"devReplay","model":"dev-replay"},"runtimeMode":"full-access"}))?)?;
        apply(
            board,
            session,
            &format!("six-link-{capability}"),
            &json!({"type":"linkCard","cardId":card.summary.card_id,"capabilityIds":[capability]}),
        )?;
        let input: WorkflowBoardGetCardInput =
            serde_json::from_value(json!({"projectId":PROJECT,"cardId":card.summary.card_id}))?;
        cards.push(board.get_card_detail(&input)?);
    }
    Ok(cards)
}

#[tokio::test]
async fn six_target_two_linked_product_scope_client_fixture() -> TestResult {
    let (temp, orchestrator, board, workspace) = setup_m2_board()?;
    let session = {
        let conn = orchestrator.sink().db().lock().map_err(|_| "db lock")?;
        legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            legion_persistence::auth_mutations::IssueSessionInput {
                subject: Some(ACTOR.into()),
                scopes: vec!["orchestration:operate".into()],
                ..Default::default()
            },
        )?
        .session_id
    };
    let baseline = accept_six_target(&board, &session)?;
    let cards = linked_cards(&board, &session)?;
    let snapshot = board.get_product_target(&ProjectId::new(PROJECT)?)?;
    assert_eq!(
        snapshot
            .accepted
            .as_ref()
            .ok_or("accepted")?
            .target
            .capabilities
            .len(),
        6
    );
    assert_eq!(snapshot.coverage.len(), 6);
    assert_eq!(
        snapshot
            .coverage
            .iter()
            .filter(|row| row.card_ids.is_empty())
            .count(),
        4
    );
    let completion = board
        .get_release(&ProjectId::new(PROJECT)?)?
        .target_completion
        .ok_or("completion")?;
    assert_eq!(completion.accepted_capability_count, 6);
    assert_eq!(completion.verified_capability_ids.len(), 0);
    assert_eq!(completion.remaining_capability_ids.len(), 6);
    if std::env::var_os("LEGIONCODE_TEST_PRODUCT_SCOPE_FIXTURE_MANIFEST").is_none() {
        let unlinked = apply(
            &board,
            &session,
            "six-unlink",
            &json!({"type":"linkCard","cardId":cards[1].summary.card_id,"capabilityIds":[]}),
        )?;
        assert_eq!(
            unlinked
                .accepted
                .as_ref()
                .ok_or("accepted after unlink")?
                .target
                .capabilities
                .len(),
            6
        );
        assert_eq!(
            unlinked
                .coverage
                .iter()
                .filter(|row| row.card_ids.is_empty())
                .count(),
            5
        );
        let after = board
            .get_release(&ProjectId::new(PROJECT)?)?
            .target_completion
            .ok_or("completion after unlink")?;
        assert_eq!(after.accepted_capability_count, 6);
        assert_eq!(after.remaining_capability_ids.len(), 6);
    }
    {
        let conn = orchestrator.sink().db().lock().map_err(|_| "db lock")?;
        assert!(legion_persistence::auth_mutations::revoke_session(
            &conn, &session
        )?);
    }
    let record = json!({"home":temp.path(),"workspace":workspace,"projectId":PROJECT,
        "baselineId":baseline,"productRevision":snapshot.revision,
        "uncoveredCapabilityIds":snapshot.coverage.iter().filter(|row|row.card_ids.is_empty()).map(|row|&row.capability_id).collect::<Vec<_>>(),
        "milestoneId":"first-two","milestoneTitle":"First usable slice",
        "cards":cards.iter().map(|card|json!({"cardId":card.summary.card_id,"revision":card.summary.revision,"title":card.summary.title,"stage":card.summary.stage})).collect::<Vec<_>>(),
        "expected":{"acceptedCapabilities":6,"linkedCapabilities":2,"uncoveredCapabilities":4,"milestoneCapabilities":2,"milestoneLinkedCapabilities":2,"verifiedCapabilities":0,"remainingUnverifiedCapabilities":6,"targetStatus":"incomplete"},
        "supportedActions":{"unlinkSecondCard":{"action":{"type":"linkCard","cardId":cards[1].summary.card_id,"capabilityIds":[]},"expectedLinked":1,"expectedUncovered":5,"acceptedCapabilities":6}},"fixtureSessionRevoked":true});
    if write_manifest(&record)? {
        let _ = temp.keep();
    }
    Ok(())
}

fn write_manifest(record: &Value) -> Result<bool, Box<dyn std::error::Error>> {
    let Some(manifest) = std::env::var_os("LEGIONCODE_TEST_PRODUCT_SCOPE_FIXTURE_MANIFEST") else {
        return Ok(false);
    };
    let path = Path::new(&manifest);
    if !path.is_absolute() || path.exists() {
        return Err("Expected a new absolute Product scope fixture manifest".into());
    }
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    serde_json::to_writer_pretty(&mut file, record)?;
    file.write_all(b"\n")?;
    file.sync_all()?;
    eprintln!(
        "PRODUCT_SCOPE_CLIENT_FIXTURE retained six accepted capabilities, two linked idle cards and exact milestone; no execution or verification claimed; fixture session revoked"
    );
    Ok(true)
}
