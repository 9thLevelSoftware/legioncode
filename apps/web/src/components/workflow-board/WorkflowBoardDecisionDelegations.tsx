import { useAtomValue } from "@effect/atom-react";
import { workflowBoardErrorMessage } from "@legioncode/client-runtime/workflow-board";
import {
  NonNegativeInt,
  type EnvironmentId,
  type WorkflowCardDetail,
  type WorkflowDecisionDelegationAction,
} from "@legioncode/contracts";
import * as Cause from "effect/Cause";
import { T, useGT, useMessages } from "gt-react";
import { useState } from "react";

import { useEnvironmentQuery } from "../../state/query";
import { useAtomCommand } from "../../state/use-atom-command";
import { workflowBoard } from "../../state/workflowBoard";
import { Button } from "../ui/button";
import { Select, SelectItem, SelectPopup, SelectTrigger, SelectValue } from "../ui/select";

export function WorkflowBoardDecisionDelegations(props: {
  readonly environmentId: EnvironmentId;
  readonly card: WorkflowCardDetail;
  readonly stageRunId: string;
}) {
  const gt = useGT();
  const messages = useMessages();
  const [isOpen, setIsOpen] = useState(false);
  const permitted = useAtomValue(
    workflowBoard.decisionDelegationsPermissionAtom(props.environmentId),
  );
  const canManage = useAtomValue(
    workflowBoard.manageDecisionDelegation.permissionAtom(props.environmentId),
  );
  const query = useEnvironmentQuery(
    permitted && isOpen
      ? workflowBoard.decisionDelegations({
          environmentId: props.environmentId,
          input: { cardId: props.card.cardId, stageRunId: props.stageRunId },
        })
      : null,
  );
  const manage = useAtomCommand(workflowBoard.manageDecisionDelegation, {
    label: "workflow decision delegation",
    reportFailure: false,
  });
  const [selectedSession, setSelectedSession] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const data = query.data;
  const selected = data?.eligibleSessions.find((session) => session.sessionId === selectedSession);
  const decisions = props.card.exploration?.decisions ?? [];
  const ready = decisions.filter(
    (decision) =>
      decision.status === "unresolved" &&
      decision.recommendation?.trim() &&
      (decision.dependsOn ?? []).every((id) =>
        decisions.some((parent) => parent.id === id && parent.status === "resolved"),
      ),
  );
  const apply = async (input: WorkflowDecisionDelegationAction) => {
    if (!canManage || busy) return;
    setBusy(true);
    setError(null);
    const result = await manage({ environmentId: props.environmentId, input });
    setBusy(false);
    if (result._tag === "Failure") {
      setError(
        workflowBoardErrorMessage(Cause.squash(result.cause), messages) ??
          gt("Could not update delegation."),
      );
      query.refresh();
    }
  };
  return (
    <details
      className="grid gap-3 rounded-md border p-3 text-xs"
      onToggle={(event) => setIsOpen(event.currentTarget.open)}
    >
      <summary className="cursor-pointer font-medium">
        <T>Delegate a recorded recommendation</T>
      </summary>
      <p className="pt-2 text-muted-foreground">
        <T>
          Delegation permits one session to apply one exact recorded recommendation. Choose a
          session scoped to this Spec thread.
        </T>
      </p>
      {!permitted ? (
        <p>
          <T>You do not have permission to manage decision delegation.</T>
        </p>
      ) : query.error ? (
        <p role="alert">{query.error}</p>
      ) : !data ? (
        <p role="status">
          <T>Loading delegations…</T>
        </p>
      ) : (
        <div className="grid gap-3">
          <Button
            type="button"
            size="xs"
            variant="outline"
            disabled={busy || query.isPending}
            onClick={query.refresh}
          >
            <T>Refresh</T>
          </Button>
          {data.eligibleSessions.length ? (
            <Select
              value={selectedSession}
              disabled={!canManage || busy}
              onValueChange={(value) => setSelectedSession(value ?? "")}
            >
              <SelectTrigger size="sm" aria-label={gt("Eligible Spec session")}>
                <SelectValue>
                  {selected
                    ? (selected.label ??
                      gt("Session {number}", {
                        number: data.eligibleSessions.indexOf(selected) + 1,
                      }))
                    : gt("Choose a session")}
                </SelectValue>
              </SelectTrigger>
              <SelectPopup>
                {data.eligibleSessions.map((session, index) => (
                  <SelectItem key={session.sessionId} value={session.sessionId}>
                    {session.label ?? gt("Session {number}", { number: index + 1 })} · {index + 1}
                  </SelectItem>
                ))}
              </SelectPopup>
            </Select>
          ) : (
            <p>
              <T>
                No eligible session is available for this Spec run. Provision a scoped session
                through the supported host setup, then refresh.
              </T>
            </p>
          )}
          {data.sessionsTruncated || data.grantsTruncated ? (
            <p>
              <T>Additional sessions or grants are omitted.</T>
            </p>
          ) : null}
          {ready.map((decision) => (
            <div key={decision.id} className="grid gap-2 rounded border p-2">
              <p className="font-medium">
                {decision.id} · {decision.prompt}
              </p>
              <p className="whitespace-pre-wrap">{decision.recommendation}</p>
              <Button
                type="button"
                size="xs"
                variant="outline"
                disabled={
                  !canManage ||
                  busy ||
                  !selected ||
                  data.cardRevision !== props.card.revision ||
                  data.grants.some(
                    (entry) => entry.status === "pending" && entry.grant.decisionId === decision.id,
                  )
                }
                onClick={() => {
                  if (selected && decision.recommendation)
                    void apply({
                      type: "grant",
                      cardId: props.card.cardId,
                      decisionId: decision.id,
                      expectedRevision: NonNegativeInt.make(props.card.revision),
                      expectedRecommendation: decision.recommendation,
                      stageRunId: props.stageRunId,
                      granteeSessionId: selected.sessionId,
                    });
                }}
              >
                <T>Delegate this exact recommendation</T>
              </Button>
            </div>
          ))}
          {ready.length === 0 ? (
            <p>
              <T>No pending recommendation is ready for delegation.</T>
            </p>
          ) : null}
          <h4 className="font-medium">
            <T>Your delegation grants</T>
          </h4>
          {data.grants.length === 0 ? (
            <p>
              <T>No delegation grants recorded.</T>
            </p>
          ) : (
            data.grants.map(({ grant, status }) => (
              <details
                key={`${grant.grantId}:${grant.grantVersion}`}
                className="grid gap-2 rounded border p-2"
              >
                <summary className="cursor-pointer">
                  {grant.decisionId} ·{" "}
                  {status === "pending"
                    ? gt("Pending")
                    : status === "revoked"
                      ? gt("Revoked")
                      : status === "used"
                        ? gt("Used")
                        : gt("Inactive")}
                </summary>
                <p className="whitespace-pre-wrap pt-2">{grant.frozenAnswer}</p>
                <dl className="grid gap-1 break-all">
                  <dt>
                    <T>Grant identity</T>
                  </dt>
                  <dd>
                    {grant.grantId} · {grant.grantVersion}
                  </dd>
                  <dt>
                    <T>Card revision</T>
                  </dt>
                  <dd>{grant.cardRevision}</dd>
                  <dt>
                    <T>Granted by</T>
                  </dt>
                  <dd>
                    {grant.grantedBy} · {grant.grantorSessionId}
                  </dd>
                  <dt>
                    <T>Granted session</T>
                  </dt>
                  <dd>
                    {grant.granteeSubject} · {grant.granteeSessionId}
                  </dd>
                  <dt>
                    <T>Spec run and thread</T>
                  </dt>
                  <dd>
                    {grant.stageRunId} · {grant.threadId}
                  </dd>
                  <dt>
                    <T>Granted at</T>
                  </dt>
                  <dd>{grant.grantedAt}</dd>
                  <dt>
                    <T>Expires at</T>
                  </dt>
                  <dd>{grant.expiresAt ?? gt("No explicit grant expiry")}</dd>
                  {grant.revokedAt ? (
                    <>
                      <dt>
                        <T>Revoked at</T>
                      </dt>
                      <dd>{grant.revokedAt}</dd>
                    </>
                  ) : null}
                  {grant.consumedAt ? (
                    <>
                      <dt>
                        <T>Used at</T>
                      </dt>
                      <dd>{grant.consumedAt}</dd>
                    </>
                  ) : null}
                </dl>
                {status === "pending" ? (
                  <Button
                    type="button"
                    size="xs"
                    variant="outline"
                    disabled={!canManage || busy}
                    onClick={() =>
                      void apply({
                        type: "revoke",
                        cardId: props.card.cardId,
                        grantId: grant.grantId,
                        grantVersion: grant.grantVersion,
                      })
                    }
                  >
                    <T>Revoke delegation</T>
                  </Button>
                ) : null}
              </details>
            ))
          )}
        </div>
      )}
      {error ? <p role="alert">{error}</p> : null}
    </details>
  );
}
