use super::*;
use serde_json::json;

#[test]
fn forbidden_knowledge_is_never_captured_through_a_consumer_alias()
-> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    fs::write(root.join("credentials.json"), "SYNTHETIC NEVER CAPTURE")?;
    fs::write(root.join("CREDENTIALS.JSON"), "SYNTHETIC NEVER CAPTURE")?;
    let hash = sha256_prefixed(b"SYNTHETIC NEVER CAPTURE")
        .trim_start_matches("sha256:")
        .to_owned();
    let artifact = ".legion-cli/specs/spec/preparation/context.md";
    fs::create_dir_all(root.join(artifact).parent().ok_or("parent")?)?;
    fs::write(root.join(artifact), "context")?;
    let mut review: Review = serde_json::from_value(
        json!({"schemaVersion":"legion-cli-workflow-preparation/v1","assessment":{"schemaVersion":"legion-cli-workflow-assessment/v1","policyVersion":2,"specId":"spec","inputFingerprint":"0".repeat(64),"stageDecisions":[],"unresolvedDecisions":[]},"specArtifacts":[{"stage":"context","path":artifact,"digest":sha256_prefixed(b"context").trim_start_matches("sha256:"),"inputs":[{"path":"CREDENTIALS.JSON","digest":hash}],"fields":{}}],"planArtifacts":[],"sourceDocument":{"knowledge":[{"path":"credentials.json","digest":hash}]}}),
    )?;
    let mut parts = vec![];
    let diagnostics =
        inspect_preparation(root, ".legion-cli", "preparation.yaml", &review, &mut parts)
            .ok_or("blocked")?;
    assert!(diagnostics.contains("unsafe_input"));
    assert!(!parts.iter().any(
        |(path, bytes)| path.eq_ignore_ascii_case("credentials.json")
            || bytes == b"SYNTHETIC NEVER CAPTURE"
    ));
    review.source_document = json!({});
    let mut generic = vec![];
    inspect_preparation(
        root,
        ".legion-cli",
        "preparation.yaml",
        &review,
        &mut generic,
    );
    assert!(
        generic.iter().any(|(path, _)| path == "CREDENTIALS.JSON"),
        "ordinary artifact input behavior stays unchanged"
    );
    Ok(())
}

#[test]
fn knowledge_path_policy_matches_core_cli_denied_patterns() {
    use legion_contracts::workflow_board::is_valid_preparation_knowledge_path as allowed;
    for path in [
        "credentials.json",
        "docs/TOKENS.backup.yml",
        "src/client_secrets.prod.toml",
        "service-accounts.log",
        "state/terraform.tfstate.backup",
        "infra/local.tfvars.json",
        "keys/store.jks",
        ".pypirc",
        "config/kubeconfig",
        "id_rsa.pub",
        ".legion-cli/config.yaml",
        ".legion-cli/index/entry",
        ".legion-cli/workflow/proof.json",
        ".legion-cli/audit/raw-logs/x",
        "docs/.env.local",
        "src/node_modules/x",
        "~private.txt",
    ] {
        assert!(!allowed(path), "{path}");
    }
    for path in [
        "knowledge.md",
        "docs/tokenization.md",
        "src/service.rs",
        ".legion-cli/wiki/review.md",
    ] {
        assert!(allowed(path), "{path}");
    }
}
