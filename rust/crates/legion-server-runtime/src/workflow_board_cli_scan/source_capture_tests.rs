use super::*;

#[test]
fn repeated_cli_source_captures_must_agree() -> Result<(), WorkflowBoardRequestError> {
    let path = ".legion-cli/specs/request/SPEC.md".to_owned();
    let mut consistent = [
        (path.clone(), b"approved source".to_vec()),
        (".legion-cli/config.yaml".into(), b"config".to_vec()),
        (path.clone(), b"approved source".to_vec()),
    ];
    let first = compute_source_digest(&mut consistent)?;
    assert_eq!(first, sha256_prefixed(b".legion-cli/config.yaml\0config\xff.legion-cli/specs/request/SPEC.md\0approved source\xff.legion-cli/specs/request/SPEC.md\0approved source\xff"));
    consistent.reverse();
    assert_eq!(compute_source_digest(&mut consistent)?, first);

    let mut different = [
        (path.clone(), b"approved source".to_vec()),
        (".legion-cli/config.yaml".into(), b"config".to_vec()),
        (path.clone(), b"concurrent edit".to_vec()),
    ];
    let conflict = compute_source_digest(&mut different)
        .expect_err("the same path cannot bind conflicting captured bytes");
    assert_eq!(
        conflict.code,
        WorkflowBoardRequestErrorCode::ContractConflict
    );
    assert!(conflict.message.contains(&path));
    Ok(())
}
