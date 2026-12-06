import { useAtomValue } from "@effect/atom-react";
import type {
  EnvironmentId,
  ExecutionObjectiveCommandInput,
  ExecutionObjectiveProjection,
  ProjectId,
} from "@legioncode/contracts";
import { T } from "gt-react";

import { useEnvironmentQuery } from "../../state/query";
import { workflowBoard } from "../../state/workflowBoard";
import { Button } from "../ui/button";

export function WorkflowBoardObjectiveReleaseIntegration(props: {
  readonly available: boolean;
  readonly canOperate: boolean;
  readonly environmentId: EnvironmentId;
  readonly projectId: ProjectId;
  readonly objective: ExecutionObjectiveProjection;
  readonly onBind: (
    action: Extract<ExecutionObjectiveCommandInput["action"], { type: "bindReleaseIntegration" }>,
  ) => void;
}) {
  const gate = props.objective.releaseIntegration;
  const requiredReceipts = new Set(props.objective.acceptedChanges?.map((row) => row.receiptId));
  const inspect =
    props.available &&
    props.objective.waitForChangeAcceptance === true &&
    gate?.phase !== "recorded" &&
    requiredReceipts.size > 0 &&
    ["executionComplete", "blocked", "paused"].includes(props.objective.status);
  const mayRead = useAtomValue(workflowBoard.releaseReadPermissionAtom(props.environmentId));
  const query = useEnvironmentQuery(
    inspect && mayRead
      ? workflowBoard.release({
          environmentId: props.environmentId,
          input: { projectId: props.projectId },
        })
      : null,
  );
  if (!gate && (!inspect || !mayRead)) return null;

  const snapshot = query.data;
  const candidate = snapshot?.currentCandidate;
  const candidateReceipts = new Set(candidate?.content.acceptedChangeReceiptIds);
  const exact =
    candidate !== undefined &&
    candidate !== null &&
    candidate.baselineCurrent &&
    candidate.baselineId === props.objective.baselineId &&
    candidate.content.acceptedChangeReceiptIds.length === requiredReceipts.size &&
    candidateReceipts.size === requiredReceipts.size &&
    [...requiredReceipts].every((id) => candidateReceipts.has(id)) &&
    /^commit:(?:[a-f0-9]{40}|[a-f0-9]{64})$/.test(candidate.content.sourceIdentity);
  return (
    <section className="grid gap-1 rounded border p-3 text-xs">
      <h4 className="font-medium">
        <T>Release Git inclusion</T>
      </h4>
      {gate ? (
        <>
          <p>
            {gate.phase === "recorded" ? (
              <T>Git inclusion recorded</T>
            ) : (
              <T>Git inclusion pending</T>
            )}
          </p>
          <p className="break-all">
            {gate.candidateId} · {gate.sourceIdentity}
          </p>
          {gate.observationId ? <p className="break-all">{gate.observationId}</p> : null}
        </>
      ) : null}
      {!inspect || !mayRead ? null : query.error ? (
        <p role="alert">{query.error}</p>
      ) : query.isPending ? (
        <p role="status">
          <T>Loading the current release candidate…</T>
        </p>
      ) : snapshot && exact ? (
        <>
          <p className="break-all">
            {candidate.candidateId} · {candidate.content.sourceIdentity}
          </p>
          <div>
            <Button
              type="button"
              size="xs"
              variant="outline"
              disabled={!props.canOperate || !query.isSuccess}
              onClick={() =>
                props.onBind({
                  type: "bindReleaseIntegration",
                  objectiveId: props.objective.objectiveId,
                  expectedRevision: props.objective.revision,
                  expectedReleaseRevision: snapshot.revision,
                  candidateId: candidate.candidateId,
                  candidateDigest: candidate.digest,
                })
              }
            >
              <T>Verify Git inclusion for this candidate</T>
            </Button>
          </div>
        </>
      ) : query.isSuccess ? (
        <p>
          <T>
            Choose a current release candidate with these accepted changes and a full Git commit.
          </T>
        </p>
      ) : null}
    </section>
  );
}
