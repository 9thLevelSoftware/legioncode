import { runWithCleanup } from "~/lib/runWithCleanup";
import { useAtomValue } from "@effect/atom-react";
import { workflowBoardErrorMessage } from "@legioncode/client-runtime/workflow-board";
import type {
  EnvironmentId,
  WorkflowBoardApprovalId,
  WorkflowBoardStageDraftAuthorizationInput,
} from "@legioncode/contracts";
import * as Cause from "effect/Cause";
import { T, useGT, useMessages, Var } from "gt-react";
import { useEffect, useRef, useState } from "react";

import { useThreadShell } from "../../state/entities";
import { useEnvironmentQuery } from "../../state/query";
import { useAtomCommand } from "../../state/use-atom-command";
import { workflowBoard } from "../../state/workflowBoard";
import { Button } from "../ui/button";

export function WorkflowBoardStageDraftAuthorization({
  environmentId,
  input,
  specApprovalId,
}: {
  readonly environmentId: EnvironmentId;
  readonly input: WorkflowBoardStageDraftAuthorizationInput;
  readonly specApprovalId?: WorkflowBoardApprovalId;
}) {
  const gt = useGT();
  const messages = useMessages();
  const isPlan = input.stage === "plan";
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const inFlight = useRef(false);
  const canRead = useAtomValue(workflowBoard.stageDraftAuthorizationPermissionAtom(environmentId));
  const canAuthorize = useAtomValue(
    workflowBoard.authorizeStageDraft.permissionAtom(environmentId),
  );
  const canRevoke = useAtomValue(
    workflowBoard.revokeStageDraftAuthorization.permissionAtom(environmentId),
  );
  const query = useEnvironmentQuery(
    canRead ? workflowBoard.stageDraftAuthorization({ environmentId, input }) : null,
  );
  const threadShell = useThreadShell({ environmentId, threadId: input.threadId });
  const turnState = `${threadShell?.latestRun?.runId ?? ""}:${threadShell?.runtime?.activeRunId ?? ""}`;
  const { refresh } = query;
  const shownTurnState = useRef(turnState);
  // oxlint-disable-next-line legioncode/no-unreasoned-state-sync -- An authorization ends with the thread's turn, which the server does not announce as a card change.
  useEffect(() => {
    if (shownTurnState.current === turnState) return;
    shownTurnState.current = turnState;
    refresh();
  }, [refresh, turnState]);
  const authorize = useAtomCommand(workflowBoard.authorizeStageDraft, {
    label: "workflow board authorize stage draft",
    reportFailure: false,
  });
  const revoke = useAtomCommand(workflowBoard.revokeStageDraftAuthorization, {
    label: "workflow board revoke stage draft authorization",
    reportFailure: false,
  });
  const current =
    query.data?.projectId === input.projectId &&
    query.data.cardId === input.cardId &&
    query.data.stageRunId === input.stageRunId &&
    query.data.threadId === input.threadId &&
    (query.data.stage ?? "spec") === (input.stage ?? "spec") &&
    (!isPlan ||
      (specApprovalId !== undefined &&
        query.data.specApprovalId === specApprovalId &&
        query.data.specDigest === input.expectedSpecDigest))
      ? query.data
      : null;
  const ready = canRead && query.isSuccess && current !== null && !query.isPending && !pending;

  async function change(revoking: boolean) {
    if (
      !ready ||
      inFlight.current ||
      (revoking
        ? !canRevoke || current?.status !== "authorized"
        : !canAuthorize || current?.status === "authorized")
    ) {
      return;
    }
    inFlight.current = true;
    setPending(true);
    setError(null);
    return runWithCleanup(
      async () => {
        const result = await (revoking ? revoke : authorize)({ environmentId, input });
        if (result._tag === "Failure") {
          setError(
            workflowBoardErrorMessage(Cause.squash(result.cause), messages) ??
              (isPlan
                ? gt("Could not change the linked Plan draft authorization.")
                : gt("Could not change the linked Spec draft authorization.")),
          );
        }
        query.refresh();
      },
      () => {
        inFlight.current = false;
        setPending(false);
      },
    );
  }

  return (
    <section
      className="grid gap-2 rounded-md border p-3 text-sm"
      aria-label={isPlan ? gt("Plan draft authorization") : gt("Spec draft authorization")}
    >
      <h3 className="font-medium">
        {isPlan ? <T>Plan draft authorization</T> : <T>Spec draft authorization</T>}
      </h3>
      <p className="text-xs text-muted-foreground">
        {isPlan ? (
          <T>
            Starting Plan lets the linked Codex thread save Plan drafts during its first turn.
            Authorize another turn here when you need one. You review and approve every change.
          </T>
        ) : (
          <T>
            Starting Spec lets the linked Codex thread save Spec drafts and challenge concerns
            during its first turn. Authorize another turn here when you need one. You review and
            approve every change.
          </T>
        )}
      </p>
      <div className="flex flex-wrap gap-2">
        {current?.status === "authorized" ? (
          <Button
            variant="outline"
            size="sm"
            disabled={!ready || !canRevoke}
            onClick={() => void change(true)}
          >
            <T>Revoke draft authorization</T>
          </Button>
        ) : (
          <Button
            variant="outline"
            size="sm"
            disabled={!ready || !canAuthorize}
            onClick={() => void change(false)}
          >
            <T>Authorize draft proposals</T>
          </Button>
        )}
      </div>
      {current?.status === "authorized" ? (
        <div role="status" className="grid gap-1 text-xs">
          <p>
            {isPlan ? (
              <T>The linked Plan thread can save drafts until its turn ends.</T>
            ) : (
              <T>The linked Spec thread can save drafts until its turn ends.</T>
            )}
          </p>
          {current.expiresAt ? (
            <p>
              <T>
                Expires at <Var>{current.expiresAt}</Var>
              </T>
            </p>
          ) : null}
        </div>
      ) : current?.status === "revoked" ? (
        <p role="status" className="text-xs">
          <T>Draft authorization revoked.</T>
        </p>
      ) : current ? (
        <p role="status" className="text-xs">
          <T>
            Drafts are not authorized right now. Authorizing starts a turn in the linked thread.
          </T>
        </p>
      ) : null}
      {query.error || error ? (
        <p role="alert" className="text-xs text-destructive">
          {query.error ?? error}
        </p>
      ) : null}
    </section>
  );
}
