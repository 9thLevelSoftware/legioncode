import {
  workflowBoardCardStatusLabel,
  workflowBoardNeedsRecovery,
} from "@legioncode/client-runtime/workflow-board";
import { projectStageGraph } from "@legioncode/client-runtime/stage-graph";
import type {
  EnvironmentId,
  ProductReleaseSnapshot,
  ProductTargetSnapshot,
  ProjectId,
  WorkflowBoardCardSummary,
  WorkflowBoardStage,
  WorkflowCardId,
} from "@legioncode/contracts";
import { T, useGT, useMessages } from "gt-react-native";
import { lazy, Suspense, useState } from "react";
import { View } from "react-native";
import { AppText as Text } from "../../components/ui/AppText";
import { Button } from "../../components/ui/Button";
import { useEnvironmentQuery } from "../../state/query";
import { workflowBoard } from "../../state/workflowBoard";
import { useMobileFeatureFocus } from "./useMobileFeatureFocus";
import { MobileStageMap } from "./MobileStageMap";

const MobileArchitectureMap = lazy(() =>
  import("./MobileArchitectureMap").then((module) => ({ default: module.MobileArchitectureMap })),
);

export function MobileProjectStageWorkspace(props: {
  readonly environmentId: EnvironmentId;
  readonly projectId: ProjectId;
  readonly stage: WorkflowBoardStage;
  readonly cards: readonly WorkflowBoardCardSummary[];
  readonly release: ProductReleaseSnapshot | null;
  readonly product: ProductTargetSnapshot | null;
  readonly architecture: { workspaceRoot: string; projectTitle: string } | null;
  readonly designSupported: boolean;
  readonly onOpenCard: (cardId: WorkflowCardId) => void;
}) {
  const gt = useGT();
  const messages = useMessages();
  const [focus, setFocus] = useMobileFeatureFocus(
    JSON.stringify([props.environmentId, props.projectId]),
  );
  const [selection, setSelection] = useState<string | null>(null);
  const focusedCard = props.cards.find((card) => card.cardId === focus);
  const detail = useEnvironmentQuery(
    focusedCard
      ? workflowBoard.cardDetail({
          environmentId: props.environmentId,
          input: { projectId: props.projectId, cardId: focusedCard.cardId },
        })
      : null,
  );
  const design = useEnvironmentQuery(
    props.stage === "plan" && props.designSupported
      ? workflowBoard.design({
          environmentId: props.environmentId,
          input: { projectId: props.projectId },
        })
      : null,
  );
  const graph = projectStageGraph({
    stage: props.stage,
    cards: props.cards,
    card: focusedCard ? detail.data : null,
    product: props.product,
    release: props.release,
    design: design.data,
  });
  const selected = graph.nodes.find((node) => node.id === selection);
  return (
    <View className="gap-3">
      <View className="flex-row items-center justify-between gap-2">
        <Text textRole="headline">{focusedCard?.title ?? gt("Project map")}</Text>
        {focusedCard ? (
          <Button
            label={gt("Project map")}
            size="compact"
            tone="text"
            onPress={() => {
              setFocus(null);
              setSelection(null);
            }}
          />
        ) : null}
      </View>
      {detail.error ? (
        <Text textRole="footnote" className="text-danger-foreground">
          {detail.error}
        </Text>
      ) : null}
      <MobileStageMap
        label={gt("Connected work")}
        nodes={graph.nodes.map((node) => {
          const feature = props.cards.find((card) => card.cardId === node.cardId);
          return node.kind === "feature" && feature
            ? {
                ...node,
                state: workflowBoardNeedsRecovery(feature)
                  ? gt("Needs reconciliation")
                  : workflowBoardCardStatusLabel(feature.status, messages),
              }
            : node;
        })}
        edges={graph.edges}
        selectedId={selection}
        onSelect={(id) => {
          setSelection(id);
          const node = graph.nodes.find((item) => item.id === id);
          if (node?.kind === "feature" && node.cardId) setFocus(node.cardId);
        }}
      />
      {focusedCard ? (
        <Button
          label={gt("Open focused tools")}
          onPress={() => props.onOpenCard(focusedCard.cardId)}
        />
      ) : null}
      {selected ? (
        <View className="gap-2 bg-subtle p-4 rounded-xl">
          <Text textRole="headline">{selected.label}</Text>
          {selected.detail ? <Text textRole="footnote">{selected.detail}</Text> : null}
        </View>
      ) : (
        <Text textRole="footnote" className="text-foreground-muted">
          <T>Select a feature to explore its requirements, tasks and evidence across stages.</T>
        </Text>
      )}
      {props.architecture ? (
        <Suspense fallback={null}>
          <MobileArchitectureMap
            key={focusedCard?.cardId ?? "project"}
            environmentId={props.environmentId}
            projectId={props.projectId}
            cardId={focusedCard?.cardId}
            {...props.architecture}
          />
        </Suspense>
      ) : null}
    </View>
  );
}
