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

export function WorkflowBoardIntegrationRefInspection(props: {
  readonly environmentId: EnvironmentId;
  readonly projectId: ProjectId;
  readonly candidateId: string;
}) {
  const gt = useGT();
  const canRead = useAtomValue(workflowBoard.integrationRefReadPermissionAtom(props.environmentId));
  const [inspected, setInspected] = useState(false);
  const query = useEnvironmentQuery(
    inspected && canRead
      ? workflowBoard.previewIntegrationRef({
          environmentId: props.environmentId,
          input: { projectId: props.projectId, candidateId: props.candidateId },
        })
      : null,
  );
  const preview = canRead && query.failure === null ? query.data : null;
  const receipt = preview?.currentClaim ?? preview?.latestReceipt;
  return (
    <View className="gap-2">
      <Text textRole="label">
        <T>Native integration ref</T>
      </Text>
      <Text textRole="footnote">
        <T>
          Inspect the environment-owned Git ref. Ref advancement is available on web and desktop.
        </T>
      </Text>
      {!canRead ? (
        <Text textRole="footnote">
          <T>You do not have permission to inspect the integration ref.</T>
        </Text>
      ) : (
        <Button
          label={inspected ? gt("Refresh integration ref") : gt("Inspect integration ref")}
          tone="secondary"
          size="compact"
          disabled={query.isPending}
          onPress={() => {
            if (inspected) query.refresh();
            else setInspected(true);
          }}
        />
      )}
      {canRead && inspected && query.error ? <Notice tone="danger" message={query.error} /> : null}
      {canRead && query.isPending ? (
        <Text textRole="footnote">
          <T>Loading integration ref…</T>
        </Text>
      ) : null}
      {preview?.targetState === "diverged" ? (
        <Notice
          tone="default"
          message={gt(
            "The integration ref diverged from this candidate. Combine and verify the source on web or desktop before another advancement.",
          )}
        />
      ) : preview?.targetState === "unknown" ? (
        <Text textRole="footnote">
          <T>
            Integration ref state is unknown. Inspect the recovery journal before another action.
          </T>
        </Text>
      ) : null}
      {preview ? (
        <>
          <Text textRole="caption">
            <T>Target ref</T>
          </Text>
          <Text textRole="footnote" selectable>
            {preview.subject.targetRef}
          </Text>
          <Text textRole="caption">
            <T>Current ref commit</T>
          </Text>
          <Text textRole="footnote" selectable>
            {preview.subject.expectedOldCommit ?? gt("Ref does not exist")}
          </Text>
          <Text textRole="caption">
            <T>Desired commit</T>
          </Text>
          <Text textRole="footnote" selectable>
            {preview.subject.desiredCommit}
          </Text>
          {receipt ? (
            <WorkflowBoardIntegrationRefReceiptDetails receipt={receipt} />
          ) : (
            <Text textRole="footnote">
              <T>No integration ref receipt recorded.</T>
            </Text>
          )}
        </>
      ) : null}
    </View>
  );
}
