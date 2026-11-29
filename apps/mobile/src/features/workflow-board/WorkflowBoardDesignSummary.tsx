import type { EnvironmentId, ProjectId } from "@legioncode/contracts";
import { T, useGT } from "gt-react-native";
import { useState } from "react";
import { View } from "react-native";

import { AppText as Text } from "../../components/ui/AppText";
import { Button } from "../../components/ui/Button";
import { ListSection } from "../../components/ui/ListSection";
import { useEnvironmentQuery } from "../../state/query";
import { workflowBoard } from "../../state/workflowBoard";
import { WorkflowBoardDesignDependencies } from "./WorkflowBoardDesignDependencies";

export function WorkflowBoardDesignSummary(props: {
  readonly environmentId: EnvironmentId;
  readonly projectId: ProjectId;
}) {
  const gt = useGT();
  const [expanded, setExpanded] = useState(false);
  const query = useEnvironmentQuery(
    expanded
      ? workflowBoard.design({
          environmentId: props.environmentId,
          input: { projectId: props.projectId },
        })
      : null,
  );
  const design = query.data?.accepted ?? query.data?.draft ?? null;
  return (
    <ListSection title={gt("Design")}>
      <View className="gap-3 bg-grouped-card p-4">
        <Button
          label={expanded ? gt("Hide design") : gt("Inspect design")}
          size="compact"
          tone="secondary"
          onPress={() => setExpanded(!expanded)}
        />
        {expanded ? (
          query.error ? (
            <Text textRole="footnote" className="text-danger-foreground">
              {query.error}
            </Text>
          ) : query.data === null ? (
            <Text textRole="footnote">
              <T>Loading design…</T>
            </Text>
          ) : design === null ? (
            <Text textRole="footnote">
              <T>No design recorded.</T>
            </Text>
          ) : (
            <>
              <Text textRole="label">{design.content.title}</Text>
              <Text textRole="caption">
                {design.status === "accepted" ? gt("Accepted design") : gt("Design draft")}
              </Text>
              {!design.baselineCurrent ? (
                <Text textRole="caption">
                  <T>Product baseline superseded</T>
                </Text>
              ) : null}
              {design.content.artifacts.map((artifact) => (
                <View key={artifact.id} className="gap-1 rounded-xl bg-subtle p-3">
                  <Text textRole="label">{artifact.title}</Text>
                  <WorkflowBoardDesignDependencies
                    artifact={artifact}
                    artifacts={design.content.artifacts}
                  />
                  {artifact.sourceInputs?.length ? (
                    <>
                      <Text textRole="caption">
                        <T>Workspace review sources</T>
                      </Text>
                      {artifact.sourceInputs.map((source) => (
                        <Text key={source.path} textRole="caption" selectable>
                          {source.path} · {source.digest}
                        </Text>
                      ))}
                    </>
                  ) : null}
                </View>
              ))}
            </>
          )
        ) : null}
      </View>
    </ListSection>
  );
}
