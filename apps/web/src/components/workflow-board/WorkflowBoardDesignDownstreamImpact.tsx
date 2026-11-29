import type { ProductDesignSnapshot } from "@legioncode/contracts";
import { T } from "gt-react";
import { Button } from "../ui/button";
import { WorkflowBoardDesignArtifactImpact } from "./WorkflowBoardDesignArtifactImpact";

export function WorkflowBoardDesignDownstreamImpact(props: {
  readonly impact: NonNullable<ProductDesignSnapshot["downstreamImpact"]>;
  readonly inspected: boolean;
  readonly disabled: boolean;
  readonly onInspect: () => void;
  readonly onRefresh: () => void;
}) {
  const { impact } = props;
  return (
    <section className="grid gap-2 rounded-md border p-3 text-xs">
      <h4 className="font-semibold">
        <T>Affected work</T>
      </h4>
      <div>
        <Button type="button" variant="outline" size="sm" onClick={props.onRefresh}>
          <T>Refresh affected work</T>
        </Button>
      </div>
      {impact.replacesAcceptedDesign ? (
        <p>
          <T>Replaces accepted design</T>
        </p>
      ) : null}
      {impact.artifactImpact ? (
        <WorkflowBoardDesignArtifactImpact impact={impact.artifactImpact} />
      ) : null}
      {!impact.complete || impact.digest === null ? (
        <p role="alert">
          <T>Downstream impact is incomplete. Refresh before reviewing or accepting.</T>
        </p>
      ) : null}
      {impact.diagnostic ? (
        <p className="whitespace-pre-wrap break-words">{impact.diagnostic}</p>
      ) : null}
      {impact.affectedWork.length === 0 && impact.complete ? (
        <p>
          <T>No affected work in the current basis.</T>
        </p>
      ) : null}
      <ul className="space-y-2">
        {impact.affectedWork.map((work) => (
          <li key={work.cardId} className="space-y-1 rounded border p-2">
            <p className="break-all">{work.cardId}</p>
            {work.systemDesignRequired ? (
              <p>
                <T>System design required</T>
              </p>
            ) : null}
            {work.capabilityIds.length > 0 ? (
              <p className="break-words">
                <T>Capabilities</T>: {work.capabilityIds.join(", ")}
              </p>
            ) : null}
            <details>
              <summary className="cursor-pointer">
                <T>Plan and approval identities</T>
              </summary>
              <dl className="break-all">
                <dt>
                  <T>Plan digest</T>
                </dt>
                <dd>{work.planDigest ?? <T>Not recorded</T>}</dd>
                <dt>
                  <T>Approval IDs</T>
                </dt>
                <dd>
                  {work.approvalIds.length > 0 ? work.approvalIds.join(", ") : <T>Not recorded</T>}
                </dd>
                <dt>
                  <T>Subject digest</T>
                </dt>
                <dd>{work.subjectDigest}</dd>
              </dl>
            </details>
          </li>
        ))}
      </ul>
      {impact.digest !== null ? <code className="break-all">{impact.digest}</code> : null}
      {props.inspected ? (
        <p>
          <T>Affected work inspected.</T>
        </p>
      ) : (
        <Button
          type="button"
          variant="outline"
          size="sm"
          disabled={props.disabled || !impact.complete || impact.digest === null}
          onClick={props.onInspect}
        >
          <T>Inspect affected work</T>
        </Button>
      )}
    </section>
  );
}
