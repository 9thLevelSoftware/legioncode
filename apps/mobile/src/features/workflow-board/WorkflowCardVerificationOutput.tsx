import { runWithCleanup } from "../../lib/runWithCleanup";
import { useAtomValue } from "@effect/atom-react";
import {
  isCurrentCliVerificationOutputPreview,
  workflowBoardCliVerificationOutputChecks,
  workflowBoardErrorMessage,
} from "@legioncode/client-runtime/workflow-board";
import {
  CommandId,
  type EnvironmentId,
  type ProjectId,
  type WorkflowCardDetail,
  type WorkflowBoardCliVerificationOutputPreview as Preview,
  type WorkflowBoardRunCliVerificationOutputInput as RunInput,
  type WorkflowBoardVerificationOutputReceipt as Receipt,
} from "@legioncode/contracts";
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
  readonly environmentId: EnvironmentId;
  readonly projectId: ProjectId;
  readonly card: WorkflowCardDetail;
};
type Attempt = { readonly key: string; readonly input: RunInput };
type Candidate = ReturnType<typeof workflowBoardCliVerificationOutputChecks>[number];
export function WorkflowCardVerificationOutput(props: Props) {
  if (
    !props.available ||
    props.card.projectId !== props.projectId ||
    props.card.cliImport?.owner !== "legioncode" ||
    props.card.cliImport.adoption?.schemaVersion !== "legioncode-cli-adoption/v1"
  )
    return null;
  return (
    <OutputInspection
      key={JSON.stringify([props.environmentId, props.projectId, props.card.cardId])}
      {...props}
    />
  );
}
function OutputInspection(props: Props) {
  const gt = useGT();
  const messages = useMessages();
  const canRead = useAtomValue(workflowBoard.readPermissionAtom(props.environmentId));
  const canRun = useAtomValue(
    workflowBoard.runCliVerificationOutput.permissionAtom(props.environmentId),
  );
  const run = useAtomCommand(workflowBoard.runCliVerificationOutput, {
    label: "workflow board run verification output",
    reportFailure: false,
  });
  const [selected, setSelected] = useState<string | null>(null);
  const [historyOpened, setHistoryOpened] = useState(false);
  const [pending, setPending] = useState(false);
  const [attempt, setAttempt] = useState<Attempt | null>(null);
  const attemptRef = useRef<Attempt | null>(null);
  const inFlight = useRef(false);
  const [lastReceipt, setLastReceipt] = useState<Receipt | null>(null);
  const [error, setError] = useState<string | null>(null);
  const candidates = workflowBoardCliVerificationOutputChecks(props.card);
  const chosen = candidates.find(({ check }) => check.id === selected);
  const history = useEnvironmentQuery(
    historyOpened && canRead
      ? workflowBoard.cliVerificationOutputHistory({
          environmentId: props.environmentId,
          input: { projectId: props.projectId, cardId: props.card.cardId },
        })
      : null,
  );
  const receipts = (history.data?.receipts ?? []).filter(
    (row) =>
      row.input.source.projectId === props.projectId &&
      row.input.source.cardId === props.card.cardId,
  );
  const confirmed =
    attempt !== null &&
    receipts.some(
      (row) =>
        row.input.commandId === attempt.input.commandId &&
        row.input.source.checkId === attempt.input.checkId &&
        row.input.source.cardRevision === attempt.input.expectedRevision,
    );
  const context = JSON.stringify([
    props.card.revision,
    props.card.status,
    props.card.stage,
    props.card.spec.specDigest,
    props.card.plan?.planDigest,
    props.card.planApprovalStatus,
    props.card.planApproval?.id,
    props.card.cliImport?.adoption?.sourceDigest,
    chosen,
    canRead,
    canRun,
  ]);
  async function observe(preview: Preview) {
    if (
      !canRead ||
      !canRun ||
      inFlight.current ||
      !chosen ||
      !isCurrentCliVerificationOutputPreview(props.card, chosen.check.id, preview)
    )
      return;
    const key = JSON.stringify([
      preview.sourceSubjectDigest,
      preview.source.cardRevision,
      preview.source.checkId,
    ]);
    const prior = attemptRef.current;
    if (prior && !confirmed && prior.key !== key) return;
    const input =
      prior && !confirmed
        ? prior.input
        : {
            projectId: props.projectId,
            cardId: props.card.cardId,
            checkId: chosen.check.id,
            commandId: CommandId.make(uuidv4()),
            expectedRevision: props.card.revision,
            expectedSourceSubjectDigest: preview.sourceSubjectDigest,
          };
    inFlight.current = true;
    setPending(true);
    setError(null);
    const active = { key, input };
    attemptRef.current = active;
    setAttempt(active);
    return runWithCleanup(
      async () => {
        const result = await run({ environmentId: props.environmentId, input });
        if (result._tag === "Failure")
          setError(
            workflowBoardErrorMessage(Cause.squash(result.cause), messages) ??
              gt(
                "Outcome pending confirmation. Inspect observations and retry with the same request identity.",
              ),
          );
        else {
          if (
            result.value.input.source.projectId === props.projectId &&
            result.value.input.source.cardId === props.card.cardId
          )
            setLastReceipt(result.value);
          attemptRef.current = null;
          setAttempt(null);
          if (historyOpened) history.refresh();
        }
      },
      () => {
        inFlight.current = false;
        setPending(false);
      },
    );
  }
  return (
    <ListSection title={gt("Adopted verification output")}>
      <View className="gap-3 p-4">
        <Text textRole="footnote">
          <T>Passing Checks are recorded separately.</T>
        </Text>
        <Text textRole="caption">
          <T>Only file metadata is shown.</T>
        </Text>
        {canRead ? (
          <>
            {candidates.length === 0 ? (
              <Text textRole="footnote">
                <T>No task-owned Check with one declared output is available.</T>
              </Text>
            ) : (
              candidates.map(({ check, outputPath }) => (
                <View key={check.id} className="gap-1">
                  <Button
                    label={gt("Select Check {checkId}", { checkId: check.id })}
                    tone={selected === check.id ? "primary" : "secondary"}
                    size="compact"
                    disabled={pending}
                    onPress={() => setSelected(check.id)}
                  />
                  <Text textRole="caption" selectable>
                    {check.ownerTaskId} · {outputPath}
                  </Text>
                </View>
              ))
            )}
            {chosen ? (
              <OutputPreview
                key={context}
                {...props}
                candidate={chosen}
                canRun={canRun}
                pending={pending}
                attempt={attempt}
                confirmed={confirmed}
                onRun={observe}
              />
            ) : null}
            <Button
              label={
                historyOpened
                  ? gt("Refresh output observations")
                  : gt("Recorded output observations")
              }
              tone="secondary"
              size="compact"
              disabled={history.isPending}
              onPress={() => {
                if (historyOpened) history.refresh();
                else setHistoryOpened(true);
              }}
            />
            {historyOpened ? (
              <View className="gap-2">
                <Text textRole="label">
                  <T>Recorded output observations</T>
                </Text>
                {history.error ? (
                  <Notice tone="danger" message={history.error} />
                ) : history.isSuccess && receipts.length === 0 ? (
                  <Text textRole="footnote">
                    <T>No output observations recorded.</T>
                  </Text>
                ) : null}
                {receipts.map((receipt) => (
                  <OutputReceipt key={receipt.receiptDigest} receipt={receipt} />
                ))}
                {history.data?.truncated ? (
                  <Text textRole="caption">
                    <T>Earlier observations are not shown.</T>
                  </Text>
                ) : null}
              </View>
            ) : null}
            {lastReceipt &&
            !receipts.some((receipt) => receipt.receiptDigest === lastReceipt.receiptDigest) ? (
              <OutputReceipt receipt={lastReceipt} />
            ) : null}
            {attempt ? (
              <Text textRole="footnote">
                <T>
                  Outcome pending confirmation. Inspect observations and retry with the same request
                  identity.
                </T>
              </Text>
            ) : null}
            {error ? <Notice tone="danger" message={error} /> : null}
          </>
        ) : null}
      </View>
    </ListSection>
  );
}
function OutputPreview(
  props: Props & {
    readonly candidate: Candidate;
    readonly canRun: boolean;
    readonly pending: boolean;
    readonly attempt: Attempt | null;
    readonly confirmed: boolean;
    readonly onRun: (preview: Preview) => Promise<void>;
  },
) {
  const gt = useGT();
  const [opened, setOpened] = useState(false);
  const [submitted, setSubmitted] = useState(false);
  const query = useEnvironmentQuery(
    opened
      ? workflowBoard.previewCliVerificationOutput({
          environmentId: props.environmentId,
          input: {
            projectId: props.projectId,
            cardId: props.card.cardId,
            checkId: props.candidate.check.id,
          },
        })
      : null,
  );
  const [barrier, setBarrier] = useState<typeof query.successResult>(null);
  const preview = query.data;
  const fresh =
    query.isSuccess &&
    query.failure === null &&
    !query.isPending &&
    query.successResult !== null &&
    query.successResult !== barrier;
  const exact =
    preview &&
    isCurrentCliVerificationOutputPreview(props.card, props.candidate.check.id, preview) &&
    preview.source.taskId === props.candidate.check.ownerTaskId &&
    preview.source.outputPath === props.candidate.outputPath;
  const key = preview
    ? JSON.stringify([
        preview.sourceSubjectDigest,
        preview.source.cardRevision,
        preview.source.checkId,
      ])
    : null;
  const retry = props.attempt !== null && !props.confirmed;
  const eligible =
    exact &&
    fresh &&
    !submitted &&
    !props.pending &&
    props.canRun &&
    props.card.status === "active" &&
    (props.card.stage === "execute" || props.card.stage === "ship") &&
    (!retry || props.attempt?.key === key);
  return (
    <View className="gap-2">
      <Button
        label={gt("Inspect verification output")}
        tone="secondary"
        size="compact"
        disabled={props.pending || query.isPending}
        onPress={() => {
          setBarrier(query.successResult);
          setSubmitted(false);
          if (opened) query.refresh();
          else setOpened(true);
        }}
      />
      {opened && exact ? (
        <>
          <Text textRole="footnote" selectable>
            {gt("Selected Check")}: {preview.source.checkId} · {preview.source.taskId}
          </Text>
          <Text textRole="footnote" selectable>
            {gt("Card revision")}: {preview.source.cardRevision}
          </Text>
          <Text textRole="footnote" selectable>
            {gt("Output path")}: {preview.source.outputPath}
          </Text>
          <Text textRole="caption" selectable>
            {gt("Source subject digest")}: {preview.sourceSubjectDigest}
          </Text>
          <Button
            label={retry ? gt("Retry same observation request") : gt("Run to observe output")}
            tone="secondary"
            size="compact"
            disabled={!eligible}
            loading={props.pending}
            onPress={() => {
              if (!eligible || !preview) return;
              setSubmitted(true);
              setBarrier(query.successResult);
              void props.onRun(preview);
            }}
          />
        </>
      ) : null}
      {submitted ? (
        <Text textRole="footnote">
          <T>Output command submitted. Refresh observations before starting another attempt.</T>
        </Text>
      ) : null}
      {query.error ? <Notice tone="danger" message={query.error} /> : null}
    </View>
  );
}
function OutputReceipt({ receipt }: { readonly receipt: Receipt }) {
  const gt = useGT();
  const [expanded, setExpanded] = useState(false);
  const file = (value: Receipt["input"]["before"]) =>
    value ? (
      <View className="gap-1">
        <Text textRole="caption" selectable>
          {gt("File digest")}: {value.sha256}
        </Text>
        <Text textRole="caption">
          {gt("File mode")}: {value.mode}
        </Text>
        <Text textRole="caption">
          {gt("File bytes")}: {value.bytes}
        </Text>
      </View>
    ) : (
      <Text textRole="caption">
        <T>Not present before</T>
      </Text>
    );
  return (
    <View className="gap-2 rounded-xl border border-border p-3">
      <Text textRole="label">
        <T>Verification output receipt</T>
      </Text>
      <Text textRole="caption" selectable>
        {receipt.recordedAt} · {receipt.input.source.checkId} · {receipt.input.source.outputPath}
      </Text>
      <Text textRole="caption" selectable>
        {receipt.receiptDigest}
      </Text>
      <Button
        label={expanded ? gt("Hide receipt") : gt("Inspect receipt")}
        tone="secondary"
        size="compact"
        onPress={() => setExpanded(!expanded)}
      />
      {expanded ? (
        <>
          <Text textRole="label">
            <T>Before output</T>
          </Text>
          {file(receipt.input.before)}
          <Text textRole="label">
            <T>After output</T>
          </Text>
          {file(receipt.input.after)}
        </>
      ) : null}
    </View>
  );
}
