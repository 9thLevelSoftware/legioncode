import type { WorkflowBoardCliManualExternalProcedureProposal } from "@legioncode/contracts";
import { T, useGT } from "gt-react";
import { useState } from "react";

export function WorkflowBoardCliProcedureProposals({
  proposals,
}: {
  readonly proposals: readonly WorkflowBoardCliManualExternalProcedureProposal[];
}) {
  const gt = useGT();
  const [open, setOpen] = useState(false);
  if (proposals.length === 0) return null;
  return (
    <details className="grid min-w-0 gap-2" onToggle={(event) => setOpen(event.currentTarget.open)}>
      <summary className="cursor-pointer">{gt("Source procedure proposals")}</summary>
      {open ? (
        <div className="mt-2 grid gap-2">
          <p className="text-muted-foreground">
            <T>
              Confirm the native phase and execution route, then approve the procedure before
              collecting current evidence.
            </T>
          </p>
          <ul className="grid gap-3">
            {proposals.map((proposal) => (
              <li
                key={`${proposal.criterionId}:${proposal.methodId}`}
                className="grid gap-1 rounded-md border p-2"
              >
                <p className="font-mono wrap-anywhere">
                  {proposal.criterionId} · {proposal.methodId}
                </p>
                <p>{proposal.kind === "manual" ? gt("Manual") : gt("External")}</p>
                <dl className="grid min-w-0 grid-cols-[auto_minmax(0,1fr)] gap-x-2 gap-y-1">
                  <dt>{gt("Source procedure")}</dt>
                  <dd className="whitespace-pre-wrap wrap-anywhere">{proposal.procedure}</dd>
                  <dt>{gt("Expected observation")}</dt>
                  <dd className="whitespace-pre-wrap wrap-anywhere">
                    {proposal.expectedObservation}
                  </dd>
                  <dt>{gt("Source path")}</dt>
                  <dd className="font-mono wrap-anywhere">{proposal.sourcePath}</dd>
                  <dt>{gt("Source digest")}</dt>
                  <dd className="font-mono wrap-anywhere">{proposal.sourceDigest}</dd>
                  <dt>{gt("Tasks")}</dt>
                  <dd className="font-mono wrap-anywhere">{proposal.taskIds.join(" · ")}</dd>
                  {proposal.notApplicableWhen ? (
                    <>
                      <dt>{gt("Applicability condition")}</dt>
                      <dd className="wrap-anywhere">{proposal.notApplicableWhen}</dd>
                    </>
                  ) : null}
                </dl>
              </li>
            ))}
          </ul>
        </div>
      ) : null}
    </details>
  );
}
