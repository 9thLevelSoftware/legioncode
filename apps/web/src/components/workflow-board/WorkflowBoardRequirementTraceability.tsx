import {
  workflowBoardLinkedDecisionLabel,
  workflowBoardRequirementTraceStatusLabel,
} from "@legioncode/client-runtime/workflow-board";
import type {
  EnvironmentId,
  ProductRequirementPlanTraceGapKind,
  ProjectId,
  RequirementTraceCursor,
  RequirementTraceability,
} from "@legioncode/contracts";
import { useState } from "react";
import { useEnvironmentQuery } from "../../state/query";
import { workflowBoard } from "../../state/workflowBoard";
import { Button } from "../ui/button";
import { T, useMessages, Var } from "gt-react";

import { Badge } from "../ui/badge";

function PlanTraceGapLabel({ kind }: { readonly kind: ProductRequirementPlanTraceGapKind }) {
  switch (kind) {
    case "missingCurrentPlanApproval":
      return <T>The card needs a current Plan approval.</T>;
    case "stalePlanApproval":
      return <T>The Plan approval is stale.</T>;
    case "staleProductGovernance":
      return <T>The Plan predates the current Product baseline.</T>;
    case "unavailableAuthoredPlan":
      return <T>The approved Plan content is unavailable.</T>;
    case "authoredPlanIdentityMismatch":
      return <T>The saved Plan differs from its approval.</T>;
    case "invalidOutcomeCoverage":
      return <T>Plan outcome links are incomplete or invalid.</T>;
    case "missingOperativeTask":
      return <T>The linked task is missing from the active Plan.</T>;
    case "missingOperativeCriterion":
      return <T>The linked criterion is missing from the active Plan.</T>;
  }
}

export function WorkflowBoardRequirementTraceability(props: {
  readonly report: RequirementTraceability;
  readonly environmentId: EnvironmentId;
  readonly projectId: ProjectId;
  readonly onOpenDecision?: ((cardId: string, decisionId: string) => void) | undefined;
}) {
  const messages = useMessages();
  const [cursors, setCursors] = useState<readonly RequirementTraceCursor[]>([]);
  const cursor = props.report.nextCursor ? cursors.at(-1) : undefined;
  const query = useEnvironmentQuery(
    cursor && props.report.nextCursor
      ? workflowBoard.requirementTracePage({
          environmentId: props.environmentId,
          input: {
            projectId: props.projectId,
            expectedBaselineId: cursor.baselineId,
            afterRequirementId: cursor.afterRequirementId,
          },
        })
      : null,
  );
  const report = cursor ? query.data : props.report;
  const nextCursor = report?.nextCursor;
  return (
    <details className="grid min-w-0 gap-2 text-xs">
      <summary className="cursor-pointer font-medium">
        <T>Requirement traceability</T>
      </summary>
      {props.report.nextCursor ? (
        <div className="flex flex-wrap gap-2 pt-2">
          <Button
            type="button"
            size="xs"
            variant="outline"
            disabled={!cursor}
            onClick={() => setCursors([])}
          >
            <T>First requirements</T>
          </Button>
          <Button
            type="button"
            size="xs"
            variant="outline"
            disabled={!cursor}
            onClick={() => setCursors((current) => current.slice(0, -1))}
          >
            <T>Previous requirements</T>
          </Button>
          <Button
            type="button"
            size="xs"
            variant="outline"
            disabled={!nextCursor || (cursor !== undefined && query.isPending)}
            onClick={() => {
              if (nextCursor) setCursors((current) => [...current, nextCursor]);
            }}
          >
            <T>Next requirements</T>
          </Button>
        </div>
      ) : null}
      {cursor && query.error ? (
        <div className="grid gap-1" role="alert">
          <p>
            <T>Could not load requirements</T>
          </p>
          <p>{query.error}</p>
        </div>
      ) : null}
      {report === null ? (
        query.error ? null : (
          <p role="status">
            <T>Loading requirements…</T>
          </p>
        )
      ) : (
        <>
          {(report.truncated && !report.nextCursor) || report.designTruncated ? (
            <p className="text-muted-foreground">
              <T>Additional traceability references are omitted.</T>
            </p>
          ) : null}
          {report.rows.length === 0 ? (
            <p className="text-muted-foreground">
              <T>No requirement references recorded.</T>
            </p>
          ) : null}
          <ul className="grid gap-3 pt-2">
            {report.rows.map((row) => (
              <li
                key={`${row.capabilityId}:${row.requirementId}`}
                className="grid gap-2 rounded-md border p-3"
              >
                <div className="flex flex-wrap items-center gap-2">
                  <h4 className="break-all font-medium">
                    {row.requirementId} · {row.capabilityId}
                  </h4>
                  <Badge variant={row.release.status === "stale" ? "warning" : "outline"}>
                    {workflowBoardRequirementTraceStatusLabel(row.release.status, messages)}
                  </Badge>
                </div>
                <dl className="grid gap-1 break-words">
                  {row.decisionLinks?.length ? (
                    <>
                      <dt className="font-medium">
                        <T>Linked decisions</T>
                      </dt>
                      <dd>
                        <ul className="grid gap-1">
                          {row.decisionLinks.map((link) => (
                            <li
                              key={JSON.stringify([link.cardId, link.decisionId])}
                              className="flex flex-wrap items-center gap-2"
                            >
                              <span className="break-all">
                                {link.cardId} · {link.decisionId}
                              </span>
                              <Badge variant="outline" size="sm">
                                {workflowBoardLinkedDecisionLabel(link.status, messages)}
                              </Badge>
                              {link.status !== "unavailable" && props.onOpenDecision ? (
                                <Button
                                  type="button"
                                  size="xs"
                                  variant="outline"
                                  onClick={() =>
                                    props.onOpenDecision?.(link.cardId, link.decisionId)
                                  }
                                >
                                  <T>Open decision</T>
                                </Button>
                              ) : null}
                            </li>
                          ))}
                        </ul>
                      </dd>
                    </>
                  ) : null}
                  <dt className="font-medium">
                    <T>Design artifacts</T>
                  </dt>
                  <dd>
                    {row.designArtifactIds.length ? (
                      row.designArtifactIds.join(" · ")
                    ) : (
                      <T>No linked references recorded.</T>
                    )}
                  </dd>
                  {row.designDependencyArtifactIds?.length ? (
                    <>
                      <dt className="font-medium">
                        <T>Transitive Design dependencies</T>
                      </dt>
                      <dd>{row.designDependencyArtifactIds.join(" · ")}</dd>
                    </>
                  ) : null}
                  {row.designDependenciesOmitted ? (
                    <dd className="text-muted-foreground">
                      <T>Some Design dependencies are omitted.</T>
                    </dd>
                  ) : null}
                  <dt className="font-medium">
                    <T>Card and Plan references</T>
                  </dt>
                  <dd>
                    {row.work.length ? (
                      <ul className="grid gap-1">
                        {row.work.map((work) => (
                          <li key={work.cardId} className="grid gap-1 border-l pl-2">
                            <p>
                              {work.cardId} ·{" "}
                              {work.planApprovalId ?? <T>No approved Plan reference</T>}
                            </p>
                            {work.planCriterionRefs.length ? (
                              <ul>
                                {work.planCriterionRefs.map((ref) => (
                                  <li key={`${ref.taskId}:${ref.criterionId}`}>
                                    {ref.taskId} → {ref.criterionId}
                                    {ref.checkIds?.length ? (
                                      <span className="text-muted-foreground">
                                        {" · "}
                                        <T>Checks</T> {ref.checkIds.join(", ")}
                                      </span>
                                    ) : null}
                                  </li>
                                ))}
                              </ul>
                            ) : !work.planOutcomeRefs?.length && !work.planTraceGaps?.length ? (
                              <p>
                                <T>No linked references recorded.</T>
                              </p>
                            ) : null}
                            {work.planOutcomeRefs?.length ? (
                              <ul className="grid gap-1">
                                {work.planOutcomeRefs.map((outcome) => (
                                  <li key={outcome.outcomeId}>
                                    <p>
                                      <T>
                                        Plan outcome <Var>{outcome.outcomeId}</Var>
                                      </T>
                                    </p>
                                    <p>
                                      <T>Criteria</T> {outcome.criterionIds.join(", ")}
                                    </p>
                                    <p>
                                      <T>Tasks</T> {outcome.taskIds.join(", ")}
                                    </p>
                                  </li>
                                ))}
                              </ul>
                            ) : null}
                            {work.planTraceGaps?.length ? (
                              <ul className="text-muted-foreground">
                                {work.planTraceGaps.map((gap) => (
                                  <li key={`${gap.kind}:${gap.targetId ?? ""}`}>
                                    <PlanTraceGapLabel kind={gap.kind} />
                                    {gap.targetId ? <> {gap.targetId}</> : null}
                                  </li>
                                ))}
                              </ul>
                            ) : null}
                            {work.truncated ? (
                              <p>
                                <T>Additional traceability references are omitted.</T>
                              </p>
                            ) : null}
                          </li>
                        ))}
                      </ul>
                    ) : (
                      <T>No linked references recorded.</T>
                    )}
                    {row.workTruncated ? (
                      <p>
                        <T>Additional traceability references are omitted.</T>
                      </p>
                    ) : null}
                  </dd>
                  <dt className="font-medium">
                    <T>Direct release evidence</T>
                  </dt>
                  <dd className="grid gap-1">
                    {row.release.candidateId ? <p>{row.release.candidateId}</p> : null}
                    {row.release.criteria.length ? (
                      <ul>
                        {row.release.criteria.map((criterion) => (
                          <li key={criterion.criterionId}>
                            {criterion.criterionId} ·{" "}
                            {workflowBoardRequirementTraceStatusLabel(criterion.status, messages)} ·{" "}
                            {criterion.observationId ?? <T>No observation recorded</T>}
                          </li>
                        ))}
                      </ul>
                    ) : (
                      <p>
                        <T>No linked references recorded.</T>
                      </p>
                    )}
                  </dd>
                </dl>
              </li>
            ))}
          </ul>
        </>
      )}
    </details>
  );
}
