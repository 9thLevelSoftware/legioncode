import { runWithCleanup } from "~/lib/runWithCleanup";
import { useAtomValue } from "@effect/atom-react";
import { workflowBoardErrorMessage } from "@legioncode/client-runtime/workflow-board";
import type {
  EnvironmentId,
  WorkflowBoardQualifyReviewFindingInput,
  WorkflowBoardReviewRemediationObligation,
  WorkflowBoardReviewRemediationSnapshot,
  WorkflowCardDetail,
} from "@legioncode/contracts";
import * as Cause from "effect/Cause";
import { T, useGT, useMessages } from "gt-react";
import { useId, useRef, useState } from "react";

import { randomUUID } from "../../lib/utils";
import { useEnvironmentQuery } from "../../state/query";
import { useAtomCommand } from "../../state/use-atom-command";
import { workflowBoard } from "../../state/workflowBoard";
import { Button } from "../ui/button";
import { Checkbox } from "../ui/checkbox";
import { Input } from "../ui/input";
import { Select, SelectItem, SelectPopup, SelectTrigger, SelectValue } from "../ui/select";
import { Textarea } from "../ui/textarea";

type Disposition = WorkflowBoardQualifyReviewFindingInput["disposition"];
const DISPOSITIONS: readonly Disposition[] = ["fixed", "dismiss", "acceptRisk", "defer"];
function dispositionLabel(value: Disposition, gt: ReturnType<typeof useGT>) {
  switch (value) {
    case "fixed":
      return gt("Fixed with evidence");
    case "dismiss":
      return gt("Dismiss");
    case "acceptRisk":
      return gt("Accept risk");
    case "defer":
      return gt("Defer (remains blocking)");
  }
}
function checkCandidates(card: WorkflowCardDetail) {
  const snapshot = card.shipReadiness?.productSnapshotDigest;
  const spec = card.spec.specDigest;
  const plan = card.plan?.planDigest;
  if (!snapshot || !spec || !plan) return [];
  const checks = card.plan?.checks ?? card.checks ?? [];
  const tasks = card.plan?.tasks ?? card.tasks ?? [];
  return (card.checkReceipts ?? []).filter((receipt) => {
    if (
      !receipt.id ||
      receipt.status !== "passed" ||
      receipt.exitCode !== 0 ||
      receipt.productSnapshotDigest !== snapshot ||
      receipt.specDigest !== spec ||
      receipt.planDigest !== plan
    )
      return false;
    const check = checks.find((check) => check.id === receipt.checkId);
    if (!check) return false;
    const owner = check.ownerTaskId;
    const task = tasks.find((task) => task.taskId === owner);
    return (
      owner != null &&
      receipt.ownerTaskId === owner &&
      JSON.stringify(check.argv) === JSON.stringify(receipt.argv) &&
      task?.verificationCommands?.some(
        (argv) => JSON.stringify(argv) === JSON.stringify(receipt.argv),
      ) === true
    );
  });
}

function RemediationFinding(props: {
  readonly card: WorkflowCardDetail;
  readonly obligation: WorkflowBoardReviewRemediationObligation;
  readonly snapshot: WorkflowBoardReviewRemediationSnapshot;
  readonly canSubmit: boolean;
  readonly submitting: boolean;
  readonly onSubmit: (input: WorkflowBoardQualifyReviewFindingInput) => Promise<void>;
}) {
  const { card, obligation, snapshot } = props;
  const gt = useGT();
  const id = useId();
  const [disposition, setDisposition] = useState<Disposition | null>(null);
  const [reason, setReason] = useState("");
  const [scope, setScope] = useState("");
  const [owner, setOwner] = useState("");
  const [reviewId, setReviewId] = useState("");
  const [receipts, setReceipts] = useState<readonly string[]>([]);
  const currentSnapshot = card.shipReadiness?.productSnapshotDigest;
  const review = card.reviewReport;
  const eligibleReview =
    review?.status === "completed" &&
    review.verdict === "pass" &&
    review.stageRunId &&
    review.threadId &&
    currentSnapshot &&
    review.productSnapshotDigest === currentSnapshot &&
    review.reviewId !== obligation.originReviewId
      ? review
      : null;
  const checks = checkCandidates(card);
  const fixed = disposition === "fixed";
  const valid =
    disposition !== null &&
    reason.trim() !== "" &&
    scope.trim() !== "" &&
    (disposition !== "defer" || owner.trim() !== "") &&
    (!fixed ||
      (eligibleReview?.reviewId === reviewId &&
        receipts.length > 0 &&
        receipts.length <= 32 &&
        receipts.every((id) => checks.some((check) => check.id === id))));
  const qualification = obligation.qualification;
  return (
    <li
      className="grid gap-3 rounded border p-3 text-xs"
      data-review-finding-id={obligation.findingId}
      tabIndex={-1}
    >
      <h4 className="font-medium wrap-anywhere">
        {obligation.findingId} · {obligation.severity}
      </h4>
      {obligation.summary ? (
        <p className="whitespace-pre-wrap wrap-anywhere">{obligation.summary}</p>
      ) : null}
      <p>
        {obligation.status === "qualified" ? (
          <T>Current remediation qualified</T>
        ) : obligation.status === "recoveryPending" ? (
          <T>Finding recovery requires explicit qualification</T>
        ) : (
          <T>Finding remediation remains pending</T>
        )}
      </p>
      {obligation.reason ? (
        <p className="whitespace-pre-wrap wrap-anywhere">{obligation.reason}</p>
      ) : null}
      <details className="break-all">
        <summary>
          <T>Original finding identities</T>
        </summary>
        <dl className="mt-2 grid gap-x-2 gap-y-1 sm:grid-cols-[auto_1fr]">
          <dt>
            <T>Original Review</T>
          </dt>
          <dd>{obligation.originReviewId}</dd>
          <dt>
            <T>Original finding digest</T>
          </dt>
          <dd>{obligation.originFindingDigest}</dd>
          <dt>
            <T>Current remediation subject</T>
          </dt>
          <dd>{snapshot.subjectDigest}</dd>
        </dl>
      </details>
      {qualification ? (
        <section className="grid gap-1 rounded border p-2">
          <h5 className="font-medium">
            <T>Recorded disposition</T>
          </h5>
          <p>{dispositionLabel(qualification.disposition, gt)}</p>
          <p className="whitespace-pre-wrap wrap-anywhere">{qualification.scope}</p>
          <p className="whitespace-pre-wrap wrap-anywhere">{qualification.reason}</p>
          {qualification.owner ? (
            <p>
              <T>Owner</T>: {qualification.owner}
            </p>
          ) : null}
          <p className="break-all text-muted-foreground">
            {qualification.qualificationId} · {qualification.qualificationDigest}
          </p>
          <details className="break-all">
            <summary>
              <T>Recorded evidence</T>
            </summary>
            <p>
              {qualification.sourceDigest} · {qualification.snapshotDigest}
            </p>
            <p>{qualification.verificationReviewId}</p>
            <ul>
              {qualification.checkReceiptIds.map((receipt) => (
                <li key={receipt}>{receipt}</li>
              ))}
            </ul>
            <p>
              {qualification.qualifiedBy} · {qualification.qualifiedAt}
            </p>
          </details>
          {qualification.disposition === "defer" ? (
            <p>
              <T>Deferred findings remain blocking.</T>
            </p>
          ) : null}
        </section>
      ) : null}
      <details>
        <summary className="cursor-pointer font-medium">
          <T>Record explicit remediation</T>
        </summary>
        <form
          className="mt-3 grid gap-3"
          onSubmit={(event) => {
            event.preventDefault();
            if (!valid || !props.canSubmit || props.submitting || !disposition) return;
            void props.onSubmit({
              projectId: card.projectId,
              cardId: card.cardId,
              expectedRevision: snapshot.cardRevision,
              expectedSubjectDigest: snapshot.subjectDigest,
              commandId: randomUUID(),
              findingId: obligation.findingId,
              disposition,
              reason: reason.trim(),
              scope: scope.trim(),
              owner: disposition === "defer" ? owner.trim() : null,
              verificationReviewId: fixed ? reviewId : null,
              checkReceiptIds: fixed ? [...receipts] : [],
            });
          }}
        >
          <div className="grid gap-1">
            <label htmlFor={`${id}-disposition`}>
              {gt("Disposition for {findingId}", { findingId: obligation.findingId })}
            </label>
            <Select
              value={disposition}
              disabled={!props.canSubmit || props.submitting}
              onValueChange={(value) => {
                if (value && DISPOSITIONS.includes(value)) setDisposition(value);
              }}
            >
              <SelectTrigger id={`${id}-disposition`}>
                <SelectValue placeholder={gt("Choose a disposition")} />
              </SelectTrigger>
              <SelectPopup>
                {DISPOSITIONS.map((value) => (
                  <SelectItem key={value} value={value}>
                    {dispositionLabel(value, gt)}
                  </SelectItem>
                ))}
              </SelectPopup>
            </Select>
          </div>
          <label className="grid gap-1" htmlFor={`${id}-scope`}>
            <span>{gt("Scope for {findingId}", { findingId: obligation.findingId })}</span>
            <Textarea
              id={`${id}-scope`}
              value={scope}
              onChange={(event) => setScope(event.target.value)}
              disabled={!props.canSubmit || props.submitting}
            />
          </label>
          <label className="grid gap-1" htmlFor={`${id}-reason`}>
            <span>{gt("Reason for {findingId}", { findingId: obligation.findingId })}</span>
            <Textarea
              id={`${id}-reason`}
              value={reason}
              onChange={(event) => setReason(event.target.value)}
              disabled={!props.canSubmit || props.submitting}
            />
          </label>
          {disposition === "defer" ? (
            <>
              <label className="grid gap-1" htmlFor={`${id}-owner`}>
                <span>{gt("Owner for {findingId}", { findingId: obligation.findingId })}</span>
                <Input
                  id={`${id}-owner`}
                  value={owner}
                  onChange={(event) => setOwner(event.target.value)}
                  disabled={!props.canSubmit || props.submitting}
                />
              </label>
              <p>
                <T>Deferral records an owner and scope; the finding remains blocking.</T>
              </p>
            </>
          ) : null}
          {fixed ? (
            <section className="grid gap-3 rounded border p-3">
              <p>
                <T>
                  Choose a current passing independent Review and exact native Check receipts.
                  Native source and evidence guards revalidate every selection.
                </T>
              </p>
              <div className="grid gap-1">
                <label htmlFor={`${id}-review`}>
                  {gt("Passing Review for {findingId}", { findingId: obligation.findingId })}
                </label>
                <Select
                  value={reviewId || null}
                  disabled={!eligibleReview || !props.canSubmit || props.submitting}
                  onValueChange={(value) => {
                    if (value === eligibleReview?.reviewId) setReviewId(value);
                  }}
                >
                  <SelectTrigger id={`${id}-review`}>
                    <SelectValue placeholder={gt("Choose a passing Review")} />
                  </SelectTrigger>
                  <SelectPopup>
                    {eligibleReview ? (
                      <SelectItem value={eligibleReview.reviewId}>
                        {eligibleReview.reviewId}
                      </SelectItem>
                    ) : null}
                  </SelectPopup>
                </Select>
              </div>
              {!eligibleReview || checks.length === 0 ? (
                <p>
                  <T>
                    Run a fresh independent Review and task-owned native Checks on the current
                    source before confirming a fix.
                  </T>
                </p>
              ) : null}
              {checks.map((check) => (
                <label key={check.id} className="flex items-start gap-2">
                  <Checkbox
                    checked={receipts.includes(check.id!)}
                    disabled={
                      !props.canSubmit ||
                      props.submitting ||
                      (receipts.length >= 32 && !receipts.includes(check.id!))
                    }
                    onCheckedChange={(checked) =>
                      setReceipts((current) =>
                        checked === true
                          ? [...current, check.id!]
                          : current.filter((id) => id !== check.id),
                      )
                    }
                  />
                  <span className="wrap-anywhere">
                    {check.checkId} · {check.id}
                  </span>
                </label>
              ))}
            </section>
          ) : null}
          <div>
            <Button
              type="submit"
              variant="outline"
              size="sm"
              disabled={!valid || !props.canSubmit || props.submitting}
            >
              <T>Record remediation qualification</T>
            </Button>
          </div>
        </form>
      </details>
    </li>
  );
}

export function WorkflowBoardReviewRemediation(props: {
  readonly environmentId: EnvironmentId;
  readonly card: WorkflowCardDetail;
}) {
  const { environmentId, card } = props;
  const gt = useGT();
  const messages = useMessages();
  const read = useAtomValue(workflowBoard.reviewRemediationReadPermissionAtom(environmentId));
  const permitted = useAtomValue(workflowBoard.qualifyReviewFinding.permissionAtom(environmentId));
  const query = useEnvironmentQuery(
    read
      ? workflowBoard.reviewRemediation({
          environmentId,
          input: { projectId: card.projectId, cardId: card.cardId },
        })
      : null,
  );
  const qualify = useAtomCommand(workflowBoard.qualifyReviewFinding, {
    label: "workflow board qualify review finding",
    reportFailure: false,
  });
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [recorded, setRecorded] = useState<string | null>(null);
  const inFlight = useRef(false);
  const snapshot = query.data;
  const current = query.isSuccess && !query.isPending && snapshot?.cardRevision === card.revision;
  const submit = async (input: WorkflowBoardQualifyReviewFindingInput) => {
    if (!permitted || !current || inFlight.current) return;
    inFlight.current = true;
    setPending(true);
    setError(null);
    return runWithCleanup(
      async () => {
        const result = await qualify({ environmentId, input });
        if (result._tag === "Failure")
          setError(
            workflowBoardErrorMessage(Cause.squash(result.cause), messages) ??
              gt("Could not record the current remediation qualification."),
          );
        else setRecorded(result.value.qualificationDigest);
        query.refresh();
      },
      () => {
        inFlight.current = false;
        setPending(false);
      },
    );
  };
  return (
    <section
      className="grid gap-3 rounded-lg border p-3"
      aria-label={gt("Native Review remediation")}
    >
      <h3 className="text-sm font-medium">
        <T>Native Review remediation</T>
      </h3>
      <p className="text-xs text-muted-foreground">
        <T>
          Earlier findings remain visible after later Reviews. Qualify each finding explicitly
          against the current source; a later passing Review does not close it automatically.
        </T>
      </p>
      {query.error || error ? (
        <p role="alert" className="text-xs text-destructive">
          {query.error ?? error}
        </p>
      ) : null}
      {query.isPending ? (
        <p className="text-xs">
          <T>Reading native finding obligations…</T>
        </p>
      ) : null}
      {snapshot && !current ? (
        <p className="text-xs">
          <T>Finding context changed. Refresh the current card and remediation before deciding.</T>
        </p>
      ) : null}
      <div>
        <Button
          variant="outline"
          size="sm"
          disabled={!read || pending}
          onClick={() => query.refresh()}
        >
          <T>Refresh remediation</T>
        </Button>
      </div>
      {snapshot?.obligations.length === 0 ? (
        <p className="text-xs">
          <T>No tracked native findings were returned.</T>
        </p>
      ) : null}
      {snapshot ? (
        <ul className="grid gap-3">
          {snapshot.obligations.map((obligation) => (
            <RemediationFinding
              key={`${card.cardId}:${snapshot.subjectDigest}:${obligation.findingId}`}
              card={card}
              snapshot={snapshot}
              obligation={obligation}
              canSubmit={permitted && current}
              submitting={pending}
              onSubmit={submit}
            />
          ))}
        </ul>
      ) : null}
      {recorded ? (
        <p className="break-all text-xs">
          <T>Qualification recorded</T> · {recorded}
        </p>
      ) : null}
    </section>
  );
}
