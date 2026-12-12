import { runWithCleanup } from "~/lib/runWithCleanup";
import {
  workflowBoardDeliveryExceptionIds,
  workflowBoardDeliveryAuthorizationCurrent,
} from "@legioncode/client-runtime/workflow-board";
import type {
  ProductReleaseCandidate,
  ProductReleaseCommandInput,
  ProductReleaseDeliveryOperation,
  ProductReleaseDeliveryOutcome,
  ProductReleaseSnapshot,
} from "@legioncode/contracts";
import { T, useGT } from "gt-react";
import { useRef, useState } from "react";

import { Alert, AlertDescription } from "../ui/alert";
import { Badge } from "../ui/badge";
import { Button } from "../ui/button";
import { Dialog, DialogPopup, DialogTitle } from "../ui/dialog";
import { WorkflowBoardSelectField, WorkflowBoardTextField } from "./WorkflowBoardFormFields";

type ReleaseAction = ProductReleaseCommandInput["action"];
type ReleaseVersion = Pick<ProductReleaseSnapshot, "revision" | "currentBaselineId">;
type OutcomeFields = Omit<
  Extract<ReleaseAction, { type: "recordDeliveryOutcome" }>,
  "type" | "operationId" | "operationDigest" | "procedure"
>;
const OUTCOMES = ["delivered", "failed", "notPerformed", "unknown"] as const;

function deliveryStatus(
  status: ProductReleaseDeliveryOperation["status"],
  gt: ReturnType<typeof useGT>,
) {
  switch (status) {
    case "authorized":
      return gt("Authorized");
    case "started":
      return gt("Started");
    case "unknown":
      return gt("Outcome unknown");
    case "delivered":
      return gt("Delivered");
    case "failed":
      return gt("Delivery failed");
    case "notPerformed":
      return gt("Operation not performed");
    case "revoked":
      return gt("Authorization revoked");
    case "superseded":
      return gt("Authorization superseded");
  }
}

function DeliveryEditor(props: {
  readonly candidate: ProductReleaseCandidate;
  readonly exceptionsAvailable: boolean;
  readonly busy: boolean;
  readonly error: string | null;
  readonly onCancel: () => void;
  readonly onSave: (operation: string, procedure: string) => void;
  readonly configuredOperation?: string | undefined;
  readonly configuredProcedure?: string | undefined;
}) {
  const gt = useGT();
  const [operation, setOperation] = useState(props.configuredOperation ?? "");
  const [procedure, setProcedure] = useState(props.configuredProcedure ?? "");
  const exceptionIds = workflowBoardDeliveryExceptionIds(props.candidate, operation);
  const ready =
    operation.trim() !== "" &&
    procedure.trim() !== "" &&
    exceptionIds !== null &&
    (exceptionIds.length === 0 || props.exceptionsAvailable);
  return (
    <form
      className="grid gap-3"
      onSubmit={(event) => {
        event.preventDefault();
        if (ready && !props.busy) props.onSave(operation, procedure);
      }}
    >
      <DialogTitle>
        {props.configuredOperation ? (
          <T>Authorize local artifact delivery</T>
        ) : (
          <T>Authorize manual delivery</T>
        )}
      </DialogTitle>
      {props.error === null ? null : (
        <Alert variant="error">
          <AlertDescription>{props.error}</AlertDescription>
        </Alert>
      )}
      {props.configuredOperation ? (
        <div className="grid gap-1 text-sm">
          <p>
            <T>Configured local delivery operation</T>
          </p>
          <p className="break-all font-mono">{props.configuredOperation}</p>
        </div>
      ) : (
        <WorkflowBoardTextField
          label={gt("Manual delivery operation")}
          value={operation}
          onChange={setOperation}
        />
      )}
      {props.configuredOperation ? (
        <div className="grid gap-1 text-sm">
          <p>
            <T>Delivery procedure</T>
          </p>
          <p className="whitespace-pre-wrap">{props.configuredProcedure}</p>
        </div>
      ) : (
        <WorkflowBoardTextField
          label={gt("Delivery procedure")}
          value={procedure}
          rows={3}
          onChange={setProcedure}
        />
      )}
      {!props.candidate.preDeliveryReady ? (
        <p className="text-xs text-muted-foreground">
          <T>The operation must match every required active exception exactly.</T>
        </p>
      ) : null}
      <DeliveryFormActions busy={props.busy} ready={ready} onCancel={props.onCancel}>
        <T>Authorize operation</T>
      </DeliveryFormActions>
    </form>
  );
}

function DeliveryFormActions(props: {
  readonly busy: boolean;
  readonly ready: boolean;
  readonly onCancel: () => void;
  readonly children: React.ReactNode;
}) {
  return (
    <div className="flex flex-wrap justify-end gap-2">
      <Button
        type="button"
        size="sm"
        variant="outline"
        disabled={props.busy}
        onClick={props.onCancel}
      >
        <T>Cancel</T>
      </Button>
      <Button type="submit" size="sm" disabled={props.busy || !props.ready}>
        {props.children}
      </Button>
    </div>
  );
}

function DeliveryOutcomeEditor(props: {
  readonly operation: ProductReleaseDeliveryOperation;
  readonly busy: boolean;
  readonly error: string | null;
  readonly onCancel: () => void;
  readonly onSave: (observation: OutcomeFields) => void;
}) {
  const gt = useGT();
  const [outcome, setOutcome] = useState<ProductReleaseDeliveryOutcome>("unknown");
  const [details, setDetails] = useState<Omit<OutcomeFields, "outcome">>({
    artifactIdentity: "",
    sourceIdentity: "",
    destination: "",
    observationSummary: "",
    limitations: "",
    remoteIdentity: null,
  });
  const ready = [
    details.artifactIdentity,
    details.sourceIdentity,
    details.destination,
    details.observationSummary,
    details.limitations,
  ].every((value) => value.trim() !== "");
  return (
    <form
      className="grid gap-3"
      onSubmit={(event) => {
        event.preventDefault();
        if (ready && !props.busy) props.onSave({ ...details, outcome });
      }}
    >
      <DialogTitle>
        <T>Record delivery outcome</T>
      </DialogTitle>
      {props.error === null ? null : (
        <Alert variant="error">
          <AlertDescription>{props.error}</AlertDescription>
        </Alert>
      )}
      <p className="break-words text-sm font-medium">{props.operation.operation}</p>
      <WorkflowBoardSelectField
        label={gt("Observation result")}
        value={outcome}
        options={OUTCOMES}
        labelFor={(status) => deliveryStatus(status, gt)}
        onChange={setOutcome}
      />
      <WorkflowBoardTextField
        label={gt("Observed artifact identity")}
        value={details.artifactIdentity}
        onChange={(artifactIdentity) => setDetails({ ...details, artifactIdentity })}
      />
      <WorkflowBoardTextField
        label={gt("Observed source identity")}
        value={details.sourceIdentity}
        onChange={(sourceIdentity) => setDetails({ ...details, sourceIdentity })}
      />
      <WorkflowBoardTextField
        label={gt("Observed destination")}
        value={details.destination}
        onChange={(destination) => setDetails({ ...details, destination })}
      />
      <WorkflowBoardTextField
        label={gt("Remote operation identifier")}
        value={details.remoteIdentity ?? ""}
        onChange={(remoteIdentity) =>
          setDetails({ ...details, remoteIdentity: remoteIdentity.trim() || null })
        }
      />
      <WorkflowBoardTextField
        label={gt("Actual observation")}
        value={details.observationSummary}
        rows={2}
        onChange={(observationSummary) => setDetails({ ...details, observationSummary })}
      />
      <WorkflowBoardTextField
        label={gt("Observation limitations")}
        value={details.limitations}
        rows={2}
        onChange={(limitations) => setDetails({ ...details, limitations })}
      />
      <DeliveryFormActions busy={props.busy} ready={ready} onCancel={props.onCancel}>
        <T>Save outcome</T>
      </DeliveryFormActions>
    </form>
  );
}

function isUnresolved(operation: ProductReleaseDeliveryOperation) {
  return operation.status === "started" || operation.status === "unknown";
}

function localAuthorizationCurrent(
  candidate: ProductReleaseCandidate | null,
  operation: ProductReleaseDeliveryOperation,
) {
  return (
    candidate !== null &&
    candidate.baselineCurrent &&
    candidate.candidateId === operation.candidateId &&
    candidate.digest === operation.candidateDigest &&
    candidate.content.artifactIdentity === operation.artifactIdentity &&
    candidate.content.sourceIdentity === operation.sourceIdentity &&
    candidate.content.destination === operation.destination &&
    workflowBoardDeliveryAuthorizationCurrent(candidate, operation)
  );
}

function OperationDetails(props: { readonly operation: ProductReleaseDeliveryOperation }) {
  const gt = useGT();
  const { operation } = props;
  return (
    <details className="min-w-0 text-xs text-muted-foreground">
      <summary className="cursor-pointer">
        <T>Operation details</T>
      </summary>
      <dl className="mt-2 grid grid-cols-[auto_minmax(0,1fr)] gap-x-2 gap-y-1 break-all">
        {(operation.exceptionIds?.length ?? 0) > 0 ? (
          <>
            <dt>
              <T>Delivery exceptions</T>
            </dt>
            <dd>{operation.exceptionIds?.join(" · ")}</dd>
            {operation.status === "delivered" ? (
              <>
                <dt>
                  <T>Delivered with exceptions</T>
                </dt>
                <dd>{operation.exceptionIds?.length}</dd>
              </>
            ) : null}
          </>
        ) : null}
        <dt>
          <T>Operation identity</T>
        </dt>
        <dd>
          {operation.operationId} · {operation.digest}
        </dd>
        <dt>
          <T>Candidate identity</T>
        </dt>
        <dd>
          {operation.candidateId} · {operation.candidateDigest}
        </dd>
        <dt>
          <T>Artifact identity</T>
        </dt>
        <dd>{operation.artifactIdentity}</dd>
        <dt>
          <T>Integrated source identity</T>
        </dt>
        <dd>{operation.sourceIdentity}</dd>
        <dt>
          <T>Delivery destination</T>
        </dt>
        <dd>{operation.destination}</dd>
        <dt>
          <T>Authorized by</T>
        </dt>
        <dd>
          {operation.authorizedBy} · {operation.authorizedAt}
        </dd>
        {operation.startedBy === null ? null : (
          <>
            <dt>
              <T>Started by</T>
            </dt>
            <dd>
              {operation.startedBy} · {operation.startedAt}
            </dd>
          </>
        )}
        <dt>
          <T>Delivery procedure</T>
        </dt>
        <dd className="whitespace-pre-wrap">{operation.procedure}</dd>
      </dl>
      {operation.outcomes.length === 0 ? null : (
        <ul className="mt-2 grid gap-2">
          {operation.outcomes.map((outcome) => (
            <li key={outcome.sequence}>
              <p className="font-medium">
                {deliveryStatus(outcome.outcome, gt)} · {outcome.observedBy} · {outcome.observedAt}
              </p>
              <p className="whitespace-pre-wrap">{outcome.observationSummary}</p>
              <p className="whitespace-pre-wrap">{outcome.limitations}</p>
              {outcome.remoteIdentity === null ? null : (
                <p className="break-all">{outcome.remoteIdentity}</p>
              )}
            </li>
          ))}
        </ul>
      )}
    </details>
  );
}

export function WorkflowBoardReleaseDelivery(props: {
  readonly exceptionsAvailable?: boolean;
  readonly snapshot: ProductReleaseSnapshot;
  readonly canMutate: boolean;
  readonly pending: boolean;
  readonly onAction: (action: ReleaseAction, version: ReleaseVersion) => Promise<string | null>;
  readonly localDeliveryAvailable?: boolean;
  readonly localTargetOperation?: string | null;
  readonly localTargetProcedure?: string | null;
  readonly canRunLocalDelivery?: boolean;
  readonly canReconcileLocalDelivery?: boolean;
  readonly onLocalOperation?: (
    kind: "run" | "reconcile",
    operation: ProductReleaseDeliveryOperation,
  ) => Promise<string | null>;
}) {
  const gt = useGT();
  const { snapshot } = props;
  const operations = snapshot.deliveryOperations ?? [];
  const candidate = snapshot.currentCandidate;
  const active = operations.find(
    (operation) => isUnresolved(operation) || operation.status === "authorized",
  );
  const [editor, setEditor] = useState<
    | {
        readonly type: "authorize";
        readonly candidate: ProductReleaseCandidate;
        readonly candidateId: string;
        readonly candidateDigest: string;
        readonly version: ReleaseVersion;
        readonly configuredOperation?: string;
        readonly configuredProcedure?: string;
      }
    | {
        readonly type: "outcome";
        readonly operation: ProductReleaseDeliveryOperation;
        readonly version: ReleaseVersion;
      }
    | null
  >(null);
  const [error, setError] = useState<string | null>(null);
  const localInFlight = useRef(false);
  const [localPending, setLocalPending] = useState(false);
  const reserved = active?.operation.startsWith("local-immutable-artifact/v1:") === true;
  const localConfigured =
    props.localDeliveryAvailable &&
    !!props.localTargetProcedure?.trim() &&
    props.localTargetOperation?.startsWith("local-immutable-artifact/v1:") === true;
  const canAuthorize =
    props.canMutate &&
    candidate?.baselineCurrent &&
    (candidate.preDeliveryReady ||
      (props.exceptionsAvailable &&
        candidate.deliveryConstraintsReady &&
        (candidate.requiredExceptionCriterionIds?.length ?? 0) > 0)) &&
    !candidate.deliveryObserved;
  const localOperation = async (kind: "run" | "reconcile") => {
    if (
      !active ||
      !reserved ||
      !props.localDeliveryAvailable ||
      !props.onLocalOperation ||
      !props.canMutate ||
      localInFlight.current ||
      (kind === "run"
        ? !props.canRunLocalDelivery ||
          active.status !== "authorized" ||
          props.localTargetOperation !== active.operation ||
          props.localTargetProcedure !== active.procedure ||
          !localAuthorizationCurrent(candidate, active)
        : !props.canReconcileLocalDelivery || !isUnresolved(active))
    )
      return;
    const onLocalOperation = props.onLocalOperation;
    localInFlight.current = true;
    setLocalPending(true);
    setError(null);
    return runWithCleanup(
      async () => {
        setError(await onLocalOperation(kind, active));
      },
      () => {
        localInFlight.current = false;
        setLocalPending(false);
      },
    );
  };

  const submit = async (action: ReleaseAction, version: ReleaseVersion) => {
    setError(null);
    const failure = await props.onAction(action, version);
    if (failure === null) setEditor(null);
    else setError(failure);
  };

  return (
    <section className="grid min-w-0 gap-2 rounded-md border p-3">
      <h3 className="text-sm font-semibold">
        {reserved ? <T>Local artifact delivery</T> : <T>Manual delivery</T>}
      </h3>
      {operations.some(
        (operation) =>
          operation.candidateId === candidate?.candidateId &&
          operation.status === "delivered" &&
          (operation.exceptionIds?.length ?? 0) > 0,
      ) ? (
        <Badge variant="warning">
          <T>Delivered with exceptions</T>
        </Badge>
      ) : null}
      {error === null || editor !== null ? null : (
        <Alert variant="error">
          <AlertDescription>{error}</AlertDescription>
        </Alert>
      )}
      {active === undefined ? (
        <div className="flex flex-wrap gap-2">
          <Button
            type="button"
            size="sm"
            variant="outline"
            disabled={!canAuthorize}
            onClick={() => {
              if (candidate === null) return;
              setError(null);
              setEditor({
                type: "authorize",
                candidate,
                candidateId: candidate.candidateId,
                candidateDigest: candidate.digest,
                version: snapshot,
              });
            }}
          >
            <T>Authorize manual delivery</T>
          </Button>
          {localConfigured ? (
            <Button
              type="button"
              size="sm"
              variant="outline"
              disabled={!canAuthorize}
              onClick={() => {
                if (!candidate || !props.localTargetOperation || !props.localTargetProcedure)
                  return;
                setError(null);
                setEditor({
                  type: "authorize",
                  candidate,
                  candidateId: candidate.candidateId,
                  candidateDigest: candidate.digest,
                  version: snapshot,
                  configuredOperation: props.localTargetOperation,
                  configuredProcedure: props.localTargetProcedure,
                });
              }}
            >
              <T>Authorize local artifact delivery</T>
            </Button>
          ) : null}
        </div>
      ) : (
        <div className="grid gap-2">
          <div className="flex flex-wrap items-center gap-2">
            <p className="min-w-0 break-words text-sm font-medium">{active.operation}</p>
            <Badge variant={active.status === "unknown" ? "warning" : "outline"}>
              {deliveryStatus(active.status, gt)}
            </Badge>
          </div>
          <OperationDetails operation={active} />
          {reserved ? (
            <div className="grid gap-2">
              {props.localDeliveryAvailable ? (
                active.status === "authorized" ? (
                  <Button
                    type="button"
                    size="sm"
                    disabled={
                      !props.canMutate ||
                      !props.canRunLocalDelivery ||
                      localPending ||
                      props.pending ||
                      props.localTargetOperation !== active.operation ||
                      props.localTargetProcedure !== active.procedure ||
                      !localAuthorizationCurrent(candidate, active)
                    }
                    onClick={() => void localOperation("run")}
                  >
                    <T>Run local artifact delivery</T>
                  </Button>
                ) : (
                  <Button
                    type="button"
                    size="sm"
                    variant="outline"
                    disabled={
                      !props.canMutate ||
                      !props.canReconcileLocalDelivery ||
                      localPending ||
                      props.pending
                    }
                    onClick={() => void localOperation("reconcile")}
                  >
                    <T>Reconcile local artifact delivery</T>
                  </Button>
                )
              ) : (
                <p className="text-xs text-muted-foreground">
                  <T>This operation requires the configured local delivery target.</T>
                </p>
              )}
            </div>
          ) : null}
          {active.status === "authorized" ? (
            <div className="flex flex-wrap gap-2">
              {!reserved ? (
                <>
                  <p className="basis-full text-xs text-muted-foreground">
                    <T>Begin here, then perform the authorized procedure in your delivery tool.</T>
                  </p>
                  <Button
                    type="button"
                    size="sm"
                    disabled={
                      !props.canMutate ||
                      candidate?.candidateId !== active.candidateId ||
                      !candidate.baselineCurrent ||
                      !workflowBoardDeliveryAuthorizationCurrent(candidate, active)
                    }
                    onClick={() =>
                      void submit(
                        {
                          type: "startDelivery",
                          operationId: active.operationId,
                          operationDigest: active.digest,
                        },
                        snapshot,
                      )
                    }
                  >
                    <T>Begin manual delivery</T>
                  </Button>
                </>
              ) : null}
              <Button
                type="button"
                size="sm"
                variant="outline"
                disabled={!props.canMutate || localPending || props.pending}
                onClick={() =>
                  void submit(
                    {
                      type: "revokeDelivery",
                      operationId: active.operationId,
                      operationDigest: active.digest,
                    },
                    snapshot,
                  )
                }
              >
                <T>Revoke authorization</T>
              </Button>
            </div>
          ) : reserved ? null : (
            <>
              <p className="text-xs text-muted-foreground">
                <T>
                  Inspect the destination and record the observed outcome before attempting another
                  delivery.
                </T>
              </p>
              <div>
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  disabled={!props.canMutate}
                  onClick={() => {
                    setError(null);
                    setEditor({ type: "outcome", operation: active, version: snapshot });
                  }}
                >
                  <T>Record delivery outcome</T>
                </Button>
              </div>
            </>
          )}
        </div>
      )}
      {operations.some((operation) => operation !== active) ? (
        <details className="text-xs">
          <summary className="cursor-pointer">
            <T>Delivery operation history</T>
          </summary>
          <ul className="mt-2 grid gap-3">
            {operations
              .filter((operation) => operation !== active)
              .map((operation) => (
                <li key={operation.operationId} className="grid gap-1">
                  <p className="break-words font-medium">
                    {operation.operation} ·{" "}
                    {operation.status === "delivered" && (operation.exceptionIds?.length ?? 0) > 0
                      ? gt("Delivered with exceptions")
                      : deliveryStatus(operation.status, gt)}
                  </p>
                  <OperationDetails operation={operation} />
                </li>
              ))}
          </ul>
        </details>
      ) : null}
      {editor === null ? null : (
        <Dialog
          open
          onOpenChange={(open) => {
            if (!open && !props.pending) setEditor(null);
          }}
        >
          <DialogPopup>
            {editor.type === "authorize" ? (
              <DeliveryEditor
                candidate={editor.candidate}
                configuredOperation={editor.configuredOperation}
                configuredProcedure={editor.configuredProcedure}
                exceptionsAvailable={props.exceptionsAvailable === true}
                error={error}
                busy={
                  !props.canMutate ||
                  props.pending ||
                  localPending ||
                  (editor.configuredOperation !== undefined &&
                    (props.localTargetOperation !== editor.configuredOperation ||
                      props.localTargetProcedure !== editor.configuredProcedure))
                }
                onCancel={() => setEditor(null)}
                onSave={(operation, procedure) =>
                  void submit(
                    {
                      type: "authorizeDelivery",
                      candidateId: editor.candidateId,
                      candidateDigest: editor.candidateDigest,
                      operation,
                      procedure,
                    },
                    editor.version,
                  )
                }
              />
            ) : (
              <DeliveryOutcomeEditor
                operation={editor.operation}
                error={error}
                busy={!props.canMutate}
                onCancel={() => setEditor(null)}
                onSave={(outcome) =>
                  void submit(
                    {
                      ...outcome,
                      type: "recordDeliveryOutcome",
                      operationId: editor.operation.operationId,
                      operationDigest: editor.operation.digest,
                      procedure: editor.operation.procedure,
                    },
                    editor.version,
                  )
                }
              />
            )}
          </DialogPopup>
        </Dialog>
      )}
    </section>
  );
}
