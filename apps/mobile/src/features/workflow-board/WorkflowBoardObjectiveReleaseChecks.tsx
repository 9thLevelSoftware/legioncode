import { useAtomValue } from "@effect/atom-react";
import {
  canInspectObjectiveReleaseCheckOptions,
  objectiveReleaseCheckCandidate,
} from "@legioncode/client-runtime/workflow-board";
import type {
  EnvironmentId,
  ExecutionObjectiveCommandInput,
  ExecutionObjectiveProjection,
  ProjectId,
} from "@legioncode/contracts";
import { T, useGT } from "gt-react-native";
import { useState } from "react";
import { View } from "react-native";

import { AppText as Text } from "../../components/ui/AppText";
import { Button } from "../../components/ui/Button";
import { Notice } from "../../components/ui/Notice";
import { SelectionRow } from "../../components/ui/SelectionRow";
import { useEnvironmentQuery } from "../../state/query";
import { workflowBoard } from "../../state/workflowBoard";

export function WorkflowBoardObjectiveReleaseChecks({
  environmentId,
  projectId,
  objective,
  canOperate,
  onBind,
}: {
  readonly environmentId: EnvironmentId;
  readonly projectId: ProjectId;
  readonly objective: ExecutionObjectiveProjection;
  readonly canOperate: boolean;
  readonly onBind: (
    action: Extract<ExecutionObjectiveCommandInput["action"], { type: "bindReleaseChecks" }>,
  ) => void;
}) {
  const gt = useGT();
  const queue = objective.releaseChecks;
  const mayRead = useAtomValue(workflowBoard.releaseReadPermissionAtom(environmentId));
  const inspect = mayRead && canInspectObjectiveReleaseCheckOptions(objective);
  const query = useEnvironmentQuery(
    inspect ? workflowBoard.release({ environmentId, input: { projectId } }) : null,
  );
  const release = query.data ?? null;
  const candidate = objectiveReleaseCheckCandidate(objective, release);
  const criteria =
    candidate?.content.criteria.filter(
      (criterion) => criterion.phase === "preDelivery" && criterion.nativeCheck !== undefined,
    ) ?? [];
  const [selection, setSelection] = useState<{
    readonly revision: number;
    readonly digest: string;
    readonly ids: readonly string[];
  } | null>(null);
  const selected = (
    selection?.revision === objective.revision && selection.digest === candidate?.digest
      ? selection.ids
      : (queue?.criterionIds.slice(queue.cursor) ?? [])
  ).filter((id) => criteria.some((criterion) => criterion.id === id));

  if (!queue && !inspect) return null;

  function bind() {
    const [first, ...rest] = selected;
    if (
      !canOperate ||
      !inspect ||
      !query.isSuccess ||
      !release ||
      !candidate ||
      first === undefined
    )
      return;
    onBind({
      type: "bindReleaseChecks",
      objectiveId: objective.objectiveId,
      expectedRevision: objective.revision,
      expectedReleaseRevision: release.revision,
      candidateId: candidate.candidateId,
      candidateDigest: candidate.digest,
      criterionIds: [first, ...rest],
    });
  }

  return (
    <View className="gap-2">
      <Text textRole="label">
        <T>Objective release Checks</T>
      </Text>
      {queue ? (
        <>
          <Text textRole="footnote" selectable>
            {queue.candidateId} · {queue.sourceIdentity}
          </Text>
          {queue.targets.map((target) => (
            <View key={target.criterionId} className="gap-0.5">
              <Text textRole="footnote">
                {target.criterionId} ·{" "}
                {target.phase === "recorded" ? <T>Observation recorded</T> : <T>Check pending</T>}
              </Text>
              {target.receiptId ? (
                <Text textRole="footnote" selectable>
                  {target.receiptId}
                </Text>
              ) : null}
              {target.observationId ? (
                <Text textRole="footnote" selectable>
                  {target.observationId}
                </Text>
              ) : null}
            </View>
          ))}
        </>
      ) : null}
      {!inspect ? null : query.error ? (
        <Notice tone="danger" message={query.error} />
      ) : query.isPending ? (
        <Text textRole="footnote">
          <T>Loading the current release candidate…</T>
        </Text>
      ) : query.isSuccess && !candidate ? (
        <Text textRole="footnote">
          <T>The current release candidate needs a matching Git inclusion record.</T>
        </Text>
      ) : candidate && criteria.length ? (
        <>
          <Text textRole="footnote">
            <T>
              Select up to eight Checks in run order. Passing receipts record observations for this
              exact candidate.
            </T>
          </Text>
          <View>
            {criteria.map((criterion, index) => {
              const checked = selected.includes(criterion.id);
              return (
                <SelectionRow
                  key={criterion.id}
                  role="checkbox"
                  title={criterion.id}
                  subtitle={criterion.procedure}
                  selected={checked}
                  disabled={!canOperate || (selected.length >= 8 && !checked)}
                  isFirst={index === 0}
                  isLast={index === criteria.length - 1}
                  onPress={() =>
                    setSelection({
                      revision: objective.revision,
                      digest: candidate.digest,
                      ids: checked
                        ? selected.filter((id) => id !== criterion.id)
                        : [...selected, criterion.id],
                    })
                  }
                />
              );
            })}
          </View>
          {selected.length ? <Text textRole="footnote">{selected.join(" → ")}</Text> : null}
          <Button
            label={
              queue
                ? gt("Reauthorize selected release Checks")
                : gt("Authorize selected release Checks")
            }
            tone="secondary"
            size="compact"
            disabled={!canOperate || selected.length === 0 || !query.isSuccess}
            onPress={bind}
          />
        </>
      ) : query.isSuccess ? (
        <Text textRole="footnote">
          <T>This candidate has no native pre-delivery Checks.</T>
        </Text>
      ) : null}
    </View>
  );
}
