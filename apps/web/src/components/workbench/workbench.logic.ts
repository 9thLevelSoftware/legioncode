import {
  WORKBENCH_LAYERS,
  isValidWorkbenchRelativePath,
  type WorkbenchLayer,
} from "@legioncode/client-runtime/workbench";
import {
  type EnvironmentId,
  type HarnessRuleOverride,
  type HarnessRuleVerdict,
  type LessonProposal,
  type LessonProposalStatus,
  ProjectId,
  WorkbenchRelativePath,
  WorkflowCardId,
} from "@legioncode/contracts";

export type { WorkbenchLayer };

const VALID_LAYERS = new Set<WorkbenchLayer>(WORKBENCH_LAYERS);

export function isWorkbenchLayer(value: unknown): value is WorkbenchLayer {
  return typeof value === "string" && VALID_LAYERS.has(value as WorkbenchLayer);
}

export function resolveWorkbenchLayer(
  rawLayer: unknown,
  defaultLayer: WorkbenchLayer,
): WorkbenchLayer {
  return isWorkbenchLayer(rawLayer) ? rawLayer : defaultLayer;
}

export const DEFAULT_HERMES_YAML_FILENAME = "goal-loop.yaml";

export const SAMPLE_HERMES_YAML_SOURCE = [
  "id: goal-verify",
  "name: Goal Loop Verify",
  "version: 1",
  "triggers:",
  "  - manual",
  "nodes:",
  "  - id: implement",
  "    kind: agent_task",
  "    goal_mode: true",
  "    goal_max_turns: 6",
  "    prompt: Implement contract tasks and satisfy deterministic sensors.",
].join("\n");

export function normalizeHermesYamlFileName(
  raw: string,
): { readonly ok: true; readonly fileName: WorkbenchRelativePath } | { readonly ok: false } {
  const trimmed = raw.trim();
  if (trimmed.length === 0) {
    return { ok: false };
  }
  const withExtension =
    trimmed.endsWith(".yaml") || trimmed.endsWith(".yml") ? trimmed : `${trimmed}.yaml`;
  if (!isValidWorkbenchRelativePath(withExtension)) {
    return { ok: false };
  }
  return { ok: true, fileName: WorkbenchRelativePath.make(withExtension) };
}

export interface PolicyOverrideDraft {
  readonly ruleId: string;
  readonly verdict: HarnessRuleVerdict;
  readonly pattern: string;
  readonly reason: string;
}

export function normalizePolicyOverrideDraft(
  draft: PolicyOverrideDraft,
): HarnessRuleOverride | null {
  const ruleId = draft.ruleId.trim();
  if (ruleId.length === 0) {
    return null;
  }
  const pattern = draft.pattern.trim();
  const reason = draft.reason.trim();
  return {
    ruleId,
    verdict: draft.verdict,
    pattern: pattern.length > 0 ? pattern : null,
    reason: reason.length > 0 ? reason : null,
  };
}

export function upsertPolicyOverrideList(
  existing: ReadonlyArray<HarnessRuleOverride>,
  next: HarnessRuleOverride,
): ReadonlyArray<HarnessRuleOverride> {
  const index = existing.findIndex((item) => item.ruleId === next.ruleId);
  if (index === -1) {
    return [...existing, next];
  }
  return existing.map((item, idx) => (idx === index ? next : item));
}

export type LessonFilterTab = "all" | LessonProposalStatus;

export function filterLessonsByStatus(
  lessons: ReadonlyArray<LessonProposal>,
  filter: LessonFilterTab,
): ReadonlyArray<LessonProposal> {
  if (filter === "all") return lessons;
  return lessons.filter((lesson) => lesson.status === filter);
}

export function buildArchiveRunTarget(input: {
  readonly projectId: ProjectId;
  readonly cardIdInput: string;
  readonly runIdInput: string;
}): {
  readonly projectId: ProjectId;
  readonly cardId?: WorkflowCardId;
  readonly runId?: string;
} | null {
  const trimmedCard = input.cardIdInput.trim();
  const trimmedRun = input.runIdInput.trim();
  if (trimmedCard.length === 0 && trimmedRun.length === 0) {
    return null;
  }
  return {
    projectId: input.projectId,
    ...(trimmedCard.length > 0 ? { cardId: WorkflowCardId.make(trimmedCard) } : {}),
    ...(trimmedRun.length > 0 ? { runId: trimmedRun } : {}),
  };
}

export interface WorkbenchProjectOption {
  readonly environmentId: EnvironmentId;
  readonly projectId: ProjectId;
  readonly name: string;
  readonly projectKey?: string | undefined;
  readonly isScratch?: boolean | undefined;
}

export function resolveWorkbenchProjectSelection(input: {
  readonly projects: ReadonlyArray<WorkbenchProjectOption>;
  readonly environmentId: EnvironmentId | null;
  readonly requestedProjectId?: string | undefined;
}): WorkbenchProjectOption | null {
  if (input.environmentId === null) return null;
  const scoped = input.projects.filter(
    (project) => project.environmentId === input.environmentId && project.isScratch !== true,
  );
  const candidates =
    scoped.length > 0
      ? scoped
      : input.projects.filter((project) => project.environmentId === input.environmentId);
  if (candidates.length === 0) return null;
  if (input.requestedProjectId !== undefined && input.requestedProjectId.trim() !== "") {
    const requested = ProjectId.make(input.requestedProjectId.trim());
    const explicit = candidates.find((candidate) => candidate.projectId === requested);
    if (explicit !== undefined) return explicit;
  }
  return candidates[0] ?? null;
}
