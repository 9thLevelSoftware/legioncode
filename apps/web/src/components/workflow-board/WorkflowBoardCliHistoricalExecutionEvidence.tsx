import type { WorkflowBoardCliHistoricalExecutionEvidence as Evidence } from "@legioncode/contracts";
import { T, useGT, Var } from "gt-react";

export function WorkflowBoardCliHistoricalExecutionEvidence({
  evidence,
}: {
  readonly evidence: Evidence;
}) {
  const gt = useGT();
  const unknown = gt("Unknown");
  const boolean = (value: boolean | null) =>
    value === null ? unknown : value ? gt("Yes") : gt("No");
  const context = {
    source: evidence.source ?? unknown,
    schemaVersion: evidence.schemaVersion ?? unknown,
    specId: evidence.specId ?? unknown,
    approvalId: evidence.approvalId ?? unknown,
    planFingerprint: evidence.planFingerprint ?? unknown,
    productFingerprint: evidence.productFingerprint ?? unknown,
    environmentFingerprint: evidence.environmentFingerprint ?? unknown,
    documentStatus: evidence.documentStatus ?? unknown,
    updatedAt: evidence.updatedAt ?? unknown,
    executedAt: evidence.executedAt ?? unknown,
    completedTaskIds: evidence.completedTaskIds ?? unknown,
    commandSourceDigests: evidence.commands.map(({ index, sourceValueDigest }) => ({
      index,
      sourceValueDigest,
    })),
  };
  return (
    <details className="w-full min-w-0 space-y-2 text-xs">
      <summary className="cursor-pointer text-foreground">
        <T>Historical integration execution</T>
      </summary>
      <p className="text-muted-foreground">
        <T>Requires native revalidation</T>
      </p>
      <details>
        <summary className="cursor-pointer">
          <T>Recorded source context</T>
        </summary>
        <pre className="max-h-64 overflow-auto whitespace-pre-wrap break-all p-2">
          {JSON.stringify(context, null, 2)}
        </pre>
      </details>
      {evidence.commands.length === 0 ? (
        <p>
          <T>No command details were captured.</T>
        </p>
      ) : null}
      <ul className="flex flex-col gap-2">
        {evidence.commands.map((command) => (
          <li
            key={`${command.index}:${command.sourceValueDigest}`}
            className="min-w-0 space-y-1 rounded border p-2"
          >
            <p>
              <T>
                Command <Var>{command.index + 1}</Var>
              </T>
            </p>
            <pre className="whitespace-pre-wrap break-all font-mono">
              {command.command ?? unknown}
            </pre>
            <p>
              {gt("Result {result} · started {started} · timed out {timedOut} · exit {exit}", {
                result: boolean(command.ok),
                started: boolean(command.started),
                timedOut: boolean(command.timedOut),
                exit: command.status ?? unknown,
              })}
            </p>
            <p className="whitespace-pre-wrap break-words">
              <T>Recorded trust</T>: {command.trustTier ?? unknown}
            </p>
            {command.trustTierNote !== null ? (
              <p className="whitespace-pre-wrap break-words">{command.trustTierNote}</p>
            ) : null}
            <div className="space-y-1 break-all">
              <p>
                <T>Log metadata only</T>: <code>{command.log?.path ?? unknown}</code>
              </p>
              <p>
                {gt("Availability: {availability}", {
                  availability:
                    command.log === null
                      ? unknown
                      : command.log.presence === "present"
                        ? gt("Present")
                        : command.log.presence === "missing"
                          ? gt("Missing")
                          : gt("Unavailable"),
                })}
              </p>
              <p>
                <T>Log contents were not captured.</T>
              </p>
              {command.log?.diagnostic ? <p>{command.log.diagnostic}</p> : null}
            </div>
            {command.error !== null ? (
              <p className="whitespace-pre-wrap break-words">
                <T>Recorded error</T>: {command.error}
              </p>
            ) : null}
            {command.diagnostics.map((diagnostic) => (
              <p key={diagnostic} className="whitespace-pre-wrap break-words">
                {diagnostic}
              </p>
            ))}
          </li>
        ))}
      </ul>
      <p>
        <T>
          Omitted commands <Var>{evidence.omittedCommandCount}</Var>
        </T>
      </p>
      {evidence.omittedCommandsDigest !== null ? (
        <p className="break-all font-mono">{evidence.omittedCommandsDigest}</p>
      ) : null}
      {evidence.diagnostics.map((diagnostic) => (
        <p key={diagnostic} className="whitespace-pre-wrap break-words">
          {diagnostic}
        </p>
      ))}
    </details>
  );
}
