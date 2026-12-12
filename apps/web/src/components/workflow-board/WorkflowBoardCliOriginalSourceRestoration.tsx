import { runWithCleanup } from "~/lib/runWithCleanup";
import { useAtomValue } from "@effect/atom-react";
import { workflowBoardErrorMessage } from "@legioncode/client-runtime/workflow-board";
import {
  CommandId,
  type EnvironmentId,
  type WorkflowBoardCliOriginalSourceRestorationReceipt,
  type WorkflowBoardCliTitleSourceReviewReceipt,
  type WorkflowCardDetail,
} from "@legioncode/contracts";
import * as Cause from "effect/Cause";
import { T, useGT, useMessages } from "gt-react";
import { useId, useRef, useState } from "react";
import { randomUUID } from "../../lib/utils";
import { useEnvironmentQuery } from "../../state/query";
import { useAtomCommand } from "../../state/use-atom-command";
import { Button } from "../ui/button";
import { Textarea } from "../ui/textarea";
import { workflowBoard } from "../../state/workflowBoard";

type Props = {
  readonly card: Pick<
    WorkflowCardDetail,
    "projectId" | "cardId" | "title" | "revision" | "stage" | "status" | "recoveryState"
  > & { readonly spec: Pick<WorkflowCardDetail["spec"], "specDigest"> };
  readonly environmentId: EnvironmentId;
  readonly historyOnly: boolean;
  readonly acceptedReview: WorkflowBoardCliTitleSourceReviewReceipt;
};
export function WorkflowBoardCliOriginalSourceRestoration(props: Props) {
  return (
    <Restoration
      key={JSON.stringify([
        props.environmentId,
        props.card.projectId,
        props.card.cardId,
        props.card.revision,
        props.card.spec.specDigest,
        props.acceptedReview.input.commandId,
      ])}
      {...props}
    />
  );
}
function Restoration({ card, environmentId, historyOnly, acceptedReview }: Props) {
  const gt = useGT();
  const messages = useMessages();
  const reasonId = useId();
  const confirmationId = useId();
  const canRead = useAtomValue(workflowBoard.readPermissionAtom(environmentId));
  const canAccept = useAtomValue(
    workflowBoard.acceptCliOriginalSourceRestoration.permissionAtom(environmentId),
  );
  const accept = useAtomCommand(workflowBoard.acceptCliOriginalSourceRestoration, {
    label: "workflow board accept original CLI source restoration",
    reportFailure: false,
  });
  const [open, setOpen] = useState(false);
  const [prepared, setPrepared] = useState(false);
  const [reason, setReason] = useState("");
  const [confirmedDigest, setConfirmedDigest] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [recorded, setRecorded] = useState<WorkflowBoardCliOriginalSourceRestorationReceipt | null>(
    null,
  );
  const inFlight = useRef(false);
  const attempt = useRef<{ key: string; id: CommandId } | null>(null);
  const scope = { environmentId, input: { projectId: card.projectId, cardId: card.cardId } };
  const eligible =
    !historyOnly &&
    acceptedReview.input.decision === "accept" &&
    acceptedReview.sourceRevision !== null &&
    card.status === "active" &&
    ["spec", "plan", "execute", "ship"].includes(card.stage) &&
    card.recoveryState?.workspaceGap === undefined;
  const preview = useEnvironmentQuery(
    open && prepared && eligible && canRead && !recorded
      ? workflowBoard.previewCliOriginalSourceRestoration(scope)
      : null,
  );
  const history = useEnvironmentQuery(
    open && canRead ? workflowBoard.cliOriginalSourceRestorationHistory(scope) : null,
  );
  const subject = preview.data;
  const proof = acceptedReview.input.proposal.proof;
  const title = proof.receipt.subject;
  const original = proof.originalCapture;
  const current =
    eligible &&
    canRead &&
    preview.isSuccess &&
    !preview.isPending &&
    !preview.error &&
    subject !== null &&
    subject.projectId === card.projectId &&
    subject.cardId === card.cardId &&
    subject.expectedRevision === card.revision &&
    subject.expectedSpecDigest === card.spec.specDigest &&
    subject.currentNativeTitle === card.title &&
    subject.genesisReviewCommandId === acceptedReview.input.commandId &&
    subject.originalNativeSpecDigest === title.expectedSpecDigest &&
    subject.originalTitle === title.originalTitle &&
    subject.originalSourceSpec.path === title.sourceSpecPath &&
    subject.originalSourceSpec.digest === proof.originalSpecDigest &&
    subject.originalCapture.captureVersion === original.captureVersion &&
    subject.originalCapture.sourceDigest === original.sourceDigest &&
    subject.originalCapture.fileCount === original.fileCount &&
    subject.originalCapture.omittedFileCount === original.omittedFileCount &&
    subject.originalCapture.manifestDigest === original.manifestDigest;
  const confirmed = subject !== null && confirmedDigest === subject.subjectDigest;
  const explanation = reason.trim();
  async function submit() {
    if (
      !current ||
      !subject ||
      !canAccept ||
      !confirmed ||
      explanation === "" ||
      pending ||
      recorded ||
      inFlight.current
    )
      return;
    inFlight.current = true;
    setPending(true);
    setError(null);
    const key = JSON.stringify([subject, explanation]);
    if (attempt.current?.key !== key) attempt.current = { key, id: CommandId.make(randomUUID()) };
    const commandId = attempt.current.id;
    const failure = gt("Could not accept the original CLI source restoration.");
    return runWithCleanup(
      async () => {
        const result = await accept({
          environmentId,
          input: { commandId, subject, reason: explanation },
        });
        if (
          result._tag === "Success" &&
          result.value.input.commandId === commandId &&
          result.value.input.subject.subjectDigest === subject.subjectDigest &&
          result.value.input.subject.projectId === card.projectId &&
          result.value.input.subject.cardId === card.cardId &&
          result.value.input.reason === explanation
        ) {
          setRecorded(result.value);
          setPrepared(false);
          setConfirmedDigest(null);
          history.refresh();
        } else
          setError(
            result._tag === "Failure"
              ? (workflowBoardErrorMessage(Cause.squash(result.cause), messages) ?? failure)
              : failure,
          );
      },
      () => {
        inFlight.current = false;
        setPending(false);
      },
    );
  }
  if (!canRead) return null;
  const rows = (history.data?.receipts ?? []).filter(
    (row) =>
      row.input.subject.projectId === card.projectId &&
      row.input.subject.cardId === card.cardId &&
      row.input.commandId !== recorded?.input.commandId,
  );
  return (
    <details className="rounded border p-2" onToggle={(event) => setOpen(event.currentTarget.open)}>
      <summary className="cursor-pointer font-medium">
        <T>Original CLI source restorations</T>
      </summary>
      {open ? (
        <div className="mt-2 grid gap-2">
          <p>
            <T>Restore the exact original CLI source bytes externally, then compare them here.</T>
          </p>
          {eligible && !recorded ? (
            <div>
              <Button
                type="button"
                size="xs"
                disabled={pending || preview.isPending}
                onClick={() => {
                  setConfirmedDigest(null);
                  setError(null);
                  if (prepared) preview.refresh();
                  else setPrepared(true);
                }}
              >
                <T>Compare original CLI source</T>
              </Button>
            </div>
          ) : null}
          {prepared && preview.error ? (
            <p role="alert">
              {workflowBoardErrorMessage(preview.failure, messages) ?? preview.error}
            </p>
          ) : null}
          {prepared && current && subject && !recorded ? (
            <>
              <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-3 gap-y-1">
                <dt>
                  <T>Original title</T>
                </dt>
                <dd className="wrap-anywhere">{subject.originalTitle}</dd>
                <dt>
                  <T>Current native title</T>
                </dt>
                <dd className="wrap-anywhere">{subject.currentNativeTitle}</dd>
                <dt>
                  <T>Card revision</T>
                </dt>
                <dd>{subject.expectedRevision}</dd>
                <dt>
                  <T>Spec digest</T>
                </dt>
                <dd className="font-mono wrap-anywhere">{subject.expectedSpecDigest}</dd>
                <dt>
                  <T>Original native Spec digest</T>
                </dt>
                <dd className="font-mono wrap-anywhere">{subject.originalNativeSpecDigest}</dd>
                <dt>
                  <T>Original source capture</T>
                </dt>
                <dd className="font-mono wrap-anywhere">
                  {subject.originalCapture.sourceDigest} · {subject.originalCapture.manifestDigest}
                </dd>
                <dt>
                  <T>Current reviewed source</T>
                </dt>
                <dd className="font-mono wrap-anywhere">
                  {subject.expectedSourceEpoch.epochId} ·{" "}
                  {subject.expectedSourceEpoch.subjectDigest} ·{" "}
                  {subject.expectedSourceEpoch.sourceDigest}
                </dd>
                <dt>
                  <T>Original source file</T>
                </dt>
                <dd className="font-mono wrap-anywhere">
                  {subject.originalSourceSpec.path} · {subject.originalSourceSpec.digest}
                </dd>
                <dt>
                  <T>Source review command</T>
                </dt>
                <dd className="font-mono wrap-anywhere">{subject.genesisReviewCommandId}</dd>
                <dt>
                  <T>Subject digest</T>
                </dt>
                <dd className="font-mono wrap-anywhere">{subject.subjectDigest}</dd>
              </dl>
              <p>
                <T>
                  Acceptance returns this card to Spec. Fresh source mappings and separate Spec and
                  Plan approvals are required.
                </T>
              </p>
              {canAccept ? (
                <>
                  <label htmlFor={reasonId}>
                    <T>Reason for restoring the original CLI source</T>
                  </label>
                  <Textarea
                    id={reasonId}
                    rows={2}
                    value={reason}
                    disabled={pending}
                    onChange={(event) => setReason(event.currentTarget.value)}
                  />
                  <label htmlFor={confirmationId} className="flex items-start gap-2">
                    <input
                      id={confirmationId}
                      type="checkbox"
                      checked={confirmed}
                      disabled={pending}
                      onChange={(event) =>
                        setConfirmedDigest(
                          event.currentTarget.checked && current && subject
                            ? subject.subjectDigest
                            : null,
                        )
                      }
                    />
                    <T>
                      I want to restore this exact original source binding and start fresh Spec
                      review.
                    </T>
                  </label>
                  <div>
                    <Button
                      type="button"
                      size="xs"
                      disabled={pending || !confirmed || explanation === ""}
                      onClick={() => void submit()}
                    >
                      <T>Accept original source restoration</T>
                    </Button>
                  </div>
                </>
              ) : null}
            </>
          ) : null}
          {error ? (
            <p role="alert" className="text-destructive">
              {error}
            </p>
          ) : null}
          {recorded ? (
            <>
              <p role="status">
                <T>
                  Original CLI source restoration recorded. Fresh mappings and approvals are
                  required.
                </T>
              </p>
              <RestorationReceipt row={recorded} />
            </>
          ) : null}
          <p className="text-muted-foreground">
            <T>Restoration history is read-only.</T>
          </p>
          {history.error ? <p role="status">{history.error}</p> : null}
          {rows.map((row) => (
            <RestorationReceipt key={row.receiptDigest} row={row} />
          ))}
          {rows.length === 0 && !recorded && history.isSuccess ? (
            <p>
              <T>No original CLI source restorations recorded.</T>
            </p>
          ) : null}
          {history.data?.truncated ? (
            <p>
              <T>Showing the most recent original CLI source restorations.</T>
            </p>
          ) : null}
        </div>
      ) : null}
    </details>
  );
}
function RestorationReceipt({
  row,
}: {
  readonly row: WorkflowBoardCliOriginalSourceRestorationReceipt;
}) {
  return (
    <div className="rounded border p-2 grid gap-1">
      <p className="font-medium wrap-anywhere">
        {row.input.subject.currentNativeTitle} → {row.input.subject.originalTitle}
      </p>
      <p className="wrap-anywhere">{row.input.reason}</p>
      <p className="text-muted-foreground wrap-anywhere">
        {row.restoredBy} · <time dateTime={row.restoredAt}>{row.restoredAt}</time>
      </p>
      <p className="font-mono wrap-anywhere">
        {row.input.subject.projectId} · {row.input.subject.cardId} ·{" "}
        {row.input.subject.expectedRevision} → {row.revision}
      </p>
      <p className="font-mono wrap-anywhere">
        {row.input.subject.expectedSourceEpoch.epochId} → {row.sourceRevision.epochId}
      </p>
      <p className="font-mono wrap-anywhere">
        {row.input.subject.originalSourceSpec.path} · {row.input.subject.originalSourceSpec.digest}
      </p>
      <p className="font-mono wrap-anywhere">
        {row.specDigest} · {row.receiptDigest}
      </p>
    </div>
  );
}
