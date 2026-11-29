use super::*;
use legion_contracts::workflow_board::design::ProductDesignArtifact;
use serde_json::json;
fn artifact(id: &str, edges: &[&str], requirements: &[&str]) -> ProductDesignArtifact {
    serde_json::from_value(json!({"id":id,"title":id,"kind":"document","content":"Declared contract","requirementIds":requirements,"sourceRefs":["intent:fixture"],"dependsOnArtifactIds":edges})).expect("artifact")
}
fn content(artifacts: Vec<ProductDesignArtifact>) -> ProductDesignContent {
    ProductDesignContent {
        title: "Comparison fixture".into(),
        areas: vec![],
        artifacts,
    }
}
fn project(old: &ProductDesignContent, new: &ProductDesignContent) -> Impact {
    let conn = Connection::open_in_memory().expect("connection");
    conn.execute_batch("CREATE TABLE product_design_revisions(project_id TEXT,design_id TEXT,content_json TEXT,baseline_id TEXT,baseline_digest TEXT,digest TEXT,accepted_at TEXT);").expect("schema");
    for (id, value, accepted) in [("old", old, Some("accepted")), ("new", new, None)] {
        conn.execute("INSERT INTO product_design_revisions VALUES('project',?1,?2,'baseline','baseline-digest',?3,?4)",rusqlite::params![id,serde_json::to_string(value).expect("json"),digest(&("baseline","baseline-digest",value)).expect("digest"),accepted]).expect("row");
    }
    capture(&conn, "project", "new", "old").expect("projection")
}
#[test]
fn removed_dependencies_and_both_revision_requirement_refs_remain_explainable() {
    let old = content(vec![
        artifact("auth", &[], &["old-req"]),
        artifact("consumer", &["auth"], &["consumer-req"]),
        artifact("tail", &["consumer"], &["tail-req"]),
        artifact("unrelated", &[], &["unrelated-req"]),
    ]);
    let new = content(vec![
        artifact("consumer", &[], &["consumer-req"]),
        artifact("tail", &["consumer"], &["tail-req"]),
        artifact("unrelated", &[], &["unrelated-req"]),
        artifact("added", &[], &["new-req"]),
    ]);
    let result = project(&old, &new);
    assert!(result.complete);
    assert_eq!(
        result
            .changes
            .iter()
            .map(|c| (c.artifact_id.as_str(), c.change))
            .collect::<Vec<_>>(),
        [
            ("added", Kind::Added),
            ("auth", Kind::Removed),
            ("consumer", Kind::Modified)
        ]
    );
    assert_eq!(result.affected_artifact_ids, ["tail"]);
    assert_eq!(
        result.affected_requirement_ids,
        ["consumer-req", "new-req", "old-req", "tail-req"]
    );
    assert!(!result.non_artifact_content_changed);
}
#[test]
fn independently_valid_revisions_do_not_inherit_a_cycle_from_their_union() {
    let old = content(vec![
        artifact("a", &["b"], &[]),
        artifact("b", &[], &[]),
        artifact("observer", &["a"], &[]),
    ]);
    let new = content(vec![
        artifact("a", &[], &[]),
        artifact("b", &["a"], &[]),
        artifact("observer", &["a"], &[]),
    ]);
    let result = project(&old, &new);
    assert!(result.complete);
    assert_eq!(result.affected_artifact_ids, ["observer"]);
    assert_eq!(result.changes.len(), 2);
    let mut metadata = old.clone();
    metadata.title = "New title".into();
    metadata.artifacts.swap(0, 1);
    let result = project(&old, &metadata);
    assert!(result.non_artifact_content_changed);
    assert_eq!(result.changes.len(), 0);
    assert_eq!(result.affected_artifact_ids.len(), 0);
}
#[test]
fn invalid_or_unrepresentable_comparisons_never_publish_partial_derived_rows() {
    let old = content(vec![artifact("root", &[], &[])]);
    let mut requirements = old.clone();
    requirements.artifacts[0].requirement_ids = (0..201).map(|i| format!("req-{i}")).collect();
    let oversized = content(
        (0..101)
            .map(|i| artifact(&format!("node-{i}"), &[], &[]))
            .collect(),
    );
    let mut large = content(
        (0..100)
            .map(|i| artifact(&format!("node-{i:03}-{}", "x".repeat(900)), &[], &[]))
            .collect(),
    );
    for (index, node) in large.artifacts.iter_mut().enumerate() {
        node.requirement_ids = [0, 1]
            .map(|suffix| format!("req-{index:03}-{suffix}-{}", "y".repeat(900)))
            .to_vec();
    }
    let mut large_new = large.clone();
    for node in &mut large_new.artifacts {
        node.content = "Changed contract".into();
    }
    let oversized_output = project(&large, &large_new);
    assert!(!oversized_output.complete);
    assert_eq!(oversized_output.changes.len(), 0);
    assert_eq!(oversized_output.affected_requirement_ids.len(), 0);
    let mut oversized_content = old.clone();
    oversized_content.artifacts[0].content = "x".repeat(MAX_CONTENT + 1);
    assert!(!project(&old, &oversized_content).complete);
    for new in [
        content(vec![artifact("root", &["missing"], &[])]),
        content(vec![
            artifact("root", &["other"], &[]),
            artifact("other", &["root"], &[]),
        ]),
        content(vec![
            artifact("duplicate", &[], &[]),
            artifact("duplicate", &[], &[]),
        ]),
        content(vec![artifact(&"x".repeat(1025), &[], &[])]),
        requirements,
        oversized,
    ] {
        let result = project(&old, &new);
        assert!(!result.complete);
        assert_eq!(result.changes.len(), 0);
        assert_eq!(result.affected_artifact_ids.len(), 0);
        assert_eq!(result.affected_requirement_ids.len(), 0);
        assert!(result.diagnostic.is_some());
    }
    let conn = Connection::open_in_memory().expect("connection");
    conn.execute_batch("CREATE TABLE product_design_revisions(project_id TEXT,design_id TEXT,content_json TEXT,baseline_id TEXT,baseline_digest TEXT,digest TEXT,accepted_at TEXT);INSERT INTO product_design_revisions VALUES('other-project','old','{}','baseline','base','wrong','accepted');").expect("schema");
    let missing = capture(&conn, "project", "new", "old").expect("unavailable");
    assert!(!missing.complete);
    assert_eq!(missing.changes.len(), 0);
}
