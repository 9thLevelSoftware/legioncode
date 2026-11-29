import type { WorkflowBoardCliImportNativeCheckTranslation } from "@legioncode/contracts";
import { useGT } from "gt-react";

export function WorkflowBoardCliCheckAlternatives({
  checks,
  truncated,
}: {
  checks: readonly WorkflowBoardCliImportNativeCheckTranslation[];
  truncated: boolean;
}) {
  const gt = useGT();
  return (
    <>
      {checks.length || truncated ? (
        <section className="grid min-w-0 gap-2">
          <h4 className="font-medium">{gt("Proposed alternative checks")}</h4>
          <p className="text-muted-foreground">
            {gt(
              "Each proposal is independent. Choose an exact method before recording acceptance. Takeover remains blocked.",
            )}
          </p>
          {truncated ? (
            <p>
              {gt(
                "Alternative check proposals are truncated. Inspect the source document for remaining methods.",
              )}
            </p>
          ) : null}
          <ul className="grid gap-2">
            {checks.map((check) => (
              <li
                key={`${check.criterionId}:${check.methodId}`}
                className="grid gap-1 rounded-md border p-2"
              >
                <p className="font-mono wrap-anywhere">
                  {check.criterionId} · {check.methodId} · {check.kind}
                </p>
                <dl className="grid min-w-0 grid-cols-[auto_minmax(0,1fr)] gap-x-2 gap-y-1">
                  <dt>{gt("Source command")}</dt>
                  <dd className="font-mono wrap-anywhere">{check.sourceCommand}</dd>
                  <dt>{gt("Proposed arguments")}</dt>
                  <dd className="font-mono wrap-anywhere">
                    {JSON.stringify(check.plannedCheck.argv)}
                  </dd>
                  <dt>{gt("Expected observation")}</dt>
                  <dd className="wrap-anywhere">{check.expectedObservation}</dd>
                  {check.taskId ? (
                    <>
                      <dt>{gt("Task")}</dt>
                      <dd className="font-mono wrap-anywhere">{check.taskId}</dd>
                    </>
                  ) : null}
                  {check.taskIds.length ? (
                    <>
                      <dt>{gt("Tasks")}</dt>
                      <dd className="font-mono wrap-anywhere">{check.taskIds.join(" · ")}</dd>
                    </>
                  ) : null}
                  {check.notApplicableWhen ? (
                    <>
                      <dt>{gt("Applicability condition")}</dt>
                      <dd className="wrap-anywhere">{check.notApplicableWhen}</dd>
                    </>
                  ) : null}
                </dl>
                {check.limitations.length ? (
                  <ul className="list-disc ps-4 text-muted-foreground">
                    {check.limitations.map((limitation) => (
                      <li key={limitation}>{limitation}</li>
                    ))}
                  </ul>
                ) : null}
              </li>
            ))}
          </ul>
        </section>
      ) : null}
    </>
  );
}
