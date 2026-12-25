//! Committing accepted work moves its base commit, not the content a person accepted.
use super::{TestResult, acceptance_support::accept_current_source, git, setup_m2_board};
use legion_contracts::workflow_board::WorkflowCardDetail;
use serde_json::json;
use std::{fs, path::Path};

#[tokio::test]
async fn committing_exactly_the_accepted_content_keeps_the_acceptance() -> TestResult {
    let (_temp, orch, board, root) = setup_m2_board()?;
    let path = Path::new(&root);
    let commit_source = |args: &[&str]| {
        git(&root, &["add", "-A", "--", ":(exclude).legion"])?;
        git(&root, &[&["commit"], args].concat())
    };
    fs::write(path.join("removed.txt"), "original\n")?;
    commit_source(&["-m", "base"])?;
    fs::write(path.join("README.md"), "# Accepted\n")?;
    fs::write(path.join("added.txt"), "accepted\n")?;
    fs::remove_file(path.join("removed.txt"))?;
    let card_id = Box::pin(accept_current_source(&orch, &board))
        .await?
        .card_id;
    let card = || -> Result<WorkflowCardDetail, Box<dyn std::error::Error>> {
        Ok(board.get_card_detail(&serde_json::from_value(json!({"cardId": card_id}))?)?)
    };
    let status = || -> Result<String, Box<dyn std::error::Error>> {
        let receipt = card()?.delivery_receipt.ok_or("delivery receipt")?;
        Ok(serde_json::to_value(receipt)?["status"].to_string())
    };
    let accepted = card()?;
    assert_eq!(status()?, "\"shipped\"");

    commit_source(&["-m", "accepted work"])?;
    assert_eq!(status()?, "\"shipped\"");
    assert_eq!(
        serde_json::to_value(card()?)?,
        serde_json::to_value(&accepted)?
    );
    let diff = board.get_card_diff(&serde_json::from_value(json!({"cardId": card_id}))?)?;
    let readiness = accepted.ship_readiness.ok_or("ship readiness")?;
    assert_eq!(
        diff.product_snapshot_digest,
        readiness.product_snapshot_digest
    );
    board
        .get_review_remediation(&serde_json::from_value(
            json!({"projectId": super::PROJECT, "cardId": card_id}),
        )?)
        .await?;
    assert_eq!(status()?, "\"shipped\"");

    commit_source(&["--amend", "-m", "reworded"])?;
    assert_eq!(status()?, "\"shipped\"");
    fs::write(path.join("README.md"), "# Edited after the commit\n")?;
    assert_eq!(status()?, "\"stale\"");
    Ok(())
}
