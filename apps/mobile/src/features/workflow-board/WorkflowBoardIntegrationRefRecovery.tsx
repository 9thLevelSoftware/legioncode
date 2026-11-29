import { WorkflowBoardIntegrationRefHistory } from "./WorkflowBoardIntegrationRefHistory";
import { useAtomValue } from "@effect/atom-react";
import type { EnvironmentId, ProjectId } from "@legioncode/contracts";
import { T, useGT } from "gt-react-native";
import { useState } from "react";
import { View } from "react-native";
import { AppText as Text } from "../../components/ui/AppText";
import { Button } from "../../components/ui/Button";
import { Notice } from "../../components/ui/Notice";
import { useEnvironmentQuery } from "../../state/query";
import { workflowBoard } from "../../state/workflowBoard";
import { WorkflowBoardIntegrationRefReceiptDetails } from "./WorkflowBoardIntegrationRefReceiptDetails";

export function WorkflowBoardIntegrationRefRecovery(props: {
  readonly environmentId: EnvironmentId;
  readonly projectId: ProjectId;
}) {
  const gt = useGT();
  const canRead = useAtomValue(workflowBoard.integrationRefReadPermissionAtom(props.environmentId));
  const [opened, setOpened] = useState(false);
  const query = useEnvironmentQuery(
    opened && canRead
      ? workflowBoard.integrationRefRecovery({
          environmentId: props.environmentId,
          input: { projectId: props.projectId },
        })
      : null,
  );
  const journal = canRead && query.failure === null ? query.data : null;
  return (
    <View className="gap-2">
      <Text textRole="label">
        <T>Integration ref recovery journal</T>
      </Text>
      <Text textRole="footnote">
        <T>
          Original unresolved claims remain visible independently of the current candidate.
          Reconcile claims on web or desktop.
        </T>
      </Text>
      {!canRead ? (
        <Text textRole="footnote">
          <T>You do not have permission to inspect the integration ref.</T>
        </Text>
      ) : (
        <Button
          label={opened ? gt("Refresh recovery journal") : gt("Inspect recovery journal")}
          tone="secondary"
          size="compact"
          disabled={query.isPending}
          onPress={() => {
            if (opened) query.refresh();
            else setOpened(true);
          }}
        />
      )}
      {opened && canRead && query.error ? <Notice tone="danger" message={query.error} /> : null}
      {canRead && query.isPending ? (
        <Text textRole="footnote">
          <T>Loading recovery journal…</T>
        </Text>
      ) : null}
      {journal ? (
        <>
          {journal.unresolved.map((receipt) => (
            <WorkflowBoardIntegrationRefReceiptDetails key={receipt.claimId} receipt={receipt} />
          ))}
          {journal.unresolved.length === 0 ? (
            <Text textRole="footnote">
              <T>No unresolved integration ref claims.</T>
            </Text>
          ) : null}
          {(journal.recentlyReconciled?.length ?? 0) > 0 ? (
            <View className="gap-2">
              <Text textRole="label">
                <T>Recently reconciled claims</T>
              </Text>
              {journal.recentlyReconciled?.map((receipt) => (
                <WorkflowBoardIntegrationRefReceiptDetails
                  key={receipt.claimId}
                  receipt={receipt}
                />
              ))}
            </View>
          ) : null}
          {journal.integrationRefHistory ? (
            <WorkflowBoardIntegrationRefHistory history={journal.integrationRefHistory} />
          ) : null}
          {journal.truncated ? (
            <Notice tone="default" message={gt("Additional unresolved claims are not shown.")} />
          ) : null}
        </>
      ) : null}
    </View>
  );
}
