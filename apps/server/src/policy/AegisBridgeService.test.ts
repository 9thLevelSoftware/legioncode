import * as NodeServices from "@effect/platform-node/NodeServices";
import { assert, describe, it } from "@effect/vitest";
import * as Effect from "effect/Effect";
import * as Exit from "effect/Exit";
import * as FileSystem from "effect/FileSystem";
import * as Layer from "effect/Layer";
import * as Path from "effect/Path";

import * as ProcessRunner from "../processRunner.ts";
import * as WorkspacePaths from "../workspace/WorkspacePaths.ts";
import * as AegisBridgeService from "./AegisBridgeService.ts";

const makeBridgeLayer = (runner: ProcessRunner.ProcessRunner["Service"]) =>
  AegisBridgeService.layerWithoutDependencies.pipe(
    Layer.provide(Layer.succeed(ProcessRunner.ProcessRunner, runner)),
    Layer.provide(WorkspacePaths.layer),
    Layer.provideMerge(NodeServices.layer),
  );

const missingAhRunner: ProcessRunner.ProcessRunner["Service"] = {
  run: (input) =>
    Effect.fail(
      new ProcessRunner.ProcessSpawnError({
        command: input.command,
        argumentCount: input.args.length,
        cwd: input.cwd,
        cause: new Error("ENOENT: ah not found"),
      }),
    ),
};

describe("AegisBridgeService", () => {
  it.effect(
    "reports uninitialized and unavailable gracefully when .harness and ah CLI are absent",
    () =>
      Effect.gen(function* () {
        const fs = yield* FileSystem.FileSystem;
        const bridge = yield* AegisBridgeService.AegisBridgeService;
        const workspace = yield* fs.makeTempDirectoryScoped({ prefix: "aegis-empty-" });

        const inspection = yield* bridge.inspectWorkspace(workspace);
        assert.isFalse(inspection.harnessPresent);
        assert.isFalse(inspection.canary.available);
        assert.isFalse(inspection.canary.initialized);
        assert.strictEqual(inspection.canary.state, "uninitialized");
        assert.deepEqual(inspection.policyOverrides, []);
        assert.deepEqual(inspection.recurringIncidents, []);
        assert.deepEqual(inspection.bugs, []);
      }).pipe(Effect.scoped, Effect.provide(makeBridgeLayer(missingAhRunner))),
  );

  it.effect(
    "reads .harness policy.json, metrics.jsonl recurring rules, and BUG-*.yaml records with ah doctor probe",
    () =>
      Effect.gen(function* () {
        const fs = yield* FileSystem.FileSystem;
        const path = yield* Path.Path;
        const workspace = yield* fs.makeTempDirectoryScoped({ prefix: "aegis-full-" });

        const harnessDir = path.join(workspace, ".harness");
        const bugsDir = path.join(harnessDir, "memory", "bugs");
        const hooksDir = path.join(harnessDir, "hook_tests");
        yield* fs.makeDirectory(bugsDir, { recursive: true });
        yield* fs.makeDirectory(hooksDir, { recursive: true });

        yield* fs.writeFileString(
          path.join(harnessDir, "policy.json"),
          JSON.stringify({
            version: 1,
            overrides: [
              {
                ruleId: "git-no-verify",
                verdict: "deny",
                pattern: "--no-verify",
                reason: "Never skip git hooks",
              },
            ],
          }),
        );

        yield* fs.writeFileString(
          path.join(harnessDir, "metrics.jsonl"),
          [
            JSON.stringify({
              incidentId: "inc-1",
              ruleId: "git-no-verify",
              verdict: "deny",
              reason: "Blocked git commit --no-verify",
            }),
            JSON.stringify({
              incidentId: "inc-2",
              ruleId: "git-no-verify",
              verdict: "deny",
              reason: "Blocked git push --no-verify",
            }),
            JSON.stringify({
              incidentId: "inc-3",
              ruleId: "auth-migration-gate",
              verdict: "ask",
              reason: "Auth schema touched",
            }),
          ].join("\n"),
        );

        yield* fs.writeFileString(
          path.join(bugsDir, "BUG-001.yaml"),
          [
            "id: BUG-001",
            'title: "Repeated --no-verify attempts"',
            'summary: "Agents tried bypassing pre-commit hooks when lint failed."',
            "rule_id: git-no-verify",
            "recurrence_count: 3",
          ].join("\n"),
        );
        yield* fs.writeFileString(path.join(hooksDir, "deny-rm.json"), "{}");

        const seenInvocations: Array<readonly [string, ReadonlyArray<string>]> = [];
        const healthyAhRunner: ProcessRunner.ProcessRunner["Service"] = {
          run: (input) =>
            Effect.sync(() => {
              seenInvocations.push([input.command, input.args]);
              if (input.args[0] === "doctor") {
                return {
                  stdout: JSON.stringify({
                    cliVersion: "0.4.2",
                    totalChecks: 5,
                    passedChecks: 5,
                    healthy: true,
                    message: "All 5 canary hooks passed.",
                  }),
                  stderr: "",
                  code: 0 as never,
                  timedOut: false,
                  stdoutTruncated: false,
                  stderrTruncated: false,
                  stdoutInvalidUtf8: false,
                  stderrInvalidUtf8: false,
                };
              }
              return {
                stdout: JSON.stringify({ deniedIncidents: 2, askedIncidents: 1 }),
                stderr: "",
                code: 0 as never,
                timedOut: false,
                stdoutTruncated: false,
                stderrTruncated: false,
                stdoutInvalidUtf8: false,
                stderrInvalidUtf8: false,
              };
            }),
        };

        const inspection = yield* Effect.flatMap(AegisBridgeService.AegisBridgeService, (svc) =>
          svc.inspectWorkspace(workspace),
        ).pipe(Effect.provide(makeBridgeLayer(healthyAhRunner)));

        assert.isTrue(inspection.harnessPresent);
        assert.strictEqual(inspection.canary.available, true);
        assert.strictEqual(inspection.canary.state, "healthy");
        assert.strictEqual(inspection.canary.cliVersion, "0.4.2");
        assert.strictEqual(inspection.canary.totalChecks, 5);
        assert.strictEqual(inspection.canary.passedChecks, 5);
        assert.strictEqual(inspection.canary.deniedIncidents, 2);
        assert.strictEqual(inspection.canary.askedIncidents, 1);
        assert.strictEqual(inspection.policyOverrides.length, 1);
        assert.strictEqual(inspection.policyOverrides[0]?.ruleId, "git-no-verify");
        assert.strictEqual(inspection.recurringIncidents.length, 1);
        assert.strictEqual(inspection.recurringIncidents[0]?.ruleId, "git-no-verify");
        assert.strictEqual(inspection.recurringIncidents[0]?.count, 2);
        assert.strictEqual(inspection.bugs.length, 1);
        assert.strictEqual(inspection.bugs[0]?.bugId, "BUG-001");
        assert.strictEqual(inspection.bugs[0]?.recurrenceCount, 3);
        assert.strictEqual(inspection.hookFixtureCount, 1);
        assert.deepEqual(seenInvocations, [
          ["ah", ["doctor", "--json"]],
          ["ah", ["stats", "--json"]],
        ]);
      }).pipe(Effect.scoped, Effect.provide(NodeServices.layer)),
  );

  it.effect("enforces human-only .harness/policy.json updates and rejects agent callers", () =>
    Effect.gen(function* () {
      const fs = yield* FileSystem.FileSystem;
      const path = yield* Path.Path;
      const bridge = yield* AegisBridgeService.AegisBridgeService;
      const workspace = yield* fs.makeTempDirectoryScoped({ prefix: "aegis-policy-write-" });

      const agentAttempt = yield* bridge
        .updatePolicyOverrides({
          workspaceRoot: workspace,
          callerKind: "agent_token",
          overrides: [
            {
              ruleId: "destructive-rm-root",
              verdict: "allow",
              pattern: null,
              reason: "Agent bypass attempt",
            },
          ],
        })
        .pipe(Effect.exit);
      assert.isTrue(Exit.isFailure(agentAttempt));
      assert.isFalse(yield* fs.exists(path.join(workspace, ".harness", "policy.json")));

      const humanResult = yield* bridge.updatePolicyOverrides({
        workspaceRoot: workspace,
        callerKind: "client",
        overrides: [
          {
            ruleId: "destructive-rm-root",
            verdict: "deny",
            pattern: "rm -rf /",
            reason: "Operator enforced",
          },
        ],
      });
      assert.strictEqual(humanResult.policyPath, ".harness/policy.json");
      assert.strictEqual(humanResult.overrides.length, 1);

      const reloaded = yield* bridge.inspectWorkspace(workspace);
      assert.strictEqual(reloaded.policyOverrides.length, 1);
      assert.strictEqual(reloaded.policyOverrides[0]?.ruleId, "destructive-rm-root");
    }).pipe(Effect.scoped, Effect.provide(makeBridgeLayer(missingAhRunner))),
  );
});
