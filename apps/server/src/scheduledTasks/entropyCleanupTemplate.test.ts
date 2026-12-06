import * as NodeCrypto from "@effect/platform-node/NodeCrypto";
import { assert, describe, it } from "@effect/vitest";
import { ProjectId, ProviderInstanceId } from "@legioncode/contracts";
import * as Effect from "effect/Effect";
import * as Exit from "effect/Exit";
import * as Layer from "effect/Layer";

import * as ThreadLaunchService from "../orchestration-v2/ThreadLaunchService.ts";
import * as ThreadManagementService from "../orchestration-v2/ThreadManagementService.ts";
import * as SqlitePersistence from "../persistence/Sqlite.ts";
import * as ManagedPolicy from "../policy/ManagedPolicy.ts";
import * as ManagedProjectFolders from "../project/ManagedProjectFolders.ts";
import * as Scheduler from "../scheduling/Scheduler.ts";
import * as SecretRequests from "../secrets/SecretRequests.ts";
import * as ScheduledTaskService from "./ScheduledTaskService.ts";

const projectId = ProjectId.make("proj-entropy-test");
const modelSelection = {
  instanceId: ProviderInstanceId.make("devReplay"),
  model: "replay-default",
  options: [],
} as const;

const testLayer = ScheduledTaskService.layer.pipe(
  Layer.provide(
    Layer.mergeAll(
      ManagedPolicy.layerTest(),
      Layer.mock(ThreadLaunchService.ThreadLaunchService)({
        isNonGitProject: () => Effect.succeed(false),
      }),
      Layer.mock(ThreadManagementService.ThreadManagementService)({}),
      Layer.mock(SecretRequests.SecretRequests)({}),
      Layer.mock(ManagedProjectFolders.ManagedProjectFolders)({
        namedProjectsRoot: "/projects",
        isScratchProject: () => Effect.succeed(false),
      }),
      NodeCrypto.layer,
      Layer.succeed(Scheduler.Scheduler, { register: () => Effect.void }),
    ),
  ),
  Layer.provideMerge(SqlitePersistence.layerMemory),
);

describe("ScheduledTaskService entropy-cleanup template", () => {
  it("exposes proposal-only entropy-cleanup@1 template defaults", () => {
    assert.strictEqual(
      ScheduledTaskService.BUILTIN_SCHEDULED_TASK_TEMPLATES[0]?.templateId,
      "entropy-cleanup@1",
    );
    const built = ScheduledTaskService.buildEntropyCleanupTaskUpsertInput({
      projectId,
      modelSelection,
    });
    assert.isTrue(ScheduledTaskService.isEntropyCleanupTaskId(built.id!));
    assert.isFalse(built.enabled);
    assert.strictEqual(built.runtimeMode, "approval-required");
    assert.deepEqual(built.workspaceStrategy, { type: "worktree", baseRef: "HEAD" });
    assert.include(built.prompt, "NEVER run git commit");
  });

  it.effect(
    "persists proposal-only entropy-cleanup tasks and rejects full-access or auto-merge escalation",
    () =>
      Effect.gen(function* () {
        const service = yield* ScheduledTaskService.ScheduledTaskService;
        const validInput = ScheduledTaskService.buildEntropyCleanupTaskUpsertInput({
          projectId,
          modelSelection,
          enabled: true,
        });
        const saved = yield* service.upsert(validInput);
        assert.strictEqual(saved.task.runtimeMode, "approval-required");
        assert.deepEqual(saved.task.workspaceStrategy, { type: "worktree", baseRef: "HEAD" });

        const escalatedMode = yield* service
          .upsert({
            ...validInput,
            runtimeMode: "full-access",
          })
          .pipe(Effect.exit);
        assert.isTrue(Exit.isFailure(escalatedMode));

        const autoMergePrompt = yield* service
          .upsert({
            ...validInput,
            prompt: "Clean unused exports and run git commit && git push origin main.",
          })
          .pipe(Effect.exit);
        assert.isTrue(Exit.isFailure(autoMergePrompt));
      }).pipe(Effect.provide(testLayer)),
  );
});
