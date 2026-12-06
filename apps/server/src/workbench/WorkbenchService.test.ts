import * as NodeCrypto from "@effect/platform-node/NodeCrypto";
import * as NodeServices from "@effect/platform-node/NodeServices";
import { assert, describe, it } from "@effect/vitest";
import { ProjectId, ProviderInstanceId, WorkbenchLessonId } from "@legioncode/contracts";
import * as DateTime from "effect/DateTime";
import * as Effect from "effect/Effect";
import * as Exit from "effect/Exit";
import * as FileSystem from "effect/FileSystem";
import * as Layer from "effect/Layer";
import * as Option from "effect/Option";
import * as Path from "effect/Path";

import * as ProjectStore from "../orchestration-v2/ProjectStore.ts";
import * as SqlitePersistence from "../persistence/Sqlite.ts";
import * as AegisBridgeService from "../policy/AegisBridgeService.ts";
import * as ProcessRunner from "../processRunner.ts";
import * as ProviderInstanceRegistry from "../provider/ProviderInstanceRegistry.ts";
import * as ProviderRegistry from "../provider/ProviderRegistry.ts";
import * as WorkspacePaths from "../workspace/WorkspacePaths.ts";
import * as WorkbenchService from "./WorkbenchService.ts";

const projectId = ProjectId.make("proj-workbench-unit");

const missingAhRunner: ProcessRunner.ProcessRunner["Service"] = {
  run: (input) =>
    Effect.fail(
      new ProcessRunner.ProcessSpawnError({
        command: input.command,
        argumentCount: input.args.length,
        cwd: input.cwd,
        cause: new Error("ah not installed"),
      }),
    ),
};

const makeTestLayer = (workspaceRoot: string) => {
  const nowIso = "2026-06-01T00:00:00.000Z";
  const aegisLayer = AegisBridgeService.layerWithoutDependencies.pipe(
    Layer.provide(Layer.succeed(ProcessRunner.ProcessRunner, missingAhRunner)),
    Layer.provide(WorkspacePaths.layer),
    Layer.provide(NodeServices.layer),
  );
  return WorkbenchService.layerWithoutDependencies.pipe(
    Layer.provide(aegisLayer),
    Layer.provide(WorkspacePaths.layer),
    Layer.provide(SqlitePersistence.layerMemory),
    Layer.provide(NodeCrypto.layer),
    Layer.provide(
      Layer.mock(ProjectStore.ProjectStoreV2)({
        get: (id) =>
          Effect.succeed(
            id === projectId
              ? Option.some({
                  projectId,
                  title: "Workbench Test Project",
                  hasCustomTitle: false,
                  workspaceRoot,
                  defaultModelSelection: null,
                  defaultThreadEnvMode: null,
                  autoPull: false,
                  faviconPath: null,
                  projectIcon: null,
                  scripts: [],
                  pinnedAt: null,
                  archivedAt: null,
                  createdAt: nowIso,
                  updatedAt: nowIso,
                  deletedAt: null,
                })
              : Option.none(),
          ),
      }),
    ),
    Layer.provide(
      Layer.mock(ProviderInstanceRegistry.ProviderInstanceRegistry)({
        getInstance: () => Effect.undefined,
      }),
    ),
    Layer.provide(
      Layer.mock(ProviderRegistry.ProviderRegistry)({
        getProviders: Effect.succeed([]),
      }),
    ),
    Layer.provideMerge(NodeServices.layer),
  );
};

describe("WorkbenchService", () => {
  it("classifies human client vs agent/MCP session subjects accurately", () => {
    assert.strictEqual(WorkbenchService.callerKindFromSubject("desktop-bootstrap"), "client");
    assert.strictEqual(WorkbenchService.callerKindFromSubject("cli-issued-session"), "client");
    assert.strictEqual(WorkbenchService.callerKindFromSubject("cloud-connect"), "client");
    assert.strictEqual(WorkbenchService.callerKindFromSubject("thread:th-1"), "agent_token");
    assert.strictEqual(WorkbenchService.callerKindFromSubject("mcp-client"), "agent_token");
    assert.strictEqual(WorkbenchService.callerKindFromSubject("mcp-oauth:sess"), "agent_token");
    assert.strictEqual(WorkbenchService.callerKindFromSubject("peer-link:env"), "agent_token");
  });

  it.effect(
    "computes ContextPack, enforces human-only autonomy & policy mutations, and updates exposed tool count",
    () =>
      Effect.gen(function* () {
        const fs = yield* FileSystem.FileSystem;
        const path = yield* Path.Path;
        const workspace = yield* fs.makeTempDirectoryScoped({ prefix: "workbench-svc-ctx-" });

        yield* fs.makeDirectory(path.join(workspace, ".agents", "skills", "lint-fix"), {
          recursive: true,
        });
        yield* fs.writeFileString(
          path.join(workspace, "AGENTS.md"),
          ["# Test Repo Map", "See [missing-doc](docs/missing.md) and [README](README.md)."].join(
            "\n",
          ),
        );
        yield* fs.writeFileString(path.join(workspace, "README.md"), "# Present\n");

        const program = Effect.gen(function* () {
          const workbench = yield* WorkbenchService.WorkbenchService;

          const initialPack = yield* workbench.getContextPack({ projectId });
          assert.strictEqual(initialPack.repoMapPath, "AGENTS.md");
          assert.strictEqual(initialPack.repoMapLines, 2);
          assert.isTrue(initialPack.repoMapWithinBudget);
          assert.deepEqual(initialPack.skillsLoaded, ["lint-fix"]);
          assert.deepEqual(initialPack.staleSources, ["AGENTS.md -> docs/missing.md"]);
          assert.isAbove(initialPack.exposedMcpToolsCount, 0);

          const agentModeAttempt = yield* workbench
            .setAutonomyMode({ projectId, autonomyMode: "manual" }, { callerKind: "agent_token" })
            .pipe(Effect.exit);
          assert.isTrue(Exit.isFailure(agentModeAttempt));

          const agentPolicyAttempt = yield* workbench
            .updateHarnessPolicy(
              {
                projectId,
                overrides: [
                  {
                    ruleId: "git-no-verify",
                    verdict: "allow",
                    pattern: null,
                    reason: "Agent bypass",
                  },
                ],
              },
              { callerKind: "agent_token" },
            )
            .pipe(Effect.exit);
          assert.isTrue(Exit.isFailure(agentPolicyAttempt));

          const setManual = yield* workbench.setAutonomyMode(
            { projectId, autonomyMode: "manual" },
            { callerKind: "client" },
          );
          assert.strictEqual(setManual.autonomyMode, "manual");
          assert.isTrue(Option.isSome(DateTime.make(setManual.updatedAt)));

          const manualPack = yield* workbench.refreshContextPack({ projectId });
          assert.strictEqual(manualPack.exposedMcpToolsCount, 0);

          const policySaved = yield* workbench.updateHarnessPolicy(
            {
              projectId,
              overrides: [
                {
                  ruleId: "git-no-verify",
                  verdict: "deny",
                  pattern: "--no-verify",
                  reason: "Operator rule",
                },
              ],
            },
            { callerKind: "client" },
          );
          assert.strictEqual(policySaved.overrides.length, 1);

          const health = yield* workbench.getHarnessHealth({ projectId });
          assert.strictEqual(health.autonomyMode, "manual");
          assert.isTrue(health.harnessPresent);
          assert.strictEqual(health.policyOverrides[0]?.ruleId, "git-no-verify");
          assert.include(health.activeHumanGates, "destructive_migrations");

          const qualification = yield* workbench.qualifyRuntime({
            projectId,
            providerInstanceId: ProviderInstanceId.make("devReplay"),
          });
          assert.strictEqual(qualification.status, "qualified");
        });

        yield* program.pipe(Effect.provide(makeTestLayer(workspace)));
      }).pipe(Effect.scoped, Effect.provide(NodeServices.layer)),
  );

  it.effect(
    "drives Codify lessons (propose -> approve -> apply), Hermes YAML import, and Run Archival with confined writes",
    () =>
      Effect.gen(function* () {
        const fs = yield* FileSystem.FileSystem;
        const path = yield* Path.Path;
        const workspace = yield* fs.makeTempDirectoryScoped({ prefix: "workbench-svc-codify-" });
        yield* fs.writeFileString(path.join(workspace, "AGENTS.md"), "# Base Repo Map\n");

        const program = Effect.gen(function* () {
          const workbench = yield* WorkbenchService.WorkbenchService;

          const proposed = yield* workbench.proposeLesson({
            projectId,
            lessonId: WorkbenchLessonId.make("lesson-codify-1"),
            title: "Document PreToolUse guard",
            summary: "Prevent repeated --no-verify retries",
            targetKind: "agents_md",
            targetPath: "AGENTS.md",
            proposedDiff:
              "--- a/AGENTS.md\n+++ b/AGENTS.md\n@@ -1,1 +1,2 @@\n+## Guard Rule\n+- Never pass --no-verify.\n",
            sourceRefs: [".harness/metrics.jsonl"],
            incidentIds: ["inc-1", "inc-2"],
            recurrenceCount: 2,
          });
          assert.strictEqual(proposed.status, "proposed");

          const agentResolve = yield* workbench
            .resolveLesson(
              {
                projectId,
                lessonId: proposed.lessonId,
                action: "apply",
              },
              { callerKind: "agent_token" },
            )
            .pipe(Effect.exit);
          assert.isTrue(Exit.isFailure(agentResolve));

          const approved = yield* workbench.resolveLesson(
            {
              projectId,
              lessonId: proposed.lessonId,
              action: "approve",
              note: "Reviewed by operator",
            },
            { callerKind: "client", resolvedBy: "operator-1" },
          );
          assert.strictEqual(approved.lesson.status, "approved");

          const applied = yield* workbench.resolveLesson(
            {
              projectId,
              lessonId: proposed.lessonId,
              action: "apply",
            },
            { callerKind: "client", resolvedBy: "operator-1" },
          );
          assert.strictEqual(applied.lesson.status, "applied");

          const updatedAgentsMd = yield* fs.readFileString(path.join(workspace, "AGENTS.md"));
          assert.include(updatedAgentsMd, "Never pass --no-verify.");

          const imported = yield* workbench.importHermesYaml({
            projectId,
            fileName: "goal-loop.yaml",
            yamlSource: [
              "name: goal-repair-loop",
              "version: 2",
              "triggers:",
              "  - manual",
              "  - schedule",
              "nodes:",
              "  planner:",
              "    kind: agent_task",
              "  generator:",
              "    kind: agent_task",
              "    goal_mode: true",
              "    goal_max_turns: 4",
              "  evaluator:",
              "    kind: switch",
            ].join("\n"),
          });
          assert.isTrue(imported.saved);
          assert.strictEqual(imported.workflowName, "goal-repair-loop");
          assert.strictEqual(imported.version, 2);
          assert.strictEqual(imported.nodes.length, 3);
          assert.isTrue(imported.nodes[1]?.goalMode ?? false);
          assert.strictEqual(imported.nodes[1]?.goalMaxTurns, 4);
          assert.isTrue(
            yield* fs.exists(path.join(workspace, ".legion", "workflows", "goal-loop.yaml")),
          );

          const archived = yield* workbench.archiveRun({
            projectId,
            runId: "run-42",
          });
          assert.isTrue(archived.bundlePath.startsWith(".legion/archives/"));
          assert.isAtLeast(archived.artifactCount, 4);

          const listedArchives = yield* workbench.listArchives({
            projectId,
            runId: "run-42",
          });
          assert.strictEqual(listedArchives.archives.length, 1);
          assert.strictEqual(listedArchives.archives[0]?.archiveId, archived.archiveId);
        });

        yield* program.pipe(Effect.provide(makeTestLayer(workspace)));
      }).pipe(Effect.scoped, Effect.provide(NodeServices.layer)),
  );
});
