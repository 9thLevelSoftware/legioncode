use super::*;
use std::fs;

#[test]
fn claimed_cli_capture_rechecks_source_bytes_before_commit()
-> Result<(), Box<dyn std::error::Error>> {
    let root = tempfile::tempdir()?;
    let cli = root.path().join(".legion-cli");
    let spec = cli.join("specs/request/SPEC.md");
    fs::create_dir_all(spec.parent().ok_or("spec parent")?)?;
    fs::write(
        &spec,
        "---\nid: request\ntitle: Initial request\n---\nInitial intent.\n",
    )?;
    let claim = CliSourceClaim::acquire(&cli)?;
    let capture = scan_cli_project(root.path(), None, Some("request"), Some(&claim))?;
    verify_claimed_capture(root.path(), &capture, &claim)?;

    fs::write(
        &spec,
        "---\nid: request\ntitle: Revised request\n---\nChanged intent.\n",
    )?;
    let refusal = verify_claimed_capture(root.path(), &capture, &claim).expect_err(
        "holding the claim does not establish that the captured files stayed unchanged",
    );
    assert_eq!(
        refusal.code,
        WorkflowBoardRequestErrorCode::ContractConflict
    );
    assert!(
        refusal.message.contains("changed before takeover"),
        "{refusal}"
    );
    claim.verify()?;
    Ok(())
}
