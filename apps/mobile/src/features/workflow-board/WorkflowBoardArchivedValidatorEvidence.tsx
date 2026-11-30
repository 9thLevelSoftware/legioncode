import { useAtomValue } from "@effect/atom-react";
import {
  inspectArchivedValidatorSets,
  inspectArchivedVerificationOutputs,
  type ArchivedVerificationOutputInspection,
  type ArchivedVerificationOutput,
  type ArchivedValidatorInspection,
} from "@legioncode/client-runtime/workflow-board";
import type { EnvironmentId, ProjectId } from "@legioncode/contracts";
import { T, useGT, Var } from "gt-react-native";
import { useState } from "react";
import { View } from "react-native";

import { AppText as Text } from "../../components/ui/AppText";
import { Button } from "../../components/ui/Button";
import { useAtomCommand } from "../../state/use-atom-command";
import { workflowBoard } from "../../state/workflowBoard";

export function WorkflowBoardArchivedValidatorEvidence(props: {
  readonly environmentId: EnvironmentId;
  readonly projectId: ProjectId;
}) {
  const gt = useGT();
  const canRead = useAtomValue(
    workflowBoard.exportProductIntent.permissionAtom(props.environmentId),
  );
  const exportIntent = useAtomCommand(workflowBoard.exportProductIntent, { reportFailure: false });
  const [pending, setPending] = useState(false);
  const [inspected, setInspected] = useState(false);
  const [view, setView] = useState<ArchivedValidatorInspection | null>(null);
  const inspect = async () => {
    if (!canRead || pending) return;
    setPending(true);
    setView(null);
    const result = await exportIntent({
      environmentId: props.environmentId,
      input: { projectId: props.projectId },
    });
    setView(
      result._tag === "Success" && result.value !== null
        ? inspectArchivedValidatorSets(result.value, props.projectId)
        : null,
    );
    setInspected(true);
    setPending(false);
  };
  return (
    <View className="gap-2">
      <Button
        label={gt("Inspect archived validator evidence")}
        tone="secondary"
        size="compact"
        disabled={!canRead || pending}
        onPress={() => void inspect()}
      />
      {canRead && inspected ? (
        <Button
          label={gt("Hide archived validator evidence")}
          tone="secondary"
          size="compact"
          onPress={() => {
            setInspected(false);
            setView(null);
          }}
        />
      ) : null}
      {!canRead ? (
        <Text textRole="footnote">
          <T>You do not have permission to inspect archived validator evidence.</T>
        </Text>
      ) : null}
      {canRead && pending ? (
        <Text textRole="footnote">
          <T>Loading archived validator evidence…</T>
        </Text>
      ) : null}
      {canRead && inspected && !pending ? (
        <View accessibilityLabel={gt("Archived validator evidence")} className="gap-2">
          <Text textRole="label">
            <T>Historical record only</T>
          </Text>
          {view === null ? (
            <Text textRole="footnote">
              <T>Archived evidence unavailable</T>
            </Text>
          ) : (
            <>
              {view.sets.length === 0 ? (
                <Text textRole="footnote">
                  <T>No archived validator sets are available.</T>
                </Text>
              ) : null}
              {view.sets.map((set) => (
                <View
                  key={JSON.stringify([set.sourceProjectId, set.cardId, set.setDigest])}
                  className="gap-2 rounded border border-border-subtle p-2"
                >
                  <Text textRole="label">
                    <T>Historical record only</T>
                  </Text>
                  <Text selectable textRole="footnote">
                    {set.sourceProjectId} · {set.cardId}
                  </Text>
                  <Text selectable textRole="caption">
                    {set.setDigest}
                  </Text>
                  {set.members.map((member) => (
                    <View
                      key={member.bindingDigest}
                      className="gap-1 border-t border-border-subtle pt-2"
                    >
                      <Text textRole="footnote">
                        {member.ordinal + 1}. <T>Criterion</T>: {member.criterionId} ·{" "}
                        <T>Validator</T>: {member.validatorId}
                      </Text>
                      <Text selectable textRole="caption">
                        <T>Binding</T>: {member.bindingDigest}
                      </Text>
                      {member.outcomes.length === 0 ? (
                        <Text textRole="footnote">
                          <T>No archived outcome is available.</T>
                        </Text>
                      ) : null}
                      {member.outcomes.map((outcome) => (
                        <Text key={outcome.claimId} selectable textRole="caption">
                          <T>Outcome</T>:{" "}
                          {outcome.result === "passed"
                            ? gt("Passed")
                            : outcome.result === "failed"
                              ? gt("Failed")
                              : gt("Unavailable")}{" "}
                          · {outcome.claimId} · {outcome.settledAt}
                        </Text>
                      ))}
                      {member.omittedOutcomeCount > 0 ? (
                        <Text textRole="footnote">
                          <T>
                            <Var>{member.omittedOutcomeCount}</Var> additional archived outcomes are
                            not shown.
                          </T>
                        </Text>
                      ) : null}
                    </View>
                  ))}
                </View>
              ))}
              {view.unavailableRecordCount > 0 ? (
                <Text textRole="footnote">
                  <T>
                    Archived records unavailable: <Var>{view.unavailableRecordCount}</Var>
                  </T>
                </Text>
              ) : null}
              {view.omittedSetCount > 0 ? (
                <Text textRole="footnote">
                  <T>More archived validator sets are available in the exported intent bundle.</T>
                </Text>
              ) : null}
            </>
          )}
        </View>
      ) : null}
      <ArchivedOutputInspection
        key={JSON.stringify([props.environmentId, props.projectId])}
        {...props}
      />
    </View>
  );
}

function ArchivedOutputInspection(props: {
  readonly environmentId: EnvironmentId;
  readonly projectId: ProjectId;
}) {
  const gt = useGT();
  const canRead = useAtomValue(
    workflowBoard.exportProductIntent.permissionAtom(props.environmentId),
  );
  const exportIntent = useAtomCommand(workflowBoard.exportProductIntent, { reportFailure: false });
  const [pending, setPending] = useState(false);
  const [opened, setOpened] = useState(false);
  const [view, setView] = useState<ArchivedVerificationOutputInspection | null>(null);
  async function inspect() {
    if (!canRead || pending) return;
    setPending(true);
    setView(null);
    const result = await exportIntent({
      environmentId: props.environmentId,
      input: { projectId: props.projectId },
    });
    setView(
      result._tag === "Success" && result.value !== null
        ? inspectArchivedVerificationOutputs(result.value, props.projectId)
        : null,
    );
    setOpened(true);
    setPending(false);
  }
  return (
    <View className="gap-2">
      <Button
        label={gt("Inspect archived verification output")}
        tone="secondary"
        size="compact"
        disabled={!canRead || pending}
        onPress={() => void inspect()}
      />
      {canRead && opened ? (
        <Button
          label={gt("Hide archived verification output")}
          tone="secondary"
          size="compact"
          onPress={() => {
            setOpened(false);
            setView(null);
          }}
        />
      ) : null}
      {!canRead ? (
        <Text textRole="footnote">
          <T>You do not have permission to inspect archived verification output.</T>
        </Text>
      ) : null}
      {canRead && pending ? (
        <Text textRole="footnote">
          <T>Loading archived verification output…</T>
        </Text>
      ) : null}
      {canRead && opened && !pending ? (
        <View accessibilityLabel={gt("Archived verification output")} className="gap-2">
          <Text textRole="label">
            <T>Historical record only</T>
          </Text>
          <Text textRole="footnote">
            <T>Only file metadata is shown.</T> <T>Passing Checks are recorded separately.</T>
          </Text>
          {view === null ? (
            <Text textRole="footnote">
              <T>Archived evidence unavailable</T>
            </Text>
          ) : (
            <>
              {!view.observations.length ? (
                <Text textRole="footnote">
                  <T>No archived output observations are available.</T>
                </Text>
              ) : null}
              {view.observations.map((row) => (
                <ArchivedOutputReceipt
                  key={JSON.stringify([row.sourceProjectId, row.cardId, row.receiptDigest])}
                  row={row}
                />
              ))}
              {view.unavailableObservationCount > 0 ? (
                <Text textRole="footnote">
                  <T>Archived output observations unavailable</T>:{" "}
                  {view.unavailableObservationCount}
                </Text>
              ) : null}
              {view.omittedObservationCount > 0 ? (
                <Text textRole="footnote">
                  <T>Some archived output observations are not shown.</T>
                </Text>
              ) : null}
              {view.omittedHistoryCount > 0 ? (
                <Text textRole="footnote">
                  <T>Some archive records were omitted.</T>
                </Text>
              ) : null}
            </>
          )}
        </View>
      ) : null}
    </View>
  );
}
function ArchivedOutputReceipt({ row }: { readonly row: ArchivedVerificationOutput }) {
  const gt = useGT();
  const [expanded, setExpanded] = useState(false);
  const file = (value: ArchivedVerificationOutput["before"]) =>
    value ? (
      <View className="gap-1">
        <Text textRole="caption" selectable>
          <T>File digest</T>: {value.sha256}
        </Text>
        <Text textRole="caption">
          <T>File mode</T>: {value.mode}
        </Text>
        <Text textRole="caption">
          <T>File bytes</T>: {value.bytes}
        </Text>
      </View>
    ) : (
      <Text textRole="caption">
        <T>Not present before</T>
      </Text>
    );
  return (
    <View className="gap-2 rounded border border-border-subtle p-2">
      <Text textRole="label">
        <T>Verification output receipt</T>
      </Text>
      <Text textRole="caption" selectable>
        {row.recordedAt} · {row.checkId}
      </Text>
      <Button
        label={expanded ? gt("Hide receipt") : gt("Inspect receipt")}
        tone="secondary"
        size="compact"
        onPress={() => setExpanded(!expanded)}
      />
      {expanded ? (
        <>
          <Text textRole="caption" selectable>
            {row.sourceProjectId} · {row.cardId} · {row.taskId}
          </Text>
          <Text textRole="caption" selectable>
            <T>Output path</T>: {row.outputPath}
          </Text>
          <Text textRole="caption" selectable>
            {row.receiptDigest}
          </Text>
          <Text textRole="label">
            <T>Before output</T>
          </Text>
          {file(row.before)}
          <Text textRole="label">
            <T>After output</T>
          </Text>
          {file(row.after)}
        </>
      ) : null}
    </View>
  );
}
