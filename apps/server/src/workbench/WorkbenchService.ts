// @effect-diagnostics-next-line nodeBuiltinImport:off -- Binary SHA-256 identity hash for runtime qualification receipts.
import * as NodeCrypto from "node:crypto";

import {
  type ArchiveBundleRecord,
  AuthOrchestrationOperateScope,
  type AutonomyMode,
  type ContextPackReport,
  EnvironmentAuthorizationError,
  type HarnessHealthReport,
  type HarnessRuleOverride,
  type HermesYamlImportInput,
  type HermesYamlImportResult,
  type HumanGateCategory,
  type LessonProposal,
  type LessonProposalStatus,
  ProjectId,
  ProviderDriverKind,
  ProviderInstanceId,
  type RuntimeQualificationRecord,
  type SandboxBackend,
  type SensorSummary,
  WorkbenchArchiveId,
  type WorkbenchArchiveRunInput,
  type WorkbenchGetContextPackInput,
  type WorkbenchGetHarnessHealthInput,
  WorkbenchLessonId,
  type WorkbenchListArchivesInput,
  type WorkbenchListArchivesResult,
  type WorkbenchListLessonsInput,
  type WorkbenchListLessonsResult,
  type WorkbenchProposeLessonInput,
  type WorkbenchQualifyRuntimeInput,
  type WorkbenchRefreshContextPackInput,
  WorkbenchRequestError,
  type WorkbenchResolveLessonInput,
  type WorkbenchResolveLessonResult,
  type WorkbenchSetAutonomyModeInput,
  type WorkbenchSetAutonomyModeResult,
  type WorkbenchUpdateHarnessPolicyInput,
  type WorkbenchUpdateHarnessPolicyResult,
  WorkflowCardId,
  isValidWorkbenchRelativePath,
} from "@legioncode/contracts";
import { buildHarnessGuardInstructions } from "@legioncode/provider-core/server/runtimeInstructions";
import * as HostProcess from "@legioncode/shared/HostProcess";
import * as Context from "effect/Context";
import * as SecureRandom from "effect/crypto/SecureRandom";
import * as DateTime from "effect/DateTime";
import * as Effect from "effect/Effect";
import * as FileSystem from "effect/FileSystem";
import * as Layer from "effect/Layer";
import * as Option from "effect/Option";
import * as Path from "effect/Path";
import * as Schema from "effect/Schema";
import * as SqlClient from "effect/sql/SqlClient";

import * as ProjectStore from "../orchestration-v2/ProjectStore.ts";
import * as AegisBridgeService from "../policy/AegisBridgeService.ts";
import * as ProviderInstanceRegistry from "../provider/ProviderInstanceRegistry.ts";
import * as ProviderRegistry from "../provider/ProviderRegistry.ts";
import * as WorkspacePaths from "../workspace/WorkspacePaths.ts";
import { compileHermesYaml } from "./HermesYamlCompiler.ts";
import {
  computeWorkspaceContextPack,
  ensureConfinedRelativeTarget,
  sealRunArchiveBundle,
} from "./WorkbenchContextAndArchive.ts";
import {
  contextPackScopeKey,
  decodeAutonomyModeOption,
  decodeLessonStatusOption,
  decodeLessonTargetKindOption,
  decodeOverridesOrEmpty,
  decodeQualificationStatusOption,
  decodeSandboxBackendOption,
  decodeStringArrayOrEmpty,
  encodeHarnessOverrides,
  encodeStringArray,
  ensureWorkbenchSchema,
} from "./WorkbenchSchemaSql.ts";

const decodeProviderDriverOption = Schema.decodeUnknownOption(ProviderDriverKind);

export type WorkbenchCallerKind = "client" | "agent_token";

export function callerKindFromSubject(subject: string): WorkbenchCallerKind {
  const lower = subject.trim().toLowerCase();
  if (
    lower.startsWith("thread:") ||
    lower === "agent" ||
    lower.startsWith("agent:") ||
    lower === "mcp-client" ||
    lower.startsWith("mcp-client:") ||
    lower === "mcp-oauth" ||
    lower.startsWith("mcp-oauth:") ||
    lower.startsWith("mcp-approval:") ||
    lower === "peer-link" ||
    lower.startsWith("peer-link:")
  ) {
    return "agent_token";
  }
  return "client";
}

function humanClientAuthorizationError(): EnvironmentAuthorizationError {
  return new EnvironmentAuthorizationError({
    message:
      "This action requires an authenticated human client session; thread and agent tokens are not permitted.",
    requiredScope: AuthOrchestrationOperateScope,
    requiredPermission: "client:interactive",
  });
}

const STANDING_HUMAN_GATES: ReadonlyArray<HumanGateCategory> = [
  "auth",
  "payments",
  "permissions",
  "destructive_migrations",
  "delivery_ship",
  "codify_promote",
];

function defaultSandboxBackendForPlatform(platform: NodeJS.Platform): SandboxBackend {
  switch (platform) {
    case "linux":
      return "bwrap";
    case "darwin":
      return "seatbelt";
    default:
      return "copy";
  }
}

export class WorkbenchService extends Context.Service<
  WorkbenchService,
  {
    readonly getContextPack: (
      input: WorkbenchGetContextPackInput,
    ) => Effect.Effect<ContextPackReport, WorkbenchRequestError>;
    readonly refreshContextPack: (
      input: WorkbenchRefreshContextPackInput,
    ) => Effect.Effect<ContextPackReport, WorkbenchRequestError>;
    readonly getHarnessHealth: (
      input: WorkbenchGetHarnessHealthInput,
    ) => Effect.Effect<HarnessHealthReport, WorkbenchRequestError>;
    readonly setAutonomyMode: (
      input: WorkbenchSetAutonomyModeInput,
      options?: { readonly callerKind?: WorkbenchCallerKind },
    ) => Effect.Effect<
      WorkbenchSetAutonomyModeResult,
      WorkbenchRequestError | EnvironmentAuthorizationError
    >;
    readonly updateHarnessPolicy: (
      input: WorkbenchUpdateHarnessPolicyInput,
      options?: { readonly callerKind?: WorkbenchCallerKind },
    ) => Effect.Effect<
      WorkbenchUpdateHarnessPolicyResult,
      WorkbenchRequestError | EnvironmentAuthorizationError
    >;
    readonly qualifyRuntime: (
      input: WorkbenchQualifyRuntimeInput,
    ) => Effect.Effect<RuntimeQualificationRecord, WorkbenchRequestError>;
    readonly listLessons: (
      input: WorkbenchListLessonsInput,
    ) => Effect.Effect<WorkbenchListLessonsResult, WorkbenchRequestError>;
    readonly proposeLesson: (
      input: WorkbenchProposeLessonInput,
    ) => Effect.Effect<LessonProposal, WorkbenchRequestError>;
    readonly resolveLesson: (
      input: WorkbenchResolveLessonInput,
      options?: { readonly callerKind?: WorkbenchCallerKind; readonly resolvedBy?: string },
    ) => Effect.Effect<
      WorkbenchResolveLessonResult,
      WorkbenchRequestError | EnvironmentAuthorizationError
    >;
    readonly listArchives: (
      input: WorkbenchListArchivesInput,
    ) => Effect.Effect<WorkbenchListArchivesResult, WorkbenchRequestError>;
    readonly archiveRun: (
      input: WorkbenchArchiveRunInput,
    ) => Effect.Effect<ArchiveBundleRecord, WorkbenchRequestError>;
    readonly importHermesYaml: (
      input: HermesYamlImportInput,
    ) => Effect.Effect<HermesYamlImportResult, WorkbenchRequestError>;
  }
>()("legioncode/workbench/WorkbenchService") {}

interface LessonSqlRow {
  readonly lesson_id: string;
  readonly project_id: string;
  readonly title: string;
  readonly summary: string;
  readonly target_kind: string;
  readonly target_path: string;
  readonly proposed_diff: string;
  readonly source_refs_json: string;
  readonly incident_ids_json: string;
  readonly recurrence_count: number;
  readonly status: string;
  readonly resolved_by: string | null;
  readonly resolution_note: string | null;
  readonly created_at: string;
  readonly updated_at: string;
}

function rowToLessonProposal(row: LessonSqlRow): LessonProposal {
  const status = Option.getOrElse(decodeLessonStatusOption(row.status), () => "proposed" as const);
  const targetKind = Option.getOrElse(
    decodeLessonTargetKindOption(row.target_kind),
    () => "agents_md" as const,
  );
  return {
    lessonId: WorkbenchLessonId.make(row.lesson_id),
    projectId: ProjectId.make(row.project_id),
    title: row.title,
    summary: row.summary,
    targetKind,
    targetPath: row.target_path,
    proposedDiff: row.proposed_diff,
    sourceRefs: decodeStringArrayOrEmpty(row.source_refs_json),
    incidentIds: decodeStringArrayOrEmpty(row.incident_ids_json),
    recurrenceCount: Math.max(1, Math.trunc(row.recurrence_count)),
    status,
    ...(row.resolved_by !== null ? { resolvedBy: row.resolved_by } : {}),
    ...(row.resolution_note !== null ? { resolutionNote: row.resolution_note } : {}),
    createdAt: row.created_at,
    updatedAt: row.updated_at,
  };
}

const make = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient;
  const projectStore = yield* ProjectStore.ProjectStoreV2;
  const providerInstances = yield* ProviderInstanceRegistry.ProviderInstanceRegistry;
  const providerRegistry = yield* ProviderRegistry.ProviderRegistry;
  const aegisBridge = yield* AegisBridgeService.AegisBridgeService;
  const workspacePaths = yield* WorkspacePaths.WorkspacePaths;
  const fileSystem = yield* FileSystem.FileSystem;
  const path = yield* Path.Path;
  const random = yield* SecureRandom.SecureRandom;
  const hostPlatform = yield* HostProcess.Platform;

  let schemaInitialized = false;
  const withSchema = Effect.fn("WorkbenchService.withSchema")(function* () {
    if (schemaInitialized) return;
    yield* ensureWorkbenchSchema(sql).pipe(
      Effect.mapError(
        () =>
          new WorkbenchRequestError({
            code: "internal_error",
            message: "Failed to initialize Workbench SQLite tables.",
          }),
      ),
    );
    schemaInitialized = true;
  });

  const requireProject = Effect.fn("WorkbenchService.requireProject")(function* (
    projectId: ProjectId,
  ) {
    const rowOpt = yield* projectStore.get(projectId).pipe(
      Effect.mapError(
        () =>
          new WorkbenchRequestError({
            code: "internal_error",
            message: `Failed to query project '${projectId}'.`,
          }),
      ),
    );
    if (Option.isNone(rowOpt)) {
      return yield* new WorkbenchRequestError({
        code: "project_not_found",
        message: `Project '${projectId}' was not found.`,
      });
    }
    return rowOpt.value;
  });

  const readProjectModeState = Effect.fn("WorkbenchService.readProjectModeState")(function* (
    projectId: ProjectId,
  ): Effect.fn.Return<
    {
      readonly autonomyMode: AutonomyMode;
      readonly policyOverrides: ReadonlyArray<HarnessRuleOverride>;
    },
    WorkbenchRequestError
  > {
    yield* withSchema();
    const rows = yield* sql<{
      readonly autonomy_mode: string;
      readonly policy_overrides_json: string;
    }>`
      SELECT autonomy_mode, policy_overrides_json
      FROM workbench_project_modes
      WHERE project_id = ${projectId}
    `.pipe(
      Effect.mapError(
        () =>
          new WorkbenchRequestError({
            code: "internal_error",
            message: "Failed to read project autonomy mode state.",
          }),
      ),
    );
    const first = rows[0];
    if (first === undefined) {
      return { autonomyMode: "assist", policyOverrides: [] };
    }
    return {
      autonomyMode: Option.getOrElse(
        decodeAutonomyModeOption(first.autonomy_mode),
        () => "assist" as const,
      ),
      policyOverrides: decodeOverridesOrEmpty(first.policy_overrides_json),
    };
  });

  const persistContextPack = Effect.fn("WorkbenchService.persistContextPack")(function* (
    projectId: ProjectId,
    cardId: WorkflowCardId | undefined,
    runId: string | undefined,
    report: ContextPackReport,
  ) {
    yield* withSchema();
    const scopeKey = contextPackScopeKey(cardId, runId);
    const id = `ctx:${projectId}:${scopeKey}`;
    const now = report.generatedAt ?? DateTime.formatIso(yield* DateTime.now);
    const skillsJson = encodeStringArray(report.skillsLoaded);
    const staleJson = encodeStringArray(report.staleSources);
    const warningsJson = encodeStringArray(report.poisoningWarnings);
    const withinBudgetInt = report.repoMapWithinBudget ? 1 : 0;

    yield* sql`
      INSERT INTO workbench_context_packs (
        id, project_id, scope_key, card_id, run_id, repo_map_path, repo_map_lines,
        repo_map_within_budget, skills_loaded_json, exposed_mcp_tools_count, baseline_digest,
        stale_sources_json, poisoning_warnings_json, created_at, updated_at
      ) VALUES (
        ${id}, ${projectId}, ${scopeKey}, ${cardId ?? null}, ${runId ?? null},
        ${report.repoMapPath}, ${report.repoMapLines}, ${withinBudgetInt},
        ${skillsJson}, ${report.exposedMcpToolsCount}, ${report.baselineDigest},
        ${staleJson}, ${warningsJson}, ${now}, ${now}
      )
      ON CONFLICT(project_id, scope_key) DO UPDATE SET
        card_id = excluded.card_id,
        run_id = excluded.run_id,
        repo_map_path = excluded.repo_map_path,
        repo_map_lines = excluded.repo_map_lines,
        repo_map_within_budget = excluded.repo_map_within_budget,
        skills_loaded_json = excluded.skills_loaded_json,
        exposed_mcp_tools_count = excluded.exposed_mcp_tools_count,
        baseline_digest = excluded.baseline_digest,
        stale_sources_json = excluded.stale_sources_json,
        poisoning_warnings_json = excluded.poisoning_warnings_json,
        updated_at = excluded.updated_at
    `.pipe(
      Effect.mapError(
        () =>
          new WorkbenchRequestError({
            code: "internal_error",
            message: "Failed to persist ContextPack snapshot.",
          }),
      ),
    );
  });

  const refreshContextPack: WorkbenchService["Service"]["refreshContextPack"] = Effect.fn(
    "WorkbenchService.refreshContextPack",
  )(function* (input) {
    const project = yield* requireProject(input.projectId);
    const modeState = yield* readProjectModeState(input.projectId);
    const report = yield* computeWorkspaceContextPack({
      fileSystem,
      path,
      workspacePaths,
      workspaceRoot: project.workspaceRoot,
      projectId: input.projectId,
      autonomyMode: modeState.autonomyMode,
      cardId: input.cardId,
      runId: input.runId,
      repoMapBudgetLines: input.repoMapBudgetLines,
    });
    yield* persistContextPack(input.projectId, input.cardId, input.runId, report);
    return report;
  });

  const getContextPack: WorkbenchService["Service"]["getContextPack"] = Effect.fn(
    "WorkbenchService.getContextPack",
  )(function* (input) {
    yield* requireProject(input.projectId);
    yield* withSchema();
    const scopeKey = contextPackScopeKey(input.cardId, input.runId);
    const rows = yield* sql<{
      readonly card_id: string | null;
      readonly run_id: string | null;
      readonly repo_map_path: string | null;
      readonly repo_map_lines: number;
      readonly repo_map_within_budget: number;
      readonly skills_loaded_json: string;
      readonly exposed_mcp_tools_count: number;
      readonly baseline_digest: string | null;
      readonly stale_sources_json: string;
      readonly poisoning_warnings_json: string;
      readonly updated_at: string;
    }>`
      SELECT card_id, run_id, repo_map_path, repo_map_lines, repo_map_within_budget,
             skills_loaded_json, exposed_mcp_tools_count, baseline_digest,
             stale_sources_json, poisoning_warnings_json, updated_at
      FROM workbench_context_packs
      WHERE project_id = ${input.projectId} AND scope_key = ${scopeKey}
    `.pipe(
      Effect.mapError(
        () =>
          new WorkbenchRequestError({
            code: "internal_error",
            message: "Failed to load cached ContextPack snapshot.",
          }),
      ),
    );
    const cached = rows[0];
    if (cached === undefined) {
      return yield* refreshContextPack(input);
    }
    return {
      repoMapPath: cached.repo_map_path,
      repoMapLines: Math.max(0, Math.trunc(cached.repo_map_lines)),
      repoMapWithinBudget: cached.repo_map_within_budget !== 0,
      skillsLoaded: decodeStringArrayOrEmpty(cached.skills_loaded_json),
      exposedMcpToolsCount: Math.max(0, Math.trunc(cached.exposed_mcp_tools_count)),
      baselineDigest: cached.baseline_digest,
      staleSources: decodeStringArrayOrEmpty(cached.stale_sources_json),
      poisoningWarnings: decodeStringArrayOrEmpty(cached.poisoning_warnings_json),
      projectId: input.projectId,
      ...(cached.card_id !== null ? { cardId: WorkflowCardId.make(cached.card_id) } : {}),
      ...(cached.run_id !== null ? { runId: cached.run_id } : {}),
      generatedAt: cached.updated_at,
    };
  });

  const listProjectQualifications = Effect.fn("WorkbenchService.listProjectQualifications")(
    function* (projectId: ProjectId) {
      yield* withSchema();
      const rows = yield* sql<{
        readonly provider_instance_id: string;
        readonly driver: string | null;
        readonly executable_path: string | null;
        readonly runtime_version: string | null;
        readonly binary_sha256: string | null;
        readonly sandbox_backend: string;
        readonly status: string;
        readonly detail: string | null;
        readonly verified_at: string;
      }>`
        SELECT provider_instance_id, driver, executable_path, runtime_version, binary_sha256,
               sandbox_backend, status, detail, verified_at
        FROM workbench_qualifications
        WHERE project_id = ${projectId}
        ORDER BY verified_at DESC, provider_instance_id ASC
      `.pipe(
        Effect.mapError(
          () =>
            new WorkbenchRequestError({
              code: "internal_error",
              message: "Failed to read runtime qualification records.",
            }),
        ),
      );

      return rows.map((row): RuntimeQualificationRecord => {
        const driverOpt =
          row.driver === null ? Option.none() : decodeProviderDriverOption(row.driver);
        return {
          providerInstanceId: ProviderInstanceId.make(row.provider_instance_id),
          ...(Option.isSome(driverOpt) ? { driver: driverOpt.value } : {}),
          executablePath: row.executable_path,
          runtimeVersion: row.runtime_version,
          binarySha256: row.binary_sha256,
          sandboxBackend: Option.getOrElse(
            decodeSandboxBackendOption(row.sandbox_backend),
            () => "copy" as const,
          ),
          status: Option.getOrElse(
            decodeQualificationStatusOption(row.status),
            () => "unverified" as const,
          ),
          ...(row.detail !== null ? { detail: row.detail } : {}),
          verifiedAt: row.verified_at,
        };
      });
    },
  );

  const getHarnessHealth: WorkbenchService["Service"]["getHarnessHealth"] = Effect.fn(
    "WorkbenchService.getHarnessHealth",
  )(function* (input) {
    const project = yield* requireProject(input.projectId);
    const modeState = yield* readProjectModeState(input.projectId);
    const inspection = yield* aegisBridge.inspectWorkspace(project.workspaceRoot).pipe(
      Effect.mapError(
        (error) =>
          new WorkbenchRequestError({
            code:
              error._tag === "AegisWorkspaceConfinementError" ? "policy_denied" : "internal_error",
            message: error.message,
          }),
      ),
    );
    const qualifications = yield* listProjectQualifications(input.projectId);
    const generatedAt = DateTime.formatIso(yield* DateTime.now);

    const effectiveOverrides =
      modeState.policyOverrides.length > 0 ? modeState.policyOverrides : inspection.policyOverrides;

    const computationalSensors: SensorSummary[] = [
      {
        sensorId: "typecheck.effect-tsgo",
        label: "TypeScript & Effect Diagnostics",
        kind: "computational",
        status: "idle",
        passCount: 0,
        failCount: 0,
        lastRunAt: null,
        detail: "Scoped package typecheck sensor ready.",
      },
      {
        sensorId: "lint.oxlint-legioncode",
        label: "Oxlint + LegionCode Guard Rules",
        kind: "computational",
        status: "idle",
        passCount: 0,
        failCount: 0,
        lastRunAt: null,
        detail: "Includes legioncode/no-direct-harness-mutation with Do instead guidance.",
      },
      {
        sensorId: "aegis.pre-tool-use",
        label: "Aegis PreToolUse Hook Canary",
        kind: "computational",
        status:
          inspection.canary.state === "healthy"
            ? "passed"
            : inspection.canary.state === "degraded"
              ? "failed"
              : "unavailable",
        passCount: inspection.canary.passedChecks,
        failCount: Math.max(0, inspection.canary.totalChecks - inspection.canary.passedChecks),
        lastRunAt: inspection.canary.checkedAt,
        detail: inspection.canary.message,
      },
    ];

    const inferentialSensors: SensorSummary[] = [
      {
        sensorId: "reviewer.fresh-context",
        label: "Independent Fresh-Context Reviewer",
        kind: "inferential",
        status: "idle",
        passCount: 0,
        failCount: 0,
        lastRunAt: null,
        detail: "Runs after computational sensors pass.",
      },
    ];

    return {
      projectId: input.projectId,
      autonomyMode: modeState.autonomyMode,
      harnessPresent: inspection.harnessPresent,
      policyOverrides: effectiveOverrides,
      canary: inspection.canary,
      qualifications,
      computationalSensors,
      inferentialSensors,
      activeHumanGates: STANDING_HUMAN_GATES,
      generatedAt,
    };
  });

  const setAutonomyMode: WorkbenchService["Service"]["setAutonomyMode"] = Effect.fn(
    "WorkbenchService.setAutonomyMode",
  )(function* (input, options) {
    if (options?.callerKind !== undefined && options.callerKind !== "client") {
      return yield* humanClientAuthorizationError();
    }
    yield* requireProject(input.projectId);
    yield* withSchema();
    const updatedAt = DateTime.formatIso(yield* DateTime.now);
    yield* sql`
      INSERT INTO workbench_project_modes (project_id, autonomy_mode, policy_overrides_json, updated_at)
      VALUES (${input.projectId}, ${input.autonomyMode}, '[]', ${updatedAt})
      ON CONFLICT(project_id) DO UPDATE SET
        autonomy_mode = excluded.autonomy_mode,
        updated_at = excluded.updated_at
    `.pipe(
      Effect.mapError(
        () =>
          new WorkbenchRequestError({
            code: "internal_error",
            message: "Failed to update project autonomy mode.",
          }),
      ),
    );
    return {
      projectId: input.projectId,
      autonomyMode: input.autonomyMode,
      updatedAt,
    };
  });

  const updateHarnessPolicy: WorkbenchService["Service"]["updateHarnessPolicy"] = Effect.fn(
    "WorkbenchService.updateHarnessPolicy",
  )(function* (input, options) {
    const callerKind = options?.callerKind ?? "client";
    if (callerKind !== "client") {
      return yield* humanClientAuthorizationError();
    }
    const project = yield* requireProject(input.projectId);
    yield* withSchema();

    const written = yield* aegisBridge
      .updatePolicyOverrides({
        workspaceRoot: project.workspaceRoot,
        callerKind,
        overrides: input.overrides,
      })
      .pipe(
        Effect.catchTags({
          AegisPolicyHumanOnlyError: () => Effect.fail(humanClientAuthorizationError()),
          AegisWorkspaceConfinementError: (err) =>
            Effect.fail(
              new WorkbenchRequestError({
                code: "policy_denied",
                message: err.message,
              }),
            ),
          AegisBridgeIoError: (err) =>
            Effect.fail(
              new WorkbenchRequestError({
                code: "internal_error",
                message: err.message,
              }),
            ),
        }),
      );

    const overridesJson = encodeHarnessOverrides(written.overrides);
    yield* sql`
      INSERT INTO workbench_project_modes (project_id, autonomy_mode, policy_overrides_json, updated_at)
      VALUES (${input.projectId}, 'assist', ${overridesJson}, ${written.updatedAt})
      ON CONFLICT(project_id) DO UPDATE SET
        policy_overrides_json = excluded.policy_overrides_json,
        updated_at = excluded.updated_at
    `.pipe(
      Effect.mapError(
        () =>
          new WorkbenchRequestError({
            code: "internal_error",
            message: "Failed to persist harness policy overrides in SQLite.",
          }),
      ),
    );

    return {
      projectId: input.projectId,
      overrides: written.overrides,
      updatedAt: written.updatedAt,
    };
  });

  const qualifyRuntime: WorkbenchService["Service"]["qualifyRuntime"] = Effect.fn(
    "WorkbenchService.qualifyRuntime",
  )(function* (input) {
    yield* requireProject(input.projectId);
    yield* withSchema();

    const instance = yield* providerInstances.getInstance(input.providerInstanceId);
    const providers = yield* providerRegistry.getProviders;
    const providerSnapshot = providers.find((p) => p.instanceId === input.providerInstanceId);

    const verifiedAt = DateTime.formatIso(yield* DateTime.now);
    const sandboxBackend = input.sandboxBackend ?? defaultSandboxBackendForPlatform(hostPlatform);

    let executablePath: string | null = null;
    let runtimeVersion: string | null = null;
    let binarySha256: string | null = null;
    let driver: ProviderDriverKind | undefined = instance?.driverKind;
    let status: RuntimeQualificationRecord["status"] = "unverified";
    let detail = "Provider instance was not registered.";

    if (providerSnapshot !== undefined) {
      if (driver === undefined) {
        const parsedDriver = decodeProviderDriverOption(providerSnapshot.driver);
        if (Option.isSome(parsedDriver)) driver = parsedDriver.value;
      }
      runtimeVersion =
        providerSnapshot.version && providerSnapshot.version.trim() !== ""
          ? providerSnapshot.version.trim()
          : null;
      if (providerSnapshot.enabled && providerSnapshot.installed) {
        status = "qualified";
        detail = `Provider '${providerSnapshot.instanceId}' is installed and enabled.`;
      } else if (!providerSnapshot.enabled) {
        status = "degraded";
        detail = `Provider '${providerSnapshot.instanceId}' is currently disabled.`;
      } else {
        status = "failed";
        detail =
          providerSnapshot.message ?? `Provider '${providerSnapshot.instanceId}' is not installed.`;
      }
    } else if (instance !== undefined) {
      status = instance.enabled ? "qualified" : "degraded";
      detail = instance.enabled
        ? `Provider instance '${input.providerInstanceId}' is active.`
        : `Provider instance '${input.providerInstanceId}' is disabled.`;
    } else if (String(input.providerInstanceId) === "devReplay") {
      status = "qualified";
      runtimeVersion = "builtin-replay";
      binarySha256 = NodeCrypto.createHash("sha256").update("legioncode:devReplay").digest("hex");
      detail = "Built-in deterministic Replay runtime qualified.";
    }

    if (executablePath !== null) {
      const bytesOpt = yield* fileSystem.readFile(executablePath).pipe(Effect.option);
      if (Option.isSome(bytesOpt)) {
        binarySha256 = NodeCrypto.createHash("sha256").update(bytesOpt.value).digest("hex");
      }
    }

    yield* sql`
      INSERT INTO workbench_qualifications (
        project_id, provider_instance_id, driver, executable_path, runtime_version,
        binary_sha256, sandbox_backend, status, detail, verified_at
      ) VALUES (
        ${input.projectId}, ${input.providerInstanceId}, ${driver ?? null},
        ${executablePath}, ${runtimeVersion}, ${binarySha256},
        ${sandboxBackend}, ${status}, ${detail}, ${verifiedAt}
      )
      ON CONFLICT(project_id, provider_instance_id) DO UPDATE SET
        driver = excluded.driver,
        executable_path = excluded.executable_path,
        runtime_version = excluded.runtime_version,
        binary_sha256 = excluded.binary_sha256,
        sandbox_backend = excluded.sandbox_backend,
        status = excluded.status,
        detail = excluded.detail,
        verified_at = excluded.verified_at
    `.pipe(
      Effect.mapError(
        () =>
          new WorkbenchRequestError({
            code: "internal_error",
            message: "Failed to persist runtime qualification receipt.",
          }),
      ),
    );

    return {
      providerInstanceId: input.providerInstanceId,
      ...(driver === undefined ? {} : { driver }),
      executablePath,
      runtimeVersion,
      binarySha256,
      sandboxBackend,
      status,
      detail,
      verifiedAt,
    };
  });

  const synthesizeLessonsFromWorkspace = Effect.fn(
    "WorkbenchService.synthesizeLessonsFromWorkspace",
  )(function* (projectId: ProjectId, workspaceRoot: string) {
    const inspection = yield* aegisBridge.inspectWorkspace(workspaceRoot).pipe(Effect.option);
    if (Option.isNone(inspection)) return;

    const now = DateTime.formatIso(yield* DateTime.now);
    const guardSnippet = buildHarnessGuardInstructions({ autonomyMode: "delegate" });

    for (const metric of inspection.value.recurringIncidents) {
      const lessonId = `lesson-aegis-${metric.ruleId.replace(/[^A-Za-z0-9._-]/gu, "-")}`;
      const title = `Codify recurring '${metric.ruleId}' PreToolUse ${metric.verdict} (${metric.count}x)`;
      const summary =
        metric.latestReason ??
        `Rule '${metric.ruleId}' triggered ${metric.count} times in .harness/metrics.jsonl.`;
      const proposedDiff = [
        "--- a/AGENTS.md",
        "+++ b/AGENTS.md",
        "@@ -1,0 +1,4 @@",
        `+## Harness Rule: ${metric.ruleId}`,
        `+- Triggered ${metric.count} times (${metric.verdict}).`,
        `+- Guidance: ${guardSnippet.split("\n")[1] ?? "Follow PreToolUse Do instead directives."}`,
      ].join("\n");
      const refsJson = encodeStringArray([".harness/metrics.jsonl"]);
      const incidentsJson = encodeStringArray(metric.incidentIds);

      yield* sql`
        INSERT INTO workbench_lessons (
          lesson_id, project_id, title, summary, target_kind, target_path, proposed_diff,
          source_refs_json, incident_ids_json, recurrence_count, status, created_at, updated_at
        ) VALUES (
          ${lessonId}, ${projectId}, ${title}, ${summary}, 'agents_md', 'AGENTS.md',
          ${proposedDiff}, ${refsJson}, ${incidentsJson}, ${metric.count}, 'proposed', ${now}, ${now}
        )
        ON CONFLICT(lesson_id) DO UPDATE SET
          recurrence_count = excluded.recurrence_count,
          incident_ids_json = excluded.incident_ids_json,
          updated_at = excluded.updated_at
        WHERE workbench_lessons.project_id = excluded.project_id
          AND workbench_lessons.status = 'proposed'
      `.pipe(Effect.ignore);
    }

    for (const bug of inspection.value.bugs) {
      if (bug.recurrenceCount < 2) continue;
      const lessonId = `lesson-bug-${bug.bugId.replace(/[^A-Za-z0-9._-]/gu, "-")}`;
      const refsJson = encodeStringArray([bug.relativePath]);
      const incidentsJson = encodeStringArray([bug.bugId]);
      const proposedDiff = [
        `--- a/AGENTS.md`,
        `+++ b/AGENTS.md`,
        `@@ -1,0 +1,3 @@`,
        `+## Prevent ${bug.bugId}: ${bug.title}`,
        `+- ${bug.summary || "Enforce regression sensor before completion."}`,
      ].join("\n");

      yield* sql`
        INSERT INTO workbench_lessons (
          lesson_id, project_id, title, summary, target_kind, target_path, proposed_diff,
          source_refs_json, incident_ids_json, recurrence_count, status, created_at, updated_at
        ) VALUES (
          ${lessonId}, ${projectId}, ${bug.title}, ${bug.summary}, 'agents_md', 'AGENTS.md',
          ${proposedDiff}, ${refsJson}, ${incidentsJson}, ${bug.recurrenceCount}, 'proposed', ${now}, ${now}
        )
        ON CONFLICT(lesson_id) DO NOTHING
      `.pipe(Effect.ignore);
    }
  });

  const listLessons: WorkbenchService["Service"]["listLessons"] = Effect.fn(
    "WorkbenchService.listLessons",
  )(function* (input) {
    const project = yield* requireProject(input.projectId);
    yield* withSchema();
    yield* synthesizeLessonsFromWorkspace(input.projectId, project.workspaceRoot);

    const statusFilter: LessonProposalStatus | null = input.status ?? null;
    const rows = yield* (
      statusFilter === null
        ? sql<LessonSqlRow>`
          SELECT lesson_id, project_id, title, summary, target_kind, target_path, proposed_diff,
                 source_refs_json, incident_ids_json, recurrence_count, status, resolved_by,
                 resolution_note, created_at, updated_at
          FROM workbench_lessons
          WHERE project_id = ${input.projectId}
          ORDER BY updated_at DESC, lesson_id ASC
        `
        : sql<LessonSqlRow>`
          SELECT lesson_id, project_id, title, summary, target_kind, target_path, proposed_diff,
                 source_refs_json, incident_ids_json, recurrence_count, status, resolved_by,
                 resolution_note, created_at, updated_at
          FROM workbench_lessons
          WHERE project_id = ${input.projectId} AND status = ${statusFilter}
          ORDER BY updated_at DESC, lesson_id ASC
        `
    ).pipe(
      Effect.mapError(
        () =>
          new WorkbenchRequestError({
            code: "internal_error",
            message: "Failed to list Codify lesson proposals.",
          }),
      ),
    );

    return {
      projectId: input.projectId,
      lessons: rows.map(rowToLessonProposal),
    };
  });

  const getLessonById = Effect.fn("WorkbenchService.getLessonById")(function* (
    projectId: ProjectId,
    lessonId: WorkbenchLessonId,
  ) {
    const rows = yield* sql<LessonSqlRow>`
      SELECT lesson_id, project_id, title, summary, target_kind, target_path, proposed_diff,
             source_refs_json, incident_ids_json, recurrence_count, status, resolved_by,
             resolution_note, created_at, updated_at
      FROM workbench_lessons
      WHERE project_id = ${projectId} AND lesson_id = ${lessonId}
    `.pipe(
      Effect.mapError(
        () =>
          new WorkbenchRequestError({
            code: "internal_error",
            message: `Failed to read lesson '${lessonId}'.`,
          }),
      ),
    );
    const first = rows[0];
    if (first === undefined) {
      return yield* new WorkbenchRequestError({
        code: "lesson_not_found",
        message: `Lesson '${lessonId}' was not found in project '${projectId}'.`,
      });
    }
    return rowToLessonProposal(first);
  });

  const proposeLesson: WorkbenchService["Service"]["proposeLesson"] = Effect.fn(
    "WorkbenchService.proposeLesson",
  )(function* (input) {
    yield* requireProject(input.projectId);
    yield* withSchema();
    if (!isValidWorkbenchRelativePath(input.targetPath)) {
      return yield* new WorkbenchRequestError({
        code: "invalid_input",
        message: `Lesson targetPath '${input.targetPath}' must be a safe relative path.`,
      });
    }

    const generatedUuid = yield* random.uuidV4();
    const lessonId = input.lessonId ?? WorkbenchLessonId.make(`lesson-${generatedUuid}`);
    const now = DateTime.formatIso(yield* DateTime.now);
    const refsJson = encodeStringArray(input.sourceRefs ?? []);
    const incidentsJson = encodeStringArray(input.incidentIds ?? []);
    const recurrenceCount = Math.max(1, Math.trunc(input.recurrenceCount ?? 1));

    yield* sql`
      INSERT INTO workbench_lessons (
        lesson_id, project_id, title, summary, target_kind, target_path, proposed_diff,
        source_refs_json, incident_ids_json, recurrence_count, status, created_at, updated_at
      ) VALUES (
        ${lessonId}, ${input.projectId}, ${input.title}, ${input.summary},
        ${input.targetKind}, ${input.targetPath}, ${input.proposedDiff},
        ${refsJson}, ${incidentsJson}, ${recurrenceCount}, 'proposed', ${now}, ${now}
      )
      ON CONFLICT(lesson_id) DO UPDATE SET
        title = excluded.title,
        summary = excluded.summary,
        target_kind = excluded.target_kind,
        target_path = excluded.target_path,
        proposed_diff = excluded.proposed_diff,
        source_refs_json = excluded.source_refs_json,
        incident_ids_json = excluded.incident_ids_json,
        recurrence_count = excluded.recurrence_count,
        updated_at = excluded.updated_at
      WHERE workbench_lessons.project_id = excluded.project_id
        AND workbench_lessons.status = 'proposed'
    `.pipe(
      Effect.mapError(
        () =>
          new WorkbenchRequestError({
            code: "internal_error",
            message: "Failed to record Codify lesson proposal.",
          }),
      ),
    );

    return yield* getLessonById(input.projectId, lessonId);
  });

  const applyLessonToWorkspace = Effect.fn("WorkbenchService.applyLessonToWorkspace")(function* (
    workspaceRoot: string,
    lesson: LessonProposal,
  ) {
    const confined = yield* ensureConfinedRelativeTarget({
      fileSystem,
      path,
      workspacePaths,
      workspaceRoot,
      relativePath: lesson.targetPath,
    });

    if (
      confined.relativePath.startsWith(".harness/") &&
      confined.relativePath !== ".harness/policy.json" &&
      !confined.relativePath.startsWith(".harness/hook_tests/")
    ) {
      return yield* new WorkbenchRequestError({
        code: "policy_denied",
        message: `Refusing to write protected harness file '${confined.relativePath}'.`,
      });
    }

    const parentDir = path.dirname(confined.absolutePath);
    yield* fileSystem.makeDirectory(parentDir, { recursive: true }).pipe(
      Effect.mapError(
        () =>
          new WorkbenchRequestError({
            code: "internal_error",
            message: `Failed to create parent directory for '${confined.relativePath}'.`,
          }),
      ),
    );

    // Extract added lines if `proposedDiff` is a unified diff, otherwise write/append proposed text cleanly.
    const rawPatch = lesson.proposedDiff;
    const isUnifiedDiff = rawPatch.includes("+++ ") && rawPatch.includes("@@");
    const renderedAddition = isUnifiedDiff
      ? rawPatch
          .split(/\r?\n/u)
          .filter((line) => line.startsWith("+") && !line.startsWith("+++"))
          .map((line) => line.slice(1))
          .join("\n")
      : rawPatch;

    const existing = yield* fileSystem
      .readFileString(confined.absolutePath)
      .pipe(Effect.orElseSucceed(() => ""));
    const nextContent =
      existing.trim() === ""
        ? `${renderedAddition.trimEnd()}\n`
        : existing.includes(renderedAddition.trim()) && renderedAddition.trim() !== ""
          ? existing
          : `${existing.trimEnd()}\n\n${renderedAddition.trimEnd()}\n`;

    yield* fileSystem.writeFileString(confined.absolutePath, nextContent).pipe(
      Effect.mapError(
        () =>
          new WorkbenchRequestError({
            code: "internal_error",
            message: `Failed to apply approved lesson to '${confined.relativePath}'.`,
          }),
      ),
    );
  });

  const resolveLesson: WorkbenchService["Service"]["resolveLesson"] = Effect.fn(
    "WorkbenchService.resolveLesson",
  )(function* (input, options) {
    const callerKind = options?.callerKind ?? "client";
    if (callerKind !== "client") {
      return yield* humanClientAuthorizationError();
    }
    const project = yield* requireProject(input.projectId);
    yield* withSchema();
    const existing = yield* getLessonById(input.projectId, input.lessonId);

    let nextStatus: LessonProposalStatus;
    switch (input.action) {
      case "approve": {
        if (existing.status !== "proposed" && existing.status !== "approved") {
          return yield* new WorkbenchRequestError({
            code: "invalid_state_transition",
            message: `Cannot approve lesson '${input.lessonId}' from status '${existing.status}'.`,
          });
        }
        nextStatus = "approved";
        break;
      }
      case "dismiss": {
        if (existing.status === "applied") {
          return yield* new WorkbenchRequestError({
            code: "invalid_state_transition",
            message: `Cannot dismiss already-applied lesson '${input.lessonId}'.`,
          });
        }
        nextStatus = "dismissed";
        break;
      }
      case "apply": {
        if (existing.status === "dismissed") {
          return yield* new WorkbenchRequestError({
            code: "invalid_state_transition",
            message: `Cannot apply dismissed lesson '${input.lessonId}'.`,
          });
        }
        if (existing.status !== "applied" && existing.proposedDiff.trim() !== "") {
          yield* applyLessonToWorkspace(project.workspaceRoot, existing);
        }
        nextStatus = "applied";
        break;
      }
    }

    const now = DateTime.formatIso(yield* DateTime.now);
    const resolvedBy = options?.resolvedBy ?? "client";
    const note = input.note ?? null;

    yield* sql`
      UPDATE workbench_lessons
      SET status = ${nextStatus},
          resolved_by = ${resolvedBy},
          resolution_note = ${note},
          updated_at = ${now}
      WHERE project_id = ${input.projectId} AND lesson_id = ${input.lessonId}
    `.pipe(
      Effect.mapError(
        () =>
          new WorkbenchRequestError({
            code: "internal_error",
            message: `Failed to update lesson '${input.lessonId}'.`,
          }),
      ),
    );

    const updated = yield* getLessonById(input.projectId, input.lessonId);
    return { lesson: updated };
  });

  const listArchives: WorkbenchService["Service"]["listArchives"] = Effect.fn(
    "WorkbenchService.listArchives",
  )(function* (input) {
    yield* requireProject(input.projectId);
    yield* withSchema();
    const cardFilter = input.cardId ?? null;
    const runFilter = input.runId ?? null;

    const rows = yield* sql<{
      readonly archive_id: string;
      readonly project_id: string;
      readonly card_id: string | null;
      readonly run_id: string | null;
      readonly manifest_digest: string;
      readonly bundle_path: string;
      readonly artifact_count: number;
      readonly archived_at: string;
    }>`
      SELECT archive_id, project_id, card_id, run_id, manifest_digest, bundle_path, artifact_count, archived_at
      FROM workbench_archives
      WHERE project_id = ${input.projectId}
        AND (${cardFilter} IS NULL OR card_id = ${cardFilter})
        AND (${runFilter} IS NULL OR run_id = ${runFilter})
      ORDER BY archived_at DESC, archive_id ASC
    `.pipe(
      Effect.mapError(
        () =>
          new WorkbenchRequestError({
            code: "internal_error",
            message: "Failed to list archived run bundles.",
          }),
      ),
    );

    return {
      projectId: input.projectId,
      archives: rows.map((row): ArchiveBundleRecord => ({
        archiveId: WorkbenchArchiveId.make(row.archive_id),
        projectId: ProjectId.make(row.project_id),
        cardId: row.card_id === null ? null : WorkflowCardId.make(row.card_id),
        runId: row.run_id,
        manifestDigest: row.manifest_digest,
        bundlePath: row.bundle_path,
        artifactCount: Math.max(0, Math.trunc(row.artifact_count)),
        archivedAt: row.archived_at,
      })),
    };
  });

  const archiveRun: WorkbenchService["Service"]["archiveRun"] = Effect.fn(
    "WorkbenchService.archiveRun",
  )(function* (input) {
    if (input.cardId === undefined && input.runId === undefined) {
      return yield* new WorkbenchRequestError({
        code: "invalid_input",
        message: "archiveRun requires at least one of cardId or runId.",
      });
    }
    const project = yield* requireProject(input.projectId);
    yield* withSchema();
    const contextPack = yield* getContextPack({
      projectId: input.projectId,
      ...(input.cardId === undefined ? {} : { cardId: input.cardId }),
      ...(input.runId === undefined ? {} : { runId: input.runId }),
    });

    const uuid = yield* random.uuidV4();
    const archiveId = WorkbenchArchiveId.make(`arch-${uuid}`);
    const sealed = yield* sealRunArchiveBundle({
      fileSystem,
      path,
      workspacePaths,
      workspaceRoot: project.workspaceRoot,
      archiveId,
      projectId: input.projectId,
      cardId: input.cardId ?? null,
      runId: input.runId ?? null,
      contextPack,
    });

    yield* sql`
      INSERT INTO workbench_archives (
        archive_id, project_id, card_id, run_id, manifest_digest, bundle_path, artifact_count, archived_at
      ) VALUES (
        ${sealed.archiveId}, ${sealed.projectId}, ${sealed.cardId}, ${sealed.runId},
        ${sealed.manifestDigest}, ${sealed.bundlePath}, ${sealed.artifactCount}, ${sealed.archivedAt}
      )
    `.pipe(
      Effect.mapError(
        () =>
          new WorkbenchRequestError({
            code: "internal_error",
            message: "Failed to persist archive bundle record.",
          }),
      ),
    );

    return sealed;
  });

  const importHermesYaml: WorkbenchService["Service"]["importHermesYaml"] = Effect.fn(
    "WorkbenchService.importHermesYaml",
  )(function* (input) {
    const project = yield* requireProject(input.projectId);
    const compiled = yield* compileHermesYaml(input);

    if (input.dryRun === true) {
      return {
        ...compiled,
        saved: false,
      };
    }

    const relativeDest = compiled.fileName.startsWith(".legion/workflows/")
      ? compiled.fileName
      : `.legion/workflows/${compiled.fileName}`;
    const confined = yield* ensureConfinedRelativeTarget({
      fileSystem,
      path,
      workspacePaths,
      workspaceRoot: project.workspaceRoot,
      relativePath: relativeDest,
    });

    yield* fileSystem.makeDirectory(path.dirname(confined.absolutePath), { recursive: true }).pipe(
      Effect.mapError(
        () =>
          new WorkbenchRequestError({
            code: "internal_error",
            message: `Failed to create workflow directory for '${relativeDest}'.`,
          }),
      ),
    );
    yield* fileSystem
      .writeFileString(confined.absolutePath, `${input.yamlSource.trimEnd()}\n`)
      .pipe(
        Effect.mapError(
          () =>
            new WorkbenchRequestError({
              code: "internal_error",
              message: `Failed to write imported Hermes YAML to '${relativeDest}'.`,
            }),
        ),
      );

    return {
      ...compiled,
      saved: true,
    };
  });

  return WorkbenchService.of({
    getContextPack,
    refreshContextPack,
    getHarnessHealth,
    setAutonomyMode,
    updateHarnessPolicy,
    qualifyRuntime,
    listLessons,
    proposeLesson,
    resolveLesson,
    listArchives,
    archiveRun,
    importHermesYaml,
  });
});

export const layerWithoutDependencies = Layer.effect(WorkbenchService, make);

export const layer = layerWithoutDependencies.pipe(
  Layer.provide(AegisBridgeService.layer),
  Layer.provide(WorkspacePaths.layer),
);
