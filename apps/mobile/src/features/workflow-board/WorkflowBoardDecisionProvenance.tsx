import type { ProductDecisionProvenance } from "@legioncode/contracts";
import { T, useGT, Var } from "gt-react-native";
import { useState } from "react";
import { View } from "react-native";

import { AppText as Text } from "../../components/ui/AppText";
import { Button } from "../../components/ui/Button";

export function WorkflowBoardDecisionProvenance({
  history,
}: {
  readonly history: ProductDecisionProvenance;
}) {
  const gt = useGT();
  const [expanded, setExpanded] = useState(false);
  const statusLabel = {
    accepted: gt("Accepted in source"),
    open: gt("Open in source"),
    unavailable: gt("Unavailable in source"),
  };
  return (
    <View className="gap-2">
      <Button
        label={
          expanded
            ? gt("Hide archived decisions")
            : gt("Inspect archived decisions ({count})", { count: history.recordCount })
        }
        size="compact"
        tone="secondary"
        onPress={() => setExpanded(!expanded)}
      />
      {expanded ? (
        <>
          <Text textRole="footnote">
            <T>
              These states were observed in the source project at export. Verify current links in
              this project separately.
            </T>
          </Text>
          {history.recordsTruncated ? (
            <Text textRole="footnote">
              <T>
                Showing <Var>{history.records.length}</Var> archived records. Download intent on web
                or desktop for the full archive.
              </T>
            </Text>
          ) : null}
          {history.omittedLinkCount > 0 ? (
            <Text textRole="footnote">
              <T>
                Source records were unavailable or omitted for <Var>{history.omittedLinkCount}</Var>{" "}
                linked decisions.
              </T>
            </Text>
          ) : null}
          {history.records.map((record) => (
            <View
              key={JSON.stringify([
                record.sourceProjectId,
                record.baselineId,
                record.requirementId,
                record.cardId,
                record.decisionId,
              ])}
              className="gap-1 rounded-xl bg-subtle p-2"
            >
              <Text textRole="label" selectable>
                {record.requirementId} · {record.cardId} · {record.decisionId}
              </Text>
              <Text textRole="caption">{statusLabel[record.status]}</Text>
              <Text textRole="caption" selectable>
                {record.sourceProjectId} · {record.baselineId}
              </Text>
              {record.selectionDigest ? (
                <Text textRole="caption" selectable>
                  <T>Selection digest</T> {record.selectionDigest}
                </Text>
              ) : null}
            </View>
          ))}
        </>
      ) : null}
    </View>
  );
}
