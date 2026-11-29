import type { WorkflowBoardCliAcceptancePlanProposal } from "@legioncode/contracts";
import { useGT } from "gt-react";
import { useState } from "react";

export function WorkflowBoardCliAcceptancePlanReview({
  proposals,
  truncated,
}: {
  proposals: readonly WorkflowBoardCliAcceptancePlanProposal[];
  truncated: boolean;
}) {
  const gt = useGT();
  if (!proposals.length && !truncated) return null;
  return (
    <section aria-label={gt("Provisional acceptance Plan")} className="grid min-w-0 gap-2">
      <h4 className="font-medium">{gt("Provisional acceptance Plan")}</h4>
      <p className="text-muted-foreground">
        {gt("Selection pending. The source stays under CLI ownership.")}
      </p>
      <ul className="list-disc ps-4">
        <li>{gt("Native procedure confirmation required")}</li>
        <li>{gt("Route confirmation required")}</li>
      </ul>
      <p className="text-muted-foreground">
        {gt("The preview includes up to 100 criteria, 128 methods, and 256 KiB.")}
      </p>
      {truncated ? (
        <p>
          {gt(
            "Some criterion proposals are omitted. Inspect the source document and diagnostics for remaining methods.",
          )}
        </p>
      ) : null}
      {proposals.map((proposal) => (
        <CriterionProposal key={proposal.criterionId} proposal={proposal} />
      ))}
    </section>
  );
}

function CriterionProposal({ proposal }: { proposal: WorkflowBoardCliAcceptancePlanProposal }) {
  const gt = useGT();
  const [open, setOpen] = useState(false);
  return (
    <details
      className="min-w-0 rounded-md border p-2"
      onToggle={(event) => setOpen(event.currentTarget.open)}
    >
      <summary className="cursor-pointer">
        {gt("Criterion")} {proposal.criterionId}
      </summary>
      {open ? (
        <div className="mt-2 grid min-w-0 gap-2">
          {proposal.notApplicableWhen ? (
            <dl className="grid min-w-0 grid-cols-[auto_minmax(0,1fr)] gap-x-2">
              <dt>{gt("Applicability condition")}</dt>
              <dd className="wrap-anywhere">{proposal.notApplicableWhen}</dd>
            </dl>
          ) : null}
          <ul className="grid gap-2">
            {proposal.methods.map((method) => (
              <li key={method.id} className="grid min-w-0 gap-1 rounded-md border p-2">
                <p>{method.kind === "taskCheck" ? gt("Task check") : gt("Integration check")}</p>
                <dl className="grid min-w-0 grid-cols-[auto_minmax(0,1fr)] gap-x-2 gap-y-1">
                  <dt>{gt("Method ID")}</dt>
                  <dd className="font-mono wrap-anywhere">{method.id}</dd>
                  <dt>{gt("Tasks")}</dt>
                  <dd className="font-mono wrap-anywhere">{method.taskIds.join(" · ")}</dd>
                  {method.taskId ? (
                    <>
                      <dt>{gt("Task")}</dt>
                      <dd className="font-mono wrap-anywhere">{method.taskId}</dd>
                    </>
                  ) : null}
                  <dt>{gt("Source command")}</dt>
                  <dd className="font-mono wrap-anywhere">{method.sourceCommand}</dd>
                  <dt>{gt("Proposed arguments")}</dt>
                  <dd className="font-mono wrap-anywhere">
                    {JSON.stringify(method.plannedCheck.argv)}
                  </dd>
                  <dt>{gt("Expected observation")}</dt>
                  <dd className="wrap-anywhere">{method.expectedObservation.text}</dd>
                </dl>
              </li>
            ))}
          </ul>
        </div>
      ) : null}
    </details>
  );
}
