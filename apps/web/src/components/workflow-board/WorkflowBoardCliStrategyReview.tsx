/* oxlint-disable react/no-array-index-key -- Source references can repeat and remain in recorded order for diagnosis. */
import type { WorkflowBoardCliStrategyPreview } from "@legioncode/contracts";
import { T, useGT } from "gt-react";

export function WorkflowBoardCliStrategyReview(props: {
  readonly preview: WorkflowBoardCliStrategyPreview;
}) {
  const gt = useGT();
  const { preview } = props;
  const strategy = preview.strategy;
  return (
    <details className="grid min-w-0 gap-2 rounded-md border p-2 text-xs">
      <summary className="cursor-pointer font-medium">
        <T>Source planning strategy</T>
      </summary>
      <p className="text-muted-foreground">
        <T>
          Source strategy and inspected input bytes remain diagnostic. Native planning and takeover
          require separate validation.
        </T>
      </p>
      {strategy ? (
        <div className="grid gap-3 pt-2">
          <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-2 break-words">
            <dt>
              <T>Strategy</T>
            </dt>
            <dd>{strategy.kind}</dd>
            <dt>
              <T>Rationale</T>
            </dt>
            <dd>{strategy.rationale ?? gt("Not recorded")}</dd>
            <dt>
              <T>Granularity</T>
            </dt>
            <dd>{strategy.granularity ?? gt("Not recorded")}</dd>
          </dl>
          <h4 className="font-medium">
            <T>Planned outcomes</T>
          </h4>
          <ul className="grid gap-2">
            {strategy.outcomes.map((outcome, index) => (
              <li key={index} className="grid gap-1 rounded border p-2">
                <p>
                  {outcome.id} · {outcome.statement}
                </p>
                <p>
                  <T>Acceptance criterion references</T>: {outcome.acceptanceIds.join(" · ")}
                </p>
                <p>
                  <T>Task references</T>: {outcome.taskIds.join(" · ")}
                </p>
              </li>
            ))}
          </ul>
          {strategy.risk ? (
            <dl className="grid gap-1 break-words">
              <dt className="font-medium">
                <T>Risk-first investigation</T>
              </dt>
              <dd>{strategy.risk.uncertainty}</dd>
              <dt>
                <T>Probe task</T>
              </dt>
              <dd>{strategy.risk.probeTaskId}</dd>
              <dt>
                <T>Dependent tasks</T>
              </dt>
              <dd>{strategy.risk.dependentTaskIds.join(" · ")}</dd>
            </dl>
          ) : null}
          {strategy.migration ? (
            <dl className="grid gap-1 break-words">
              <dt>
                <T>Compatibility obligation</T>
              </dt>
              <dd>{strategy.migration.compatibility}</dd>
              <dt>
                <T>Consumer transition</T>
              </dt>
              <dd>{strategy.migration.transition}</dd>
              <dt>
                <T>Retirement tasks</T>
              </dt>
              <dd>{strategy.migration.retirementTaskIds.join(" · ") || gt("None")}</dd>
              <dt>
                <T>Source prerequisite identities</T>
              </dt>
              <dd>
                <ul>
                  {strategy.migration.prerequisites.slice(0, 20).map((input, index) => (
                    <li key={index} className="break-all font-mono">
                      {input.path} · {input.digest}
                    </li>
                  ))}
                </ul>
              </dd>
            </dl>
          ) : null}
        </div>
      ) : null}
      {preview.nativePlanStrategyProposal ? (
        <section className="grid gap-2 rounded border p-2">
          <h4 className="font-medium">
            <T>Provisional native Plan proposal</T>
          </h4>
          <p className="text-muted-foreground">
            <T>This proposal is diagnostic only. Create and approve a native Plan separately.</T>
          </p>
          <p>{preview.nativePlanStrategyProposal.strategyRationale}</p>
          {preview.nativePlanStrategyProposal.granularity ? (
            <p>
              <T>Granularity</T>: {preview.nativePlanStrategyProposal.granularity}
            </p>
          ) : null}
          <ul className="grid gap-2">
            {preview.nativePlanStrategyProposal.strategyMetadata.outcomes?.map((outcome) => (
              <li key={outcome.id} className="grid gap-1 rounded border p-2">
                <p>
                  {outcome.id} · {outcome.statement}
                </p>
                <p>
                  <T>Acceptance criterion references</T>: {outcome.criterionIds.join(" · ")}
                </p>
                <p>
                  <T>Task references</T>: {outcome.taskIds.join(" · ")}
                </p>
              </li>
            ))}
          </ul>
        </section>
      ) : null}
      {preview.prerequisites.length ? (
        <section className="grid gap-2">
          <h4 className="font-medium">
            <T>Prerequisite inspection</T>
          </h4>
          <ul className="grid gap-2">
            {preview.prerequisites.map((input, index) => (
              <li key={index} className="grid gap-1 rounded border p-2">
                <p className="break-all font-mono">{input.path}</p>
                <p>
                  {input.status === "matches"
                    ? gt("Matches inspected bytes")
                    : input.status === "mismatch"
                      ? gt("Digest mismatch")
                      : input.status === "unavailable"
                        ? gt("Input unavailable")
                        : gt("Invalid input identity")}
                </p>
                <p className="break-all">
                  <T>Expected digest</T>: {input.expectedDigest}
                </p>
                {input.observedDigest ? (
                  <p className="break-all">
                    <T>Observed digest</T>: {input.observedDigest}
                  </p>
                ) : null}
              </li>
            ))}
          </ul>
        </section>
      ) : null}
      {preview.prerequisitesTruncated ? (
        <p>
          <T>Additional prerequisite identities remain uninspected.</T>
        </p>
      ) : null}
      {preview.diagnostics.length ? (
        <ul className="list-disc break-words ps-4 text-muted-foreground">
          {preview.diagnostics.map((diagnostic, index) => (
            <li key={index}>{diagnostic}</li>
          ))}
        </ul>
      ) : null}
    </details>
  );
}
