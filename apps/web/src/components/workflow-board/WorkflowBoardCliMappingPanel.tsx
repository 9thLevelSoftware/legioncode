import { runWithCleanup } from "~/lib/runWithCleanup";
import { useAtomValue } from "@effect/atom-react";
import {
  buildWorkflowBoardCliMappingConfirmation,
  workflowBoardErrorMessage,
} from "@legioncode/client-runtime/workflow-board";
import type { EnvironmentId, WorkflowCardDetail } from "@legioncode/contracts";
import * as Cause from "effect/Cause";
import { T, useGT, useMessages, Var } from "gt-react";
import { useRef, useState } from "react";

import { randomUUID } from "../../lib/utils";
import { useAtomCommand } from "../../state/use-atom-command";
import { workflowBoard } from "../../state/workflowBoard";
import { Button } from "../ui/button";

export function WorkflowBoardCliMappingPanel(props: {
  readonly card: WorkflowCardDetail;
  readonly environmentId: EnvironmentId;
  readonly phase: "spec" | "plan";
  readonly canConfirmSavedPlan?: boolean;
  readonly onLoadPlan?: () => void;
  readonly onActionError: (message: string | null) => void;
}) {
  const gt = useGT();
  const messages = useMessages();
  const { card, environmentId, phase } = props;
  const canConfirmSpec = useAtomValue(
    workflowBoard.confirmCliSpecMapping.permissionAtom(environmentId),
  );
  const canConfirmPlan = useAtomValue(
    workflowBoard.confirmCliPlanMapping.permissionAtom(environmentId),
  );
  const confirmSpec = useAtomCommand(workflowBoard.confirmCliSpecMapping, {
    label: "confirm CLI Spec mapping",
    reportFailure: false,
  });
  const confirmPlan = useAtomCommand(workflowBoard.confirmCliPlanMapping, {
    label: "confirm CLI Plan mapping",
    reportFailure: false,
  });
  const attempt = useRef<{ key: string; receiptId: string } | null>(null);
  const [submitting, setSubmitting] = useState(false);
  const [completedKey, setCompletedKey] = useState<string | null>(null);
  const review = card.cliAdoptionReview;
  if (!review) return null;

  const mapping = review[phase];
  const { manifestDigest, subjectDigest, predecessorReceiptId, approvedSpecReceiptId } = mapping;
  const key = JSON.stringify([
    card.revision,
    manifestDigest,
    subjectDigest,
    predecessorReceiptId,
    approvedSpecReceiptId,
  ]);
  const canConfirm =
    mapping.status === "confirmable" &&
    (phase === "spec" ? canConfirmSpec : canConfirmPlan && props.canConfirmSavedPlan === true);
  const completed = completedKey === key;

  const confirm = async () => {
    if (!canConfirm || submitting || completed || !manifestDigest || !subjectDigest) return;
    const receiptId = attempt.current?.key === key ? attempt.current.receiptId : randomUUID();
    const request = buildWorkflowBoardCliMappingConfirmation(card, phase, receiptId);
    if (!request) return;
    attempt.current = { key, receiptId };
    setSubmitting(true);
    props.onActionError(null);
    return runWithCleanup(
      async () => {
        const result =
          request.phase === "spec"
            ? await confirmSpec({ environmentId, input: request.input })
            : await confirmPlan({ environmentId, input: request.input });
        if (result._tag === "Failure") {
          props.onActionError(
            workflowBoardErrorMessage(Cause.squash(result.cause), messages) ??
              gt("Could not confirm the CLI source mapping."),
          );
        } else {
          setCompletedKey(key);
        }
      },
      () => {
        setSubmitting(false);
      },
    );
  };

  return (
    <section className="grid gap-2 rounded-lg border p-3" aria-label={gt("CLI source mapping")}>
      <h3 className="text-sm font-medium">
        {phase === "spec" ? <T>CLI Spec mapping</T> : <T>CLI Plan mapping</T>}
      </h3>
      <p className="text-xs text-muted-foreground">
        {mapping.status === "approved" ? (
          <T>Native approval recorded.</T>
        ) : mapping.status === "confirmed" || completed ? (
          <T>Mapping confirmed. Review the native approval separately.</T>
        ) : mapping.status === "confirmable" ? (
          <T>Review the saved draft against the captured source before confirming.</T>
        ) : mapping.status === "blocked" ? (
          <T>Source mapping needs attention.</T>
        ) : (
          <T>Source mapping is pending.</T>
        )}
      </p>
      {mapping.blocker !== null ? (
        <p className="text-xs text-muted-foreground">{mapping.blocker}</p>
      ) : null}
      {mapping.currentReceiptId !== null ? (
        <p className="break-all text-xs text-muted-foreground">
          <T>
            Mapping receipt <Var>{mapping.currentReceiptId}</Var>
          </T>
        </p>
      ) : null}
      <details className="text-xs text-muted-foreground">
        <summary className="cursor-pointer">
          <T>Source and draft identities</T>
        </summary>
        <dl className="mt-2 grid gap-x-2 gap-y-1 break-all sm:grid-cols-[auto_1fr]">
          <dt>
            <T>Captured source</T>
          </dt>
          <dd>{review.sourceDigest}</dd>
          {manifestDigest !== null ? (
            <>
              <dt>
                <T>Source manifest</T>
              </dt>
              <dd>{manifestDigest}</dd>
            </>
          ) : null}
          {subjectDigest !== null ? (
            <>
              <dt>
                <T>Saved draft</T>
              </dt>
              <dd>{subjectDigest}</dd>
            </>
          ) : null}
        </dl>
      </details>
      {props.onLoadPlan !== undefined || (canConfirm && !completed) ? (
        <div className="flex flex-wrap gap-2">
          {props.onLoadPlan !== undefined ? (
            <Button type="button" variant="outline" size="sm" onClick={props.onLoadPlan}>
              <T>Load mapped Plan fields</T>
            </Button>
          ) : null}
          {canConfirm && !completed ? (
            <Button
              type="button"
              variant="outline"
              size="sm"
              disabled={submitting}
              onClick={() => void confirm()}
            >
              {phase === "spec" ? <T>Confirm Spec mapping</T> : <T>Confirm Plan mapping</T>}
            </Button>
          ) : null}
        </div>
      ) : null}
    </section>
  );
}
