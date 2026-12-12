import { sourceImpactState } from "@legioncode/client-runtime/stage-graph";
import { isValidWorkbenchRelativePath } from "@legioncode/contracts";
import { workflowBoard } from "../../state/workflowBoard";
import { useAtomValue } from "@effect/atom-react";
import { type WorkflowCardId, type EnvironmentId, type ProjectId } from "@legioncode/contracts";
import { StackActions, useNavigation } from "@react-navigation/native";
import { T, useGT } from "gt-react-native";
import { useState } from "react";
import { View } from "react-native";
import { AppText as Text } from "../../components/ui/AppText";
import { Button } from "../../components/ui/Button";
import { Notice } from "../../components/ui/Notice";
import { architecture } from "../../state/architecture";
import { useEnvironmentQuery } from "../../state/query";
import { useAtomCommand } from "../../state/use-atom-command";
import { fileRoutePathSegments } from "../files/filePath";
import { MobileStageMap } from "./MobileStageMap";

export function MobileArchitectureMap(props: {
  readonly environmentId: EnvironmentId;
  readonly cardId: WorkflowCardId | undefined;
  readonly projectId: ProjectId;
  readonly workspaceRoot: string;
  readonly projectTitle: string;
}) {
  const gt = useGT();
  const navigation = useNavigation();
  const [expanded, setExpanded] = useState(false);
  const [scope, setScope] = useState<string | null>(null);
  const [selection, setSelected] = useState<string | null>(null);
  const [refreshing, setRefreshing] = useState(false);
  const canRead = useAtomValue(architecture.readPermissionAtom(props.environmentId));
  const canRefresh = useAtomValue(architecture.refresh.permissionAtom(props.environmentId));
  const input = { projectId: props.projectId, ...(props.cardId ? { cardId: props.cardId } : {}) };
  const query = useEnvironmentQuery(
    expanded && canRead
      ? architecture.snapshot({
          environmentId: props.environmentId,
          input: {
            ...input,
            ...(scope ? { scope } : {}),
          },
        })
      : null,
  );
  const diff = useEnvironmentQuery(
    expanded && canRead && props.cardId
      ? workflowBoard.cardDiff({
          environmentId: props.environmentId,
          input: { cardId: props.cardId, includePatches: false },
        })
      : null,
  );
  const paths = (
    diff.data?.files.flatMap((f) => (f.previousPath ? [f.previousPath, f.path] : [f.path])) ?? []
  ).filter(isValidWorkbenchRelativePath);
  const impact = useEnvironmentQuery(
    expanded && canRead && paths.length
      ? architecture.impact({
          environmentId: props.environmentId,
          input: { ...input, changedPaths: paths },
        })
      : null,
  );
  const revision = query.data?.sourceRevision;
  const impactRevision = impact.data?.sourceRevision;
  const impactState = sourceImpactState(paths, impactRevision === revision ? impact.data : null);
  const [limit, setLimit] = useState(100);
  const refresh = useAtomCommand(architecture.refresh);
  const snapshot = query.data;
  const selected = snapshot?.nodes.find((node) => node.id === selection);
  const root = snapshot?.nodes.find((node) =>
    scope ? node.path === scope && node.kind !== "symbol" : node.id === "project",
  );
  const children =
    snapshot?.nodes.filter((node) => node.id === root?.id || node.parentId === root?.id) ?? [];
  const visible = children.slice(0, limit);
  const visibleIds = new Set(visible.map((node) => node.id));
  return (
    <View className="gap-3">
      <Button
        label={expanded ? gt("Hide architecture") : gt("Explore architecture")}
        tone="secondary"
        onPress={() => setExpanded(!expanded)}
      />
      {expanded ? (
        <>
          {!canRead ? (
            <Text textRole="footnote">
              <T>You do not have permission to view source files.</T>
            </Text>
          ) : null}
          {diff.error || impact.error ? (
            <Notice tone="danger" message={diff.error ?? impact.error ?? ""} />
          ) : null}
          {query.error ? <Notice tone="danger" message={query.error} /> : null}
          {query.isPending && !snapshot ? (
            <Text textRole="footnote">
              <T>Analyzing project architecture…</T>
            </Text>
          ) : null}
          <View className="flex-row flex-wrap gap-2">
            {scope ? (
              <Button
                label={gt("Project architecture")}
                size="compact"
                tone="text"
                onPress={() => {
                  setScope(null);
                  setSelected(null);
                }}
              />
            ) : null}
            <Button
              label={gt("Refresh architecture")}
              size="compact"
              tone="text"
              loading={refreshing}
              disabled={!canRefresh}
              onPress={() => {
                setRefreshing(true);
                if (props.cardId) diff.refresh();
                void refresh({
                  environmentId: props.environmentId,
                  input,
                }).finally(() => setRefreshing(false));
              }}
            />
          </View>
          {snapshot ? (
            <>
              <Text textRole="caption" className="text-foreground-muted">
                {gt("{analyzed} of {total} files analyzed", {
                  analyzed: snapshot.coverage.analyzedFiles,
                  total: snapshot.coverage.files,
                })}
              </Text>
              {snapshot.coverage.limited || impact.data?.limited || diff.data?.truncated ? (
                <Text textRole="caption">
                  <T>Analysis coverage is limited. Some relationships may be unresolved.</T>
                </Text>
              ) : null}
              <MobileStageMap
                label={scope ?? gt("Architecture")}
                nodes={visible.map((node) => ({
                  id: node.id,
                  label: node.name,
                  detail: node.path ?? undefined,
                  state:
                    impactState(node) === "changed"
                      ? gt("Changes")
                      : impactState(node) === "affected"
                        ? gt("Affected work")
                        : undefined,
                }))}
                edges={snapshot.edges.filter(
                  (edge) => visibleIds.has(edge.source) && visibleIds.has(edge.target),
                )}
                selectedId={selected?.id ?? null}
                onSelect={(id) => setSelected(id)}
              />
              {children.length > limit ? (
                <Button
                  label={gt("Show more")}
                  size="compact"
                  onPress={() => setLimit(limit + 100)}
                />
              ) : null}
            </>
          ) : null}
          {selected ? (
            <View className="gap-2 rounded-xl bg-subtle p-4">
              <Text textRole="headline">{selected.name}</Text>
              {selected.source ? (
                <Text textRole="caption" selectable>
                  {selected.source.path} · {selected.source.startLine}–{selected.source.endLine}
                </Text>
              ) : null}
              {selected.expandable && selected.path && selected.path !== scope ? (
                <Button
                  label={gt("Expand component")}
                  size="compact"
                  onPress={() => {
                    setSelected(null);
                    setScope(selected.path);
                  }}
                />
              ) : null}
              {selected.source ? (
                <Button
                  label={gt("Open source")}
                  size="compact"
                  onPress={() =>
                    navigation.dispatch(
                      StackActions.push("NewTaskFile", {
                        environmentId: String(props.environmentId),
                        cwd: snapshot?.workspaceRoot ?? props.workspaceRoot,
                        projectName: props.projectTitle,
                        path: fileRoutePathSegments(selected.source!.path),
                        line: String(selected.source!.startLine),
                      }),
                    )
                  }
                />
              ) : null}
            </View>
          ) : null}
        </>
      ) : null}
    </View>
  );
}
