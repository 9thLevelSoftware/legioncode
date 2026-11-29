import { useAtomValue } from "@effect/atom-react";
import { workflowBoardErrorMessage } from "@legioncode/client-runtime/workflow-board";
import {
  WorkflowBoardPreviewDecisionRevisionInput,
  type EnvironmentId,
  type WorkflowBoardDecisionRevisionReceipt,
  type WorkflowBoardDecisionRevisionSubject,
  type WorkflowBoardExplorationDecision,
  type WorkflowCardDetail,
} from "@legioncode/contracts";
import * as Cause from "effect/Cause";
import * as Schema from "effect/Schema";
import { msg, T, useGT, useMessages } from "gt-react";
import { useRef, useState } from "react";
import { randomUUID } from "../../lib/utils";
import { useEnvironmentQuery } from "../../state/query";
import { useAtomCommand } from "../../state/use-atom-command";
import { workflowBoard } from "../../state/workflowBoard";
import { Button } from "../ui/button";
import { WorkflowBoardTextField } from "./WorkflowBoardFormFields";

type Props = {
  readonly environmentId: EnvironmentId;
  readonly card: Pick<WorkflowCardDetail, "projectId" | "cardId" | "revision" | "status">;
  readonly decision: Pick<WorkflowBoardExplorationDecision, "id" | "answer" | "status">;
};
const isPreviewInput = Schema.is(WorkflowBoardPreviewDecisionRevisionInput);

export function WorkflowBoardDecisionRevisionPanel(props: Props) {
  const canRead = useAtomValue(workflowBoard.readPermissionAtom(props.environmentId));
  return canRead ? (
    <Panel
      key={`${props.environmentId}:${props.card.projectId}:${props.card.cardId}:${props.decision.id}`}
      {...props}
    />
  ) : null;
}

function Panel({ environmentId, card, decision }: Props) {
  const gt = useGT();
  const messages = useMessages();
  const canPropose = useAtomValue(
    workflowBoard.proposeDecisionRevision.permissionAtom(environmentId),
  );
  const canAccept = useAtomValue(
    workflowBoard.acceptDecisionRevision.permissionAtom(environmentId),
  );
  const canWithdraw = useAtomValue(
    workflowBoard.withdrawDecisionRevision.permissionAtom(environmentId),
  );
  const propose = useAtomCommand(workflowBoard.proposeDecisionRevision, {
    label: "propose accepted decision revision",
    reportFailure: false,
  });
  const accept = useAtomCommand(workflowBoard.acceptDecisionRevision, {
    label: "accept decision revision",
    reportFailure: false,
  });
  const withdraw = useAtomCommand(workflowBoard.withdrawDecisionRevision, {
    label: "withdraw decision revision",
    reportFailure: false,
  });
  const [open, setOpen] = useState(false);
  const [historyOpen, setHistoryOpen] = useState(false);
  const [answer, setAnswer] = useState("");
  const [reason, setReason] = useState("");
  const [requested, setRequested] = useState<WorkflowBoardPreviewDecisionRevisionInput | null>(
    null,
  );
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const attempts = useRef<Record<string, { key: string; id: string }>>({});
  const scope = { projectId: card.projectId, cardId: card.cardId, decisionId: decision.id };
  const history = useEnvironmentQuery(
    open ? workflowBoard.decisionRevisionHistory({ environmentId, input: scope }) : null,
  );
  const preview = useEnvironmentQuery(
    open && requested
      ? workflowBoard.previewDecisionRevision({ environmentId, input: requested })
      : null,
  );
  const scoped = (subject: WorkflowBoardDecisionRevisionSubject) =>
    subject.projectId === card.projectId &&
    subject.cardId === card.cardId &&
    subject.decisionId === decision.id;
  const currentBasis = (subject: WorkflowBoardDecisionRevisionSubject) =>
    scoped(subject) &&
    subject.expectedRevision === card.revision &&
    subject.previousAnswer === decision.answer;
  const editable =
    decision.status === "resolved" &&
    ["active", "blocked"].includes(card.status) &&
    history.isSuccess &&
    !history.isPending &&
    !history.error &&
    history.data?.requiresImpactReview === true;
  const input = { ...scope, proposedAnswer: answer.trim(), reason: reason.trim() };
  const subject = preview.data;
  const current =
    preview.isSuccess &&
    !preview.isPending &&
    !preview.error &&
    subject !== null &&
    currentBasis(subject) &&
    subject.proposedAnswer === input.proposedAnswer &&
    subject.reason === input.reason;
  const receipts = history.data?.receipts.filter((receipt) => scoped(receipt.subject)) ?? [];
  const pending = receipts.filter((receipt) => receipt.status === "pending");
  const hasPending = pending.length > 0;
  const commandId = (operation: string, key: string) => {
    const previous = attempts.current[operation];
    if (previous?.key === key) return previous.id;
    const id = randomUUID();
    attempts.current[operation] = { key, id };
    return id;
  };
  const record = async () => {
    if (!canPropose || !editable || !current || !subject || busy || hasPending) return;
    setBusy(true);
    setError(null);
    setNotice(null);
    const result = await propose({
      environmentId,
      input: { commandId: commandId("propose", subject.proposalDigest), subject },
    });
    setBusy(false);
    if (result._tag === "Failure")
      setError(
        workflowBoardErrorMessage(Cause.squash(result.cause), messages) ??
          gt("Could not record the decision revision proposal."),
      );
    else if (
      scoped(result.value.subject) &&
      result.value.subject.proposalDigest === subject.proposalDigest
    ) {
      delete attempts.current.propose;
      setNotice(gt("Revision proposal recorded for separate acceptance."));
      history.refresh();
    } else setError(gt("Could not record the decision revision proposal."));
  };
  const settle = async (
    receipt: WorkflowBoardDecisionRevisionReceipt,
    operation: "accept" | "withdraw",
  ) => {
    if (busy || receipt.status !== "pending" || !scoped(receipt.subject)) return;
    if (operation === "accept" && (!canAccept || !editable || !currentBasis(receipt.subject)))
      return;
    if (operation === "withdraw" && !canWithdraw) return;
    setBusy(true);
    setError(null);
    setNotice(null);
    const result = await (operation === "accept" ? accept : withdraw)({
      environmentId,
      input: {
        projectId: card.projectId,
        cardId: card.cardId,
        proposalId: receipt.proposalId,
        expectedProposalDigest: receipt.subject.proposalDigest,
        commandId: commandId(
          operation,
          JSON.stringify([receipt.proposalId, receipt.subject.proposalDigest]),
        ),
      },
    });
    setBusy(false);
    const failure =
      operation === "accept"
        ? gt("Could not accept the decision revision.")
        : gt("Could not withdraw the decision revision.");
    if (result._tag === "Failure")
      setError(workflowBoardErrorMessage(Cause.squash(result.cause), messages) ?? failure);
    else if (
      result.value.proposalId === receipt.proposalId &&
      scoped(result.value.subject) &&
      result.value.subject.proposalDigest === receipt.subject.proposalDigest &&
      result.value.status === (operation === "accept" ? "accepted" : "withdrawn")
    ) {
      if (operation === "accept") setRequested(null);
      setNotice(
        operation === "accept"
          ? gt(
              "Decision revision accepted. Review the Product baseline before resuming affected work.",
            )
          : gt("Decision revision withdrawn."),
      );
      history.refresh();
    } else setError(failure);
  };
  return (
    <details
      className="mt-2 rounded border p-3"
      onToggle={(event) => setOpen(event.currentTarget.open)}
    >
      <summary className="cursor-pointer font-medium">
        <T>Decision revisions</T>
      </summary>
      {open ? (
        <div className="grid gap-3 pt-3">
          <p>
            <T>Current accepted answer</T>:{" "}
            <span className="whitespace-pre-wrap break-words">
              {decision.answer ?? gt("Not recorded")}
            </span>
          </p>
          <Button
            variant="outline"
            size="sm"
            disabled={busy || history.isPending}
            onClick={() => {
              history.refresh();
              if (requested) preview.refresh();
            }}
          >
            <T>Refresh revision state</T>
          </Button>
          {history.error ? <p role="alert">{history.error}</p> : null}
          {history.isSuccess && history.data?.requiresImpactReview === false ? (
            <p>
              <T>This decision has no current Product impact-review requirement.</T>
            </p>
          ) : null}
          {editable ? (
            <>
              <WorkflowBoardTextField
                label={gt("Proposed answer")}
                value={answer}
                rows={3}
                onChange={setAnswer}
              />
              <WorkflowBoardTextField
                label={gt("Revision reason")}
                value={reason}
                rows={3}
                onChange={setReason}
              />
              <Button
                variant="outline"
                size="sm"
                disabled={
                  busy ||
                  !isPreviewInput(input) ||
                  input.proposedAnswer === decision.answer ||
                  preview.isPending
                }
                onClick={() => {
                  if (!isPreviewInput(input)) return;
                  setError(null);
                  if (requested && JSON.stringify(requested) === JSON.stringify(input))
                    preview.refresh();
                  else setRequested(input);
                }}
              >
                <T>Preview decision revision impact</T>
              </Button>
              {preview.error ? <p role="alert">{preview.error}</p> : null}
              {requested &&
              requested.proposedAnswer !== decision.answer &&
              preview.isSuccess &&
              !current ? (
                <p role="alert">
                  <T>The revision basis or text changed. Preview the current impact again.</T>
                </p>
              ) : null}
              {current && subject ? (
                <>
                  <Subject subject={subject} />
                  <Button
                    variant="outline"
                    size="sm"
                    disabled={!canPropose || busy || hasPending}
                    onClick={() => void record()}
                  >
                    <T>Record revision proposal</T>
                  </Button>
                </>
              ) : null}
            </>
          ) : null}
          {pending.map((receipt) => (
            <section
              className="grid gap-2 rounded border p-2"
              key={receipt.proposalId}
              aria-label={gt("Pending decision revision")}
            >
              <Subject subject={receipt.subject} />
              {!currentBasis(receipt.subject) ? (
                <p>
                  <T>This proposal has an older decision basis. Refresh before acceptance.</T>
                </p>
              ) : null}
              <div className="flex flex-wrap gap-2">
                <Button
                  variant="outline"
                  size="sm"
                  disabled={!canAccept || !editable || !currentBasis(receipt.subject) || busy}
                  onClick={() => void settle(receipt, "accept")}
                >
                  <T>Accept decision revision</T>
                </Button>
                <Button
                  variant="outline"
                  size="sm"
                  disabled={!canWithdraw || busy || history.isPending}
                  onClick={() => void settle(receipt, "withdraw")}
                >
                  <T>Withdraw revision proposal</T>
                </Button>
              </div>
            </section>
          ))}
          {error ? <p role="alert">{error}</p> : null}
          {notice ? <p role="status">{notice}</p> : null}
          <details onToggle={(event) => setHistoryOpen(event.currentTarget.open)}>
            <summary className="cursor-pointer">
              <T>Decision revision history</T>
            </summary>
            {historyOpen ? (
              <div className="grid gap-3 pt-2">
                {receipts.map((receipt) => (
                  <Historical receipt={receipt} key={receipt.proposalId} />
                ))}
              </div>
            ) : null}
          </details>
          {history.data?.truncated ? (
            <p>
              <T>Older decision revision records are omitted from this view.</T>
            </p>
          ) : null}
        </div>
      ) : null}
    </details>
  );
}

function Subject({ subject }: { readonly subject: WorkflowBoardDecisionRevisionSubject }) {
  return (
    <div className="grid gap-2">
      <dl className="grid gap-1 whitespace-pre-wrap break-words">
        <dt>
          <T>Prior accepted answer</T>
        </dt>
        <dd>{subject.previousAnswer}</dd>
        <dt>
          <T>Proposed answer</T>
        </dt>
        <dd>{subject.proposedAnswer}</dd>
        <dt>
          <T>Revision reason</T>
        </dt>
        <dd>{subject.reason}</dd>
      </dl>
      <h5 className="font-medium">
        <T>Affected work</T>
      </h5>
      <ul className="space-y-2">
        {subject.affectedWork.map((work) => (
          <li className="rounded border p-2 break-words" key={work.cardId}>
            <p>
              {work.cardId} · <T>Card revision</T> {work.revision}
            </p>
            <dl>
              <dt>
                <T>Plan digest</T>
              </dt>
              <dd>{work.planDigest ?? <T>Not recorded</T>}</dd>
              <dt>
                <T>Approval IDs</T>
              </dt>
              <dd>{work.approvalIds.join(" · ") || <T>Not recorded</T>}</dd>
            </dl>
          </li>
        ))}
      </ul>
      <details>
        <summary className="cursor-pointer">
          <T>Exact revision basis</T>
        </summary>
        <dl className="break-all">
          <dt>
            <T>Accepted Product baseline</T>
          </dt>
          <dd>
            {subject.acceptedBaselineId} · {subject.acceptedBaselineDigest}
          </dd>
          <dt>
            <T>Source binding digest</T>
          </dt>
          <dd>{subject.sourceBindingDigest}</dd>
          <dt>
            <T>Impact digest</T>
          </dt>
          <dd>{subject.impactDigest}</dd>
          <dt>
            <T>Proposal digest</T>
          </dt>
          <dd>{subject.proposalDigest}</dd>
        </dl>
      </details>
    </div>
  );
}
function Historical({ receipt }: { readonly receipt: WorkflowBoardDecisionRevisionReceipt }) {
  const messages = useMessages();
  const [expanded, setExpanded] = useState(false);
  const statuses = {
    pending: msg("Pending"),
    accepted: msg("Accepted"),
    withdrawn: msg("Withdrawn"),
  };
  return (
    <div className="grid gap-2 rounded border p-2">
      <p>
        {messages(statuses[receipt.status])} · {receipt.proposalId}
      </p>
      <p>
        {receipt.proposedBy} · {receipt.proposedAt}
      </p>
      {receipt.settledAt ? (
        <p>
          {receipt.settledBy} · {receipt.settledAt}
        </p>
      ) : null}
      <details onToggle={(event) => setExpanded(event.currentTarget.open)}>
        <summary className="cursor-pointer">
          <T>Recorded revision details</T>
        </summary>
        {expanded ? <Subject subject={receipt.subject} /> : null}
      </details>
    </div>
  );
}
