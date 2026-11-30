import { WorkflowBoardArchivedCliExecutionEvidence } from "./WorkflowBoardArchivedCliExecutionEvidence";
import { useAtomValue } from "@effect/atom-react";
import {
  inspectArchivedValidatorSets,
  inspectArchivedVerificationOutputs,
  type ArchivedVerificationOutputInspection,
  type ArchivedVerificationOutput,
  type ArchivedValidatorInspection,
} from "@legioncode/client-runtime/workflow-board";
import type { EnvironmentId, ProjectId } from "@legioncode/contracts";
import { T, useGT, Var } from "gt-react";
import { useState } from "react";

import { useAtomCommand } from "../../state/use-atom-command";
import { workflowBoard } from "../../state/workflowBoard";
import { Badge } from "../ui/badge";
import { Button } from "../ui/button";

export function WorkflowBoardArchivedValidatorEvidence(props: {
  readonly environmentId: EnvironmentId;
  readonly projectId: ProjectId;
}) {
  const gt = useGT();
  const canRead = useAtomValue(
    workflowBoard.exportProductIntent.permissionAtom(props.environmentId),
  );
  const exportIntent = useAtomCommand(workflowBoard.exportProductIntent, { reportFailure: false });
  const [pending, setPending] = useState(false);
  const [inspected, setInspected] = useState(false);
  const [view, setView] = useState<ArchivedValidatorInspection | null>(null);
  const inspect = async () => {
    if (!canRead || pending) return;
    setPending(true);
    setView(null);
    const result = await exportIntent({
      environmentId: props.environmentId,
      input: { projectId: props.projectId },
    });
    setView(
      result._tag === "Success" && result.value !== null
        ? inspectArchivedValidatorSets(result.value, props.projectId)
        : null,
    );
    setInspected(true);
    setPending(false);
  };
  return (
    <div className="mt-2 grid gap-2">
      <div className="flex flex-wrap gap-2">
        <Button
          type="button"
          variant="outline"
          size="sm"
          disabled={!canRead || pending}
          onClick={() => void inspect()}
        >
          <T>Inspect archived validator evidence</T>
        </Button>
        {canRead && inspected ? (
          <Button
            type="button"
            variant="ghost"
            size="sm"
            onClick={() => {
              setInspected(false);
              setView(null);
            }}
          >
            <T>Hide archived validator evidence</T>
          </Button>
        ) : null}
      </div>
      {!canRead ? (
        <p>
          <T>You do not have permission to inspect archived validator evidence.</T>
        </p>
      ) : null}
      {canRead && pending ? (
        <p role="status">
          <T>Loading archived validator evidence…</T>
        </p>
      ) : null}
      {canRead && inspected && !pending ? (
        <section aria-label={gt("Archived validator evidence")} className="grid gap-3">
          <p>
            <T>Historical record only</T>
          </p>
          {view === null ? (
            <p>
              <T>Archived evidence unavailable</T>
            </p>
          ) : (
            <>
              {view.sets.length === 0 ? (
                <p>
                  <T>No archived validator sets are available.</T>
                </p>
              ) : null}
              {view.sets.map((set) => (
                <div
                  key={JSON.stringify([set.sourceProjectId, set.cardId, set.setDigest])}
                  className="grid min-w-0 gap-2 rounded border p-2"
                >
                  <Badge variant="secondary">
                    <T>Historical record only</T>
                  </Badge>
                  <p className="wrap-anywhere">
                    {set.sourceProjectId} · {set.cardId}
                  </p>
                  <p className="break-all font-mono text-xs">{set.setDigest}</p>
                  <ol className="grid gap-2">
                    {set.members.map((member) => (
                      <li key={member.bindingDigest} className="grid gap-1 border-t pt-2">
                        <p className="wrap-anywhere">
                          {member.ordinal + 1}. <T>Criterion</T>: {member.criterionId} ·{" "}
                          <T>Validator</T>: {member.validatorId}
                        </p>
                        <p className="break-all">
                          <T>Binding</T>: {member.bindingDigest}
                        </p>
                        {member.outcomes.length === 0 ? (
                          <p>
                            <T>No archived outcome is available.</T>
                          </p>
                        ) : null}
                        {member.outcomes.map((outcome) => (
                          <p key={outcome.claimId} className="wrap-anywhere">
                            <T>Outcome</T>:{" "}
                            {outcome.result === "passed"
                              ? gt("Passed")
                              : outcome.result === "failed"
                                ? gt("Failed")
                                : gt("Unavailable")}{" "}
                            · {outcome.claimId} · {outcome.settledAt}
                          </p>
                        ))}
                        {member.omittedOutcomeCount > 0 ? (
                          <p>
                            <T>
                              <Var>{member.omittedOutcomeCount}</Var> additional archived outcomes
                              are not shown.
                            </T>
                          </p>
                        ) : null}
                      </li>
                    ))}
                  </ol>
                </div>
              ))}
              {view.unavailableRecordCount > 0 ? (
                <p>
                  <T>
                    Archived records unavailable: <Var>{view.unavailableRecordCount}</Var>
                  </T>
                </p>
              ) : null}
              {view.omittedSetCount > 0 ? (
                <p>
                  <T>More archived validator sets are available in the exported intent bundle.</T>
                </p>
              ) : null}
            </>
          )}
        </section>
      ) : null}
      <WorkflowBoardArchivedCliExecutionEvidence
        key={JSON.stringify(["cliExecution", props.environmentId, props.projectId])}
        {...props}
      />
      <ArchivedOutputInspection
        key={JSON.stringify([props.environmentId, props.projectId])}
        {...props}
      />
    </div>
  );
}

function ArchivedOutputInspection(props: {
  readonly environmentId: EnvironmentId;
  readonly projectId: ProjectId;
}) {
  const gt = useGT();
  const canRead = useAtomValue(
    workflowBoard.exportProductIntent.permissionAtom(props.environmentId),
  );
  const exportIntent = useAtomCommand(workflowBoard.exportProductIntent, { reportFailure: false });
  const [pending, setPending] = useState(false);
  const [opened, setOpened] = useState(false);
  const [view, setView] = useState<ArchivedVerificationOutputInspection | null>(null);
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
        ? inspectArchivedVerificationOutputs(result.value, props.projectId)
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
          <T>Inspect archived verification output</T>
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
            <T>Hide archived verification output</T>
          </Button>
        ) : null}
      </div>
      {!canRead ? (
        <p>
          <T>You do not have permission to inspect archived verification output.</T>
        </p>
      ) : null}
      {canRead && pending ? (
        <p role="status">
          <T>Loading archived verification output…</T>
        </p>
      ) : null}
      {canRead && opened && !pending ? (
        <section aria-label={gt("Archived verification output")} className="grid gap-2">
          <p>
            <T>Historical record only</T> · <T>Only file metadata is shown.</T>{" "}
            <T>Passing Checks are recorded separately.</T>
          </p>
          {view === null ? (
            <p>
              <T>Archived evidence unavailable</T>
            </p>
          ) : (
            <>
              {!view.observations.length ? (
                <p>
                  <T>No archived output observations are available.</T>
                </p>
              ) : null}
              {view.observations.map((row) => (
                <ArchivedOutputReceipt
                  key={JSON.stringify([row.sourceProjectId, row.cardId, row.receiptDigest])}
                  row={row}
                />
              ))}
              {view.unavailableObservationCount > 0 ? (
                <p>
                  <T>Archived output observations unavailable</T>:{" "}
                  {view.unavailableObservationCount}
                </p>
              ) : null}
              {view.omittedObservationCount > 0 ? (
                <p>
                  <T>Some archived output observations are not shown.</T>
                </p>
              ) : null}
              {view.omittedHistoryCount > 0 ? (
                <p>
                  <T>Some archive records were omitted.</T>
                </p>
              ) : null}
            </>
          )}
        </section>
      ) : null}
    </section>
  );
}
function ArchivedOutputReceipt({ row }: { readonly row: ArchivedVerificationOutput }) {
  const file = (value: ArchivedVerificationOutput["before"]) =>
    value ? (
      <dl className="grid gap-1">
        <dt>
          <T>File digest</T>
        </dt>
        <dd className="break-all">{value.sha256}</dd>
        <dt>
          <T>File mode</T>
        </dt>
        <dd>{value.mode}</dd>
        <dt>
          <T>File bytes</T>
        </dt>
        <dd>{value.bytes}</dd>
      </dl>
    ) : (
      <p>
        <T>Not present before</T>
      </p>
    );
  return (
    <details className="min-w-0 rounded border p-2">
      <summary className="wrap-anywhere">
        <T>Verification output receipt</T> · {row.recordedAt} · {row.checkId}
      </summary>
      <div className="grid gap-2 pt-2">
        <p className="wrap-anywhere">
          {row.sourceProjectId} · {row.cardId} · {row.taskId}
        </p>
        <p className="wrap-anywhere">
          <T>Output path</T>: {row.outputPath}
        </p>
        <p className="break-all">{row.receiptDigest}</p>
        <p>
          <T>Before output</T>
        </p>
        {file(row.before)}
        <p>
          <T>After output</T>
        </p>
        {file(row.after)}
      </div>
    </details>
  );
}
