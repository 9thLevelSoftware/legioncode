import { WorkflowBoardDecisionFollowupSummary } from "./WorkflowBoardDecisionFollowup";
import type {
  EnvironmentId,
  ProjectId,
  WorkflowBoardListDecisionsCursor,
  WorkflowCardId,
} from "@legioncode/contracts";
import { T, useGT, Var } from "gt-react";
import { useState } from "react";

import { useEnvironmentQuery } from "../../state/query";
import { workflowBoard } from "../../state/workflowBoard";
import { Button } from "../ui/button";

export function WorkflowBoardDecisionsWorkspace(props: {
  readonly environmentId: EnvironmentId;
  readonly projectId: ProjectId;
  readonly onOpenCard: (cardId: WorkflowCardId, decisionId: string) => void;
  readonly actionLabel?: string;
  readonly isActionDisabled?: (cardId: WorkflowCardId, decisionId: string) => boolean;
}) {
  const gt = useGT();
  const [status, setStatus] = useState<"unresolved" | "resolved">("unresolved");
  const [cursors, setCursors] = useState<ReadonlyArray<WorkflowBoardListDecisionsCursor>>([]);
  const cursor = cursors.at(-1);
  const query = useEnvironmentQuery(
    workflowBoard.listDecisions({
      environmentId: props.environmentId,
      input: { projectId: props.projectId, status, ...(cursor === undefined ? {} : { cursor }) },
    }),
  );
  const nextCursor = query.data?.nextCursor;

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto p-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div role="group" aria-label={gt("Decision status")} className="flex gap-1">
          <Button
            type="button"
            size="sm"
            variant={status === "unresolved" ? "secondary" : "ghost"}
            aria-pressed={status === "unresolved"}
            onClick={() => {
              setStatus("unresolved");
              setCursors([]);
            }}
          >
            <T>Open</T>
          </Button>
          <Button
            type="button"
            size="sm"
            variant={status === "resolved" ? "secondary" : "ghost"}
            aria-pressed={status === "resolved"}
            onClick={() => {
              setStatus("resolved");
              setCursors([]);
            }}
          >
            <T>Accepted</T>
          </Button>
        </div>
        <Button
          type="button"
          variant="outline"
          size="sm"
          onClick={query.refresh}
          disabled={query.isPending}
        >
          <T>Refresh</T>
        </Button>
      </div>
      {query.error !== null ? (
        <div role="alert" className="text-sm text-destructive-foreground">
          <p>
            <T>Could not load decisions</T>
          </p>
          <p>{query.error}</p>
        </div>
      ) : query.data === null ? (
        <p role="status" className="text-sm text-muted-foreground">
          <T>Loading decisions…</T>
        </p>
      ) : query.data.decisions.length === 0 ? (
        <p className="text-sm text-muted-foreground">
          <T>No decisions in this view.</T>
        </p>
      ) : (
        <ul className="flex flex-col gap-3">
          {query.data.decisions.map(({ cardId, cardTitle, decision }) => (
            <li
              key={`${cardId}:${decision.id}`}
              className="flex flex-col gap-2 rounded-lg border bg-card p-4"
            >
              <p className="text-xs text-muted-foreground">{cardTitle}</p>
              <h2 className="text-sm font-medium">{decision.prompt}</h2>
              {decision.dependsOn?.length ? (
                <p className="text-xs text-muted-foreground">
                  <T>
                    Prerequisites: <Var>{decision.dependsOn.join(", ")}</Var>
                  </T>
                </p>
              ) : null}
              {decision.explanation ? (
                <p className="whitespace-pre-wrap text-sm text-muted-foreground">
                  {decision.explanation}
                </p>
              ) : null}
              {decision.answer ? (
                <p className="whitespace-pre-wrap text-sm">{decision.answer}</p>
              ) : decision.recommendation ? (
                <p className="whitespace-pre-wrap text-sm text-muted-foreground">
                  <T>
                    Recommendation: <Var>{decision.recommendation}</Var>
                  </T>
                </p>
              ) : null}
              {decision.followup ? (
                <details className="text-xs">
                  <summary className="cursor-pointer">
                    <T>Uncertainty and follow-up</T>
                  </summary>
                  <WorkflowBoardDecisionFollowupSummary record={decision.followup} />
                </details>
              ) : null}
              <div>
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  disabled={props.isActionDisabled?.(cardId, decision.id)}
                  onClick={() => props.onOpenCard(cardId, decision.id)}
                >
                  {props.actionLabel ?? <T>Open decision</T>}
                </Button>
              </div>
            </li>
          ))}
        </ul>
      )}
      <div className="flex justify-between gap-2">
        <Button
          type="button"
          variant="outline"
          size="sm"
          disabled={cursors.length === 0 || query.isPending}
          onClick={() => setCursors((previous) => previous.slice(0, -1))}
        >
          <T>Previous page</T>
        </Button>
        <Button
          type="button"
          variant="outline"
          size="sm"
          disabled={nextCursor == null || query.error !== null || query.isPending}
          onClick={() => {
            if (nextCursor != null) setCursors((previous) => [...previous, nextCursor]);
          }}
        >
          <T>Next page</T>
        </Button>
      </div>
    </div>
  );
}
