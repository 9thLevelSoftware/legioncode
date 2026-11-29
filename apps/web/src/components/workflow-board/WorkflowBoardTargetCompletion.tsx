import type {
  EnvironmentId,
  ProjectId,
  ProductTargetCompletion,
  ProductTargetContent,
} from "@legioncode/contracts";
import { T, useGT } from "gt-react";

import { WorkflowBoardRequirementTraceability } from "./WorkflowBoardRequirementTraceability";
import { Badge } from "../ui/badge";

function conditionStatus(
  status: ProductTargetCompletion["finishConditions"][number]["status"],
  gt: ReturnType<typeof useGT>,
) {
  switch (status) {
    case "missingCriterion":
      return gt("Procedure missing");
    case "pending":
      return gt("Evidence pending");
    case "unverified":
      return gt("Evidence unverified");
    case "verified":
      return gt("Verified");
  }
}

export function WorkflowBoardTargetCompletion(props: {
  readonly report: ProductTargetCompletion;
  readonly target: ProductTargetContent | null;
  readonly environmentId: EnvironmentId;
  readonly projectId: ProjectId;
  readonly onOpenDecision?: ((cardId: string, decisionId: string) => void) | undefined;
}) {
  const gt = useGT();
  const { report } = props;
  const total = report.acceptedCapabilityCount;
  const capabilities = new Map(
    (props.target?.capabilities ?? []).map((capability) => [capability.id, capability.title]),
  );
  const names = (ids: readonly string[]) => ids.map((id) => capabilities.get(id) ?? id).join(" · ");
  return (
    <section className="grid min-w-0 gap-3 rounded-md border p-3">
      <div className="flex flex-wrap items-center gap-2">
        <h3 className="text-sm font-semibold">
          <T>Target completion</T>
        </h3>
        <Badge variant={report.status === "complete" ? "success" : "outline"}>
          {report.status === "complete" ? <T>Target complete</T> : <T>Target incomplete</T>}
        </Badge>
      </div>
      <p className="flex flex-wrap gap-x-3 gap-y-1 text-xs text-muted-foreground">
        <span>
          {gt("{verified} of {total} capabilities verified", {
            verified: report.verifiedCapabilityIds.length,
            total,
          })}
        </span>
        <span>
          {gt("{delivered} of {total} capabilities delivered", {
            delivered: report.deliveredCapabilityIds.length,
            total,
          })}
        </span>
      </p>
      {report.evidenceTruncated ? (
        <p className="text-xs text-muted-foreground">
          <T>Some compatible candidate evidence is outside the report limit.</T>
        </p>
      ) : null}
      {report.remainingCapabilityIds.length === 0 ? null : (
        <div>
          <h4 className="text-xs font-medium">
            <T>Remaining capabilities</T>
          </h4>
          <p className="break-words text-xs text-muted-foreground">
            {names(report.remainingCapabilityIds)}
          </p>
        </div>
      )}
      {report.finishConditions.length === 0 ? null : (
        <div className="grid gap-1.5">
          <h4 className="text-xs font-medium">
            <T>Target finish conditions</T>
          </h4>
          <ul className="grid gap-1.5 text-sm">
            {report.finishConditions.map((condition) => (
              <li key={condition.id} className="flex flex-wrap items-center gap-2">
                <span className="min-w-0 break-words">{condition.statement}</span>
                <Badge variant={condition.status === "unverified" ? "warning" : "outline"}>
                  {conditionStatus(condition.status, gt)}
                </Badge>
              </li>
            ))}
          </ul>
        </div>
      )}
      {report.addedCapabilityIds.length + report.removedCapabilityIds.length === 0 ? null : (
        <details className="text-xs">
          <summary className="cursor-pointer font-medium">
            <T>Scope changed since the previous baseline</T>
          </summary>
          <dl className="mt-2 grid grid-cols-[auto_minmax(0,1fr)] gap-x-2 gap-y-1">
            {report.addedCapabilityIds.length === 0 ? null : (
              <>
                <dt>
                  <T>Added capabilities</T>
                </dt>
                <dd className="break-words">{names(report.addedCapabilityIds)}</dd>
              </>
            )}
            {report.removedCapabilityIds.length === 0 ? null : (
              <>
                <dt>
                  <T>Removed capabilities</T>
                </dt>
                <dd className="break-words">{names(report.removedCapabilityIds)}</dd>
              </>
            )}
          </dl>
        </details>
      )}
      {report.requirementTraceability &&
      report.evidenceCandidateIds?.some((id) => id !== report.candidateId) ? (
        <p className="text-xs text-muted-foreground">
          <T>Requirement traceability shows evidence for the current candidate.</T>
        </p>
      ) : null}
      {report.requirementTraceability ? (
        <WorkflowBoardRequirementTraceability
          onOpenDecision={props.onOpenDecision}
          key={`${props.environmentId}:${props.projectId}:${report.baselineId}`}
          environmentId={props.environmentId}
          projectId={props.projectId}
          report={report.requirementTraceability}
        />
      ) : null}
      <details className="text-xs text-muted-foreground">
        <summary className="cursor-pointer">
          <T>Completion details</T>
        </summary>
        <dl className="mt-2 grid grid-cols-[auto_minmax(0,1fr)] gap-x-2 gap-y-1 break-all">
          <dt>
            <T>Product baseline</T>
          </dt>
          <dd>
            {report.baselineId} · {report.baselineDigest}
          </dd>
          {report.candidateId === null ? null : (
            <>
              <dt>
                <T>Candidate identity</T>
              </dt>
              <dd>{report.candidateId}</dd>
            </>
          )}
          {report.evidenceCandidateIds?.length ? (
            <>
              <dt>
                <T>Release candidates contributing evidence</T>
              </dt>
              <dd>{report.evidenceCandidateIds.join(" · ")}</dd>
            </>
          ) : null}
        </dl>
      </details>
    </section>
  );
}
