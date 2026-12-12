use super::*;
use serde_json::json;
type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

fn decision(id: &str, blocking: bool) -> Value {
    json!({"id":id,"statement":"Choose a storage boundary","status":"proposed","planning":{"id":id,"name":"Storage boundary","question":"Which storage boundary preserves existing data?","kind":"design","blocking":blocking,"prerequisiteIds":[],"evidence":[{"kind":"user_report","statement":"Existing deployments retain local data","path":"vendor/store.ts","digest":"a".repeat(64)}],"options":[{"id":"local","label":"Local storage","consequence":"Preserve existing local data"}],"recommendedOptionId":"local"}})
}
fn fixture(selected: &[Value], canonical: &[Value]) -> Result<(tempfile::TempDir, String)> {
    let root = tempfile::tempdir()?;
    let path = ".legion-cli/specs/SPEC-1/SPEC.md";
    write(
        root.path(),
        path,
        &json!({"schemaVersion":"legion-cli-spec/v1","workflowPolicyVersion":2,"id":"SPEC-1","decisions":selected}),
    )?;
    write(
        root.path(),
        ".legion-cli/discuss/DISCUSS.md",
        &json!({"schemaVersion":"legion-cli-discuss/v1","decisions":canonical}),
    )?;
    Ok((root, path.into()))
}
fn write(root: &Path, path: &str, document: &Value) -> Result {
    let full = root.join(path);
    std::fs::create_dir_all(full.parent().ok_or("parent")?)?;
    std::fs::write(
        full,
        format!(
            "---\n{}\n---\nCanonical source-authored planning decisions.\n",
            serde_json::to_string(&document)?
        ),
    )?;
    Ok(())
}
fn codes(preview: &Preview) -> Vec<&str> {
    preview
        .diagnostics
        .iter()
        .map(|row| row.code.as_str())
        .collect()
}

#[test]
fn exact_source_format_preserves_decision_data_without_native_authority() -> Result {
    let first = decision("DEC-1", true);
    let mut second = decision("DEC-2", false);
    second["planning"]["prerequisiteIds"] = json!(["DEC-1"]);
    second["planning"]["resolution"] = json!({"disposition":"deferred","response":"Revisit after measuring local usage","resolvedAt":"2026-11-28T12:00:00Z"});
    second["status"] = json!("accepted");
    let rows = vec![first, second];
    let (root, path) = fixture(&rows.clone(), &rows.clone())?;
    let mut parts = vec![];
    let preview = inspect(
        root.path(),
        ".legion-cli",
        "SPEC-1",
        Some(&path),
        &mut parts,
    );
    assert!(preview.structurally_valid);
    assert_eq!(
        preview.authority,
        WorkflowBoardCliPlanningAuthority::UnverifiedSource
    );
    assert_eq!(preview.unresolved_blocking_ids, vec!["DEC-1"]);
    assert_eq!(
        serde_json::to_value(&preview.selected_decisions)?,
        json!(rows)
    );
    assert_eq!(preview.selected_decisions, preview.canonical_decisions);
    assert_eq!(parts.len(), 2);
    for source in &preview.sources {
        let bytes = &parts
            .iter()
            .find(|(path, _)| path == &source.path)
            .ok_or("source binding")?
            .1;
        assert_eq!(source.digest, legion_workflows::sha256_prefixed(bytes));
    }
    assert!(codes(&preview).contains(&"blocking_unresolved"));
    Ok(())
}

#[test]
fn malformed_dag_options_and_conflicting_sources_never_choose_authority() -> Result {
    for kind in [
        "missing",
        "cycle",
        "deferred",
        "option",
        "identity",
        "unknown_status",
        "equivocation",
        "evidence",
    ] {
        let mut row = decision("DEC-1", true);
        match kind {
            "missing" => row["planning"]["prerequisiteIds"] = json!(["DEC-MISSING"]),
            "cycle" => row["planning"]["prerequisiteIds"] = json!(["DEC-1"]),
            "deferred" => {
                row["planning"]["resolution"] =
                    json!({"disposition":"deferred","response":"Later","resolvedAt":"source-time"});
            }
            "option" => row["planning"]["recommendedOptionId"] = json!("unknown"),
            "identity" => row["planning"]["id"] = json!("DEC-OTHER"),
            "unknown_status" => row["status"] = json!("approved"),
            "evidence" => {
                let mut e = row["planning"]["evidence"][0].clone();
                e["digest"] = json!("b".repeat(64));
                row["planning"]["evidence"]
                    .as_array_mut()
                    .ok_or("evidence")?
                    .push(e);
            }
            _ => {}
        }
        let mut canonical = row.clone();
        if kind == "equivocation" {
            canonical["planning"]["question"] = json!("Different current question");
        }
        let (root, path) = fixture(&[row], &[canonical])?;
        let preview = inspect(
            root.path(),
            ".legion-cli",
            "SPEC-1",
            Some(&path),
            &mut vec![],
        );
        assert!(!preview.structurally_valid, "{kind}");
        assert_eq!(
            preview.authority,
            WorkflowBoardCliPlanningAuthority::UnverifiedSource
        );
        assert!(
            preview
                .diagnostics
                .iter()
                .any(|d| d.code != "authority_unknown" && d.code != "blocking_unresolved"),
            "{kind}"
        );
        if kind == "unknown_status" {
            assert_eq!(
                preview.selected_decisions,
                [] as [legion_contracts::workflow_board::WorkflowBoardCliDiscussDecision; 0]
            );
            assert_eq!(
                preview.sources[0].unparsed_decisions[0]["status"],
                "approved"
            );
        }
        if kind == "equivocation" {
            assert_ne!(preview.selected_decisions, preview.canonical_decisions);
            assert!(codes(&preview).contains(&"source_equivocation"));
        }
    }
    Ok(())
}

#[test]
fn capture_bounds_missing_and_changed_sources_are_explicit() -> Result {
    let rows = vec![decision("DEC-1", false)];
    let (root, path) = fixture(&rows.clone(), &rows)?;
    let mut parts = vec![(path.clone(), b"old source".to_vec())];
    let preview = inspect(
        root.path(),
        ".legion-cli",
        "SPEC-1",
        Some(&path),
        &mut parts,
    );
    assert!(codes(&preview).contains(&"capture_equivocation"));
    assert_eq!(
        preview.selected_decisions,
        [] as [legion_contracts::workflow_board::WorkflowBoardCliDiscussDecision; 0]
    );
    std::fs::write(root.path().join(&path), vec![b'x'; 256 * 1024 + 1])?;
    let preview = inspect(
        root.path(),
        ".legion-cli",
        "SPEC-1",
        Some(&path),
        &mut vec![],
    );
    assert!(codes(&preview).contains(&"source_unavailable"));
    let preview = inspect(root.path(), ".legion-cli", "SPEC-1", None, &mut vec![]);
    assert!(codes(&preview).contains(&"selected_spec_missing"));
    Ok(())
}
