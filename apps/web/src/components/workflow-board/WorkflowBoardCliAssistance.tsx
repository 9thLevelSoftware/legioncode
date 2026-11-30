import type { WorkflowBoardCliAssistanceHistory } from "@legioncode/contracts";
import { T, useGT } from "gt-react";

export function WorkflowBoardCliAssistance({
  history,
}: {
  readonly history: WorkflowBoardCliAssistanceHistory;
}) {
  const gt = useGT();
  return (
    <details className="grid gap-2 rounded-md border p-3 text-xs">
      <summary className="cursor-pointer font-medium">
        <T>CLI assistance history</T>
      </summary>
      <ul className="grid gap-2 pt-2">
        {history.records.map((record) => (
          <li className="grid gap-1 border-t pt-2" key={record.sourcePath}>
            <p className="break-all font-mono">
              {record.sourcePath} · {record.sourceDigest}
            </p>
            {record.session ? (
              <>
                <p>
                  {record.session.sessionId} · {record.session.specId} · {record.session.guidance}
                </p>
                <p>
                  {record.session.paused ? (
                    <T>Source session paused</T>
                  ) : (
                    <T>Source session active</T>
                  )}
                  {" · "}
                  {gt("Source cursor {stage}, round {round}", record.session.cursor)}
                  {record.session.cursor.questionId ? ` · ${record.session.cursor.questionId}` : ""}
                </p>
                {record.nativeGuidanceProposal ? (
                  <p>
                    {gt("Proposed guidance {guidance}", {
                      guidance: record.nativeGuidanceProposal,
                    })}
                  </p>
                ) : null}
                {record.session.decisionIds.length ? (
                  <p>
                    <T>Source decision IDs</T> · {record.session.decisionIds.join(", ")}
                  </p>
                ) : null}
                {record.session.comparisonIds.length ? (
                  <p>
                    <T>Source comparison IDs</T> · {record.session.comparisonIds.join(", ")}
                  </p>
                ) : null}
              </>
            ) : null}
            {record.diagnostics.map((diagnostic) => (
              <p key={diagnostic}>{diagnostic}</p>
            ))}
          </li>
        ))}
      </ul>
      {history.compatibilityBlockers.map((blocker) => (
        <p key={blocker}>{blocker}</p>
      ))}
    </details>
  );
}
