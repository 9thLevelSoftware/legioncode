import { runWithCleanup } from "../../lib/runWithCleanup";
import { useAtomValue } from "@effect/atom-react";
import {
  workflowBoardComponentAssuranceSource,
  workflowBoardErrorMessage,
} from "@legioncode/client-runtime/workflow-board";
import type {
  EnvironmentId,
  WorkflowBoardComponentAssuranceReceiptView,
  WorkflowCardDetail,
} from "@legioncode/contracts";
import * as Cause from "effect/Cause";
import { T, useGT, useMessages, Var } from "gt-react-native";
import { useRef, useState } from "react";
import { View } from "react-native";

import { AppText as Text, AppTextInput } from "../../components/ui/AppText";
import { Button } from "../../components/ui/Button";
import { ListSection } from "../../components/ui/ListSection";
import { Notice } from "../../components/ui/Notice";
import { uuidv4 } from "../../lib/uuid";
import { useEnvironmentQuery } from "../../state/query";
import { useAtomCommand } from "../../state/use-atom-command";
import { workflowBoard } from "../../state/workflowBoard";

export function WorkflowCardComponentAssurance({
  card,
  environmentId,
}: {
  readonly card: WorkflowCardDetail;
  readonly environmentId: EnvironmentId;
}) {
  const gt = useGT();
  const messages = useMessages();
  const canRead = useAtomValue(
    workflowBoard.cliComponentAssuranceReadPermissionAtom(environmentId),
  );
  const canBind = useAtomValue(
    workflowBoard.bindCliComponentAssurance.permissionAtom(environmentId),
  );
  const canRun = useAtomValue(workflowBoard.runCliComponentAssurance.permissionAtom(environmentId));
  const bind = useAtomCommand(workflowBoard.bindCliComponentAssurance, {
    label: "workflow board bind component assurance",
    reportFailure: false,
  });
  const run = useAtomCommand(workflowBoard.runCliComponentAssurance, {
    label: "workflow board run component assurance",
    reportFailure: false,
  });
  const [assetId, setAssetId] = useState("");
  const [previewAsset, setPreviewAsset] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const inFlight = useRef(false);
  const attempts = useRef<{ key: string; id: string } | null>(null);
  const bound = card.cliAdoptionReview?.componentAssurance;
  const source = workflowBoardComponentAssuranceSource(card);
  const requestBase = { cardId: card.cardId, projectId: card.projectId };
  const query = useEnvironmentQuery(
    source && previewAsset && canRead && card.stage === "spec"
      ? workflowBoard.cliComponentAssurance({
          environmentId,
          input: { ...requestBase, source: { ...source, assetEntryId: previewAsset } },
        })
      : null,
  );
  const preview = query.data;
  const eligible =
    preview &&
    query.isSuccess &&
    preview.cardRevision === card.revision &&
    preview.subject.sourceDigest === card.cliAdoptionReview?.sourceDigest &&
    preview.subject.assetEntryId === previewAsset &&
    assetId.trim() === previewAsset &&
    !pending;
  const selection = card.acceptanceMethodSelections?.find(
    (item) =>
      item.criterionId === bound?.source.criterionId && item.methodId === bound.source.methodId,
  );
  const canCollect =
    canRun &&
    bound &&
    selection &&
    bound.latestReceipt?.phase !== "claimed" &&
    card.status === "active" &&
    (card.stage === "execute" || card.stage === "ship");

  async function perform(key: string, act: (commandId: string) => Promise<string | null>) {
    if (inFlight.current) return;
    inFlight.current = true;
    setPending(true);
    setError(null);
    const id = attempts.current?.key === key ? attempts.current.id : uuidv4();
    attempts.current = { key, id };
    return runWithCleanup(
      async () => {
        const failure = await act(id);
        if (failure) setError(failure);
        else {
          attempts.current = null;
          query.refresh();
        }
      },
      () => {
        inFlight.current = false;
        setPending(false);
      },
    );
  }

  if ((!source && !bound) || !canRead) return null;
  return (
    <ListSection title={gt("Component assurance")}>
      <View className="gap-2 p-4">
        {bound ? (
          <Text textRole="footnote" selectable>
            <T>
              Bound validator <Var>{bound.source.validatorId}</Var> ·{" "}
              <Var>{bound.source.assetEntryId}</Var>
            </T>
          </Text>
        ) : null}
        {source && card.stage === "spec" && canBind ? (
          <>
            <AppTextInput
              accessibilityLabel={gt("Trusted asset ID")}
              placeholder={gt("Trusted asset ID")}
              autoCapitalize="none"
              autoCorrect={false}
              value={assetId}
              onChangeText={setAssetId}
              editable={!pending}
            />
            <Button
              label={gt("Inspect validator binding")}
              size="compact"
              tone="secondary"
              disabled={!assetId.trim() || pending}
              onPress={() => {
                const key = assetId.trim();
                setError(null);
                if (previewAsset === key) query.refresh();
                else setPreviewAsset(key);
              }}
            />
            {eligible && previewAsset ? (
              <>
                <Text textRole="footnote" selectable>
                  <T>
                    Criterion <Var>{preview.subject.criterionId}</Var> ·{" "}
                    <Var>{preview.subject.sourcePlanPath}</Var>
                  </T>
                </Text>
                <Button
                  label={gt("Bind trusted validator")}
                  size="compact"
                  tone="secondary"
                  onPress={() =>
                    void perform(
                      JSON.stringify([
                        preview.cardRevision,
                        preview.bindingDigest,
                        preview.subject,
                      ]),
                      async (commandId) => {
                        const exit = await bind({
                          environmentId,
                          input: {
                            ...requestBase,
                            source: { ...source, assetEntryId: previewAsset },
                            commandId,
                            expectedRevision: preview.cardRevision,
                            expectedBindingDigest: preview.bindingDigest,
                            subject: preview.subject,
                          },
                        });
                        return exit._tag === "Failure"
                          ? (workflowBoardErrorMessage(Cause.squash(exit.cause), messages) ??
                              gt("Could not bind the trusted validator."))
                          : null;
                      },
                    )
                  }
                />
              </>
            ) : null}
          </>
        ) : null}
        {bound?.latestReceipt ? (
          <AssuranceReceipt receipt={bound.latestReceipt} currentEpoch={selection?.selectionId} />
        ) : null}
        {canCollect ? (
          <Button
            label={gt("Run trusted validator")}
            size="compact"
            tone="secondary"
            disabled={pending}
            onPress={() =>
              void perform(
                JSON.stringify([card.revision, bound.bindingDigest, selection.selectionId]),
                async (commandId) => {
                  const exit = await run({
                    environmentId,
                    input: {
                      ...requestBase,
                      source: bound.source,
                      commandId,
                      expectedRevision: card.revision,
                      expectedBindingDigest: bound.bindingDigest,
                    },
                  });
                  return exit._tag === "Failure"
                    ? (workflowBoardErrorMessage(Cause.squash(exit.cause), messages) ??
                        gt("Could not run the trusted validator."))
                    : null;
                },
              )
            }
          />
        ) : null}
        {error || query.error ? (
          <Notice tone="danger" message={error ?? query.error ?? ""} />
        ) : null}
      </View>
    </ListSection>
  );
}

export function AssuranceReceipt({
  receipt,
  currentEpoch,
}: {
  readonly receipt: WorkflowBoardComponentAssuranceReceiptView;
  readonly currentEpoch: string | undefined;
}) {
  return (
    <View className="gap-1">
      {receipt.subject.methodEpoch !== currentEpoch ? (
        <Text textRole="footnote">
          <T>Result from an earlier method selection</T>
        </Text>
      ) : null}
      <Text textRole="footnote">
        {receipt.phase === "claimed" ? (
          <T>Native validator has not settled</T>
        ) : receipt.outcome?.result === "passed" ? (
          <T>Native validator passed</T>
        ) : receipt.outcome?.result === "failed" ? (
          <T>Native validator failed</T>
        ) : (
          <T>Native validator unavailable</T>
        )}
      </Text>
      {receipt.outcome?.result === "unavailable" ? (
        <Text textRole="footnote">{receipt.outcome.note}</Text>
      ) : null}
      <Text textRole="footnote" selectable>
        <T>
          Validation receipt <Var>{receipt.claimId}</Var>
        </T>
      </Text>
    </View>
  );
}
