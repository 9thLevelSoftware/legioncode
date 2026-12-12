import { runWithCleanup } from "~/lib/runWithCleanup";
import { useAtomValue } from "@effect/atom-react";
import {
  inspectArchivedCliOriginalSourceRestorations,
  type ArchivedCliOriginalSourceRestorationInspection,
  inspectArchivedCliSourceReviews,
  inspectArchivedCliSourceReturns,
  inspectArchivedCliTitleReconciliations,
  type ArchivedCliSourceReviewInspection,
  type ArchivedCliSourceReturnInspection,
  type ArchivedCliTitleInspection,
} from "@legioncode/client-runtime/workflow-board";
import type { EnvironmentId, ProjectId } from "@legioncode/contracts";
import { T, Var } from "gt-react";
import { useState } from "react";

import { useAtomCommand } from "../../state/use-atom-command";
import { workflowBoard } from "../../state/workflowBoard";
import { Button } from "../ui/button";

type ArchivedTitlesView = ArchivedCliTitleInspection & {
  readonly sourceReviews: ArchivedCliSourceReviewInspection;
  readonly sourceReturns: ArchivedCliSourceReturnInspection;
  readonly originalRestorations: ArchivedCliOriginalSourceRestorationInspection;
};

export function WorkflowBoardArchivedCliTitles({
  environmentId,
  projectId,
}: {
  readonly environmentId: EnvironmentId;
  readonly projectId: ProjectId;
}) {
  const canRead = useAtomValue(workflowBoard.exportProductIntent.permissionAtom(environmentId));
  const exportIntent = useAtomCommand(workflowBoard.exportProductIntent, { reportFailure: false });
  const [pending, setPending] = useState(false);
  const [view, setView] = useState<ArchivedTitlesView | null | undefined>(undefined);

  async function inspect() {
    if (!canRead || pending) return;
    if (view !== undefined) {
      setView(undefined);
      return;
    }
    setPending(true);
    return runWithCleanup(
      async () => {
        const result = await exportIntent({ environmentId, input: { projectId } });
        if (result._tag === "Failure" || result.value === null) {
          setView(null);
          return;
        }
        const titles = inspectArchivedCliTitleReconciliations(result.value, projectId);
        const sourceReviews = inspectArchivedCliSourceReviews(result.value, projectId);
        const sourceReturns = inspectArchivedCliSourceReturns(result.value, projectId);
        const originalRestorations = inspectArchivedCliOriginalSourceRestorations(
          result.value,
          projectId,
        );
        setView(
          titles === null ||
            sourceReviews === null ||
            sourceReturns === null ||
            originalRestorations === null
            ? null
            : { ...titles, sourceReviews, sourceReturns, originalRestorations },
        );
      },
      () => {
        setPending(false);
      },
    );
  }

  if (!canRead) return null;
  return (
    <section className="grid gap-2">
      <div>
        <Button
          type="button"
          size="sm"
          variant="outline"
          disabled={pending}
          onClick={() => void inspect()}
        >
          {view === undefined ? (
            <T>Inspect archived CLI title changes</T>
          ) : (
            <T>Hide archived CLI title changes</T>
          )}
        </Button>
      </div>
      {view === null ? (
        <p role="status">
          <T>Archived evidence unavailable</T>
        </p>
      ) : null}
      {view ? (
        <div className="grid gap-2">
          <p>
            <T>Historical record only</T>
          </p>
          {view.receipts.length === 0 ? (
            <p>
              <T>No reconciled titles recorded.</T>
            </p>
          ) : (
            <ul className="grid gap-2">
              {view.receipts.map((row) => (
                <li
                  key={JSON.stringify([row.subject.projectId, row.subject.cardId, row.commandId])}
                  className="grid gap-1 rounded border p-2 text-xs"
                >
                  <p className="wrap-anywhere">
                    {row.subject.originalTitle} → {row.subject.proposedTitle}
                  </p>
                  <p className="wrap-anywhere">
                    {row.acceptedBy} · <time dateTime={row.acceptedAt}>{row.acceptedAt}</time>
                  </p>
                  <p className="font-mono wrap-anywhere">
                    {row.subject.projectId} · {row.subject.cardId} · {row.specDigest}
                  </p>
                </li>
              ))}
            </ul>
          )}
          {view.unavailableCount > 0 || view.omittedCount > 0 ? (
            <p>
              <T>Some archive records were omitted.</T>
            </p>
          ) : null}
          {view.sourceReviews.receipts.length > 0 || view.sourceReviews.unavailableCount > 0 ? (
            <section className="grid gap-2">
              <h4 className="font-medium">
                <T>Archived source reviews</T>
              </h4>
              <ul className="grid gap-2">
                {view.sourceReviews.receipts.map((row) => {
                  const { proof } = row.input.proposal;
                  const { subject } = proof.receipt;
                  return (
                    <li key={row.receiptDigest} className="grid gap-1 rounded border p-2 text-xs">
                      <p className="font-medium">
                        {row.input.decision === "accept" ? (
                          <T>Source revision accepted</T>
                        ) : (
                          <T>Source revision rejected</T>
                        )}
                      </p>
                      <p className="wrap-anywhere">
                        {subject.originalTitle} → {subject.proposedTitle}
                      </p>
                      <p className="wrap-anywhere">{row.input.reason}</p>
                      <p className="wrap-anywhere">
                        {row.reviewedBy} · <time dateTime={row.reviewedAt}>{row.reviewedAt}</time>
                      </p>
                      <p className="font-mono wrap-anywhere">
                        {subject.projectId} · {subject.cardId} · {proof.specDigest}
                      </p>
                      <p className="font-mono wrap-anywhere">
                        {proof.originalCapture.sourceDigest} → {proof.currentCapture.sourceDigest}
                      </p>
                    </li>
                  );
                })}
              </ul>
              {view.sourceReviews.unavailableCount > 0 ? (
                <p>
                  <T>
                    Unavailable source reviews <Var>{view.sourceReviews.unavailableCount}</Var>
                  </T>
                </p>
              ) : null}
              {view.sourceReviews.omittedCount > 0 && view.omittedCount === 0 ? (
                <p>
                  <T>Some archive records were omitted.</T>
                </p>
              ) : null}
            </section>
          ) : null}
          <ArchivedOriginalSourceRestorations inspection={view.originalRestorations} />
          {view.sourceReturns.receipts.length > 0 || view.sourceReturns.unavailableCount > 0 ? (
            <section className="grid gap-2">
              <h4 className="font-medium">
                <T>Archived source returns</T>
              </h4>
              <ul className="grid gap-2">
                {view.sourceReturns.receipts.map((row) => {
                  const { subject } = row.input;
                  return (
                    <li key={row.receiptDigest} className="grid gap-1 rounded border p-2 text-xs">
                      <p className="font-medium wrap-anywhere">{subject.nativeTitle}</p>
                      <p className="wrap-anywhere">{row.input.reason}</p>
                      <p className="wrap-anywhere">
                        {row.returnedBy} · <time dateTime={row.returnedAt}>{row.returnedAt}</time>
                      </p>
                      <p className="font-mono wrap-anywhere">
                        {subject.projectId} · {subject.cardId} · {row.specDigest}
                      </p>
                      <p className="font-mono wrap-anywhere">
                        {subject.expectedSourceEpoch.epochId} → {row.sourceRevision.epochId}
                      </p>
                    </li>
                  );
                })}
              </ul>
              {view.sourceReturns.unavailableCount > 0 ? (
                <p>
                  <T>
                    Unavailable source returns <Var>{view.sourceReturns.unavailableCount}</Var>
                  </T>
                </p>
              ) : null}
              {view.sourceReturns.omittedCount > 0 &&
              view.sourceReviews.omittedCount === 0 &&
              view.omittedCount === 0 ? (
                <p>
                  <T>Some archive records were omitted.</T>
                </p>
              ) : null}
            </section>
          ) : null}
        </div>
      ) : null}
    </section>
  );
}

export function ArchivedOriginalSourceRestorations({
  inspection,
}: {
  readonly inspection: ArchivedCliOriginalSourceRestorationInspection;
}) {
  if (
    inspection.receipts.length === 0 &&
    inspection.unavailableCount === 0 &&
    inspection.omittedCount === 0
  )
    return null;
  return (
    <section className="grid gap-2">
      <h4 className="font-medium">
        <T>Archived original source restorations</T>
      </h4>
      <p>
        <T>Historical record only</T>
      </p>
      <ul className="grid gap-2">
        {inspection.receipts.map((row) => (
          <li key={row.receiptDigest} className="grid gap-1 rounded border p-2 text-xs">
            <p className="font-medium wrap-anywhere">
              {row.input.subject.currentNativeTitle} → {row.input.subject.originalTitle}
            </p>
            <p className="wrap-anywhere">{row.input.reason}</p>
            <p className="wrap-anywhere">
              {row.restoredBy} · <time dateTime={row.restoredAt}>{row.restoredAt}</time>
            </p>
            <p className="font-mono wrap-anywhere">
              {row.input.subject.projectId} · {row.input.subject.cardId} ·{" "}
              {row.input.subject.expectedRevision} → {row.revision}
            </p>
            <p className="font-mono wrap-anywhere">
              {row.input.subject.expectedSourceEpoch.epochId} → {row.sourceRevision.epochId}
            </p>
            <p className="font-mono wrap-anywhere">
              {row.input.subject.originalSourceSpec.path} ·{" "}
              {row.input.subject.originalSourceSpec.digest}
            </p>
            <p className="font-mono wrap-anywhere">
              {row.input.commandId} · {row.specDigest} · {row.receiptDigest}
            </p>
          </li>
        ))}
      </ul>
      {inspection.unavailableCount > 0 ? (
        <p>
          <T>
            Unavailable original source restorations <Var>{inspection.unavailableCount}</Var>
          </T>
        </p>
      ) : null}
      {inspection.omittedCount > 0 ? (
        <p>
          <T>
            Omitted archive records <Var>{inspection.omittedCount}</Var>
          </T>
        </p>
      ) : null}
    </section>
  );
}
