use legion_server_runtime::{
    workflow_board_component_assurance::SETTINGS_SHA256, workflow_board_component_catalog::load,
};
use serde_json::json;

#[test]
fn catalog_is_explicit_strict_bounded_and_pins_exact_entry_bytes()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("catalog.json");
    let entry = json!({"id":"json-contract","hostPath":dir.path().join("host"),
        "componentPath":dir.path().join("component"),"componentSha256":"a".repeat(64),
        "identity":{"hostSha256":"b".repeat(64),"hostBytes":12,"version":"1",
            "abi":"legion-validator/v1","target":"x86_64-pc-windows-msvc",
            "settingsDigest":SETTINGS_SHA256,"guard":"windows-job-committed","guardVerified":true}});
    let mut document = json!({"schemaVersion":"legion-component-assets/v1","entries":[entry]});
    assert!(load(None)?.is_none());
    assert!(load(Some(&path)).is_err());
    assert!(load(Some(std::path::Path::new("catalog.json"))).is_err());
    std::fs::write(&path, serde_json::to_vec(&document)?)?;
    let catalog = load(Some(&path))?.ok_or("catalog missing")?;
    let original = catalog.get("json-contract").ok_or("entry missing")?;
    let digest = original.digest.clone();
    assert_eq!(original.assets.host_path, dir.path().join("host"));
    assert!(catalog.get("foreign").is_none());
    std::fs::write(&path, serde_json::to_string_pretty(&document)?)?;
    assert_eq!(
        load(Some(&path))?
            .ok_or("catalog")?
            .get("json-contract")
            .ok_or("entry")?
            .digest,
        digest
    );
    document["entries"][0]["identity"]["version"] = json!("2");
    std::fs::write(&path, serde_json::to_vec(&document)?)?;
    assert_ne!(
        load(Some(&path))?
            .ok_or("catalog")?
            .get("json-contract")
            .ok_or("entry")?
            .digest,
        digest
    );
    assert_eq!(original.digest, digest);
    for bad in [
        json!({"schemaVersion":"unknown","entries":[]}),
        json!({"schemaVersion":"legion-component-assets/v1","entries":[],"extra":true}),
        json!({"schemaVersion":"legion-component-assets/v1","entries":vec![document["entries"][0].clone();33]}),
        json!({"schemaVersion":"legion-component-assets/v1","entries":[document["entries"][0],document["entries"][0]]}),
    ] {
        std::fs::write(&path, serde_json::to_vec(&bad)?)?;
        assert!(load(Some(&path)).is_err());
    }
    document["entries"][0]["hostPath"] = json!("project-host");
    std::fs::write(&path, serde_json::to_vec(&document)?)?;
    assert!(load(Some(&path)).is_err());
    std::fs::write(&path, vec![b' '; 65537])?;
    assert!(load(Some(&path)).is_err());
    assert!(load(Some(dir.path())).is_err());
    Ok(())
}
