import { assert, describe, it } from "@effect/vitest";
import * as Effect from "effect/Effect";

import * as McpToolExposure from "./McpToolExposure.ts";

const sampleCatalog: ReadonlyArray<McpToolExposure.ListedTool> = [
  { name: "orchestrator_capabilities", description: "Read orchestrator capabilities" },
  { name: "delegate_task", description: "Delegate a scoped subagent task" },
  { name: "task_status", description: "Read delegated task status" },
  { name: "legion_project_read", description: "Read project metadata" },
  { name: "legion_project_delete", description: "Delete a project permanently" },
  { name: "legion_theme_set", description: "Change UI theme" },
  { name: "create_threads", description: "Spawn raw threads directly" },
  { name: "legion_worktree_status", description: "Read worktree git status" },
  { name: "legion_worktree_handoff", description: "Hand back worktree changes" },
  { name: "preview_snapshot", description: "Capture browser preview snapshot" },
  { name: "preview_act", description: "Click or type inside browser preview" },
  { name: "pull_request_read", description: "Read pull request details" },
  { name: "pull_request_create", description: "Create a pull request" },
  { name: "pull_request_merge", description: "Merge a pull request" },
  { name: "ci_logs", description: "Read CI check logs" },
  { name: "ci_rerun", description: "Rerun failed CI workflows" },
  { name: "schedule_task", description: "Create a recurring scheduled task" },
  { name: "legion_workbench_read_context_pack", description: "Read workbench context pack" },
  { name: "legion_workbench_report_sensor", description: "Report computational sensor receipt" },
  { name: "legion_workbench_propose_lesson", description: "Propose a Codify lesson for review" },
  { name: McpToolExposure.TOOL_SEARCH, description: "Search deferred MCP tools" },
];

describe("McpToolExposure autonomy and stage budgets", () => {
  it("exposes zero MCP tools in manual mode", () => {
    assert.strictEqual(McpToolExposure.countExposedMcpTools(sampleCatalog, "manual"), 0);
    assert.deepEqual(McpToolExposure.filterToolsForAutonomyMode(sampleCatalog, "manual"), []);
    assert.strictEqual(
      McpToolExposure.countExposedMcpTools(
        McpToolExposure.DEFAULT_MCP_CATALOG_TOOL_NAMES,
        "manual",
        "execute",
      ),
      0,
    );
  });

  it("exposes strictly read-only inspection tools in assist mode", () => {
    const exposed = McpToolExposure.filterToolsForAutonomyMode(sampleCatalog, "assist").map(
      (tool) => tool.name,
    );
    assert.deepEqual(exposed, [
      "orchestrator_capabilities",
      "task_status",
      "legion_project_read",
      "legion_worktree_status",
      "pull_request_read",
      "ci_logs",
      "legion_workbench_read_context_pack",
    ]);
    assert.strictEqual(
      McpToolExposure.countExposedMcpTools(sampleCatalog, "assist"),
      exposed.length,
    );
  });

  it("scopes delegate and automate budgets by stage while stripping overlapping bloat", () => {
    const delegateReview = McpToolExposure.filterToolsForAutonomyMode(
      sampleCatalog,
      "delegate",
      "review",
    ).map((tool) => tool.name);
    assert.include(delegateReview, "pull_request_read");
    assert.include(delegateReview, "preview_snapshot");
    assert.include(delegateReview, "legion_workbench_report_sensor");
    assert.notInclude(delegateReview, "delegate_task");
    assert.notInclude(delegateReview, "preview_act");
    assert.notInclude(delegateReview, "pull_request_create");

    const delegateExecute = McpToolExposure.filterToolsForAutonomyMode(
      sampleCatalog,
      "delegate",
      "execute",
    ).map((tool) => tool.name);
    assert.include(delegateExecute, "delegate_task");
    assert.include(delegateExecute, "preview_act");
    assert.include(delegateExecute, "legion_worktree_handoff");
    assert.notInclude(delegateExecute, "create_threads");
    assert.notInclude(delegateExecute, "legion_project_delete");
    assert.notInclude(delegateExecute, "legion_theme_set");
    assert.notInclude(delegateExecute, "pull_request_merge");
    assert.notInclude(delegateExecute, "ci_rerun");

    const automateExecute = McpToolExposure.filterToolsForAutonomyMode(
      sampleCatalog,
      "automate",
      "execute",
    ).map((tool) => tool.name);
    assert.include(automateExecute, "ci_rerun");
    assert.notInclude(automateExecute, "pull_request_merge");
    assert.isAbove(
      McpToolExposure.countExposedMcpTools(sampleCatalog, "automate", "execute"),
      McpToolExposure.countExposedMcpTools(sampleCatalog, "delegate", "execute"),
    );
  });

  it.effect("enforces session autonomy policies during deferred search and listing", () =>
    Effect.gen(function* () {
      let notifications = 0;
      const exposure = McpToolExposure.make(
        () => sampleCatalog,
        () =>
          Effect.sync(() => {
            notifications += 1;
          }),
      );

      // Default unconfigured session preserves existing behavior.
      assert.isTrue(exposure.isListed("sess-default", "delegate_task"));
      const defaultFound = yield* exposure.search("sess-default", "pull_request");
      assert.isAbove(defaultFound.length, 0);
      assert.strictEqual(notifications, 1);

      // Manual session lists and finds nothing.
      exposure.setSessionPolicy("sess-manual", { autonomyMode: "manual" });
      assert.isFalse(exposure.isListed("sess-manual", "orchestrator_capabilities"));
      assert.isFalse(exposure.isListed("sess-manual", McpToolExposure.TOOL_SEARCH));
      const manualFound = yield* exposure.search("sess-manual", "orchestrator");
      assert.deepEqual(manualFound, []);
      assert.strictEqual(notifications, 1);

      // Assist session allows tool_search and read-only tools, but blocks delegate_task & mutations.
      exposure.setSessionPolicy("sess-assist", { autonomyMode: "assist" });
      assert.isTrue(exposure.isListed("sess-assist", "orchestrator_capabilities"));
      assert.isTrue(exposure.isListed("sess-assist", McpToolExposure.TOOL_SEARCH));
      assert.isFalse(exposure.isListed("sess-assist", "delegate_task"));
      const assistFound = yield* exposure.search("sess-assist", "pull_request");
      assert.deepEqual(
        assistFound.map((tool) => tool.name),
        ["pull_request_read"],
      );
      assert.isTrue(exposure.isListed("sess-assist", "pull_request_read"));
      assert.isFalse(exposure.isListed("sess-assist", "pull_request_create"));
      assert.strictEqual(
        exposure.countExposed("assist"),
        McpToolExposure.countExposedMcpTools(sampleCatalog, "assist"),
      );
    }),
  );
});
