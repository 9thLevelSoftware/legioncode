import { useAtomValue } from "@effect/atom-react";
import type {
  EnvironmentId,
  WorkflowCardDetail,
  WorkflowDecisionGraphNode,
} from "@legioncode/contracts";
import { T, useGT } from "gt-react-native";
import { useState } from "react";
import { View } from "react-native";

import { AppText as Text } from "../../components/ui/AppText";
import { Button } from "../../components/ui/Button";
import { useEnvironmentQuery } from "../../state/query";
import { workflowBoard } from "../../state/workflowBoard";

function decisionKindLabel(kind: WorkflowDecisionGraphNode["kind"], gt: ReturnType<typeof useGT>) {
  switch (kind) {
    case "preference":
      return gt("Preference");
    case "fact":
      return gt("Fact");
    case "scope":
      return gt("Scope");
    case "design":
      return gt("Design");
  }
}

export function WorkflowDecisionGraphInspect({
  card,
  environmentId,
}: {
  readonly card: WorkflowCardDetail;
  readonly environmentId: EnvironmentId;
}) {
  const gt = useGT();
  const [open, setOpen] = useState(false);
  const read = useAtomValue(workflowBoard.decisionGraphPermissionAtom(environmentId));
  const query = useEnvironmentQuery(
    open && read
      ? workflowBoard.decisionGraph({
          environmentId,
          input: { cardId: card.cardId, projectId: card.projectId },
        })
      : null,
  );
  if (
    !read ||
    (!(card.exploration?.decisions.length ?? 0) && !(card.cliImport?.decisionIds.length ?? 0))
  )
    return null;
  return (
    <View className="gap-2 rounded-2xl border border-border bg-card p-4">
      <Button
        label={open ? gt("Hide decision prerequisites") : gt("Inspect decision prerequisites")}
        tone="text"
        size="compact"
        onPress={() => setOpen(!open)}
      />
      {open ? (
        <>
          {query.isPending ? (
            <Text textRole="footnote">
              <T>Loading decision prerequisites…</T>
            </Text>
          ) : null}
          {query.error ? <Text textRole="footnote">{query.error}</Text> : null}
          {query.data ? (
            <>
              <Text textRole="caption" className="text-foreground-muted" selectable>
                {query.data.digest}
              </Text>
              {query.data.graph.nodes.map((node) => (
                <View key={node.decisionId} className="gap-1 border-t border-border pt-1">
                  <Text textRole="footnote">
                    {node.decisionId} · {decisionKindLabel(node.kind, gt)}
                  </Text>
                  {node.blocking ? (
                    <Text textRole="caption">
                      <T>Required before approval</T>
                    </Text>
                  ) : null}
                  {node.prerequisiteIds.length ? (
                    <Text textRole="caption" selectable>
                      {gt("Requires {decisions}", { decisions: node.prerequisiteIds.join(" · ") })}
                    </Text>
                  ) : null}
                </View>
              ))}
            </>
          ) : null}
        </>
      ) : null}
    </View>
  );
}
