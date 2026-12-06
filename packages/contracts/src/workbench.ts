import * as Schema from "effect/Schema";

import {
  IsoDateTime,
  NonNegativeInt,
  PositiveInt,
  ProjectId,
  TrimmedNonEmptyString,
} from "./baseSchemas.ts";
import { ProviderDriverKind, ProviderInstanceId } from "./providerInstance.ts";
import { WorkflowCardId } from "./workflowBoard.ts";

const WORKBENCH_RELATIVE_PATH_MAX_CHARS = 256;

export function isValidWorkbenchRelativePath(raw: string): boolean {
  const trimmed = raw.trim();
  if (trimmed.length === 0 || trimmed.length > WORKBENCH_RELATIVE_PATH_MAX_CHARS) {
    return false;
  }
  if (
    trimmed.includes("\0") ||
    trimmed.includes("\\") ||
    trimmed.includes(":") ||
    trimmed.startsWith("/")
  ) {
    return false;
  }
  return trimmed.split("/").every((seg) => seg.length > 0 && seg !== "." && seg !== "..");
}

export const WorkbenchRelativePath = TrimmedNonEmptyString.check(
  Schema.makeFilter(isValidWorkbenchRelativePath, {
    expected: "a safe relative workspace path without traversal or root/drive prefixes",
  }),
);
export type WorkbenchRelativePath = typeof WorkbenchRelativePath.Type;

export const WorkbenchLessonId = TrimmedNonEmptyString.pipe(Schema.brand("WorkbenchLessonId"));
export type WorkbenchLessonId = typeof WorkbenchLessonId.Type;

export const WorkbenchArchiveId = TrimmedNonEmptyString.pipe(Schema.brand("WorkbenchArchiveId"));
export type WorkbenchArchiveId = typeof WorkbenchArchiveId.Type;

export const AutonomyMode = Schema.Literals(["manual", "assist", "delegate", "automate"]);
export type AutonomyMode = typeof AutonomyMode.Type;

export const HumanGateCategory = Schema.Literals([
  "auth",
  "payments",
  "permissions",
  "destructive_migrations",
  "delivery_ship",
  "codify_promote",
]);
export type HumanGateCategory = typeof HumanGateCategory.Type;

export const ContextPackReport = Schema.Struct({
  repoMapPath: Schema.NullOr(TrimmedNonEmptyString),
  repoMapLines: NonNegativeInt,
  repoMapWithinBudget: Schema.Boolean,
  skillsLoaded: Schema.Array(TrimmedNonEmptyString),
  exposedMcpToolsCount: NonNegativeInt,
  baselineDigest: Schema.NullOr(TrimmedNonEmptyString),
  staleSources: Schema.Array(TrimmedNonEmptyString),
  poisoningWarnings: Schema.Array(TrimmedNonEmptyString),
  projectId: Schema.optionalKey(ProjectId),
  cardId: Schema.optionalKey(WorkflowCardId),
  runId: Schema.optionalKey(TrimmedNonEmptyString),
  generatedAt: Schema.optionalKey(IsoDateTime),
});
export type ContextPackReport = typeof ContextPackReport.Type;

export const HarnessRuleVerdict = Schema.Literals(["allow", "ask", "deny", "off"]);
export type HarnessRuleVerdict = typeof HarnessRuleVerdict.Type;

export const HarnessRuleOverride = Schema.Struct({
  ruleId: TrimmedNonEmptyString,
  verdict: HarnessRuleVerdict,
  pattern: Schema.NullOr(TrimmedNonEmptyString),
  reason: Schema.NullOr(Schema.String),
});
export type HarnessRuleOverride = typeof HarnessRuleOverride.Type;

export const SensorKind = Schema.Literals(["computational", "inferential"]);
export type SensorKind = typeof SensorKind.Type;

export const SensorStatus = Schema.Literals([
  "idle",
  "running",
  "passed",
  "failed",
  "skipped",
  "unavailable",
]);
export type SensorStatus = typeof SensorStatus.Type;

export const SensorSummary = Schema.Struct({
  sensorId: TrimmedNonEmptyString,
  label: TrimmedNonEmptyString,
  kind: SensorKind,
  status: SensorStatus,
  passCount: NonNegativeInt,
  failCount: NonNegativeInt,
  lastRunAt: Schema.NullOr(IsoDateTime),
  detail: Schema.NullOr(Schema.String),
});
export type SensorSummary = typeof SensorSummary.Type;

export const AegisCanaryState = Schema.Literals([
  "healthy",
  "degraded",
  "uninitialized",
  "unavailable",
]);
export type AegisCanaryState = typeof AegisCanaryState.Type;

export const AegisCanaryStatus = Schema.Struct({
  available: Schema.Boolean,
  initialized: Schema.Boolean,
  state: AegisCanaryState,
  cliVersion: Schema.NullOr(TrimmedNonEmptyString),
  policyPath: Schema.NullOr(TrimmedNonEmptyString),
  totalChecks: NonNegativeInt,
  passedChecks: NonNegativeInt,
  deniedIncidents: NonNegativeInt,
  askedIncidents: NonNegativeInt,
  checkedAt: Schema.NullOr(IsoDateTime),
  message: Schema.NullOr(Schema.String),
});
export type AegisCanaryStatus = typeof AegisCanaryStatus.Type;

export const SandboxBackend = Schema.Literals(["bwrap", "seatbelt", "docker", "copy"]);
export type SandboxBackend = typeof SandboxBackend.Type;

export const QualificationStatus = Schema.Literals([
  "qualified",
  "degraded",
  "failed",
  "unverified",
]);
export type QualificationStatus = typeof QualificationStatus.Type;

export const RuntimeQualificationRecord = Schema.Struct({
  providerInstanceId: ProviderInstanceId,
  driver: Schema.optionalKey(ProviderDriverKind),
  executablePath: Schema.NullOr(TrimmedNonEmptyString),
  runtimeVersion: Schema.NullOr(TrimmedNonEmptyString),
  binarySha256: Schema.NullOr(TrimmedNonEmptyString),
  sandboxBackend: SandboxBackend,
  status: QualificationStatus,
  detail: Schema.optionalKey(Schema.String),
  verifiedAt: IsoDateTime,
});
export type RuntimeQualificationRecord = typeof RuntimeQualificationRecord.Type;

export const HarnessHealthReport = Schema.Struct({
  projectId: ProjectId,
  autonomyMode: AutonomyMode,
  harnessPresent: Schema.Boolean,
  policyOverrides: Schema.Array(HarnessRuleOverride),
  canary: AegisCanaryStatus,
  qualifications: Schema.Array(RuntimeQualificationRecord),
  computationalSensors: Schema.Array(SensorSummary),
  inferentialSensors: Schema.Array(SensorSummary),
  activeHumanGates: Schema.Array(HumanGateCategory),
  generatedAt: IsoDateTime,
});
export type HarnessHealthReport = typeof HarnessHealthReport.Type;

export const LessonProposalStatus = Schema.Literals([
  "proposed",
  "approved",
  "dismissed",
  "applied",
]);
export type LessonProposalStatus = typeof LessonProposalStatus.Type;

export const LessonTargetKind = Schema.Literals([
  "agents_md",
  "oxlint_rule",
  "aegis_policy",
  "aegis_fixture",
  "skill",
  "eval_case",
]);
export type LessonTargetKind = typeof LessonTargetKind.Type;

export const LessonResolutionAction = Schema.Literals(["approve", "dismiss", "apply"]);
export type LessonResolutionAction = typeof LessonResolutionAction.Type;

export const LessonProposal = Schema.Struct({
  lessonId: WorkbenchLessonId,
  projectId: Schema.optionalKey(ProjectId),
  title: TrimmedNonEmptyString,
  summary: Schema.String,
  targetKind: LessonTargetKind,
  targetPath: WorkbenchRelativePath,
  proposedDiff: Schema.String,
  sourceRefs: Schema.Array(TrimmedNonEmptyString),
  incidentIds: Schema.Array(TrimmedNonEmptyString),
  recurrenceCount: PositiveInt,
  status: LessonProposalStatus,
  resolvedBy: Schema.optionalKey(TrimmedNonEmptyString),
  resolutionNote: Schema.optionalKey(Schema.String),
  createdAt: IsoDateTime,
  updatedAt: IsoDateTime,
});
export type LessonProposal = typeof LessonProposal.Type;

export const ArchiveBundleRecord = Schema.Struct({
  archiveId: WorkbenchArchiveId,
  projectId: ProjectId,
  cardId: Schema.NullOr(WorkflowCardId),
  runId: Schema.NullOr(TrimmedNonEmptyString),
  manifestDigest: TrimmedNonEmptyString,
  bundlePath: WorkbenchRelativePath,
  artifactCount: NonNegativeInt,
  archivedAt: IsoDateTime,
}).check(
  Schema.makeFilter((record) => record.cardId !== null || record.runId !== null, {
    expected: "an archive bundle bound to a non-null `cardId` or `runId`",
  }),
);
export type ArchiveBundleRecord = typeof ArchiveBundleRecord.Type;

export const HermesYamlNodeKind = Schema.Literals([
  "pass",
  "switch",
  "agent_task",
  "wait",
  "parallel",
  "join",
  "subworkflow",
  "fail",
]);
export type HermesYamlNodeKind = typeof HermesYamlNodeKind.Type;

export const HermesYamlNodeSummary = Schema.Struct({
  nodeId: TrimmedNonEmptyString,
  kind: HermesYamlNodeKind,
  goalMode: Schema.Boolean,
  goalMaxTurns: Schema.NullOr(PositiveInt),
});
export type HermesYamlNodeSummary = typeof HermesYamlNodeSummary.Type;

export const HermesYamlImportInput = Schema.Struct({
  projectId: ProjectId,
  fileName: WorkbenchRelativePath,
  yamlSource: TrimmedNonEmptyString,
  dryRun: Schema.optionalKey(Schema.Boolean),
});
export type HermesYamlImportInput = typeof HermesYamlImportInput.Type;

export const HermesYamlImportResult = Schema.Struct({
  projectId: ProjectId,
  fileName: WorkbenchRelativePath,
  workflowName: TrimmedNonEmptyString,
  version: PositiveInt,
  triggers: Schema.Array(TrimmedNonEmptyString),
  nodes: Schema.Array(HermesYamlNodeSummary),
  saved: Schema.Boolean,
  warnings: Schema.Array(Schema.String),
});
export type HermesYamlImportResult = typeof HermesYamlImportResult.Type;

export const WorkbenchGetContextPackInput = Schema.Struct({
  projectId: ProjectId,
  cardId: Schema.optionalKey(WorkflowCardId),
  runId: Schema.optionalKey(TrimmedNonEmptyString),
});
export type WorkbenchGetContextPackInput = typeof WorkbenchGetContextPackInput.Type;

export const WorkbenchRefreshContextPackInput = Schema.Struct({
  projectId: ProjectId,
  cardId: Schema.optionalKey(WorkflowCardId),
  runId: Schema.optionalKey(TrimmedNonEmptyString),
  repoMapBudgetLines: Schema.optionalKey(PositiveInt),
});
export type WorkbenchRefreshContextPackInput = typeof WorkbenchRefreshContextPackInput.Type;

export const WorkbenchGetHarnessHealthInput = Schema.Struct({
  projectId: ProjectId,
  cardId: Schema.optionalKey(WorkflowCardId),
});
export type WorkbenchGetHarnessHealthInput = typeof WorkbenchGetHarnessHealthInput.Type;

export const WorkbenchSetAutonomyModeInput = Schema.Struct({
  projectId: ProjectId,
  autonomyMode: AutonomyMode,
});
export type WorkbenchSetAutonomyModeInput = typeof WorkbenchSetAutonomyModeInput.Type;

export const WorkbenchSetAutonomyModeResult = Schema.Struct({
  projectId: ProjectId,
  autonomyMode: AutonomyMode,
  updatedAt: IsoDateTime,
});
export type WorkbenchSetAutonomyModeResult = typeof WorkbenchSetAutonomyModeResult.Type;

export const WorkbenchUpdateHarnessPolicyInput = Schema.Struct({
  projectId: ProjectId,
  overrides: Schema.Array(HarnessRuleOverride),
});
export type WorkbenchUpdateHarnessPolicyInput = typeof WorkbenchUpdateHarnessPolicyInput.Type;

export const WorkbenchUpdateHarnessPolicyResult = Schema.Struct({
  projectId: ProjectId,
  overrides: Schema.Array(HarnessRuleOverride),
  updatedAt: IsoDateTime,
});
export type WorkbenchUpdateHarnessPolicyResult = typeof WorkbenchUpdateHarnessPolicyResult.Type;

export const WorkbenchQualifyRuntimeInput = Schema.Struct({
  projectId: ProjectId,
  providerInstanceId: ProviderInstanceId,
  sandboxBackend: Schema.optionalKey(SandboxBackend),
});
export type WorkbenchQualifyRuntimeInput = typeof WorkbenchQualifyRuntimeInput.Type;

export const WorkbenchListLessonsInput = Schema.Struct({
  projectId: ProjectId,
  status: Schema.optionalKey(LessonProposalStatus),
});
export type WorkbenchListLessonsInput = typeof WorkbenchListLessonsInput.Type;

export const WorkbenchListLessonsResult = Schema.Struct({
  projectId: ProjectId,
  lessons: Schema.Array(LessonProposal),
});
export type WorkbenchListLessonsResult = typeof WorkbenchListLessonsResult.Type;

export const WorkbenchProposeLessonInput = Schema.Struct({
  projectId: ProjectId,
  lessonId: Schema.optionalKey(WorkbenchLessonId),
  title: TrimmedNonEmptyString,
  summary: Schema.String,
  targetKind: LessonTargetKind,
  targetPath: WorkbenchRelativePath,
  proposedDiff: Schema.String,
  sourceRefs: Schema.optionalKey(Schema.Array(TrimmedNonEmptyString)),
  incidentIds: Schema.optionalKey(Schema.Array(TrimmedNonEmptyString)),
  recurrenceCount: Schema.optionalKey(PositiveInt),
});
export type WorkbenchProposeLessonInput = typeof WorkbenchProposeLessonInput.Type;

export const WorkbenchResolveLessonInput = Schema.Struct({
  projectId: ProjectId,
  lessonId: WorkbenchLessonId,
  action: LessonResolutionAction,
  note: Schema.optionalKey(TrimmedNonEmptyString),
});
export type WorkbenchResolveLessonInput = typeof WorkbenchResolveLessonInput.Type;

export const WorkbenchResolveLessonResult = Schema.Struct({
  lesson: LessonProposal,
});
export type WorkbenchResolveLessonResult = typeof WorkbenchResolveLessonResult.Type;

export const WorkbenchListArchivesInput = Schema.Struct({
  projectId: ProjectId,
  cardId: Schema.optionalKey(WorkflowCardId),
  runId: Schema.optionalKey(TrimmedNonEmptyString),
});
export type WorkbenchListArchivesInput = typeof WorkbenchListArchivesInput.Type;

export const WorkbenchListArchivesResult = Schema.Struct({
  projectId: ProjectId,
  archives: Schema.Array(ArchiveBundleRecord),
});
export type WorkbenchListArchivesResult = typeof WorkbenchListArchivesResult.Type;

export const WorkbenchArchiveRunInput = Schema.Struct({
  projectId: ProjectId,
  cardId: Schema.optionalKey(WorkflowCardId),
  runId: Schema.optionalKey(TrimmedNonEmptyString),
}).check(
  Schema.makeFilter((input) => input.cardId !== undefined || input.runId !== undefined, {
    expected: "at least one of `cardId` or `runId`",
  }),
);
export type WorkbenchArchiveRunInput = typeof WorkbenchArchiveRunInput.Type;

export const WorkbenchRequestErrorCode = Schema.Literals([
  "project_not_found",
  "card_not_found",
  "run_not_found",
  "lesson_not_found",
  "archive_not_found",
  "invalid_state_transition",
  "human_gate_required",
  "qualification_failed",
  "policy_denied",
  "yaml_parse_error",
  "invalid_input",
  "internal_error",
]);
export type WorkbenchRequestErrorCode = typeof WorkbenchRequestErrorCode.Type;

export class WorkbenchRequestError extends Schema.TaggedError<WorkbenchRequestError>()(
  "WorkbenchRequestError",
  {
    code: WorkbenchRequestErrorCode,
    message: Schema.String,
  },
) {}
