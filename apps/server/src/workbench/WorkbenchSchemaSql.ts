import {
  AutonomyMode,
  HarnessRuleOverride,
  LessonProposalStatus,
  LessonTargetKind,
  QualificationStatus,
  SandboxBackend,
} from "@legioncode/contracts";
import * as Effect from "effect/Effect";
import * as Option from "effect/Option";
import * as Schema from "effect/Schema";
import * as SqlClient from "effect/sql/SqlClient";

export const StringArrayJson = Schema.fromJsonString(Schema.Array(Schema.String));
const decodeStringArrayOption = Schema.decodeUnknownOption(StringArrayJson);
export const encodeStringArray = Schema.encodeSync(StringArrayJson);

export const HarnessOverridesJson = Schema.fromJsonString(Schema.Array(HarnessRuleOverride));
const decodeHarnessOverridesOption = Schema.decodeUnknownOption(HarnessOverridesJson);
export const encodeHarnessOverrides = Schema.encodeSync(HarnessOverridesJson);

export const decodeAutonomyModeOption = Schema.decodeUnknownOption(AutonomyMode);
export const decodeLessonStatusOption = Schema.decodeUnknownOption(LessonProposalStatus);
export const decodeLessonTargetKindOption = Schema.decodeUnknownOption(LessonTargetKind);
export const decodeSandboxBackendOption = Schema.decodeUnknownOption(SandboxBackend);
export const decodeQualificationStatusOption = Schema.decodeUnknownOption(QualificationStatus);

export function decodeStringArrayOrEmpty(raw: string): ReadonlyArray<string> {
  return Option.getOrElse(decodeStringArrayOption(raw), () => []);
}

export function decodeOverridesOrEmpty(raw: string): ReadonlyArray<HarnessRuleOverride> {
  return Option.getOrElse(decodeHarnessOverridesOption(raw), () => []);
}

export function contextPackScopeKey(cardId: string | undefined, runId: string | undefined): string {
  const card = cardId?.trim() || undefined;
  const run = runId?.trim() || undefined;
  if (card === undefined && run === undefined) return "project";
  if (card !== undefined && run === undefined) return `card:${card}`;
  if (card === undefined && run !== undefined) return `run:${run}`;
  return `card:${card}:run:${run}`;
}

const WORKBENCH_DDL_STATEMENTS: ReadonlyArray<string> = [
  `CREATE TABLE IF NOT EXISTS workbench_project_modes (
    project_id TEXT PRIMARY KEY,
    autonomy_mode TEXT NOT NULL DEFAULT 'assist' CHECK (
      autonomy_mode IN ('manual', 'assist', 'delegate', 'automate')
    ),
    policy_overrides_json TEXT NOT NULL DEFAULT '[]',
    updated_at TEXT NOT NULL
  )`,
  `CREATE TABLE IF NOT EXISTS workbench_context_packs (
    id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL,
    scope_key TEXT NOT NULL DEFAULT 'project',
    card_id TEXT,
    run_id TEXT,
    repo_map_path TEXT,
    repo_map_lines INTEGER NOT NULL DEFAULT 0 CHECK (repo_map_lines >= 0),
    repo_map_within_budget INTEGER NOT NULL DEFAULT 1 CHECK (repo_map_within_budget IN (0, 1)),
    skills_loaded_json TEXT NOT NULL DEFAULT '[]',
    exposed_mcp_tools_count INTEGER NOT NULL DEFAULT 0 CHECK (exposed_mcp_tools_count >= 0),
    baseline_digest TEXT,
    stale_sources_json TEXT NOT NULL DEFAULT '[]',
    poisoning_warnings_json TEXT NOT NULL DEFAULT '[]',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    UNIQUE (project_id, scope_key)
  )`,
  `CREATE TABLE IF NOT EXISTS workbench_qualifications (
    project_id TEXT NOT NULL,
    provider_instance_id TEXT NOT NULL,
    driver TEXT,
    executable_path TEXT,
    runtime_version TEXT,
    binary_sha256 TEXT,
    sandbox_backend TEXT NOT NULL CHECK (
      sandbox_backend IN ('bwrap', 'seatbelt', 'docker', 'copy')
    ),
    status TEXT NOT NULL CHECK (
      status IN ('qualified', 'degraded', 'failed', 'unverified')
    ),
    detail TEXT,
    verified_at TEXT NOT NULL,
    PRIMARY KEY (project_id, provider_instance_id)
  )`,
  `CREATE TABLE IF NOT EXISTS workbench_lessons (
    lesson_id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL,
    title TEXT NOT NULL,
    summary TEXT NOT NULL DEFAULT '',
    target_kind TEXT NOT NULL CHECK (
      target_kind IN ('agents_md', 'oxlint_rule', 'aegis_policy', 'aegis_fixture', 'skill', 'eval_case')
    ),
    target_path TEXT NOT NULL,
    proposed_diff TEXT NOT NULL DEFAULT '',
    source_refs_json TEXT NOT NULL DEFAULT '[]',
    incident_ids_json TEXT NOT NULL DEFAULT '[]',
    recurrence_count INTEGER NOT NULL DEFAULT 1 CHECK (recurrence_count >= 1),
    status TEXT NOT NULL DEFAULT 'proposed' CHECK (
      status IN ('proposed', 'approved', 'dismissed', 'applied')
    ),
    resolved_by TEXT,
    resolution_note TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
  )`,
  `CREATE TABLE IF NOT EXISTS workbench_archives (
    archive_id TEXT PRIMARY KEY,
    project_id TEXT NOT NULL,
    card_id TEXT,
    run_id TEXT,
    manifest_digest TEXT NOT NULL,
    bundle_path TEXT NOT NULL,
    artifact_count INTEGER NOT NULL DEFAULT 0 CHECK (artifact_count >= 0),
    archived_at TEXT NOT NULL,
    CHECK (card_id IS NOT NULL OR run_id IS NOT NULL)
  )`,
  `CREATE INDEX IF NOT EXISTS idx_workbench_context_packs_project_updated
    ON workbench_context_packs (project_id, updated_at DESC)`,
  `CREATE INDEX IF NOT EXISTS idx_workbench_qualifications_project
    ON workbench_qualifications (project_id, verified_at DESC)`,
  `CREATE INDEX IF NOT EXISTS idx_workbench_lessons_project_status
    ON workbench_lessons (project_id, status, updated_at DESC)`,
  `CREATE INDEX IF NOT EXISTS idx_workbench_archives_project_archived
    ON workbench_archives (project_id, archived_at DESC)`,
];

export const ensureWorkbenchSchema = Effect.fn("WorkbenchSchemaSql.ensureWorkbenchSchema")(
  function* (sql: SqlClient.SqlClient) {
    for (const statement of WORKBENCH_DDL_STATEMENTS) {
      yield* sql.unsafe(statement);
    }
  },
);
