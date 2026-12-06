import { useAtomValue } from "@effect/atom-react";
import type {
  EnvironmentId,
  ExecutionObjectiveCommandInput,
  ExecutionObjectiveProjection,
  ProjectId,
  WorkflowBoardCardSummary,
} from "@legioncode/contracts";
import * as Cause from "effect/Cause";
import { T, useGT } from "gt-react-native";
import { useState } from "react";
import { View } from "react-native";

import { AppText as Text } from "../../components/ui/AppText";
import { Button } from "../../components/ui/Button";
import { ListSection } from "../../components/ui/ListSection";
import { Notice } from "../../components/ui/Notice";
import { useEnvironmentQuery } from "../../state/query";
import { useAtomCommand } from "../../state/use-atom-command";
import { workflowBoard } from "../../state/workflowBoard";
import { WorkflowBoardObjectiveReleaseChecks } from "./WorkflowBoardObjectiveReleaseChecks";

function objectiveStatus(
  status: ExecutionObjectiveProjection["status"],
  gt: ReturnType<typeof useGT>,
) {
  switch (status) {
    case "running":
      return gt("Running");
    case "paused":
      return gt("Paused");
    case "blocked":
      return gt("Blocked");
    case "cancelled":
      return gt("Cancelled");
    case "executionComplete":
      return gt("Execution complete");
  }
}

export function WorkflowBoardObjectiveSummary({
  environmentId,
  projectId,
  cards,
  releaseChecksAvailable,
}: {
  readonly environmentId: EnvironmentId;
  readonly projectId: ProjectId;
  readonly cards: ReadonlyArray<WorkflowBoardCardSummary>;
  readonly releaseChecksAvailable: boolean;
}) {
  const gt = useGT();
  const [expanded, setExpanded] = useState(false);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const canOperate = useAtomValue(
    workflowBoard.applyExecutionObjectiveCommand.permissionAtom(environmentId),
  );
  const apply = useAtomCommand(workflowBoard.applyExecutionObjectiveCommand, {
    label: "workflow board execution objective command",
    reportFailure: false,
  });
  const query = useEnvironmentQuery(
    expanded ? workflowBoard.executionObjective({ environmentId, input: { projectId } }) : null,
  );
  const objective = query.data;
  const displayedError = error ?? query.error;
  const cardTitle = (cardId: string) =>
    cards.find((card) => card.cardId === cardId)?.title ?? cardId;

  const applyAction = async (action: ExecutionObjectiveCommandInput["action"]) => {
    setPending(true);
    setError(null);
    const result = await apply({
      environmentId,
      input: {
        projectId,
        action,
      },
    });
    setPending(false);
    if (result._tag === "Failure") {
      const cause = Cause.squash(result.cause);
      setError(
        cause instanceof Error ? cause.message : gt("Could not update the execution objective."),
      );
    }
  };

  return (
    <ListSection title={gt("Execution objective")}>
      <View className="gap-2 p-4">
        <Button
          label={expanded ? gt("Hide objective") : gt("Inspect objective")}
          size="compact"
          tone="secondary"
          onPress={() => setExpanded(!expanded)}
        />
        {expanded ? (
          <>
            {displayedError ? <Notice tone="danger" message={displayedError} /> : null}
            {objective ? (
              <>
                <Text textRole="label">{objectiveStatus(objective.status, gt)}</Text>
                {objective.blocker ? <Text textRole="footnote">{objective.blocker}</Text> : null}
                {objective.waitForChangeAcceptance ? (
                  <View className="gap-0.5">
                    <Text textRole="label">
                      <T>Change acceptance</T>
                    </Text>
                    {objective.acceptedChanges?.length ? (
                      objective.acceptedChanges.map((change) => (
                        <View key={change.cardId} className="gap-0.5">
                          <Text textRole="footnote">{cardTitle(change.cardId)}</Text>
                          <Text textRole="footnote" selectable>
                            {change.receiptId} · {change.snapshotDigest}
                          </Text>
                        </View>
                      ))
                    ) : (
                      <Text textRole="footnote">
                        <T>Accept each selected change in Ship, then resume continuation.</T>
                      </Text>
                    )}
                  </View>
                ) : null}
                {objective.releaseIntegration ? (
                  <View className="gap-0.5">
                    <Text textRole="label">
                      <T>Release Git inclusion</T>
                    </Text>
                    <Text textRole="footnote">
                      {objective.releaseIntegration.phase === "recorded" ? (
                        <T>Git inclusion recorded</T>
                      ) : (
                        <T>Git inclusion pending</T>
                      )}
                    </Text>
                    <Text textRole="footnote" selectable>
                      {objective.releaseIntegration.candidateId} ·{" "}
                      {objective.releaseIntegration.sourceIdentity}
                    </Text>
                    {objective.releaseIntegration.observationId ? (
                      <Text textRole="footnote" selectable>
                        {objective.releaseIntegration.observationId}
                      </Text>
                    ) : null}
                  </View>
                ) : null}
                {releaseChecksAvailable ? (
                  <WorkflowBoardObjectiveReleaseChecks
                    environmentId={environmentId}
                    projectId={projectId}
                    objective={objective}
                    canOperate={canOperate && !pending && query.isSuccess}
                    onBind={(action) => void applyAction(action)}
                  />
                ) : null}
                {objective.verification ? (
                  <View className="gap-0.5">
                    <Text textRole="label">
                      <T>Objective verification</T>
                    </Text>
                    <Text textRole="footnote">
                      {cardTitle(objective.verification.cardId)} · {objective.verification.checkId}
                    </Text>
                    <Text textRole="footnote" selectable>
                      {objective.verification.receiptId ?? gt("No completion receipt recorded")}
                    </Text>
                  </View>
                ) : null}
                {objective.review ? (
                  <View className="gap-0.5">
                    <Text textRole="label">
                      <T>Objective review</T>
                    </Text>
                    <Text textRole="footnote">{cardTitle(objective.review.cardId)}</Text>
                    <Text textRole="footnote" selectable>
                      {objective.review.reviewId ?? gt("No completion receipt recorded")}
                    </Text>
                  </View>
                ) : null}
                {[...(objective.completedReviews ?? []), ...(objective.pendingReviews ?? [])].map(
                  (review) => (
                    <View key={review.cardId} className="gap-0.5">
                      <Text textRole="label">
                        {review.reviewId ? <T>Recorded review</T> : <T>Upcoming review</T>}
                      </Text>
                      <Text textRole="footnote">{cardTitle(review.cardId)}</Text>
                      <Text textRole="footnote" selectable>
                        {review.approvalId}
                        {review.reviewId ? ` · ${review.reviewId}` : ""}
                      </Text>
                    </View>
                  ),
                )}
                {canOperate &&
                (objective.status === "running" ||
                  objective.status === "paused" ||
                  objective.status === "blocked") ? (
                  <Button
                    label={
                      objective.status === "running"
                        ? gt("Pause continuation")
                        : gt("Resume continuation")
                    }
                    size="compact"
                    tone="secondary"
                    disabled={pending || !query.isSuccess}
                    onPress={() =>
                      void applyAction({
                        type: "setStatus",
                        objectiveId: objective.objectiveId,
                        expectedRevision: objective.revision,
                        status: objective.status === "running" ? "paused" : "running",
                      })
                    }
                  />
                ) : null}
              </>
            ) : query.isSuccess ? (
              <Text textRole="footnote">
                <T>No execution objective has been recorded.</T>
              </Text>
            ) : query.isPending ? (
              <Text textRole="footnote">
                <T>Loading execution objective…</T>
              </Text>
            ) : null}
          </>
        ) : null}
      </View>
    </ListSection>
  );
}
