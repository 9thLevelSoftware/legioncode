use super::{TestResult, WsTestClient, call_unary};
use serde_json::{Value, json};
use std::{fs, path::Path};

pub(super) fn write(root: &Path) -> TestResult {
    let workflow = root.join(".legion-cli/workflow");
    let history = workflow.join("assistance-history");
    fs::create_dir_all(&history)?;
    let current = json!({"schemaVersion":"legion-cli-assistance/v1","sessionId":"active-source-session","specId":"spec-supported","guidance":"direct","paused":true,"cursor":{"stage":"explore","questionId":"D2","round":7},"decisionIds":["D2","UNKNOWN-HISTORICAL"],"comparisonIds":["C1","OLD-COMPARE"]});
    fs::write(
        workflow.join("assistance.yaml"),
        serde_json::to_vec_pretty(&current)?,
    )?;
    let mut unallocated = current.clone();
    unallocated["specId"] = Value::Null;
    unallocated["guidance"] = json!("balanced");
    fs::write(
        history.join("pre-allocation.yaml"),
        serde_json::to_vec(&unallocated)?,
    )?;
    let other = root.join(".legion-cli/specs/spec-other");
    fs::create_dir_all(&other)?;
    let spec = fs::read_to_string(root.join(".legion-cli/specs/spec-supported/SPEC.md"))?;
    fs::write(
        other.join("SPEC.md"),
        spec.replace("spec-supported", "spec-other"),
    )?;
    let mut previous = current;
    previous["specId"] = json!("spec-other");
    previous["guidance"] = json!("guided");
    fs::write(
        history.join("previous.yaml"),
        serde_json::to_vec(&previous)?,
    )?;
    previous["futureField"] = json!("Unmapped other-Spec guidance context");
    fs::write(
        history.join("other-unsupported.yaml"),
        serde_json::to_vec(&previous)?,
    )?;
    Ok(())
}

pub(super) fn assert_preview(preview: &Value) -> TestResult {
    let history = &preview["assistanceHistory"];
    assert_eq!(history["historicalOnly"], true);
    assert_eq!(history["restoredAuthority"], "none");
    assert_eq!(history["compatibilityBlockers"], json!([]));
    let records = history["records"].as_array().ok_or("assistance history")?;
    assert_eq!(records.len(), 4);
    let active = records
        .iter()
        .find(|r| {
            r["sourcePath"]
                .as_str()
                .is_some_and(|p| p.ends_with("/assistance.yaml"))
        })
        .ok_or("active assistance")?;
    assert_eq!(active["association"], "selectedSpec");
    assert_eq!(active["nativeGuidanceProposal"], "direct");
    assert_eq!(active["session"]["paused"], true);
    assert_eq!(
        active["session"]["cursor"],
        json!({"stage":"explore","questionId":"D2","round":7})
    );
    assert_eq!(
        active["session"]["decisionIds"],
        json!(["D2", "UNKNOWN-HISTORICAL"])
    );
    assert_eq!(
        active["session"]["comparisonIds"],
        json!(["C1", "OLD-COMPARE"])
    );
    assert!(
        active["sourceText"]
            .as_str()
            .is_some_and(|text| text.contains("active-source-session"))
    );
    assert!(
        records
            .iter()
            .any(|r| r["association"] == "otherSpec" && r["nativeGuidanceProposal"].is_null())
    );
    assert!(records.iter().any(|r| r["association"] == "unallocated"));
    Ok(())
}

pub(super) fn assert_adopted(adopted: &Value, preview: &Value) -> TestResult {
    let history = &adopted["card"]["cliImport"]["assistanceHistory"];
    assert_eq!(history, &preview["assistanceHistory"]);
    assert_eq!(history["historicalOnly"], true);
    assert_eq!(
        history["records"]
            .as_array()
            .ok_or("saved assistance")?
            .len(),
        4
    );
    assert_ne!(adopted["card"]["status"], "paused");
    Ok(())
}

pub(super) async fn reject_incomplete(human: &mut WsTestClient, root: &Path) -> TestResult {
    let path = root.join(".legion-cli/workflow/assistance.yaml");
    let original = fs::read(&path)?;
    for scenario in 0..3 {
        let mut source: Value = serde_json::from_slice(&original)?;
        match scenario {
            0 => source["cursor"]["futureMeaning"] = json!(true),
            1 => source["specId"] = json!("unknown-owner-spec"),
            _ => source["oversized"] = json!("x".repeat(33 * 1024)),
        }
        fs::write(&path, serde_json::to_vec(&source)?)?;
        let preview = call_unary(
            human,
            "assistance-incomplete-preview",
            "workflowBoard.previewCliImport",
            json!({"projectId":"proj-product","specId":"spec-supported"}),
        )
        .await?;
        assert_eq!(preview["adoptionCompatibility"]["verdict"], "unsupported");
        assert_ne!(
            preview["assistanceHistory"]["compatibilityBlockers"]
                .as_array()
                .ok_or("source blockers")?
                .len(),
            0
        );
        assert!(call_unary(human,"assistance-incomplete-adopt","workflowBoard.adoptAssessedCliDraft",json!({"draft":{"source":{"projectId":"proj-product","specId":"spec-supported","expectedSourceDigest":preview["sourceDigest"]},"preparationProposal":super::assistance::proposal(&preview)?},"expectedCompatibilityDigest":preview["adoptionCompatibility"]["compatibilityDigest"]})).await.is_err());
    }
    fs::write(path, original)?;
    Ok(())
}

pub(super) fn proposal(preview: &Value) -> Result<Value, Box<dyn std::error::Error>> {
    let value = preview["specManifest"]
        .as_array()
        .and_then(|entries| {
            entries
                .iter()
                .find(|entry| entry["specId"] == "spec-supported")
        })
        .map(|entry| entry["preparationReview"]["nativePreparationProposal"].clone())
        .filter(|value| !value.is_null())
        .ok_or("Selected source preparation proposal unavailable")?;
    Ok(value)
}
