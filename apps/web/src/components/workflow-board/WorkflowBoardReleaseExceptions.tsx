import type {
  ProductReleaseCandidate,
  ProductReleaseCommandInput,
  ProductReleaseSnapshot,
  ProductTargetContent,
} from "@legioncode/contracts";
import { T, useGT } from "gt-react";
import { useState } from "react";

import { Button } from "../ui/button";
import { Dialog, DialogPopup, DialogTitle } from "../ui/dialog";
import { WorkflowBoardTextField } from "./WorkflowBoardFormFields";

type Action = ProductReleaseCommandInput["action"];
type ExceptionAction = Extract<Action, { type: "authorizeException" }>;
type Version = Pick<ProductReleaseSnapshot, "revision" | "currentBaselineId">;

function ExceptionEditor(props: {
  readonly action: ExceptionAction;
  readonly busy: boolean;
  readonly error: string | null;
  readonly onCancel: () => void;
  readonly onSave: (action: ExceptionAction) => void;
}) {
  const gt = useGT();
  const [action, setAction] = useState(props.action);
  const ready = [
    action.operation,
    action.reason,
    action.consequences,
    action.owner,
    action.revisitCondition,
  ].every((value) => value.trim().length > 0);
  return (
    <form
      className="grid gap-3"
      onSubmit={(event) => {
        event.preventDefault();
        if (ready && !props.busy) props.onSave(action);
      }}
    >
      <DialogTitle>
        <T>Authorize requirement exception</T>
      </DialogTitle>
      <p className="break-all text-xs">
        {action.candidateId} · {action.requirementId} · {action.criterionId}
      </p>
      <p className="text-xs text-muted-foreground">
        <T>Delivery permission and strict verification are separate.</T>
      </p>
      {props.error ? <p role="alert">{props.error}</p> : null}
      <fieldset disabled={props.busy} className="grid gap-3">
        <WorkflowBoardTextField
          label={gt("Manual delivery operation")}
          value={action.operation}
          onChange={(operation) => setAction({ ...action, operation })}
        />
        <WorkflowBoardTextField
          label={gt("Reason")}
          rows={2}
          value={action.reason}
          onChange={(reason) => setAction({ ...action, reason })}
        />
        <WorkflowBoardTextField
          label={gt("Consequences")}
          rows={2}
          value={action.consequences}
          onChange={(consequences) => setAction({ ...action, consequences })}
        />
        <WorkflowBoardTextField
          label={gt("Accountable owner")}
          value={action.owner}
          onChange={(owner) => setAction({ ...action, owner })}
        />
        <WorkflowBoardTextField
          label={gt("Revisit condition")}
          value={action.revisitCondition}
          onChange={(revisitCondition) => setAction({ ...action, revisitCondition })}
        />
        <WorkflowBoardTextField
          label={gt("Compensating measures")}
          rows={2}
          value={action.compensatingMeasures ?? ""}
          onChange={(compensatingMeasures) =>
            setAction({
              ...action,
              compensatingMeasures: compensatingMeasures.trim() ? compensatingMeasures : null,
            })
          }
        />
      </fieldset>
      <div className="flex justify-end gap-2">
        <Button
          type="button"
          size="sm"
          variant="outline"
          disabled={props.busy}
          onClick={props.onCancel}
        >
          <T>Cancel</T>
        </Button>
        <Button type="submit" size="sm" disabled={!ready || props.busy}>
          <T>Authorize exception</T>
        </Button>
      </div>
    </form>
  );
}

export function WorkflowBoardReleaseExceptions(props: {
  readonly candidate: ProductReleaseCandidate;
  readonly target: ProductTargetContent | null;
  readonly available: boolean;
  readonly canMutate: boolean;
  readonly version: Version;
  readonly pending: boolean;
  readonly onAction: (action: Action, version: Version) => Promise<string | null>;
}) {
  const gt = useGT();
  const candidate = props.candidate;
  const [editor, setEditor] = useState<{ action: ExceptionAction; version: Version } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const allowed = candidate.content.criteria.filter(
    (criterion) =>
      criterion.phase === "preDelivery" &&
      criterion.subjectKind === "requirement" &&
      props.target?.requirements.some(
        (requirement) =>
          requirement.id === criterion.subjectId && requirement.allowReleaseException === true,
      ),
  );
  const records = candidate.releaseExceptions ?? [];
  if (!props.available && records.length === 0) return null;
  const apply = async (action: Action, version: Version) => {
    if (!props.available || !props.canMutate || props.pending) return;
    const failure = await props.onAction(action, version);
    setError(failure);
    if (failure === null) setEditor(null);
  };
  return (
    <section className="grid gap-3 rounded-md border p-3 text-xs">
      <h3 className="text-sm font-semibold">
        <T>Delivery exceptions</T>
      </h3>
      <p className="text-muted-foreground">
        <T>Delivery permission and strict verification are separate.</T>
      </p>
      {error && !editor ? <p role="alert">{error}</p> : null}
      {props.available
        ? allowed.map((criterion) => (
            <div key={criterion.id} className="flex flex-wrap items-center gap-2">
              <span>
                {criterion.subjectId} · {criterion.id}
              </span>
              <Button
                type="button"
                size="xs"
                variant="outline"
                disabled={!props.canMutate || props.pending || !candidate.baselineCurrent}
                onClick={() => {
                  setError(null);
                  setEditor({
                    version: props.version,
                    action: {
                      type: "authorizeException",
                      candidateId: candidate.candidateId,
                      candidateDigest: candidate.digest,
                      requirementId: criterion.subjectId,
                      criterionId: criterion.id,
                      operation: "",
                      reason: "",
                      consequences: "",
                      owner: "",
                      revisitCondition: "",
                    },
                  });
                }}
              >
                <T>Authorize requirement exception</T>
              </Button>
            </div>
          ))
        : null}
      {records.map((record) => (
        <details key={record.exceptionId} className="rounded border p-2">
          <summary className="cursor-pointer">
            {record.requirementId} · {record.criterionId} ·{" "}
            {record.revokedAt ? gt("Revoked exception") : gt("Active exception")}
          </summary>
          <dl className="grid gap-1 break-words pt-2">
            <dt>
              <T>Exception identity</T>
            </dt>
            <dd>
              {record.exceptionId} · {record.digest}
            </dd>
            <dt>
              <T>Candidate identity</T>
            </dt>
            <dd>
              {record.candidateId} · {record.candidateDigest}
            </dd>
            <dt>
              <T>Product baseline</T>
            </dt>
            <dd>
              {record.baselineId} · {record.baselineDigest}
            </dd>
            <dt>
              <T>Manual delivery operation</T>
            </dt>
            <dd>{record.operation}</dd>
            <dt>
              <T>Reason</T>
            </dt>
            <dd>{record.reason}</dd>
            <dt>
              <T>Consequences</T>
            </dt>
            <dd>{record.consequences}</dd>
            <dt>
              <T>Accountable owner</T>
            </dt>
            <dd>{record.owner}</dd>
            <dt>
              <T>Revisit condition</T>
            </dt>
            <dd>{record.revisitCondition}</dd>
            {record.compensatingMeasures ? (
              <>
                <dt>
                  <T>Compensating measures</T>
                </dt>
                <dd>{record.compensatingMeasures}</dd>
              </>
            ) : null}
            <dt>
              <T>Authorized by</T>
            </dt>
            <dd>
              {record.authorizedBy} · {record.authorizedSession} · {record.authorizedAt}
            </dd>
            {record.revokedAt ? (
              <>
                <dt>
                  <T>Revoked by</T>
                </dt>
                <dd>
                  {record.revokedBy} · {record.revokedSession} · {record.revokedAt}
                </dd>
              </>
            ) : null}
          </dl>
          {!record.revokedAt && props.available ? (
            <Button
              type="button"
              size="xs"
              variant="outline"
              disabled={!props.canMutate || props.pending}
              onClick={() =>
                void apply(
                  {
                    type: "revokeException",
                    exceptionId: record.exceptionId,
                    exceptionDigest: record.digest,
                  },
                  props.version,
                )
              }
            >
              <T>Revoke exception</T>
            </Button>
          ) : null}
        </details>
      ))}
      {editor ? (
        <Dialog
          open
          onOpenChange={(open) => {
            if (!open && !props.pending) setEditor(null);
          }}
        >
          <DialogPopup>
            <ExceptionEditor
              action={editor.action}
              busy={props.pending || !props.canMutate || !props.available}
              error={error}
              onCancel={() => setEditor(null)}
              onSave={(action) => void apply(action, editor.version)}
            />
          </DialogPopup>
        </Dialog>
      ) : null}
    </section>
  );
}
