import {
  type AegisCanaryState,
  type ArchiveBundleRecord,
  type AutonomyMode,
  type ContextPackReport,
  type HarnessHealthReport,
  type HarnessRuleVerdict,
  type HumanGateCategory,
  type LessonProposal,
  type LessonProposalStatus,
  type LessonResolutionAction,
  type LessonTargetKind,
  type QualificationStatus,
  type SandboxBackend,
  type SensorStatus,
  type SensorSummary,
  type ServerSettings,
  WorkbenchRequestError,
  isValidWorkbenchRelativePath,
} from "@legioncode/contracts";
import * as Schema from "effect/Schema";
import { mFallback, msg } from "gt-i18n";
import type { MFunctionType } from "gt-i18n/types";

import { errorDisplayMessage } from "./errors/translatable.ts";

export { isValidWorkbenchRelativePath };

export const AUTONOMY_MODES: readonly AutonomyMode[] = ["manual", "assist", "delegate", "automate"];

export const HUMAN_GATE_CATEGORIES: readonly HumanGateCategory[] = [
  "auth",
  "payments",
  "permissions",
  "destructive_migrations",
  "delivery_ship",
  "codify_promote",
];

export const WORKBENCH_LAYERS = ["overview", "loops", "harness", "codify"] as const;
export type WorkbenchLayer = (typeof WORKBENCH_LAYERS)[number];

export const CONTEXT_PACK_DEFAULT_BUDGET_LINES = 150;

export type WorkbenchAvailability =
  | "enabled"
  | "loading"
  | "disconnected"
  | "unsupported"
  | "labs-disabled";

export interface WorkbenchGatingInput {
  readonly settings?:
    | (Pick<ServerSettings, "workflowsEnabled"> & {
        readonly workflowsEnabled?: boolean | undefined;
      })
    | null
    | undefined;
  readonly capabilities?:
    | {
        readonly harnessWorkbench?: boolean | undefined;
        readonly projectWorkflowBoard?: boolean | undefined;
      }
    | null
    | undefined;
}

export function isHarnessWorkbenchSupported(
  capabilities?: WorkbenchGatingInput["capabilities"],
): boolean {
  return capabilities?.harnessWorkbench === true;
}

export function isHarnessWorkbenchEnabled(input: WorkbenchGatingInput): boolean {
  return (
    input.settings?.workflowsEnabled === true && isHarnessWorkbenchSupported(input.capabilities)
  );
}

export function harnessWorkbenchAvailability(
  input: WorkbenchGatingInput & {
    readonly connected: boolean;
    readonly configLoaded?: boolean | undefined;
  },
): WorkbenchAvailability {
  if (!input.connected) return "disconnected";
  if (input.configLoaded === false) return "loading";
  if (!isHarnessWorkbenchSupported(input.capabilities)) return "unsupported";
  if (input.settings?.workflowsEnabled !== true) return "labs-disabled";
  return "enabled";
}

export interface WorkbenchAvailabilityNotice {
  readonly title: string;
  readonly description: string;
  readonly action?: "open-labs-settings";
}

export function harnessWorkbenchAvailabilityNotice(
  availability: WorkbenchAvailability,
  resolve: MFunctionType = mFallback,
): WorkbenchAvailabilityNotice | null {
  switch (availability) {
    case "enabled":
      return null;
    case "loading":
      return {
        title: resolve(msg("Loading harness workbench...")),
        description: resolve(msg("Checking server harness and workbench capabilities.")),
      };
    case "disconnected":
      return {
        title: resolve(msg("Environment is not connected")),
        description: resolve(msg("Connect this environment to inspect harness health and loops.")),
      };
    case "unsupported":
      return {
        title: resolve(msg("Harness workbench is not supported")),
        description: resolve(
          msg("This server does not advertise four-layer harness workbench support yet."),
        ),
      };
    case "labs-disabled":
      return {
        title: resolve(msg("Workflows are off")),
        description: resolve(
          msg("Enable Workflows in Settings -> Labs to use the harness workbench."),
        ),
        action: "open-labs-settings",
      };
  }
}

export function workbenchLayerLabel(
  layer: WorkbenchLayer,
  resolve: MFunctionType = mFallback,
): string {
  switch (layer) {
    case "overview":
      return resolve(msg("Overview & Control", { $context: "workbench layer tab" }));
    case "loops":
      return resolve(msg("Loop DAG & Runs", { $context: "workbench layer tab" }));
    case "harness":
      return resolve(msg("Harness & Context", { $context: "workbench layer tab" }));
    case "codify":
      return resolve(msg("Codify & Archive", { $context: "workbench layer tab" }));
  }
}

export function autonomyModeLabel(mode: AutonomyMode, resolve: MFunctionType = mFallback): string {
  switch (mode) {
    case "manual":
      return resolve(msg("Manual", { $context: "workbench autonomy mode" }));
    case "assist":
      return resolve(msg("Assist", { $context: "workbench autonomy mode" }));
    case "delegate":
      return resolve(msg("Delegate", { $context: "workbench autonomy mode" }));
    case "automate":
      return resolve(msg("Automate", { $context: "workbench autonomy mode" }));
  }
}

export function autonomyModeDescription(
  mode: AutonomyMode,
  resolve: MFunctionType = mFallback,
): string {
  switch (mode) {
    case "manual":
      return resolve(msg("Human-directed edits only. Agent MCP tools are off."));
    case "assist":
      return resolve(
        msg("Read-only inspection and proposals. Agents cannot mutate workspace files."),
      );
    case "delegate":
      return resolve(msg("Scoped task execution within contract paths, stopping at human gates."));
    case "automate":
      return resolve(
        msg(
          "Bounded Planner -> Generator -> Evaluator loops on qualified runtimes with blast-radius gates.",
        ),
      );
  }
}

export type WorkbenchTone = "neutral" | "info" | "success" | "warning" | "error";

export function autonomyModeTone(mode: AutonomyMode): WorkbenchTone {
  switch (mode) {
    case "manual":
      return "neutral";
    case "assist":
      return "info";
    case "delegate":
      return "success";
    case "automate":
      return "warning";
  }
}

export function humanGateCategoryLabel(
  category: HumanGateCategory,
  resolve: MFunctionType = mFallback,
): string {
  switch (category) {
    case "auth":
      return resolve(msg("Auth & credentials", { $context: "human gate category" }));
    case "payments":
      return resolve(msg("Payments & billing", { $context: "human gate category" }));
    case "permissions":
      return resolve(msg("Permissions & harness policy", { $context: "human gate category" }));
    case "destructive_migrations":
      return resolve(msg("Destructive migrations", { $context: "human gate category" }));
    case "delivery_ship":
      return resolve(msg("Delivery approval", { $context: "human gate category" }));
    case "codify_promote":
      return resolve(msg("Codify promotion", { $context: "human gate category" }));
  }
}

export function humanGateCategoryDescription(
  category: HumanGateCategory,
  resolve: MFunctionType = mFallback,
): string {
  switch (category) {
    case "auth":
      return resolve(
        msg(
          "Touches authentication, credentials, tokens, or login boundaries. Human review required.",
        ),
      );
    case "payments":
      return resolve(
        msg(
          "Touches billing, checkout, subscriptions, or payment processing. Human review required.",
        ),
      );
    case "permissions":
      return resolve(
        msg("Touches RBAC, capabilities, or .harness policy controls. Human review required."),
      );
    case "destructive_migrations":
      return resolve(
        msg("Touches schema migrations or irreversible data operations. Human review required."),
      );
    case "delivery_ship":
      return resolve(msg("Requires an authenticated operator receipt before shipping or merging."));
    case "codify_promote":
      return resolve(
        msg(
          "Requires explicit operator approval before applying rules to AGENTS.md, lint, or policy.",
        ),
      );
  }
}

export function humanGateBadgeTone(category: HumanGateCategory): "warning" | "error" | "info" {
  switch (category) {
    case "auth":
    case "payments":
    case "permissions":
    case "destructive_migrations":
      return "error";
    case "delivery_ship":
    case "codify_promote":
      return "warning";
  }
}

function pathSegmentMatchesAny(normalizedPath: string, needles: ReadonlySet<string>): boolean {
  return normalizedPath
    .split(/[/.\-_]+/)
    .some((segment) => segment.length > 0 && needles.has(segment));
}

const AUTH_NEEDLES = new Set([
  "auth",
  "login",
  "oauth",
  "jwt",
  "passkey",
  "sso",
  "credential",
  "secrets",
]);
const PAYMENT_NEEDLES = new Set([
  "payment",
  "payments",
  "billing",
  "stripe",
  "invoice",
  "checkout",
  "subscription",
]);
const PERMISSION_NEEDLES = new Set([
  "permission",
  "permissions",
  "rbac",
  "acl",
  "policy",
  "capabilities",
]);
const MIGRATION_NEEDLES = new Set(["migration", "migrations", "drop", "truncate", "destructive"]);

/**
 * Classify workspace paths and explicit gates into deduplicated blast-radius human gate categories.
 */
export function detectTouchedHumanGates(
  paths: ReadonlyArray<string>,
  explicitGates: ReadonlyArray<HumanGateCategory> = [],
): ReadonlyArray<HumanGateCategory> {
  const found: HumanGateCategory[] = [];
  const addUnique = (category: HumanGateCategory) => {
    if (!found.includes(category)) {
      found.push(category);
    }
  };

  for (const gate of explicitGates) {
    addUnique(gate);
  }

  for (const rawPath of paths) {
    const norm = rawPath.trim().replaceAll("\\", "/").toLowerCase();
    if (norm.length === 0) continue;
    if (pathSegmentMatchesAny(norm, AUTH_NEEDLES)) {
      addUnique("auth");
    }
    if (pathSegmentMatchesAny(norm, PAYMENT_NEEDLES)) {
      addUnique("payments");
    }
    if (
      norm === ".harness" ||
      norm.startsWith(".harness/") ||
      pathSegmentMatchesAny(norm, PERMISSION_NEEDLES)
    ) {
      addUnique("permissions");
    }
    if (norm.includes("drop_table") || pathSegmentMatchesAny(norm, MIGRATION_NEEDLES)) {
      addUnique("destructive_migrations");
    }
  }

  return found;
}

export type ContextPackHealthStatus = "healthy" | "warning" | "critical";

export interface ContextPackHealthSummary {
  readonly status: ContextPackHealthStatus;
  readonly repoMapLines: number;
  readonly budgetLines: number;
  readonly lineUsageRatio: number;
  readonly overBudgetLines: number;
  readonly skillsCount: number;
  readonly exposedMcpToolsCount: number;
  readonly staleCount: number;
  readonly poisoningCount: number;
  readonly issueCount: number;
}

export function summarizeContextPackHealth(
  report: ContextPackReport,
  budgetLines: number = CONTEXT_PACK_DEFAULT_BUDGET_LINES,
): ContextPackHealthSummary {
  const effectiveBudget = Math.max(1, budgetLines);
  const overBudgetLines = report.repoMapWithinBudget
    ? Math.max(0, report.repoMapLines - effectiveBudget)
    : Math.max(1, report.repoMapLines - effectiveBudget);
  const staleCount = report.staleSources.length;
  const poisoningCount = report.poisoningWarnings.length;
  const issueCount = (overBudgetLines > 0 ? 1 : 0) + staleCount + poisoningCount;

  const status: ContextPackHealthStatus =
    poisoningCount > 0
      ? "critical"
      : !report.repoMapWithinBudget || overBudgetLines > 0 || staleCount > 0
        ? "warning"
        : "healthy";

  return {
    status,
    repoMapLines: report.repoMapLines,
    budgetLines: effectiveBudget,
    lineUsageRatio: Math.min(2, report.repoMapLines / effectiveBudget),
    overBudgetLines,
    skillsCount: report.skillsLoaded.length,
    exposedMcpToolsCount: report.exposedMcpToolsCount,
    staleCount,
    poisoningCount,
    issueCount,
  };
}

export function contextPackHealthLabel(
  status: ContextPackHealthStatus,
  resolve: MFunctionType = mFallback,
): string {
  switch (status) {
    case "healthy":
      return resolve(msg("Healthy", { $context: "context pack health status" }));
    case "warning":
      return resolve(msg("Needs attention", { $context: "context pack health status" }));
    case "critical":
      return resolve(msg("Poisoning risk", { $context: "context pack health status" }));
  }
}

export interface GroupedHarnessSensors {
  readonly computational: ReadonlyArray<SensorSummary>;
  readonly inferential: ReadonlyArray<SensorSummary>;
  readonly computationalPassed: number;
  readonly computationalFailed: number;
  readonly computationalTotal: number;
  readonly inferentialPassed: number;
  readonly inferentialFailed: number;
  readonly inferentialTotal: number;
  readonly hasBlockingComputationalFailure: boolean;
  readonly overallStatus: "healthy" | "running" | "degraded" | "failed" | "idle";
}

export function groupHarnessSensors(
  report: Pick<HarnessHealthReport, "computationalSensors" | "inferentialSensors">,
): GroupedHarnessSensors {
  const computational = [
    ...report.computationalSensors,
    ...report.inferentialSensors.filter((sensor) => sensor.kind === "computational"),
  ].filter((sensor) => sensor.kind === "computational");
  const inferential = [
    ...report.inferentialSensors,
    ...report.computationalSensors.filter((sensor) => sensor.kind === "inferential"),
  ].filter((sensor) => sensor.kind === "inferential");

  const computationalPassed = computational.filter((sensor) => sensor.status === "passed").length;
  const computationalFailed = computational.filter((sensor) => sensor.status === "failed").length;
  const inferentialPassed = inferential.filter((sensor) => sensor.status === "passed").length;
  const inferentialFailed = inferential.filter((sensor) => sensor.status === "failed").length;
  const all = [...computational, ...inferential];
  const anyRunning = all.some((sensor) => sensor.status === "running");

  const overallStatus: GroupedHarnessSensors["overallStatus"] =
    computationalFailed > 0
      ? "failed"
      : anyRunning
        ? "running"
        : inferentialFailed > 0
          ? "degraded"
          : computationalPassed > 0 || inferentialPassed > 0
            ? "healthy"
            : "idle";

  return {
    computational,
    inferential,
    computationalPassed,
    computationalFailed,
    computationalTotal: computational.length,
    inferentialPassed,
    inferentialFailed,
    inferentialTotal: inferential.length,
    hasBlockingComputationalFailure: computationalFailed > 0,
    overallStatus,
  };
}

export function sensorStatusLabel(
  status: SensorStatus,
  resolve: MFunctionType = mFallback,
): string {
  switch (status) {
    case "idle":
      return resolve(msg("Idle", { $context: "harness sensor status" }));
    case "running":
      return resolve(msg("Running", { $context: "harness sensor status" }));
    case "passed":
      return resolve(msg("Passed", { $context: "harness sensor status" }));
    case "failed":
      return resolve(msg("Failed", { $context: "harness sensor status" }));
    case "skipped":
      return resolve(msg("Skipped", { $context: "harness sensor status" }));
    case "unavailable":
      return resolve(msg("Unavailable", { $context: "harness sensor status" }));
  }
}

export function canaryStateLabel(
  state: AegisCanaryState,
  resolve: MFunctionType = mFallback,
): string {
  switch (state) {
    case "healthy":
      return resolve(msg("Healthy", { $context: "aegis canary state" }));
    case "degraded":
      return resolve(msg("Degraded", { $context: "aegis canary state" }));
    case "uninitialized":
      return resolve(msg("Not initialized", { $context: "aegis canary state" }));
    case "unavailable":
      return resolve(msg("CLI unavailable", { $context: "aegis canary state" }));
  }
}

export function qualificationStatusLabel(
  status: QualificationStatus,
  resolve: MFunctionType = mFallback,
): string {
  switch (status) {
    case "qualified":
      return resolve(msg("Qualified", { $context: "runtime qualification status" }));
    case "degraded":
      return resolve(msg("Degraded", { $context: "runtime qualification status" }));
    case "failed":
      return resolve(msg("Failed", { $context: "runtime qualification status" }));
    case "unverified":
      return resolve(msg("Unverified", { $context: "runtime qualification status" }));
  }
}

export function sandboxBackendLabel(
  backend: SandboxBackend,
  resolve: MFunctionType = mFallback,
): string {
  switch (backend) {
    case "bwrap":
      return resolve(msg("Bubblewrap", { $context: "sandbox backend" }));
    case "seatbelt":
      return resolve(msg("Seatbelt", { $context: "sandbox backend" }));
    case "docker":
      return resolve(msg("Docker", { $context: "sandbox backend" }));
    case "copy":
      return resolve(msg("Isolated copy", { $context: "sandbox backend" }));
  }
}

export function harnessVerdictLabel(
  verdict: HarnessRuleVerdict,
  resolve: MFunctionType = mFallback,
): string {
  switch (verdict) {
    case "allow":
      return resolve(msg("Allow", { $context: "harness rule verdict" }));
    case "ask":
      return resolve(msg("Ask human", { $context: "harness rule verdict" }));
    case "deny":
      return resolve(msg("Deny", { $context: "harness rule verdict" }));
    case "off":
      return resolve(msg("Off", { $context: "harness rule verdict" }));
  }
}

export function isAutomateModeQualified(
  report: Pick<HarnessHealthReport, "qualifications">,
): boolean {
  return report.qualifications.some((record) => record.status === "qualified");
}

export function lessonProposalStatusLabel(
  status: LessonProposalStatus,
  resolve: MFunctionType = mFallback,
): string {
  switch (status) {
    case "proposed":
      return resolve(msg("Proposed", { $context: "codify lesson proposal status" }));
    case "approved":
      return resolve(msg("Approved", { $context: "codify lesson proposal status" }));
    case "dismissed":
      return resolve(msg("Dismissed", { $context: "codify lesson proposal status" }));
    case "applied":
      return resolve(msg("Applied", { $context: "codify lesson proposal status" }));
  }
}

export function lessonTargetKindLabel(
  kind: LessonTargetKind,
  resolve: MFunctionType = mFallback,
): string {
  switch (kind) {
    case "agents_md":
      return resolve(msg("AGENTS.md rule", { $context: "codify lesson target kind" }));
    case "oxlint_rule":
      return resolve(msg("Oxlint rule", { $context: "codify lesson target kind" }));
    case "aegis_policy":
      return resolve(msg("Aegis policy", { $context: "codify lesson target kind" }));
    case "aegis_fixture":
      return resolve(msg("Hook test fixture", { $context: "codify lesson target kind" }));
    case "skill":
      return resolve(msg("Agent skill", { $context: "codify lesson target kind" }));
    case "eval_case":
      return resolve(msg("Eval regression case", { $context: "codify lesson target kind" }));
  }
}

export function lessonResolutionActionLabel(
  action: LessonResolutionAction,
  resolve: MFunctionType = mFallback,
): string {
  switch (action) {
    case "approve":
      return resolve(msg("Approve", { $context: "codify lesson resolution action" }));
    case "apply":
      return resolve(msg("Apply patch", { $context: "codify lesson resolution action" }));
    case "dismiss":
      return resolve(msg("Dismiss", { $context: "codify lesson resolution action" }));
  }
}

export function availableLessonActions(
  status: LessonProposalStatus,
): ReadonlyArray<LessonResolutionAction> {
  switch (status) {
    case "proposed":
      return ["approve", "apply", "dismiss"];
    case "approved":
      return ["apply", "dismiss"];
    case "applied":
    case "dismissed":
      return [];
  }
}

function compareLessons(left: LessonProposal, right: LessonProposal): number {
  if (right.recurrenceCount !== left.recurrenceCount) {
    return right.recurrenceCount - left.recurrenceCount;
  }
  const timeOrder = right.updatedAt.localeCompare(left.updatedAt);
  if (timeOrder !== 0) return timeOrder;
  return left.lessonId.localeCompare(right.lessonId);
}

export function groupLessonProposals(lessons: ReadonlyArray<LessonProposal>): {
  readonly pending: ReadonlyArray<LessonProposal>;
  readonly resolved: ReadonlyArray<LessonProposal>;
} {
  if (!Array.isArray(lessons)) {
    return { pending: [], resolved: [] };
  }
  const pending: LessonProposal[] = [];
  const resolved: LessonProposal[] = [];
  for (const lesson of lessons) {
    if (lesson.status === "proposed" || lesson.status === "approved") {
      pending.push(lesson);
    } else {
      resolved.push(lesson);
    }
  }
  pending.sort(compareLessons);
  resolved.sort(compareLessons);
  return { pending, resolved };
}

export function shortDigest(digest: string, maxHexLength: number = 12): string {
  const trimmed = digest.trim();
  if (trimmed.length === 0) return "";
  const colonIndex = trimmed.indexOf(":");
  if (colonIndex > 0) {
    const prefix = trimmed.slice(0, colonIndex + 1);
    const body = trimmed.slice(colonIndex + 1);
    return body.length > maxHexLength ? `${prefix}${body.slice(0, maxHexLength)}` : trimmed;
  }
  return trimmed.length > maxHexLength ? trimmed.slice(0, maxHexLength) : trimmed;
}

export interface FormattedArchiveBundle {
  readonly archiveId: string;
  readonly scopeLabel: string;
  readonly shortManifestDigest: string;
  readonly bundlePath: string;
  readonly artifactCountLabel: string;
  readonly archivedAt: string;
}

export function formatArchiveBundleSummary(
  record: ArchiveBundleRecord,
  resolve: MFunctionType = mFallback,
): FormattedArchiveBundle {
  const scopeLabel =
    record.cardId !== null && record.runId !== null
      ? resolve(msg("Card {cardId} / Run {runId}", { cardId: record.cardId, runId: record.runId }))
      : record.cardId !== null
        ? resolve(msg("Card {cardId}", { cardId: record.cardId }))
        : resolve(msg("Run {runId}", { runId: record.runId ?? "unknown" }));
  return {
    archiveId: record.archiveId,
    scopeLabel,
    shortManifestDigest: shortDigest(record.manifestDigest, 12),
    bundlePath: record.bundlePath,
    artifactCountLabel: resolve(msg("{count} artifact(s)", { count: record.artifactCount })),
    archivedAt: record.archivedAt,
  };
}

const isWorkbenchRequestError = Schema.is(WorkbenchRequestError);

export function workbenchErrorMessage(
  error: unknown,
  resolve: MFunctionType = mFallback,
): string | null {
  if (isWorkbenchRequestError(error)) {
    const serverMessage = error.message.trim();
    if (serverMessage.length > 0) return serverMessage;
    switch (error.code) {
      case "project_not_found":
        return resolve(msg("The project could not be found on this server."));
      case "card_not_found":
        return resolve(msg("The workflow card could not be found."));
      case "run_not_found":
        return resolve(msg("The workflow run could not be found."));
      case "lesson_not_found":
        return resolve(msg("The Codify lesson proposal could not be found."));
      case "archive_not_found":
        return resolve(msg("The archive bundle could not be found."));
      case "human_gate_required":
        return resolve(msg("Explicit human confirmation is required for this action."));
      case "qualification_failed":
        return resolve(msg("Runtime qualification failed for the selected provider."));
      case "policy_denied":
        return resolve(msg("Blocked by workspace harness policy."));
      case "yaml_parse_error":
        return resolve(msg("Could not parse the Hermes YAML workflow definition."));
      case "invalid_state_transition":
      case "invalid_input":
      case "internal_error":
        return resolve(msg("The workbench action could not be completed."));
    }
  }
  return errorDisplayMessage(error, resolve);
}
