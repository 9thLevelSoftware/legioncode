import { describe, expect, it } from "vite-plus/test";
import { WorkflowBoardNonGitArtifactKey, type TileOperation } from "@legioncode/contracts";
import {
  applyTileOperations,
  resolveTileFeatureOperations,
  type TileDraftContent,
} from "./tileDraft.logic";

function setup(): TileDraftContent {
  return {
    product: {
      title: "Fitness",
      purpose: "Track workouts",
      users: [],
      outcomes: [],
      constraints: [],
      exclusions: [],
      finishConditions: [],
      capabilities: [{ id: "workouts", title: "Workout tracking", outcome: "Track a workout" }],
      journeys: [],
      requirements: [
        {
          id: "progress",
          capabilityId: "workouts",
          statement: "Show workout progress",
          expectedObservation: "See completed sets",
        },
      ],
    },
    design: { title: "Design", areas: [], artifacts: [] },
    features: {
      dashboard: {
        baseRevision: 2,
        spec: {
          title: "Dashboard",
          brief: "Workout progress",
          constraints: ["Keep existing auth"],
          sourceRefs: [],
          acceptanceCriteria: [
            { id: "AC-1", text: "See progress", kind: "behavior", priority: "P0" },
          ],
        },
        plan: {
          tasks: [
            {
              taskId: "auth",
              title: "Read session",
              filesAllowed: [WorkflowBoardNonGitArtifactKey.make("src/auth.ts")],
              testingMethod: "test-first",
              status: "completed",
            },
            {
              taskId: "view",
              title: "Show progress",
              filesAllowed: [WorkflowBoardNonGitArtifactKey.make("src/view.ts")],
              testingMethod: "test-first",
            },
          ],
          checks: [
            {
              id: "progress-check",
              description: "Verify progress",
              argv: ["vp", "test", "progress"],
            },
          ],
          acMappings: [],
        },
      },
      unrelated: {
        baseRevision: 1,
        spec: {
          title: "Billing",
          brief: "Preserve this draft",
          constraints: [],
          sourceRefs: [],
          acceptanceCriteria: [],
        },
      },
    },
  };
}

const connect = (sourceId: string, targetId: string): TileOperation => ({
  op: "connect",
  relation: "depends",
  reason: "Render after reading the session",
  source: { kind: "task", id: sourceId, cardId: "dashboard" },
  target: { kind: "task", id: targetId, cardId: "dashboard" },
});

describe("tile draft operations", () => {
  it("applies related product, design and task changes together while preserving existing work", () => {
    const before = setup();
    const next = applyTileOperations(before, [
      {
        op: "create",
        target: { kind: "artifact", id: "progress-view" },
        fields: { title: "Progress view", kind: "interaction", content: "Live sets" },
        reason: "Design the view",
      },
      {
        op: "connect",
        source: { kind: "requirement", id: "progress" },
        target: { kind: "artifact", id: "progress-view" },
        relation: "design",
        reason: "Trace the requirement",
      },
      {
        op: "edit",
        target: { kind: "criterion", id: "AC-1", cardId: "dashboard" },
        fields: { text: "See completed sets update live" },
        reason: "Clarify the observation",
      },
      connect("auth", "view"),
    ]);
    expect(next.design?.artifacts[0]?.requirementIds).toEqual(["progress"]);
    expect(next.features.dashboard?.spec?.acceptanceCriteria[0]).toEqual({
      id: "AC-1",
      text: "See completed sets update live",
      kind: "behavior",
      priority: "P0",
    });
    expect(next.features.dashboard?.plan?.tasks[1]?.dependsOn).toEqual(["auth"]);
    expect(next.features.dashboard?.plan?.tasks[0]?.status).toBe("completed");
    expect(next.features.unrelated).toBe(before.features.unrelated);
    expect(before.design?.artifacts).toEqual([]);
    expect(before.features.dashboard?.plan?.tasks[1]?.dependsOn).toBeUndefined();
    const refined = applyTileOperations(next, [
      {
        op: "edit",
        target: { kind: "task", id: "view", cardId: "dashboard" },
        fields: {
          title: "Render live progress",
          testingIntent: { behavior: "Display a completed set" },
        },
        reason: "Refine a task that already has dependencies",
      },
    ]);
    expect(refined.features.dashboard?.plan?.tasks[1]?.dependsOn).toEqual(["auth"]);
    expect(refined.features.dashboard?.plan?.tasks[1]?.title).toBe("Render live progress");
  });

  it("rejects cyclic proposals without changing drafts or accepting executable fields", () => {
    const before = setup();
    expect(() =>
      applyTileOperations(before, [connect("auth", "view"), connect("view", "auth")]),
    ).toThrow();
    expect(before.features.dashboard?.plan?.tasks[1]?.dependsOn).toBeUndefined();
    expect(() =>
      applyTileOperations(before, [
        {
          op: "edit",
          target: { kind: "task", id: "view", cardId: "dashboard" },
          fields: { status: "done" },
          reason: "Pretend execution completed",
        },
      ]),
    ).toThrow("unsupported_fields");
    expect(() =>
      applyTileOperations(before, [
        {
          op: "edit",
          target: { kind: "task", id: "view", cardId: "dashboard" },
          fields: { testingIntent: { orderEvidence: { result: "passed" } } },
          reason: "Fabricate evidence",
        },
      ]),
    ).toThrow("unsupported_fields");
    expect(() =>
      applyTileOperations(before, [
        {
          op: "connect",
          relation: "depends",
          source: { kind: "task", id: "auth", cardId: "unrelated" },
          target: { kind: "task", id: "view", cardId: "dashboard" },
          reason: "Invalid cross-feature task dependency",
        },
      ]),
    ).toThrow("invalid_relationship");
  });

  it("disconnects imported task relationships and keeps their other dependencies", () => {
    const before = setup();
    const plan = before.features.dashboard!.plan!;
    const imported = {
      ...before,
      features: {
        ...before.features,
        dashboard: {
          ...before.features.dashboard!,
          plan: {
            ...plan,
            tasks: plan.tasks.map((task) =>
              task.taskId === "auth"
                ? { ...task, blocks: ["view"] }
                : { ...task, blockedBy: ["auth"] },
            ),
          },
        },
      },
    };
    const operation = { ...connect("auth", "view"), op: "disconnect" as const };
    const next = applyTileOperations(imported, [operation]);
    expect(next.features.dashboard?.plan?.tasks[0]?.blocks).toEqual([]);
    expect(next.features.dashboard?.plan?.tasks[1]?.blockedBy).toEqual([]);
    expect(next.features.dashboard?.plan?.tasks[1]?.dependsOn).toEqual([]);
    expect(imported.features.dashboard.plan.tasks[0]?.blocks).toEqual(["view"]);
  });

  it("preserves a check's other criteria when adding and removing verification mappings", () => {
    const original = setup();
    const feature = original.features.dashboard!;
    const before: TileDraftContent = {
      ...original,
      features: {
        ...original.features,
        dashboard: {
          ...feature,
          spec: {
            ...feature.spec!,
            acceptanceCriteria: [
              ...feature.spec!.acceptanceCriteria,
              { id: "AC-2", text: "See workout history" },
              { id: "AC-3", text: "See set count" },
            ],
          },
          plan: {
            ...feature.plan!,
            checks: [
              { ...feature.plan!.checks[0]!, criterionId: "AC-1" },
              { id: "history-check", argv: ["vp", "test", "history"] },
            ],
            acMappings: [{ criterionId: "AC-2", method: "automated", checkIds: ["history-check"] }],
          },
        },
      },
    };
    const operation: TileOperation = {
      op: "connect",
      relation: "verifies",
      reason: "Check progress and history together",
      source: { kind: "check", id: "progress-check", cardId: "dashboard" },
      target: { kind: "criterion", id: "AC-2", cardId: "dashboard" },
    };
    const connected = applyTileOperations(before, [operation]);
    expect(connected.features.dashboard?.plan?.checks[0]?.criterionId).toBe("AC-1");
    expect(connected.features.dashboard?.plan?.acMappings[0]?.checkIds).toEqual([
      "history-check",
      "progress-check",
    ]);
    const disconnected = applyTileOperations(connected, [{ ...operation, op: "disconnect" }]);
    expect(disconnected.features.dashboard?.plan?.checks[0]?.criterionId).toBe("AC-1");
    expect(disconnected.features.dashboard?.plan?.acMappings[0]?.checkIds).toEqual([
      "history-check",
    ]);
    const another = applyTileOperations(before, [
      { ...operation, target: { ...operation.target, id: "AC-3" } },
    ]);
    expect(another.features.dashboard?.plan?.checks[0]?.criterionId).toBe("AC-1");
    expect(another.features.dashboard?.plan?.acMappings[1]).toEqual({
      criterionId: "AC-3",
      method: "automated",
      checkIds: ["progress-check"],
    });
    const primary = applyTileOperations(before, [
      { ...operation, op: "disconnect", target: { ...operation.target, id: "AC-1" } },
    ]);
    expect(primary.features.dashboard?.plan?.checks[0]?.criterionId).toBeUndefined();
    expect(primary.features.dashboard?.plan?.acMappings).toEqual(
      before.features.dashboard?.plan?.acMappings,
    );
    expect(before.features.dashboard?.plan?.checks[0]?.criterionId).toBe("AC-1");
  });

  it("defers new feature children until a user creates the feature and resolves its identity", () => {
    const before = setup();
    const next = applyTileOperations(before, [
      {
        op: "create",
        target: { kind: "criterion", id: "AC-1", cardId: "new-history" },
        fields: { text: "See past workouts" },
        reason: "Define completion",
      },
      {
        op: "create",
        target: { kind: "feature", id: "new-history" },
        fields: { title: "Workout history", brief: "Browse previous workouts" },
        reason: "Separate feature",
      },
    ]);
    expect(next.features["new-history"]).toBeUndefined();
    const queued = next.newFeatures![0]!;
    expect(queued.title).toBe("Workout history");
    const operations = resolveTileFeatureOperations(queued, "created-history");
    expect(operations[0]?.target.cardId).toBe("created-history");
    expect(queued.operations[0]?.target.cardId).toBe("new-history");
    const created = {
      ...next,
      features: {
        ...next.features,
        "created-history": {
          baseRevision: 1,
          spec: {
            title: queued.title,
            brief: queued.brief,
            acceptanceCriteria: [],
            constraints: [],
            sourceRefs: [],
          },
        },
      },
    };
    expect(
      applyTileOperations(created, operations).features["created-history"]?.spec
        ?.acceptanceCriteria[0]?.text,
    ).toBe("See past workouts");
  });
});
