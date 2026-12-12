//! Migration 162 (`HarnessWorkbench`) DDL, `v161 -> v162` upgrade, preflight compatibility,
//! and full `workbench_repo` CRUD roundtrip tests.

use legion_contracts::ids::{
    ProjectId, ProviderDriverKind, ProviderInstanceId, WorkbenchArchiveId, WorkflowCardId,
};
use legion_contracts::workbench::{
    ArchiveBundleRecord, AutonomyMode, ContextPackReport, HarnessRuleOverride, HarnessRuleVerdict,
    LessonProposalStatus, LessonResolutionAction, LessonTargetKind, QualificationStatus,
    RuntimeQualificationRecord, SandboxBackend,
};
use legion_persistence::service_preflight::{V2_MIGRATION_MANIFEST, run_service_preflight};
use legion_persistence::sqlite::{BUILD_MIGRATION_HEAD, SqliteStore, read_recorded_migrations};
use legion_persistence::workbench_repo::{
    ProposeLessonRecordInput, ResolveLessonRecordInput, UpsertContextPackInput, WorkbenchRepoError,
    ensure_workbench_schema, get_archive_bundle, get_context_pack, get_lesson,
    get_project_mode_state, get_qualification, insert_archive_bundle, list_archive_bundles,
    list_lessons, list_qualifications, resolve_lesson, set_project_autonomy_mode,
    set_project_policy_overrides, upsert_context_pack, upsert_or_create_lesson,
    upsert_qualification,
};
use legion_persistence::workflow_board_repo::ensure_workflow_board_schema;
use rusqlite::{Connection, params};

type TestResult = Result<(), Box<dyn std::error::Error>>;

const EXPECTED_V162_TABLES: &[&str] = &[
    "workbench_project_modes",
    "workbench_context_packs",
    "workbench_qualifications",
    "workbench_lessons",
    "workbench_archives",
];

const EXPECTED_V162_INDEXES: &[&str] = &[
    "idx_workbench_context_packs_project_updated",
    "idx_workbench_qualifications_project",
    "idx_workbench_lessons_project_status",
    "idx_workbench_archives_project_archived",
    "idx_workbench_archives_card",
    "idx_workbench_archives_run",
];

#[test]
fn fresh_bootstrap_creates_v162_tables_indexes_and_records_migration_head() -> TestResult {
    assert!(V2_MIGRATION_MANIFEST.contains(&(162, "HarnessWorkbench")));
    assert_eq!(
        V2_MIGRATION_MANIFEST.last().map(|m| m.0),
        Some(BUILD_MIGRATION_HEAD)
    );

    let dir = tempfile::tempdir()?;
    let db_path = dir.path().join("fresh_v162.sqlite");
    let store = SqliteStore::open(&db_path)?;
    assert_eq!(store.recorded_migration_head()?, Some(BUILD_MIGRATION_HEAD));

    let conn = store.connection();
    for table in EXPECTED_V162_TABLES {
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
            params![table],
            |r| r.get(0),
        )?;
        assert_eq!(count, 1, "expected v162 table {table}");
    }
    for index in EXPECTED_V162_INDEXES {
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND name = ?1",
            params![index],
            |r| r.get(0),
        )?;
        assert_eq!(count, 1, "expected v162 index {index}");
    }
    store.close()?;

    let recorded = read_recorded_migrations(&db_path).ok_or("missing recorded migrations")?;
    assert!(
        recorded
            .iter()
            .any(|m| m.migration_id == 162 && m.name == "HarnessWorkbench")
    );
    Ok(())
}

#[test]
fn v161_to_v162_upgrade_preserves_existing_rows_and_passes_service_preflight() -> TestResult {
    let dir = tempfile::tempdir()?;
    let db_path = dir.path().join("upgrade_v161_to_v162.sqlite");

    let pre = Connection::open(&db_path)?;
    pre.execute_batch(
        "PRAGMA foreign_keys = ON;
         CREATE TABLE effect_sql_migrations (
           migration_id INTEGER PRIMARY KEY NOT NULL,
           created_at DATETIME NOT NULL DEFAULT current_timestamp,
           name VARCHAR(255) NOT NULL
         );",
    )?;
    for &(id, name) in V2_MIGRATION_MANIFEST.iter().filter(|&&(id, _)| id <= 161) {
        pre.execute(
            "INSERT INTO effect_sql_migrations (migration_id, name) VALUES (?1, ?2)",
            params![id, name],
        )?;
    }
    ensure_workflow_board_schema(&pre)?;
    pre.execute(
        "INSERT INTO workflow_board_cards (card_id, project_id, title, stage, status, created_at, updated_at)
         VALUES ('card-pre-162', 'proj-1', 'Existing M4 Card', 'execute', 'active', '2026-12-01T00:00:00Z', '2026-12-01T00:00:00Z')",
        [],
    )?;
    pre.close().map_err(|(_, e)| e)?;

    assert!(run_service_preflight(&db_path, 4, "0.5.0").is_ready());

    let store = SqliteStore::open(&db_path)?;
    assert_eq!(store.recorded_migration_head()?, Some(BUILD_MIGRATION_HEAD));
    let preserved_title: String = store.connection().query_row(
        "SELECT title FROM workflow_board_cards WHERE card_id = 'card-pre-162'",
        [],
        |r| r.get(0),
    )?;
    assert_eq!(preserved_title, "Existing M4 Card");
    store.close()?;

    let reopened = SqliteStore::open(&db_path)?;
    assert_eq!(
        reopened.recorded_migration_head()?,
        Some(BUILD_MIGRATION_HEAD)
    );
    ensure_workbench_schema(reopened.connection())?;
    reopened.close()?;

    assert!(run_service_preflight(&db_path, 4, "0.5.0").is_ready());
    Ok(())
}

#[test]
fn workbench_repo_modes_context_packs_qualifications_lessons_and_archives_roundtrip() -> TestResult
{
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();

    // 1. Project autonomy mode + policy overrides preserve sibling columns across upserts.
    assert!(get_project_mode_state(conn, "proj-1")?.is_none());
    let mode_state = set_project_autonomy_mode(
        conn,
        "proj-1",
        AutonomyMode::Delegate,
        "2026-12-02T21:00:00Z",
    )?;
    assert_eq!(mode_state.autonomy_mode, AutonomyMode::Delegate);
    assert_eq!(mode_state.policy_overrides.len(), 0);

    let overrides = vec![HarnessRuleOverride {
        rule_id: "no-rm-rf".to_owned(),
        verdict: HarnessRuleVerdict::Deny,
        pattern: Some("rm -rf /".to_owned()),
        reason: Some("Critical safety guard".to_owned()),
    }];
    let with_policy =
        set_project_policy_overrides(conn, "proj-1", &overrides, "2026-12-02T21:01:00Z")?;
    assert_eq!(with_policy.autonomy_mode, AutonomyMode::Delegate);
    assert_eq!(with_policy.policy_overrides, overrides);

    // 2. Scoped context pack snapshots (project-level vs card-level).
    let base_pack = ContextPackReport {
        repo_map_path: Some("AGENTS.md".to_owned()),
        repo_map_lines: 138,
        repo_map_within_budget: true,
        skills_loaded: vec!["test-legioncode-app".to_owned()],
        exposed_mcp_tools_count: 8,
        baseline_digest: Some("sha256:base-1".to_owned()),
        stale_sources: vec![],
        poisoning_warnings: vec![],
        project_id: None,
        card_id: None,
        run_id: None,
        generated_at: None,
    };
    let saved_project_pack = upsert_context_pack(
        conn,
        &UpsertContextPackInput {
            id: "cp-proj-1",
            project_id: "proj-1",
            card_id: None,
            run_id: None,
            report: &base_pack,
            now: "2026-12-02T21:02:00Z",
        },
    )?;
    assert_eq!(saved_project_pack.repo_map_lines, 138);
    assert_eq!(saved_project_pack.card_id, None);

    let mut card_pack = base_pack.clone();
    card_pack.exposed_mcp_tools_count = 4;
    card_pack.stale_sources = vec!["docs/old.md".to_owned()];
    upsert_context_pack(
        conn,
        &UpsertContextPackInput {
            id: "cp-card-1",
            project_id: "proj-1",
            card_id: Some("card-1"),
            run_id: None,
            report: &card_pack,
            now: "2026-12-02T21:03:00Z",
        },
    )?;
    let loaded_card_pack = get_context_pack(conn, "proj-1", Some("card-1"), None)?
        .ok_or("expected card context pack")?;
    assert_eq!(loaded_card_pack.exposed_mcp_tools_count, 4);
    assert_eq!(loaded_card_pack.stale_sources, vec!["docs/old.md"]);
    assert_eq!(
        get_context_pack(conn, "proj-1", None, None)?
            .ok_or("expected project context pack")?
            .exposed_mcp_tools_count,
        8
    );

    // 3. Runtime qualification upsert and listing.
    let qual = RuntimeQualificationRecord {
        provider_instance_id: ProviderInstanceId::new("codex-default")?,
        driver: Some(ProviderDriverKind::new("codex")?),
        executable_path: Some("/usr/local/bin/codex".to_owned()),
        runtime_version: Some("0.24.0".to_owned()),
        binary_sha256: Some("sha256:bin-1".to_owned()),
        sandbox_backend: SandboxBackend::Bwrap,
        status: QualificationStatus::Qualified,
        detail: Some("Probe succeeded".to_owned()),
        verified_at: "2026-12-02T21:04:00Z".to_owned(),
    };
    let saved_qual = upsert_qualification(conn, "proj-1", &qual)?;
    assert_eq!(saved_qual, qual);
    assert_eq!(
        get_qualification(conn, "proj-1", "codex-default")?,
        Some(qual)
    );
    assert_eq!(list_qualifications(conn, "proj-1")?.len(), 1);
    Ok(())
}

#[test]
fn workbench_repo_lessons_and_archives_roundtrip_and_enforce_guards() -> TestResult {
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();

    // 4. Codify lesson proposal creation, status filtering, and human resolution transitions.
    let refs = vec!["checks/lint.json".to_owned()];
    let incidents = vec!["BUG-012".to_owned()];
    let lesson = upsert_or_create_lesson(
        conn,
        &ProposeLessonRecordInput {
            lesson_id: "lesson-1",
            project_id: "proj-1",
            title: "Hoist Schema decoders",
            summary: "Repeated inline Schema.decodeUnknownExit calls",
            target_kind: LessonTargetKind::OxlintRule,
            target_path: "oxlint-plugin-legioncode/rules/no-inline-schema-compile.ts",
            proposed_diff: "+// enforce module scope",
            source_refs: &refs,
            incident_ids: &incidents,
            recurrence_count: 3,
            now: "2026-12-02T21:05:00Z",
        },
    )?;
    assert_eq!(lesson.status, LessonProposalStatus::Proposed);
    assert_eq!(lesson.recurrence_count, 3);
    assert_eq!(
        list_lessons(conn, "proj-1", Some(LessonProposalStatus::Proposed))?.len(),
        1
    );

    let approved = resolve_lesson(
        conn,
        &ResolveLessonRecordInput {
            project_id: "proj-1",
            lesson_id: "lesson-1",
            action: LessonResolutionAction::Approve,
            resolved_by: "client",
            note: Some("Looks crisp"),
            now: "2026-12-02T21:06:00Z",
        },
    )?;
    assert_eq!(approved.status, LessonProposalStatus::Approved);
    assert_eq!(approved.resolved_by.as_deref(), Some("client"));
    assert_eq!(approved.resolution_note.as_deref(), Some("Looks crisp"));

    let applied = resolve_lesson(
        conn,
        &ResolveLessonRecordInput {
            project_id: "proj-1",
            lesson_id: "lesson-1",
            action: LessonResolutionAction::Apply,
            resolved_by: "client",
            note: None,
            now: "2026-12-02T21:07:00Z",
        },
    )?;
    assert_eq!(applied.status, LessonProposalStatus::Applied);
    assert_eq!(
        get_lesson(conn, "proj-1", "lesson-1")?.map(|l| l.status),
        Some(LessonProposalStatus::Applied)
    );

    // Applied lessons cannot be dismissed retroactively.
    let invalid_dismiss = resolve_lesson(
        conn,
        &ResolveLessonRecordInput {
            project_id: "proj-1",
            lesson_id: "lesson-1",
            action: LessonResolutionAction::Dismiss,
            resolved_by: "client",
            note: None,
            now: "2026-12-02T21:08:00Z",
        },
    );
    assert!(matches!(
        invalid_dismiss,
        Err(WorkbenchRepoError::InvalidStateTransition(_))
    ));
    Ok(())
}

#[test]
fn workbench_repo_archives_roundtrip_and_enforce_check_constraints() -> TestResult {
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();

    // 5. Archive bundle sealing, filtering, and CHECK constraint enforcement.
    let archive = ArchiveBundleRecord {
        archive_id: WorkbenchArchiveId::new("arch-1")?,
        project_id: ProjectId::new("proj-1")?,
        card_id: Some(WorkflowCardId::new("card-1")?),
        run_id: Some("run-9".to_owned()),
        manifest_digest: "sha256:manifest-1".to_owned(),
        bundle_path: ".legion/archives/arch-1/bundle.zip".to_owned(),
        artifact_count: 7,
        archived_at: "2026-12-02T21:09:00Z".to_owned(),
    };
    let saved_archive = insert_archive_bundle(conn, &archive)?;
    assert_eq!(saved_archive, archive);
    assert_eq!(get_archive_bundle(conn, "proj-1", "arch-1")?, Some(archive));
    assert_eq!(
        list_archive_bundles(conn, "proj-1", Some("card-1"), None)?.len(),
        1
    );
    assert_eq!(
        list_archive_bundles(conn, "proj-1", None, Some("run-9"))?.len(),
        1
    );
    assert_eq!(
        list_archive_bundles(conn, "proj-1", Some("other-card"), None)?.len(),
        0
    );

    // Raw SQL violating CHECK (card_id IS NOT NULL OR run_id IS NOT NULL) must fail.
    assert!(
        conn.execute(
            "INSERT INTO workbench_archives (archive_id, project_id, card_id, run_id, manifest_digest, bundle_path, artifact_count, archived_at)
             VALUES ('arch-bad', 'proj-1', NULL, NULL, 'sha256:x', '.legion/archives/bad/b.zip', 1, '2026-12-02T21:10:00Z')",
            [],
        )
        .is_err()
    );
    Ok(())
}
