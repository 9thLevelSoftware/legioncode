import { runWithCleanup } from "~/lib/runWithCleanup";
import { useAtomValue } from "@effect/atom-react";
import { workflowBoardErrorMessage } from "@legioncode/client-runtime/workflow-board";
import { CommandId, type EnvironmentId, type WorkflowCardDetail } from "@legioncode/contracts";
import * as Cause from "effect/Cause";
import { T, useGT, useMessages } from "gt-react";
import { useRef, useState } from "react";

import { randomUUID } from "../../lib/utils";
import { useEnvironmentQuery } from "../../state/query";
import { useAtomCommand } from "../../state/use-atom-command";
import { workflowBoard } from "../../state/workflowBoard";
import { Button } from "../ui/button";
import { WorkflowBoardCliTitleSourceReview } from "./WorkflowBoardCliTitleSourceReview";

export function WorkflowBoardCliTitleReconciliation({
  card,
  environmentId,
  historyOnly,
  sourceReviewAvailable,
  sourceReturnAvailable,
  originalSourceRestorationAvailable,
}: {
  readonly card: WorkflowCardDetail;
  readonly environmentId: EnvironmentId;
  readonly historyOnly: boolean;
  readonly sourceReviewAvailable?: boolean;
  readonly sourceReturnAvailable?: boolean;
  readonly originalSourceRestorationAvailable?: boolean;
}) {
  const gt = useGT();
  const messages = useMessages();
  const canRead = useAtomValue(workflowBoard.readPermissionAtom(environmentId));
  const canAccept = useAtomValue(
    workflowBoard.acceptCliTitleReconciliation.permissionAtom(environmentId),
  );
  const accept = useAtomCommand(workflowBoard.acceptCliTitleReconciliation, {
    label: "workflow board accept CLI title reconciliation",
    reportFailure: false,
  });
  const scope = { environmentId, input: { projectId: card.projectId, cardId: card.cardId } };
  const [open, setOpen] = useState(false);
  const [compare, setCompare] = useState(false);
  const [pending, setPending] = useState(false);
  const [acceptedRevision, setAcceptedRevision] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);
  const attempt = useRef<{ readonly digest: string; readonly commandId: CommandId } | null>(null);
  const inFlight = useRef(false);
  const history = useEnvironmentQuery(
    open && canRead ? workflowBoard.cliTitleReconciliationHistory(scope) : null,
  );
  const preview = useEnvironmentQuery(
    open && canRead && compare && !historyOnly && acceptedRevision === null
      ? workflowBoard.previewCliTitleReconciliation(scope)
      : null,
  );
  const subject = preview.data;
  const current =
    preview.isSuccess &&
    !preview.isPending &&
    subject?.projectId === card.projectId &&
    subject.cardId === card.cardId &&
    subject.expectedRevision === card.revision &&
    subject.expectedSpecDigest === card.spec.specDigest &&
    subject.currentNativeTitle === card.title &&
    (card.cliImport === undefined || subject.importedSourceDigest === card.cliImport.sourceDigest);

  async function acceptTitle() {
    if (!subject || !current || !canAccept || inFlight.current) return;
    inFlight.current = true;
    setPending(true);
    setError(null);
    if (attempt.current?.digest !== subject.subjectDigest) {
      attempt.current = { digest: subject.subjectDigest, commandId: CommandId.make(randomUUID()) };
    }
    const { commandId } = attempt.current;
    return runWithCleanup(
      async () => {
        const result = await accept({ environmentId, input: { commandId, subject } });
        if (result._tag === "Success") {
          if (
            result.value.commandId === commandId &&
            result.value.subject.subjectDigest === subject.subjectDigest
          ) {
            setAcceptedRevision(result.value.revision);
            history.refresh();
          }
        } else {
          setError(
            workflowBoardErrorMessage(Cause.squash(result.cause), messages) ??
              gt("Could not accept the CLI title."),
          );
        }
      },
      () => {
        inFlight.current = false;
        setPending(false);
      },
    );
  }

  if (!canRead) return null;
  const receipts = (history.data?.receipts ?? []).filter(
    (row) => row.subject.projectId === card.projectId && row.subject.cardId === card.cardId,
  );
  return (
    <details
      className="rounded-lg border p-3"
      onToggle={(event) => setOpen(event.currentTarget.open)}
    >
      <summary className="cursor-pointer text-sm font-medium">
        {historyOnly ? gt("CLI title reconciliation history") : gt("Reconcile CLI title")}
      </summary>
      <div className="mt-3 grid gap-3 text-xs">
        {!historyOnly && canRead && acceptedRevision === null ? (
          <div className="grid gap-2">
            <div>
              <Button
                type="button"
                size="xs"
                variant="outline"
                disabled={pending || preview.isPending}
                onClick={() => {
                  setError(null);
                  if (compare) preview.refresh();
                  else setCompare(true);
                }}
              >
                <T>Compare source title</T>
              </Button>
            </div>
            {preview.error ? <p role="status">{preview.error}</p> : null}
            {subject && current ? (
              <>
                <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-3 gap-y-1">
                  <dt>
                    <T>Last imported title</T>
                  </dt>
                  <dd className="wrap-anywhere">{subject.originalTitle}</dd>
                  <dt>
                    <T>Current native title</T>
                  </dt>
                  <dd className="wrap-anywhere">{subject.currentNativeTitle}</dd>
                  <dt>
                    <T>Current CLI title</T>
                  </dt>
                  <dd className="wrap-anywhere">{subject.proposedTitle}</dd>
                  <dt>
                    <T>Current card revision</T>
                  </dt>
                  <dd>{subject.expectedRevision}</dd>
                  <dt>
                    <T>Source</T>
                  </dt>
                  <dd className="font-mono wrap-anywhere">
                    {subject.sourceSpecPath} · {subject.sourceSpecDigest}
                  </dd>
                </dl>
                {canAccept ? (
                  <div>
                    <p className="mb-2">
                      <T>The accepted title requires a new Spec review.</T>
                    </p>
                    <Button
                      type="button"
                      size="xs"
                      disabled={pending || preview.isPending}
                      onClick={() => void acceptTitle()}
                    >
                      <T>Accept CLI title</T>
                    </Button>
                  </div>
                ) : null}
              </>
            ) : null}
          </div>
        ) : null}
        {error ? (
          <p role="alert" className="text-destructive">
            {error}
          </p>
        ) : null}
        {acceptedRevision !== null ? (
          <p role="status">
            <T>The accepted title requires a new Spec review.</T>
          </p>
        ) : null}
        {history.error ? <p role="status">{history.error}</p> : null}
        {history.isSuccess && receipts.length === 0 && historyOnly ? (
          <p>
            <T>No reconciled titles recorded.</T>
          </p>
        ) : null}
        {receipts.length > 0 ? (
          <ul className="grid gap-2">
            {receipts.map((row) => (
              <li key={row.commandId} className="rounded border p-2">
                <p className="wrap-anywhere">
                  {row.subject.currentNativeTitle} → {row.subject.proposedTitle}
                </p>
                <p className="text-muted-foreground wrap-anywhere">
                  {row.acceptedBy} · <time dateTime={row.acceptedAt}>{row.acceptedAt}</time>
                </p>
              </li>
            ))}
          </ul>
        ) : null}
        {history.data?.truncated ? (
          <p>
            <T>Showing the most recent reconciled titles.</T>
          </p>
        ) : null}
        {open && sourceReviewAvailable ? (
          <WorkflowBoardCliTitleSourceReview
            card={card}
            environmentId={environmentId}
            receipts={receipts}
            historyOnly={historyOnly}
            sourceReturnAvailable={sourceReturnAvailable === true}
            originalSourceRestorationAvailable={originalSourceRestorationAvailable === true}
          />
        ) : null}
      </div>
    </details>
  );
}
