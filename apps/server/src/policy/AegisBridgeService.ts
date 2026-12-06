import {
  type AegisCanaryStatus,
  HarnessRuleOverride,
  HarnessRuleVerdict,
} from "@legioncode/contracts";
import * as Context from "effect/Context";
import * as DateTime from "effect/DateTime";
import * as Effect from "effect/Effect";
import * as FileSystem from "effect/FileSystem";
import * as Layer from "effect/Layer";
import * as Option from "effect/Option";
import * as Path from "effect/Path";
import * as Schema from "effect/Schema";

import * as ProcessRunner from "../processRunner.ts";
import * as WorkspacePaths from "../workspace/WorkspacePaths.ts";

const HARNESS_DIR_NAME = ".harness";
const POLICY_FILE_NAME = "policy.json";
const METRICS_FILE_NAME = "metrics.jsonl";
const BUGS_REL_DIR = ".harness/memory/bugs";
const HOOK_TESTS_REL_DIR = ".harness/hook_tests";
const AH_PROBE_TIMEOUT = "5 seconds";
const AH_PROBE_MAX_BYTES = 256 * 1024;
const MAX_METRICS_BYTES = 2 * 1024 * 1024;

const PolicyDocumentSchema = Schema.Struct({
  version: Schema.optionalKey(Schema.Number),
  updatedAt: Schema.optionalKey(Schema.String),
  overrides: Schema.optionalKey(Schema.Array(HarnessRuleOverride)),
  rules: Schema.optionalKey(
    Schema.Array(
      Schema.Struct({
        id: Schema.optionalKey(Schema.String),
        ruleId: Schema.optionalKey(Schema.String),
        verdict: HarnessRuleVerdict,
        pattern: Schema.optionalKey(Schema.NullOr(Schema.String)),
        reason: Schema.optionalKey(Schema.NullOr(Schema.String)),
      }),
    ),
  ),
});

const PolicyDocumentJson = Schema.fromJsonString(PolicyDocumentSchema);
const decodePolicyDocumentOption = Schema.decodeUnknownOption(PolicyDocumentJson);
const encodeJsonUnknown = Schema.encodeSync(Schema.fromJsonString(Schema.Unknown));

const MetricsEntrySchema = Schema.Struct({
  id: Schema.optionalKey(Schema.String),
  incidentId: Schema.optionalKey(Schema.String),
  ruleId: Schema.optionalKey(Schema.String),
  rule_id: Schema.optionalKey(Schema.String),
  verdict: Schema.optionalKey(Schema.String),
  decision: Schema.optionalKey(Schema.String),
  command: Schema.optionalKey(Schema.String),
  tool: Schema.optionalKey(Schema.String),
  reason: Schema.optionalKey(Schema.String),
  timestamp: Schema.optionalKey(Schema.String),
});
const decodeMetricsEntryOption = Schema.decodeUnknownOption(
  Schema.fromJsonString(MetricsEntrySchema),
);

const AhDoctorJsonSchema = Schema.Struct({
  version: Schema.optionalKey(Schema.String),
  cliVersion: Schema.optionalKey(Schema.String),
  totalChecks: Schema.optionalKey(Schema.Number),
  total_checks: Schema.optionalKey(Schema.Number),
  passedChecks: Schema.optionalKey(Schema.Number),
  passed_checks: Schema.optionalKey(Schema.Number),
  ok: Schema.optionalKey(Schema.Boolean),
  healthy: Schema.optionalKey(Schema.Boolean),
  message: Schema.optionalKey(Schema.String),
  checks: Schema.optionalKey(
    Schema.Array(
      Schema.Struct({
        passed: Schema.optionalKey(Schema.Boolean),
        status: Schema.optionalKey(Schema.String),
      }),
    ),
  ),
});
const decodeAhDoctorOption = Schema.decodeUnknownOption(Schema.fromJsonString(AhDoctorJsonSchema));

const AhStatsJsonSchema = Schema.Struct({
  deniedIncidents: Schema.optionalKey(Schema.Number),
  denied: Schema.optionalKey(Schema.Number),
  askedIncidents: Schema.optionalKey(Schema.Number),
  asked: Schema.optionalKey(Schema.Number),
});
const decodeAhStatsOption = Schema.decodeUnknownOption(Schema.fromJsonString(AhStatsJsonSchema));

export type AegisCallerKind = "client" | "agent_token";

export interface AegisRecurringRuleMetric {
  readonly ruleId: string;
  readonly verdict: "deny" | "ask";
  readonly count: number;
  readonly incidentIds: ReadonlyArray<string>;
  readonly latestReason: string | null;
}

export interface AegisBugMemoryRecord {
  readonly bugId: string;
  readonly relativePath: string;
  readonly title: string;
  readonly summary: string;
  readonly ruleId: string | null;
  readonly recurrenceCount: number;
}

export interface AegisWorkspaceInspection {
  readonly harnessPresent: boolean;
  readonly policyOverrides: ReadonlyArray<HarnessRuleOverride>;
  readonly canary: AegisCanaryStatus;
  readonly recurringIncidents: ReadonlyArray<AegisRecurringRuleMetric>;
  readonly bugs: ReadonlyArray<AegisBugMemoryRecord>;
  readonly hookFixtureCount: number;
}

export class AegisPolicyHumanOnlyError extends Schema.TaggedError<AegisPolicyHumanOnlyError>()(
  "AegisPolicyHumanOnlyError",
  {
    operation: Schema.Literal("update-policy"),
  },
) {
  override get message(): string {
    return "Updating .harness/policy.json requires an authenticated human client session; agent callers are forbidden.";
  }
}

export class AegisWorkspaceConfinementError extends Schema.TaggedError<AegisWorkspaceConfinementError>()(
  "AegisWorkspaceConfinementError",
  {
    workspaceRoot: Schema.String,
    relativePath: Schema.String,
    reason: Schema.Literals(["outside-root", "symlink-disallowed", "workspace-missing"]),
  },
) {
  override get message(): string {
    return `Harness path '${this.relativePath}' violated workspace confinement (${this.reason}).`;
  }
}

export class AegisBridgeIoError extends Schema.TaggedError<AegisBridgeIoError>()(
  "AegisBridgeIoError",
  {
    operation: Schema.Literals(["inspect", "write-policy"]),
    relativePath: Schema.String,
    cause: Schema.Defect(),
  },
) {
  override get message(): string {
    return `Aegis harness '${this.operation}' failed for '${this.relativePath}'.`;
  }
}

export const AegisBridgeError = Schema.Union([
  AegisPolicyHumanOnlyError,
  AegisWorkspaceConfinementError,
  AegisBridgeIoError,
]);
export type AegisBridgeError = typeof AegisBridgeError.Type;

export class AegisBridgeService extends Context.Service<
  AegisBridgeService,
  {
    readonly inspectWorkspace: (
      workspaceRoot: string,
    ) => Effect.Effect<AegisWorkspaceInspection, AegisBridgeError>;
    readonly updatePolicyOverrides: (input: {
      readonly workspaceRoot: string;
      readonly callerKind: AegisCallerKind;
      readonly overrides: ReadonlyArray<HarnessRuleOverride>;
    }) => Effect.Effect<
      {
        readonly overrides: ReadonlyArray<HarnessRuleOverride>;
        readonly updatedAt: string;
        readonly policyPath: string;
      },
      AegisBridgeError
    >;
  }
>()("legioncode/policy/AegisBridgeService") {}

function parseSimpleBugYaml(
  fileName: string,
  relativePath: string,
  content: string,
): AegisBugMemoryRecord {
  const fields = new Map<string, string>();
  for (const rawLine of content.split(/\r?\n/u)) {
    const trimmed = rawLine.trim();
    if (trimmed === "" || trimmed.startsWith("#")) continue;
    const colonIdx = trimmed.indexOf(":");
    if (colonIdx <= 0) continue;
    const key = trimmed.slice(0, colonIdx).trim();
    const rawVal = trimmed
      .slice(colonIdx + 1)
      .trim()
      .replace(/^["']|["']$/gu, "");
    if (rawVal !== "") {
      fields.set(key, rawVal);
    }
  }
  const stem = fileName.replace(/\.ya?ml$/iu, "");
  const bugId = fields.get("id") ?? fields.get("bug_id") ?? stem;
  const title = fields.get("title") ?? fields.get("name") ?? `Incident ${bugId}`;
  const summary =
    fields.get("summary") ?? fields.get("description") ?? fields.get("root_cause") ?? "";
  const ruleId = fields.get("rule_id") ?? fields.get("ruleId") ?? null;
  const parsedCount = Number.parseInt(
    fields.get("recurrence_count") ?? fields.get("occurrences") ?? "1",
    10,
  );
  return {
    bugId,
    relativePath,
    title,
    summary,
    ruleId,
    recurrenceCount: Number.isFinite(parsedCount) && parsedCount >= 1 ? parsedCount : 1,
  };
}

function parseMetricsJsonl(raw: string): {
  readonly deniedIncidents: number;
  readonly askedIncidents: number;
  readonly recurringIncidents: ReadonlyArray<AegisRecurringRuleMetric>;
} {
  let deniedIncidents = 0;
  let askedIncidents = 0;
  const grouped = new Map<
    string,
    {
      verdict: "deny" | "ask";
      count: number;
      incidentIds: string[];
      latestReason: string | null;
    }
  >();

  let lineIndex = 0;
  for (const line of raw.split(/\r?\n/u)) {
    const trimmed = line.trim();
    if (trimmed === "") continue;
    lineIndex += 1;
    const decoded = decodeMetricsEntryOption(trimmed);
    if (Option.isNone(decoded)) continue;
    const entry = decoded.value;
    const verdictRaw = (entry.verdict ?? entry.decision ?? "").trim().toLowerCase();
    const verdict =
      verdictRaw === "deny" || verdictRaw === "denied"
        ? "deny"
        : verdictRaw === "ask" || verdictRaw === "asked"
          ? "ask"
          : null;
    if (verdict === null) continue;
    if (verdict === "deny") deniedIncidents += 1;
    else askedIncidents += 1;

    const ruleId = (entry.ruleId ?? entry.rule_id ?? "").trim();
    if (ruleId === "") continue;
    const incidentId = (entry.incidentId ?? entry.id ?? `metrics-${lineIndex}`).trim();
    const current = grouped.get(ruleId) ?? {
      verdict,
      count: 0,
      incidentIds: [],
      latestReason: null,
    };
    current.count += 1;
    if (verdict === "deny") current.verdict = "deny";
    if (current.incidentIds.length < 10 && !current.incidentIds.includes(incidentId)) {
      current.incidentIds.push(incidentId);
    }
    if (entry.reason && entry.reason.trim() !== "") {
      current.latestReason = entry.reason.trim();
    }
    grouped.set(ruleId, current);
  }

  const recurringIncidents: AegisRecurringRuleMetric[] = [];
  for (const [ruleId, stats] of grouped.entries()) {
    if (stats.count >= 2) {
      recurringIncidents.push({
        ruleId,
        verdict: stats.verdict,
        count: stats.count,
        incidentIds: stats.incidentIds,
        latestReason: stats.latestReason,
      });
    }
  }
  recurringIncidents.sort((a, b) => b.count - a.count || a.ruleId.localeCompare(b.ruleId));

  return { deniedIncidents, askedIncidents, recurringIncidents };
}

const make = Effect.gen(function* () {
  const fileSystem = yield* FileSystem.FileSystem;
  const path = yield* Path.Path;
  const workspacePaths = yield* WorkspacePaths.WorkspacePaths;
  const processRunner = yield* ProcessRunner.ProcessRunner;

  const ensureNotSymlink = Effect.fn("AegisBridgeService.ensureNotSymlink")(function* (
    workspaceRoot: string,
    relativePath: string,
    absolutePath: string,
  ) {
    const isLink = yield* fileSystem.readLink(absolutePath).pipe(
      Effect.as(true),
      Effect.orElseSucceed(() => false),
    );
    if (isLink) {
      return yield* new AegisWorkspaceConfinementError({
        workspaceRoot,
        relativePath,
        reason: "symlink-disallowed",
      });
    }
  });

  const ensureRealPathWithinWorkspace = Effect.fn(
    "AegisBridgeService.ensureRealPathWithinWorkspace",
  )(function* (realWorkspaceRoot: string, relativePath: string, targetPath: string) {
    const exists = yield* fileSystem.exists(targetPath).pipe(Effect.orElseSucceed(() => false));
    if (!exists) return;
    yield* ensureNotSymlink(realWorkspaceRoot, relativePath, targetPath);
    const realTarget = yield* fileSystem.realPath(targetPath).pipe(
      Effect.mapError(
        (cause) =>
          new AegisBridgeIoError({
            operation: "inspect",
            relativePath,
            cause,
          }),
      ),
    );
    const rel = path.relative(realWorkspaceRoot, realTarget).replaceAll(path.sep, "/");
    if (rel === ".." || rel.startsWith("../") || path.isAbsolute(rel)) {
      return yield* new AegisWorkspaceConfinementError({
        workspaceRoot: realWorkspaceRoot,
        relativePath,
        reason: "outside-root",
      });
    }
  });

  const resolveConfinedWorkspaceRoot = Effect.fn("AegisBridgeService.resolveConfinedWorkspaceRoot")(
    function* (workspaceRoot: string) {
      const normalized = yield* workspacePaths.normalizeWorkspaceRoot(workspaceRoot).pipe(
        Effect.mapError(
          () =>
            new AegisWorkspaceConfinementError({
              workspaceRoot,
              relativePath: ".",
              reason: "workspace-missing",
            }),
        ),
      );
      return yield* fileSystem.realPath(normalized).pipe(Effect.orElseSucceed(() => normalized));
    },
  );

  const probeAegisCli = Effect.fn("AegisBridgeService.probeAegisCli")(function* (input: {
    readonly workspaceRoot: string;
    readonly harnessPresent: boolean;
    readonly policyExists: boolean;
    readonly fileDeniedIncidents: number;
    readonly fileAskedIncidents: number;
    readonly checkedAt: string;
  }): Effect.fn.Return<AegisCanaryStatus> {
    const doctorExit = yield* processRunner
      .run({
        command: "ah",
        args: ["doctor", "--json"],
        cwd: input.workspaceRoot,
        timeout: AH_PROBE_TIMEOUT,
        maxOutputBytes: AH_PROBE_MAX_BYTES,
        outputMode: "truncate",
        timeoutBehavior: "timedOutResult",
      })
      .pipe(
        Effect.map((output) => ({ available: true as const, output })),
        Effect.catchTags({
          ProcessSpawnError: () => Effect.succeed({ available: false as const, output: null }),
          ProcessReadError: () => Effect.succeed({ available: false as const, output: null }),
          ProcessStdinError: () => Effect.succeed({ available: false as const, output: null }),
          ProcessOutputLimitError: () =>
            Effect.succeed({ available: false as const, output: null }),
          ProcessTimeoutError: () => Effect.succeed({ available: false as const, output: null }),
        }),
      );

    if (!doctorExit.available || doctorExit.output === null) {
      return {
        available: false,
        initialized: input.harnessPresent,
        state: input.harnessPresent ? "unavailable" : "uninitialized",
        cliVersion: null,
        policyPath: input.policyExists ? ".harness/policy.json" : null,
        totalChecks: 0,
        passedChecks: 0,
        deniedIncidents: input.fileDeniedIncidents,
        askedIncidents: input.fileAskedIncidents,
        checkedAt: input.checkedAt,
        message: input.harnessPresent
          ? "aegis-harness CLI (ah) is not installed on PATH; enforcing native LegionCode policy parity."
          : "Workspace has no .harness directory and ah CLI is not installed on PATH.",
      };
    }

    const statsOutput = yield* processRunner
      .run({
        command: "ah",
        args: ["stats", "--json"],
        cwd: input.workspaceRoot,
        timeout: AH_PROBE_TIMEOUT,
        maxOutputBytes: AH_PROBE_MAX_BYTES,
        outputMode: "truncate",
        timeoutBehavior: "timedOutResult",
      })
      .pipe(Effect.option);

    const parsedDoctor = decodeAhDoctorOption(doctorExit.output.stdout.trim());
    const parsedStats = Option.flatMap(statsOutput, (res) =>
      decodeAhStatsOption(res.stdout.trim()),
    );

    const cliVersionRaw = Option.flatMap(parsedDoctor, (doc) =>
      Option.fromNullishOr(doc.cliVersion ?? doc.version),
    ).pipe(
      Option.map((v) => v.trim()),
      Option.filter((v) => v.length > 0),
      Option.getOrNull,
    );

    const checksArray = Option.map(parsedDoctor, (doc) => doc.checks ?? []).pipe(
      Option.getOrElse(() => []),
    );
    const totalChecks = Math.max(
      0,
      Math.trunc(
        Option.flatMap(parsedDoctor, (doc) =>
          Option.fromNullishOr(doc.totalChecks ?? doc.total_checks),
        ).pipe(Option.getOrElse(() => checksArray.length)),
      ),
    );
    const passedChecks = Math.max(
      0,
      Math.trunc(
        Option.flatMap(parsedDoctor, (doc) =>
          Option.fromNullishOr(doc.passedChecks ?? doc.passed_checks),
        ).pipe(
          Option.getOrElse(
            () => checksArray.filter((c) => c.passed === true || c.status === "passed").length,
          ),
        ),
      ),
    );

    const deniedIncidents = Math.max(
      input.fileDeniedIncidents,
      Math.trunc(
        Option.flatMap(parsedStats, (st) =>
          Option.fromNullishOr(st.deniedIncidents ?? st.denied),
        ).pipe(Option.getOrElse(() => 0)),
      ),
    );
    const askedIncidents = Math.max(
      input.fileAskedIncidents,
      Math.trunc(
        Option.flatMap(parsedStats, (st) =>
          Option.fromNullishOr(st.askedIncidents ?? st.asked),
        ).pipe(Option.getOrElse(() => 0)),
      ),
    );

    const exitZero = !doctorExit.output.timedOut && Number(doctorExit.output.code ?? 1) === 0;
    const doctorHealthy = Option.map(
      parsedDoctor,
      (doc) => doc.healthy ?? doc.ok ?? (exitZero && passedChecks >= totalChecks),
    ).pipe(Option.getOrElse(() => exitZero));

    const state = !input.harnessPresent
      ? "uninitialized"
      : doctorHealthy && exitZero
        ? "healthy"
        : "degraded";

    const message = Option.flatMap(parsedDoctor, (doc) => Option.fromNullishOr(doc.message)).pipe(
      Option.getOrElse(() =>
        doctorExit.output.timedOut
          ? "ah doctor timed out during canary check."
          : state === "healthy"
            ? "aegis-harness canary checks passed."
            : doctorExit.output.stderr.trim() || "aegis-harness canary reported degraded status.",
      ),
    );

    return {
      available: true,
      initialized: input.harnessPresent,
      state,
      cliVersion: cliVersionRaw,
      policyPath: input.policyExists ? ".harness/policy.json" : null,
      totalChecks,
      passedChecks,
      deniedIncidents,
      askedIncidents,
      checkedAt: input.checkedAt,
      message,
    };
  });

  const inspectWorkspace: AegisBridgeService["Service"]["inspectWorkspace"] = Effect.fn(
    "AegisBridgeService.inspectWorkspace",
  )(function* (workspaceRoot) {
    const realRoot = yield* resolveConfinedWorkspaceRoot(workspaceRoot);
    const checkedAt = DateTime.formatIso(yield* DateTime.now);
    const harnessDir = path.join(realRoot, HARNESS_DIR_NAME);

    const harnessExists = yield* fileSystem
      .exists(harnessDir)
      .pipe(Effect.orElseSucceed(() => false));
    if (harnessExists) {
      yield* ensureRealPathWithinWorkspace(realRoot, HARNESS_DIR_NAME, harnessDir);
    }

    let policyOverrides: HarnessRuleOverride[] = [];
    let policyExists = false;
    let deniedIncidents = 0;
    let askedIncidents = 0;
    let recurringIncidents: ReadonlyArray<AegisRecurringRuleMetric> = [];
    const bugs: AegisBugMemoryRecord[] = [];
    let hookFixtureCount = 0;

    if (harnessExists) {
      const policyFile = path.join(harnessDir, POLICY_FILE_NAME);
      policyExists = yield* fileSystem.exists(policyFile).pipe(Effect.orElseSucceed(() => false));
      if (policyExists) {
        yield* ensureRealPathWithinWorkspace(realRoot, ".harness/policy.json", policyFile);
        const rawPolicy = yield* fileSystem
          .readFileString(policyFile)
          .pipe(Effect.orElseSucceed(() => ""));
        const decodedPolicy = decodePolicyDocumentOption(rawPolicy);
        if (Option.isSome(decodedPolicy)) {
          const doc = decodedPolicy.value;
          const fromOverrides = doc.overrides ?? [];
          const fromRules = (doc.rules ?? []).flatMap((rule) => {
            const ruleId = (rule.ruleId ?? rule.id ?? "").trim();
            if (ruleId === "") return [];
            return [
              {
                ruleId,
                verdict: rule.verdict,
                pattern: rule.pattern && rule.pattern.trim() !== "" ? rule.pattern.trim() : null,
                reason: rule.reason ?? null,
              } satisfies HarnessRuleOverride,
            ];
          });
          policyOverrides = [...fromOverrides, ...fromRules];
        }
      }

      const metricsFile = path.join(harnessDir, METRICS_FILE_NAME);
      const metricsExists = yield* fileSystem
        .exists(metricsFile)
        .pipe(Effect.orElseSucceed(() => false));
      if (metricsExists) {
        yield* ensureRealPathWithinWorkspace(realRoot, ".harness/metrics.jsonl", metricsFile);
        const stat = yield* fileSystem.stat(metricsFile).pipe(Effect.option);
        const withinLimit = Option.map(stat, (info) => Number(info.size) <= MAX_METRICS_BYTES).pipe(
          Option.getOrElse(() => true),
        );
        if (withinLimit) {
          const rawMetrics = yield* fileSystem
            .readFileString(metricsFile)
            .pipe(Effect.orElseSucceed(() => ""));
          const parsedMetrics = parseMetricsJsonl(rawMetrics);
          deniedIncidents = parsedMetrics.deniedIncidents;
          askedIncidents = parsedMetrics.askedIncidents;
          recurringIncidents = parsedMetrics.recurringIncidents;
        }
      }

      const bugsDir = path.join(realRoot, ...BUGS_REL_DIR.split("/"));
      const bugsDirExists = yield* fileSystem
        .exists(bugsDir)
        .pipe(Effect.orElseSucceed(() => false));
      if (bugsDirExists) {
        yield* ensureRealPathWithinWorkspace(realRoot, BUGS_REL_DIR, bugsDir);
        const bugEntries = yield* fileSystem
          .readDirectory(bugsDir)
          .pipe(Effect.orElseSucceed(() => [] as string[]));
        const sortedBugs = bugEntries.filter((entry) => /^BUG-.*\.ya?ml$/iu.test(entry)).toSorted();
        for (const bugFile of sortedBugs) {
          const relBugPath = `${BUGS_REL_DIR}/${bugFile}`;
          const absBugPath = path.join(bugsDir, bugFile);
          yield* ensureRealPathWithinWorkspace(realRoot, relBugPath, absBugPath);
          const content = yield* fileSystem
            .readFileString(absBugPath)
            .pipe(Effect.orElseSucceed(() => ""));
          if (content.trim() !== "") {
            bugs.push(parseSimpleBugYaml(bugFile, relBugPath, content));
          }
        }
      }

      const hookTestsDir = path.join(realRoot, ...HOOK_TESTS_REL_DIR.split("/"));
      const hookTestsExists = yield* fileSystem
        .exists(hookTestsDir)
        .pipe(Effect.orElseSucceed(() => false));
      if (hookTestsExists) {
        yield* ensureRealPathWithinWorkspace(realRoot, HOOK_TESTS_REL_DIR, hookTestsDir);
        const entries = yield* fileSystem
          .readDirectory(hookTestsDir)
          .pipe(Effect.orElseSucceed(() => [] as string[]));
        hookFixtureCount = entries.filter((entry) => entry.endsWith(".json")).length;
      }
    }

    const canary = yield* probeAegisCli({
      workspaceRoot: realRoot,
      harnessPresent: harnessExists,
      policyExists,
      fileDeniedIncidents: deniedIncidents,
      fileAskedIncidents: askedIncidents,
      checkedAt,
    });

    return {
      harnessPresent: harnessExists,
      policyOverrides,
      canary,
      recurringIncidents,
      bugs,
      hookFixtureCount,
    };
  });

  const updatePolicyOverrides: AegisBridgeService["Service"]["updatePolicyOverrides"] = Effect.fn(
    "AegisBridgeService.updatePolicyOverrides",
  )(function* (input) {
    if (input.callerKind !== "client") {
      return yield* new AegisPolicyHumanOnlyError({ operation: "update-policy" });
    }
    const realRoot = yield* resolveConfinedWorkspaceRoot(input.workspaceRoot);
    const harnessDir = path.join(realRoot, HARNESS_DIR_NAME);
    const harnessExists = yield* fileSystem
      .exists(harnessDir)
      .pipe(Effect.orElseSucceed(() => false));
    if (harnessExists) {
      yield* ensureRealPathWithinWorkspace(realRoot, HARNESS_DIR_NAME, harnessDir);
    } else {
      yield* fileSystem.makeDirectory(harnessDir, { recursive: true }).pipe(
        Effect.mapError(
          (cause) =>
            new AegisBridgeIoError({
              operation: "write-policy",
              relativePath: HARNESS_DIR_NAME,
              cause,
            }),
        ),
      );
    }

    const policyRelPath = `${HARNESS_DIR_NAME}/${POLICY_FILE_NAME}`;
    const policyTarget = path.join(harnessDir, POLICY_FILE_NAME);
    yield* ensureRealPathWithinWorkspace(realRoot, policyRelPath, policyTarget);

    const updatedAt = DateTime.formatIso(yield* DateTime.now);
    const payload = `${encodeJsonUnknown({
      version: 1,
      updatedAt,
      overrides: input.overrides,
    })}\n`;

    const tempFile = yield* fileSystem
      .makeTempFileScoped({
        directory: harnessDir,
        prefix: ".policy-tmp-",
      })
      .pipe(
        Effect.mapError(
          (cause) =>
            new AegisBridgeIoError({
              operation: "write-policy",
              relativePath: policyRelPath,
              cause,
            }),
        ),
      );
    yield* fileSystem.writeFileString(tempFile, payload).pipe(
      Effect.mapError(
        (cause) =>
          new AegisBridgeIoError({
            operation: "write-policy",
            relativePath: policyRelPath,
            cause,
          }),
      ),
    );
    yield* fileSystem.rename(tempFile, policyTarget).pipe(
      Effect.mapError(
        (cause) =>
          new AegisBridgeIoError({
            operation: "write-policy",
            relativePath: policyRelPath,
            cause,
          }),
      ),
    );

    return {
      overrides: input.overrides,
      updatedAt,
      policyPath: policyRelPath,
    };
  }, Effect.scoped);

  return AegisBridgeService.of({
    inspectWorkspace,
    updatePolicyOverrides,
  });
});

export const layerWithoutDependencies = Layer.effect(AegisBridgeService, make);

export const layer = layerWithoutDependencies.pipe(
  Layer.provide(WorkspacePaths.layer),
  Layer.provide(ProcessRunner.layer),
);
