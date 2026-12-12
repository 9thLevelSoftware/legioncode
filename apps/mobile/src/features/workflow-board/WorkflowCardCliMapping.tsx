import { runWithCleanup } from "../../lib/runWithCleanup";
import { useAtomValue } from "@effect/atom-react";
import {
  buildWorkflowBoardCliMappingConfirmation,
  workflowBoardErrorMessage,
} from "@legioncode/client-runtime/workflow-board";
import type { EnvironmentId, WorkflowCardDetail } from "@legioncode/contracts";
import * as Cause from "effect/Cause";
import { useGT, useMessages, T, Var } from "gt-react-native";
import { useRef, useState } from "react";
import { View } from "react-native";

import { AppText as Text } from "../../components/ui/AppText";
import { Button } from "../../components/ui/Button";
import { ListSection } from "../../components/ui/ListSection";
import { Notice } from "../../components/ui/Notice";
import { uuidv4 } from "../../lib/uuid";
import { useAtomCommand } from "../../state/use-atom-command";
import { workflowBoard } from "../../state/workflowBoard";

export function WorkflowCardCliMapping({
  card,
  environmentId,
  phase,
}: {
  readonly card: WorkflowCardDetail;
  readonly environmentId: EnvironmentId;
  readonly phase: "spec" | "plan";
}) {
  const gt = useGT();
  const messages = useMessages();
  const permittedSpec = useAtomValue(
    workflowBoard.confirmCliSpecMapping.permissionAtom(environmentId),
  );
  const permittedPlan = useAtomValue(
    workflowBoard.confirmCliPlanMapping.permissionAtom(environmentId),
  );
  const confirmSpec = useAtomCommand(workflowBoard.confirmCliSpecMapping, {
    label: "workflow board confirm CLI Spec mapping",
    reportFailure: false,
  });
  const confirmPlan = useAtomCommand(workflowBoard.confirmCliPlanMapping, {
    label: "workflow board confirm CLI Plan mapping",
    reportFailure: false,
  });
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [completedKey, setCompletedKey] = useState<string | null>(null);
  const attempt = useRef<{ key: string; receiptId: string } | null>(null);
  const inFlight = useRef(false);
  const review = card.cliAdoptionReview;
  if (!review) return null;
  const mapping = review[phase];
  const key = JSON.stringify([
    card.revision,
    phase,
    mapping.manifestDigest,
    mapping.subjectDigest,
    mapping.predecessorReceiptId,
    mapping.approvedSpecReceiptId,
  ]);
  const completed = completedKey === key;
  const permitted = phase === "spec" ? permittedSpec : permittedPlan;
  const canConfirm =
    permitted && mapping.status === "confirmable" && card.stage === phase && !completed;
  const confirm = async () => {
    if (!canConfirm || inFlight.current) return;
    const receiptId = attempt.current?.key === key ? attempt.current.receiptId : uuidv4();
    const request = buildWorkflowBoardCliMappingConfirmation(card, phase, receiptId);
    if (!request) return;
    attempt.current = { key, receiptId };
    inFlight.current = true;
    setPending(true);
    setError(null);
    return runWithCleanup(
      async () => {
        const result =
          request.phase === "spec"
            ? await confirmSpec({ environmentId, input: request.input })
            : await confirmPlan({ environmentId, input: request.input });
        if (result._tag === "Failure") {
          setError(
            workflowBoardErrorMessage(Cause.squash(result.cause), messages) ??
              gt("Could not confirm the CLI source mapping."),
          );
        } else {
          setCompletedKey(key);
        }
      },
      () => {
        inFlight.current = false;
        setPending(false);
      },
    );
  };
  return (
    <ListSection title={phase === "spec" ? gt("CLI Spec mapping") : gt("CLI Plan mapping")}>
      <View className="gap-2 p-4">
        <Text textRole="caption">
          {mapping.status === "approved" ? (
            <T>Native approval recorded.</T>
          ) : mapping.status === "confirmed" || completed ? (
            <T>Mapping confirmed. Review the native approval separately.</T>
          ) : mapping.status === "confirmable" ? (
            <T>Review the saved draft against the captured source before confirming.</T>
          ) : mapping.status === "blocked" ? (
            <T>Source mapping needs attention.</T>
          ) : (
            <T>Source mapping is pending.</T>
          )}
        </Text>
        {mapping.blocker ? <Text textRole="caption">{mapping.blocker}</Text> : null}
        <Text textRole="footnote" selectable>
          <T>
            Captured source <Var>{review.sourceDigest}</Var>
          </T>
        </Text>
        {mapping.currentReceiptId ? (
          <Text textRole="footnote" selectable>
            <T>
              Mapping receipt <Var>{mapping.currentReceiptId}</Var>
            </T>
          </Text>
        ) : null}
        {error ? <Notice tone="danger" message={error} /> : null}
        {canConfirm ? (
          <Button
            size="compact"
            tone="secondary"
            disabled={pending}
            label={phase === "spec" ? gt("Confirm Spec mapping") : gt("Confirm Plan mapping")}
            onPress={() => void confirm()}
          />
        ) : null}
      </View>
    </ListSection>
  );
}
