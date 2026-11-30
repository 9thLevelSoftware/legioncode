import type { ProductAcceptanceHistory } from "@legioncode/contracts";
import { T, useGT, Var } from "gt-react-native";
import { useState } from "react";
import { View } from "react-native";
import { AppText as Text } from "../../components/ui/AppText";
import { Button } from "../../components/ui/Button";

export function WorkflowBoardAcceptanceHistory({
  history,
}: {
  readonly history: ProductAcceptanceHistory;
}) {
  const gt = useGT();
  const [expanded, setExpanded] = useState(false);
  return (
    <View className="gap-2">
      <Button
        size="compact"
        tone="secondary"
        label={
          expanded
            ? gt("Hide archived acceptance identities")
            : gt("Archived acceptance identities ({count})", { count: history.recordCount })
        }
        onPress={() => setExpanded(!expanded)}
      />
      {expanded ? (
        <>
          <Text textRole="footnote">
            <T>Archived records are for reference. Current work requires local approval.</T>
          </Text>
          {history.recordsTruncated ? (
            <Text textRole="caption">
              <T>
                Showing <Var>{history.records.length}</Var> of <Var>{history.recordCount}</Var>{" "}
                retained records. Download intent for the full archive.
              </T>
            </Text>
          ) : null}
          <Text textRole="caption">
            <T>
              Source records omitted: <Var>{history.omittedRecordCount}</Var>
            </T>
          </Text>
          {history.records.map((record) => (
            <View
              key={JSON.stringify([record.sourceProjectId, record.cardId, record.eventId])}
              className="gap-1 rounded-xl bg-subtle p-3"
            >
              <Text textRole="footnote" selectable>
                {record.cardId} · {record.criterionId} · {record.eventId}
              </Text>
              {[
                [gt("Source project"), record.sourceProjectId],
                [gt("Product baseline"), `${record.baselineId} · ${record.baselineDigest}`],
                [gt("Plan approval"), record.planApprovalId],
                [gt("Plan digest"), record.planDigest],
                [gt("Spec digest"), record.specDigest],
                [gt("Product link set digest"), record.linkSetDigest],
                ...(record.event.kind === "procedureObservation"
                  ? [[gt("Procedure digest"), record.event.procedureDigest]]
                  : [
                      [gt("Selected method"), record.event.methodId],
                      [gt("Catalog digest"), record.event.catalogDigest],
                      [gt("Method digest"), record.event.methodDigest],
                    ]),
                [gt("Event fingerprint"), record.recordDigest],
                [gt("Identity digest"), record.identityDigest],
              ].map(([label, value]) => (
                <Text key={label} textRole="caption" selectable>
                  {label}: {value}
                </Text>
              ))}
            </View>
          ))}
        </>
      ) : null}
    </View>
  );
}
