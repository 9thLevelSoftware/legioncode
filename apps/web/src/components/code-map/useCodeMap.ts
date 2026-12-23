import { useAtomValue } from "@effect/atom-react";
import type { ArchitectureNode, EnvironmentId, ProjectId } from "@legioncode/contracts";
import { AsyncResult, Atom } from "effect/reactivity";
import { useEffect, useEffectEvent, useState } from "react";

import { architecture } from "~/state/architecture";
import { formatEnvironmentQueryError, useEnvironmentQuery } from "~/state/query";
import { useAtomCommand } from "~/state/use-atom-command";
import {
  CODE_MAP_PAGE,
  CODE_MAP_ROOT_ID,
  layoutCodeMap,
  sortCodeMapChildren,
  visibleImports,
  type CodeMapCell,
} from "./codeMap.logic";
import type { CodeMapView } from "./codeMapViewStore";

export interface CodeMapSource {
  readonly environmentId: EnvironmentId;
  readonly projectId: ProjectId;
  /** The worktree that is mapped; absent for the project's own folder. */
  readonly worktreePath?: string;
}

interface CodeMapTree {
  readonly cells: readonly CodeMapCell[];
  readonly loading: ReadonlySet<string>;
  /** Files in each folder, at any depth, by the folder's id. */
  readonly fileCounts: ReadonlyMap<string, number>;
  readonly error: string | null;
}

const treeAtom = Atom.family((key: string) => {
  const [{ environmentId, ...input }, expandedIds, extraPages] = JSON.parse(key) as [
    CodeMapSource,
    string[],
    Record<string, number>,
  ];
  const expanded = new Set(expandedIds);
  return Atom.make((get): CodeMapTree => {
    const children = new Map<string, readonly ArchitectureNode[]>();
    const remaining = new Map<string, number>();
    const fileCounts = new Map<string, number>();
    const loading = new Set<string>();
    let root: ArchitectureNode | undefined;
    let error: string | null = null;
    // Walks from the root, so a remembered folder inside a closed or deleted one is not read.
    const visit = (id: string, scope: string | null) => {
      // By id, because a folder that changed between two pages can repeat a child.
      const nested = new Map<string, ArchitectureNode>();
      for (let page = 0; page <= (extraPages[id] ?? 0); page++) {
        const result = get(
          architecture.snapshot({
            environmentId,
            input: {
              ...input,
              nodesOnly: true,
              ...(scope === null ? {} : { scope }),
              ...(page === 0 ? {} : { offset: page * CODE_MAP_PAGE }),
            },
          }),
        );
        if (result._tag === "Failure") error ??= formatEnvironmentQueryError(result.cause);
        const snapshot = AsyncResult.getOrElse(result, () => null);
        if (snapshot === null) {
          if (result._tag !== "Failure") loading.add(page === 0 ? id : `more:${id}`);
          break;
        }
        root ??= snapshot.nodes.find((node) => node.id === CODE_MAP_ROOT_ID);
        for (const node of sortCodeMapChildren(snapshot.nodes)) {
          if (node.parentId === id && !nested.has(node.id)) nested.set(node.id, node);
        }
        for (const [folder, count] of Object.entries(snapshot.fileCounts ?? {})) {
          fileCounts.set(folder, count);
        }
        remaining.set(id, snapshot.remaining ?? 0);
        if (!snapshot.remaining) break;
      }
      children.set(id, [...nested.values()]);
      for (const node of nested.values()) if (expanded.has(node.id)) visit(node.id, node.path);
    };
    visit(CODE_MAP_ROOT_ID, null);
    return {
      cells: root ? layoutCodeMap(root, children, expanded, remaining) : [],
      loading,
      fileCounts,
      error,
    };
  });
});

export function useCodeMap(source: CodeMapSource, view: CodeMapView, lastTurn: string | null) {
  const { environmentId, ...input } = source;
  const tree = useAtomValue(
    treeAtom(JSON.stringify([source, view.expanded.toSorted(), view.extraPages])),
  );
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
  const scan = (onlyIfChanged: boolean) =>
    refreshCommand({ environmentId, input: { ...input, nodesOnly: true, onlyIfChanged } }).then(
      (result) => setRefreshFailed(result._tag === "Failure"),
    );
  const refresh = async () => {
    setRefreshing(true);
    await scan(false);
    setRefreshing(false);
  };
  const rescanIfChanged = useEffectEvent(() => void scan(true));
  // oxlint-disable-next-line legioncode/no-unreasoned-state-sync -- asks the server for file changes when the map opens and when a turn ends
  useEffect(() => {
    rescanIfChanged();
  }, [
    // oxlint-disable-next-line react/exhaustive-effect-dependencies -- a finished turn may have written files
    lastTurn,
  ]);
  // oxlint-disable-next-line legioncode/no-unreasoned-state-sync -- picks up files another program changed while this window was in the background
  useEffect(() => {
    const onFocus = () => rescanIfChanged();
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  }, []);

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
