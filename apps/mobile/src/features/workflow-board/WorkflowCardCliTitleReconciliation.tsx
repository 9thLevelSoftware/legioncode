import { runWithCleanup } from "../../lib/runWithCleanup";
import { WorkflowCardCliTitleSourceReview } from "./WorkflowCardCliTitleSourceReview";
import { useAtomValue } from "@effect/atom-react";
import { workflowBoardErrorMessage } from "@legioncode/client-runtime/workflow-board";
import { CommandId, type EnvironmentId, type WorkflowCardDetail } from "@legioncode/contracts";
import * as Cause from "effect/Cause";
import { T, useGT, useMessages } from "gt-react-native";
import { useRef, useState } from "react";
import { View } from "react-native";

import { AppText as Text } from "../../components/ui/AppText";
import { Button } from "../../components/ui/Button";
import { ListSection } from "../../components/ui/ListSection";
import { Notice } from "../../components/ui/Notice";
import { uuidv4 } from "../../lib/uuid";
import { useEnvironmentQuery } from "../../state/query";
import { useAtomCommand } from "../../state/use-atom-command";
import { workflowBoard } from "../../state/workflowBoard";

type Props = {
  readonly available: boolean;
  readonly sourceReviewAvailable?: boolean;
  readonly sourceReturnAvailable?: boolean;
  readonly card: WorkflowCardDetail;
  readonly environmentId: EnvironmentId;
};

export function WorkflowCardCliTitleReconciliation(props: Props) {
  if (
    !props.available ||
    props.card.cliImport?.owner !== "legioncode" ||
    props.card.cliImport.adoption?.schemaVersion !== "legioncode-cli-adoption/v1" ||
    props.card.cliImport.adoption.preparationSource.policyVersion !== 2
  )
    return null;
  return (
    <TitleInspection
      key={JSON.stringify([
        props.environmentId,
        props.card.projectId,
        props.card.cardId,
        props.card.revision,
      ])}
      {...props}
    />
  );
}

function TitleInspection({
  card,
  environmentId,
  sourceReviewAvailable,
  sourceReturnAvailable,
}: Props) {
  const gt = useGT();
  const messages = useMessages();
  const canRead = useAtomValue(workflowBoard.readPermissionAtom(environmentId));
  const canAccept = useAtomValue(
    workflowBoard.acceptCliTitleReconciliation.permissionAtom(environmentId),
  );
  const accept = useAtomCommand(workflowBoard.acceptCliTitleReconciliation, {
    label: "workflow board accept CLI title reconciliation",
    reportFailure: false,
  });
  const [compare, setCompare] = useState(false);
  const [historyOpened, setHistoryOpened] = useState(false);
  const [pending, setPending] = useState(false);
  const [accepted, setAccepted] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const attempt = useRef<{ digest: string; commandId: CommandId } | null>(null);
  const inFlight = useRef(false);
  const scope = { environmentId, input: { projectId: card.projectId, cardId: card.cardId } };
  const preview = useEnvironmentQuery(
    compare && canRead && !accepted ? workflowBoard.previewCliTitleReconciliation(scope) : null,
  );
  const history = useEnvironmentQuery(
    historyOpened && canRead ? workflowBoard.cliTitleReconciliationHistory(scope) : null,
  );
  const subject = preview.data;
  const current =
    subject !== null &&
    subject.projectId === card.projectId &&
    subject.cardId === card.cardId &&
    subject.expectedRevision === card.revision &&
    subject.expectedSpecDigest === card.spec.specDigest &&
    subject.currentNativeTitle === card.title &&
    subject.importedSourceDigest === card.cliImport?.sourceDigest;
  const ready = current && preview.successResult !== null && !preview.isPending && !preview.error;
  const receipts = canRead
    ? (history.data?.receipts.filter(
        (row) => row.subject.projectId === card.projectId && row.subject.cardId === card.cardId,
      ) ?? [])
    : [];

  async function acceptTitle() {
    if (!subject || !ready || !canRead || !canAccept || inFlight.current || accepted) return;
    inFlight.current = true;
    setPending(true);
    setError(null);
    if (attempt.current?.digest !== subject.subjectDigest)
      attempt.current = { digest: subject.subjectDigest, commandId: CommandId.make(uuidv4()) };
    const currentAttempt = attempt.current;
    return runWithCleanup(
      async () => {
        const result = await accept({
          environmentId,
          input: {
            commandId: currentAttempt.commandId,
            subject,
          },
        });
        if (result._tag === "Success") {
          setAccepted(true);
          if (historyOpened) history.refresh();
        } else
          setError(
            workflowBoardErrorMessage(Cause.squash(result.cause), messages) ??
              gt("Could not accept the CLI title."),
          );
      },
      () => {
        inFlight.current = false;
        setPending(false);
      },
    );
  }

  return (
    <ListSection title={gt("Reconcile CLI title")}>
      <View className="gap-3 p-4">
        {!canRead ? (
          <Text textRole="caption">
            <T>You do not have permission to inspect the workflow board.</T>
          </Text>
        ) : (
          <>
            {!accepted ? (
              <Button
                size="compact"
                tone="secondary"
                label={gt("Compare source title")}
                disabled={pending || preview.isPending}
                onPress={() => {
                  setError(null);
                  if (compare) preview.refresh();
                  else setCompare(true);
                }}
              />
            ) : null}
            {preview.error ? <Notice tone="danger" message={preview.error} /> : null}
            {current && !accepted ? (
              <View className="gap-2">
                <TitleField label={gt("Last imported title")} value={subject.originalTitle} />
                <TitleField label={gt("Current native title")} value={subject.currentNativeTitle} />
                <TitleField label={gt("Current CLI title")} value={subject.proposedTitle} />
                <TitleField
                  label={gt("Current card revision")}
                  value={String(subject.expectedRevision)}
                />
                <TitleField label={gt("Spec digest")} value={subject.expectedSpecDigest} />
                <TitleField
                  label={gt("Source")}
                  value={`${subject.sourceSpecPath} · ${subject.sourceSpecDigest}`}
                />
                <TitleField label={gt("Source digest")} value={subject.currentSourceDigest} />
                <TitleField label={gt("Subject digest")} value={subject.subjectDigest} />
                <Text textRole="caption">
                  <T>The accepted title requires a new Spec review.</T>
                </Text>
                {canAccept ? (
                  <Button
                    size="compact"
                    label={gt("Accept CLI title")}
                    disabled={pending || !ready}
                    onPress={() => void acceptTitle()}
                  />
                ) : null}
              </View>
            ) : null}
            {accepted ? (
              <Text textRole="caption">
                <T>The accepted title requires a new Spec review.</T>
              </Text>
            ) : null}
            {error ? <Notice tone="danger" message={error} /> : null}
            <Button
              size="compact"
              tone="secondary"
              label={gt("CLI title reconciliation history")}
              disabled={history.isPending}
              onPress={() => {
                if (historyOpened) history.refresh();
                else setHistoryOpened(true);
              }}
            />
            {history.error ? <Notice tone="danger" message={history.error} /> : null}
            {historyOpened && history.isSuccess && receipts.length === 0 ? (
              <Text textRole="caption">
                <T>No reconciled titles recorded.</T>
              </Text>
            ) : null}
            {receipts.map((row) => (
              <View key={row.commandId} className="gap-1">
                <Text selectable>
                  {row.subject.currentNativeTitle} → {row.subject.proposedTitle}
                </Text>
                <Text textRole="footnote" selectable>
                  {row.acceptedBy} · {row.acceptedAt}
                </Text>
                <TitleField label={gt("Current card revision")} value={String(row.revision)} />
                <TitleField label={gt("Spec digest")} value={row.specDigest} />
                <TitleField label={gt("Command ID")} value={row.commandId} />
                <TitleField label={gt("Subject digest")} value={row.subject.subjectDigest} />
                <TitleField label={gt("Source digest")} value={row.subject.currentSourceDigest} />
                <TitleField
                  label={gt("Source")}
                  value={`${row.subject.sourceSpecPath} · ${row.subject.sourceSpecDigest}`}
                />
              </View>
            ))}
            {historyOpened && history.data?.truncated ? (
              <Text textRole="caption">
                <T>Showing the most recent reconciled titles.</T>
              </Text>
            ) : null}
          </>
        )}
      </View>
      <WorkflowCardCliTitleSourceReview
        available={sourceReviewAvailable ?? false}
        sourceReturnAvailable={sourceReturnAvailable ?? false}
        card={card}
        environmentId={environmentId}
      />
    </ListSection>
  );
}

function TitleField(props: { readonly label: string; readonly value: string }) {
  return (
    <View>
      <Text textRole="caption">{props.label}</Text>
      <Text selectable>{props.value}</Text>
    </View>
  );
}
