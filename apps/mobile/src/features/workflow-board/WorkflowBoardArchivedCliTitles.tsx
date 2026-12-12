import { runWithCleanup } from "../../lib/runWithCleanup";
import { useAtomValue } from "@effect/atom-react";
import {
  inspectArchivedCliTitleReconciliations,
  inspectArchivedCliSourceReviews,
  inspectArchivedCliExecutionEvidence,
  type ArchivedCliTitleInspection,
} from "@legioncode/client-runtime/workflow-board";
import {
  inspectArchivedCliSourceReturns,
  type ArchivedCliSourceReturnInspection,
} from "@legioncode/client-runtime/workflow-board";
import type { EnvironmentId, ProjectId } from "@legioncode/contracts";
import { T, Var, useGT } from "gt-react-native";
import { useState } from "react";
import { View } from "react-native";

import { AppText as Text } from "../../components/ui/AppText";
import { Button } from "../../components/ui/Button";
import { useAtomCommand } from "../../state/use-atom-command";
import { workflowBoard } from "../../state/workflowBoard";

export function WorkflowBoardArchivedCliTitles({
  environmentId,
  projectId,
}: {
  readonly environmentId: EnvironmentId;
  readonly projectId: ProjectId;
}) {
  const gt = useGT();
  const canRead = useAtomValue(workflowBoard.exportProductIntent.permissionAtom(environmentId));
  const exportIntent = useAtomCommand(workflowBoard.exportProductIntent, { reportFailure: false });
  const [sourceReviews, setSourceReviews] =
    useState<ReturnType<typeof inspectArchivedCliSourceReviews>>(null);
  const [sourceReturns, setSourceReturns] = useState<ArchivedCliSourceReturnInspection | null>(
    null,
  );
  const [executionEvidence, setExecutionEvidence] =
    useState<ReturnType<typeof inspectArchivedCliExecutionEvidence>>(null);
  const [pending, setPending] = useState(false);
  const [view, setView] = useState<ArchivedCliTitleInspection | null | undefined>(undefined);

  async function inspect() {
    if (!canRead || pending) return;
    if (view !== undefined) {
      setView(undefined);
      setSourceReviews(null);
      setSourceReturns(null);
      setExecutionEvidence(null);
      return;
    }
    setPending(true);
    return runWithCleanup(
      async () => {
        const result = await exportIntent({ environmentId, input: { projectId } });
        setSourceReviews(
          result._tag === "Success" && result.value !== null
            ? inspectArchivedCliSourceReviews(result.value, projectId)
            : null,
        );
        setSourceReturns(
          result._tag === "Success" && result.value !== null
            ? inspectArchivedCliSourceReturns(result.value, projectId)
            : null,
        );
        setExecutionEvidence(
          result._tag === "Success" && result.value !== null
            ? inspectArchivedCliExecutionEvidence(result.value, projectId)
            : null,
        );
        setView(
          result._tag === "Success" && result.value !== null
            ? inspectArchivedCliTitleReconciliations(result.value, projectId)
            : null,
        );
      },
      () => {
        setPending(false);
      },
    );
  }

  if (!canRead) return null;
  return (
    <View className="gap-2">
      <Button
        label={
          view === undefined
            ? gt("Inspect archived CLI title changes")
            : gt("Hide archived CLI title changes")
        }
        tone="secondary"
        size="compact"
        disabled={pending}
        onPress={() => void inspect()}
      />
      {view === null ? (
        <Text textRole="caption">
          <T>Archived evidence unavailable</T>
        </Text>
      ) : null}
      {sourceReviews ? <ArchivedCliSourceReviews inspection={sourceReviews} /> : null}
      {sourceReturns ? <ArchivedCliSourceReturns inspection={sourceReturns} /> : null}
      {executionEvidence ? <ArchivedCliExecutionEvidence inspection={executionEvidence} /> : null}
      {view ? (
        <View className="gap-2">
          <Text textRole="label">
            <T>Historical record only</T>
          </Text>
          {view.receipts.length === 0 ? (
            <Text textRole="caption">
              <T>No reconciled titles recorded.</T>
            </Text>
          ) : null}
          {view.receipts.map((row) => (
            <View
              key={JSON.stringify([row.subject.projectId, row.subject.cardId, row.commandId])}
              className="gap-1 rounded border border-border p-2"
            >
              <Text textRole="caption" selectable>
                {row.subject.originalTitle} → {row.subject.proposedTitle}
              </Text>
              <Text textRole="caption" selectable>
                {row.acceptedBy} · {row.acceptedAt}
              </Text>
              <Text textRole="caption" selectable>
                {row.subject.projectId} · {row.subject.cardId} · {row.specDigest}
              </Text>
            </View>
          ))}
          {view.unavailableCount > 0 || view.omittedCount > 0 ? (
            <Text textRole="caption">
              <T>Some archive records were omitted.</T>
            </Text>
          ) : null}
        </View>
      ) : null}
    </View>
  );
}

function ArchivedCliExecutionEvidence({
  inspection,
}: {
  readonly inspection: NonNullable<ReturnType<typeof inspectArchivedCliExecutionEvidence>>;
}) {
  const gt = useGT();
  return (
    <View className="gap-2">
      <Text textRole="label">
        <T>Archived CLI execution evidence</T>
      </Text>
      {inspection.executions.length === 0 ? (
        <Text textRole="caption">
          <T>No archived execution evidence is available.</T>
        </Text>
      ) : null}
      {inspection.executions.map((execution) => (
        <View
          key={`${execution.cardId}:${execution.receiptId}`}
          className="gap-1 rounded border border-border p-2"
        >
          <Text textRole="caption" selectable>
            {execution.sourceProjectId} · {execution.cardId} · {execution.receiptId}
          </Text>
          <Text textRole="caption" className="text-foreground-muted" selectable>
            <T>Scope: </T>
            {execution.evidence.specId ?? gt("Unknown")}
          </Text>
          {execution.evidence.commands.map((command) => (
            <View key={command.index} className="gap-0.5">
              <Text textRole="caption" selectable>
                {command.command ?? gt("Command unavailable")}
              </Text>
              <Text textRole="caption" className="text-foreground-muted" selectable>
                <T>Result: </T>
                {command.ok === null ? gt("Unknown") : command.ok ? gt("Passed") : gt("Failed")}
                {" · "}
                <T>Exit: </T>
                {command.status ?? gt("Unknown")}
                {command.timedOut ? ` · ${gt("Timed out")}` : ""}
              </Text>
              {command.log ? (
                <Text textRole="caption" className="text-foreground-muted" selectable>
                  <T>Log: </T>
                  {command.log.path} · {command.log.presence}
                </Text>
              ) : null}
            </View>
          ))}
        </View>
      ))}
      {inspection.unavailableRecordCount > 0 || inspection.omittedExecutionCount > 0 ? (
        <Text textRole="caption">
          <T>Some archived execution evidence was omitted.</T>
        </Text>
      ) : null}
    </View>
  );
}

function ArchivedCliSourceReturns({
  inspection,
}: {
  readonly inspection: ArchivedCliSourceReturnInspection;
}) {
  return (
    <View className="gap-2">
      <Text textRole="label">
        <T>Archived source returns. Historical record only.</T>
      </Text>
      {inspection.receipts.map((row) => (
        <View key={row.receiptDigest} className="gap-1 rounded border border-border p-2">
          <Text selectable>
            <T>Reason: </T>
            {row.input.reason}
          </Text>
          <Text selectable>
            <T>Title: </T>
            {row.input.subject.nativeTitle}
          </Text>
          <Text selectable>
            <T>Original scope: </T>
            {row.input.subject.projectId} · {row.input.subject.cardId} · #
            {row.input.subject.expectedRevision}
          </Text>
          <Text selectable>
            <T>Previous epoch: </T>
            {row.input.subject.expectedSourceEpoch.epochId}
          </Text>
          <Text selectable>
            <T>Next epoch: </T>
            {row.sourceRevision.epochId}
          </Text>
          <Text selectable>
            {row.returnedBy} · {row.returnedAt}
          </Text>
        </View>
      ))}
      {inspection.unavailableCount > 0 || inspection.omittedCount > 0 ? (
        <Text textRole="caption">
          <T>Some archive records were omitted.</T>
        </Text>
      ) : null}
    </View>
  );
}

export function ArchivedCliSourceReviews({
  inspection: sourceReviews,
}: {
  readonly inspection: NonNullable<ReturnType<typeof inspectArchivedCliSourceReviews>>;
}) {
  const gt = useGT();
  return (
    <View className="gap-2">
      <Text textRole="label">
        <T>Archived source reviews. Historical record only.</T>
      </Text>
      {sourceReviews.receipts.map((row) => (
        <View key={row.receiptDigest} className="gap-1 rounded border border-border p-2">
          <Text selectable>
            {row.input.decision === "accept" ? gt("Accepted") : gt("Rejected")} ·{" "}
            {row.input.proposal.proof.receipt.subject.originalTitle} →{" "}
            {row.input.proposal.proof.receipt.subject.proposedTitle}
          </Text>
          <Text selectable>
            {row.reviewedBy} · {row.reviewedAt}
          </Text>
          <Text selectable>{row.input.reason}</Text>
          <Text selectable>
            {row.input.proposal.proof.receipt.subject.projectId} ·{" "}
            {row.input.proposal.proof.receipt.subject.cardId} ·{" "}
            {row.input.proposal.proof.cardRevision} · {row.input.proposal.proof.specDigest}
          </Text>
          <Text selectable>
            {row.input.proposal.proof.receipt.subject.sourceSpecPath} ·{" "}
            {row.input.proposal.proof.receipt.commandId}
          </Text>
          <Text selectable>
            {row.input.proposal.proof.originalCapture.sourceDigest} →{" "}
            {row.input.proposal.proof.currentCapture.sourceDigest}
          </Text>
          <Text selectable>{row.receiptDigest}</Text>
        </View>
      ))}
      <Text textRole="caption">
        <T>
          Unavailable source reviews: <Var>{sourceReviews.unavailableCount}</Var>. Omitted archive
          records: <Var>{sourceReviews.omittedCount}</Var>.
        </T>
      </Text>
    </View>
  );
}
