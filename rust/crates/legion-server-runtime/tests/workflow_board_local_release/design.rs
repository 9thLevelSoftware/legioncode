use legion_contracts::ids::ProjectId;
use legion_contracts::workflow_board::design::{ProductDesignCommandInput, ProductDesignSnapshot};
use legion_server_runtime::ProjectWorkflowBoardService;
use serde_json::{Value, json};

use super::{ACTOR, PROJECT};

pub(super) fn accept_design(
    board: &ProjectWorkflowBoardService,
    session: &str,
    baseline: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    accept_design_content(board, session, baseline, None)
}

pub(super) fn accept_decided_design(
    board: &ProjectWorkflowBoardService,
    session: &str,
    baseline: &str,
    decision: &Value,
) -> Result<(), Box<dyn std::error::Error>> {
    accept_design_content(board, session, baseline, Some(decision))
}

fn accept_design_content(
    board: &ProjectWorkflowBoardService,
    session: &str,
    baseline: &str,
    decision: Option<&Value>,
) -> Result<(), Box<dyn std::error::Error>> {
    let product = board.get_product_target(&ProjectId::new(PROJECT)?)?;
    let requirement_ids: Vec<String> = product
        .accepted
        .ok_or("accepted local Product")?
        .target
        .requirements
        .into_iter()
        .map(|requirement| requirement.id)
        .collect();
    let apply =
        |id: &str, action: Value| -> Result<ProductDesignSnapshot, Box<dyn std::error::Error>> {
            let revision = board.get_design(&ProjectId::new(PROJECT)?)?.revision;
            let input: ProductDesignCommandInput = serde_json::from_value(json!({
                "projectId":PROJECT,"commandId":id,"expectedRevision":revision,
                "expectedBaselineId":baseline,"action":action,
            }))?;
            Ok(board.apply_design_command(ACTOR, session, &input)?)
        };
    let areas: Vec<_> = [
        ("product", "The local operator must execute the exact committed payload and observe its readiness marker."),
        ("ux", "The command-line entrypoint reports its readiness marker through stdout; failures remain visible through process status."),
        ("domain", "The package identifies its schema, entrypoint and payload content; content identity is separate from an operator assertion."),
        ("architecture", "Build, local validation and installation use the same identified package while native workflow state owns acceptance."),
        ("interfaces", "The package file and Node entrypoint form the local boundary; artifact, source and destination identities bind release observations."),
        ("quality", "A source-bound native check executes the entrypoint, and installed-byte comparison must reject a different payload."),
        ("operations", "Installation is confined to an isolated temporary destination, retains recovery context and makes no external deployment claim."),
    ].into_iter().map(|(area,rationale)|json!({
        "area":area,"disposition":"required","rationale":rationale,
        "sourceRefs":["intent:payload"],"artifactIds":["local-package-system"],
    })).collect();
    let decision_context = decision.map_or_else(String::new, |value| {
        format!(" Contextual decision: {value}")
    });
    let saved = apply(
        "local-design-save",
        json!({"type":"saveDraft","content":{
            "title":"Controlled local package lifecycle","areas":areas,
            "artifacts":[{"id":"local-package-system","title":"Exact local package and native acceptance","kind":"document",
                "content":"A local operator obtains a package built from a committed Node entrypoint. The native change workflow approves the specification and implementation plan, checks task scope, records an independent Review and executes a source-bound check. A separate release candidate binds the accepted change receipt to exact package, source and destination identities. Local validation unpacks and executes that package; authorized installation compares installed bytes and executes the installed entrypoint. A payload mismatch refuses the delivery claim. Runtime observations provide evidence separately from this human-authored design, and no external or production deployment is represented.".to_owned() + &decision_context,
                "requirementIds":requirement_ids,"sourceRefs":["intent:payload"]}]
        }}),
    )?;
    let draft = saved.draft.ok_or("local Design draft")?;
    apply(
        "local-design-submit",
        json!({"type":"submitDraft","designId":draft.design_id}),
    )?;
    apply(
        "local-design-review",
        json!({"type":"recordReview","designId":draft.design_id,"digest":draft.digest,"review":{
            "scope":"The seven local package design areas and accepted local requirements",
            "procedure":"Compare the authored package, identity, check, Review, installation and recovery boundaries with the accepted Product requirement",
            "findings":[],
            "limitations":"Controlled test-authored design reviewed explicitly by the fixture operator, not generated model output or runtime proof. Execution and installed-artifact evidence are recorded separately."
        }}),
    )?;
    let accepted = apply(
        "local-design-accept",
        json!({"type":"acceptDesign","designId":draft.design_id,"digest":draft.digest}),
    )?;
    if accepted
        .accepted
        .as_ref()
        .is_none_or(|value| value.design_id != draft.design_id)
    {
        return Err("local Design acceptance did not retain the exact reviewed revision".into());
    }
    Ok(())
}
