import { runWithCleanup } from "~/lib/runWithCleanup";
import { useAtomValue } from "@effect/atom-react";
import {
  currentAcceptanceMethodSelection,
  workflowBoardComponentAssuranceSource,
  workflowBoardErrorMessage,
} from "@legioncode/client-runtime/workflow-board";
import type {
  EnvironmentId,
  WorkflowBoardComponentAssuranceReceiptView,
  WorkflowBoardComponentAssuranceSelection,
  WorkflowCardDetail,
} from "@legioncode/contracts";
import * as Cause from "effect/Cause";
import { T, useGT, useMessages, Var } from "gt-react";
import { useRef, useState } from "react";

import { randomUUID } from "../../lib/utils";
import { useEnvironmentQuery } from "../../state/query";
import { useAtomCommand } from "../../state/use-atom-command";
import { workflowBoard } from "../../state/workflowBoard";
import { Button } from "../ui/button";
import { Input } from "../ui/input";

export function WorkflowBoardCliComponentAssurancePanel(props: {
  readonly card: WorkflowCardDetail;
  readonly environmentId: EnvironmentId;
  readonly onActionError: (message: string | null) => void;
}) {
  const { card, environmentId } = props;
  const gt = useGT();
  const messages = useMessages();
  const saved = card.cliAdoptionReview?.componentAssurance;
  const source = workflowBoardComponentAssuranceSource(card);
  const originalValidator = card.cliImport?.adoption?.assuranceSource?.records.find(
    (row) => row.kind === "plan",
  )?.validators[0];
  const [assetEntryId, setAssetEntryId] = useState(saved?.source.assetEntryId ?? "");
  const [requested, setRequested] = useState<WorkflowBoardComponentAssuranceSelection | null>(null);
  const [pending, setPending] = useState(false);
  const [recorded, setRecorded] = useState<WorkflowBoardComponentAssuranceReceiptView | null>(null);
  const inFlight = useRef(false);
  const canRead = useAtomValue(
    workflowBoard.cliComponentAssuranceReadPermissionAtom(environmentId),
  );
  const canBind = useAtomValue(
    workflowBoard.bindCliComponentAssurance.permissionAtom(environmentId),
  );
  const canRun = useAtomValue(workflowBoard.runCliComponentAssurance.permissionAtom(environmentId));
  const previewQuery = useEnvironmentQuery(
    requested && canRead
      ? workflowBoard.cliComponentAssurance({
          environmentId,
          input: { projectId: card.projectId, cardId: card.cardId, source: requested },
        })
      : null,
  );
  const bind = useAtomCommand(workflowBoard.bindCliComponentAssurance, {
    label: "bind source component assurance",
    reportFailure: false,
  });
  const run = useAtomCommand(workflowBoard.runCliComponentAssurance, {
    label: "run native component assurance",
    reportFailure: false,
  });
  const preview = previewQuery.data;
  const current =
    previewQuery.isSuccess &&
    !previewQuery.isPending &&
    preview?.cardRevision === card.revision &&
    preview.subject.sourceDigest === card.cliAdoptionReview?.sourceDigest &&
    requested?.assetEntryId === assetEntryId.trim();
  const bound = current && preview.acceptanceMethodCatalog != null;
  const selection = source ? currentAcceptanceMethodSelection(card, source.criterionId) : undefined;
  const selected = bound && selection?.methodId === source?.methodId;
  const receipt = recorded ?? preview?.latestReceipt ?? saved?.latestReceipt;
  const historical =
    receipt !== undefined &&
    receipt !== null &&
    (receipt.subject.bindingDigest !== (preview?.bindingDigest ?? saved?.bindingDigest) ||
      receipt.subject.methodEpoch !== selection?.selectionId ||
      receipt.subject.planApprovalId !== selection?.planApprovalId);
  const error = previewQuery.error;

  const execute = async (action: "bind" | "run") => {
    if (
      !requested ||
      !preview ||
      !current ||
      inFlight.current ||
      (action === "bind"
        ? !canBind || card.stage !== "spec" || bound
        : !canRun || !selected || !preview.bindingDigest)
    )
      return;
    inFlight.current = true;
    setPending(true);
    props.onActionError(null);
    return runWithCleanup(
      async () => {
        const common = {
          projectId: card.projectId,
          cardId: card.cardId,
          source: requested,
          commandId: randomUUID(),
          expectedRevision: preview.cardRevision,
        };
        if (action === "bind") {
          const result = await bind({
            environmentId,
            input: {
              ...common,
              expectedBindingDigest: preview.bindingDigest,
              subject: preview.subject,
            },
          });
          if (result._tag === "Failure")
            props.onActionError(
              workflowBoardErrorMessage(Cause.squash(result.cause), messages) ??
                gt("Could not bind the source validator."),
            );
        } else if (preview.bindingDigest) {
          const result = await run({
            environmentId,
            input: { ...common, expectedBindingDigest: preview.bindingDigest },
          });
          if (result._tag === "Failure")
            props.onActionError(
              workflowBoardErrorMessage(Cause.squash(result.cause), messages) ??
                gt("Could not run the native validator."),
            );
          else setRecorded(result.value);
        }
        previewQuery.refresh();
      },
      () => {
        inFlight.current = false;
        setPending(false);
      },
    );
  };
  if (!source && !saved) return null;

  return (
    <section
      className="grid gap-3 rounded-lg border p-3"
      aria-label={gt("Source component assurance")}
    >
      <h3 className="text-sm font-medium">
        <T>Source component assurance</T>
      </h3>
      <p className="text-xs text-muted-foreground">
        <T>
          Review the pinned validator and its original file scope. Source approvals remain
          historical; native approval and method selection are separate.
        </T>
      </p>
      <p className="break-all text-xs">
        {source?.criterionId ?? saved?.source.criterionId} ·{" "}
        {source?.methodId ?? saved?.source.methodId} ·{" "}
        {source?.validatorId ?? saved?.source.validatorId}
      </p>
      {originalValidator ? (
        <details className="text-xs">
          <summary>
            <T>Original validator inputs and assertions</T>
          </summary>
          <ul className="mt-2 grid gap-1">
            {originalValidator.inputFiles?.map((path) => (
              <li key={path} className="break-all">
                {path}
              </li>
            ))}
          </ul>
          <pre className="mt-2 max-h-56 overflow-auto whitespace-pre-wrap break-all">
            {JSON.stringify(originalValidator.configuration, null, 2)}
          </pre>
        </details>
      ) : null}
      <label className="grid gap-1 text-xs">
        <span>
          <T>Configured validator asset ID</T>
        </span>
        <Input
          value={assetEntryId}
          onChange={(event) => setAssetEntryId(event.target.value)}
          disabled={pending}
        />
      </label>
      <div className="flex flex-wrap gap-2">
        <Button
          variant="outline"
          size="sm"
          disabled={!canRead || pending || !source || !assetEntryId.trim()}
          onClick={() => {
            if (!source || !assetEntryId.trim()) return;
            setRecorded(null);
            setRequested({ ...source, assetEntryId: assetEntryId.trim() });
            previewQuery.refresh();
          }}
        >
          <T>Preview source validator</T>
        </Button>
        {current && !bound && card.stage === "spec" ? (
          <Button
            variant="outline"
            size="sm"
            disabled={!canBind || pending}
            onClick={() => void execute("bind")}
          >
            <T>Bind reviewed validator</T>
          </Button>
        ) : null}
        {card.stage === "execute" || card.stage === "ship" ? (
          <Button
            variant="outline"
            size="sm"
            disabled={!canRun || pending || !selected}
            onClick={() => void execute("run")}
          >
            <T>Run native validator</T>
          </Button>
        ) : null}
      </div>
      {previewQuery.isPending ? (
        <p className="text-xs">
          <T>Reading validator source…</T>
        </p>
      ) : null}
      {error ? (
        <p role="alert" className="text-xs text-destructive">
          {error}
        </p>
      ) : null}
      {preview && current ? (
        <>
          <p className="text-xs">
            {bound ? (
              <T>
                Exact validator binding recorded. Load the mapped Plan fields before native Plan
                approval.
              </T>
            ) : (
              <T>Review complete. Binding this validator does not approve the Spec or Plan.</T>
            )}
          </p>
          <p className="text-xs text-muted-foreground">
            <T>
              Historical source approvals: <Var>{preview.historicalApprovalCount}</Var>
            </T>
          </p>
          <details className="break-all text-xs">
            <summary>
              <T>Validator identities</T>
            </summary>
            <dl className="mt-2 grid gap-1">
              <dt>
                <T>Original source Plan</T>
              </dt>
              <dd>{preview.subject.sourcePlanPath}</dd>
              <dd>{preview.subject.sourcePlanSha256}</dd>
              <dt>
                <T>Validator asset</T>
              </dt>
              <dd>{preview.subject.assetEntryId}</dd>
              <dd>{preview.subject.assetEntryDigest}</dd>
              <dt>
                <T>Source manifest</T>
              </dt>
              <dd>{preview.subject.assuranceManifestDigest}</dd>
            </dl>
          </details>
        </>
      ) : null}
      {receipt ? (
        <div className="grid gap-1 text-xs">
          {historical ? (
            <p>
              <T>Historical validator receipt. The current binding or method selection differs.</T>
            </p>
          ) : null}
          <p>
            {receipt.outcome?.result === "passed" ? (
              <T>Native validator passed</T>
            ) : receipt.outcome?.result === "failed" ? (
              <T>Native validator failed</T>
            ) : receipt.outcome?.result === "unavailable" ? (
              <T>Native validator unavailable</T>
            ) : (
              <T>Native validator has not settled</T>
            )}
          </p>
          {receipt.outcome?.note ? (
            <p className="whitespace-pre-wrap wrap-anywhere">{receipt.outcome.note}</p>
          ) : null}
          <p className="break-all text-muted-foreground">{receipt.receiptDigest}</p>
        </div>
      ) : null}
    </section>
  );
}
