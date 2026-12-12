import { runWithCleanup } from "../../lib/runWithCleanup";
import { useAtomValue } from "@effect/atom-react";
import { workflowBoardErrorMessage } from "@legioncode/client-runtime/workflow-board";
import {
  CommandId,
  type EnvironmentId,
  type WorkflowCardDetail,
  type WorkflowBoardCliTitleSourceReviewReceipt,
  type WorkflowBoardCliSourceReturnReceipt,
} from "@legioncode/contracts";
import * as Cause from "effect/Cause";
import { T, useGT, useMessages } from "gt-react-native";
import { useRef, useState } from "react";
import { View } from "react-native";
import { AppText as Text, AppTextInput } from "../../components/ui/AppText";
import { Button } from "../../components/ui/Button";
import { Notice } from "../../components/ui/Notice";
import { uuidv4 } from "../../lib/uuid";
import { useEnvironmentQuery } from "../../state/query";
import { useAtomCommand } from "../../state/use-atom-command";
import { workflowBoard } from "../../state/workflowBoard";

export function WorkflowCardCliSourceReturn({
  card,
  environmentId,
  acceptedReview,
}: {
  readonly card: WorkflowCardDetail;
  readonly environmentId: EnvironmentId;
  readonly acceptedReview: WorkflowBoardCliTitleSourceReviewReceipt;
}) {
  const gt = useGT();
  const messages = useMessages();
  const canRead = useAtomValue(workflowBoard.readPermissionAtom(environmentId));
  const canReturn = useAtomValue(
    workflowBoard.returnCliSourceForRevision.permissionAtom(environmentId),
  );
  const execute = useAtomCommand(workflowBoard.returnCliSourceForRevision, {
    label: "workflow board return reviewed CLI source",
    reportFailure: false,
  });
  const [previewOpened, setPreviewOpened] = useState(false);
  const [historyOpened, setHistoryOpened] = useState(false);
  const [reason, setReason] = useState("");
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [receipt, setReceipt] = useState<WorkflowBoardCliSourceReturnReceipt | null>(null);
  const flight = useRef(false);
  const attempt = useRef<{ key: string; id: CommandId } | null>(null);
  const scope = { environmentId, input: { projectId: card.projectId, cardId: card.cardId } };
  const eligible =
    acceptedReview.input.decision === "accept" &&
    acceptedReview.sourceRevision !== null &&
    acceptedReview.input.proposal.proof.receipt.subject.projectId === card.projectId &&
    acceptedReview.input.proposal.proof.receipt.subject.cardId === card.cardId &&
    ["plan", "execute", "ship"].includes(card.stage) &&
    card.status !== "completed";
  const preview = useEnvironmentQuery(
    previewOpened && canRead && eligible && !receipt
      ? workflowBoard.previewCliSourceReturn(scope)
      : null,
  );
  const history = useEnvironmentQuery(
    historyOpened && canRead ? workflowBoard.cliSourceReturnHistory(scope) : null,
  );
  const subject = preview.data;
  const capture = acceptedReview.input.proposal.proof.currentCapture;
  const exact =
    subject &&
    subject.projectId === card.projectId &&
    subject.cardId === card.cardId &&
    subject.expectedRevision === card.revision &&
    subject.expectedSpecDigest === card.spec.specDigest &&
    subject.nativeTitle === card.title &&
    subject.genesisReviewCommandId === acceptedReview.input.commandId &&
    subject.sourceCapture.captureVersion === capture.captureVersion &&
    subject.sourceCapture.sourceDigest === capture.sourceDigest &&
    subject.sourceCapture.manifestDigest === capture.manifestDigest &&
    subject.sourceCapture.fileCount === capture.fileCount &&
    subject.sourceCapture.omittedFileCount === capture.omittedFileCount;
  const ready =
    eligible &&
    canRead &&
    canReturn &&
    exact &&
    preview.successResult !== null &&
    !preview.isPending &&
    !preview.error &&
    !pending &&
    !receipt &&
    reason.trim().length > 0;
  async function submit() {
    if (!ready || !subject || flight.current) return;
    flight.current = true;
    setPending(true);
    setError(null);
    const key = JSON.stringify([subject, reason.trim()]);
    if (attempt.current?.key !== key) attempt.current = { key, id: CommandId.make(uuidv4()) };
    const currentAttempt = attempt.current;
    return runWithCleanup(
      async () => {
        const result = await execute({
          environmentId,
          input: { commandId: currentAttempt.id, subject, reason: reason.trim() },
        });
        if (result._tag === "Success") {
          setReceipt(result.value);
          if (historyOpened) history.refresh();
        } else
          setError(
            workflowBoardErrorMessage(Cause.squash(result.cause), messages) ??
              gt("Could not return the reviewed CLI source."),
          );
      },
      () => {
        flight.current = false;
        setPending(false);
      },
    );
  }
  if (!canRead) return null;
  const rows =
    history.data?.receipts.filter(
      (row) =>
        row.input.subject.projectId === card.projectId && row.input.subject.cardId === card.cardId,
    ) ?? [];
  return (
    <View className="gap-3">
      <Text textRole="label">
        <T>Return reviewed CLI source to Spec</T>
      </Text>
      <Text textRole="caption">
        <T>
          Reopen Spec with unchanged reviewed source. This does not approve the Spec or promote the
          Plan.
        </T>
      </Text>
      {eligible && !receipt ? (
        <Button
          size="compact"
          tone="secondary"
          label={gt("Preview source return")}
          disabled={pending || preview.isPending}
          onPress={() => {
            setError(null);
            if (previewOpened) preview.refresh();
            else setPreviewOpened(true);
          }}
        />
      ) : null}
      {preview.error ? <Notice tone="danger" message={preview.error} /> : null}
      {exact && eligible && !receipt ? (
        <>
          <Text selectable>
            {subject.projectId} · {subject.cardId} · {subject.expectedRevision} ·{" "}
            {subject.expectedSpecDigest}
          </Text>
          <Text selectable>{subject.nativeTitle}</Text>
          <Text selectable>{subject.genesisReviewCommandId}</Text>
          <Text selectable>
            {subject.expectedSourceEpoch.epochId} · {subject.expectedSourceEpoch.subjectDigest} ·{" "}
            {subject.expectedSourceEpoch.sourceDigest}
          </Text>
          <Text selectable>
            {subject.sourceCapture.sourceDigest} · {subject.sourceCapture.manifestDigest}
          </Text>
          <Text selectable>{subject.subjectDigest}</Text>
          <AppTextInput
            accessibilityLabel={gt("Source return reason")}
            value={reason}
            onChangeText={setReason}
            editable={canReturn && !pending}
          />
          <Button
            size="compact"
            label={gt("Return to Spec for revision")}
            disabled={!ready}
            onPress={() => void submit()}
          />
        </>
      ) : null}
      {error ? <Notice tone="danger" message={error} /> : null}
      {receipt ? (
        <>
          <Text>
            <T>Source return recorded. Fresh Spec review and approval are required.</T>
          </Text>
          <ReturnReceipt row={receipt} />
        </>
      ) : null}
      <Button
        size="compact"
        tone="secondary"
        label={gt("Source return history")}
        disabled={pending || history.isPending}
        onPress={() => {
          if (historyOpened) history.refresh();
          else setHistoryOpened(true);
        }}
      />
      {history.error ? <Notice tone="danger" message={history.error} /> : null}
      {rows.map((row) => (
        <ReturnReceipt key={row.receiptDigest} row={row} />
      ))}
      {history.data?.truncated ? (
        <Text>
          <T>Showing the most recent source returns.</T>
        </Text>
      ) : null}
    </View>
  );
}
function ReturnReceipt({ row }: { readonly row: WorkflowBoardCliSourceReturnReceipt }) {
  return (
    <View className="gap-1">
      <Text selectable>
        {row.returnedBy} · {row.returnedAt}
      </Text>
      <Text selectable>{row.input.reason}</Text>
      <Text selectable>
        {row.input.subject.projectId} · {row.input.subject.cardId} · {row.revision} ·{" "}
        {row.specDigest}
      </Text>
      <Text selectable>
        {row.input.subject.expectedSourceEpoch.epochId} → {row.sourceRevision.epochId}
      </Text>
      <Text selectable>
        {row.sourceRevision.subjectDigest} · {row.sourceRevision.sourceDigest}
      </Text>
      <Text selectable>
        {row.input.commandId} · {row.receiptDigest}
      </Text>
    </View>
  );
}
