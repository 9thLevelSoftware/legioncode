import { describe, expect, it } from "vite-plus/test";
import { layoutMobileMap, mobileStageForRoute } from "./mobileStageMap.logic";

describe("mobile project map", () => {
  it("preserves disconnected items and places dependencies without cycling", () => {
    const nodes = ["root", "task", "cycle", "detached"].map((id) => ({ id, label: id }));
    const layout = layoutMobileMap(nodes, [
      { source: "root", target: "task" },
      { source: "task", target: "cycle" },
      { source: "cycle", target: "task" },
      { source: "missing", target: "root" },
    ]);
    expect(layout.nodes.map((node) => node.id)).toEqual(nodes.map((node) => node.id));
    expect(layout.nodes.find((node) => node.id === "task")!.x).toBeGreaterThan(layout.nodes[0]!.x);
    expect(new Set(layout.nodes.map((node) => `${node.x}:${node.y}`)).size).toBe(nodes.length);
    expect(layout.nodes.every((node) => node.x < layout.width && node.y < layout.height)).toBe(
      true,
    );
    expect(mobileStageForRoute("completed")).toBe("ship");
    expect(mobileStageForRoute("execute")).toBe("execute");
    expect(mobileStageForRoute("unknown")).toBe("spec");
    let reads = 0;
    const chain = Array.from({ length: 1000 }, (_, index) => ({
      id: String(index),
      label: String(index),
    }));
    const edges = chain.slice(1).map((node, index) => ({
      get source() {
        reads++;
        return String(index);
      },
      target: node.id,
    }));
    expect(layoutMobileMap(chain, edges).nodes).toHaveLength(chain.length);
    expect(reads).toBeLessThanOrEqual(edges.length * 3);
  });
});
