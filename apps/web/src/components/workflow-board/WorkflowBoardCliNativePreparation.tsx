import type {
  WorkflowBoardCliNativePreparationProposal,
  WorkflowBoardPreparationReadiness,
} from "@legioncode/contracts";
import { T, useGT } from "gt-react";
import { useState } from "react";
import { WorkflowBoardPreparationKnowledgeSources } from "./WorkflowBoardPreparationKnowledgeSources";

function readinessLabel(
  state: WorkflowBoardPreparationReadiness["stages"][number]["state"],
  gt: ReturnType<typeof useGT>,
) {
  switch (state) {
    case "unassessed":
      return gt("Unassessed");
    case "notApplicable":
      return gt("Not applicable");
    case "notDue":
      return gt("Checked during Plan approval");
    case "missing":
      return gt("Missing");
    case "current":
      return gt("Current");
    case "stale":
      return gt("Stale");
    case "contradictory":
      return gt("Contradictory");
  }
}

function PreparationReadiness({ status }: { readonly status: WorkflowBoardPreparationReadiness }) {
  const gt = useGT();
  const diagnostics = new Map(status.diagnostics.map((item) => [JSON.stringify(item), item]));
  return (
    <section className="grid gap-2 rounded-md border p-2">
      <h5 className="font-medium">
        {status.gate === "spec" ? <T>Proposed Spec readiness</T> : <T>Proposed Plan readiness</T>}
      </h5>
      <ul className="grid gap-1 sm:grid-cols-2">
        {status.stages.map((row) => (
          <li key={row.stage}>
            {row.stage} · {readinessLabel(row.state, gt)}
          </li>
        ))}
      </ul>
      {diagnostics.size ? (
        <ul className="grid gap-1 text-muted-foreground">
          {[...diagnostics].map(([key, item]) => (
            <li key={key} className="wrap-anywhere">
              {item.stage} · {item.message}
              {item.path ? ` · ${item.path}` : ""}
            </li>
          ))}
        </ul>
      ) : null}
    </section>
  );
}

export function WorkflowBoardCliNativePreparation({
  proposal,
}: {
  readonly proposal: WorkflowBoardCliNativePreparationProposal;
}) {
  const [open, setOpen] = useState(false);
  const { source } = proposal;
  const diagnostics = new Map(proposal.diagnostics.map((item) => [JSON.stringify(item), item]));
  return (
    <details
      className="min-w-0 rounded-md border p-2 text-xs"
      onToggle={(event) => setOpen(event.currentTarget.open)}
    >
      <summary className="cursor-pointer font-medium">
        <T>Native preparation proposal</T>
      </summary>
      {open ? (
        <div className="mt-2 grid gap-2">
          <p>
            <T>Review these mappings and obtain native approval before using the preparation.</T>
          </p>
          <p className="font-mono wrap-anywhere">
            {source.path} · {source.digest}
          </p>
          {proposal.specReadiness ? <PreparationReadiness status={proposal.specReadiness} /> : null}
          {proposal.planReadiness ? <PreparationReadiness status={proposal.planReadiness} /> : null}
          <WorkflowBoardPreparationKnowledgeSources
            sources={proposal.specPreparationObligations?.knowledgeSources}
          />
          <ul className="grid gap-1">
            {[
              ...(proposal.specPreparationObligations?.specArtifacts ?? []),
              ...proposal.planPreparationArtifacts,
            ].map((artifact) => (
              <li key={artifact.id} className="border-t pt-1 font-mono wrap-anywhere">
                <p>
                  {artifact.stage} · {artifact.id} · {artifact.version}
                </p>
                <p>
                  {artifact.path} · {artifact.digest}
                </p>
                {artifact.inputs.map((input) => (
                  <p key={input.path} className="text-muted-foreground">
                    {input.path} · {input.digest}
                    {input.producer
                      ? ` · ${input.producer.artifactId} · ${input.producer.version}`
                      : ""}
                  </p>
                ))}
              </li>
            ))}
          </ul>
          {diagnostics.size ? (
            <ul className="grid gap-1 text-muted-foreground">
              {[...diagnostics].map(([key, item]) => (
                <li key={key} className="wrap-anywhere">
                  {item.field} · {item.message}
                </li>
              ))}
            </ul>
          ) : null}
        </div>
      ) : null}
    </details>
  );
}
