import { runWithCleanup } from "~/lib/runWithCleanup";
import { useAtomValue } from "@effect/atom-react";
import {
  isCurrentCliVerificationOutputPreview,
  workflowBoardCliVerificationOutputChecks,
  workflowBoardErrorMessage,
} from "@legioncode/client-runtime/workflow-board";
import {
  CommandId,
  type EnvironmentId,
  type WorkflowBoardRunCliVerificationOutputInput,
  type WorkflowBoardVerificationOutputReceipt,
  type WorkflowCardDetail,
} from "@legioncode/contracts";
import * as Cause from "effect/Cause";
import { T, useGT, useMessages, Var } from "gt-react";
import { useId, useRef, useState } from "react";

import { randomUUID } from "../../lib/utils";
import { useEnvironmentQuery } from "../../state/query";
import { useAtomCommand } from "../../state/use-atom-command";
import { workflowBoard } from "../../state/workflowBoard";
import { Button } from "../ui/button";
import { Select, SelectItem, SelectPopup, SelectTrigger, SelectValue } from "../ui/select";

function ReceiptFile({
  file,
}: {
  readonly file: WorkflowBoardVerificationOutputReceipt["input"]["before"];
}) {
  return file ? (
    <span className="font-mono wrap-anywhere">
      {file.sha256} · {file.mode} ·{" "}
      <T>
        <Var>{file.bytes}</Var> bytes
      </T>
    </span>
  ) : (
    <T>File absent</T>
  );
}

function OutputReceipt({ receipt }: { readonly receipt: WorkflowBoardVerificationOutputReceipt }) {
  const { source, before, after } = receipt.input;
  return (
    <li className="rounded border p-2">
      <details>
        <summary className="cursor-pointer wrap-anywhere">
          <span className="font-mono">{source.outputPath}</span> ·{" "}
          <time dateTime={receipt.recordedAt}>{receipt.recordedAt}</time>
        </summary>
        <dl className="mt-2 grid gap-x-2 gap-y-1 sm:grid-cols-[auto_1fr]">
          <dt>
            <T>Check</T>
          </dt>
          <dd>{source.checkId}</dd>
          <dt>
            <T>Before</T>
          </dt>
          <dd>
            <ReceiptFile file={before} />
          </dd>
          <dt>
            <T>After</T>
          </dt>
          <dd>
            <ReceiptFile file={after} />
          </dd>
          <dt>
            <T>Verification output receipt</T>
          </dt>
          <dd className="font-mono wrap-anywhere">{receipt.receiptDigest}</dd>
        </dl>
      </details>
    </li>
  );
}

export function WorkflowBoardCliVerificationOutput({
  environmentId,
  card,
  showRun,
}: {
  readonly environmentId: EnvironmentId;
  readonly card: WorkflowCardDetail;
  readonly showRun: boolean;
}) {
  const gt = useGT();
  const messages = useMessages();
  const checkSelectId = useId();
  const canRead = useAtomValue(workflowBoard.readPermissionAtom(environmentId));
  const canRun = useAtomValue(workflowBoard.runCliVerificationOutput.permissionAtom(environmentId));
  const submit = useAtomCommand(workflowBoard.runCliVerificationOutput, {
    label: "workflow board observe verification output",
    reportFailure: false,
  });
  const [open, setOpen] = useState(false);
  const [selectedCheck, setSelectedCheck] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  const [recent, setRecent] = useState<WorkflowBoardVerificationOutputReceipt | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [attempt, setAttempt] = useState<WorkflowBoardRunCliVerificationOutputInput | null>(null);
  const inFlight = useRef(false);
  const scope = { projectId: card.projectId, cardId: card.cardId };
  const options = showRun ? workflowBoardCliVerificationOutputChecks(card) : [];
  const choice = options.find(({ check }) => check.id === selectedCheck);
  const checkId = choice?.check.id ?? null;
  const previewQuery = useEnvironmentQuery(
    open && canRead && checkId !== null
      ? workflowBoard.previewCliVerificationOutput({ environmentId, input: { ...scope, checkId } })
      : null,
    messages,
  );
  const history = useEnvironmentQuery(
    open && canRead
      ? workflowBoard.cliVerificationOutputHistory({ environmentId, input: scope })
      : null,
    messages,
  );
  const preview = previewQuery.isSuccess && !previewQuery.isPending ? previewQuery.data : null;
  const current =
    preview &&
    checkId &&
    isCurrentCliVerificationOutputPreview(card, checkId, preview) &&
    preview.source.outputPath === choice?.outputPath
      ? preview
      : null;
  const previous =
    attempt && current && attempt.expectedSourceSubjectDigest === current.sourceSubjectDigest
      ? attempt
      : null;
  const receipts = (history.data?.receipts ?? []).filter(
    ({ input: { source } }) => source.projectId === card.projectId && source.cardId === card.cardId,
  );
  const recorded =
    recent && !receipts.some((receipt) => receipt.receiptDigest === recent.receiptDigest)
      ? [recent, ...receipts.slice(0, 7)]
      : receipts;

  async function run(fresh: boolean) {
    if (!canRun || !current || !checkId || inFlight.current) return;
    const input =
      !fresh && previous
        ? previous
        : {
            ...scope,
            checkId,
            commandId: CommandId.make(randomUUID()),
            expectedRevision: current.source.cardRevision,
            expectedSourceSubjectDigest: current.sourceSubjectDigest,
          };
    inFlight.current = true;
    setPending(true);
    setAttempt(input);
    setActionError(null);
    return runWithCleanup(
      async () => {
        const result = await submit({ environmentId, input });
        if (result._tag === "Success") {
          const { source } = result.value.input;
          if (source.projectId === card.projectId && source.cardId === card.cardId) {
            setRecent(result.value);
          }
          setAttempt(null);
        } else {
          setActionError(
            workflowBoardErrorMessage(Cause.squash(result.cause), messages) ??
              gt("Could not observe verification output."),
          );
        }
        history.refresh();
      },
      () => {
        inFlight.current = false;
        setPending(false);
      },
    );
  }

  if (!canRead) return null;
  return (
    <details
      className="rounded-lg border p-3"
      onToggle={(event) => setOpen(event.currentTarget.open)}
    >
      <summary className="cursor-pointer text-sm font-medium">
        <T>Adopted verification output</T>
      </summary>
      <div className="mt-3 grid gap-3 text-xs">
        <p className="text-muted-foreground">
          <T>Only file metadata is shown.</T> <T>Passing Checks are recorded separately.</T>
        </p>
        {options.length > 0 ? (
          <div className="grid gap-2">
            <label htmlFor={checkSelectId}>
              <T>Inspect verification output</T>
            </label>
            <div className="max-w-md">
              <Select value={checkId} onValueChange={setSelectedCheck}>
                <SelectTrigger id={checkSelectId} disabled={pending}>
                  <SelectValue placeholder={gt("Select a Check")} />
                </SelectTrigger>
                <SelectPopup>
                  {options.map(({ check }) => (
                    <SelectItem key={check.id} value={check.id}>
                      {check.id}
                    </SelectItem>
                  ))}
                </SelectPopup>
              </Select>
            </div>
            {checkId && previewQuery.isPending ? (
              <p role="status">
                <T>Loading verification output…</T>
              </p>
            ) : null}
            {checkId && previewQuery.error ? <p role="status">{previewQuery.error}</p> : null}
            {checkId && preview && !current ? (
              <p role="status">
                <T>The approved output scope changed. Refresh to inspect it again.</T>
              </p>
            ) : null}
            {current ? (
              <p className="font-mono wrap-anywhere">{current.source.outputPath}</p>
            ) : null}
            {checkId && (current || previewQuery.error || preview) ? (
              <div className="flex flex-wrap gap-2">
                <Button
                  type="button"
                  size="xs"
                  variant="outline"
                  disabled={pending}
                  onClick={() => previewQuery.refresh()}
                >
                  <T>Refresh</T>
                </Button>
                {canRun && current ? (
                  <Button
                    type="button"
                    size="xs"
                    disabled={pending}
                    onClick={() => void run(false)}
                  >
                    {pending ? (
                      <T>Observing output…</T>
                    ) : previous ? (
                      <T>Retry same output attempt</T>
                    ) : (
                      <T>Run to observe output</T>
                    )}
                  </Button>
                ) : null}
                {canRun && current && previous && actionError ? (
                  <Button
                    type="button"
                    size="xs"
                    variant="outline"
                    disabled={pending || history.isPending || !history.isSuccess}
                    onClick={() => void run(true)}
                  >
                    <T>Start another attempt</T>
                  </Button>
                ) : null}
              </div>
            ) : null}
            {actionError ? (
              <p role="alert" className="text-destructive">
                {actionError}
              </p>
            ) : null}
          </div>
        ) : null}
        <div className="grid gap-2 border-t pt-3">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <h3 className="font-medium">
              <T>Recorded output observations</T>
            </h3>
            <Button
              type="button"
              size="xs"
              variant="outline"
              disabled={history.isPending}
              onClick={() => history.refresh()}
            >
              <T>Refresh output observations</T>
            </Button>
          </div>
          {history.error ? <p role="status">{history.error}</p> : null}
          {history.isPending ? (
            <p role="status">
              <T>Loading verification output…</T>
            </p>
          ) : null}
          {history.isSuccess && recorded.length === 0 ? (
            <p>
              <T>No output observations recorded.</T>
            </p>
          ) : null}
          {recorded.length > 0 ? (
            <ul className="grid gap-2">
              {recorded.map((receipt) => (
                <OutputReceipt key={receipt.receiptDigest} receipt={receipt} />
              ))}
            </ul>
          ) : null}
          {history.data?.truncated ? (
            <p>
              <T>Showing the most recent output observations.</T>
            </p>
          ) : null}
        </div>
      </div>
    </details>
  );
}
