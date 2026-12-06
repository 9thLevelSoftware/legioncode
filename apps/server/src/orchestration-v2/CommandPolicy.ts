import {
  type ChatAttachment,
  CommandId,
  type OrchestrationV2Command,
  OrchestrationV2ProviderCapabilities,
  type OrchestrationV2GoalCommand,
  type OrchestrationV2ProviderGoalStatus,
  type OrchestrationV2Run,
  OrchestrationV2ThreadProjection,
  ProviderInstanceId,
  ThreadId,
} from "@legioncode/contracts";
import { latestExecutedRun } from "@legioncode/shared/orchestrationV2ThreadError";
import * as Context from "effect/Context";
import * as Effect from "effect/Effect";
import * as Layer from "effect/Layer";
import * as Schema from "effect/Schema";

export const SteeringExecutionPolicyV2 = Schema.Literals(["active_steering", "interrupt_restart"]);
export type SteeringExecutionPolicyV2 = typeof SteeringExecutionPolicyV2.Type;

export const ForkExecutionPolicyV2 = Schema.Literals(["native_fork", "portable_context"]);
export type ForkExecutionPolicyV2 = typeof ForkExecutionPolicyV2.Type;

export const CommandPolicyCapability = Schema.Literals([
  "queued_messages",
  "active_steering",
  "interrupt",
  "interrupt_restart_steering",
  "native_fork",
  "fork_from_turn",
  "rollback",
  "rollback_snapshot",
  "context_handoff",
  "strong_terminal_status",
]);
export type CommandPolicyCapability = typeof CommandPolicyCapability.Type;

export class CommandPolicyCapabilityUnsupportedError extends Schema.TaggedError<CommandPolicyCapabilityUnsupportedError>()(
  "CommandPolicyCapabilityUnsupportedError",
  {
    commandId: CommandId,
    threadId: ThreadId,
    providerInstanceId: ProviderInstanceId,
    capability: CommandPolicyCapability,
    detail: Schema.String,
  },
) {
  override get message(): string {
    return `${this.providerInstanceId} cannot satisfy ${this.capability} for command ${this.commandId}: ${this.detail}`;
  }
}

export const CommandPolicyV2Error = Schema.Union([CommandPolicyCapabilityUnsupportedError]);
export type CommandPolicyV2Error = typeof CommandPolicyV2Error.Type;

export const PreToolUseGuardRuleId = Schema.Literals([
  "destructive-rm-root",
  "git-no-verify",
  "direct-harness-write",
  "sensor-config-tamper",
]);
export type PreToolUseGuardRuleId = typeof PreToolUseGuardRuleId.Type;

export type PreToolUseCallerKind = "agent" | "client";

export type PreToolUseGuardDecision =
  | { readonly verdict: "allow" }
  | {
      readonly verdict: "deny";
      readonly ruleId: PreToolUseGuardRuleId;
      readonly reason: string;
      readonly doInstead: string;
      readonly message: string;
    };

export class CommandPolicyPreToolUseDeniedError extends Schema.TaggedError<CommandPolicyPreToolUseDeniedError>()(
  "CommandPolicyPreToolUseDeniedError",
  {
    commandId: CommandId,
    threadId: ThreadId,
    ruleId: PreToolUseGuardRuleId,
    reason: Schema.String,
    doInstead: Schema.String,
  },
) {
  override get message(): string {
    return formatPreToolUseDenial(this.ruleId, this.reason, this.doInstead);
  }
}

function formatPreToolUseDenial(
  ruleId: PreToolUseGuardRuleId,
  reason: string,
  doInstead: string,
): string {
  return `[ah guard] (${ruleId}) ${reason} Do instead: ${doInstead}`;
}

function denyPreToolUse(
  ruleId: PreToolUseGuardRuleId,
  reason: string,
  doInstead: string,
): PreToolUseGuardDecision {
  return {
    verdict: "deny",
    ruleId,
    reason,
    doInstead,
    message: formatPreToolUseDenial(ruleId, reason, doInstead),
  };
}

const ALLOW_PRE_TOOL_USE: PreToolUseGuardDecision = { verdict: "allow" };

const SENSOR_CONFIG_BASENAME_PATTERN =
  /^(?:\.oxlintrc(?:\.jsonc?)?|\.eslintrc(?:\.[a-z0-9]+)?|eslint\.config\.[cm]?[jt]s|biome\.jsonc?|vitest\.config\.[cm]?[jt]s|jest\.config\.[cm]?[jt]s|\.?lefthook\.ya?ml)$/iu;

function normalizeGuardPath(rawPath: string): string {
  return rawPath
    .trim()
    .replaceAll("\\", "/")
    .replace(/^(?:\.\/)+/u, "");
}

function touchesHarnessDirectory(rawPath: string): boolean {
  const normalized = normalizeGuardPath(rawPath);
  if (normalized === "") return false;
  const segments = normalized.split("/").filter(Boolean);
  return segments.some((seg) => seg.toLowerCase() === ".harness");
}

function touchesSensorConfigFile(rawPath: string): boolean {
  const normalized = normalizeGuardPath(rawPath);
  if (normalized === "") return false;
  const baseName = normalized.split("/").at(-1) ?? "";
  return SENSOR_CONFIG_BASENAME_PATTERN.test(baseName);
}

export function evaluatePreToolUseWritePath(
  targetPath: string,
  callerKind: PreToolUseCallerKind = "agent",
): PreToolUseGuardDecision {
  if (touchesHarnessDirectory(targetPath)) {
    const normalized = normalizeGuardPath(targetPath);
    if (callerKind === "client" && normalized === ".harness/policy.json") {
      return ALLOW_PRE_TOOL_USE;
    }
    return denyPreToolUse(
      "direct-harness-write",
      `Direct ${callerKind} write to '${normalized || targetPath}' under .harness/ is forbidden.`,
      "Treat .harness/ as read-only; submit rule or fixture proposals via legion_workbench_propose_lesson or ask a human operator to update .harness/policy.json in the Harness panel.",
    );
  }
  if (callerKind !== "client" && touchesSensorConfigFile(targetPath)) {
    const baseName = normalizeGuardPath(targetPath).split("/").at(-1) ?? targetPath;
    return denyPreToolUse(
      "sensor-config-tamper",
      `Agent modification of lint/test sensor configuration '${baseName}' is forbidden.`,
      "Fix the failing source or test code rather than weakening lint or test sensor configs, or propose a reviewed rule change via legion_workbench_propose_lesson.",
    );
  }
  return ALLOW_PRE_TOOL_USE;
}

function stripQuotedShellLiterals(command: string): string {
  return command.replace(/"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'/gu, '""');
}

function isProtectedDestructiveRmTarget(rawToken: string): boolean {
  const cleaned = rawToken
    .trim()
    .replace(/^["']|["']$/gu, "")
    .replaceAll("\\", "/");
  if (cleaned === "") return false;
  if (
    cleaned === "/" ||
    cleaned === "/*" ||
    cleaned === "~" ||
    cleaned === "~/" ||
    cleaned.startsWith("~/") ||
    cleaned === "$HOME" ||
    cleaned.startsWith("$HOME/") ||
    cleaned === "${HOME}" ||
    cleaned.startsWith("${HOME}/") ||
    cleaned === "." ||
    cleaned === "./" ||
    cleaned === ".." ||
    cleaned === "../"
  ) {
    return true;
  }
  const normalized = cleaned.replace(/\/+$/u, "");
  const segments = normalized.split("/").filter(Boolean);
  const last = (segments.at(-1) ?? "").toLowerCase();
  return (
    last === ".git" ||
    last === ".harness" ||
    segments.some((seg) => seg.toLowerCase() === ".git" || seg.toLowerCase() === ".harness")
  );
}

function splitShellSegments(command: string): ReadonlyArray<string> {
  return command
    .split(/(?:&&|\|\||;|\r?\n|\|)/u)
    .map((part) => part.trim())
    .filter(Boolean);
}

function hasRecursiveForceRm(segment: string): ReadonlyArray<string> | null {
  const tokens = segment.split(/\s+/u).filter(Boolean);
  let idx = 0;
  while (idx < tokens.length && /^(?:sudo|env|[A-Za-z_][A-Za-z0-9_]*=.*)$/u.test(tokens[idx]!)) {
    idx += 1;
  }
  const bin = (tokens[idx] ?? "").replace(/^.*[/\\]/u, "").toLowerCase();
  if (bin === "rm") {
    let hasRecursive = false;
    let hasForce = false;
    const targets: string[] = [];
    for (const token of tokens.slice(idx + 1)) {
      if (token === "--") continue;
      if (token.startsWith("--")) {
        if (token === "--recursive") hasRecursive = true;
        if (token === "--force") hasForce = true;
        if (token === "--no-preserve-root") {
          hasRecursive = true;
          hasForce = true;
        }
        continue;
      }
      if (token.startsWith("-") && token.length > 1) {
        const flags = token.slice(1);
        if (/[rR]/u.test(flags)) hasRecursive = true;
        if (/f/u.test(flags)) hasForce = true;
        continue;
      }
      targets.push(token);
    }
    return hasRecursive && hasForce ? targets : null;
  }

  if (bin === "remove-item" || bin === "ri" || bin === "del" || bin === "rmdir") {
    const lowerTokens = tokens.slice(idx + 1).map((t) => t.toLowerCase());
    const hasRecurse = lowerTokens.some((t) => t === "-recurse" || t === "-r" || t === "/s");
    const hasForce = lowerTokens.some((t) => t === "-force" || t === "/q");
    if (!hasRecurse || !hasForce) return null;
    return tokens.slice(idx + 1).filter((t) => !t.startsWith("-") && !t.startsWith("/"));
  }

  return null;
}

function checkGitHookBypass(unquotedCommand: string): PreToolUseGuardDecision | null {
  if (/\b(?:LEFTHOOK|HUSKY)\s*=\s*0\b/u.test(unquotedCommand)) {
    return denyPreToolUse(
      "git-no-verify",
      "Disabling git hook runners via LEFTHOOK=0 or HUSKY=0 is forbidden.",
      "Run git commands with repository hooks enabled and resolve any reported check failures in code.",
    );
  }
  for (const segment of splitShellSegments(unquotedCommand)) {
    const tokens = segment.split(/\s+/u).filter(Boolean);
    const gitIdx = tokens.findIndex((tok) => tok.replace(/^.*[/\\]/u, "").toLowerCase() === "git");
    if (gitIdx === -1) continue;
    const rest = tokens.slice(gitIdx + 1);
    const subcommand = rest.find((tok) => !tok.startsWith("-"))?.toLowerCase();
    if (!subcommand) continue;
    const hasNoVerifyLong = rest.some((tok) => tok === "--no-verify");
    const hasCommitShortNoVerify =
      (subcommand === "commit" || subcommand === "merge") &&
      rest.some(
        (tok) => tok.startsWith("-") && !tok.startsWith("--") && tok.slice(1).includes("n"),
      );
    if (hasNoVerifyLong || hasCommitShortNoVerify) {
      return denyPreToolUse(
        "git-no-verify",
        `Bypassing git verification hooks on 'git ${subcommand}' is forbidden.`,
        "Run git commands without --no-verify (or -n) and fix any lint, typecheck, or test failures surfaced by hooks.",
      );
    }
  }
  return null;
}

function extractShellWriteCandidates(command: string): ReadonlyArray<string> {
  const candidates: string[] = [];
  for (const match of command.matchAll(/(?:1?>>?|2>>?)\s*([^\s;|&<>]+)/gu)) {
    if (match[1]) candidates.push(match[1].replace(/^["']|["']$/gu, ""));
  }
  for (const segment of splitShellSegments(command)) {
    const tokens = segment.split(/\s+/u).filter(Boolean);
    const first = (tokens[0] ?? "").replace(/^.*[/\\]/u, "").toLowerCase();
    if (
      first === "tee" ||
      first === "touch" ||
      first === "mkdir" ||
      first === "rm" ||
      first === "unlink" ||
      first === "cp" ||
      first === "mv" ||
      first === "set-content" ||
      first === "add-content" ||
      first === "out-file" ||
      first === "remove-item"
    ) {
      for (const tok of tokens.slice(1)) {
        if (!tok.startsWith("-")) {
          candidates.push(tok.replace(/^["']|["']$/gu, ""));
        }
      }
    }
    if (first === "sed" && tokens.some((t) => t === "-i" || t.startsWith("-i"))) {
      const last = tokens.at(-1);
      if (last && !last.startsWith("-")) {
        candidates.push(last.replace(/^["']|["']$/gu, ""));
      }
    }
  }
  return candidates;
}

export function evaluatePreToolUseCommand(
  command: string,
  callerKind: PreToolUseCallerKind = "agent",
): PreToolUseGuardDecision {
  const trimmed = command.trim();
  if (trimmed === "") return ALLOW_PRE_TOOL_USE;

  for (const segment of splitShellSegments(trimmed)) {
    const rmTargets = hasRecursiveForceRm(segment);
    if (rmTargets !== null && rmTargets.some(isProtectedDestructiveRmTarget)) {
      return denyPreToolUse(
        "destructive-rm-root",
        `Destructive recursive delete '${segment}' targets a protected root, .git, or .harness path.`,
        "Remove only specific workspace files within allowed contract paths, or discard isolated worktrees through LegionCode's worktree cleanup.",
      );
    }
  }

  const unquoted = stripQuotedShellLiterals(trimmed);
  const hookDenial = checkGitHookBypass(unquoted);
  if (hookDenial !== null) return hookDenial;

  for (const candidate of extractShellWriteCandidates(trimmed)) {
    const pathDecision = evaluatePreToolUseWritePath(candidate, callerKind);
    if (pathDecision.verdict === "deny") {
      return pathDecision;
    }
  }

  return ALLOW_PRE_TOOL_USE;
}

type MessageDispatchMode = Extract<
  OrchestrationV2Command,
  { readonly type: "message.dispatch" }
>["dispatchMode"];

/**
 * A message that signs a provider account out at turn start, as `providerAuthLogout` does.
 * With attachments the same text is an ordinary prompt.
 */
export function isProviderSignOutPrompt(message: {
  readonly text: string;
  readonly attachments: ReadonlyArray<ChatAttachment>;
}): boolean {
  return message.attachments.length === 0 && message.text.trim().toLowerCase() === "/logout";
}

export function isNativeMaintenanceCommand(message: {
  readonly text: string;
  readonly attachments: ReadonlyArray<ChatAttachment>;
  readonly context?: import("@legioncode/contracts").OrchestrationMessageContext | undefined;
}): boolean {
  return (
    message.attachments.length === 0 &&
    ["/compact", "/logout"].includes(message.text.trim().toLowerCase())
  );
}

/**
 * A goal command sent into active work stops that work when it starts or
 * replaces goal work, or ends a goal that is driving the run.
 */
export function goalCommandStopsActiveRun(
  command: OrchestrationV2GoalCommand,
  goalStatus: OrchestrationV2ProviderGoalStatus | null,
): boolean {
  switch (command.type) {
    case "set":
    case "resume":
      return true;
    case "clear":
    case "pause":
      return goalStatus === "active";
    case "show":
      return false;
  }
}

export function resolveMessageDispatchIntent(
  projection: OrchestrationV2ThreadProjection,
  requestedMode: MessageDispatchMode,
  deliveryIntent?: "auto" | "steer" | "restart",
): MessageDispatchMode {
  const mode = resolveDeliveryIntent(projection, requestedMode, deliveryIntent);
  if (mode.type !== "steer_active") return mode;
  // Compaction and sign-out cannot accept steers; queue follow-ups.
  const target = projection.runs.find((run) => run.id === mode.targetRunId);
  const targetMessage = projection.messages.find((message) => message.id === target?.userMessageId);
  if (targetMessage !== undefined && isNativeMaintenanceCommand(targetMessage)) {
    return { type: "queue_after_active" };
  }
  // A provider that can neither steer nor restart its turn takes the message after the turn.
  const turns =
    target === undefined || !isActiveRun(target)
      ? undefined
      : providerTurnCapabilities(projection, target);
  return turns !== undefined && !turns.supportsActiveSteering && providerSwitchWaitsForTurn(turns)
    ? { type: "queue_after_active" }
    : mode;
}

/** A run that still owns the thread's provider turn. */
export function isActiveRun(run: OrchestrationV2Run): boolean {
  return (
    run.status === "preparing" ||
    run.status === "starting" ||
    run.status === "running" ||
    run.status === "waiting"
  );
}

/**
 * Providers that key forks on native turn ids can only fork a busy source from a turn with one;
 * a synthetic or missing boundary would fork the live conversation, including the running turn.
 */
export function canForkBusySourceNatively(
  capabilities: OrchestrationV2ProviderCapabilities,
  hasNativeTurnBoundary: boolean,
): boolean {
  return (
    capabilities.threads.canForkWhileSourceRunning === true &&
    (hasNativeTurnBoundary || !capabilities.turns.exposesNativeTurnId)
  );
}

/** The run a follow-up to a finished child binds to: the latest active one, else the last that ran. */
export function followUpOwnerRun(
  runs: ReadonlyArray<OrchestrationV2Run>,
): OrchestrationV2Run | null {
  return (
    runs.filter(isActiveRun).toSorted((a, b) => b.ordinal - a.ordinal)[0] ?? latestExecutedRun(runs)
  );
}

/** A provider that cannot restart its turn for new input runs a provider switch after the turn. */
export function providerSwitchWaitsForTurn(
  turns: OrchestrationV2ProviderCapabilities["turns"],
): boolean {
  return (
    turns.supportsQueuedMessages &&
    !(turns.supportsInterrupt && turns.supportsSteeringByInterruptRestart)
  );
}

export function providerTurnCapabilities(
  projection: OrchestrationV2ThreadProjection,
  run: OrchestrationV2Run,
) {
  const providerThread = projection.providerThreads.find(
    (candidate) => candidate.id === run.providerThreadId,
  );
  const providerSession =
    providerThread?.providerSessionId == null
      ? undefined
      : projection.providerSessions.find(
          (candidate) => candidate.id === providerThread.providerSessionId,
        );
  return providerSession?.capabilities.turns;
}

function resolveDeliveryIntent(
  projection: OrchestrationV2ThreadProjection,
  requestedMode: MessageDispatchMode,
  deliveryIntent?: "auto" | "steer" | "restart",
): MessageDispatchMode {
  if (deliveryIntent === undefined) return requestedMode;

  const activeRun = projection.runs.findLast(isActiveRun);
  if (activeRun === undefined) return { type: "start_immediately" };
  if (deliveryIntent === "steer") {
    return { type: "steer_active", targetRunId: activeRun.id };
  }
  if (deliveryIntent === "restart") {
    return { type: "restart_active", targetRunId: activeRun.id };
  }
  // A run can be active before its provider turn starts or after it finishes.
  // Queue automatic input in those gaps so steering cannot reject the message.
  if (
    activeRun.status === "preparing" ||
    activeRun.status === "starting" ||
    !projection.providerTurns.some(
      (turn) => turn.runAttemptId === activeRun.activeAttemptId && turn.status === "running",
    )
  ) {
    return { type: "queue_after_active" };
  }

  const capabilities = providerTurnCapabilities(projection, activeRun);
  if (capabilities?.supportsActiveSteering === true) {
    return { type: "steer_active", targetRunId: activeRun.id };
  }
  if (capabilities?.supportsQueuedMessages === true) {
    return { type: "queue_after_active" };
  }
  if (capabilities?.supportsSteeringByInterruptRestart === true) {
    return { type: "restart_active", targetRunId: activeRun.id };
  }
  return { type: "queue_after_active" };
}

interface CapabilityCheckInput {
  readonly commandId: CommandId;
  readonly threadId: ThreadId;
  readonly providerInstanceId: ProviderInstanceId;
  readonly capabilities: OrchestrationV2ProviderCapabilities;
}

export interface CommandPolicyV2Shape {
  readonly ensureQueuedMessages: (
    input: CapabilityCheckInput,
  ) => Effect.Effect<void, CommandPolicyV2Error>;
  readonly decideSteeringExecution: (
    input: CapabilityCheckInput & {
      readonly forceRestart?: boolean;
    },
  ) => Effect.Effect<SteeringExecutionPolicyV2, CommandPolicyV2Error>;
  readonly ensureInterrupt: (
    input: CapabilityCheckInput,
  ) => Effect.Effect<void, CommandPolicyV2Error>;
  readonly ensureNativeFork: (
    input: CapabilityCheckInput & {
      readonly fromSpecificTurn: boolean;
    },
  ) => Effect.Effect<void, CommandPolicyV2Error>;
  readonly decideForkExecution: (
    input: CapabilityCheckInput & {
      readonly sameProvider: boolean;
      readonly hasStrongNativeSource: boolean;
      readonly hasNativeTurnBoundary: boolean;
      readonly sourceRunStatus: OrchestrationV2Run["status"];
      readonly fromSpecificTurn: boolean;
      /** Later source runs are still active. */
      readonly sourceBusy: boolean;
    },
  ) => Effect.Effect<ForkExecutionPolicyV2, CommandPolicyV2Error>;
  readonly ensureRollback: (
    input: CapabilityCheckInput,
  ) => Effect.Effect<void, CommandPolicyV2Error>;
  readonly ensureContextHandoff: (
    input: CapabilityCheckInput & {
      readonly strategy: "fork_delta_context" | "delta_context" | "full_thread_summary";
    },
  ) => Effect.Effect<void, CommandPolicyV2Error>;
  readonly ensurePreToolUseAllowed: (input: {
    readonly commandId: CommandId;
    readonly threadId: ThreadId;
    readonly shellCommand?: string | undefined;
    readonly targetPaths?: ReadonlyArray<string> | undefined;
    readonly callerKind?: PreToolUseCallerKind | undefined;
  }) => Effect.Effect<void, CommandPolicyPreToolUseDeniedError>;
}

export class CommandPolicyV2 extends Context.Service<CommandPolicyV2, CommandPolicyV2Shape>()(
  "legioncode/orchestration-v2/CommandPolicy/CommandPolicyV2",
) {}

function unsupported(
  input: CapabilityCheckInput,
  capability: CommandPolicyCapability,
  detail: string,
) {
  return new CommandPolicyCapabilityUnsupportedError({
    commandId: input.commandId,
    threadId: input.threadId,
    providerInstanceId: input.providerInstanceId,
    capability,
    detail,
  });
}

const ensureQueuedMessages: CommandPolicyV2Shape["ensureQueuedMessages"] = (input) =>
  input.capabilities.turns.supportsQueuedMessages
    ? Effect.void
    : Effect.fail(
        unsupported(
          input,
          "queued_messages",
          "providerInstanceId does not support app-owned queued turns",
        ),
      );

const decideSteeringExecution: CommandPolicyV2Shape["decideSteeringExecution"] = (input) => {
  if (!input.forceRestart && input.capabilities.turns.supportsActiveSteering) {
    return Effect.succeed("active_steering");
  }
  if (
    input.capabilities.turns.supportsInterrupt &&
    input.capabilities.turns.supportsSteeringByInterruptRestart
  ) {
    return Effect.succeed("interrupt_restart");
  }
  return Effect.fail(
    unsupported(
      input,
      input.forceRestart || input.capabilities.turns.supportsInterrupt
        ? "interrupt_restart_steering"
        : "active_steering",
      input.forceRestart
        ? "providerInstanceId cannot satisfy a required interrupt-and-restart"
        : "providerInstanceId cannot steer active turns directly or by interrupt-and-restart",
    ),
  );
};

const ensureInterrupt: CommandPolicyV2Shape["ensureInterrupt"] = (input) =>
  input.capabilities.turns.supportsInterrupt
    ? Effect.void
    : Effect.fail(
        unsupported(input, "interrupt", "providerInstanceId does not support turn interrupts"),
      );

const ensureNativeFork: CommandPolicyV2Shape["ensureNativeFork"] = (input) => {
  if (!input.capabilities.threads.canForkThread) {
    return Effect.fail(
      unsupported(input, "native_fork", "providerInstanceId does not support native thread forks"),
    );
  }
  if (input.fromSpecificTurn && !input.capabilities.threads.canForkFromTurn) {
    return Effect.fail(
      unsupported(
        input,
        "fork_from_turn",
        "providerInstanceId cannot fork from a specific completed turn",
      ),
    );
  }
  if (input.capabilities.identity.nativeThreadIds !== "strong") {
    return Effect.fail(
      unsupported(
        input,
        "native_fork",
        "providerInstanceId does not expose strong native thread ids",
      ),
    );
  }
  return Effect.void;
};

const ensureRollback: CommandPolicyV2Shape["ensureRollback"] = (input) => {
  // Without native truncation, the next turn replays the kept conversation as a handoff.
  if (
    !input.capabilities.threads.canRollbackThread ||
    (!input.capabilities.checkpointing.providerCanRollbackConversation &&
      !input.capabilities.context.canConsumeHandoffSummaries)
  ) {
    return Effect.fail(
      unsupported(input, "rollback", "providerInstanceId conversation rollback is unavailable"),
    );
  }
  if (!input.capabilities.checkpointing.providerRollbackReturnsSnapshot) {
    return Effect.fail(
      unsupported(
        input,
        "rollback_snapshot",
        "rollback must return a providerInstanceId thread snapshot",
      ),
    );
  }
  return Effect.void;
};

const ensureContextHandoff: CommandPolicyV2Shape["ensureContextHandoff"] = (input) => {
  if (!input.capabilities.context.canConsumeHandoffSummaries) {
    return Effect.fail(
      unsupported(input, "context_handoff", "providerInstanceId cannot consume handoff summaries"),
    );
  }
  if (!input.capabilities.context.acceptsSyntheticUserContext) {
    return Effect.fail(
      unsupported(
        input,
        "context_handoff",
        "providerInstanceId cannot receive synthetic user context",
      ),
    );
  }
  if (
    (input.strategy === "fork_delta_context" || input.strategy === "delta_context") &&
    !input.capabilities.context.supportsDeltaHandoff
  ) {
    return Effect.fail(
      unsupported(input, "context_handoff", "providerInstanceId does not support delta handoff"),
    );
  }
  if (
    input.strategy === "full_thread_summary" &&
    !input.capabilities.context.supportsFullThreadHandoff
  ) {
    return Effect.fail(
      unsupported(
        input,
        "context_handoff",
        "providerInstanceId does not support full-thread handoff",
      ),
    );
  }
  return Effect.void;
};

const decideForkExecution: CommandPolicyV2Shape["decideForkExecution"] = (input) => {
  // Unsuccessful runs may lack native cursors; fork bounded transcripts to exclude later turns.
  const canForkNatively =
    (input.sourceRunStatus === "completed" || input.sourceRunStatus === "waiting") &&
    input.sameProvider &&
    input.hasStrongNativeSource &&
    (!input.sourceBusy ||
      canForkBusySourceNatively(input.capabilities, input.hasNativeTurnBoundary)) &&
    input.capabilities.threads.canForkThread &&
    (!input.fromSpecificTurn || input.capabilities.threads.canForkFromTurn) &&
    input.capabilities.identity.nativeThreadIds === "strong";

  if (canForkNatively) {
    return Effect.succeed("native_fork");
  }

  return ensureContextHandoff({
    commandId: input.commandId,
    threadId: input.threadId,
    providerInstanceId: input.providerInstanceId,
    capabilities: input.capabilities,
    strategy: "full_thread_summary",
  }).pipe(Effect.as("portable_context"));
};

const ensurePreToolUseAllowed: CommandPolicyV2Shape["ensurePreToolUseAllowed"] = (input) => {
  const callerKind = input.callerKind ?? "agent";
  if (input.shellCommand !== undefined) {
    const decision = evaluatePreToolUseCommand(input.shellCommand, callerKind);
    if (decision.verdict === "deny") {
      return Effect.fail(
        new CommandPolicyPreToolUseDeniedError({
          commandId: input.commandId,
          threadId: input.threadId,
          ruleId: decision.ruleId,
          reason: decision.reason,
          doInstead: decision.doInstead,
        }),
      );
    }
  }
  for (const targetPath of input.targetPaths ?? []) {
    const decision = evaluatePreToolUseWritePath(targetPath, callerKind);
    if (decision.verdict === "deny") {
      return Effect.fail(
        new CommandPolicyPreToolUseDeniedError({
          commandId: input.commandId,
          threadId: input.threadId,
          ruleId: decision.ruleId,
          reason: decision.reason,
          doInstead: decision.doInstead,
        }),
      );
    }
  }
  return Effect.void;
};

export const layer: Layer.Layer<CommandPolicyV2> = Layer.succeed(CommandPolicyV2, {
  ensureQueuedMessages,
  decideSteeringExecution,
  ensureInterrupt,
  ensureNativeFork,
  decideForkExecution,
  ensureRollback,
  ensureContextHandoff,
  ensurePreToolUseAllowed,
});
