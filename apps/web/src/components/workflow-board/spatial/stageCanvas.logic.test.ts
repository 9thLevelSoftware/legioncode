import { describe, it, expect } from "vite-plus/test";
import {
  WorkflowBoardNonGitArtifactKey,
  type WorkflowBoardTaskContract,
} from "@legioncode/contracts";
import {
  draftImpact,
  boardToolInventory,
  stageLayoutKey,
  canConnect,
  editDependency,
  visibleGraph,
  type Item,
} from "./stageCanvas.logic";

describe("stage canvas", () => {
  const task = (id: string): Item => ({ id, kind: "task", label: id });
  const items = ["start", "middle", "end"].map(task);
  const links = [
    { source: "start", target: "middle", kind: "depends" },
    { source: "middle", target: "end", kind: "depends" },
  ];
  it("includes auxiliary tiles across stages without sending terminal commands or unrelated layouts", () => {
    const active = stageLayoutKey("home", "one", "execute", "A");
    const tools = boardToolInventory(
      "home",
      "one",
      ["spec", "execute"],
      [{ cardId: "A" }],
      (key) => ({
        tools:
          key === active
            ? [{ kind: "terminal", command: "secret" }]
            : key === stageLayoutKey("home", "one", "spec", null)
              ? [{ kind: "product" }]
              : [],
        collapsed: [],
        boxes: {},
        pinned: [],
      }),
      [stageLayoutKey("home", "one", "spec", null), active],
    );
    expect(tools.map((t) => [t.stage, t.cardId, t.kind])).toEqual([
      ["spec", null, "product"],
      ["execute", "A", "terminal"],
    ]);
    expect(JSON.stringify(tools)).not.toContain("secret");
    let reads = 0;
    boardToolInventory(
      "home",
      "one",
      ["spec", "execute"],
      Array.from({ length: 1000 }, (_, index) => ({ cardId: String(index) })),
      () => {
        reads++;
        return { tools: [], collapsed: [], boxes: {}, pinned: [] };
      },
      [
        stageLayoutKey("home", "one", "spec", null),
        stageLayoutKey("other", "one", "spec", null),
        "invalid",
      ],
    );
    expect(reads).toBe(1);
  });
  it("previews downstream checks before adding or removing a dependency", () => {
    const graph = {
      nodes: [...items, { id: "C", kind: "check" as const, label: "Check" }],
      edges: [...links, { source: "end", target: "C", kind: "checks" }],
    };
    const without = { ...graph, edges: graph.edges.slice(1) };
    expect(draftImpact(without, without, "middle").map((n) => n.id)).toEqual([
      "middle",
      "end",
      "C",
    ]);
    expect(draftImpact(graph, without).map((n) => n.id)).toEqual(["middle", "end", "C"]);
    expect(draftImpact(graph, graph)).toEqual([]);
  });
  it("rejects cycles, repeated connections and source observations before editing", () => {
    expect(canConnect(items[2], items[0], links)).toBe(false);
    expect(canConnect(items[0], items[1], links)).toBe(false);
    expect(canConnect(items[0], items[2], links)).toBe(true);
    expect(canConnect({ id: "source", kind: "file", label: "source" }, items[2], links)).toBe(
      false,
    );
  });
  it("disconnects both imported and native task relationships without changing the saved plan", () => {
    const tasks: WorkflowBoardTaskContract[] = ["start", "middle", "end"].map((taskId) => ({
      taskId,
      title: taskId,
      testingMethod: "test-first",
      filesAllowed: [WorkflowBoardNonGitArtifactKey.make(taskId + ".ts")],
      ...(taskId === "start"
        ? { blocks: ["end"] }
        : taskId === "end"
          ? { dependsOn: ["start", "middle"] }
          : {}),
    }));
    const next = editDependency(tasks, "start", "end", true);
    expect(next[0]?.blocks).toEqual([]);
    expect(next[2]?.dependsOn).toEqual(["middle"]);
    expect(tasks[0]?.blocks).toEqual(["end"]);
    expect(editDependency(next, "start", "middle", false)[1]?.blockedBy).toEqual(["start"]);
  });
  it("keeps shared children reachable after folding and reveals hidden matches in search", () => {
    const tree = [
      ...links.map((e) => ({ ...e, kind: "contains" })),
      { source: "start", target: "end", kind: "uses" },
    ];
    expect(visibleGraph(items, tree, ["middle"], "", 10).items).toHaveLength(3);
    expect(visibleGraph(items, tree, ["start"], "", 10).items).toHaveLength(1);
    expect(visibleGraph(items, tree, ["start"], "end", 10).items).toEqual([items[2]]);
  });
});
