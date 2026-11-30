import { useAtomValue } from "@effect/atom-react";
import {
  inspectArchivedCliExecutionEvidence,
  type ArchivedCliExecutionEvidenceInspection,
} from "@legioncode/client-runtime/workflow-board";
import type { EnvironmentId, ProjectId } from "@legioncode/contracts";
import { T, Var } from "gt-react";
import { useState } from "react";

import { useAtomCommand } from "../../state/use-atom-command";
import { workflowBoard } from "../../state/workflowBoard";
import { Button } from "../ui/button";
import { WorkflowBoardCliHistoricalExecutionEvidence } from "./WorkflowBoardCliHistoricalExecutionEvidence";

export function WorkflowBoardArchivedCliExecutionEvidence(props: {
  readonly environmentId: EnvironmentId;
  readonly projectId: ProjectId;
}) {
  const canRead = useAtomValue(
    workflowBoard.exportProductIntent.permissionAtom(props.environmentId),
  );
  const exportIntent = useAtomCommand(workflowBoard.exportProductIntent, { reportFailure: false });
  const [pending, setPending] = useState(false);
  const [opened, setOpened] = useState(false);
  const [view, setView] = useState<ArchivedCliExecutionEvidenceInspection | null>(null);
  async function inspect() {
    if (!canRead || pending) return;
    setPending(true);
    setView(null);
    const result = await exportIntent({
      environmentId: props.environmentId,
      input: { projectId: props.projectId },
    });
    setView(
      result._tag === "Success" && result.value !== null
        ? inspectArchivedCliExecutionEvidence(result.value, props.projectId)
        : null,
    );
    setOpened(true);
    setPending(false);
  }
  return (
    <section className="grid gap-2">
      <div className="flex flex-wrap gap-2">
        <Button
          type="button"
          variant="outline"
          size="sm"
          disabled={!canRead || pending}
          onClick={() => void inspect()}
        >
          <T>Inspect archived CLI execution</T>
        </Button>
        {canRead && opened ? (
          <Button
            type="button"
            variant="ghost"
            size="sm"
            onClick={() => {
              setOpened(false);
              setView(null);
            }}
          >
            <T>Hide archived CLI execution</T>
          </Button>
        ) : null}
      </div>
      {!canRead ? (
        <p>
          <T>You do not have permission to inspect archived CLI execution.</T>
        </p>
      ) : null}
      {canRead && pending ? (
        <p role="status">
          <T>Loading archived CLI execution…</T>
        </p>
      ) : null}
      {canRead && opened && !pending ? (
        <div className="grid gap-2">
          <p>
            <T>Historical record only</T>
          </p>
          {view === null ? (
            <p>
              <T>Archived evidence unavailable</T>
            </p>
          ) : (
            <>
              {view.executions.length === 0 ? (
                <p>
                  <T>No archived CLI execution evidence is available.</T>
                </p>
              ) : null}
              {view.executions.map((row) => (
                <div
                  key={JSON.stringify([row.sourceProjectId, row.cardId, row.receiptId])}
                  className="grid min-w-0 gap-2 rounded border p-2"
                >
                  <p className="wrap-anywhere">
                    {row.sourceProjectId} · {row.cardId} · {row.receiptId}
                  </p>
                  <WorkflowBoardCliHistoricalExecutionEvidence evidence={row.evidence} />
                </div>
              ))}
              {view.unavailableRecordCount > 0 ? (
                <p>
                  <T>
                    Archived execution records unavailable: <Var>{view.unavailableRecordCount}</Var>
                  </T>
                </p>
              ) : null}
              {view.omittedExecutionCount > 0 ? (
                <p>
                  <T>Some archived execution records are not shown.</T>
                </p>
              ) : null}
            </>
          )}
        </div>
      ) : null}
    </section>
  );
}
