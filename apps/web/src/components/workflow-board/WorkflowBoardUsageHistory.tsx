import { workflowBoardStageLabel } from "@legioncode/client-runtime/workflow-board";
import type { WorkflowBoardStageUsage, WorkflowCardDetail } from "@legioncode/contracts";
import { T, useGT, useMessages } from "gt-react";

function UsageCounts({
  usage,
}: {
  readonly usage: Pick<
    WorkflowBoardStageUsage["rows"][number],
    "status" | "inputTokens" | "outputTokens"
  >;
}) {
  const gt = useGT();
  return (
    <p className="flex flex-wrap gap-2 text-muted-foreground">
      {usage.status === "unknown" ? (
        <span>
          <T>Usage unknown</T>
        </span>
      ) : null}
      {usage.status === "partial" ? (
        <span>
          <T>Partial usage</T>
        </span>
      ) : null}
      {usage.inputTokens === undefined ? null : (
        <span>{gt("{count} input tokens", { count: usage.inputTokens })}</span>
      )}
      {usage.outputTokens === undefined ? null : (
        <span>{gt("{count} output tokens", { count: usage.outputTokens })}</span>
      )}
    </p>
  );
}

export function WorkflowBoardUsageHistory({
  stageRuns,
  stageUsage,
}: Pick<WorkflowCardDetail, "stageRuns" | "stageUsage">) {
  const gt = useGT();
  const messages = useMessages();
  if (!stageUsage?.rows.length) return null;
  const stages = new Map(stageRuns.map((run) => [run.id, run]));
  return (
    <details className="rounded-md border bg-card p-3 text-xs">
      <summary className="cursor-pointer font-medium">
        <T>Provider token usage</T>
      </summary>
      <p className="mt-2 text-muted-foreground">
        <T>Reported input and output counts for the main agent’s initial provider attempt.</T>
      </p>
      {stageUsage.truncated ? (
        <p className="mt-1 text-muted-foreground">
          <T>Only recent stage attempts are shown.</T>
        </p>
      ) : null}
      <ul className="mt-2 grid gap-2">
        {stageUsage.rows.map((entry) => {
          const run = stages.get(entry.stageRunId);
          const stage = run?.stage;
          return (
            <li key={entry.stageRunId} className="grid gap-1 border-t pt-2">
              <p className="font-medium">
                {stage === "review"
                  ? gt("Review")
                  : stage
                    ? workflowBoardStageLabel(stage, messages)
                    : entry.stageRunId}
                {run?.taskId ? ` · ${run.taskId}` : ""}
              </p>
              <UsageCounts usage={entry} />
              <p className="break-all font-mono text-muted-foreground">
                {[
                  entry.stageRunId,
                  entry.orchestrationRunId,
                  entry.runAttemptId,
                  entry.providerTurnId,
                ]
                  .filter(Boolean)
                  .join(" · ")}
              </p>
              {entry.laterAttempts ? (
                <>
                  <ol className="grid gap-2 pl-3">
                    {entry.laterAttempts.rows.map((attempt) => (
                      <li key={attempt.runAttemptId}>
                        <p className="font-medium">
                          {gt("Provider attempt {attempt}", { attempt: attempt.attemptOrdinal })}
                        </p>
                        <UsageCounts usage={attempt} />
                        <p className="break-all font-mono text-muted-foreground">
                          {[attempt.runAttemptId, attempt.providerTurnId]
                            .filter(Boolean)
                            .join(" · ")}
                        </p>
                      </li>
                    ))}
                  </ol>
                  {entry.laterAttempts.truncated ? (
                    <p className="text-muted-foreground">
                      <T>Some later attempts are omitted.</T>
                    </p>
                  ) : null}
                </>
              ) : null}
            </li>
          );
        })}
      </ul>
    </details>
  );
}
