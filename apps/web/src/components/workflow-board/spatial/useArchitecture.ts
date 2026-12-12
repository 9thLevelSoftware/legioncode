import { runWithCleanup } from "~/lib/runWithCleanup";
import { sourceImpactState } from "@legioncode/client-runtime/stage-graph";
import { useAtomValue } from "@effect/atom-react";
import { createArchitectureEnvironmentAtoms } from "@legioncode/client-runtime/state/architecture";
import { isValidWorkbenchRelativePath } from "@legioncode/client-runtime/workbench";
import { useState, useEffect, useEffectEvent, useRef } from "react";
import { connectionAtomRuntime } from "../../../connection/runtime";
import { useEnvironmentQuery } from "../../../state/query";
import { useAtomCommand } from "../../../state/use-atom-command";
import type { StageWorkspaceProps } from "./StageWorkspace";
import type { Item } from "./stageCanvas.logic";
import { useSpatialChanges } from "./useSpatialChanges";

const architecture = createArchitectureEnvironmentAtoms(connectionAtomRuntime);
export function useArchitecture(props: StageWorkspaceProps, scope: string | null) {
  const { environmentId, projectId, cardId } = props;
  const permitted = useAtomValue(architecture.readPermissionAtom(environmentId));
  const canRefresh = useAtomValue(architecture.refresh.permissionAtom(environmentId));
  const enabled = props.architectureEnabled && permitted && scope !== null;
  const input = { projectId, ...(cardId ? { cardId } : {}) };
  const query = useEnvironmentQuery(
    enabled
      ? architecture.snapshot({
          environmentId,
          input: { ...input, ...(scope ? { scope } : {}) },
        })
      : null,
  );
  const changes = useSpatialChanges({
    environmentId,
    projectId,
    cardId,
    enabled: enabled && !!props.card?.stageRuns.length,
  });
  const changedPaths = changes.paths.filter(isValidWorkbenchRelativePath);
  const baselineRevision =
    changes.baseRef && /^[a-f0-9]{40,64}$/i.test(changes.baseRef) ? changes.baseRef : undefined;
  const impact = useEnvironmentQuery(
    enabled && changedPaths.length
      ? architecture.impact({
          environmentId,
          input: { ...input, changedPaths, ...(baselineRevision ? { baselineRevision } : {}) },
        })
      : null,
  );
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);
  const command = useAtomCommand(architecture.refresh);
  async function invalidate() {
    const result = await command({ environmentId, input });
    setFailed(result._tag === "Failure");
    if (changes.baseRef) changes.refresh();
  }
  async function refresh() {
    if (!canRefresh || busy) return;
    setFailed(false);
    setBusy(true);
    return runWithCleanup(
      async () => {
        await invalidate();
      },
      () => {
        setBusy(false);
      },
    );
  }
  const settlement = JSON.stringify(
    props.card?.stageRuns.map((run) => [run.id, run.endedAt, run.status]),
  );
  const previous = useRef(settlement);
  const refreshOnSettlement = useEffectEvent(() => {
    void command({ environmentId, input });
    changes.refresh();
  });
  // oxlint-disable-next-line legioncode/no-unreasoned-state-sync -- invalidate the native index when a running agent settles in this checkout
  useEffect(() => {
    if (previous.current === settlement) return;
    previous.current = settlement;
    if (enabled && canRefresh) void refreshOnSettlement();
  }, [settlement, enabled, canRefresh]);
  const snapshot = query.data;
  const root = snapshot?.nodes.find((n) =>
    scope ? n.path === scope && n.kind !== "symbol" : n.kind === "project",
  );
  const current = impact.data?.sourceRevision === snapshot?.sourceRevision ? impact.data : null;
  const state = sourceImpactState(changedPaths, current);
  const nodes: Item[] = [];
  for (const code of snapshot?.nodes ?? []) {
    if (code.id !== root?.id && code.parentId !== root?.id) continue;
    nodes.push({
      kind: "code",
      id: code.id,
      code,
      label: code.name,
      detail: code.symbolKind ?? code.language ?? code.path ?? undefined,
      state: state(code),
    });
  }
  return {
    comparison: current?.comparison,
    workspaceRoot: snapshot?.workspaceRoot ?? changes.worktreePath,
    permitted,
    canRefresh,
    busy: busy || query.isPending,
    refresh,
    failed,
    error: query.error ?? impact.error ?? changes.error,
    coverage: snapshot?.coverage,
    truncated:
      !!current?.limited ||
      !!current?.comparison?.limited ||
      changes.truncated ||
      !!current?.unresolvedPaths.length,
    graph: {
      nodes,
      edges: snapshot?.edges.filter((e) => e.kind !== "contains" || e.source === root?.id) ?? [],
    },
  };
}
