import { useAtomValue } from "@effect/atom-react";
import {
  canInspectObjectiveReleaseCheckOptions,
  objectiveReleaseCheckCandidate,
} from "@legioncode/client-runtime/workflow-board";
import type {
  EnvironmentId,
  ExecutionObjectiveCommandInput,
  ExecutionObjectiveProjection,
  ProjectId,
} from "@legioncode/contracts";
import { T } from "gt-react";
import { useState } from "react";

import { useEnvironmentQuery } from "../../state/query";
import { workflowBoard } from "../../state/workflowBoard";
import { Button } from "../ui/button";
import { Checkbox } from "../ui/checkbox";

export function WorkflowBoardObjectiveReleaseChecks(props: {
  readonly available: boolean;
  readonly canOperate: boolean;
  readonly environmentId: EnvironmentId;
  readonly projectId: ProjectId;
  readonly objective: ExecutionObjectiveProjection;
  readonly onBind: (
    action: Extract<ExecutionObjectiveCommandInput["action"], { type: "bindReleaseChecks" }>,
  ) => void;
}) {
  const { available, canOperate, environmentId, projectId, objective } = props;
  const checks = objective.releaseChecks;
  const mayRead = useAtomValue(workflowBoard.releaseReadPermissionAtom(environmentId));
  const inspect = available && mayRead && canInspectObjectiveReleaseCheckOptions(objective);
  const query = useEnvironmentQuery(
    inspect ? workflowBoard.release({ environmentId, input: { projectId } }) : null,
  );
  const [selection, setSelection] = useState<{
    revision: number;
    digest: string;
    ids: readonly string[];
  } | null>(null);
  if (!available || (checks === undefined && !inspect)) return null;

  const release = query.data ?? null;
  const candidate = objectiveReleaseCheckCandidate(objective, release);
  const criteria =
    candidate?.content.criteria.filter(
      (criterion) => criterion.phase === "preDelivery" && criterion.nativeCheck !== undefined,
    ) ?? [];
  const selected = (
    selection?.revision === objective.revision && selection.digest === candidate?.digest
      ? selection.ids
      : (checks?.criterionIds.slice(checks.cursor) ?? [])
  ).filter((id) => criteria.some((criterion) => criterion.id === id));
  const bind = () => {
    const [first, ...rest] = selected;
    if (
      !canOperate ||
      !inspect ||
      !query.isSuccess ||
      !release ||
      !candidate ||
      first === undefined
    )
      return;
    props.onBind({
      type: "bindReleaseChecks",
      objectiveId: objective.objectiveId,
      expectedRevision: objective.revision,
      expectedReleaseRevision: release.revision,
      candidateId: candidate.candidateId,
      candidateDigest: candidate.digest,
      criterionIds: [first, ...rest],
    });
  };
  return (
    <section className="grid gap-2 rounded border p-3 text-xs">
      <h4 className="font-medium">
        <T>Objective release Checks</T>
      </h4>
      {checks ? (
        <>
          <p className="break-all">
            {checks.candidateId} · {checks.sourceIdentity}
          </p>
          <ol className="grid gap-1">
            {checks.targets.map((target) => (
              <li className="break-all" key={target.criterionId}>
                {target.criterionId} ·{" "}
                {target.phase === "recorded" ? <T>Observation recorded</T> : <T>Check pending</T>}
                {target.receiptId ? ` · ${target.receiptId}` : ""}
                {target.observationId ? ` · ${target.observationId}` : ""}
              </li>
            ))}
          </ol>
        </>
      ) : null}
      {!inspect ? null : query.error ? (
        <p role="alert">{query.error}</p>
      ) : query.isPending ? (
        <p role="status">
          <T>Loading the current release candidate…</T>
        </p>
      ) : query.isSuccess && !candidate ? (
        <p>
          <T>The current release candidate needs a matching Git inclusion record.</T>
        </p>
      ) : criteria.length ? (
        <>
          <p>
            <T>
              Select up to eight Checks in run order. Passing receipts record observations for this
              exact candidate.
            </T>
          </p>
          <ul className="grid gap-2">
            {criteria.map((criterion) => (
              <li key={criterion.id}>
                <label className="flex items-center gap-2">
                  <Checkbox
                    checked={selected.includes(criterion.id)}
                    disabled={
                      !canOperate || (selected.length >= 8 && !selected.includes(criterion.id))
                    }
                    onCheckedChange={(marked) => {
                      if (!candidate) return;
                      setSelection({
                        revision: objective.revision,
                        digest: candidate.digest,
                        ids:
                          marked === true
                            ? [...selected, criterion.id]
                            : selected.filter((id) => id !== criterion.id),
                      });
                    }}
                  />
                  {criterion.id} · {criterion.procedure}
                </label>
              </li>
            ))}
          </ul>
          {selected.length ? <p className="break-all">{selected.join(" → ")}</p> : null}
          <div>
            <Button
              type="button"
              size="xs"
              variant="outline"
              disabled={!canOperate || selected.length === 0 || !query.isSuccess}
              onClick={bind}
            >
              {checks ? (
                <T>Reauthorize selected release Checks</T>
              ) : (
                <T>Authorize selected release Checks</T>
              )}
            </Button>
          </div>
        </>
      ) : query.isSuccess ? (
        <p>
          <T>This candidate has no native pre-delivery Checks.</T>
        </p>
      ) : null}
    </section>
  );
}
