use super::*;
use crate::sqlite::SqliteStore;
use serde_json::{Value, json};

fn design_source(conn: &Connection) -> Result<ProductTargetRevision> {
    let target = json!({"title":"Product","purpose":"Trace","users":[],"outcomes":[],"constraints":[],"exclusions":[],"finishConditions":[],"capabilities":[],"journeys":[],"requirements":[{"id":"R","capabilityId":"C","statement":"Keep shape","expectedObservation":"Exact behavior"}]});
    conn.execute("INSERT INTO product_intent_baselines(project_id,baseline_id,schema_version,target_json,digest,created_by,created_at) VALUES('project','baseline',1,?1,'intent','Owner','now')",[target.to_string()])?;
    conn.execute("INSERT INTO product_target_state(project_id,revision,accepted_baseline_id) VALUES('project',1,'baseline')",[])?;
    let artifact = |id: &str, dependencies: &[&str], requirements: &[&str]| json!({"id":id,"title":id,"kind":"document","content":"Exact design","requirementIds":requirements,"sourceRefs":["intent:scope"],"dependsOnArtifactIds":dependencies});
    let design = json!({"title":"Design","areas":[],"artifacts":[artifact("root",&["left","right"],&["R"]),artifact("left",&["shared"],&[]),artifact("right",&["shared"],&[]),artifact("shared",&[],&[]),artifact("unrelated",&[],&[])]});
    conn.execute("INSERT INTO product_design_revisions(project_id,design_id,baseline_id,baseline_digest,digest,content_json,created_by,created_at,accepted_at) VALUES('project','design','baseline','intent','design-digest',?1,'Owner','now','now')",[design.to_string()])?;
    conn.execute("INSERT INTO product_design_state(project_id,revision,accepted_design_id) VALUES('project',1,'design')",[])?;
    Ok(serde_json::from_value(
        json!({"baselineId":"baseline","parentBaselineId":null,"digest":"intent","status":"accepted","target":target,"acceptedBy":"Owner","acceptedAt":"now"}),
    )?)
}

#[test]
fn accepted_design_dependencies_are_separate_deduplicated_and_current() -> Result<()> {
    let store = SqliteStore::open_in_memory().expect("database");
    let conn = store.connection();
    let baseline = design_source(conn)?;
    let trace = serde_json::to_value(read(conn, "project", &baseline, None, None)?)?;
    let row = &trace["rows"][0];
    assert_eq!(row["designArtifactIds"], json!(["root"]));
    assert_eq!(
        row["designDependencyArtifactIds"],
        json!(["left", "right", "shared"])
    );
    assert!(row.get("designDependenciesOmitted").is_none());
    for mutation in [
        "UPDATE product_design_revisions SET baseline_digest='stale'",
        "UPDATE product_design_revisions SET accepted_at=NULL",
        "UPDATE product_design_state SET accepted_design_id=NULL",
    ] {
        conn.execute_batch("SAVEPOINT stale")?;
        conn.execute(mutation, [])?;
        let stale = serde_json::to_value(read(conn, "project", &baseline, None, None)?)?;
        assert_eq!(stale["rows"][0]["designArtifactIds"], json!([]));
        assert!(
            stale["rows"][0]
                .get("designDependencyArtifactIds")
                .is_none()
        );
        conn.execute_batch("ROLLBACK TO stale; RELEASE stale")?;
    }
    let mut content: Value = serde_json::from_str(&conn.query_row(
        "SELECT content_json FROM product_design_revisions",
        [],
        |r| r.get::<_, String>(0),
    )?)?;
    content["artifacts"][3]["dependsOnArtifactIds"] = json!(["root"]);
    conn.execute(
        "UPDATE product_design_revisions SET content_json=?1",
        [content.to_string()],
    )?;
    let invalid = serde_json::to_value(read(conn, "project", &baseline, None, None)?)?;
    assert_eq!(invalid["rows"][0]["designArtifactIds"], json!(["root"]));
    assert!(
        invalid["rows"][0]
            .get("designDependencyArtifactIds")
            .is_none()
    );
    assert_eq!(invalid["rows"][0]["designDependenciesOmitted"], json!(true));
    Ok(())
}
