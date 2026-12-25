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

#[tokio::test]
async fn an_accepted_checkout_with_converted_line_endings_proves_its_commit() -> TestResult {
    for (autocrlf, on_disk, proofs) in [
        ("true", "# Board Repo\r\n", 1),
        ("false", "# Board Repo\n", 1),
        // Accepted as it is on disk, which is not what the commit holds.
        ("true", "# Hidden edit\r\n", 0),
    ] {
        let (_temp, orch, board, root) = setup_m2_board()?;
        let readme = Path::new(&root).join("README.md");
        git(&root, &["config", "core.autocrlf", autocrlf])?;
        fs::remove_file(&readme)?;
        git(&root, &["checkout", "--", "README.md"])?;
        if fs::read_to_string(&readme)? != on_disk {
            git(&root, &["update-index", "--assume-unchanged", "README.md"])?;
            fs::write(&readme, on_disk)?;
        }
        let accepted = Box::pin(accept_current_source(&orch, &board)).await?;
        let recorded: i64 = orch.sink().db().lock().map_err(|_| "db")?.query_row(
            "SELECT COUNT(*) FROM workflow_board_delivery_commit_proofs WHERE receipt_id=?1",
            [&accepted.delivery_receipt.id],
            |row| row.get(0),
        )?;
        assert_eq!(recorded, proofs, "autocrlf={autocrlf} {on_disk:?}");
        assert_eq!(fs::read_to_string(&readme)?, on_disk);
    }
    Ok(())
}
