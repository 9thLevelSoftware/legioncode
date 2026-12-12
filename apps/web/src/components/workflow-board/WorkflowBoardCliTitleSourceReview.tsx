import { runWithCleanup } from "~/lib/runWithCleanup";
import { useAtomValue } from "@effect/atom-react";
import { workflowBoardErrorMessage } from "@legioncode/client-runtime/workflow-board";
import {
  CommandId,
  type EnvironmentId,
  type WorkflowBoardCliTitleReconciliationReceipt,
  type WorkflowBoardCliTitleSourceRevisionProposal,
  type WorkflowCardDetail,
} from "@legioncode/contracts";
import * as Cause from "effect/Cause";
import { T, useGT, useMessages } from "gt-react";
import { useId, useRef, useState } from "react";

import { randomUUID } from "../../lib/utils";
import { useEnvironmentQuery } from "../../state/query";
import { useAtomCommand } from "../../state/use-atom-command";
import { workflowBoard } from "../../state/workflowBoard";
import { Button } from "../ui/button";
import { Textarea } from "../ui/textarea";
import { WorkflowBoardCliOriginalSourceRestoration } from "./WorkflowBoardCliOriginalSourceRestoration";
import { WorkflowBoardCliSourceReturn } from "./WorkflowBoardCliSourceReturn";

export function WorkflowBoardCliTitleSourceReview({
  card,
  environmentId,
  receipts,
  historyOnly,
  sourceReturnAvailable,
  originalSourceRestorationAvailable,
}: {
  readonly card: WorkflowCardDetail;
  readonly environmentId: EnvironmentId;
  readonly receipts: ReadonlyArray<WorkflowBoardCliTitleReconciliationReceipt>;
  readonly historyOnly: boolean;
  readonly sourceReturnAvailable: boolean;
  readonly originalSourceRestorationAvailable?: boolean;
}) {
  const gt = useGT();
  const messages = useMessages();
  const reasonId = useId();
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
  const [open, setOpen] = useState(false);
  const [proposal, setProposal] = useState<WorkflowBoardCliTitleSourceRevisionProposal | null>(
    null,
  );
  const [reason, setReason] = useState("");
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [acceptedTitleCommand, setAcceptedTitleCommand] = useState<CommandId | null>(null);
  const inFlight = useRef(false);
  const proposalAttempt = useRef<{ readonly key: CommandId; readonly id: CommandId } | null>(null);
  const reviewAttempt = useRef<{ readonly key: string; readonly id: CommandId } | null>(null);
  const scope = { environmentId, input: { projectId: card.projectId, cardId: card.cardId } };
  const history = useEnvironmentQuery(
    open ? workflowBoard.cliTitleSourceReviewHistory(scope) : null,
  );
  const currentTitle =
    !historyOnly &&
    card.stage === "spec" &&
    card.status !== "completed" &&
    card.specApproval?.status !== "valid" &&
    card.recoveryState?.workspaceGap === undefined
      ? receipts.find(
          (receipt) =>
            receipt.revision === card.revision && receipt.specDigest === card.spec.specDigest,
        )
      : undefined;
  const proof = proposal?.proof;
  const currentProof =
    currentTitle !== undefined &&
    proof?.receipt.commandId === currentTitle.commandId &&
    proof.receipt.subject.subjectDigest === currentTitle.subject.subjectDigest &&
    proof.cardRevision === card.revision &&
    proof.specDigest === card.spec.specDigest;
  const canDecide = canReview && currentProof && proof?.status === "proven";
  const reviews = (history.data?.receipts ?? []).filter(
    ({ input }) =>
      input.proposal.proof.receipt.subject.projectId === card.projectId &&
      input.proposal.proof.receipt.subject.cardId === card.cardId,
  );
  const acceptedReview = reviews.find((item) => item.sourceRevision !== null);
  const currentSourceAccepted =
    currentTitle !== undefined &&
    (acceptedTitleCommand === currentTitle.commandId ||
      reviews.some(
        (item) =>
          item.sourceRevision !== null &&
          currentTitle.commandId === item.input.proposal.proof.receipt.commandId,
      ));
  const errorText = gt("Could not record the CLI source review.");

  async function prepareSourceReview() {
    if (
      !canPropose ||
      !currentTitle ||
      currentSourceAccepted ||
      !history.isSuccess ||
      inFlight.current
    )
      return;
    inFlight.current = true;
    setPending(true);
    setError(null);
    if (proposalAttempt.current?.key !== currentTitle.commandId) {
      proposalAttempt.current = { key: currentTitle.commandId, id: CommandId.make(randomUUID()) };
    }
    const proposalId = proposalAttempt.current.id;
    return runWithCleanup(
      async () => {
        const result = await propose({
          environmentId,
          input: {
            proposalId,
            subject: { ...scope.input, reconciliationCommandId: currentTitle.commandId },
          },
        });
        if (result._tag === "Success" && result.value.proposalId === proposalId) {
          setProposal(result.value);
          setReason("");
          proposalAttempt.current = null;
        } else {
          setError(
            result._tag === "Failure"
              ? (workflowBoardErrorMessage(Cause.squash(result.cause), messages) ?? errorText)
              : errorText,
          );
        }
      },
      () => {
        inFlight.current = false;
        setPending(false);
      },
    );
  }

  async function recordSourceReview(decision: "accept" | "reject") {
    const explanation = reason.trim();
    if (!canDecide || !proposal || inFlight.current || explanation === "") {
      return;
    }
    inFlight.current = true;
    setPending(true);
    setError(null);
    const key = JSON.stringify([proposal.proposalDigest, decision, explanation]);
    if (reviewAttempt.current?.key !== key) {
      reviewAttempt.current = { key, id: CommandId.make(randomUUID()) };
    }
    const commandId = reviewAttempt.current.id;
    return runWithCleanup(
      async () => {
        const result = await review({
          environmentId,
          input: { commandId, proposal, decision, reason: explanation },
        });
        if (
          result._tag === "Success" &&
          result.value.input.commandId === commandId &&
          result.value.input.proposal.proposalDigest === proposal.proposalDigest
        ) {
          if (result.value.sourceRevision !== null) {
            setAcceptedTitleCommand(proposal.proof.receipt.commandId);
          }
          setProposal(null);
          setReason("");
          history.refresh();
        } else {
          setError(
            result._tag === "Failure"
              ? (workflowBoardErrorMessage(Cause.squash(result.cause), messages) ?? errorText)
              : errorText,
          );
        }
      },
      () => {
        inFlight.current = false;
        setPending(false);
      },
    );
  }

  return (
    <details className="rounded border p-2" onToggle={(event) => setOpen(event.currentTarget.open)}>
      <summary className="cursor-pointer font-medium">
        <T>CLI source review</T>
      </summary>
      <div className="mt-2 grid gap-2">
        {!currentProof &&
        currentTitle &&
        canPropose &&
        !currentSourceAccepted &&
        history.isSuccess ? (
          <div>
            <Button
              type="button"
              size="xs"
              disabled={pending}
              onClick={() => void prepareSourceReview()}
            >
              <T>Prepare source review</T>
            </Button>
          </div>
        ) : null}
        {currentProof && proof ? (
          <>
            <p className="wrap-anywhere">
              {proof.receipt.subject.originalTitle} → {proof.receipt.subject.proposedTitle}
            </p>
            <p className="text-muted-foreground">
              {proof.status === "proven"
                ? gt("Only the selected CLI Spec title changed in the captured source.")
                : gt("The captured source has unresolved changes.")}
            </p>
            <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-3 gap-y-1">
              <dt>
                <T>Original source capture</T>
              </dt>
              <dd className="font-mono wrap-anywhere">{proof.originalCapture.sourceDigest}</dd>
              <dt>
                <T>Current source capture</T>
              </dt>
              <dd className="font-mono wrap-anywhere">{proof.currentCapture.sourceDigest}</dd>
            </dl>
            {proof.blockers.length > 0 ? (
              <ul className="list-disc ps-4">
                {proof.blockers.map(({ field, code, message }) => (
                  <li key={`${field}:${code}`}>{message}</li>
                ))}
              </ul>
            ) : null}
            {canDecide ? (
              <>
                <label htmlFor={reasonId} className="font-medium">
                  <T>Source review reason</T>
                </label>
                <Textarea
                  id={reasonId}
                  value={reason}
                  rows={2}
                  onChange={(event) => setReason(event.target.value)}
                />
              </>
            ) : null}
            <div className="flex flex-wrap gap-2">
              {canDecide ? (
                <>
                  <Button
                    type="button"
                    size="xs"
                    disabled={pending || reason.trim() === ""}
                    onClick={() => void recordSourceReview("accept")}
                  >
                    <T>Accept source revision</T>
                  </Button>
                  <Button
                    type="button"
                    size="xs"
                    variant="outline"
                    disabled={pending || reason.trim() === ""}
                    onClick={() => void recordSourceReview("reject")}
                  >
                    <T>Reject source revision</T>
                  </Button>
                </>
              ) : null}
              <Button
                type="button"
                size="xs"
                variant="ghost"
                disabled={pending}
                onClick={() => {
                  setProposal(null);
                  setReason("");
                  setError(null);
                }}
              >
                <T>Cancel</T>
              </Button>
            </div>
          </>
        ) : null}
        {currentSourceAccepted ? (
          <p role="status">
            <T>Source review recorded. Review and approve the current Spec to continue.</T>
          </p>
        ) : null}
        {error ? (
          <p role="alert" className="text-destructive">
            {error}
          </p>
        ) : null}
        {history.error ? <p role="status">{history.error}</p> : null}
        {reviews.length > 0 ? (
          <ul className="grid gap-2">
            {reviews.map((item) => (
              <li key={item.input.commandId} className="rounded border p-2">
                <p className="font-medium">
                  {item.input.decision === "accept"
                    ? gt("Source revision accepted")
                    : gt("Source revision rejected")}
                </p>
                <p className="wrap-anywhere">{item.input.reason}</p>
                <p className="text-muted-foreground wrap-anywhere">
                  {item.reviewedBy} · <time dateTime={item.reviewedAt}>{item.reviewedAt}</time>
                </p>
              </li>
            ))}
          </ul>
        ) : history.isSuccess ? (
          <p>
            <T>No source reviews recorded.</T>
          </p>
        ) : null}
        {history.data?.truncated ? (
          <p>
            <T>Showing the most recent source reviews.</T>
          </p>
        ) : null}
        {open && originalSourceRestorationAvailable && acceptedReview ? (
          <WorkflowBoardCliOriginalSourceRestoration
            card={card}
            environmentId={environmentId}
            historyOnly={historyOnly}
            acceptedReview={acceptedReview}
          />
        ) : null}
        {open && sourceReturnAvailable && acceptedReview ? (
          <WorkflowBoardCliSourceReturn
            originalSourceRestorationAvailable={originalSourceRestorationAvailable === true}
            card={card}
            environmentId={environmentId}
            historyOnly={historyOnly}
            acceptedReview={acceptedReview}
          />
        ) : null}
      </div>
    </details>
  );
}
