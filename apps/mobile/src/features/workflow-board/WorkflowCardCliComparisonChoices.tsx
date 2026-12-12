import { runWithCleanup } from "../../lib/runWithCleanup";
import { useAtomValue } from "@effect/atom-react";
import type {
  EnvironmentId,
  WorkflowBoardCliDesignComparison,
  WorkflowCardDetail,
} from "@legioncode/contracts";
import * as Cause from "effect/Cause";
import { T, useGT, Var } from "gt-react-native";
import { useRef, useState } from "react";
import { View } from "react-native";

import { AppText as Text, AppTextInput } from "../../components/ui/AppText";
import { Button } from "../../components/ui/Button";
import { ListSection } from "../../components/ui/ListSection";
import { Notice } from "../../components/ui/Notice";
import { SelectionRow } from "../../components/ui/SelectionRow";
import { useEnvironmentQuery } from "../../state/query";
import { useAtomCommand } from "../../state/use-atom-command";
import { workflowBoard } from "../../state/workflowBoard";

function ChoiceForm({
  comparison,
  pending,
  choose,
}: {
  readonly comparison: WorkflowBoardCliDesignComparison;
  readonly pending: boolean;
  readonly choose: (optionId: string, rationale: string) => void;
}) {
  const gt = useGT();
  const [optionId, setOptionId] = useState<string | null>(null);
  const [rationale, setRationale] = useState("");
  return (
    <View className="gap-2">
      {comparison.alternatives.map((option, index) => (
        <SelectionRow
          key={option.id}
          title={option.name}
          subtitle={option.behavior}
          selected={option.id === optionId}
          disabled={pending}
          onPress={() => setOptionId(option.id)}
          isFirst={index === 0}
          isLast={index === comparison.alternatives.length - 1}
        />
      ))}
      <AppTextInput
        multiline
        accessibilityLabel={gt("Native choice rationale")}
        placeholder={gt("Native choice rationale")}
        value={rationale}
        onChangeText={setRationale}
        editable={!pending}
      />
      <Button
        label={gt("Record native design choice")}
        size="compact"
        tone="secondary"
        disabled={pending || optionId === null || rationale.trim() === ""}
        onPress={() => {
          if (optionId && rationale.trim()) choose(optionId, rationale.trim());
        }}
      />
    </View>
  );
}

export function WorkflowCardCliComparisonChoices({
  card,
  environmentId,
}: {
  readonly card: WorkflowCardDetail;
  readonly environmentId: EnvironmentId;
}) {
  const gt = useGT();
  const [expanded, setExpanded] = useState(false);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const inFlight = useRef(false);
  const canRead = useAtomValue(workflowBoard.cliDecisionAdoptionReadPermissionAtom(environmentId));
  const canSelect = useAtomValue(
    workflowBoard.selectCliComparisonOption.permissionAtom(environmentId),
  );
  const command = useAtomCommand(workflowBoard.selectCliComparisonOption, {
    label: "workflow board select CLI comparison option",
    reportFailure: false,
  });
  const query = useEnvironmentQuery(
    expanded && canRead
      ? workflowBoard.cliDecisionAdoption({
          environmentId,
          input: { cardId: card.cardId, projectId: card.projectId },
        })
      : null,
  );
  const preview = query.data;
  const mappingDigest = preview?.comparisonMappingDigest;
  const eligible =
    canSelect &&
    query.isSuccess &&
    preview?.verdict === "adoptable" &&
    mappingDigest != null &&
    preview?.cardId === card.cardId &&
    preview.projectId === card.projectId &&
    preview.cardRevision === card.revision &&
    preview.sourceDigest === card.cliAdoptionReview?.sourceDigest &&
    card.stage === "spec";
  if (!canRead) return null;

  async function select(comparisonId: string, optionId: string, rationale: string) {
    if (!eligible || !mappingDigest || !preview || inFlight.current) return;
    inFlight.current = true;
    setPending(true);
    setError(null);
    return runWithCleanup(
      async () => {
        const result = await command({
          environmentId,
          input: {
            projectId: card.projectId,
            cardId: card.cardId,
            expectedRevision: preview.cardRevision,
            expectedMappingDigest: mappingDigest,
            comparisonId,
            optionId,
            rationale,
          },
        });
        if (result._tag === "Failure") {
          const failure = Cause.squash(result.cause);
          setError(
            failure instanceof Error
              ? failure.message
              : gt("Could not record the native design choice."),
          );
        } else {
          query.refresh();
        }
      },
      () => {
        inFlight.current = false;
        setPending(false);
      },
    );
  }

  return (
    <ListSection title={gt("Source design comparisons")}>
      <View className="gap-2 p-4">
        <Button
          label={expanded ? gt("Hide source comparisons") : gt("Inspect source comparisons")}
          onPress={() => setExpanded(!expanded)}
          size="compact"
          tone="secondary"
        />
        {expanded ? (
          <>
            {error || query.error ? (
              <Notice tone="danger" message={error ?? query.error ?? ""} />
            ) : null}
            {preview?.blockers.map((blocker) => (
              <Text textRole="footnote" key={`${blocker.field}:${blocker.code}`}>
                {blocker.message}
              </Text>
            ))}
            {query.isPending ? (
              <Text textRole="footnote">
                <T>Loading imported decisions…</T>
              </Text>
            ) : null}
            {preview?.comparisons?.map((comparison) => {
              const current = preview.comparisonSelections?.find(
                (choice) => choice.comparisonId === comparison.id,
              );
              return (
                <View className="gap-2" key={`${comparison.id}:${preview.cardRevision}`}>
                  <Text textRole="label">
                    {comparison.id} · {comparison.stageId}
                  </Text>
                  {[comparison.recommendation, comparison.selectedOptionId].some(Boolean) ? (
                    <>
                      {comparison.recommendation ? (
                        <Text textRole="footnote">
                          <T>
                            Source recommendation <Var>{comparison.recommendation}</Var>
                          </T>
                        </Text>
                      ) : null}
                      {comparison.selectedOptionId ? (
                        <Text textRole="footnote">
                          <T>
                            Historical selection <Var>{comparison.selectedOptionId}</Var>
                          </T>
                        </Text>
                      ) : null}
                      {comparison.rationale ? (
                        <Text textRole="footnote">{comparison.rationale}</Text>
                      ) : null}
                    </>
                  ) : null}
                  {comparison.alternatives.map((option) => (
                    <View key={option.id}>
                      <Text textRole="label">
                        {option.name} · {option.id}
                      </Text>
                      <Text textRole="footnote">{option.behavior}</Text>
                      {[
                        option.usageExample,
                        ...option.constraints,
                        ...option.failureImplications,
                        option.testingApproach,
                        ...option.tradeoffs,
                      ].filter(Boolean).length ? (
                        <Text textRole="footnote">
                          {[
                            option.usageExample,
                            ...option.constraints,
                            ...option.failureImplications,
                            option.testingApproach,
                            ...option.tradeoffs,
                          ]
                            .filter(Boolean)
                            .join("\n")}
                        </Text>
                      ) : null}
                    </View>
                  ))}
                  {current ? (
                    <>
                      <Text textRole="footnote">
                        <T>
                          Native choice <Var>{current.optionId}</Var>
                        </T>
                      </Text>
                      <Text textRole="footnote">
                        {current.rationale} · {current.recordedBy}
                      </Text>
                    </>
                  ) : null}
                  {eligible ? (
                    <ChoiceForm
                      comparison={comparison}
                      pending={pending}
                      choose={(optionId, rationale) =>
                        void select(comparison.id, optionId, rationale)
                      }
                    />
                  ) : null}
                </View>
              );
            })}
          </>
        ) : null}
      </View>
    </ListSection>
  );
}
