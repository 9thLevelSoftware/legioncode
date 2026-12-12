import { runWithCleanup } from "../../lib/runWithCleanup";
import { WorkflowCardCliSourceReturn } from "./WorkflowCardCliSourceReturn";
import { useAtomValue } from "@effect/atom-react";
import { workflowBoardErrorMessage } from "@legioncode/client-runtime/workflow-board";
import {
  CommandId,
  type EnvironmentId,
  type WorkflowCardDetail,
  type WorkflowBoardCliTitleSourceRevisionProposal,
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

type Props = {
  readonly available: boolean;
  readonly sourceReturnAvailable?: boolean;
  readonly card: WorkflowCardDetail;
  readonly environmentId: EnvironmentId;
};
export function WorkflowCardCliTitleSourceReview(props: Props) {
  return props.available ? (
    <SourceReview
      key={JSON.stringify([
        props.environmentId,
        props.card.cardId,
        props.card.revision,
        props.card.spec.specDigest,
      ])}
      {...props}
    />
  ) : null;
}
function SourceReview({ card, environmentId, sourceReturnAvailable }: Props) {
  const gt = useGT();
  const messages = useMessages();
  const canRead = useAtomValue(workflowBoard.readPermissionAtom(environmentId));
  const canPropose = useAtomValue(
    workflowBoard.proposeCliTitleSourceRevision.permissionAtom(environmentId),
  );
  const canReview = useAtomValue(
    workflowBoard.reviewCliTitleSourceRevision.permissionAtom(environmentId),
  );
  const propose = useAtomCommand(workflowBoard.proposeCliTitleSourceRevision, {
    label: "workflow board propose CLI title source revision",
    reportFailure: false,
  });
  const review = useAtomCommand(workflowBoard.reviewCliTitleSourceRevision, {
    label: "workflow board review CLI title source revision",
    reportFailure: false,
  });
  const [opened, setOpened] = useState(false);
  const [proposal, setProposal] = useState<WorkflowBoardCliTitleSourceRevisionProposal | null>(
    null,
  );
  const [reason, setReason] = useState("");
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [settled, setSettled] = useState(false);
  const flight = useRef(false);
  const proposalId = useRef(CommandId.make(uuidv4()));
  const attempt = useRef<{ key: string; id: CommandId } | null>(null);
  const scope = { environmentId, input: { projectId: card.projectId, cardId: card.cardId } };
  const titles = useEnvironmentQuery(
    opened && canRead ? workflowBoard.cliTitleReconciliationHistory(scope) : null,
  );
  const history = useEnvironmentQuery(
    opened && canRead ? workflowBoard.cliTitleSourceReviewHistory(scope) : null,
  );
  const title = titles.data?.receipts[0];
  const exactTitle =
    title &&
    title.subject.projectId === card.projectId &&
    title.subject.cardId === card.cardId &&
    title.revision === card.revision &&
    title.specDigest === card.spec.specDigest &&
    card.stage === "spec" &&
    card.specApprovalStatus !== "valid";
  const alreadyAccepted =
    history.data?.receipts.some(
      (row) =>
        row.input.decision === "accept" &&
        row.input.proposal.proof.receipt.commandId === title?.commandId &&
        row.input.proposal.proof.receipt.subject.projectId === card.projectId &&
        row.input.proposal.proof.receipt.subject.cardId === card.cardId,
    ) ?? false;
  const historyReady = history.data !== null && !history.isPending && !history.error;
  const exact =
    proposal &&
    exactTitle &&
    proposal.proof.receipt.commandId === title.commandId &&
    proposal.proof.receipt.revision === card.revision &&
    proposal.proof.receipt.specDigest === card.spec.specDigest &&
    proposal.proof.cardRevision === card.revision &&
    proposal.proof.specDigest === card.spec.specDigest &&
    proposal.proof.receipt.subject.projectId === card.projectId &&
    proposal.proof.receipt.subject.cardId === card.cardId;
  const ready =
    canRead &&
    canReview &&
    exact &&
    !titles.isPending &&
    !titles.error &&
    proposal?.proof.status === "proven" &&
    !pending &&
    !settled &&
    !alreadyAccepted &&
    historyReady &&
    reason.trim().length > 0;
  async function perform(decision?: "accept" | "reject") {
    if (flight.current || !canRead || !exactTitle || settled || alreadyAccepted || !historyReady)
      return;
    if (
      decision
        ? !ready ||
          (decision === "accept" &&
            (proposal?.proof.status !== "proven" || proposal.proof.blockers.length > 0))
        : !canPropose || titles.isPending || !!titles.error
    )
      return;
    flight.current = true;
    setPending(true);
    setError(null);
    return runWithCleanup(
      async () => {
        if (!decision) {
          if (proposal?.proof.status === "blocked") proposalId.current = CommandId.make(uuidv4());
          const result = await propose({
            environmentId,
            input: {
              proposalId: proposalId.current,
              subject: {
                projectId: card.projectId,
                cardId: card.cardId,
                reconciliationCommandId: title.commandId,
              },
            },
          });
          if (result._tag === "Success") setProposal(result.value);
          else
            setError(
              workflowBoardErrorMessage(Cause.squash(result.cause), messages) ??
                gt("Could not review the CLI title source."),
            );
        } else if (proposal) {
          const key = JSON.stringify([proposal, decision, reason.trim()]);
          if (attempt.current?.key !== key) attempt.current = { key, id: CommandId.make(uuidv4()) };
          const result = await review({
            environmentId,
            input: { commandId: attempt.current.id, proposal, decision, reason: reason.trim() },
          });
          if (result._tag === "Success") {
            setSettled(true);
            history.refresh();
          } else
            setError(
              workflowBoardErrorMessage(Cause.squash(result.cause), messages) ??
                gt("Could not review the CLI title source."),
            );
        }
      },
      () => {
        flight.current = false;
        setPending(false);
      },
    );
  }
  if (!canRead) return null;
  return (
    <View className="gap-3 p-4">
      <Button
        size="compact"
        tone="secondary"
        label={gt("CLI title source review")}
        disabled={pending}
        onPress={() => {
          if (opened) {
            history.refresh();
            titles.refresh();
          } else setOpened(true);
        }}
      />
      {opened ? (
        <>
          <Text textRole="caption">
            <T>Source review does not approve the Spec. Fresh Spec approval is still required.</T>
          </Text>
          {titles.error ? <Notice tone="danger" message={titles.error} /> : null}
          {history.error ? <Notice tone="danger" message={history.error} /> : null}
          {exactTitle && canPropose && !settled && !alreadyAccepted && historyReady ? (
            <Button
              size="compact"
              label={gt("Capture source comparison")}
              disabled={pending || titles.isPending || !!titles.error}
              onPress={() => void perform()}
            />
          ) : null}
          {exact && !settled && !alreadyAccepted ? (
            <>
              <Text selectable>
                {proposal.proof.originalCapture.sourceDigest} →{" "}
                {proposal.proof.currentCapture.sourceDigest}
              </Text>
              <Text selectable>
                {proposal.proof.originalSpecDigest} →{" "}
                {proposal.proof.reconstructedSpecDigest ?? gt("Unavailable")}
              </Text>
              <Text selectable>{proposal.proof.proofDigest}</Text>
              <Text>{proposal.proof.status}</Text>
              {proposal.proof.blockers.map((row) => (
                <Text selectable key={JSON.stringify(row)}>
                  {row.field} · {row.code} · {row.message}
                </Text>
              ))}
              {proposal.proof.status === "proven" ? (
                <>
                  <AppTextInput
                    accessibilityLabel={gt("Source review reason")}
                    value={reason}
                    onChangeText={setReason}
                    editable={canReview && !pending}
                  />
                  <Button
                    size="compact"
                    label={gt("Accept source revision")}
                    disabled={
                      !ready ||
                      proposal.proof.status !== "proven" ||
                      proposal.proof.blockers.length > 0
                    }
                    onPress={() => void perform("accept")}
                  />
                  <Button
                    size="compact"
                    tone="secondary"
                    label={gt("Reject source revision")}
                    disabled={!ready}
                    onPress={() => void perform("reject")}
                  />
                </>
              ) : (
                <Button
                  size="compact"
                  tone="secondary"
                  label={gt("Cancel")}
                  disabled={pending}
                  onPress={() => {
                    proposalId.current = CommandId.make(uuidv4());
                    setProposal(null);
                    setReason("");
                    setError(null);
                  }}
                />
              )}
            </>
          ) : null}
          {settled ? (
            <Text>
              <T>Source review recorded. Fresh Spec approval is still required.</T>
            </Text>
          ) : null}
          {history.data?.receipts
            .filter(
              (row) =>
                row.input.proposal.proof.receipt.subject.projectId === card.projectId &&
                row.input.proposal.proof.receipt.subject.cardId === card.cardId,
            )
            .map((row) => (
              <View key={row.receiptDigest} className="gap-1">
                <Text selectable>
                  {row.input.decision === "accept" ? gt("Accepted") : gt("Rejected")} ·{" "}
                  {row.input.reason}
                </Text>
                <Text selectable>
                  {row.reviewedBy} · {row.reviewedAt}
                </Text>
                <Text selectable>
                  {row.input.proposal.proof.originalCapture.sourceDigest} →{" "}
                  {row.input.proposal.proof.currentCapture.sourceDigest}
                </Text>
                <Text selectable>{row.receiptDigest}</Text>
                {row.input.proposal.proof.blockers.map((blocker) => (
                  <Text selectable key={JSON.stringify(blocker)}>
                    {blocker.field} · {blocker.code} · {blocker.message}
                  </Text>
                ))}
              </View>
            ))}
          {sourceReturnAvailable
            ? history.data?.receipts
                .filter(
                  (row) =>
                    row.input.decision === "accept" &&
                    row.sourceRevision !== null &&
                    row.input.proposal.proof.receipt.subject.projectId === card.projectId &&
                    row.input.proposal.proof.receipt.subject.cardId === card.cardId,
                )
                .slice(0, 1)
                .map((row) => (
                  <WorkflowCardCliSourceReturn
                    key={JSON.stringify([
                      environmentId,
                      card.cardId,
                      card.revision,
                      card.spec.specDigest,
                      row.input.commandId,
                    ])}
                    card={card}
                    environmentId={environmentId}
                    acceptedReview={row}
                  />
                ))
            : null}
          {history.data?.truncated ? (
            <Text>
              <T>Showing the most recent source reviews.</T>
            </Text>
          ) : null}
        </>
      ) : null}
      {error ? <Notice tone="danger" message={error} /> : null}
    </View>
  );
}
