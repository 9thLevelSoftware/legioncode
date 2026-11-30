import { useAtomRefresh, useAtomValue } from "@effect/atom-react";
import type {
  EnvironmentId,
  WorkflowBoardIntakeSourceAssessment as Assessment,
} from "@legioncode/contracts";
import { msg, T, useMessages } from "gt-react";
import { useState } from "react";
import { useEnvironmentQuery } from "../../state/query";
import { workflowBoard } from "../../state/workflowBoard";
import { Button } from "../ui/button";
import {
  intakeSourceAssessmentMatches,
  type IntakeSourceAssessmentCard,
} from "./WorkflowBoardIntakeSourceAssessment.logic";

type Props = { readonly environmentId: EnvironmentId; readonly card: IntakeSourceAssessmentCard };

export function WorkflowBoardIntakeSourceAssessment(props: Props) {
  const canRead = useAtomValue(workflowBoard.readPermissionAtom(props.environmentId));
  return canRead ? (
    <Inspection
      key={JSON.stringify([
        props.environmentId,
        props.card.projectId,
        props.card.cardId,
        props.card.revision,
        props.card.spec.specDigest,
        props.card.spec.intakeAnalysis?.observedSources,
      ])}
      {...props}
    />
  ) : null;
}

function Inspection({ environmentId, card }: Props) {
  const [requested, setRequested] = useState(false);
  const atom = workflowBoard.assessIntakeSources({
    environmentId,
    input: { projectId: card.projectId, cardId: card.cardId },
  });
  const refresh = useAtomRefresh(atom);
  const query = useEnvironmentQuery(requested ? atom : null);
  const current =
    query.isSuccess &&
    !query.isPending &&
    !query.error &&
    query.data !== null &&
    intakeSourceAssessmentMatches(query.data, card);
  return (
    <div className="mt-3 space-y-2 text-xs">
      <Button
        variant="outline"
        size="sm"
        disabled={query.isPending}
        onClick={() => {
          if (requested) refresh();
          else setRequested(true);
        }}
      >
        <T>Check source freshness</T>
      </Button>
      {requested ? (
        <p className="text-muted-foreground">
          <T>
            Read-only observation of the current registered project root. Refresh to check again.
          </T>
        </p>
      ) : null}
      {query.isPending ? (
        <p>
          <T>Checking source freshness…</T>
        </p>
      ) : query.error ? (
        <p role="alert">{query.error}</p>
      ) : current && query.data ? (
        <WorkflowBoardIntakeSourceAssessmentResults assessment={query.data} />
      ) : requested && query.isSuccess ? (
        <p role="alert">
          <T>The Spec or captured sources changed. Refresh this card before checking again.</T>
        </p>
      ) : null}
    </div>
  );
}

export function WorkflowBoardIntakeSourceAssessmentResults({
  assessment,
}: {
  readonly assessment: Assessment;
}) {
  const messages = useMessages();
  const statuses = {
    unchanged: msg("Unchanged"),
    changed: msg("Changed"),
    missing: msg("Missing"),
    unavailable: msg("Unavailable"),
  };
  const reasons = {
    linkedPath: msg("Linked path cannot be inspected safely."),
    notRegularFile: msg("The path is not a regular file."),
    permissionDenied: msg("File access was denied."),
    tooLarge: msg("The file exceeds the inspection limit."),
    unstablePath: msg("The path changed during inspection."),
    ioUnavailable: msg("The file could not be inspected."),
  };
  return (
    <div className="space-y-2">
      <ul className="space-y-2">
        {assessment.sources.map((source) => (
          <li key={source.path}>
            <div className="break-all">
              {source.path}: {messages(statuses[source.status])}
            </div>
            <details>
              <summary className="cursor-pointer">
                <T>Captured and current digests</T>
              </summary>
              <dl className="break-all">
                <dt>
                  <T>Captured digest</T>
                </dt>
                <dd>{source.capturedDigest}</dd>
                <dt>
                  <T>Current digest</T>
                </dt>
                <dd>{source.currentDigest ?? messages(msg("Not observed"))}</dd>
              </dl>
            </details>
            {source.status === "unavailable" ? (
              <p>{messages(reasons[source.unavailableReason ?? "ioUnavailable"])}</p>
            ) : null}
          </li>
        ))}
      </ul>
      {assessment.uncapturedProbePaths.length > 0 ? (
        <details>
          <summary className="cursor-pointer">
            <T>Paths without a prior capture</T>
          </summary>
          <p>
            <T>These paths were never captured. Their prior presence is unknown.</T>
          </p>
          <ul>
            {assessment.uncapturedProbePaths.map((path) => (
              <li className="break-all" key={path}>
                {path}
              </li>
            ))}
          </ul>
        </details>
      ) : null}
    </div>
  );
}
