import { runWithCleanup } from "~/lib/runWithCleanup";
import { useAtomValue } from "@effect/atom-react";
import { workflowBoardErrorMessage } from "@legioncode/client-runtime/workflow-board";
import type {
  EnvironmentId,
  ProductIntegrationRefSettlement,
  ProductIntegrationRefReceipt,
  ProductIntegrationRefHistory,
  ProjectId,
} from "@legioncode/contracts";
import * as Cause from "effect/Cause";
import { T, useGT, useMessages, Var } from "gt-react";
import { useRef, useState, type ReactNode } from "react";

import { useEnvironmentQuery } from "../../state/query";
import { useAtomCommand } from "../../state/use-atom-command";
import { workflowBoard } from "../../state/workflowBoard";
import { Button } from "../ui/button";

function claimPhase(phase: ProductIntegrationRefReceipt["phase"]) {
  return phase === "claimed" ? (
    <T>Claimed</T>
  ) : phase === "inDoubt" ? (
    <T>In doubt</T>
  ) : phase === "advanced" ? (
    <T>Advanced</T>
  ) : phase === "refChanged" ? (
    <T>Ref changed</T>
  ) : phase === "reconciled" ? (
    <T>Reconciled</T>
  ) : (
    <T>Unavailable</T>
  );
}

function IntegrationClaim({
  claim,
  children,
}: {
  readonly claim: Omit<ProductIntegrationRefReceipt, "note"> & { readonly note?: string | null };
  readonly children?: ReactNode;
}) {
  return (
    <li className="grid gap-2 rounded border p-3 text-xs">
      <p className="break-all">
        <T>
          Original claim <Var>{claim.claimId}</Var>
        </T>
      </p>
      <dl className="grid gap-x-3 gap-y-1 break-all sm:grid-cols-[auto_minmax(0,1fr)]">
        <dt>
          <T>Original candidate</T>
        </dt>
        <dd>
          {claim.subject.authority.candidateId} · {claim.subject.authority.candidateDigest}
        </dd>
        <dt>
          <T>Original claim phase</T>
        </dt>
        <dd>{claimPhase(claim.phase)}</dd>
        <dt>
          <T>Original attempt time</T>
        </dt>
        <dd>{claim.claimedAt}</dd>
        <dt>
          <T>Owned integration ref</T>
        </dt>
        <dd>{claim.subject.targetRef}</dd>
        <dt>
          <T>Original desired commit</T>
        </dt>
        <dd>{claim.subject.desiredCommit}</dd>
        <dt>
          <T>Expected original commit</T>
        </dt>
        <dd>{claim.subject.expectedOldCommit ?? <T>Ref did not exist</T>}</dd>
        {claim.observedCommit ? (
          <>
            <dt>
              <T>Observed commit</T>
            </dt>
            <dd>{claim.observedCommit}</dd>
          </>
        ) : null}
        <dt>
          <T>Original receipt digest</T>
        </dt>
        <dd>{claim.receiptDigest}</dd>
      </dl>
      {claim.note ? <p className="whitespace-pre-wrap wrap-anywhere">{claim.note}</p> : null}
      <details className="break-all">
        <summary>
          <T>Integration authority identities</T>
        </summary>
        <dl className="mt-2 grid gap-x-3 gap-y-1 sm:grid-cols-[auto_minmax(0,1fr)]">
          <dt>
            <T>Release revision</T>
          </dt>
          <dd>{claim.subject.authority.releaseRevision}</dd>
          <dt>
            <T>Baseline identity</T>
          </dt>
          <dd>
            {claim.subject.authority.baselineId} · {claim.subject.authority.baselineDigest}
          </dd>
          <dt>
            <T>Native evidence digest</T>
          </dt>
          <dd>{claim.subject.authority.evidenceDigest}</dd>
          <dt>
            <T>Repository and checkout identities</T>
          </dt>
          <dd>
            {claim.subject.repositoryDigest} · {claim.subject.checkoutDigest}
          </dd>
          <dt>
            <T>Source identity</T>
          </dt>
          <dd>{claim.subject.sourceDigest}</dd>
          <dt>
            <T>Git runner identity</T>
          </dt>
          <dd>{claim.subject.gitRunnerDigest}</dd>
        </dl>
      </details>
      {children}
    </li>
  );
}

function RestoredIntegrationHistory({
  history,
}: {
  readonly history: ProductIntegrationRefHistory;
}) {
  const gt = useGT();
  return (
    <details
      className="grid gap-3 rounded border p-3 text-xs"
      aria-label={gt("Restored integration ref history")}
    >
      <summary className="cursor-pointer font-medium">
        <T>Restored integration ref history</T>
      </summary>
      <div className="mt-3 grid gap-3">
        <p>
          <T>Read-only records from the original environment.</T>
        </p>
        <p className="text-muted-foreground">
          <T>
            Historical records only. Restoring this history does not authorize ref writes or
            reconciliation.
          </T>
        </p>
        <dl className="grid gap-x-3 gap-y-1 break-all sm:grid-cols-[auto_minmax(0,1fr)]">
          <dt>
            <T>Archive digest</T>
          </dt>
          <dd>{history.digest}</dd>
          <dt>
            <T>Observation boundary</T>
          </dt>
          <dd>{history.observationBoundary}</dd>
        </dl>
        {history.omitted.length > 0 ? (
          <details>
            <summary>
              <T>Omitted history fields</T>
            </summary>
            <ul>
              {history.omitted.map((field) => (
                <li key={field}>{field}</li>
              ))}
            </ul>
          </details>
        ) : null}
        <ul className="grid gap-3">
          {history.receipts.map((claim) => (
            <IntegrationClaim
              key={`${claim.sourceProjectId}:${claim.claimId}:${claim.receiptDigest}`}
              claim={claim}
            >
              <dl className="grid gap-x-3 gap-y-1 break-all sm:grid-cols-[auto_minmax(0,1fr)]">
                <dt>
                  <T>Original project identity</T>
                </dt>
                <dd>{claim.sourceProjectId}</dd>
                {claim.noteDigest ? (
                  <>
                    <dt>
                      <T>Archived note digest</T>
                    </dt>
                    <dd>{claim.noteDigest}</dd>
                  </>
                ) : null}
              </dl>
            </IntegrationClaim>
          ))}
        </ul>
        {history.reconciliations.length > 0 ? (
          <section className="grid gap-2">
            <h4 className="font-medium">
              <T>Independent reconciliation facts</T>
            </h4>
            <ul className="grid gap-3">
              {history.reconciliations.map((fact) => (
                <li key={fact.reconciliationDigest} className="grid gap-2 rounded border p-3">
                  <p>
                    <T>
                      Original claim <Var>{fact.claimId}</Var>
                    </T>
                  </p>
                  <dl className="grid gap-x-3 gap-y-1 break-all sm:grid-cols-[auto_minmax(0,1fr)]">
                    <dt>
                      <T>Original project identity</T>
                    </dt>
                    <dd>{fact.sourceProjectId}</dd>
                    <dt>
                      <T>Reconciliation digest</T>
                    </dt>
                    <dd>{fact.reconciliationDigest}</dd>
                    <dt>
                      <T>Prior receipt digest</T>
                    </dt>
                    <dd>{fact.priorReceiptDigest}</dd>
                    <dt>
                      <T>Settled receipt digest</T>
                    </dt>
                    <dd>{fact.receiptDigest}</dd>
                    <dt>
                      <T>Prior claim phase</T>
                    </dt>
                    <dd>{claimPhase(fact.priorPhase)}</dd>
                    <dt>
                      <T>Observed commit</T>
                    </dt>
                    <dd>{fact.observedCommit}</dd>
                    <dt>
                      <T>Observed by</T>
                    </dt>
                    <dd>{fact.observedBy}</dd>
                    <dt>
                      <T>Observed at</T>
                    </dt>
                    <dd>{fact.observedAt}</dd>
                    <dt>
                      <T>Archived note digest</T>
                    </dt>
                    <dd>{fact.noteDigest}</dd>
                  </dl>
                </li>
              ))}
            </ul>
          </section>
        ) : null}
      </div>
    </details>
  );
}

export function WorkflowBoardIntegrationRefRecovery(props: {
  readonly environmentId: EnvironmentId;
  readonly projectId: ProjectId;
  readonly onRefresh: () => void;
}) {
  const { environmentId, projectId } = props;
  const gt = useGT();
  const messages = useMessages();
  const [opened, setOpened] = useState(false);
  const [pending, setPending] = useState(false);
  const [result, setResult] = useState<ProductIntegrationRefSettlement | null>(null);
  const [error, setError] = useState<string | null>(null);
  const inFlight = useRef(false);
  const canRead = useAtomValue(workflowBoard.integrationRefReadPermissionAtom(environmentId));
  const permitted = useAtomValue(
    workflowBoard.integrationRefReconcile.permissionAtom(environmentId),
  );
  const query = useEnvironmentQuery(
    opened && canRead
      ? workflowBoard.integrationRefRecovery({ environmentId, input: { projectId } })
      : null,
  );
  const reconcile = useAtomCommand(workflowBoard.integrationRefReconcile, {
    label: "workflow board reconcile integration ref",
    reportFailure: false,
  });
  const handleReconcile = async (claimId: string, expectedReceiptDigest: string) => {
    if (!permitted || !query.isSuccess || query.isPending || inFlight.current) return;
    inFlight.current = true;
    setPending(true);
    setError(null);
    return runWithCleanup(
      async () => {
        const response = await reconcile({
          environmentId,
          input: { projectId, claimId, expectedReceiptDigest },
        });
        if (response._tag === "Failure")
          setError(
            workflowBoardErrorMessage(Cause.squash(response.cause), messages) ??
              gt(
                "Could not reconcile the original integration claim. Preserve it and inspect again.",
              ),
          );
        else setResult(response.value);
        props.onRefresh();
        query.refresh();
      },
      () => {
        inFlight.current = false;
        setPending(false);
      },
    );
  };
  return (
    <section
      className="grid gap-3 rounded-md border p-3 text-sm"
      aria-label={gt("Integration ref recovery")}
    >
      <h3 className="font-medium">
        <T>Integration ref recovery</T>
      </h3>
      <p className="text-xs text-muted-foreground">
        <T>
          Inspect unresolved original claims, including claims for earlier candidates.
          Reconciliation reads the current ref and records what was observed.
        </T>
      </p>
      <div>
        <Button
          variant="outline"
          size="sm"
          disabled={!canRead || pending}
          onClick={() => {
            setOpened(true);
            query.refresh();
          }}
        >
          <T>Inspect unresolved integration claims</T>
        </Button>
      </div>
      {query.isPending ? (
        <p className="text-xs">
          <T>Reading integration claims…</T>
        </p>
      ) : null}
      {query.error || error ? (
        <p role="alert" className="text-xs text-destructive">
          {query.error ?? error}
        </p>
      ) : null}
      {query.data ? (
        <>
          {query.data.truncated ? (
            <p className="text-xs">
              <T>More integration claims exist than this view can show.</T>
            </p>
          ) : null}
          {query.data.unresolved.length === 0 ? (
            <p className="text-xs">
              <T>No unresolved integration claims were returned.</T>
            </p>
          ) : null}
          <ul className="grid gap-3">
            {query.data.unresolved.map((claim) => (
              <IntegrationClaim key={claim.claimId} claim={claim}>
                <div>
                  <Button
                    variant="outline"
                    size="sm"
                    disabled={
                      !permitted ||
                      pending ||
                      query.isPending ||
                      (result?.receipt.claimId === claim.claimId &&
                        result.receipt.phase !== "claimed" &&
                        result.receipt.phase !== "inDoubt")
                    }
                    onClick={() => void handleReconcile(claim.claimId, claim.receiptDigest)}
                  >
                    <T>
                      Reconcile claim <Var>{claim.claimId}</Var>
                    </T>
                  </Button>
                </div>
              </IntegrationClaim>
            ))}
          </ul>
          {(query.data.recentlyReconciled?.length ?? 0) > 0 ? (
            <section className="grid gap-2">
              <h4 className="text-xs font-medium">
                <T>Recently reconciled integration claims</T>
              </h4>
              <ul className="grid gap-3">
                {query.data.recentlyReconciled?.map((claim) => (
                  <IntegrationClaim key={claim.claimId} claim={claim} />
                ))}
              </ul>
            </section>
          ) : null}
          {query.data.integrationRefHistory ? (
            <RestoredIntegrationHistory history={query.data.integrationRefHistory} />
          ) : null}
        </>
      ) : null}
      {result ? (
        <div className="grid gap-1 rounded border p-3 text-xs" role="status">
          <h4 className="font-medium">
            <T>Last reconciliation response</T>
          </h4>
          <p className="break-all">
            <T>
              Observed original claim <Var>{result.receipt.claimId}</Var>
            </T>
          </p>
          <p>
            {result.observation === "desired" ? (
              <T>The original desired commit was observed. Review the settled claim receipt.</T>
            ) : result.observation === "different" ? (
              <T>
                The observed ref differs from the original desired commit. Review this dispute;
                reconciliation does not advance the ref.
              </T>
            ) : result.observation === "missing" ? (
              <T>The integration ref was not found. Review the original claim and source state.</T>
            ) : (
              <T>
                The ref state is unavailable. Preserve this claim and reconcile it before another
                attempt.
              </T>
            )}
          </p>
          {result.observedCommit ? <p className="break-all">{result.observedCommit}</p> : null}
          {result.receipt.note ? (
            <p className="whitespace-pre-wrap wrap-anywhere">{result.receipt.note}</p>
          ) : null}
          <p className="break-all text-muted-foreground">{result.receipt.receiptDigest}</p>
        </div>
      ) : null}
    </section>
  );
}
