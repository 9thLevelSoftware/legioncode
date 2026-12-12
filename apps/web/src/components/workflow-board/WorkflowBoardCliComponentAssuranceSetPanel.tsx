import { runWithCleanup } from "~/lib/runWithCleanup";
import { useAtomValue } from "@effect/atom-react";
import {
  currentAcceptanceMethodSelection,
  workflowBoardComponentAssuranceSources,
  workflowBoardErrorMessage,
} from "@legioncode/client-runtime/workflow-board";
import type {
  EnvironmentId,
  WorkflowBoardComponentAssuranceCardState,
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

type Source = Omit<WorkflowBoardComponentAssuranceSelection, "assetEntryId">;
const sameSource = (left: Source, right: Source) =>
  left.planKey === right.planKey &&
  left.methodKey === right.methodKey &&
  left.criterionId === right.criterionId &&
  left.methodId === right.methodId &&
  left.validatorId === right.validatorId;
const sourceKey = (source: Source) =>
  JSON.stringify([
    source.planKey,
    source.methodKey,
    source.criterionId,
    source.methodId,
    source.validatorId,
  ]);

function currentMemberSelection(
  card: WorkflowCardDetail,
  member: WorkflowBoardComponentAssuranceCardState,
) {
  const selected = currentAcceptanceMethodSelection(card, member.source.criterionId);
  const method = card.plan?.acceptanceMethodCatalog
    ?.find((entry) => entry.criterionId === member.source.criterionId)
    ?.methods.find((option) => option.id === member.source.methodId);
  if (
    selected?.methodId !== member.source.methodId ||
    method?.kind !== "assurance" ||
    method.assurance.predicate.bindingDigest !== member.bindingDigest ||
    method.assurance.predicate.validatorId !== member.source.validatorId ||
    method.assurance.predicate.assetEntryId !== member.source.assetEntryId
  )
    return undefined;
  return selected;
}

function MemberReceipt({
  card,
  member,
  receipt,
}: {
  readonly card: WorkflowCardDetail;
  readonly member: WorkflowBoardComponentAssuranceCardState;
  readonly receipt: WorkflowBoardComponentAssuranceReceiptView;
}) {
  const selection = currentMemberSelection(card, member);
  const historical =
    receipt.subject.bindingDigest !== member.bindingDigest ||
    receipt.subject.methodEpoch !== selection?.selectionId ||
    receipt.subject.planApprovalId !== selection?.planApprovalId;
  return (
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
  );
}

export function WorkflowBoardCliComponentAssuranceSetPanel({
  card,
  environmentId,
  onActionError,
}: {
  readonly card: WorkflowCardDetail;
  readonly environmentId: EnvironmentId;
  readonly onActionError: (message: string | null) => void;
}) {
  const gt = useGT();
  const messages = useMessages();
  const sources = workflowBoardComponentAssuranceSources(card);
  const [assets, setAssets] = useState<Readonly<Record<string, string>>>({});
  const [requested, setRequested] = useState<
    readonly WorkflowBoardComponentAssuranceSelection[] | null
  >(null);
  const [inspected, setInspected] = useState(false);
  const [pending, setPending] = useState(false);
  const [receipts, setReceipts] = useState<
    Readonly<Record<string, WorkflowBoardComponentAssuranceReceiptView>>
  >({});
  const inFlight = useRef(false);
  const canRead = useAtomValue(
    workflowBoard.cliComponentAssuranceSetReadPermissionAtom(environmentId),
  );
  const canBind = useAtomValue(
    workflowBoard.bindCliComponentAssuranceSet.permissionAtom(environmentId),
  );
  const canRun = useAtomValue(workflowBoard.runCliComponentAssurance.permissionAtom(environmentId));
  const currentQuery = useEnvironmentQuery(
    sources && inspected && canRead
      ? workflowBoard.cliComponentAssuranceSet({
          environmentId,
          input: { projectId: card.projectId, cardId: card.cardId },
        })
      : null,
  );
  const previewQuery = useEnvironmentQuery(
    sources && requested && canRead
      ? workflowBoard.previewCliComponentAssuranceSet({
          environmentId,
          input: { projectId: card.projectId, cardId: card.cardId, source: requested },
        })
      : null,
  );
  const bind = useAtomCommand(workflowBoard.bindCliComponentAssuranceSet, {
    label: "bind source component assurance set",
    reportFailure: false,
  });
  const run = useAtomCommand(workflowBoard.runCliComponentAssurance, {
    label: "run native component assurance",
    reportFailure: false,
  });
  const preview = previewQuery.data;
  const completeAssets =
    sources?.every((source) => (assets[sourceKey(source)] ?? "").trim() !== "") === true;
  const previewCurrent =
    !!sources &&
    !!requested &&
    previewQuery.isSuccess &&
    !previewQuery.isPending &&
    preview?.cardRevision === card.revision &&
    preview.members.length === sources.length &&
    requested.length === sources.length &&
    sources.every((source, index) => {
      const choice = requested[index];
      const member = preview.members[index];
      return (
        choice &&
        member &&
        sameSource(source, choice) &&
        choice.assetEntryId === (assets[sourceKey(source)] ?? "").trim() &&
        member.subject.sourceDigest === card.cliAdoptionReview?.sourceDigest &&
        member.subject.sourceMethodKey === source.methodKey &&
        member.subject.criterionId === source.criterionId &&
        member.subject.methodId === source.methodId &&
        member.subject.validatorId === source.validatorId &&
        member.subject.assetEntryId === choice.assetEntryId
      );
    });
  const saved = currentQuery.data;
  const completeSaved =
    !!sources &&
    currentQuery.isSuccess &&
    !currentQuery.isPending &&
    saved?.setDigest != null &&
    saved.members.length === sources.length &&
    saved.members.every(
      (member, index) => !!sources[index] && sameSource(member.source, sources[index]),
    );
  const bindSet = async () => {
    if (
      !canBind ||
      !previewCurrent ||
      !preview ||
      !requested ||
      card.stage !== "spec" ||
      inFlight.current
    )
      return;
    inFlight.current = true;
    setPending(true);
    onActionError(null);
    return runWithCleanup(
      async () => {
        const result = await bind({
          environmentId,
          input: {
            projectId: card.projectId,
            cardId: card.cardId,
            commandId: randomUUID(),
            expectedRevision: preview.cardRevision,
            expectedSetDigest: preview.setDigest,
            expectedBindingDigest: preview.bindingDigest,
            source: requested,
            subjects: preview.members.map((member) => member.subject),
          },
        });
        if (result._tag === "Failure")
          onActionError(
            workflowBoardErrorMessage(Cause.squash(result.cause), messages) ??
              gt("Could not bind the complete validator set."),
          );
        else setInspected(true);
        previewQuery.refresh();
        currentQuery.refresh();
      },
      () => {
        inFlight.current = false;
        setPending(false);
      },
    );
  };
  const runMember = async (member: WorkflowBoardComponentAssuranceCardState) => {
    if (
      !canRun ||
      !completeSaved ||
      !currentMemberSelection(card, member) ||
      (card.stage !== "execute" && card.stage !== "ship") ||
      inFlight.current
    )
      return;
    inFlight.current = true;
    setPending(true);
    onActionError(null);
    return runWithCleanup(
      async () => {
        const result = await run({
          environmentId,
          input: {
            projectId: card.projectId,
            cardId: card.cardId,
            source: member.source,
            commandId: randomUUID(),
            expectedRevision: card.revision,
            expectedBindingDigest: member.bindingDigest,
          },
        });
        if (result._tag === "Failure")
          onActionError(
            workflowBoardErrorMessage(Cause.squash(result.cause), messages) ??
              gt("Could not run the native validator."),
          );
        else setReceipts((current) => ({ ...current, [sourceKey(member.source)]: result.value }));
        currentQuery.refresh();
      },
      () => {
        inFlight.current = false;
        setPending(false);
      },
    );
  };
  if (!sources) return null;
  return (
    <section
      className="grid gap-3 rounded-lg border p-3"
      aria-label={gt("Source component assurance set")}
    >
      <h3 className="text-sm font-medium">
        <T>Source component assurance set</T>
      </h3>
      <p className="text-xs text-muted-foreground">
        <T>
          Assign a configured asset to every original validator, in source order. Binding the set
          does not approve the Spec or Plan.
        </T>
      </p>
      <div>
        <Button
          variant="outline"
          size="sm"
          disabled={!canRead || pending}
          onClick={() => {
            setInspected(true);
            currentQuery.refresh();
          }}
        >
          <T>Inspect assurance set</T>
        </Button>
      </div>
      {currentQuery.error || previewQuery.error ? (
        <p role="alert" className="text-xs text-destructive">
          {currentQuery.error ?? previewQuery.error}
        </p>
      ) : null}
      {inspected && saved?.setDigest == null && currentQuery.isSuccess ? (
        <p className="text-xs">
          <T>No assurance set is bound.</T>
        </p>
      ) : null}
      <ol className="grid gap-3">
        {sources.map((source, index) => {
          const key = sourceKey(source);
          const original = card.cliImport?.adoption?.assuranceSource?.records
            .find((record) => record.key === source.planKey)
            ?.validators.find((validator) => validator.id === source.validatorId);
          const member = completeSaved ? saved?.members[index] : undefined;
          const memberPreview = previewCurrent ? preview?.members[index] : undefined;
          const receipt = member ? (receipts[key] ?? member.latestReceipt) : null;
          return (
            <li key={key} className="grid gap-2 rounded border p-3 text-xs">
              <h4 className="break-all font-medium">
                {index + 1}. {source.criterionId} · {source.methodId} · {source.validatorId}
              </h4>
              {original ? (
                <details>
                  <summary>
                    <T>Original validator inputs and assertions</T>
                  </summary>
                  <ul>
                    {original.inputFiles?.map((file) => (
                      <li key={file} className="break-all">
                        {file}
                      </li>
                    ))}
                  </ul>
                  <pre className="mt-2 max-h-56 overflow-auto whitespace-pre-wrap break-all">
                    {JSON.stringify(original.configuration, null, 2)}
                  </pre>
                </details>
              ) : null}
              {card.stage === "spec" ? (
                <label className="grid gap-1">
                  <span>
                    {gt("Configured validator asset ID for {validatorId}", {
                      validatorId: source.validatorId,
                    })}
                  </span>
                  <Input
                    value={assets[key] ?? ""}
                    disabled={pending}
                    onChange={(event) =>
                      setAssets((current) => ({ ...current, [key]: event.target.value }))
                    }
                  />
                </label>
              ) : null}
              {memberPreview ? (
                <details className="break-all">
                  <summary>
                    <T>Validator identities</T>
                  </summary>
                  <p>
                    {memberPreview.subject.sourcePlanPath} ·{" "}
                    {memberPreview.subject.sourcePlanSha256}
                  </p>
                  <p>
                    {memberPreview.subject.sourceMethodKey} ·{" "}
                    {memberPreview.subject.sourceMethodSha256}
                  </p>
                  <p>
                    {memberPreview.subject.assetEntryId} · {memberPreview.subject.assetEntryDigest}
                  </p>
                  <p>{memberPreview.subject.assuranceManifestDigest}</p>
                  <p>
                    <T>
                      Historical source approvals:{" "}
                      <Var>{memberPreview.historicalApprovalCount}</Var>
                    </T>
                  </p>
                </details>
              ) : null}
              {member ? (
                <p className="break-all text-muted-foreground">
                  {member.source.assetEntryId} · {member.bindingDigest}
                </p>
              ) : null}
              {card.stage === "execute" || card.stage === "ship" ? (
                <div>
                  <Button
                    variant="outline"
                    size="sm"
                    disabled={
                      !canRun || pending || !member || !currentMemberSelection(card, member)
                    }
                    onClick={() => {
                      if (member) void runMember(member);
                    }}
                  >
                    {gt("Run trusted validator {methodId}", { methodId: source.methodId })}
                  </Button>
                </div>
              ) : null}
              {member && receipt ? (
                <MemberReceipt card={card} member={member} receipt={receipt} />
              ) : null}
            </li>
          );
        })}
      </ol>
      {card.stage === "spec" ? (
        <div className="flex flex-wrap gap-2">
          <Button
            variant="outline"
            size="sm"
            disabled={!canRead || pending || !completeAssets}
            onClick={() => {
              setRequested(
                sources.map((source) => ({
                  ...source,
                  assetEntryId: assets[sourceKey(source)]!.trim(),
                })),
              );
              previewQuery.refresh();
            }}
          >
            <T>Preview complete validator set</T>
          </Button>
          <Button
            variant="outline"
            size="sm"
            disabled={!canBind || pending || !previewCurrent}
            onClick={() => void bindSet()}
          >
            <T>Bind reviewed validator set</T>
          </Button>
        </div>
      ) : null}
      {preview && !previewCurrent ? (
        <p className="text-xs">
          <T>Validator set context changed. Preview every original member again before binding.</T>
        </p>
      ) : null}
      {completeSaved ? (
        <details className="break-all text-xs">
          <summary>
            <T>Validator set identity</T>
          </summary>
          <p>{saved?.setDigest}</p>
        </details>
      ) : null}
      <p className="text-xs text-muted-foreground">
        <T>
          Each validator requires its own current native method selection and independent receipt.
          One member's result never supplies another member's evidence.
        </T>
      </p>
    </section>
  );
}
