use legion_contracts::workflow_board::{
    WorkflowBoardCliAdoptionDraft as Draft, WorkflowBoardCliMethodCompletionReview as Review,
    WorkflowBoardCliMethodCompletionStatus as Status, WorkflowBoardRequestError as Error,
    WorkflowCardDetail,
};
use legion_persistence::workflow_board_repo::{
    cli_adoption_method_completion as completion, method_catalog,
};
use rusqlite::Connection;
pub(super) fn read(
    conn: &Connection,
    detail: &WorkflowCardDetail,
    draft: &Draft,
    source_ready: bool,
) -> Result<Option<Review>, Error> {
    let head = completion::head(conn, detail.summary.card_id.as_str());
    if !source_ready && head.as_ref().is_ok_and(Option::is_none) {
        return Ok(None);
    }
    let mut review = Review {
        status: Status::Pending,
        expected_revision: detail.summary.revision,
        plan_digest: detail.plan.as_ref().and_then(|p| p.plan_digest.clone()),
        manifest_digest: draft.plan_obligations.as_ref().map(|m| m.digest.clone()),
        catalog_digest: None,
        historical_digest: draft
            .historical_method_choices
            .as_ref()
            .map(|h| h.digest.clone()),
        predecessor_receipt_id: None,
        receipt: None,
        blocker: None,
    };
    let head = match head {
        Ok(h) => h,
        Err(e) => {
            review.status = Status::Blocked;
            review.blocker = Some(e.to_string().chars().take(512).collect());
            return Ok(Some(review));
        }
    };
    if let Some(head) = head {
        review.predecessor_receipt_id = Some(head.input.receipt_id.clone());
        review.receipt = Some(crate::workflow_board_cli_method_completion::public_result(
            &detail.summary.project_id,
            head,
        )?);
    }
    let planning = legion_persistence::workflow_board_repo::get_card_planning_detail(
        conn,
        detail.summary.card_id.as_str(),
    )
    .map_err(crate::workflow_board_types::map_repo_err)?;
    let authored = method_catalog::declared_plan(planning.card_detail.card.plan_json.as_deref())
        .map_err(crate::workflow_board_types::map_repo_err)?;
    let Some(plan) = authored.as_ref().filter(|p| {
        p.acceptance_method_catalog
            .as_ref()
            .is_some_and(|c| !c.is_empty())
    }) else {
        return Ok(Some(review));
    };
    if let Some(catalog) = &plan.acceptance_method_catalog {
        review.catalog_digest = Some(
            method_catalog::digest(catalog).map_err(crate::workflow_board_types::map_repo_err)?,
        );
    }
    let Some(manifest) = draft.plan_obligations.as_ref() else {
        return Ok(Some(review));
    };
    let card = detail.summary.card_id.as_str();
    if let Err(error) = completion::candidate_bindings(conn, card, draft, manifest, plan) {
        review.status = Status::Blocked;
        review.blocker = Some(error.to_string().chars().take(512).collect());
        return Ok(Some(review));
    }
    match completion::require_current(conn, card, manifest, plan) {
        Ok(_) => review.status = Status::Confirmed,
        Err(error) => {
            review.status = if review.predecessor_receipt_id.is_some() {
                Status::Stale
            } else {
                Status::Confirmable
            };
            review.blocker = review
                .predecessor_receipt_id
                .as_ref()
                .map(|_| error.to_string().chars().take(512).collect());
        }
    }
    Ok(Some(review))
}
