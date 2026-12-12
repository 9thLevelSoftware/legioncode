import { runWithCleanup } from "~/lib/runWithCleanup";
import { useAtomValue } from "@effect/atom-react";
import { workflowBoardErrorMessage } from "@legioncode/client-runtime/workflow-board";
import type {
  EnvironmentId,
  ProductIntegrationRefReceipt,
  ProductReleaseSnapshot,
} from "@legioncode/contracts";
import * as Cause from "effect/Cause";
import { T, useGT, useMessages } from "gt-react";
import { useRef, useState } from "react";

import { randomUUID } from "../../lib/utils";
import { useEnvironmentQuery } from "../../state/query";
import { useAtomCommand } from "../../state/use-atom-command";
import { workflowBoard } from "../../state/workflowBoard";
import { Button } from "../ui/button";

export function WorkflowBoardIntegrationRefPanel(props: {
  readonly environmentId: EnvironmentId;
  readonly snapshot: ProductReleaseSnapshot;
  readonly onRefresh: () => void;
}) {
  const { environmentId, snapshot } = props;
  const gt = useGT();
  const messages = useMessages();
  const candidate = snapshot.currentCandidate;
  const [opened, setOpened] = useState(false);
  const [pending, setPending] = useState(false);
  const [submittedSubject, setSubmittedSubject] = useState<string | null>(null);
  const [receipt, setReceipt] = useState<{
    receipt: ProductIntegrationRefReceipt;
    previewStamp: number;
  } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const inFlight = useRef(false);
  const canRead = useAtomValue(workflowBoard.integrationRefReadPermissionAtom(environmentId));
  const permitted = useAtomValue(workflowBoard.advanceIntegrationRef.permissionAtom(environmentId));
  const previewQuery = useEnvironmentQuery(
    opened && canRead && candidate
      ? workflowBoard.previewIntegrationRef({
          environmentId,
          input: { projectId: snapshot.projectId, candidateId: candidate.candidateId },
        })
      : null,
  );
  const advance = useAtomCommand(workflowBoard.advanceIntegrationRef, {
    label: "workflow board advance integration ref",
    reportFailure: false,
  });
  const preview = previewQuery.data;
  const subject = preview?.subject;
  const current =
    previewQuery.isSuccess &&
    !previewQuery.isPending &&
    subject !== undefined &&
    candidate !== null &&
    subject.authority.releaseRevision === snapshot.revision &&
    subject.authority.candidateId === candidate.candidateId &&
    subject.authority.candidateDigest === candidate.digest &&
    subject.authority.baselineId === candidate.baselineId &&
    subject.authority.baselineDigest === candidate.baselineDigest &&
    subject.authority.baselineId === snapshot.currentBaselineId &&
    candidate.baselineCurrent;
  const subjectKey = subject ? JSON.stringify(subject) : null;
  const serverReceipt = preview?.currentClaim ?? preview?.latestReceipt;
  const latest =
    previewQuery.dataUpdatedAt > (receipt?.previewStamp ?? -1)
      ? (serverReceipt ?? receipt?.receipt)
      : (receipt?.receipt ?? serverReceipt);
  const uncertain = latest?.phase === "inDoubt" || latest?.phase === "claimed";
  const canAdvance =
    current &&
    permitted &&
    preview?.canAdvance === true &&
    preview?.currentClaim == null &&
    !uncertain &&
    !pending &&
    submittedSubject !== subjectKey;

  const handleAdvance = async () => {
    if (!canAdvance || !subject || inFlight.current) return;
    inFlight.current = true;
    setPending(true);
    setSubmittedSubject(subjectKey);
    setError(null);
    return runWithCleanup(
      async () => {
        const result = await advance({
          environmentId,
          input: { projectId: snapshot.projectId, commandId: randomUUID(), subject },
        });
        if (result._tag === "Failure") {
          setError(
            workflowBoardErrorMessage(Cause.squash(result.cause), messages) ??
              gt(
                "The integration ref request outcome is unavailable. Inspect the existing claim before taking another action.",
              ),
          );
        } else setReceipt({ receipt: result.value, previewStamp: previewQuery.dataUpdatedAt });
        props.onRefresh();
        previewQuery.refresh();
      },
      () => {
        inFlight.current = false;
        setPending(false);
      },
    );
  };
  if (!candidate) return null;
  return (
    <section
      className="grid gap-3 rounded-md border p-3 text-sm"
      aria-label={gt("LegionCode integration ref")}
    >
      <h3 className="font-medium">
        <T>LegionCode integration ref</T>
      </h3>
      <p className="text-xs text-muted-foreground">
        <T>
          Inspect the verified candidate and the current ref before explicitly advancing the
          LegionCode-owned integration ref.
        </T>
      </p>
      <div className="flex flex-wrap gap-2">
        <Button
          variant="outline"
          size="sm"
          disabled={!canRead || pending}
          onClick={() => {
            setOpened(true);
            previewQuery.refresh();
          }}
        >
          <T>Inspect integration ref</T>
        </Button>
        {subject ? (
          <Button
            variant="outline"
            size="sm"
            disabled={!canAdvance}
            onClick={() => void handleAdvance()}
          >
            <T>Advance integration ref</T>
          </Button>
        ) : null}
      </div>
      {previewQuery.isPending ? (
        <p className="text-xs">
          <T>Inspecting integration ref…</T>
        </p>
      ) : null}
      {previewQuery.error || error ? (
        <p role="alert" className="text-xs text-destructive">
          {previewQuery.error ?? error}
        </p>
      ) : null}
      {subject ? (
        <>
          {preview?.targetState === "diverged" ? (
            <p className="text-xs">
              <T>
                The integration ref has diverged. Create a merge containing both the current ref and
                the existing accepted commits, then independently approve and verify the combined
                candidate. Preserve accepted commit identities.
              </T>
            </p>
          ) : preview?.targetState === "current" ? (
            <p className="text-xs">
              <T>The integration ref already points to this verified candidate.</T>
            </p>
          ) : preview?.targetState === "unknown" ? (
            <p className="text-xs">
              <T>
                The integration ref state is unknown. Inspect its existing claims and source state
                before another action.
              </T>
            </p>
          ) : null}
          {!current ? (
            <p className="text-xs">
              <T>Release authority changed. Inspect the current candidate again.</T>
            </p>
          ) : null}
          <dl className="grid gap-x-3 gap-y-1 break-all text-xs sm:grid-cols-[auto_minmax(0,1fr)]">
            <dt>
              <T>Owned integration ref</T>
            </dt>
            <dd>{subject.targetRef}</dd>
            <dt>
              <T>Expected current commit</T>
            </dt>
            <dd>{subject.expectedOldCommit ?? <T>Ref does not exist</T>}</dd>
            <dt>
              <T>Verified candidate commit</T>
            </dt>
            <dd>{subject.desiredCommit}</dd>
            <dt>
              <T>Native evidence digest</T>
            </dt>
            <dd>{subject.authority.evidenceDigest}</dd>
          </dl>
          <details className="break-all text-xs">
            <summary>
              <T>Integration authority identities</T>
            </summary>
            <dl className="mt-2 grid gap-1">
              <dt>
                <T>Candidate identity</T>
              </dt>
              <dd>
                {subject.authority.candidateId} · {subject.authority.candidateDigest}
              </dd>
              <dt>
                <T>Baseline identity</T>
              </dt>
              <dd>
                {subject.authority.baselineId} · {subject.authority.baselineDigest}
              </dd>
              <dt>
                <T>Repository and checkout identities</T>
              </dt>
              <dd>{subject.repositoryDigest}</dd>
              <dd>{subject.checkoutDigest}</dd>
              <dt>
                <T>Git runner identity</T>
              </dt>
              <dd>{subject.gitRunnerDigest}</dd>
              <dt>
                <T>Source identity</T>
              </dt>
              <dd>{subject.sourceDigest}</dd>
            </dl>
          </details>
        </>
      ) : null}
      {latest ? (
        <div className="grid gap-1 text-xs">
          <p>
            {latest.phase === "reconciled" ? (
              <T>Integration ref claim reconciled</T>
            ) : latest.phase === "advanced" ? (
              <T>Integration ref advanced</T>
            ) : latest.phase === "refChanged" ? (
              <T>The integration ref changed before advancement.</T>
            ) : latest.phase === "unavailable" ? (
              <T>Integration ref advancement unavailable</T>
            ) : (
              <T>
                Integration ref outcome requires reconciliation. Preserve this claim and confirm the
                ref state before another attempt.
              </T>
            )}
          </p>
          {latest.note ? <p className="whitespace-pre-wrap wrap-anywhere">{latest.note}</p> : null}
          {latest.observedCommit ? <p className="break-all">{latest.observedCommit}</p> : null}
          <p className="break-all text-muted-foreground">
            {latest.claimId} · {latest.receiptDigest}
          </p>
        </div>
      ) : null}
      {submittedSubject === subjectKey && error ? (
        <p className="text-xs">
          <T>
            This request was submitted. Reconcile its existing claim before requesting another
            advancement.
          </T>
        </p>
      ) : null}
    </section>
  );
}
