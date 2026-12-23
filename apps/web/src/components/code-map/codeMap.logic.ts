import type { ThreadCheckpointSummary } from "@legioncode/client-runtime/state/thread-checkpoints";
import {
  isRelativePathInsideFolder,
  repositoryFilePath,
} from "@legioncode/client-runtime/state/thread-repositories";
import type { ArchitectureEdge, ArchitectureNode } from "@legioncode/contracts";

export const CODE_MAP_ROOT_ID = "project";
/** How many children the server returns at a time. */
export const CODE_MAP_PAGE = 500;
export const CELL_WIDTH = 236;
const CELL_HEIGHT = 36;
const ROOT_CELL_HEIGHT = 52;
const COLUMN_WIDTH = CELL_WIDTH + 72;
const ROW_HEIGHT = CELL_HEIGHT + 8;

export type CodeMapChildren = ReadonlyMap<string, readonly ArchitectureNode[]>;

export interface CodeMapCell {
  readonly node: ArchitectureNode;
  /** Set on the cell that loads the rest of its parent: how many children are not shown yet. */
  readonly more?: number;
  readonly parentId: string | null;
  readonly expanded: boolean;
  readonly x: number;
  readonly y: number;
  readonly height: number;
}

const KIND_ORDER: Partial<Record<ArchitectureNode["kind"], number>> = { component: 0, file: 1 };

/** Folders, then files by name; symbols in source order. */
export function sortCodeMapChildren(
  nodes: readonly ArchitectureNode[],
): readonly ArchitectureNode[] {
  return nodes.toSorted(
    (a, b) =>
      (KIND_ORDER[a.kind] ?? 2) - (KIND_ORDER[b.kind] ?? 2) ||
      (a.kind === "symbol" ? (a.source?.startLine ?? 0) - (b.source?.startLine ?? 0) : 0) ||
      a.name.localeCompare(b.name, "en", { numeric: true }) ||
      (a.id < b.id ? -1 : 1),
  );
}

/**
 * Columns by depth, with each parent on its first child's row. Opening a cell therefore only moves
 * the rows below it, so the cell that was clicked stays where it is.
 */
export function layoutCodeMap(
  root: ArchitectureNode,
  children: CodeMapChildren,
  expanded: ReadonlySet<string>,
  remaining: ReadonlyMap<string, number> = new Map(),
): readonly CodeMapCell[] {
  const cells: CodeMapCell[] = [];
  let row = 0;
  const place = (node: ArchitectureNode, parentId: string | null, depth: number, more?: number) => {
    const open = expanded.has(node.id);
    const height = parentId === null ? ROOT_CELL_HEIGHT : CELL_HEIGHT;
    cells.push({
      node,
      parentId,
      expanded: open,
      x: depth * COLUMN_WIDTH,
      // Centers the taller root on its first child's row.
      y: row * ROW_HEIGHT - (height - CELL_HEIGHT) / 2,
      height,
      ...(more === undefined ? {} : { more }),
    });
    const nested = open ? (children.get(node.id) ?? []) : [];
    for (const child of nested) place(child, node.id, depth + 1);
    const unloaded = open ? (remaining.get(node.id) ?? 0) : 0;
    if (unloaded > 0) {
      const id = `more:${node.id}`;
      place({ ...node, id, path: null, expandable: false }, node.id, depth + 1, unloaded);
    }
    if (nested.length === 0) row += 1;
  };
  place(root, null, 0);
  return cells;
}

function parentIdOf(id: string): string | null {
  if (id === CODE_MAP_ROOT_ID) return null;
  const path = id.slice(id.indexOf(":") + 1);
  const slash = path.lastIndexOf("/");
  return slash < 0 ? CODE_MAP_ROOT_ID : `component:${path.slice(0, slash)}`;
}

function nearestVisible(id: string, visible: ReadonlySet<string>): string | null {
  let current: string | null = id;
  while (current !== null && !visible.has(current)) current = parentIdOf(current);
  return current;
}

export interface CodeMapImport {
  readonly source: string;
  readonly target: string;
}

/** The selected cell's imports, each hidden end moved to its nearest visible folder. */
export function visibleImports(
  selectedId: string,
  edges: readonly ArchitectureEdge[],
  visible: ReadonlySet<string>,
): readonly CodeMapImport[] {
  const isSelected = (id: string) =>
    id === selectedId ||
    (selectedId.startsWith("component:") &&
      id.startsWith(`file:${selectedId.slice("component:".length)}/`));
  const endpoint = (id: string) => (isSelected(id) ? selectedId : nearestVisible(id, visible));
  const imports = new Map<string, CodeMapImport>();
  for (const edge of edges) {
    const source = endpoint(edge.source);
    const target = endpoint(edge.target);
    if (source === null || target === null || source === target) continue;
    imports.set(JSON.stringify([source, target]), { source, target });
  }
  return [...imports.values()];
}

/** The cells from the selected one up to the root. */
export function pathToRoot(
  cells: readonly CodeMapCell[],
  selectedId: string | null,
): ReadonlySet<string> {
  const parents = new Map(cells.map((cell) => [cell.node.id, cell.parentId]));
  const path = new Set<string>();
  let id = selectedId;
  while (id !== null && parents.has(id)) {
    path.add(id);
    id = parents.get(id) ?? null;
  }
  return path;
}

export type CodeMapChange = "added" | "modified" | "contains";

/** What this thread's turns did to each file, with every folder above one marked `contains`. */
export function codeMapChanges(
  turns: ReadonlyArray<Pick<ThreadCheckpointSummary, "status" | "files" | "repositories">>,
): ReadonlyMap<string, CodeMapChange> {
  const changes = new Map<string, CodeMapChange>();
  const add = (path: string, kind: string) => {
    const file = `file:${path}`;
    // A file this thread created stays "added" when a later turn edits it.
    changes.set(file, changes.get(file) ?? (kind === "added" ? "added" : "modified"));
    let id = parentIdOf(file);
    while (id !== null && !changes.has(id)) {
      changes.set(id, "contains");
      id = parentIdOf(id);
    }
  };
  for (const turn of turns) {
    if (turn.status !== "stale") for (const file of turn.files) add(file.path, file.kind);
    for (const { relativePath, files } of turn.repositories ?? []) {
      if (relativePath === undefined || !isRelativePathInsideFolder(relativePath)) continue;
      for (const file of files) add(repositoryFilePath(relativePath, file.path), file.kind);
    }
  }
  return changes;
}

export type CodeMapMove = { readonly focus: string } | { readonly toggle: string };

/** What an arrow key does from a cell, as in a tree view. */
export function codeMapKeyMove(
  cells: readonly CodeMapCell[],
  id: string,
  key: string,
): CodeMapMove | null {
  const index = cells.findIndex((cell) => cell.node.id === id);
  const cell = cells[index];
  if (!cell) return null;
  const focus = (target: string | null | undefined) => (target ? { focus: target } : null);
  switch (key) {
    case "ArrowDown":
      return focus(cells[index + 1]?.node.id);
    case "ArrowUp":
      return focus(cells[index - 1]?.node.id);
    case "ArrowRight": {
      if (!cell.node.expandable) return null;
      if (!cell.expanded) return { toggle: id };
      const next = cells[index + 1];
      return next?.parentId === id ? focus(next.node.id) : null;
    }
    case "ArrowLeft":
      return cell.expanded ? { toggle: id } : focus(cell.parentId);
    default:
      return null;
  }
}
