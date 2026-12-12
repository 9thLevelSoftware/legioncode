import { describe, expect, it } from "vite-plus/test";
import type { TileOperation, TileProposal } from "@legioncode/contracts";
import { tilePreview, tileDestination } from "./tilePreview.logic";

function proposal(...operations: TileOperation[]): TileProposal {
  return {
    summary: "Changes",
    operations,
    revision: "base",
    limitations: [],
    nodeCount: 0,
    edgeCount: 0,
    isolatedCount: 0,
  };
}

describe("tile preview", () => {
  it("shows only changed paths and keeps same-named tasks in different features separate", () => {
    const change = proposal({
      op: "edit",
      target: { kind: "task", id: "TSK-1", cardId: "A" },
      fields: { filesAllowed: ["keep.ts", "new.ts"] },
      reason: "New source",
    });
    const existing = ["old.ts", "keep.ts"].map((name) => ({
      source: "task:TSK-1",
      target: "file:" + name,
      kind: "scope",
    }));
    const preview = tilePreview(change, "plan", "A", existing);
    expect(preview.edges).toEqual([
      { ...existing[0], removing: true },
      { source: "task:TSK-1", target: "file:new.ts", kind: "scope", removing: false },
    ]);
    expect(preview.nodes.get("file:new.ts")?.added).toBe(true);
    expect(tilePreview(change, "plan", "B", existing).edges).toEqual([]);
    expect(tilePreview(change, "spec", "A", existing).nodes.size).toBe(0);
  });
  it("shows Spec endpoints on Plan when a new artifact references them", () => {
    const link: TileOperation = {
      op: "connect",
      source: { kind: "requirement", id: "R" },
      target: { kind: "artifact", id: "D" },
      relation: "design",
      reason: "Design",
    };
    const change = proposal(
      {
        op: "create",
        target: link.source!,
        fields: { statement: "Example" },
        reason: "Requirement",
      },
      { op: "create", target: link.target, fields: { title: "Example" }, reason: "Artifact" },
      link,
    );
    expect(tileDestination(link)).toEqual({ stage: "plan", id: "artifact:D", cardId: null });
    const preview = tilePreview(change, "plan", null, []);
    expect([...preview.nodes.keys()]).toEqual(["requirement:R", "artifact:D"]);
    expect(preview.edges).toEqual([
      { source: "requirement:R", target: "artifact:D", kind: "design", removing: false },
    ]);
  });
});
