import { runWithCleanup } from "~/lib/runWithCleanup";
import { useAtomValue } from "@effect/atom-react";
import { workflowBoardErrorMessage } from "@legioncode/client-runtime/workflow-board";
import {
  CommandId,
  type EnvironmentId,
  type WorkflowBoardCliTitleSourceReviewReceipt,
  type WorkflowBoardCliOriginalSourceRestorationReceipt,
  type WorkflowBoardCliSourceReturnReceipt,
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

export function WorkflowBoardCliSourceReturn({
  card,
  environmentId,
  historyOnly,
  acceptedReview,
  originalSourceRestorationAvailable = false,
}: {
  readonly card: Pick<
    WorkflowCardDetail,
    "projectId" | "cardId" | "title" | "revision" | "stage" | "status" | "recoveryState"
  > & { readonly spec: Pick<WorkflowCardDetail["spec"], "specDigest"> };
  readonly environmentId: EnvironmentId;
  readonly historyOnly: boolean;
  readonly acceptedReview: WorkflowBoardCliTitleSourceReviewReceipt;
  readonly originalSourceRestorationAvailable?: boolean;
}) {
  const gt = useGT();
  const messages = useMessages();
  const reasonId = useId();
  const [open, setOpen] = useState(false);
  const [prepared, setPrepared] = useState(false);
  const [reason, setReason] = useState("");
  const [pending, setPending] = useState(false);
  const [completed, setCompleted] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const inFlight = useRef(false);
  const attempt = useRef<{ readonly key: string; readonly id: CommandId } | null>(null);
  const canReturn = useAtomValue(
    workflowBoard.returnCliSourceForRevision.permissionAtom(environmentId),
  );
  const reopen = useAtomCommand(workflowBoard.returnCliSourceForRevision, {
    label: "workflow board reopen reviewed CLI source",
    reportFailure: false,
  });
  const scope = { environmentId, input: { projectId: card.projectId, cardId: card.cardId } };
  const eligible =
    !historyOnly &&
    card.status === "active" &&
    (card.stage === "plan" || card.stage === "execute" || card.stage === "ship") &&
    card.recoveryState?.workspaceGap === undefined;
  const preview = useEnvironmentQuery(
    open && prepared && eligible ? workflowBoard.previewCliSourceReturn(scope) : null,
  );
  const history = useEnvironmentQuery(open ? workflowBoard.cliSourceReturnHistory(scope) : null);
  const subject = preview.data;
  const proof = acceptedReview.input.proposal.proof;
  const capture = proof.currentCapture;
  const originalCandidate =
    subject !== null && sameCapture(subject.sourceCapture, proof.originalCapture);
  const restorations = useEnvironmentQuery(
    open && originalSourceRestorationAvailable && originalCandidate
      ? workflowBoard.cliOriginalSourceRestorationHistory(scope)
      : null,
  );
  const restoration =
    restorations.isSuccess && !restorations.isPending && !restorations.error && subject
      ? restorations.data?.receipts.find(
          (row) =>
            restoredBasis(row, subject, acceptedReview, card.revision) &&
            (sameReference(row.sourceRevision, subject.expectedSourceEpoch) ||
              (history.isSuccess &&
                !history.isPending &&
                !history.error &&
                history.data?.receipts.some((head) =>
                  restoredHead(head, subject, acceptedReview, card.revision),
                ))),
        )
      : undefined;

  const current =
    eligible &&
    preview.isSuccess &&
    !preview.isPending &&
    subject?.projectId === card.projectId &&
    subject.cardId === card.cardId &&
    subject.expectedRevision === card.revision &&
    subject.expectedSpecDigest === card.spec.specDigest &&
    subject.nativeTitle === card.title &&
    subject.genesisReviewCommandId === acceptedReview.input.commandId &&
    (sameCapture(subject.sourceCapture, capture) || restoration !== undefined);
  const receipts = (history.data?.receipts ?? []).filter(
    ({ input }) =>
      input.subject.projectId === card.projectId && input.subject.cardId === card.cardId,
  );
  const explanation = reason.trim();

  async function returnToSpec() {
    if (!canReturn || !current || !subject || explanation === "" || inFlight.current) return;
    inFlight.current = true;
    setPending(true);
    setError(null);
    const key = JSON.stringify([subject.subjectDigest, explanation]);
    if (attempt.current?.key !== key) attempt.current = { key, id: CommandId.make(randomUUID()) };
    const commandId = attempt.current.id;
    const failure = gt("Could not reopen the reviewed CLI source.");
    return runWithCleanup(
      async () => {
        const result = await reopen({
          environmentId,
          input: { commandId, subject, reason: explanation },
        });
        if (
          result._tag === "Success" &&
          result.value.input.commandId === commandId &&
          result.value.input.subject.subjectDigest === subject.subjectDigest
        ) {
          setPrepared(false);
          setCompleted(true);
          setReason("");
        } else {
          setError(
            result._tag === "Failure"
              ? (workflowBoardErrorMessage(Cause.squash(result.cause), messages) ?? failure)
              : failure,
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
        <T>Reviewed CLI source returns</T>
      </summary>
      {open ? (
        <div className="mt-2 grid gap-2">
          {eligible ? (
            <div>
              <Button
                type="button"
                size="xs"
                disabled={pending || preview.isPending}
                onClick={() => {
                  setPrepared(true);
                  setCompleted(false);
                  setError(null);
                  if (prepared) preview.refresh();
                }}
              >
                <T>Compare current CLI source</T>
              </Button>
            </div>
          ) : null}
          {eligible && prepared && preview.error ? (
            <p role="alert">
              {workflowBoardErrorMessage(preview.failure, messages) ?? preview.error}
            </p>
          ) : null}
          {prepared && current && subject ? (
            <>
              <p>
                <T>
                  Returning to Spec requires fresh source mappings and separate Spec and Plan
                  approvals.
                </T>
              </p>
              {restoration ? (
                <p>
                  <T>This return uses the restored original source.</T>
                </p>
              ) : null}
              <p className="font-medium wrap-anywhere">{subject.nativeTitle}</p>
              <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-3 gap-y-1">
                <dt>
                  <T>Card revision</T>
                </dt>
                <dd>{subject.expectedRevision}</dd>
                <dt>
                  <T>Spec digest</T>
                </dt>
                <dd className="font-mono wrap-anywhere">{subject.expectedSpecDigest}</dd>
                <dt>
                  <T>Current source capture</T>
                </dt>
                <dd className="font-mono wrap-anywhere">{subject.sourceCapture.sourceDigest}</dd>
                <dt>
                  <T>Source revision ID</T>
                </dt>
                <dd className="font-mono wrap-anywhere">{subject.expectedSourceEpoch.epochId}</dd>
              </dl>
              {canReturn ? (
                <>
                  <label htmlFor={reasonId}>
                    <T>Reason for reopening the CLI source</T>
                  </label>
                  <Textarea
                    id={reasonId}
                    rows={2}
                    value={reason}
                    onChange={(event) => setReason(event.target.value)}
                  />
                  <div>
                    <Button
                      type="button"
                      size="xs"
                      disabled={pending || explanation === ""}
                      onClick={() => void returnToSpec()}
                    >
                      <T>Reopen reviewed CLI source</T>
                    </Button>
                  </div>
                </>
              ) : null}
            </>
          ) : null}
          {completed ? (
            <p role="status">
              <T>Reviewed CLI source returned to Spec.</T>
            </p>
          ) : null}
          {error ? (
            <p role="alert" className="text-destructive">
              {error}
            </p>
          ) : null}
          {history.error ? <p role="status">{history.error}</p> : null}
          {restorations.error ? <p role="status">{restorations.error}</p> : null}
          {receipts.length > 0 ? (
            <ul className="grid gap-2">
              {receipts.map((item) => (
                <li key={item.input.commandId} className="rounded border p-2">
                  <p className="font-medium wrap-anywhere">{item.input.subject.nativeTitle}</p>
                  <p className="wrap-anywhere">{item.input.reason}</p>
                  <p className="text-muted-foreground wrap-anywhere">
                    {item.returnedBy} · <time dateTime={item.returnedAt}>{item.returnedAt}</time>
                  </p>
                  <p className="font-mono wrap-anywhere">
                    {item.input.subject.expectedSourceEpoch.epochId} → {item.sourceRevision.epochId}
                  </p>
                </li>
              ))}
            </ul>
          ) : history.isSuccess ? (
            <p>
              <T>No reviewed CLI source returns recorded.</T>
            </p>
          ) : null}
          {history.data?.truncated ? (
            <p>
              <T>Showing the most recent CLI source returns.</T>
            </p>
          ) : null}
        </div>
      ) : null}
    </details>
  );
}

type SourceReview = WorkflowBoardCliTitleSourceReviewReceipt;
type SourceCapture = SourceReview["input"]["proposal"]["proof"]["originalCapture"];
type SourceRef = NonNullable<SourceReview["sourceRevision"]>;
type ReturnSubject = WorkflowBoardCliSourceReturnReceipt["input"]["subject"];
function sameCapture(a: SourceCapture, b: SourceCapture) {
  return (
    a.captureVersion === b.captureVersion &&
    a.fileCount === b.fileCount &&
    a.omittedFileCount === b.omittedFileCount &&
    a.sourceDigest === b.sourceDigest &&
    a.manifestDigest === b.manifestDigest
  );
}
function sameReference(a: SourceRef, b: SourceRef) {
  return (
    a.epochId === b.epochId &&
    a.subjectDigest === b.subjectDigest &&
    a.sourceDigest === b.sourceDigest
  );
}
function restoredBasis(
  row: WorkflowBoardCliOriginalSourceRestorationReceipt,
  subject: ReturnSubject,
  review: SourceReview,
  revision: number,
) {
  const origin = review.input.proposal.proof;
  const before = origin.receipt.subject;
  const source = row.input.subject;
  return (
    source.projectId === subject.projectId &&
    source.cardId === subject.cardId &&
    source.genesisReviewCommandId === review.input.commandId &&
    source.originalNativeSpecDigest === before.expectedSpecDigest &&
    source.originalTitle === before.originalTitle &&
    source.originalSourceSpec.path === before.sourceSpecPath &&
    source.originalSourceSpec.digest === origin.originalSpecDigest &&
    sameCapture(source.originalCapture, origin.originalCapture) &&
    sameCapture(subject.sourceCapture, source.originalCapture) &&
    subject.nativeTitle === source.originalTitle &&
    row.specDigest === subject.expectedSpecDigest &&
    row.sourceRevision.sourceDigest === source.originalCapture.sourceDigest &&
    row.revision === source.expectedRevision + 1 &&
    row.revision <= revision
  );
}
function restoredHead(
  row: WorkflowBoardCliSourceReturnReceipt,
  subject: ReturnSubject,
  review: SourceReview,
  revision: number,
) {
  const source = row.input.subject;
  return (
    source.projectId === subject.projectId &&
    source.cardId === subject.cardId &&
    source.genesisReviewCommandId === review.input.commandId &&
    source.nativeTitle === subject.nativeTitle &&
    source.expectedSpecDigest === subject.expectedSpecDigest &&
    row.specDigest === subject.expectedSpecDigest &&
    sameCapture(source.sourceCapture, subject.sourceCapture) &&
    sameReference(row.sourceRevision, subject.expectedSourceEpoch) &&
    row.revision === source.expectedRevision + 1 &&
    row.revision <= revision
  );
}
