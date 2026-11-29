use legion_persistence::sqlite::{BUILD_MIGRATION_HEAD, SqliteStore};

#[test]
fn manual_delivery_upgrade_preserves_preexisting_candidate_and_observation()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("pre-delivery.sqlite");
    let store = SqliteStore::open(&path)?;
    store.connection().execute_batch(
        "INSERT INTO product_intent_baselines
             (project_id, baseline_id, schema_version, target_json, digest, created_by, created_at)
         VALUES ('project', 'baseline', 1, '{}', 'baseline-digest', 'owner', 'then');
         INSERT INTO product_release_candidates
             (project_id, candidate_id, digest, baseline_id, baseline_digest, content_json, approved_by, approved_at)
         VALUES ('project', 'candidate', 'candidate-digest', 'baseline', 'baseline-digest', '{}', 'owner', 'then');
         INSERT INTO product_release_state (project_id, revision, current_candidate_id)
         VALUES ('project', 4, 'candidate');
         INSERT INTO product_release_observations (project_id, candidate_id, sequence, observation_json)
         VALUES ('project', 'candidate', 4, '{\"source\":\"historical\"}');
         DROP TABLE product_release_delivery_operations;
         ALTER TABLE product_release_candidates DROP COLUMN managed_delivery_required;
         DELETE FROM effect_sql_migrations WHERE migration_id = 120;",
    )?;
    store.close()?;

    let reopened = SqliteStore::open(&path)?;
    let preserved = reopened.connection().query_row(
        "SELECT candidate.digest, candidate.managed_delivery_required, state.revision, observation.observation_json
         FROM product_release_state state
         JOIN product_release_candidates candidate
           ON candidate.project_id = state.project_id AND candidate.candidate_id = state.current_candidate_id
         JOIN product_release_observations observation
           ON observation.project_id = candidate.project_id AND observation.candidate_id = candidate.candidate_id
         WHERE state.project_id = 'project'",
        [],
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, bool>(1)?, row.get::<_, u64>(2)?, row.get::<_, String>(3)?)),
    )?;
    assert_eq!(
        preserved,
        (
            "candidate-digest".into(),
            false,
            4,
            "{\"source\":\"historical\"}".into()
        )
    );
    assert_eq!(
        reopened.recorded_migration_head()?,
        Some(BUILD_MIGRATION_HEAD)
    );
    Ok(())
}
