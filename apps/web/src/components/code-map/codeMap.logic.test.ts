import type { ArchitectureEdge, ArchitectureNode } from "@legioncode/contracts";
import { describe, expect, it } from "vite-plus/test";

import {
  codeMapChanges,
  codeMapKeyMove,
  layoutCodeMap,
  pathToRoot,
  sortCodeMapChildren,
  visibleImports,
} from "./codeMap.logic";

const node = (id: string, startLine = 1): ArchitectureNode => {
  const [kind, path = ""] = id.split(":") as [ArchitectureNode["kind"], string?];
  return {
    id,
    kind,
    path: path || null,
    parentId: null,
    name: path.split("/").at(-1) ?? "",
    language: null,
    symbolKind: null,
    source: { path, startLine, endLine: startLine, contentHash: "hash" },
    expandable: kind !== "symbol",
  };
};
const importEdge = (source: string, target: string): ArchitectureEdge => ({
  id: `${source}>${target}`,
  source,
  target,
  kind: "imports",
  confidence: "confirmed",
  provenance: "static-import",
  sourceRef: null,
});

const root = node("project");
const children = new Map([
  ["project", ["component:api", "component:src", "file:readme.md"].map((id) => node(id))],
  ["component:api", ["file:api/a.ts", "file:api/b.ts"].map((id) => node(id))],
  ["component:src", ["component:src/lib", "file:src/main.ts"].map((id) => node(id))],
]);
const layout = (...expanded: string[]) => layoutCodeMap(root, children, new Set(expanded));
const positions = (cells: ReturnType<typeof layout>) =>
  new Map(cells.map((cell) => [cell.node.id, [cell.x, cell.y]]));

describe("code map layout", () => {
  it("sorts folders, files and symbols the same way for any input order", () => {
    const sorted = ["component:b", "component:z", "file:a2", "file:a10"].map((id) => node(id));
    expect(sortCodeMapChildren(sorted.toReversed())).toEqual(sorted);
    const symbols = [node("symbol:z", 1), node("symbol:a", 9)];
    expect(sortCodeMapChildren(symbols.toReversed())).toEqual(symbols);
  });

  it("keeps several folders open and never moves the opened cell or the rows above it", () => {
    const before = positions(layout("project", "component:api"));
    const after = positions(layout("project", "component:src", "component:api"));
    for (const id of ["project", "component:api", "file:api/a.ts", "file:api/b.ts"])
      expect(after.get(id)).toEqual(before.get(id));
    expect(after.get("component:src")).toEqual(before.get("component:src"));
    expect([...pathToRoot(layout("project", "component:api"), "file:api/b.ts")]).toEqual([
      "file:api/b.ts",
      "component:api",
      "project",
    ]);
    expect(after.get("component:src/lib")?.[1]).toBe(after.get("component:src")?.[1]);
    expect(new Set([...after.values()].map(String)).size).toBe(after.size);
    expect(layout("component:api", "component:src", "project")).toEqual(
      layout("project", "component:src", "component:api"),
    );
  });

  it("hides the children of a folder inside a closed folder", () => {
    expect(layout("component:src").map((cell) => cell.node.id)).toEqual(["project"]);
  });

  it("ends an open folder with a cell for the children that are not loaded", () => {
    const remaining = new Map([
      ["component:api", 20],
      ["component:src", 7],
    ]);
    const cells = layoutCodeMap(
      root,
      children,
      new Set(["project", "component:api", "component:src/lib"]),
      remaining,
    );
    expect(cells.map((cell) => cell.node.id)).toEqual([
      "project",
      "component:api",
      "file:api/a.ts",
      "file:api/b.ts",
      "more:component:api",
      "component:src",
      "file:readme.md",
    ]);
    expect(cells[4]).toMatchObject({ parentId: "component:api", more: 20 });
    expect(codeMapKeyMove(cells, "file:api/b.ts", "ArrowDown")).toEqual({
      focus: "more:component:api",
    });
  });

  it("moves through cells with the arrow keys", () => {
    const cells = layout("project", "component:api");
    const move = (id: string, key: string) => codeMapKeyMove(cells, id, key);
    expect(move("component:api", "ArrowDown")).toEqual({ focus: "file:api/a.ts" });
    expect(move("component:src", "ArrowUp")).toEqual({ focus: "file:api/b.ts" });
    expect(move("component:src", "ArrowRight")).toEqual({ toggle: "component:src" });
    expect(move("component:api", "ArrowRight")).toEqual({ focus: "file:api/a.ts" });
    expect(move("component:api", "ArrowLeft")).toEqual({ toggle: "component:api" });
    expect(move("file:api/a.ts", "ArrowLeft")).toEqual({ focus: "component:api" });
    expect(move("project", "ArrowUp")).toBeNull();
  });
});

describe("code map overlays", () => {
  const edges = [
    importEdge("file:api/a.ts", "file:src/lib/x.ts"),
    importEdge("file:api/a.ts", "file:src/lib/y.ts"),
    importEdge("file:api/b.ts", "file:api/a.ts"),
  ];
  const visible = (...expanded: string[]) =>
    new Set(layout(...expanded).map((cell) => cell.node.id));

  it("points a hidden end at its nearest visible folder, once", () => {
    expect(
      visibleImports("file:api/a.ts", edges, visible("project", "component:api", "component:src")),
    ).toEqual([
      { source: "file:api/a.ts", target: "component:src/lib" },
      { source: "file:api/b.ts", target: "file:api/a.ts" },
    ]);
    expect(visibleImports("file:api/a.ts", edges, visible("project", "component:api"))[0]).toEqual({
      source: "file:api/a.ts",
      target: "component:src",
    });
  });

  it("draws an open folder's imports from the folder", () => {
    expect(
      visibleImports("component:api", edges.slice(0, 2), visible("project", "component:api")),
    ).toEqual([{ source: "component:api", target: "component:src" }]);
  });

  it("marks changed files and the folders above them, inside the thread's folder only", () => {
    const file = (path: string, kind = "modified") => ({
      path,
      kind,
      additions: 1,
      deletions: 0,
    });
    const repository = (relativePath: string) =>
      ({ relativePath, files: [file("lib/x.ts")] }) as never;
    const changed = codeMapChanges([
      { status: "ready", files: [file("src/main.ts", "added")] },
      { status: "ready", files: [file("src/main.ts")] },
      { status: "stale", files: [file("old.ts")] },
      { status: "missing", files: [], repositories: [repository("repo"), repository("../out")] },
    ]);
    expect(Object.fromEntries(changed)).toEqual({
      project: "contains",
      "component:src": "contains",
      "file:src/main.ts": "added",
      "component:repo": "contains",
      "component:repo/lib": "contains",
      "file:repo/lib/x.ts": "modified",
    });
  });
});
