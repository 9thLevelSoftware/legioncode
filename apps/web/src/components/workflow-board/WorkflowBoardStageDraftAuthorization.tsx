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
import { useRef, useState } from "react";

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
  const [opened, setOpened] = useState(false);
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
    opened && canRead ? workflowBoard.stageDraftAuthorization({ environmentId, input }) : null,
  );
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
            Allow the linked Codex thread to propose Plan drafts for the accepted Spec in its next
            turn. Review and approve Plan changes in the board.
          </T>
        ) : (
          <T>
            Allow the linked Codex thread to propose Spec drafts and challenge concerns in its next
            turn. Review and approve Spec changes in the board.
          </T>
        )}
      </p>
      <div className="flex flex-wrap gap-2">
        <Button
          variant="outline"
          size="sm"
          disabled={!canRead || pending}
          onClick={() => {
            setOpened(true);
            query.refresh();
          }}
        >
          {opened ? <T>Refresh draft authorization</T> : <T>Inspect draft authorization</T>}
        </Button>
        {current?.status === "authorized" ? (
          <Button
            variant="outline"
            size="sm"
            disabled={!ready || !canRevoke}
            onClick={() => void change(true)}
          >
            <T>Revoke draft authorization</T>
          </Button>
        ) : opened ? (
          <Button
            variant="outline"
            size="sm"
            disabled={!ready || !canAuthorize}
            onClick={() => void change(false)}
          >
            <T>Authorize draft proposals</T>
          </Button>
        ) : null}
      </div>
      {current?.status === "authorized" ? (
        <div role="status" className="grid gap-1 text-xs">
          <p>
            {isPlan ? (
              <T>Draft proposals are authorized. Start a fresh turn in the linked Plan thread.</T>
            ) : (
              <T>Draft proposals are authorized. Start a fresh turn in the linked Spec thread.</T>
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
      ) : null}
      {query.error || error ? (
        <p role="alert" className="text-xs text-destructive">
          {query.error ?? error}
        </p>
      ) : null}
    </section>
  );
}
