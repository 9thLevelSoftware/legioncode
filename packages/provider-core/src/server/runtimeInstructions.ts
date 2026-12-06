import type { AutonomyMode, HumanGateCategory } from "@legioncode/contracts";

/** Session-invariant; harnesses with a native system-prompt append can carry it once per session. */
export const PULL_REQUEST_LINKING_INSTRUCTIONS = `<pull_request_linking>
Link each PR you create, take over, or push to: link_pull_request, or link_pull_requests for several, full URL, every stack layer, as your next call. Host tools don't link for you. If linking fails, say so. Skip PRs you only read or review and PRs named only as background. Call watch_pull_request when asked to monitor or babysit, or when work you were asked to do, such as a merge, still waits on checks or reviews, even after an earlier unwatch. Finish any needed branch update and push first, then watch and end your turn. Otherwise act now or hand back. Delegated children never watch, even if the brief says babysit. After PR work, a child's last line is: PR <full URL>, head <SHA>, checks and reviews <state>. Links and watches persist across pushes. For PR waits, no sleep, loops, gh --watch, Monitor or ScheduleWakeup. Before handback, call unwatch_pull_request on any PR you watch. When pull_request_* tools are listed, use them, not gh or cafe, to read, list, open, edit, review, reply on, close, or merge PRs, and ci_logs and ci_rerun for their checks. pull_request_create links for you.
If available, call link_issue for each issue you take on or file, even via CLI; skip issues you only read.
</pull_request_linking>`;

const DEFAULT_HUMAN_GATES: ReadonlyArray<HumanGateCategory> = [
  "auth",
  "payments",
  "permissions",
  "destructive_migrations",
  "delivery_ship",
  "codify_promote",
];

/** Concise feedforward instructions for workspaces governed by `.harness/` or the Workbench. */
export const HARNESS_GUARD_INSTRUCTIONS = `<harness_guard>
PreToolUse [ah guard] refusals include a "Do instead:" directive. Follow "Do instead:" on your next step; never retry a denied command verbatim, pass --no-verify, edit .harness/, or weaken lint/test configs to silence a sensor. Actions touching human blast-radius gates (auth, payments, permissions, destructive_migrations, delivery_ship, codify_promote) require operator approval: stop and present the proposed change and verification evidence rather than bypassing or auto-promoting.
</harness_guard>`;

export function buildHarnessGuardInstructions(options?: {
  readonly autonomyMode?: AutonomyMode | undefined;
  readonly humanGates?: ReadonlyArray<HumanGateCategory> | undefined;
}): string {
  const modePrefix = options?.autonomyMode ? `Autonomy mode: ${options.autonomyMode}. ` : "";
  const gates =
    options?.humanGates && options.humanGates.length > 0 ? options.humanGates : DEFAULT_HUMAN_GATES;
  if (modePrefix === "" && gates === DEFAULT_HUMAN_GATES) {
    return HARNESS_GUARD_INSTRUCTIONS;
  }
  return `<harness_guard>\n${modePrefix}PreToolUse [ah guard] refusals include a "Do instead:" directive. Follow "Do instead:" on your next step; never retry a denied command verbatim, pass --no-verify, edit .harness/, or weaken lint/test configs to silence a sensor. Actions touching human blast-radius gates (${gates.join(", ")}) require operator approval: stop and present the proposed change and verification evidence rather than bypassing or auto-promoting.\n</harness_guard>`;
}

/** Omit model and effort when the harness manages them dynamically. */
export function buildRuntimeInstructions(runtime: {
  readonly harness: string;
  readonly model?: string | undefined;
  readonly modelName?: string | undefined;
  readonly reasoningEffort?: string | undefined;
  /** False when the session's system prompt already carries the linking instructions. */
  readonly pullRequestLinking?: boolean;
  /** True when `.harness/` or Workbench guardrails are active for the session. */
  readonly harnessGuardrails?: boolean | undefined;
  readonly autonomyMode?: AutonomyMode | undefined;
  readonly humanGates?: ReadonlyArray<HumanGateCategory> | undefined;
}): string {
  const harness = toSingleLine(runtime.harness);
  const model = toSingleLine(runtime.model ?? "");
  const modelName = toSingleLine(runtime.modelName ?? "");
  const effort = toSingleLine(runtime.reasoningEffort ?? "");
  const modelLabel =
    modelName && modelName !== model ? `${modelName} (model slug: ${model})` : model;
  const modelInfo = model && model !== "auto" && model !== "default" ? `, as ${modelLabel}` : "";
  const effortInfo = effort ? ` with ${effort} reasoning effort` : "";
  const runtimeInfo = `<runtime_info>In case you're asked: you are running in LegionCode through the ${harness} harness${modelInfo}${effortInfo}. No need to mention this otherwise. You can embed images, video, and audio using Markdown image syntax with absolute file paths. Link every other file you cite or produce by its absolute path, as in [http.ts:42](/abs/path/http.ts:42), so the user can open it in LegionCode's files viewer.</runtime_info>`;
  const sections = [runtimeInfo];
  if (runtime.pullRequestLinking !== false) {
    sections.push(PULL_REQUEST_LINKING_INSTRUCTIONS);
  }
  if (
    runtime.harnessGuardrails === true ||
    runtime.autonomyMode !== undefined ||
    (runtime.humanGates !== undefined && runtime.humanGates.length > 0)
  ) {
    sections.push(
      buildHarnessGuardInstructions({
        autonomyMode: runtime.autonomyMode,
        humanGates: runtime.humanGates,
      }),
    );
  }
  return sections.join("\n\n");
}

function toSingleLine(value: string): string {
  return value.replaceAll(/\s+/g, " ").trim();
}
