import type { ProductIntegrationRefHistory } from "@legioncode/contracts";
import { T, useGT } from "gt-react-native";
import { useState } from "react";
import { View } from "react-native";
import { AppText as Text } from "../../components/ui/AppText";
import { Button } from "../../components/ui/Button";
import {
  integrationRefPhaseLabel,
  WorkflowBoardIntegrationRefReceiptDetails,
} from "./WorkflowBoardIntegrationRefReceiptDetails";

export function WorkflowBoardIntegrationRefHistory({
  history,
}: {
  readonly history: ProductIntegrationRefHistory;
}) {
  const gt = useGT();
  const [expanded, setExpanded] = useState(false);
  return (
    <View className="gap-2">
      <Text textRole="label">
        <T>Restored integration ref history</T>
      </Text>
      <Text textRole="footnote">
        <T>Read-only records from the original environment.</T>
      </Text>
      <Text textRole="footnote">
        <T>
          Historical records only. Restoring this history does not authorize ref writes or
          reconciliation.
        </T>
      </Text>
      <Button
        label={expanded ? gt("Hide restored history") : gt("Show restored history")}
        size="compact"
        tone="secondary"
        onPress={() => setExpanded(!expanded)}
      />
      {expanded ? (
        <>
          <Text textRole="caption" selectable>
            {history.schemaVersion} · {history.observationBoundary} · {history.digest}
          </Text>
          {history.receipts.map((receipt) => (
            <View key={receipt.receiptDigest} className="gap-1">
              <Text textRole="caption">
                <T>Original project identity</T>
              </Text>
              <Text textRole="caption" selectable>
                {receipt.sourceProjectId}
              </Text>
              <WorkflowBoardIntegrationRefReceiptDetails receipt={receipt} />
              {receipt.noteDigest ? (
                <>
                  <Text textRole="caption">
                    <T>Archived note digest</T>
                  </Text>
                  <Text textRole="caption" selectable>
                    {receipt.noteDigest}
                  </Text>
                </>
              ) : null}
            </View>
          ))}
          {history.reconciliations.map((proof) => (
            <View key={proof.reconciliationDigest} className="gap-1">
              <Text textRole="label">
                <T>Independent reconciliation facts</T>
              </Text>
              <Text textRole="caption" selectable>
                {proof.sourceProjectId} · {proof.claimId} · {proof.reconciliationDigest}
              </Text>
              <Text textRole="caption">
                <T>Prior claim phase</T>
              </Text>
              <Text textRole="caption">{integrationRefPhaseLabel(proof.priorPhase, gt)}</Text>
              <Text textRole="caption">
                <T>Prior receipt digest</T>
              </Text>
              <Text textRole="caption" selectable>
                {proof.priorReceiptDigest}
              </Text>
              <Text textRole="caption">
                <T>Settled receipt digest</T>
              </Text>
              <Text textRole="caption" selectable>
                {proof.receiptDigest}
              </Text>
              <Text textRole="caption">
                <T>Observed ref commit</T>
              </Text>
              <Text textRole="caption" selectable>
                {proof.observedCommit}
              </Text>
              <Text textRole="caption">
                <T>Observed by</T>
              </Text>
              <Text textRole="caption" selectable>
                {proof.observedBy}
              </Text>
              <Text textRole="caption">
                <T>Observed at</T>
              </Text>
              <Text textRole="caption" selectable>
                {proof.observedAt} · {proof.noteDigest}
              </Text>
            </View>
          ))}
        </>
      ) : null}
    </View>
  );
}
