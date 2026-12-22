import { useAtomValue } from "@effect/atom-react";
import type { ArchitectureNode, EnvironmentId, ProjectId, ThreadId } from "@legioncode/contracts";
import { AsyncResult, Atom } from "effect/reactivity";
import { useEffect, useEffectEvent, useState } from "react";

import { architecture } from "~/state/architecture";
import { formatEnvironmentQueryError, useEnvironmentQuery } from "~/state/query";
import { useAtomCommand } from "~/state/use-atom-command";
import {
  CODE_MAP_ROOT_ID,
  layoutCodeMap,
  scanIsStale,
  sortCodeMapChildren,
  visibleImports,
  type CodeMapCell,
} from "./codeMap.logic";
import type { CodeMapView } from "./codeMapViewStore";

/** The server returns at most this many children of one folder. */
const FOLDER_LIMIT = 500;

export interface CodeMapSource {
  readonly environmentId: EnvironmentId;
  readonly projectId: ProjectId;
  /** A thread whose worktree is mapped; absent for the project's own folder. */
  readonly threadId?: ThreadId;
}

interface CodeMapTree {
  readonly cells: readonly CodeMapCell[];
  readonly loading: ReadonlySet<string>;
  readonly truncated: boolean;
  readonly fileCount: number | null;
  readonly error: string | null;
}

const treeAtom = Atom.family((key: string) => {
  const [{ environmentId, ...input }, expandedIds] = JSON.parse(key) as [CodeMapSource, string[]];
  const expanded = new Set(expandedIds);
  return Atom.make((get): CodeMapTree => {
    const children = new Map<string, readonly ArchitectureNode[]>();
    const loading = new Set<string>();
    let root: ArchitectureNode | undefined;
    let truncated = false;
    let fileCount: number | null = null;
    let error: string | null = null;
    // Walks from the root, so a remembered folder inside a closed or deleted one is not read.
    const visit = (id: string, scope: string | null) => {
      const result = get(
        architecture.snapshot({
          environmentId,
          input: { ...input, nodesOnly: true, ...(scope === null ? {} : { scope }) },
        }),
      );
      if (result._tag === "Failure") error ??= formatEnvironmentQueryError(result.cause);
      const snapshot = AsyncResult.getOrElse(result, () => null);
      if (snapshot === null) {
        if (result._tag !== "Failure") loading.add(id);
        return;
      }
      root ??= snapshot.nodes.find((node) => node.id === CODE_MAP_ROOT_ID);
      const nested = sortCodeMapChildren(snapshot.nodes.filter((node) => node.parentId === id));
      fileCount ??= snapshot.coverage.files;
      truncated ||= nested.length >= FOLDER_LIMIT;
      children.set(id, nested);
      for (const node of nested) if (expanded.has(node.id)) visit(node.id, node.path);
    };
    visit(CODE_MAP_ROOT_ID, null);
    return {
      cells: root ? layoutCodeMap(root, children, expanded) : [],
      loading,
      truncated,
      fileCount,
      error,
    };
  });
});

export function useCodeMap(
  source: CodeMapSource,
  view: CodeMapView,
  lastTurn: string | null,
  onScanned: (lastTurn: string | null) => void,
) {
  const { environmentId, ...input } = source;
  const tree = useAtomValue(treeAtom(JSON.stringify([source, view.expanded.toSorted()])));
  const selected = tree.cells.find((cell) => cell.node.id === view.selected)?.node ?? null;
  const hasImports = selected?.kind === "file" || selected?.kind === "component";
  const importsQuery = useEnvironmentQuery(
    hasImports
      ? architecture.imports({ environmentId, input: { ...input, nodeId: selected.id } })
      : null,
  );
  const imports =
    hasImports && importsQuery.data
      ? visibleImports(
          selected.id,
          importsQuery.data.edges,
          new Set(tree.cells.map((cell) => cell.node.id)),
        )
      : [];

  const refreshCommand = useAtomCommand(architecture.refresh, { reportFailure: false });
  const [refreshing, setRefreshing] = useState(false);
  const [refreshFailed, setRefreshFailed] = useState(false);
  const scan = (turn: string | null) => {
    onScanned(turn);
    return refreshCommand({ environmentId, input: { ...input, nodesOnly: true } }).then((result) =>
      setRefreshFailed(result._tag === "Failure"),
    );
  };
  const refresh = async () => {
    setRefreshing(true);
    await scan(lastTurn);
    setRefreshing(false);
  };
  // The first map may itself be waiting for a scan, which a second one would only slow down.
  const seenTurn = tree.cells.length > 0 ? lastTurn : undefined;
  const refreshAfterTurn = useEffectEvent((turn: string | null) => {
    if (scanIsStale(view.scannedAfter, turn)) void scan(turn);
  });
  // oxlint-disable-next-line legioncode/no-unreasoned-state-sync -- rescans the folder on the server when a turn finishes
  useEffect(() => {
    if (seenTurn !== undefined) refreshAfterTurn(seenTurn);
  }, [seenTurn]);

  return {
    ...tree,
    selected,
    imports,
    importsLimited: hasImports && importsQuery.data?.limited === true,
    error: tree.error ?? (hasImports ? importsQuery.error : null),
    refresh,
    refreshFailed,
    refreshing,
  };
}
