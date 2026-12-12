import { isValidWorkbenchRelativePath } from "@legioncode/client-runtime/workbench";
import type { StageEdge, StageNode } from "@legioncode/client-runtime/stage-graph";
import type { ArchitectureNode, WorkflowBoardTaskContract } from "@legioncode/contracts";
import type { Viewport } from "@xyflow/react";
import type { SpatialLiveToolDescriptor } from "./LiveTool";

export type ProjectTool = "product" | "design" | "decisions" | "objective" | "release";
export type Tool = { kind: ProjectTool | "feature" } | SpatialLiveToolDescriptor;
export type Item =
  | StageNode
  | {
      id: string;
      kind: "code";
      label: string;
      detail?: string | undefined;
      state?: string | undefined;
      code: ArchitectureNode;
    };
export type Box = { x: number; y: number; width?: number; height?: number };
export interface CanvasLayout {
  boxes: Record<string, Box>;
  tools: Tool[];
  pinned: string[];
  collapsed: string[];
  viewport?: Viewport;
}
export function toolKey(t: Tool) {
  return JSON.stringify([
    t.kind,
    "threadId" in t ? t.threadId : null,
    "terminalId" in t ? t.terminalId : null,
    "source" in t ? t.source?.path : null,
  ]);
}
function emptyLayout(): CanvasLayout {
  return { boxes: {}, tools: [], pinned: [], collapsed: [] };
}
function validBox(box: Box) {
  return (
    box &&
    Number.isFinite(box.x) &&
    Number.isFinite(box.y) &&
    (box.width === undefined ||
      (Number.isFinite(box.width) && box.width >= 120 && box.width < 10000)) &&
    (box.height === undefined ||
      (Number.isFinite(box.height) && box.height >= 40 && box.height < 10000))
  );
}
export function stageLayoutKey(
  environmentId: string,
  projectId: string,
  stage: string,
  cardId: string | null,
) {
  return "legioncode:stage:v1:" + JSON.stringify([environmentId, projectId, stage, cardId]);
}

export function boardToolInventory(
  environmentId: string,
  projectId: string,
  stages: readonly string[],
  cards: readonly { cardId: string }[],
  read = readLayout,
  keys: readonly string[] = storedLayoutKeys(),
) {
  const prefix = "legioncode:stage:v1:";
  const cardIds = new Set(cards.map((card) => card.cardId));
  return keys.flatMap((key) => {
    if (!key.startsWith(prefix)) return [];
    try {
      const value: unknown = JSON.parse(key.slice(prefix.length));
      if (!Array.isArray(value) || value.length !== 4) return [];
      const [environment, project, stage, cardId] = value;
      if (
        environment !== environmentId ||
        project !== projectId ||
        typeof stage !== "string" ||
        !stages.includes(stage) ||
        (cardId !== null && (typeof cardId !== "string" || !cardIds.has(cardId)))
      )
        return [];
      const layout = read(key);
      return layout.tools.map((tool) => ({
        stage,
        cardId,
        kind: tool.kind,
        id: toolKey(tool),
        ...("threadId" in tool && tool.threadId ? { threadId: tool.threadId } : {}),
        ...("source" in tool && tool.source ? { path: tool.source.path } : {}),
      }));
    } catch {
      return [];
    }
  });
}

function storedLayoutKeys(): readonly string[] {
  try {
    return Object.keys(localStorage);
  } catch {
    return [];
  }
}

export function readLayout(key: string): CanvasLayout {
  try {
    const raw = localStorage.getItem(key);
    if (!raw) return emptyLayout();
    const layout = JSON.parse(raw) as CanvasLayout;
    if (
      !Array.isArray(layout.tools) ||
      !Array.isArray(layout.pinned) ||
      !Array.isArray(layout.collapsed) ||
      !layout.boxes ||
      !Object.values(layout.boxes).every(validBox)
    )
      return emptyLayout();
    const v = layout.viewport;
    if (v && (!validBox(v) || !Number.isFinite(v.zoom) || v.zoom < 0.08 || v.zoom > 2))
      return emptyLayout();
    return {
      ...layout,
      tools: layout.tools
        .filter(
          (t) =>
            t &&
            [
              "product",
              "design",
              "decisions",
              "objective",
              "release",
              "feature",
              "agent",
              "diff",
              "preview",
              "terminal",
              "source",
            ].includes(t.kind),
        )
        .map((t) => {
          if ("source" in t || "command" in t || "threadId" in t) {
            const path = t.source?.path;
            return {
              kind: t.kind,
              ...(typeof t.terminalId === "string" ? { terminalId: t.terminalId } : {}),
              ...(typeof t.threadId === "string" ? { threadId: t.threadId } : {}),
              ...(typeof path === "string" && isValidWorkbenchRelativePath(path)
                ? {
                    source: {
                      path,
                      ...(Number.isSafeInteger(t.source?.line)
                        ? { line: t.source?.line as number }
                        : {}),
                    },
                  }
                : {}),
            };
          }
          return { kind: t.kind };
        }),
    };
  } catch {
    return emptyLayout();
  }
}
export function saveLayout(key: string, layout: CanvasLayout) {
  try {
    localStorage.setItem(
      key,
      JSON.stringify(layout, (k, v: unknown) => (k === "command" || k === "cwd" ? undefined : v)),
    );
  } catch {
    /* Device storage can be unavailable. */
  }
}

export function canConnect(
  source: Item | undefined,
  target: Item | undefined,
  edges: readonly StageEdge[],
) {
  if (
    !source ||
    !target ||
    source.id === target.id ||
    source.kind !== target.kind ||
    !["task", "artifact"].includes(source.kind)
  )
    return false;
  if (edges.some((e) => e.source === source.id && e.target === target.id)) return false;
  const visited = new Set<string>();
  const pending = [target.id];
  const adjacent = new Map<string, string[]>();
  for (const e of edges) {
    if (e.kind !== "depends") continue;
    const destinations = adjacent.get(e.source) ?? [];
    destinations.push(e.target);
    adjacent.set(e.source, destinations);
  }
  while (pending.length) {
    const id = pending.pop();
    if (!id || visited.has(id)) continue;
    if (id === source.id) return false;
    visited.add(id);
    pending.push(...(adjacent.get(id) ?? []));
  }
  return true;
}

export function editDependency(
  tasks: readonly WorkflowBoardTaskContract[],
  from: string,
  to: string,
  remove: boolean,
) {
  return tasks.map((task) => {
    if (task.taskId === to) {
      if (!remove) return { ...task, blockedBy: [...(task.blockedBy ?? []), from] };
      return {
        ...task,
        blockedBy: (task.blockedBy ?? []).filter((d) => d !== from),
        dependsOn: (task.dependsOn ?? []).filter((d) => d !== from),
      };
    }
    if (remove && task.taskId === from)
      return { ...task, blocks: (task.blocks ?? []).filter((d) => d !== to) };
    return task;
  });
}

export function visibleGraph(
  nodes: readonly Item[],
  edges: readonly StageEdge[],
  collapsed: readonly string[],
  query: string,
  limit: number,
) {
  const folded = new Set(collapsed);
  const incoming = new Set<string>();
  const adjacent = new Map<string, string[]>();
  for (const e of edges) {
    if (e.kind === "depends" || e.kind === "imports" || e.kind === "references") continue;
    incoming.add(e.target);
    const children = adjacent.get(e.source) ?? [];
    children.push(e.target);
    adjacent.set(e.source, children);
  }
  const visible = new Set<string>();
  const queue = nodes.filter((n) => !incoming.has(n.id)).map((n) => n.id);
  while (queue.length) {
    const id = queue.pop();
    if (!id || visible.has(id)) continue;
    visible.add(id);
    if (!folded.has(id)) queue.push(...(adjacent.get(id) ?? []));
  }
  const needle = query.trim().toLocaleLowerCase();
  const matches = nodes.filter((n) =>
    needle
      ? [n.label, n.detail, n.state, n.kind].some((s) => s?.toLocaleLowerCase().includes(needle))
      : folded.size === 0 || visible.has(n.id),
  );
  const page = matches.slice(0, limit);
  const shown = new Set(page.map((n) => n.id));
  return {
    items: page,
    edges: edges.filter((e) => shown.has(e.source) && shown.has(e.target)),
    more: matches.length > limit,
    parents: new Set(adjacent.keys()),
  };
}

interface Graph {
  nodes: readonly Item[];
  edges: readonly StageEdge[];
}

export function draftImpact(before: Graph, after: Graph, proposedTarget?: string) {
  const earlier = new Map(before.nodes.map((n) => [n.id, n]));
  const current = new Map(after.nodes.map((n) => [n.id, n]));
  const affected = new Set<string>(proposedTarget ? [proposedTarget] : []);
  const downstream = new Map<string, Set<string>>();
  for (const node of current.values()) {
    const old = earlier.get(node.id);
    if (!old || old.label !== node.label || old.detail !== node.detail) affected.add(node.id);
  }
  for (const id of earlier.keys()) if (!current.has(id)) affected.add(id);
  const key = (e: StageEdge) => JSON.stringify([e.source, e.kind, e.target]);
  const oldLinks = new Set(before.edges.map(key));
  const newLinks = new Set(after.edges.map(key));
  for (const edge of [...before.edges, ...after.edges]) {
    if (!oldLinks.has(key(edge)) || !newLinks.has(key(edge))) affected.add(edge.target);
    const next = downstream.get(edge.source) ?? new Set<string>();
    next.add(edge.target);
    downstream.set(edge.source, next);
  }
  for (const id of affected) {
    for (const next of downstream.get(id) ?? []) affected.add(next);
  }
  return [...affected].flatMap((id) => current.get(id) ?? earlier.get(id) ?? []);
}
