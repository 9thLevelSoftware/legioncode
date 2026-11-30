#![forbid(unsafe_code)]
#[path = "workflow_board_m2_support/mod.rs"]
mod support;

use legion_contracts::ids::ProjectId;
use legion_contracts::workflow_board::design::{
    ProductDesignCommandInput, ProductDesignInspectSourcesInput,
};
use legion_server_runtime::ProjectWorkflowBoardService;
use legion_workflows::sha256_prefixed;
use serde_json::{Value, json};
use std::fs;
use support::{TestResult, setup_m2_board};

const PROJECT: &str = "proj-board-1";
const ACTOR: &str = "design-source-reviewer";

#[test]
fn design_review_and_acceptance_recheck_source_basis_but_accepted_implementation_can_evolve()
-> TestResult {
    let (_tmp, orch, board, root) = setup_m2_board()?;
    let session = {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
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
    let baseline = accept_target(&board, &session)?;
    let path = std::path::Path::new(&root).join("README.md");
    let original = fs::read(&path)?;
    let digest = sha256_prefixed(&original);
    let save = request(
        &board,
        &baseline,
        "source-save",
        json!({"type":"saveDraft","content":design_content(&digest)}),
    )?;
    let saved = board
        .apply_design_command(ACTOR, &session, &save)?
        .draft
        .ok_or("draft")?;
    let submit = request(
        &board,
        &baseline,
        "source-submit",
        json!({"type":"submitDraft","designId":saved.design_id}),
    )?;
    board.apply_design_command(ACTOR, &session, &submit)?;
    fs::write(&path, "changed before review\n")?;
    let review = request(
        &board,
        &baseline,
        "source-review",
        review_action(&saved.design_id, &saved.digest),
    )?;
    let error = board
        .apply_design_command(ACTOR, &session, &review)
        .expect_err("review cannot certify changed source inputs");
    assert!(error.to_string().contains("README.md"), "{error}");
    fs::write(&path, &original)?;
    board.apply_design_command(ACTOR, &session, &review)?;
    fs::remove_file(&path)?;
    let accept = request(
        &board,
        &baseline,
        "source-accept",
        json!({"type":"acceptDesign","designId":saved.design_id,"digest":saved.digest}),
    )?;
    assert!(
        board
            .apply_design_command(ACTOR, &session, &accept)
            .is_err(),
        "missing reviewed inputs cannot be accepted"
    );
    fs::write(&path, &original)?;
    let accepted = board.apply_design_command(ACTOR, &session, &accept)?;
    fs::write(
        &path,
        "implementation evolves after the accepted source review\n",
    )?;
    let current = board
        .get_design(&ProjectId::new(PROJECT)?)?
        .accepted
        .ok_or("accepted")?;
    assert!(current.baseline_current);
    assert_eq!(current.structural_issues, Vec::<String>::new());
    assert_eq!(current.content.artifacts[0].source_inputs[0].digest, digest);
    assert_eq!(
        board.apply_design_command(ACTOR, &session, &accept)?,
        accepted,
        "accepted command replay must not rescan mutable implementation"
    );
    let bundle = board
        .export_product_intent(&ProjectId::new(PROJECT)?)?
        .ok_or("portable basis")?;
    let destination = legion_persistence::SqliteStore::open_in_memory()?;
    legion_persistence::product_target_repo::restore_product_intent(
        destination.connection(),
        "different-destination",
        &bundle,
    )?;
    let restored = legion_persistence::product_design_repo::get_design(
        destination.connection(),
        "different-destination",
    )?
    .accepted
    .ok_or("restored design")?;
    assert_eq!(
        restored, current,
        "passive history retains the exact accepted source basis without scanning destination files"
    );
    Ok(())
}

#[test]
fn source_preview_is_digest_only_and_refuses_unsafe_or_unbounded_inputs() -> TestResult {
    let (_tmp, _orch, board, root) = setup_m2_board()?;
    let inspect = |paths: Vec<String>| {
        board.inspect_design_sources(&ProductDesignInspectSourcesInput {
            project_id: ProjectId::new(PROJECT).expect("project"),
            card_id: None,
            paths,
        })
    };
    let result = inspect(vec!["README.md".into()])?;
    assert_eq!(
        result.sources[0].digest,
        sha256_prefixed(&fs::read(std::path::Path::new(&root).join("README.md"))?)
    );
    assert_eq!(result.sources[0].path, "README.md");
    let output = serde_json::to_value(result)?;
    assert!(output["sources"][0].get("content").is_none());
    assert!(
        output["limitations"]
            .as_array()
            .is_some_and(|notes| !notes.is_empty())
    );
    for paths in [
        vec![],
        vec!["README.md".into(); 2],
        vec!["../README.md".into()],
        vec![".git/config".into()],
        vec!["missing.md".into()],
        vec![" README.md".into()],
        (0..21).map(|index| format!("file-{index}")).collect(),
    ] {
        assert!(inspect(paths.clone()).is_err(), "must reject {paths:?}");
    }
    fs::write(
        std::path::Path::new(&root).join("invalid.txt"),
        [0xff, 0xfe],
    )?;
    assert!(inspect(vec!["invalid.txt".into()]).is_err());
    fs::write(
        std::path::Path::new(&root).join("oversized.txt"),
        vec![b'a'; 1024 * 1024 + 1],
    )?;
    assert!(inspect(vec!["oversized.txt".into()]).is_err());
    for index in 0..3 {
        fs::write(
            std::path::Path::new(&root).join(format!("part-{index}.txt")),
            vec![b'a'; 800 * 1024],
        )?;
    }
    assert!(inspect((0..3).map(|index| format!("part-{index}.txt")).collect()).is_err());
    assert!(
        board
            .inspect_design_sources(&ProductDesignInspectSourcesInput {
                project_id: ProjectId::new("unknown-project")?,
                card_id: None,
                paths: vec!["README.md".into()]
            })
            .is_err()
    );
    Ok(())
}

#[test]
fn card_source_preview_uses_its_prepared_checkout_and_refuses_foreign_cards() -> TestResult {
    let (temp, orch, board, _root) = setup_m2_board()?;
    let created = board.create_card(&serde_json::from_value(json!({
        "projectId": PROJECT, "title": "Preparation source", "modelSelection": support::replay_model()
    }))?)?;
    let card = created.summary.card_id;
    let prepared = temp.path().join("preparation-checkout");
    fs::create_dir(&prepared)?;
    let bytes = b"requirements from the selected checkout\n";
    fs::write(prepared.join("README.md"), bytes)?;
    {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        conn.execute(
            "UPDATE workflow_board_cards SET worktree_path=?1 WHERE card_id=?2",
            rusqlite::params![prepared.to_str().ok_or("prepared path")?, card.as_str()],
        )?;
    }
    let inspect = |card_id: &str| -> TestResult {
        let request = serde_json::from_value(json!({
            "projectId": PROJECT, "cardId": card_id, "paths":["README.md"]
        }))?;
        let result = serde_json::to_value(board.inspect_design_sources(&request)?)?;
        assert_eq!(result["cardId"], card_id);
        assert_eq!(result["sources"][0]["digest"], sha256_prefixed(bytes));
        Ok(())
    };
    inspect(card.as_str())?;
    {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        conn.execute(
            "UPDATE workflow_board_cards SET project_id='proj-elsewhere' WHERE card_id=?1",
            [card.as_str()],
        )?;
    }
    assert!(inspect(card.as_str()).is_err());
    Ok(())
}

#[test]
fn source_authoring_rejects_rebound_or_malformed_claims_without_persisting_a_draft() -> TestResult {
    let (_tmp, orch, board, root) = setup_m2_board()?;
    let session = {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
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
    let baseline = accept_target(&board, &session)?;
    let valid = sha256_prefixed(&fs::read(std::path::Path::new(&root).join("README.md"))?);
    let original = json!({"path":"README.md","digest":valid});
    for (index, inputs) in [
        json!([{"path":"README.md","digest":format!("sha256:{}", "0".repeat(64))}]),
        json!([{"path":"README.md","digest":"SHA256:not-an-exact-hash"}]),
        json!([{"path":"../README.md","digest":valid}]),
        json!([original.clone(), original]),
    ]
    .into_iter()
    .enumerate()
    {
        let mut content = design_content(&valid);
        content["artifacts"][0]["sourceInputs"] = inputs;
        let input = request(
            &board,
            &baseline,
            &format!("invalid-source-{index}"),
            json!({"type":"saveDraft","content":content}),
        )?;
        assert!(board.apply_design_command(ACTOR, &session, &input).is_err());
        let snapshot = board.get_design(&ProjectId::new(PROJECT)?)?;
        assert_eq!(snapshot.revision, 0);
        assert!(snapshot.draft.is_none());
    }
    Ok(())
}

fn request(
    board: &ProjectWorkflowBoardService,
    baseline: &str,
    id: &str,
    action: Value,
) -> Result<ProductDesignCommandInput, Box<dyn std::error::Error>> {
    let mut input = json!({"projectId":PROJECT,"commandId":id,"expectedRevision":board.get_design(&ProjectId::new(PROJECT)?)?.revision,"expectedBaselineId":baseline});
    input["action"] = action;
    Ok(serde_json::from_value(input)?)
}

fn design_content(digest: &str) -> Value {
    let areas:Vec<_>=["product","ux","domain","architecture","interfaces","quality","operations"].into_iter().map(|area|json!({"area":area,"disposition":"required","rationale":"Review the declared current source boundary","sourceRefs":["Human-authored design rationale"],"artifactIds":["design"]})).collect();
    json!({"title":"Source-bound design","areas":areas,"artifacts":[{"id":"design","title":"Design","kind":"document","content":"Preserve the accepted behavior while explicitly reviewing workspace source assumptions.","requirementIds":["requirement"],"sourceRefs":["Rationale is separate from observed source bytes"],"sourceInputs":[{"path":"README.md","digest":digest}]}]})
}

fn review_action(id: &str, digest: &str) -> Value {
    json!({"type":"recordReview","designId":id,"digest":digest,"review":{"scope":"Current source basis and accepted requirement","procedure":"Inspect exact native source hashes and assess the design against accepted intent","findings":[],"limitations":"Source snapshot only, not runtime proof or a requirement to freeze subsequent implementation"}})
}

fn accept_target(
    board: &ProjectWorkflowBoardService,
    session: &str,
) -> Result<String, Box<dyn std::error::Error>> {
    let apply = |id: &str, revision, action| {
        board.apply_product_target_command(ACTOR,session,serde_json::from_value(json!({"projectId":PROJECT,"commandId":id,"expectedRevision":revision,"expectedBaselineId":null,"action":action})).expect("valid fixture command"))
    };
    let draft=apply("basis-product-save",0,json!({"type":"saveDraft","target":{"title":"Source basis","purpose":"Review bounded design inputs","users":["Reviewer"],"outcomes":["Design review has an exact basis"],"constraints":[],"exclusions":[],"finishConditions":["Relevant inputs reviewed"],"capabilities":[{"id":"capability","title":"Design","outcome":"Review exact inputs"}],"journeys":[],"requirements":[{"id":"requirement","capabilityId":"capability","statement":"Source review is explicit","expectedObservation":"Inspect exact source identity"}]}}))?.draft.ok_or("draft")?;
    apply(
        "basis-product-submit",
        1,
        json!({"type":"submitDraft","baselineId":draft.baseline_id}),
    )?;
    apply(
        "basis-product-accept",
        2,
        json!({"type":"acceptBaseline","baselineId":draft.baseline_id,"digest":draft.digest}),
    )?;
    Ok(draft.baseline_id)
}
