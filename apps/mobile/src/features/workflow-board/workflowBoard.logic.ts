import type { EnvironmentProject } from "@legioncode/client-runtime/state/shell";
import {
  WORKFLOW_BOARD_PLAN_LENSES,
  WORKFLOW_BOARD_STAGES,
  canApproveWorkflowBoardDelivery,
  canApproveWorkflowBoardPlan,
  canApproveWorkflowBoardSpec,
  collectDownstreamInvalidationStates,
  collectPlanApprovalBlockers,
  groupWorkflowBoardCards,
  isAcObservationStale,
  isCheckReceiptStale,
  isProjectWorkflowBoardSupported,
  isReviewReportStale,
  isWorkflowBoardCardShipped,
  projectWorkflowBoardAvailability,
  resolveFixPointerNavigation,
  validReturnTargetStages,
  workflowBoardAcEvidenceStatusLabel,
  workflowBoardAvailabilityNotice,
  workflowBoardCardBlocker,
  workflowBoardCardNextAction,
  workflowBoardCardStatusLabel,
  workflowBoardCheckStatusLabel,
  workflowBoardCliImportHistoricalReceiptKindLabel,
  workflowBoardCliImportPolicyStatusLabel,
  workflowBoardDeliveryStatusLabel,
  workflowBoardErrorMessage,
  workflowBoardHasHistoricalEvidence,
  workflowBoardLatestStageRun,
  workflowBoardNeedsRecovery,
  workflowBoardPlanApprovalLabel,
  workflowBoardPlanApprovalState,
  workflowBoardProjectNotFoundNotice,
  workflowBoardReadPermissionNotice,
  workflowBoardRecoverySummary,
  workflowBoardReviewVerdictLabel,
  workflowBoardSpecApprovalLabel,
  workflowBoardSpecApprovalState,
  workflowBoardStageLabel,
  workflowBoardStaleEvidenceSummary,
  workflowBoardTaskStatusMap,
  workflowBoardUnacknowledgedBlockingPolicies,
  workflowBoardUnresolvedFindings,
  type PlanApprovalBlockerCode,
  type WorkflowBoardAvailability,
  type WorkflowBoardColumns,
  type WorkflowBoardFixNavigation,
} from "@legioncode/client-runtime/workflow-board";
import type {
  AegisCanaryState,
  AutonomyMode,
  EnvironmentId,
  HarnessHealthReport,
  HumanGateCategory,
  ProjectId,
  RuntimeQualificationRecord,
  SensorSummary,
  ThreadId,
  WorkflowBoardCardSummary,
  WorkflowBoardFindingResolveDisposition,
  WorkflowBoardGetCardDiffResult,
  WorkflowBoardManualAcceptanceVerdict,
  WorkflowBoardReturnTargetStage,
  WorkflowBoardStage,
  WorkflowBoardStageRunStage,
  WorkflowCardDetail,
} from "@legioncode/contracts";
import { msg } from "gt-react-native";

import { m, type MessageResolver } from "../../i18n/messages";
import type { EnvironmentPresentation } from "../../state/environments";

export {
  WORKFLOW_BOARD_PLAN_LENSES,
  WORKFLOW_BOARD_STAGES,
  canApproveWorkflowBoardDelivery,
  canApproveWorkflowBoardPlan,
  canApproveWorkflowBoardSpec,
  collectDownstreamInvalidationStates,
  collectPlanApprovalBlockers,
  groupWorkflowBoardCards,
  isAcObservationStale,
  isCheckReceiptStale,
  isProjectWorkflowBoardSupported,
  isReviewReportStale,
  isWorkflowBoardCardShipped,
  projectWorkflowBoardAvailability,
  resolveFixPointerNavigation,
  validReturnTargetStages,
  workflowBoardAcEvidenceStatusLabel,
  workflowBoardAvailabilityNotice,
  workflowBoardCardBlocker,
  workflowBoardCardNextAction,
  workflowBoardCardStatusLabel,
  workflowBoardCheckStatusLabel,
  workflowBoardCliImportHistoricalReceiptKindLabel,
  workflowBoardCliImportPolicyStatusLabel,
  workflowBoardDeliveryStatusLabel,
  workflowBoardErrorMessage,
  workflowBoardHasHistoricalEvidence,
  workflowBoardLatestStageRun,
  workflowBoardNeedsRecovery,
  workflowBoardPlanApprovalLabel,
  workflowBoardPlanApprovalState,
  workflowBoardProjectNotFoundNotice,
  workflowBoardReadPermissionNotice,
  workflowBoardRecoverySummary,
  workflowBoardReviewVerdictLabel,
  workflowBoardSpecApprovalLabel,
  workflowBoardSpecApprovalState,
  workflowBoardStageLabel,
  workflowBoardStaleEvidenceSummary,
  workflowBoardTaskStatusMap,
  workflowBoardUnacknowledgedBlockingPolicies,
  workflowBoardUnresolvedFindings,
  type PlanApprovalBlockerCode,
  type WorkflowBoardAvailability,
  type WorkflowBoardColumns,
  type WorkflowBoardFixNavigation,
};

export type MobileBoardStageFilter = WorkflowBoardStage | "completed";
export type MobileCardSubTab = "spec" | "plan" | "execute" | "ship" | "history";

export const MOBILE_BOARD_STAGE_FILTERS: readonly MobileBoardStageFilter[] = [
  "spec",
  "plan",
  "execute",
  "ship",
  "completed",
];

export const MOBILE_CARD_SUB_TABS: readonly MobileCardSubTab[] = [
  "spec",
  "plan",
  "execute",
  "ship",
  "history",
];

const AVAILABILITY_RANK: Record<WorkflowBoardAvailability, number> = {
  enabled: 0,
  "labs-disabled": 1,
  loading: 2,
  disconnected: 3,
  unsupported: 4,
};

export interface MobileWorkflowBoardCandidate {
  readonly key: string;
  readonly environmentId: EnvironmentId;
  readonly environmentLabel: string;
  readonly projectId: ProjectId;
  readonly projectTitle: string;
  readonly workspaceRoot: string;
  readonly availability: WorkflowBoardAvailability;
  readonly supportsHarnessWorkbench: boolean;
}

export interface MobileWorkflowBoardTarget {
  readonly loading: boolean;
  readonly candidates: ReadonlyArray<MobileWorkflowBoardCandidate>;
  readonly selected: MobileWorkflowBoardCandidate | null;
  readonly availability: WorkflowBoardAvailability;
  readonly missingRequestedProject: boolean;
}

export type MobileEnvironmentInput = Pick<
  EnvironmentPresentation,
  "environmentId" | "label" | "connection" | "serverConfig"
>;

export type MobileProjectInput = Pick<
  EnvironmentProject,
  "environmentId" | "id" | "title" | "workspaceRoot" | "archivedAt"
>;

export function isMobileHarnessWorkbenchSupported(
  capabilities?: { readonly harnessWorkbench?: boolean | undefined } | null | undefined,
): boolean {
  return capabilities?.harnessWorkbench === true;
}

export function environmentWorkflowBoardAvailability(
  environment: MobileEnvironmentInput,
  isReady: boolean,
): WorkflowBoardAvailability {
  if (!isReady || environment.connection.phase === "connecting") {
    return "loading";
  }
  const caps = environment.serverConfig?.environment.capabilities;
  return projectWorkflowBoardAvailability({
    connected: environment.connection.phase === "connected",
    configLoaded: environment.serverConfig !== null,
    settings: environment.serverConfig?.settings,
    capabilities:
      caps === undefined
        ? undefined
        : {
            projectWorkflowBoard:
              caps.projectWorkflowBoard === true || caps.harnessWorkbench === true,
          },
  });
}

export function resolvePreferredProjectCandidate(
  candidates: ReadonlyArray<MobileWorkflowBoardCandidate>,
): MobileWorkflowBoardCandidate | null {
  if (candidates.length === 0) return null;
  return (
    [...candidates].sort((left, right) => {
      const rankDiff = AVAILABILITY_RANK[left.availability] - AVAILABILITY_RANK[right.availability];
      if (rankDiff !== 0) return rankDiff;
      const titleDiff = left.projectTitle.localeCompare(right.projectTitle);
      if (titleDiff !== 0) return titleDiff;
      const envDiff = left.environmentLabel.localeCompare(right.environmentLabel);
      if (envDiff !== 0) return envDiff;
      return left.key.localeCompare(right.key);
    })[0] ?? null
  );
}

export function resolveMobileWorkflowBoardTarget(input: {
  readonly isReady: boolean;
  readonly environments: ReadonlyArray<MobileEnvironmentInput>;
  readonly projects: ReadonlyArray<MobileProjectInput>;
  readonly requestedEnvironmentId?: string | null | undefined;
  readonly requestedProjectId?: string | null | undefined;
}): MobileWorkflowBoardTarget {
  const envById = new Map(input.environments.map((env) => [env.environmentId, env]));
  const reqEnv = input.requestedEnvironmentId?.trim() || null;
  const reqProj = input.requestedProjectId?.trim() || null;

  const toCandidate = (project: MobileProjectInput): MobileWorkflowBoardCandidate | null => {
    const env = envById.get(project.environmentId);
    if (env === undefined) return null;
    return {
      key: `${project.environmentId}:${project.id}`,
      environmentId: project.environmentId,
      environmentLabel: env.label,
      projectId: project.id,
      projectTitle: project.title,
      workspaceRoot: project.workspaceRoot,
      availability: environmentWorkflowBoardAvailability(env, input.isReady),
      supportsHarnessWorkbench: isMobileHarnessWorkbenchSupported(
        env.serverConfig?.environment.capabilities,
      ),
    };
  };

  const unarchivedCandidates = input.projects
    .filter((project) => project.archivedAt === null)
    .map(toCandidate)
    .filter((candidate): candidate is MobileWorkflowBoardCandidate => candidate !== null);

  const candidates = [...unarchivedCandidates].sort((left, right) => {
    const rankDiff = AVAILABILITY_RANK[left.availability] - AVAILABILITY_RANK[right.availability];
    if (rankDiff !== 0) return rankDiff;
    const titleDiff = left.projectTitle.localeCompare(right.projectTitle);
    if (titleDiff !== 0) return titleDiff;
    const envDiff = left.environmentLabel.localeCompare(right.environmentLabel);
    if (envDiff !== 0) return envDiff;
    return left.key.localeCompare(right.key);
  });

  if (reqEnv !== null || reqProj !== null) {
    const allCandidates = input.projects
      .map(toCandidate)
      .filter((candidate): candidate is MobileWorkflowBoardCandidate => candidate !== null);
    const matching = allCandidates.filter(
      (candidate) =>
        (reqEnv === null || candidate.environmentId === reqEnv) &&
        (reqProj === null || candidate.projectId === reqProj),
    );
    const selected = resolvePreferredProjectCandidate(matching);
    if (selected !== null) {
      return {
        loading: selected.availability === "loading",
        candidates,
        selected,
        availability: selected.availability,
        missingRequestedProject: false,
      };
    }

    const requestedEnv = reqEnv !== null ? envById.get(reqEnv as EnvironmentId) : undefined;
    const anyConnecting = input.environments.some((env) => env.connection.phase === "connecting");
    if (
      !input.isReady ||
      requestedEnv?.connection.phase === "connecting" ||
      (reqEnv === null && anyConnecting)
    ) {
      return {
        loading: true,
        candidates,
        selected: null,
        availability: "loading",
        missingRequestedProject: false,
      };
    }
    if (requestedEnv !== undefined) {
      const envAvailability = environmentWorkflowBoardAvailability(requestedEnv, input.isReady);
      if (envAvailability !== "enabled") {
        return {
          loading: envAvailability === "loading",
          candidates,
          selected: null,
          availability: envAvailability,
          missingRequestedProject: false,
        };
      }
    }
    return {
      loading: false,
      candidates,
      selected: null,
      availability: "disconnected",
      missingRequestedProject: true,
    };
  }

  const selected = candidates[0] ?? null;
  if (!input.isReady) {
    return {
      loading: true,
      candidates,
      selected,
      availability: "loading",
      missingRequestedProject: false,
    };
  }
  if (selected !== null) {
    return {
      loading: selected.availability === "loading",
      candidates,
      selected,
      availability: selected.availability,
      missingRequestedProject: false,
    };
  }

  const envAvailabilities = input.environments.map((env) =>
    environmentWorkflowBoardAvailability(env, input.isReady),
  );
  if (envAvailabilities.includes("loading")) {
    return {
      loading: true,
      candidates,
      selected: null,
      availability: "loading",
      missingRequestedProject: false,
    };
  }
  if (envAvailabilities.includes("enabled")) {
    return {
      loading: false,
      candidates,
      selected: null,
      availability: "enabled",
      missingRequestedProject: true,
    };
  }
  if (envAvailabilities.includes("labs-disabled")) {
    return {
      loading: false,
      candidates,
      selected: null,
      availability: "labs-disabled",
      missingRequestedProject: false,
    };
  }
  if (envAvailabilities.includes("unsupported")) {
    return {
      loading: false,
      candidates,
      selected: null,
      availability: "unsupported",
      missingRequestedProject: false,
    };
  }
  return {
    loading: false,
    candidates,
    selected: null,
    availability: "disconnected",
    missingRequestedProject: false,
  };
}

export function isMobileBoardStageFilter(value: unknown): value is MobileBoardStageFilter {
  return (
    value === "spec" ||
    value === "plan" ||
    value === "execute" ||
    value === "ship" ||
    value === "completed"
  );
}

export function selectMobileBoardStageCards(
  columns: WorkflowBoardColumns,
  filter: MobileBoardStageFilter,
): ReadonlyArray<WorkflowBoardCardSummary> {
  return columns[filter];
}

export function defaultMobileBoardStageFilter(
  columns: WorkflowBoardColumns,
  requestedStage?: string | undefined,
): MobileBoardStageFilter {
  if (isMobileBoardStageFilter(requestedStage)) {
    return requestedStage;
  }
  for (const stage of MOBILE_BOARD_STAGE_FILTERS) {
    if (columns[stage].length > 0) return stage;
  }
  return "spec";
}

export function mobileBoardStageFilterLabel(
  filter: MobileBoardStageFilter,
  resolve: MessageResolver = m,
): string {
  if (filter === "completed") {
    return resolve(msg("Completed", { $context: "workflow board completed stage tab" }));
  }
  return workflowBoardStageLabel(filter, resolve);
}

export function mobileCardSubTabLabel(tab: MobileCardSubTab, resolve: MessageResolver = m): string {
  if (tab === "history") {
    return resolve(msg("History", { $context: "workflow card detail sub-tab" }));
  }
  return workflowBoardStageLabel(tab, resolve);
}

export function defaultMobileCardSubTab(
  card: Pick<WorkflowCardDetail, "stage" | "status">,
  requestedStage?: string | undefined,
): MobileCardSubTab {
  if (
    requestedStage === "spec" ||
    requestedStage === "plan" ||
    requestedStage === "execute" ||
    requestedStage === "ship" ||
    requestedStage === "history"
  ) {
    return requestedStage;
  }
  if (card.status === "completed") return "ship";
  return card.stage;
}

export interface MobileCardThreadLink {
  readonly key: string;
  readonly threadId: ThreadId;
  readonly kind: "active" | "spec" | "plan" | "execute" | "review" | "ship" | "task";
  readonly taskId: string | null;
}

export function collectMobileCardThreadLinks(
  card: Pick<
    WorkflowCardDetail,
    "activeThreadId" | "stageRuns" | "taskExecutions" | "reviewReport"
  >,
): ReadonlyArray<MobileCardThreadLink> {
  const seen = new Set<string>();
  const links: MobileCardThreadLink[] = [];

  const pushLink = (link: MobileCardThreadLink) => {
    if (seen.has(link.threadId)) return;
    seen.add(link.threadId);
    links.push(link);
  };

  const isNonEmptyThreadId = (value: ThreadId | null | undefined): value is ThreadId =>
    typeof value === "string" && value.trim().length > 0;

  if (isNonEmptyThreadId(card.activeThreadId)) {
    pushLink({
      key: `active:${card.activeThreadId}`,
      threadId: card.activeThreadId,
      kind: "active",
      taskId: null,
    });
  }

  const stageOrder: readonly WorkflowBoardStageRunStage[] = [
    "spec",
    "plan",
    "execute",
    "review",
    "ship",
  ];
  for (const stage of stageOrder) {
    const run = workflowBoardLatestStageRun(card, stage);
    if (isNonEmptyThreadId(run?.threadId)) {
      pushLink({
        key: `${stage}:${run.threadId}`,
        threadId: run.threadId,
        kind: stage,
        taskId: run.taskId ?? null,
      });
    }
  }

  if (isNonEmptyThreadId(card.reviewReport?.threadId)) {
    pushLink({
      key: `review-report:${card.reviewReport.threadId}`,
      threadId: card.reviewReport.threadId,
      kind: "review",
      taskId: null,
    });
  }

  for (const exec of card.taskExecutions ?? []) {
    if (isNonEmptyThreadId(exec.threadId)) {
      pushLink({
        key: `task:${exec.taskId}:${exec.threadId}`,
        threadId: exec.threadId,
        kind: "task",
        taskId: exec.taskId,
      });
    }
  }

  return links;
}

export function mobileCardThreadLinkLabel(
  link: MobileCardThreadLink,
  resolve: MessageResolver = m,
): string {
  switch (link.kind) {
    case "active":
      return resolve(msg("Open active thread"));
    case "spec":
      return resolve(msg("Open Spec thread"));
    case "plan":
      return resolve(msg("Open Plan thread"));
    case "execute":
      return link.taskId
        ? resolve(msg("Open Execute thread ({taskId})", { taskId: link.taskId }))
        : resolve(msg("Open Execute thread"));
    case "review":
      return resolve(msg("Open Review thread"));
    case "ship":
      return resolve(msg("Open Ship thread"));
    case "task":
      return resolve(msg("Open task {taskId} thread", { taskId: link.taskId ?? "" }));
  }
}

export function mobilePlanApprovalBlockerMessage(
  code: PlanApprovalBlockerCode,
  resolve: MessageResolver = m,
): string {
  switch (code) {
    case "spec_not_approved":
      return resolve(msg("Approve the spec before approving the plan."));
    case "plan_not_saved":
      return resolve(msg("Save the plan before approving."));
    case "lenses_incomplete":
      return resolve(msg("Complete all six design lens applicability decisions."));
    case "alternatives_incomplete":
      return resolve(
        msg("Provide 2 distinct alternatives, pick one, and record the selection rationale."),
      );
    case "strategy_incomplete":
      return resolve(msg("Complete required planning strategy fields."));
    case "granularity_missing":
      return resolve(msg("Choose a task granularity."));
    case "tasks_incomplete":
      return resolve(
        msg(
          "Add at least one valid task with allowed files. To share a file, list the same exact path and order the tasks through dependencies.",
        ),
      );
    case "checks_invalid":
      return resolve(msg("Fix invalid argv check commands."));
    case "ac_mappings_incomplete":
      return resolve(
        msg("Map 100% of acceptance criteria to automated, manual, or external evidence."),
      );
  }
}

export function mobileFindingDispositionLabel(
  disposition: WorkflowBoardFindingResolveDisposition,
  resolve: MessageResolver = m,
): string {
  switch (disposition) {
    case "fix":
      return resolve(msg("Fix in code", { $context: "workflow board review finding disposition" }));
    case "accept_risk":
      return resolve(msg("Accept risk", { $context: "workflow board review finding disposition" }));
    case "dismiss":
      return resolve(msg("Dismiss", { $context: "workflow board review finding disposition" }));
    case "defer":
      return resolve(msg("Defer", { $context: "workflow board review finding disposition" }));
  }
}

export function mobileManualAcceptanceVerdictLabel(
  verdict: WorkflowBoardManualAcceptanceVerdict,
  resolve: MessageResolver = m,
): string {
  switch (verdict) {
    case "pass":
      return resolve(msg("Pass", { $context: "workflow board manual acceptance verdict" }));
    case "fail":
      return resolve(msg("Fail", { $context: "workflow board manual acceptance verdict" }));
    case "not-applicable":
      return resolve(
        msg("Not applicable", { $context: "workflow board manual acceptance verdict" }),
      );
  }
}

export function mobileReturnTargetStageLabel(
  stage: WorkflowBoardReturnTargetStage,
  resolve: MessageResolver = m,
): string {
  return workflowBoardStageLabel(stage, resolve);
}

export function workflowCardStateKey(
  environmentId: string,
  projectId: string,
  cardId: string,
): string {
  return `${environmentId}:${projectId}:${cardId}`;
}

export const MOBILE_AUTONOMY_MODES: readonly AutonomyMode[] = [
  "manual",
  "assist",
  "delegate",
  "automate",
];

export const MOBILE_HUMAN_GATE_CATEGORIES: readonly HumanGateCategory[] = [
  "auth",
  "payments",
  "permissions",
  "destructive_migrations",
  "delivery_ship",
  "codify_promote",
];

export type MobileReadinessBadgeTone = "ready" | "warning" | "danger" | "muted";

export interface MobileReadinessSummary {
  readonly label: string;
  readonly tone: MobileReadinessBadgeTone;
}

export function mobileAutonomyModeLabel(mode: AutonomyMode, resolve: MessageResolver = m): string {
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

export function mobileHumanGateLabel(
  category: HumanGateCategory,
  resolve: MessageResolver = m,
): string {
  switch (category) {
    case "auth":
      return resolve(msg("Auth", { $context: "workbench human gate category" }));
    case "payments":
      return resolve(msg("Payments", { $context: "workbench human gate category" }));
    case "permissions":
      return resolve(msg("Permissions", { $context: "workbench human gate category" }));
    case "destructive_migrations":
      return resolve(msg("Destructive migrations", { $context: "workbench human gate category" }));
    case "delivery_ship":
      return resolve(msg("Delivery ship", { $context: "workbench human gate category" }));
    case "codify_promote":
      return resolve(msg("Codify promote", { $context: "workbench human gate category" }));
  }
}

export function mobileCanaryStateLabel(
  state: AegisCanaryState,
  resolve: MessageResolver = m,
): string {
  switch (state) {
    case "healthy":
      return resolve(msg("Healthy", { $context: "workbench aegis canary status" }));
    case "degraded":
      return resolve(msg("Degraded", { $context: "workbench aegis canary status" }));
    case "uninitialized":
      return resolve(msg("Not initialized", { $context: "workbench aegis canary status" }));
    case "unavailable":
      return resolve(msg("Unavailable", { $context: "workbench aegis canary status" }));
  }
}

export function mobileQualificationSummary(
  qualifications: ReadonlyArray<RuntimeQualificationRecord>,
  resolve: MessageResolver = m,
): MobileReadinessSummary {
  if (qualifications.length === 0) {
    return {
      label: resolve(msg("Unverified", { $context: "workbench runtime qualification summary" })),
      tone: "muted",
    };
  }
  const failed = qualifications.filter((q) => q.status === "failed").length;
  if (failed > 0) {
    return {
      label: resolve(
        msg("Failed ({failed}/{total})", {
          failed,
          total: qualifications.length,
        }),
      ),
      tone: "danger",
    };
  }
  const degraded = qualifications.filter((q) => q.status === "degraded").length;
  if (degraded > 0) {
    return {
      label: resolve(
        msg("Degraded ({degraded}/{total})", {
          degraded,
          total: qualifications.length,
        }),
      ),
      tone: "warning",
    };
  }
  const qualified = qualifications.filter((q) => q.status === "qualified").length;
  if (qualified === qualifications.length) {
    return {
      label: resolve(
        msg("Qualified ({qualified}/{total})", {
          qualified,
          total: qualifications.length,
        }),
      ),
      tone: "ready",
    };
  }
  return {
    label: resolve(
      msg("Qualified ({qualified}/{total})", {
        qualified,
        total: qualifications.length,
      }),
    ),
    tone: "muted",
  };
}

export function mobileSensorGroupSummary(
  sensors: ReadonlyArray<SensorSummary>,
  resolve: MessageResolver = m,
): MobileReadinessSummary {
  if (sensors.length === 0) {
    return {
      label: resolve(msg("No sensors", { $context: "workbench sensor lane summary" })),
      tone: "muted",
    };
  }
  const failed = sensors.filter((s) => s.status === "failed").length;
  if (failed > 0) {
    return {
      label: resolve(msg("{failed}/{total} failed", { failed, total: sensors.length })),
      tone: "danger",
    };
  }
  const running = sensors.filter((s) => s.status === "running").length;
  if (running > 0) {
    return {
      label: resolve(msg("{running}/{total} running", { running, total: sensors.length })),
      tone: "warning",
    };
  }
  const passed = sensors.filter((s) => s.status === "passed").length;
  if (passed === sensors.length) {
    return {
      label: resolve(msg("{passed}/{total} passed", { passed, total: sensors.length })),
      tone: "ready",
    };
  }
  return {
    label: resolve(msg("{passed}/{total} passed", { passed, total: sensors.length })),
    tone: "muted",
  };
}

function pathMatchesGateNeedles(normalizedLower: string, needles: readonly string[]): boolean {
  return normalizedLower
    .split(/[/.\\-_]+/u)
    .some((segment) => segment.length > 0 && needles.includes(segment));
}

export function classifyPathHumanGates(rawPath: string): ReadonlyArray<HumanGateCategory> {
  const norm = rawPath.trim().replaceAll("\\", "/").toLowerCase();
  if (norm === "") return [];
  const matched: HumanGateCategory[] = [];
  if (
    pathMatchesGateNeedles(norm, [
      "auth",
      "login",
      "oauth",
      "jwt",
      "passkey",
      "sso",
      "credential",
      "secrets",
      "session",
      "pairing",
    ])
  ) {
    matched.push("auth");
  }
  if (
    pathMatchesGateNeedles(norm, [
      "payment",
      "payments",
      "billing",
      "stripe",
      "invoice",
      "checkout",
      "subscription",
    ])
  ) {
    matched.push("payments");
  }
  if (
    norm === ".harness" ||
    norm.startsWith(".harness/") ||
    pathMatchesGateNeedles(norm, [
      "permission",
      "permissions",
      "rbac",
      "acl",
      "policy",
      "capabilities",
    ])
  ) {
    matched.push("permissions");
  }
  if (
    pathMatchesGateNeedles(norm, ["migration", "migrations", "drop", "truncate", "destructive"])
  ) {
    matched.push("destructive_migrations");
  }
  return matched;
}

export function collectMobileCardHumanGates(input: {
  readonly card: Pick<
    WorkflowCardDetail,
    "stage" | "status" | "spec" | "plan" | "tasks" | "fileContractReports" | "deliveryStatus"
  >;
  readonly health?: Pick<HarnessHealthReport, "activeHumanGates"> | null | undefined;
  readonly cardDiff?: Pick<WorkflowBoardGetCardDiffResult, "files"> | null | undefined;
}): ReadonlyArray<HumanGateCategory> {
  const present = new Set<HumanGateCategory>(input.health?.activeHumanGates ?? []);
  const tasks = input.card.plan?.tasks ?? input.card.tasks ?? [];
  const candidatePaths: string[] = [
    ...input.card.spec.sourceRefs,
    ...tasks.flatMap((task) => [...task.filesAllowed, ...(task.filesForbidden ?? [])]),
    ...(input.card.fileContractReports ?? []).flatMap((report) => [
      ...report.unexpectedFiles,
      ...report.forbiddenFiles,
    ]),
    ...(input.cardDiff?.files ?? []).map((file) => file.path),
  ];

  for (const candidatePath of candidatePaths) {
    for (const gate of classifyPathHumanGates(candidatePath)) {
      present.add(gate);
    }
  }

  if (
    input.card.stage === "ship" &&
    input.card.status !== "completed" &&
    input.card.deliveryStatus !== "shipped"
  ) {
    present.add("delivery_ship");
  }

  return MOBILE_HUMAN_GATE_CATEGORIES.filter((category) => present.has(category));
}
