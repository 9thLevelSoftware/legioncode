import { runWithCleanup } from "~/lib/runWithCleanup";
import { WorkflowBoardReleaseExceptions } from "./WorkflowBoardReleaseExceptions";
import { useAtomValue } from "@effect/atom-react";
import { IsoDateTime } from "@legioncode/contracts";
import type {
  EnvironmentId,
  ProductReleaseCandidate,
  ProductReleaseCommandInput,
  ProductReleaseCriterion,
  ProductReleaseObservationInput,
  ProductReleaseSnapshot,
  ProductTargetContent,
} from "@legioncode/contracts";
import * as Cause from "effect/Cause";
import { T, useGT } from "gt-react";
import { useRef, useState } from "react";

import { randomUUID } from "../../lib/utils";
import { useAtomCommand } from "../../state/use-atom-command";
import { useEnvironmentQuery } from "../../state/query";
import { workflowBoard } from "../../state/workflowBoard";
import { Alert, AlertDescription } from "../ui/alert";
import { Badge } from "../ui/badge";
import { Button } from "../ui/button";
import { Checkbox } from "../ui/checkbox";
import { Dialog, DialogPopup, DialogTitle } from "../ui/dialog";
import { WorkflowBoardSelectField, WorkflowBoardTextField } from "./WorkflowBoardFormFields";
import {
  releasePhaseLabel,
  WorkflowBoardReleaseCandidateEditor,
} from "./WorkflowBoardReleaseCandidateEditor";
import { WorkflowBoardReleaseDelivery } from "./WorkflowBoardReleaseDelivery";
import { WorkflowBoardIntegrationRefPanel } from "./WorkflowBoardIntegrationRefPanel";
import { WorkflowBoardIntegrationRefRecovery } from "./WorkflowBoardIntegrationRefRecovery";
import { WorkflowBoardTargetCompletion } from "./WorkflowBoardTargetCompletion";
import {
  latestReleaseNativeCheck,
  WorkflowBoardReleaseNativeCheckEvidence,
} from "./WorkflowBoardReleaseNativeCheckEvidence";

type ReleaseVersion = Pick<ProductReleaseSnapshot, "revision" | "currentBaselineId">;
type ReleaseAction = ProductReleaseCommandInput["action"];
type ObservationSubject =
  | {
      readonly kind: "verification" | "accessValidation";
      readonly criterion: ProductReleaseCriterion;
    }
  | { readonly kind: "integration" | "delivery" };
const RESULTS = ["passed", "failed", "pending"] as const;
const BOUNDARIES = ["real", "simulated"] as const;

function ReleaseCandidateHistory(props: {
  readonly history: ProductReleaseSnapshot["candidateHistory"];
}) {
  const gt = useGT();
  const history = props.history;
  if (history === undefined || history.candidates.length === 0) return null;

  return (
    <details className="grid gap-3 rounded-md border p-3 text-sm">
      <summary className="cursor-pointer font-medium">
        <T>Historical release candidates</T> ({history.candidates.length})
      </summary>
      {history.truncated ? (
        <p className="text-xs text-muted-foreground">
          {gt("Showing only the latest {count} historical candidates.", {
            count: history.candidates.length,
          })}
        </p>
      ) : null}
      <ul className="grid gap-3">
        {history.candidates.map((candidate) => (
          <li
            key={`${candidate.candidateId}:${candidate.digest}`}
            className="grid gap-2 border-t pt-3"
          >
            <div className="flex flex-wrap items-center gap-2">
              <h3 className="font-medium">{candidate.title}</h3>
              {candidate.historicalOnly ? (
                <Badge variant="outline">
                  <T>Historical only</T>
                </Badge>
              ) : null}
            </div>
            <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-3 gap-y-1 text-xs text-muted-foreground">
              <dt>
                <T>Candidate identity</T>
              </dt>
              <dd className="break-all">
                {candidate.candidateId} · {candidate.digest}
              </dd>
              <dt>
                <T>Baseline ID</T>
              </dt>
              <dd className="break-all">{candidate.baselineId}</dd>
              <dt>
                <T>Baseline digest</T>
              </dt>
              <dd className="break-all">{candidate.baselineDigest}</dd>
              <dt>
                <T>Artifact identity</T>
              </dt>
              <dd className="break-words">{candidate.artifactIdentity}</dd>
              <dt>
                <T>Integrated source identity</T>
              </dt>
              <dd className="break-words">{candidate.sourceIdentity}</dd>
              <dt>
                <T>Delivery destination</T>
              </dt>
              <dd className="break-words">{candidate.destination}</dd>
              <dt>
                <T>Approved by</T>
              </dt>
              <dd className="break-words">{candidate.approvedBy}</dd>
              <dt>
                <T>Approved at</T>
              </dt>
              <dd className="break-words">{candidate.approvedAt}</dd>
            </dl>
          </li>
        ))}
      </ul>
    </details>
  );
}

function resultLabel(
  result: ProductReleaseObservationInput["result"],
  gt: ReturnType<typeof useGT>,
) {
  switch (result) {
    case "passed":
      return gt("Passed");
    case "failed":
      return gt("Failed");
    case "pending":
      return gt("Pending");
    case "error":
      return gt("Procedure error");
    case "inconclusive":
      return gt("Inconclusive");
  }
}

function accessDependencyStatus(
  status: "pending" | "failed" | "simulated" | "validated",
  gt: ReturnType<typeof useGT>,
) {
  switch (status) {
    case "pending":
      return gt("Access validation pending");
    case "failed":
      return gt("Access validation failed");
    case "simulated":
      return gt("Simulated access validation");
    case "validated":
      return gt("Access validated");
  }
}

function boundaryLabel(
  boundary: ProductReleaseObservationInput["boundary"],
  gt: ReturnType<typeof useGT>,
) {
  return boundary === "real" ? gt("Real environment") : gt("Simulation");
}

function ongoingObservationWindow(
  snapshot: ProductReleaseSnapshot,
  candidate: ProductReleaseCandidate,
  criterion: ProductReleaseCriterion | null,
): ProductReleaseObservationInput["observationWindow"] {
  if (criterion?.phase !== "ongoing" || !criterion.observationWindowSeconds) return undefined;
  const operation = snapshot.deliveryOperations?.findLast(
    (row) =>
      row.candidateId === candidate.candidateId &&
      row.candidateDigest === candidate.digest &&
      row.status === "delivered" &&
      row.artifactIdentity === candidate.content.artifactIdentity &&
      row.sourceIdentity === candidate.content.sourceIdentity &&
      row.destination === candidate.content.destination,
  );
  const outcome = operation?.outcomes.at(-1);
  if (!operation || outcome?.outcome !== "delivered" || outcome.sequence < 1) return undefined;
  const start = Date.parse(outcome.observedAt);
  if (!Number.isFinite(start)) return undefined;
  return {
    operationId: operation.operationId,
    operationDigest: operation.digest,
    deliveredOutcomeSequence: outcome.sequence,
    startedAt: IsoDateTime.make(outcome.observedAt),
    endedAt: IsoDateTime.make(
      new Date(start + criterion.observationWindowSeconds * 1000).toISOString(),
    ),
  };
}

function ReleaseObservationEditor(props: {
  readonly snapshot: ProductReleaseSnapshot;
  readonly classifiedObservationsAvailable: boolean;
  readonly ongoingObservationsAvailable: boolean;
  readonly gitIntegrationAvailable: boolean;
  readonly subject: ObservationSubject;
  readonly candidate: ProductReleaseCandidate;
  readonly changes: ProductReleaseSnapshot["eligibleAcceptedChanges"];
  readonly error: string | null;
  readonly busy: boolean;
  readonly onCancel: () => void;
  readonly onSave: (observation: ProductReleaseObservationInput) => void;
}) {
  const gt = useGT();
  const { subject } = props;
  const criterion = "criterion" in subject ? subject.criterion : null;
  const accessSetup =
    subject.kind === "accessValidation" ? subject.criterion.accessSetup : undefined;
  const receiptIds = props.candidate.content.acceptedChangeReceiptIds;
  const ongoing = subject.kind === "verification" && criterion?.phase === "ongoing";
  const nativeCheckRequired =
    subject.kind === "verification" && criterion?.nativeCheck !== undefined;
  const nativeReceipt =
    nativeCheckRequired && criterion
      ? latestReleaseNativeCheck(props.candidate, criterion.id)
      : undefined;
  const receiptResult = nativeReceipt?.phase === "completed" ? nativeReceipt.result : null;
  const window = ongoingObservationWindow(props.snapshot, props.candidate, criterion);
  const gitAnchor =
    props.gitIntegrationAvailable && subject.kind === "integration"
      ? /^commit:([a-f0-9]{40}|[a-f0-9]{64})$/.exec(props.candidate.content.sourceIdentity)?.[1]
      : undefined;
  const [verifyGitInclusion, setVerifyGitInclusion] = useState(false);
  const [observation, setObservation] = useState<ProductReleaseObservationInput>({
    kind: subject.kind,
    criterionId: criterion?.id ?? null,
    integratedReceiptIds: [],
    artifactIdentity: receiptResult ? props.candidate.content.artifactIdentity : "",
    sourceIdentity: receiptResult ? props.candidate.content.sourceIdentity : "",
    destination: receiptResult ? props.candidate.content.destination : "",
    boundary: "real",
    result: receiptResult ?? "pending",
    procedure: accessSetup?.validationProcedure ?? criterion?.procedure ?? "",
    observationSummary: "",
    limitations: receiptResult ? (nativeReceipt?.limitations ?? "") : "",
    ...(receiptResult && nativeReceipt ? { nativeCheckReceiptId: nativeReceipt.receiptId } : {}),
  });
  const canSave =
    (!nativeCheckRequired || receiptResult !== null) &&
    (!ongoing || (props.ongoingObservationsAvailable && window !== undefined)) &&
    (!verifyGitInclusion ||
      (gitAnchor !== undefined &&
        observation.boundary === "real" &&
        observation.result === "passed" &&
        observation.sourceIdentity === props.candidate.content.sourceIdentity)) &&
    [
      observation.artifactIdentity,
      observation.sourceIdentity,
      observation.destination,
      observation.procedure,
      observation.observationSummary,
      observation.limitations,
    ].every((field) => field.trim() !== "") &&
    (subject.kind !== "integration" ||
      observation.integratedReceiptIds.length === receiptIds.length);
  return (
    <form
      className="grid gap-3"
      onSubmit={(event) => {
        event.preventDefault();
        if (canSave && !props.busy)
          props.onSave({
            ...observation,
            ...(ongoing && window ? { observationWindow: window } : {}),
            ...(verifyGitInclusion && gitAnchor ? { gitIntegrationAnchor: gitAnchor } : {}),
          });
      }}
    >
      <DialogTitle>
        {ongoing ? (
          <div className="grid gap-1 text-xs">
            <p>
              <T>Approved verification procedure</T>: {criterion?.procedure}
            </p>
            {window ? (
              <>
                <p>
                  <T>Observation window starts</T>: {window.startedAt}
                </p>
                <p>
                  <T>Observation window ends</T>: {window.endedAt}
                </p>
                <p>
                  <T>The server requires the complete elapsed window and an actual observation.</T>
                </p>
              </>
            ) : (
              <p>
                <T>A matching managed delivery outcome is required before recording this window.</T>
              </p>
            )}
          </div>
        ) : null}
        {subject.kind === "accessValidation" ? (
          <T>Record access validation</T>
        ) : subject.kind === "delivery" ? (
          <T>Record delivery observation</T>
        ) : subject.kind === "integration" ? (
          <T>Record integration observation</T>
        ) : (
          <T>Record verification observation</T>
        )}
      </DialogTitle>
      {props.error !== null ? (
        <Alert variant="error">
          <AlertDescription>{props.error}</AlertDescription>
        </Alert>
      ) : null}
      {receiptResult && nativeReceipt ? (
        <div className="grid gap-1 break-words text-sm">
          <p>
            <T>Trusted release Check receipt</T> · {nativeReceipt.receiptId}
          </p>
          <p>
            {resultLabel(receiptResult, gt)} · {nativeReceipt.sourceIdentity}
          </p>
        </div>
      ) : (
        <div className="grid gap-3 sm:grid-cols-2">
          <WorkflowBoardTextField
            label={gt("Observed artifact identity")}
            value={observation.artifactIdentity}
            onChange={(artifactIdentity) => setObservation({ ...observation, artifactIdentity })}
          />
          <WorkflowBoardTextField
            label={gt("Observed source identity")}
            value={observation.sourceIdentity}
            onChange={(sourceIdentity) => setObservation({ ...observation, sourceIdentity })}
          />
          <WorkflowBoardTextField
            label={gt("Observed destination")}
            value={observation.destination}
            onChange={(destination) => setObservation({ ...observation, destination })}
          />
          <WorkflowBoardSelectField
            label={gt("Observation boundary")}
            value={observation.boundary}
            options={BOUNDARIES}
            labelFor={(boundary) => boundaryLabel(boundary, gt)}
            onChange={(boundary) => setObservation({ ...observation, boundary })}
          />
          <WorkflowBoardSelectField
            label={gt("Observation result")}
            value={observation.result}
            options={
              props.classifiedObservationsAvailable && subject.kind === "verification"
                ? [...RESULTS, "error", "inconclusive"]
                : RESULTS
            }
            labelFor={(result) => resultLabel(result, gt)}
            onChange={(result) => setObservation({ ...observation, result })}
          />
        </div>
      )}
      {subject.kind === "accessValidation" ? (
        <div className="grid gap-1 text-sm">
          <p>{accessSetup?.validationProcedure}</p>
          <p>{accessSetup?.expectedObservation}</p>
        </div>
      ) : subject.kind !== "verification" ? (
        <WorkflowBoardTextField
          label={
            subject.kind === "delivery" ? gt("Delivery procedure") : gt("Integration procedure")
          }
          value={observation.procedure}
          rows={2}
          onChange={(procedure) => setObservation({ ...observation, procedure })}
        />
      ) : null}
      {subject.kind === "integration" ? (
        <fieldset className="grid gap-2">
          <legend className="mb-2 text-sm font-medium">
            <T>Accepted changes included in the observed build</T>
          </legend>
          {receiptIds.map((id) => {
            const change = props.changes.find((row) => row.id === id);
            return (
              <label key={id} className="flex items-start gap-2 break-words text-sm">
                <Checkbox
                  checked={observation.integratedReceiptIds.includes(id)}
                  onCheckedChange={(checked) =>
                    setObservation((previous) => ({
                      ...previous,
                      integratedReceiptIds: checked
                        ? [...previous.integratedReceiptIds, id]
                        : previous.integratedReceiptIds.filter((receipt) => receipt !== id),
                    }))
                  }
                />
                <span>
                  {change?.title ?? id}
                  {change ? (
                    <span className="block break-all text-xs text-muted-foreground">
                      {change.sourceDigest}
                    </span>
                  ) : null}
                </span>
              </label>
            );
          })}
          {gitAnchor ? (
            <label className="flex items-start gap-2 break-words text-sm">
              <Checkbox checked={verifyGitInclusion} onCheckedChange={setVerifyGitInclusion} />
              <span>
                <T>Verify the accepted changes in Git</T>
                <span className="block text-xs text-muted-foreground">
                  <T>
                    Requires a real, passing observation for the candidate’s exact source commit.
                  </T>
                </span>
              </span>
            </label>
          ) : null}
        </fieldset>
      ) : null}
      <WorkflowBoardTextField
        label={gt("Actual observation")}
        value={observation.observationSummary}
        rows={3}
        onChange={(observationSummary) => setObservation({ ...observation, observationSummary })}
      />
      <WorkflowBoardTextField
        label={gt("Observation limitations")}
        value={observation.limitations}
        rows={2}
        onChange={(limitations) => setObservation({ ...observation, limitations })}
      />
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
        <Button type="submit" size="sm" disabled={props.busy || !canSave}>
          <T>Save observation</T>
        </Button>
      </div>
    </form>
  );
}

function ReleaseCandidate(props: {
  readonly candidate: ProductReleaseCandidate;
  readonly target: ProductTargetContent | null;
  readonly canRecord: boolean;
  readonly managedDelivery: boolean;
  readonly accessSetupSupported?: boolean;
  readonly onRecord: (subject: ObservationSubject) => void;
  readonly canRunNativeCheck: boolean;
  readonly onRunNativeCheck: (criterionId: string) => void;
}) {
  const { candidate, target } = props;
  const gt = useGT();
  const names = new Map<string, string>([
    ...(target?.journeys ?? []).map((row) => [`journey:${row.id}`, row.title] as const),
    ...(target?.requirements ?? []).map((row) => [`requirement:${row.id}`, row.statement] as const),
    ...(target?.finishConditions ?? []).map(
      (row, index) => [`finishCondition:${index + 1}`, row] as const,
    ),
  ]);
  const capabilities = new Map((target?.capabilities ?? []).map((row) => [row.id, row.title]));
  return (
    <section className="grid min-w-0 gap-3">
      <h3 className="break-words text-sm font-semibold">{candidate.content.title}</h3>
      <div className="flex flex-wrap gap-2">
        <Badge variant="outline">
          {candidate.integrationVerified ? <T>Integration verified</T> : <T>Integration pending</T>}
        </Badge>
        <Badge variant={candidate.preDeliveryReady ? "outline" : "warning"}>
          {candidate.preDeliveryReady ? (
            <T>Pre-delivery evidence ready</T>
          ) : (
            <T>Pre-delivery evidence incomplete</T>
          )}
        </Badge>
        <Badge variant="outline">
          {candidate.deliveryObserved ? <T>Delivery observed</T> : <T>Delivery pending</T>}
        </Badge>
        <Badge variant="outline">
          {candidate.scopeVerified ? (
            <T>Candidate scope verified</T>
          ) : (
            <T>Candidate verification pending</T>
          )}
        </Badge>
      </div>
      <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-3 gap-y-1 text-xs">
        <dt>
          <T>Delivery destination</T>
        </dt>
        <dd className="break-words">{candidate.content.destination}</dd>
        <dt>
          <T>Integrated source identity</T>
        </dt>
        <dd className="break-all">{candidate.content.sourceIdentity}</dd>
        <dt>
          <T>Artifact identity</T>
        </dt>
        <dd className="break-all">{candidate.content.artifactIdentity}</dd>
        <dt>
          <T>Candidate capabilities</T>
        </dt>
        <dd className="break-words">
          {candidate.content.capabilityIds.map((id) => capabilities.get(id) ?? id).join(" · ")}
        </dd>
        {candidate.remainingCapabilityIds.length > 0 ? (
          <>
            <dt>
              <T>Capabilities outside this candidate</T>
            </dt>
            <dd className="break-words">
              {candidate.remainingCapabilityIds.map((id) => capabilities.get(id) ?? id).join(" · ")}
            </dd>
          </>
        ) : null}
      </dl>
      <details className="text-xs text-muted-foreground">
        <summary className="cursor-pointer">
          <T>Candidate details</T>
        </summary>
        <dl className="mt-2 grid grid-cols-[auto_minmax(0,1fr)] gap-x-2 gap-y-1 break-all">
          <dt>
            <T>Candidate identity</T>
          </dt>
          <dd>
            {candidate.candidateId} · {candidate.digest}
          </dd>
          <dt>
            <T>Product baseline</T>
          </dt>
          <dd>
            {candidate.baselineId} · {candidate.baselineDigest}
          </dd>
          <dt>
            <T>Approved by</T>
          </dt>
          <dd>
            {candidate.approvedBy} · {candidate.approvedAt}
          </dd>
          <dt>
            <T>Accepted changes</T>
          </dt>
          <dd>{candidate.content.acceptedChangeReceiptIds.join(" · ")}</dd>
        </dl>
      </details>
      {candidate.blockers.length > 0 ? (
        <section className="grid gap-1 rounded-md border p-3">
          <h4 className="text-sm font-medium">
            <T>Open release obligations</T>
          </h4>
          <ul className="list-disc ps-4 text-xs">
            {[...new Set(candidate.blockers)].map((blocker) => (
              <li key={blocker}>{blocker}</li>
            ))}
          </ul>
        </section>
      ) : null}
      {candidate.content.criteria.map((criterion) => {
        const title =
          names.get(`${criterion.subjectKind}:${criterion.subjectId}`) ?? criterion.subjectId;
        const latestVerificationIndex = candidate.observations.findLastIndex(
          (entry) =>
            entry.input.kind === "verification" && entry.input.criterionId === criterion.id,
        );
        const latest = candidate.observations[latestVerificationIndex];
        const latestAccessIndex = candidate.observations.findLastIndex(
          (entry) =>
            entry.input.kind === "accessValidation" && entry.input.criterionId === criterion.id,
        );
        const verificationSuperseded =
          criterion.accessSetup !== undefined &&
          latest !== undefined &&
          latestAccessIndex > latestVerificationIndex;
        const accessDependency = candidate.accessDependencies?.find(
          (row) => row.criterionId === criterion.id,
        );
        const checkReceipt = latestReleaseNativeCheck(candidate, criterion.id);
        const accessReady = criterion.accessSetup
          ? accessDependency?.status === "validated"
          : criterion.accessReady;
        return (
          <section key={criterion.id} className="grid gap-2 rounded-md border p-3">
            <div className="flex flex-wrap items-center gap-2">
              <h4 className="min-w-0 flex-1 break-words text-sm font-medium">{title}</h4>
              <Badge variant="outline">{releasePhaseLabel(criterion.phase, gt)}</Badge>
              {verificationSuperseded ? (
                <Badge variant="warning">
                  <T>Evidence stale</T>
                </Badge>
              ) : latest === undefined ? (
                <Badge variant="outline">
                  <T>Pending</T>
                </Badge>
              ) : (
                <Badge variant="outline">
                  {resultLabel(latest.input.result, gt)} ·{" "}
                  {boundaryLabel(latest.input.boundary, gt)}
                </Badge>
              )}
            </div>
            <p className="whitespace-pre-wrap break-words text-xs">{criterion.procedure}</p>
            <p className="whitespace-pre-wrap break-words text-xs text-muted-foreground">
              {criterion.expectedObservation}
            </p>
            {criterion.accessSetup ? (
              <div className="grid gap-2 rounded-md border p-3 text-xs">
                <h5 className="font-medium">
                  <T>Access setup handoff</T>
                </h5>
                <dl className="grid gap-1 break-words">
                  <dt>
                    <T>Needed capability</T>
                  </dt>
                  <dd>{criterion.accessSetup.capability}</dd>
                  <dt>
                    <T>Affected environment</T>
                  </dt>
                  <dd>{criterion.accessSetup.environment}</dd>
                  <dt>
                    <T>Accountable owner</T>
                  </dt>
                  <dd>{criterion.accessSetup.owner}</dd>
                  <dt>
                    <T>Smallest setup action</T>
                  </dt>
                  <dd>{criterion.accessSetup.setupAction}</dd>
                  <dt>
                    <T>Access validation procedure</T>
                  </dt>
                  <dd>{criterion.accessSetup.validationProcedure}</dd>
                  <dt>
                    <T>Expected access observation</T>
                  </dt>
                  <dd>{criterion.accessSetup.expectedObservation}</dd>
                </dl>
                <p>{accessDependencyStatus(accessDependency?.status ?? "pending", gt)}</p>
                {candidate.accessDependencies?.find((row) => row.criterionId === criterion.id)
                  ?.observationId ? (
                  <p>
                    <T>Access observation</T>:{" "}
                    {
                      candidate.accessDependencies.find((row) => row.criterionId === criterion.id)
                        ?.observationId
                    }
                  </p>
                ) : null}
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  disabled={!props.canRecord || !props.accessSetupSupported}
                  onClick={() => props.onRecord({ kind: "accessValidation", criterion })}
                >
                  <T>Record access validation</T>
                </Button>
              </div>
            ) : (
              <p className="text-xs text-muted-foreground">
                <T>Access available (legacy declaration)</T>:{" "}
                {criterion.accessReady ? gt("Yes") : gt("No")}
              </p>
            )}
            {verificationSuperseded && accessDependency?.status === "validated" ? (
              <p className="text-xs text-muted-foreground">
                <T>Record fresh verification after access validation.</T>
              </p>
            ) : null}
            {criterion.nativeCheck ? (
              <WorkflowBoardReleaseNativeCheckEvidence
                check={criterion.nativeCheck}
                receipt={checkReceipt}
                status={
                  checkReceipt?.result
                    ? resultLabel(checkReceipt.result, gt)
                    : checkReceipt?.phase === "settled"
                      ? gt("Unavailable")
                      : gt("Check outcome unrecorded")
                }
                canRun={
                  props.canRunNativeCheck &&
                  accessReady &&
                  !candidate.nativeCheckReceipts?.some((receipt) => receipt.phase === "claimed")
                }
                onRun={() => props.onRunNativeCheck(criterion.id)}
              />
            ) : null}
            <div>
              <Button
                type="button"
                size="sm"
                variant="outline"
                disabled={
                  !props.canRecord ||
                  (criterion.nativeCheck !== undefined &&
                    (checkReceipt?.phase !== "completed" || checkReceipt.result === null)) ||
                  (criterion.accessSetup !== undefined &&
                    accessDependency?.status !== "validated") ||
                  ((criterion.phase === "postDelivery" || criterion.phase === "ongoing") &&
                    !candidate.deliveryObserved)
                }
                onClick={() => props.onRecord({ kind: "verification", criterion })}
              >
                <T>Record verification observation</T>
              </Button>
            </div>
          </section>
        );
      })}
      <div className="flex flex-wrap gap-2">
        <Button
          type="button"
          size="sm"
          variant="outline"
          disabled={!props.canRecord}
          onClick={() => props.onRecord({ kind: "integration" })}
        >
          <T>Record integration observation</T>
        </Button>
        {props.managedDelivery ? null : (
          <Button
            type="button"
            size="sm"
            variant="outline"
            disabled={!props.canRecord}
            onClick={() => props.onRecord({ kind: "delivery" })}
          >
            <T>Record delivery observation</T>
          </Button>
        )}
      </div>
      {candidate.observations.length > 0 ? (
        <details className="rounded-md border p-3">
          <summary className="cursor-pointer text-sm font-medium">
            <T>Observation history</T>
          </summary>
          <ul className="mt-3 space-y-3 text-xs">
            {[...candidate.observations].reverse().map((record) => (
              <li key={record.observationId} className="grid gap-1 break-words">
                <p className="font-medium">
                  {record.input.kind === "accessValidation" ? <T>Access observation</T> : null}{" "}
                  {record.input.criterionId ??
                    (record.input.kind === "integration"
                      ? gt("Integration observation")
                      : gt("Delivery observation"))}{" "}
                  · {resultLabel(record.input.result, gt)} ·{" "}
                  {boundaryLabel(record.input.boundary, gt)}
                </p>
                <p className="whitespace-pre-wrap">{record.input.observationSummary}</p>
                <p className="whitespace-pre-wrap text-muted-foreground">
                  {record.input.limitations}
                </p>
                <p className="text-muted-foreground">
                  {record.observedBy} · {record.observedAt}
                </p>
                {record.gitIntegrationProof ? (
                  <div className="grid gap-1">
                    <p>
                      <T>Verified Git commit</T>
                    </p>
                    <p className="font-mono break-all">{record.gitIntegrationProof.anchorCommit}</p>
                    <ul className="grid gap-1 font-mono break-all">
                      {record.gitIntegrationProof.acceptedChanges.map((change) => (
                        <li key={change.receiptId}>
                          {change.receiptId} · {change.commitSha} · {change.sourceDigest}
                        </li>
                      ))}
                    </ul>
                  </div>
                ) : null}
              </li>
            ))}
          </ul>
        </details>
      ) : null}
    </section>
  );
}

function ConfiguredLocalDelivery(
  props: Parameters<typeof WorkflowBoardReleaseDelivery>[0] & {
    readonly environmentId: EnvironmentId;
    readonly onRefresh: () => void;
  },
) {
  const gt = useGT();
  const canRead = useAtomValue(workflowBoard.readPermissionAtom(props.environmentId));
  const canRun = useAtomValue(workflowBoard.runLocalDelivery.permissionAtom(props.environmentId));
  const canReconcile = useAtomValue(
    workflowBoard.reconcileLocalDelivery.permissionAtom(props.environmentId),
  );
  const target = useEnvironmentQuery(
    canRead
      ? workflowBoard.localDeliveryTarget({
          environmentId: props.environmentId,
          input: { projectId: props.snapshot.projectId },
        })
      : null,
  );
  const configuredOperation =
    canRead && target.isSuccess && !target.isPending && !target.error
      ? (target.data?.operation ?? null)
      : null;
  const configuredProcedure =
    canRead && target.isSuccess && !target.isPending && !target.error
      ? (target.data?.procedure ?? null)
      : null;
  const run = useAtomCommand(workflowBoard.runLocalDelivery, {
    label: "workflow board run local delivery",
    reportFailure: false,
  });
  const reconcile = useAtomCommand(workflowBoard.reconcileLocalDelivery, {
    label: "workflow board reconcile local delivery",
    reportFailure: false,
  });
  const [pending, setPending] = useState(false);
  const inFlight = useRef(false);
  async function operate(
    kind: "run" | "reconcile",
    operation: NonNullable<ProductReleaseSnapshot["deliveryOperations"]>[number],
  ) {
    const current = props.snapshot.deliveryOperations?.find(
      (row) => row.operationId === operation.operationId,
    );
    if (
      !canRead ||
      !props.canMutate ||
      inFlight.current ||
      current?.digest !== operation.digest ||
      (kind === "run"
        ? !canRun ||
          current.status !== "authorized" ||
          configuredOperation !== current.operation ||
          configuredProcedure !== current.procedure
        : !canReconcile || !["started", "unknown"].includes(current.status))
    )
      return null;
    inFlight.current = true;
    setPending(true);
    return runWithCleanup(
      async () => {
        const result = await (kind === "run" ? run : reconcile)({
          environmentId: props.environmentId,
          input: {
            projectId: props.snapshot.projectId,
            operationId: current.operationId,
            operationDigest: current.digest,
          },
        });
        if (result._tag === "Failure") {
          const failure = Cause.squash(result.cause);
          return failure instanceof Error
            ? failure.message
            : kind === "run"
              ? gt("Could not run local artifact delivery.")
              : gt("Could not reconcile local artifact delivery.");
        }
        if (result.value.release.projectId !== props.snapshot.projectId)
          return gt("Could not reconcile local artifact delivery.");
        return result.value.observation.kind === "unknown" ? result.value.observation.note : null;
      },
      () => {
        inFlight.current = false;
        setPending(false);
        props.onRefresh();
      },
    );
  }
  return (
    <WorkflowBoardReleaseDelivery
      {...props}
      localDeliveryAvailable
      localTargetOperation={configuredOperation}
      localTargetProcedure={configuredProcedure}
      canRunLocalDelivery={canRead && canRun}
      canReconcileLocalDelivery={canRead && canReconcile}
      canMutate={props.canMutate && !pending}
      pending={props.pending || pending}
      onLocalOperation={operate}
    />
  );
}

export function WorkflowBoardReleaseWorkspace(props: {
  readonly environmentId: EnvironmentId;
  readonly snapshot: ProductReleaseSnapshot;
  readonly target: ProductTargetContent | null;
  readonly managedDelivery: boolean;
  readonly accessSetupSupported?: boolean;
  readonly classifiedObservationsAvailable?: boolean;
  readonly ongoingObservationsAvailable?: boolean;
  readonly gitIntegrationAvailable?: boolean;
  readonly nativeCheckAvailable?: boolean;
  readonly integrationRefAvailable?: boolean;
  readonly integrationRefRecoveryAvailable?: boolean;
  readonly releaseExceptionsAvailable?: boolean;
  readonly localDeliveryAvailable?: boolean;
  readonly onRefresh: () => void;
  readonly onOpenDecision?: (cardId: string, decisionId: string) => void;
}) {
  const gt = useGT();
  const { snapshot, target } = props;
  const candidate = snapshot.currentCandidate;
  const earlierClaims =
    snapshot.unresolvedNativeCheckClaims?.filter(
      (claim) => claim.candidateId !== candidate?.candidateId,
    ) ?? [];
  const permitted = useAtomValue(
    workflowBoard.applyReleaseCommand.permissionAtom(props.environmentId),
  );
  const command = useAtomCommand(workflowBoard.applyReleaseCommand, {
    label: "workflow board release command",
    reportFailure: false,
  });
  const canRunNativeCheck = useAtomValue(
    workflowBoard.runReleaseNativeCheck.permissionAtom(props.environmentId),
  );
  const runNativeCheck = useAtomCommand(workflowBoard.runReleaseNativeCheck, {
    label: "workflow board native release check",
    reportFailure: false,
  });
  const nativeCheckInFlight = useRef(false);
  const [editor, setEditor] = useState<
    | {
        readonly type: "candidate";
        readonly version: ReleaseVersion;
        readonly target: ProductTargetContent;
      }
    | {
        readonly type: "observation";
        readonly version: ReleaseVersion;
        readonly candidate: ProductReleaseCandidate;
        readonly subject: ObservationSubject;
      }
    | null
  >(null);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const canMutate = permitted && !pending;

  async function runCandidateCheck(criterionId: string) {
    if (
      !props.nativeCheckAvailable ||
      !canRunNativeCheck ||
      !candidate ||
      !candidate.baselineCurrent ||
      nativeCheckInFlight.current
    )
      return;
    nativeCheckInFlight.current = true;
    setPending(true);
    setError(null);
    return runWithCleanup(
      async () => {
        const result = await runNativeCheck({
          environmentId: props.environmentId,
          input: {
            projectId: snapshot.projectId,
            commandId: randomUUID(),
            expectedRevision: snapshot.revision,
            expectedBaselineId: snapshot.currentBaselineId,
            candidateId: candidate.candidateId,
            candidateDigest: candidate.digest,
            criterionId,
          },
        });
        if (result._tag === "Failure") {
          const failure = Cause.squash(result.cause);
          setError(
            failure instanceof Error ? failure.message : gt("Could not run the release check."),
          );
        }
      },
      () => {
        nativeCheckInFlight.current = false;
        setPending(false);
        props.onRefresh();
      },
    );
  }

  const apply = async (action: ReleaseAction, version: ReleaseVersion, reportError = true) => {
    setPending(true);
    setError(null);
    const result = await command({
      environmentId: props.environmentId,
      input: {
        projectId: snapshot.projectId,
        commandId: randomUUID(),
        expectedRevision: version.revision,
        expectedBaselineId: version.currentBaselineId,
        action,
      },
    });
    setPending(false);
    if (result._tag === "Failure") {
      const failure = Cause.squash(result.cause);
      const message =
        failure instanceof Error ? failure.message : gt("Could not update the release candidate.");
      if (reportError) setError(message);
      return message;
    } else {
      setEditor(null);
      props.onRefresh();
      return null;
    }
  };

  return (
    <section className="mx-auto grid min-h-0 w-full max-w-5xl min-w-0 flex-1 content-start gap-4 overflow-y-auto p-4">
      <header className="flex flex-wrap items-center justify-between gap-2">
        <h2 className="text-base font-semibold">
          <T>Verification &amp; Release</T>
        </h2>
        <Button type="button" size="sm" variant="outline" onClick={props.onRefresh}>
          <T>Refresh</T>
        </Button>
      </header>
      {props.integrationRefRecoveryAvailable ? (
        <WorkflowBoardIntegrationRefRecovery
          environmentId={props.environmentId}
          projectId={snapshot.projectId}
          onRefresh={props.onRefresh}
        />
      ) : null}
      {error === null || editor?.type === "observation" ? null : (
        <Alert variant="error">
          <AlertDescription>{error}</AlertDescription>
        </Alert>
      )}
      {earlierClaims.length > 0 || snapshot.unresolvedNativeCheckClaimsTruncated ? (
        <section className="grid gap-2 rounded-md border p-3 text-xs">
          <h3 className="font-medium">
            <T>Unresolved release checks</T>
          </h3>
          <ul className="grid gap-1">
            {earlierClaims.map((claim) => (
              <li className="break-all" key={claim.receiptId}>
                {claim.candidateId} · {claim.criterionId} · {claim.receiptId} ·{" "}
                {claim.sourceIdentity} · {claim.claimedAt}
              </li>
            ))}
          </ul>
          {snapshot.unresolvedNativeCheckClaimsTruncated ? (
            <p>
              <T>Additional unresolved release checks are outside this view.</T>
            </p>
          ) : null}
        </section>
      ) : null}
      {editor?.type === "candidate" ? (
        <WorkflowBoardReleaseCandidateEditor
          ongoingObservationsAvailable={props.ongoingObservationsAvailable === true}
          target={editor.target}
          changes={snapshot.eligibleAcceptedChanges}
          targetCompletionSupported={snapshot.targetCompletion !== undefined}
          accessSetupSupported={props.accessSetupSupported === true}
          nativeCheckAvailable={props.nativeCheckAvailable === true}
          busy={!canMutate}
          onCancel={() => setEditor(null)}
          onSave={(content) => void apply({ type: "createCandidate", content }, editor.version)}
        />
      ) : (
        <>
          {snapshot.targetCompletion === undefined ? null : (
            <WorkflowBoardTargetCompletion
              onOpenDecision={props.onOpenDecision}
              report={snapshot.targetCompletion}
              target={target}
              environmentId={props.environmentId}
              projectId={snapshot.projectId}
            />
          )}
          {candidate ? (
            <WorkflowBoardReleaseExceptions
              candidate={candidate}
              target={candidate.baselineCurrent ? target : null}
              available={props.releaseExceptionsAvailable === true}
              canMutate={canMutate && editor === null}
              pending={pending}
              version={snapshot}
              onAction={(action, version) => apply(action, version, false)}
            />
          ) : null}
          {props.integrationRefAvailable && candidate ? (
            <WorkflowBoardIntegrationRefPanel
              key={`${candidate.candidateId}:${candidate.digest}`}
              environmentId={props.environmentId}
              snapshot={snapshot}
              onRefresh={props.onRefresh}
            />
          ) : null}
          {props.managedDelivery &&
          (candidate !== null || (snapshot.deliveryOperations?.length ?? 0) > 0) ? (
            props.localDeliveryAvailable ? (
              <ConfiguredLocalDelivery
                key={JSON.stringify([props.environmentId, snapshot.projectId])}
                environmentId={props.environmentId}
                onRefresh={props.onRefresh}
                snapshot={snapshot}
                exceptionsAvailable={props.releaseExceptionsAvailable === true}
                canMutate={canMutate && editor === null}
                pending={pending}
                onAction={(action, version) => apply(action, version, false)}
              />
            ) : (
              <WorkflowBoardReleaseDelivery
                snapshot={snapshot}
                exceptionsAvailable={props.releaseExceptionsAvailable === true}
                canMutate={canMutate && editor === null}
                pending={pending}
                onAction={(action, version) => apply(action, version, false)}
              />
            )
          ) : null}
          {candidate === null ? (
            <p className="text-sm text-muted-foreground">
              <T>No release candidate has been recorded.</T>
            </p>
          ) : (
            <ReleaseCandidate
              candidate={candidate}
              target={candidate.baselineCurrent ? target : null}
              canRecord={canMutate && candidate.baselineCurrent && editor === null}
              managedDelivery={props.managedDelivery}
              accessSetupSupported={props.accessSetupSupported === true}
              canRunNativeCheck={
                props.nativeCheckAvailable === true &&
                canRunNativeCheck &&
                !pending &&
                candidate.baselineCurrent &&
                editor === null
              }
              onRunNativeCheck={(criterionId) => void runCandidateCheck(criterionId)}
              onRecord={(subject) => {
                setError(null);
                setEditor({ type: "observation", version: snapshot, candidate, subject });
              }}
            />
          )}
          {editor?.type === "observation" ? (
            <Dialog
              open
              onOpenChange={(open) => {
                if (!open && !pending) setEditor(null);
              }}
            >
              <DialogPopup>
                <ReleaseObservationEditor
                  classifiedObservationsAvailable={props.classifiedObservationsAvailable === true}
                  snapshot={snapshot}
                  ongoingObservationsAvailable={props.ongoingObservationsAvailable === true}
                  gitIntegrationAvailable={props.gitIntegrationAvailable === true}
                  subject={editor.subject}
                  candidate={editor.candidate}
                  changes={snapshot.eligibleAcceptedChanges}
                  error={error}
                  busy={
                    !canMutate ||
                    (editor.subject.kind === "accessValidation" && !props.accessSetupSupported)
                  }
                  onCancel={() => setEditor(null)}
                  onSave={(observation) =>
                    void apply(
                      {
                        type: "recordObservation",
                        candidateId: editor.candidate.candidateId,
                        candidateDigest: editor.candidate.digest,
                        observation,
                      },
                      editor.version,
                    )
                  }
                />
              </DialogPopup>
            </Dialog>
          ) : null}
          {editor === null ? (
            <div className="grid gap-2">
              {snapshot.currentBaselineId === null ? (
                <p className="text-sm text-muted-foreground">
                  <T>Accept a product baseline before creating a release candidate.</T>
                </p>
              ) : null}
              {snapshot.currentBaselineId !== null &&
              snapshot.eligibleAcceptedChanges.length === 0 ? (
                <p className="text-sm text-muted-foreground">
                  <T>Accept at least one current change before creating a release candidate.</T>
                </p>
              ) : null}
              <div>
                <Button
                  type="button"
                  size="sm"
                  disabled={
                    !canMutate || target === null || snapshot.eligibleAcceptedChanges.length === 0
                  }
                  onClick={() => {
                    if (target !== null)
                      setEditor({ type: "candidate", version: snapshot, target });
                  }}
                >
                  <T>New release candidate</T>
                </Button>
              </div>
            </div>
          ) : null}
        </>
      )}
      <ReleaseCandidateHistory history={snapshot.candidateHistory} />
    </section>
  );
}
