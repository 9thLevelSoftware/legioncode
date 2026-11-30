import { useAtomValue } from "@effect/atom-react";
import { workflowBoardErrorMessage } from "@legioncode/client-runtime/workflow-board";
import {
  PositiveInt,
  type EnvironmentId,
  type WorkflowBoardDecisionInvestigationProbeView,
  type WorkflowBoardExplorationDecision,
  type WorkflowCardDetail,
} from "@legioncode/contracts";
import * as Cause from "effect/Cause";
import { msg, T, useGT, useMessages } from "gt-react";
import { useState } from "react";
import { randomUUID } from "../../lib/utils";
import { useEnvironmentQuery } from "../../state/query";
import { useAtomCommand } from "../../state/use-atom-command";
import { workflowBoard } from "../../state/workflowBoard";
import { Button } from "../ui/button";
import { WorkflowBoardIntakeSourceAssessmentResults } from "./WorkflowBoardIntakeSourceAssessment";

export type DecisionInvestigationProbeCard = Pick<
  WorkflowCardDetail,
  "projectId" | "cardId" | "revision" | "stage" | "status"
>;
export type DecisionInvestigationProbeDecision = Pick<
  WorkflowBoardExplorationDecision,
  "id" | "status" | "followup"
>;
type Props = {
  readonly environmentId: EnvironmentId;
  readonly card: DecisionInvestigationProbeCard;
  readonly decision: DecisionInvestigationProbeDecision;
};

export function WorkflowBoardDecisionInvestigationProbe(props: Props) {
  const canRead = useAtomValue(workflowBoard.readPermissionAtom(props.environmentId));
  return canRead ? (
    <Probe
      key={`${props.environmentId}:${props.card.projectId}:${props.card.cardId}:${props.decision.id}`}
      {...props}
    />
  ) : null;
}

function Probe({ environmentId, card, decision }: Props) {
  const gt = useGT();
  const messages = useMessages();
  const canRun = useAtomValue(
    workflowBoard.runDecisionInvestigationProbe.permissionAtom(environmentId),
  );
  const command = useAtomCommand(workflowBoard.runDecisionInvestigationProbe, {
    label: "run decision investigation probe",
    reportFailure: false,
  });
  const [opened, setOpened] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [recorded, setRecorded] = useState(false);
  const [request, setRequest] = useState<{ subject: string; commandId: string } | null>(null);
  const query = useEnvironmentQuery(
    opened
      ? workflowBoard.decisionInvestigationProbeState({
          environmentId,
          input: { projectId: card.projectId, cardId: card.cardId, decisionId: decision.id },
        })
      : null,
  );
  const state =
    query.data?.projectId === card.projectId &&
    query.data.cardId === card.cardId &&
    query.data.decisionId === decision.id
      ? query.data
      : null;
  const current =
    query.isSuccess && !query.isPending && !query.error && state?.revision === card.revision;
  const savedInvestigation =
    decision.followup?.content.kind === "investigation" &&
    !!decision.followup.content.investigation;
  const eligible =
    canRun &&
    current &&
    state.currentInvestigationDigest !== null &&
    card.stage === "spec" &&
    ["active", "blocked"].includes(card.status) &&
    decision.status === "unresolved" &&
    savedInvestigation;
  const run = async () => {
    if (!eligible || busy || !state?.currentInvestigationDigest) return;
    const subject = JSON.stringify([
      card.projectId,
      card.cardId,
      decision.id,
      card.revision,
      state.currentInvestigationDigest,
    ]);
    const commandId = request?.subject === subject ? request.commandId : randomUUID();
    setRequest({ subject, commandId });
    setBusy(true);
    setError(null);
    setRecorded(false);
    const result = await command({
      environmentId,
      input: {
        projectId: card.projectId,
        cardId: card.cardId,
        decisionId: decision.id,
        commandId,
        expectedRevision: PositiveInt.make(card.revision),
        expectedInvestigationDigest: state.currentInvestigationDigest,
        kind: "intakeSourceFreshness",
      },
    });
    setBusy(false);
    if (result._tag === "Failure")
      setError(
        workflowBoardErrorMessage(Cause.squash(result.cause), messages) ??
          gt("Could not run the investigation probe."),
      );
    else {
      setRecorded(true);
      setRequest(null);
      query.refresh();
    }
  };
  const receipts =
    state?.receipts.filter(
      ({ receipt }) =>
        receipt.input.projectId === card.projectId &&
        receipt.input.cardId === card.cardId &&
        receipt.input.decisionId === decision.id,
    ) ?? [];
  const latest = receipts[0];
  return (
    <section
      className="grid gap-2 rounded border p-3"
      aria-label={gt("Native investigation probe")}
    >
      <h4 className="font-medium">
        <T>Native investigation probe</T>
      </h4>
      <p>
        <T>
          Compare the current project files with their saved intake capture. Review the result
          before deciding.
        </T>
      </p>
      <Button
        variant="outline"
        size="sm"
        disabled={query.isPending || busy}
        onClick={() => {
          if (opened) query.refresh();
          else setOpened(true);
        }}
      >
        <T>Inspect probe state and receipts</T>
      </Button>
      {opened ? (
        <>
          {savedInvestigation ? (
            <p className="text-muted-foreground">
              <T>Uses the saved investigation. Unsaved follow-up edits are preserved.</T>
            </p>
          ) : null}
          {query.isPending ? (
            <p>
              <T>Loading probe metadata…</T>
            </p>
          ) : query.error ? (
            <p role="alert">{query.error}</p>
          ) : !current ? (
            <p role="alert">
              <T>Refresh this card before running its investigation probe.</T>
            </p>
          ) : null}
          {card.stage === "spec" && decision.status === "unresolved" && savedInvestigation ? (
            <Button
              variant="outline"
              size="sm"
              disabled={!eligible || busy}
              onClick={() => void run()}
            >
              <T>Run source freshness probe</T>
            </Button>
          ) : null}
          {error ? <p role="alert">{error}</p> : null}
          {recorded ? (
            <p role="status">
              <T>Probe recorded. Review its dated receipt separately from the decision.</T>
            </p>
          ) : null}
          {latest ? (
            <Receipt view={latest} staleCard={state?.revision !== card.revision} />
          ) : state && !query.isPending ? (
            <p>
              <T>No recorded probe receipt.</T>
            </p>
          ) : null}
          {receipts.length > 1 ? (
            <details>
              <summary className="cursor-pointer">
                <T>Earlier probe receipts</T>
              </summary>
              <div className="grid gap-3">
                {receipts.slice(1).map((view) => (
                  <Receipt
                    key={view.receipt.receiptDigest}
                    view={view}
                    staleCard={state?.revision !== card.revision}
                    earlier
                  />
                ))}
              </div>
            </details>
          ) : null}
          {state?.truncated ? (
            <p>
              <T>Older probe receipts are omitted from this view.</T>
            </p>
          ) : null}
        </>
      ) : null}
    </section>
  );
}

function Receipt({
  view,
  staleCard,
  earlier = false,
}: {
  readonly view: WorkflowBoardDecisionInvestigationProbeView;
  readonly staleCard: boolean;
  readonly earlier?: boolean;
}) {
  const messages = useMessages();
  const reasons = {
    cardRevisionChanged: msg("Card revision changed."),
    investigationChanged: msg("Saved investigation changed."),
    specChanged: msg("Spec changed."),
    projectRootChanged: msg("Project root changed."),
    decisionResolved: msg("Decision is resolved."),
  };
  const { receipt } = view;
  return (
    <div className="grid gap-2">
      <h5 className="font-medium">
        {earlier ? <T>Earlier recorded probe</T> : <T>Last recorded probe</T>}
      </h5>
      <p>
        <T>Observations reflect the recorded measurement time.</T>
      </p>
      <dl className="grid gap-1 break-words">
        <dt>
          <T>Measured at</T>
        </dt>
        <dd>{receipt.measuredAt}</dd>
        <dt>
          <T>Measured by</T>
        </dt>
        <dd>{receipt.measuredBy}</dd>
        <dt>
          <T>Card revision</T>
        </dt>
        <dd>{receipt.revision}</dd>
        <dt>
          <T>Receipt basis</T>
        </dt>
        <dd>
          {staleCard || view.basisState === "staleSubject" ? (
            <T>Stale subject</T>
          ) : view.basisState === "unavailableSubject" ? (
            <T>Subject unavailable</T>
          ) : (
            <T>Same saved subject; freshness is not reassessed</T>
          )}
        </dd>
        <dt>
          <T>Investigation question</T>
        </dt>
        <dd>{receipt.investigation.question}</dd>
        <dt>
          <T>Investigation method</T>
        </dt>
        <dd>{receipt.investigation.method}</dd>
        <dt>
          <T>Expected observation</T>
        </dt>
        <dd>{receipt.investigation.expectedObservation}</dd>
        <dt>
          <T>Decision criterion</T>
        </dt>
        <dd>{receipt.investigation.decisionCriterion}</dd>
      </dl>
      {staleCard && !view.staleReasons.includes("cardRevisionChanged") ? (
        <p>{messages(reasons.cardRevisionChanged)}</p>
      ) : null}
      {view.staleReasons.map((reason) => (
        <p key={reason}>{messages(reasons[reason])}</p>
      ))}
      <WorkflowBoardIntakeSourceAssessmentResults assessment={receipt.assessment} />
    </div>
  );
}
