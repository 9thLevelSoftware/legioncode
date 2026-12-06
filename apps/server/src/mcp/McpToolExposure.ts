import type { AutonomyMode } from "@legioncode/contracts";
import * as Context from "effect/Context";
import * as Effect from "effect/Effect";

export const TOOL_SEARCH = "tool_search";

export type McpExposureStage = "spec" | "plan" | "execute" | "review" | "ship" | "general";

export interface ListedTool {
  readonly name: string;
  readonly description: string;
  readonly readOnlyHint?: boolean | undefined;
}

export interface SessionToolBudgetPolicy {
  readonly autonomyMode: AutonomyMode;
  readonly stage?: McpExposureStage | undefined;
}

/** What a deferring client lists before it searches. Pi's extension declares the same three. */
const DIRECT_TOOLS: ReadonlySet<string> = new Set([
  "orchestrator_capabilities",
  "delegate_task",
  "task_status",
  TOOL_SEARCH,
]);

/** Read-only inspection tools safe for `assist` mode and `review` / `spec` / `plan` stages. */
const READ_ONLY_INSPECTION_TOOLS: ReadonlySet<string> = new Set([
  "orchestrator_capabilities",
  "task_status",
  "legion_environment_read",
  "legion_environment_links",
  "legion_project_list",
  "legion_project_read",
  "legion_thread_list",
  "legion_thread_read",
  "legion_thread_search",
  "legion_worktree_status",
  "legion_worktree_list",
  "list_scheduled_tasks",
  "list_issues",
  "read_issue",
  "list_thread_issues",
  "list_thread_pull_requests",
  "read_pull_request_guide",
  "pull_request_read",
  "pull_request_list",
  "ci_logs",
  "preview_status",
  "legion_preview_list",
  "device_list",
  "legion_workbench_read_context_pack",
]);

/** Overlapping administrative, UI-chrome, or destructive tools omitted from stage-scoped agent budgets. */
const SCOPED_BUDGET_EXCLUDED_TOOLS: ReadonlySet<string> = new Set([
  TOOL_SEARCH,
  "legion_theme_read",
  "legion_theme_set",
  "legion_environment_preferences_update",
  "legion_environment_link",
  "legion_environment_unlink",
  "legion_project_create",
  "legion_project_update",
  "legion_project_delete",
  "legion_project_clone",
  "delete_scheduled_task",
  "pull_request_merge",
  // Overlapping thread-spawn bloat when `delegate_task` is already exposed.
  "create_threads",
  "legion_thread_launch",
  "legion_thread_organize",
  "legion_thread_configure",
]);

/** Tools reserved for `automate` mode loops and withheld from `delegate` mode. */
const AUTOMATE_ONLY_TOOLS: ReadonlySet<string> = new Set([
  "schedule_task",
  "run_scheduled_task_now",
  "ci_rerun",
  "watch_pull_request",
  "unwatch_pull_request",
]);

const STAGE_ALLOWED_TOOLS: Readonly<
  Record<Exclude<McpExposureStage, "general">, ReadonlySet<string>>
> = {
  spec: new Set([
    ...READ_ONLY_INSPECTION_TOOLS,
    "send_to_user",
    "html_preview",
    "html_render",
    "legion_workbench_propose_lesson",
  ]),
  plan: new Set([
    ...READ_ONLY_INSPECTION_TOOLS,
    "send_to_user",
    "html_preview",
    "html_render",
    "legion_workbench_propose_lesson",
  ]),
  execute: new Set([
    "orchestrator_capabilities",
    "delegate_task",
    "task_status",
    "task_cancel",
    "legion_background_wait",
    "legion_project_read",
    "legion_worktree_status",
    "legion_worktree_list",
    "legion_worktree_handoff",
    "preview_status",
    "preview_open",
    "preview_navigate",
    "preview_snapshot",
    "preview_act",
    "preview_wait_for",
    "device_list",
    "device_open",
    "device_screenshot",
    "ci_logs",
    "ci_rerun",
    "read_issue",
    "pull_request_read",
    "request_secret",
    "send_to_user",
    "legion_workbench_read_context_pack",
    "legion_workbench_report_sensor",
    "legion_workbench_propose_lesson",
  ]),
  review: new Set([
    ...READ_ONLY_INSPECTION_TOOLS,
    "preview_snapshot",
    "device_screenshot",
    "write_pull_request_guides",
    "legion_workbench_report_sensor",
    "legion_workbench_propose_lesson",
  ]),
  ship: new Set([
    "orchestrator_capabilities",
    "task_status",
    "legion_worktree_status",
    "legion_worktree_list",
    "legion_worktree_handoff",
    "pull_request_read",
    "pull_request_list",
    "pull_request_create",
    "pull_request_update",
    "link_pull_request",
    "link_pull_requests",
    "list_thread_pull_requests",
    "watch_pull_request",
    "unwatch_pull_request",
    "ci_logs",
    "link_issue",
    "list_thread_issues",
    "send_to_user",
    "legion_workbench_read_context_pack",
    "legion_workbench_report_sensor",
  ]),
};

/** Baseline MCP catalog names used when computing ContextPack budgets outside a live `/mcp` request. */
export const DEFAULT_MCP_CATALOG_TOOL_NAMES: ReadonlyArray<string> = [
  ...new Set([
    ...READ_ONLY_INSPECTION_TOOLS,
    ...STAGE_ALLOWED_TOOLS.spec,
    ...STAGE_ALLOWED_TOOLS.execute,
    ...STAGE_ALLOWED_TOOLS.review,
    ...STAGE_ALLOWED_TOOLS.ship,
    ...AUTOMATE_ONLY_TOOLS,
    "legion_attachment_prepare_upload",
    "legion_attachment_discard",
    "legion_thread_send_attachments",
    "device_close",
    "create_issue",
    "comment_on_issue",
    "set_issue_state",
    "unlink_issue",
    "legion_workflow_stop",
    "legion_thread_update",
    "legion_thread_send",
    "legion_thread_wait",
    "legion_thread_interrupt",
    "preview_dialog",
    "preview_resize",
    "preview_set_appearance",
    "preview_evaluate",
    "preview_recording_start",
    "preview_recording_stop",
    "legion_preview_close",
    "unlink_pull_request",
    "unlink_pull_requests",
    "pull_request_respond",
    "pull_request_review",
    "legion_queue",
    "legion_pending_request",
    "legion_thread_transfer",
    ...SCOPED_BUDGET_EXCLUDED_TOOLS,
  ]),
].filter((name) => name !== TOOL_SEARCH);

const MAX_RESULTS = 10;
// Sessions that ended are never reported here, so keep only the newest.
const MAX_SESSIONS = 256;

function toolNameOf(tool: string | ListedTool): string {
  return typeof tool === "string" ? tool : tool.name;
}

function isReadOnlyInspectionTool(tool: string | ListedTool): boolean {
  const name = toolNameOf(tool);
  if (name === TOOL_SEARCH) return false;
  if (typeof tool !== "string" && tool.readOnlyHint === true) {
    return !SCOPED_BUDGET_EXCLUDED_TOOLS.has(name);
  }
  return (
    READ_ONLY_INSPECTION_TOOLS.has(name) ||
    name.startsWith("legion_workbench_read_") ||
    name.startsWith("workflow_board_get_") ||
    name.startsWith("workflow_board_read_")
  );
}

export function isToolAllowedForBudget(
  tool: string | ListedTool,
  policy: SessionToolBudgetPolicy,
): boolean {
  const name = toolNameOf(tool);
  if (name === TOOL_SEARCH) return false;

  switch (policy.autonomyMode) {
    case "manual":
      return false;
    case "assist":
      return isReadOnlyInspectionTool(tool);
    case "delegate":
    case "automate": {
      if (SCOPED_BUDGET_EXCLUDED_TOOLS.has(name)) return false;
      if (policy.autonomyMode === "delegate" && AUTOMATE_ONLY_TOOLS.has(name)) {
        return false;
      }
      const stage = policy.stage ?? "general";
      if (stage === "general") return true;
      return STAGE_ALLOWED_TOOLS[stage].has(name);
    }
  }
}

export function filterToolsForAutonomyMode<T extends ListedTool>(
  tools: ReadonlyArray<T>,
  autonomyMode: AutonomyMode,
  stage?: McpExposureStage,
): ReadonlyArray<T> {
  const policy: SessionToolBudgetPolicy = { autonomyMode, stage };
  return tools.filter((tool) => isToolAllowedForBudget(tool, policy));
}

export function countExposedMcpTools(
  tools: ReadonlyArray<string | ListedTool>,
  autonomyMode: AutonomyMode,
  stage?: McpExposureStage,
): number {
  if (autonomyMode === "manual") return 0;
  const policy: SessionToolBudgetPolicy = { autonomyMode, stage };
  const seen = new Set<string>();
  for (const tool of tools) {
    const name = toolNameOf(tool);
    if (!seen.has(name) && isToolAllowedForBudget(tool, policy)) {
      seen.add(name);
    }
  }
  return seen.size;
}

export class McpToolExposure extends Context.Service<
  McpToolExposure,
  {
    /** Finds tools for the query and lists them to the session from now on. */
    readonly search: (
      providerSessionId: string,
      query: string,
    ) => Effect.Effect<ReadonlyArray<ListedTool>>;
    readonly isListed: (providerSessionId: string, tool: string) => boolean;
    readonly setSessionPolicy: (
      providerSessionId: string,
      policy: SessionToolBudgetPolicy | undefined,
    ) => void;
    readonly getSessionPolicy: (providerSessionId: string) => SessionToolBudgetPolicy | undefined;
    readonly countExposed: (autonomyMode: AutonomyMode, stage?: McpExposureStage) => number;
  }
>()("legioncode/mcp/McpToolExposure") {}

const score = (tool: ListedTool, terms: ReadonlyArray<string>) => {
  const name = tool.name.toLowerCase();
  const description = tool.description.toLowerCase();
  let total = 0;
  for (const term of terms) {
    if (term === name) total += 100;
    else if (name.includes(term)) total += 3;
    else if (description.includes(term)) total += 1;
  }
  return total;
};

export const make = (
  tools: () => ReadonlyArray<ListedTool>,
  announceListChanged: () => Effect.Effect<void>,
) => {
  const loaded = new Map<string, Set<string>>();
  const sessionPolicies = new Map<string, SessionToolBudgetPolicy>();

  const trimBoundedMap = <V>(map: Map<string, V>) => {
    for (const oldest of map.keys()) {
      if (map.size <= MAX_SESSIONS) break;
      map.delete(oldest);
    }
  };

  const load = (providerSessionId: string, names: ReadonlyArray<string>) => {
    const listed = loaded.get(providerSessionId) ?? new Set<string>();
    loaded.delete(providerSessionId);
    loaded.set(providerSessionId, listed);
    for (const name of names) listed.add(name);
    trimBoundedMap(loaded);
  };

  return McpToolExposure.of({
    search: Effect.fn("McpToolExposure.search")(function* (providerSessionId, query) {
      const policy = sessionPolicies.get(providerSessionId);
      if (policy?.autonomyMode === "manual") {
        return [];
      }
      const terms = query
        .toLowerCase()
        .split(/[^a-z0-9_]+/u)
        .filter(Boolean);
      const found = tools()
        .filter(
          (tool) =>
            tool.name !== TOOL_SEARCH &&
            (policy === undefined || isToolAllowedForBudget(tool, policy)),
        )
        .map((tool) => ({ tool, score: score(tool, terms) }))
        .filter((match) => match.score > 0)
        .sort((a, b) => b.score - a.score)
        .slice(0, MAX_RESULTS)
        .map((match) => match.tool);
      if (found.length > 0) {
        load(
          providerSessionId,
          found.map((tool) => tool.name),
        );
        yield* announceListChanged();
      }
      return found;
    }),
    isListed: (providerSessionId, tool) => {
      const policy = sessionPolicies.get(providerSessionId);
      if (policy !== undefined) {
        if (policy.autonomyMode === "manual") return false;
        if (tool === TOOL_SEARCH) return true;
        if (!isToolAllowedForBudget(tool, policy)) return false;
      }
      return DIRECT_TOOLS.has(tool) || loaded.get(providerSessionId)?.has(tool) === true;
    },
    setSessionPolicy: (providerSessionId, policy) => {
      sessionPolicies.delete(providerSessionId);
      if (policy !== undefined) {
        sessionPolicies.set(providerSessionId, policy);
        trimBoundedMap(sessionPolicies);
      }
    },
    getSessionPolicy: (providerSessionId) => sessionPolicies.get(providerSessionId),
    countExposed: (autonomyMode, stage) => countExposedMcpTools(tools(), autonomyMode, stage),
  });
};
