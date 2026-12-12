use super::*;

#[test]
fn check_source_capture_enforces_byte_budget_and_refuses_linked_sources()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let root = directory.path();
    fs::write(root.join("source"), b"source")?;
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("outside-target", root.join("linked-input"))?;
        let error =
            capture_check_source_inputs(root).expect_err("linked source must remain unsupported");
        assert_eq!(
            error.code,
            WorkflowBoardRequestErrorCode::InputCaptureIncomplete
        );
        assert!(error.message.contains("linked source inputs"));
    }
    let other = tempfile::tempdir()?;
    fs::File::create(other.path().join("oversized"))?.set_len(MAX_CHECK_INPUT_BYTES + 1)?;
    let error =
        capture_check_source_inputs(other.path()).expect_err("oversized source must be incomplete");
    assert_eq!(
        error.code,
        WorkflowBoardRequestErrorCode::InputCaptureIncomplete
    );
    assert!(error.message.contains("byte budget"));
    Ok(())
}
