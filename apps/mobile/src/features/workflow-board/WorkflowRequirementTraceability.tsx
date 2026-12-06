import {
  workflowBoardLinkedDecisionLabel,
  workflowBoardRequirementTraceStatusLabel,
} from "@legioncode/client-runtime/workflow-board";
import type {
  EnvironmentId,
  ProductRequirementPlanTraceGapKind,
  ProjectId,
  RequirementTraceCursor,
  RequirementTraceability,
} from "@legioncode/contracts";
import { T, useGT, useMessages, Var } from "gt-react-native";
import { useState } from "react";
import { View } from "react-native";

import { AppText as Text } from "../../components/ui/AppText";
import { useEnvironmentQuery } from "../../state/query";
import { workflowBoard } from "../../state/workflowBoard";
import { Button } from "../../components/ui/Button";

function PlanTraceGapLabel({ kind }: { readonly kind: ProductRequirementPlanTraceGapKind }) {
  switch (kind) {
    case "missingCurrentPlanApproval":
      return <T>The card needs a current Plan approval.</T>;
    case "stalePlanApproval":
      return <T>The Plan approval is stale.</T>;
    case "staleProductGovernance":
      return <T>The Plan predates the current Product baseline.</T>;
    case "unavailableAuthoredPlan":
      return <T>The approved Plan content is unavailable.</T>;
    case "authoredPlanIdentityMismatch":
      return <T>The saved Plan differs from its approval.</T>;
    case "invalidOutcomeCoverage":
      return <T>Plan outcome links are incomplete or invalid.</T>;
    case "missingOperativeTask":
      return <T>The linked task is missing from the active Plan.</T>;
    case "missingOperativeCriterion":
      return <T>The linked criterion is missing from the active Plan.</T>;
  }
}

export function WorkflowRequirementTraceability(props: {
  readonly report: RequirementTraceability;
  readonly environmentId: EnvironmentId;
  readonly projectId: ProjectId;
}) {
  const gt = useGT();
  const messages = useMessages();
  const [expanded, setExpanded] = useState(false);
  const [cursors, setCursors] = useState<readonly RequirementTraceCursor[]>([]);
  const cursor = props.report.nextCursor ? cursors.at(-1) : undefined;
  const query = useEnvironmentQuery(
    cursor && props.report.nextCursor
      ? workflowBoard.requirementTracePage({
          environmentId: props.environmentId,
          input: {
            projectId: props.projectId,
            expectedBaselineId: cursor.baselineId,
            afterRequirementId: cursor.afterRequirementId,
          },
        })
      : null,
  );
  const report = cursor ? query.data : props.report;
  const nextCursor = report?.nextCursor;
  return (
    <View className="gap-2 pt-2">
      <Button
        label={gt("Requirement traceability")}
        size="compact"
        tone="secondary"
        onPress={() => setExpanded(!expanded)}
      />
      {expanded ? (
        <View className="gap-3">
          {props.report.nextCursor ? (
            <View className="flex-row flex-wrap gap-2">
              <Button
                label={gt("First requirements")}
                size="compact"
                tone="secondary"
                disabled={!cursor}
                onPress={() => setCursors([])}
              />
              <Button
                label={gt("Previous requirements")}
                size="compact"
                tone="secondary"
                disabled={!cursor}
                onPress={() => setCursors((current) => current.slice(0, -1))}
              />
              <Button
                label={gt("Next requirements")}
                size="compact"
                tone="secondary"
                disabled={!nextCursor || (cursor !== undefined && query.isPending)}
                onPress={() => {
                  if (nextCursor) setCursors((current) => [...current, nextCursor]);
                }}
              />
            </View>
          ) : null}
          {cursor && query.error ? (
            <View>
              <Text textRole="caption">
                <T>Could not load requirements</T>
              </Text>
              <Text textRole="caption">{query.error}</Text>
            </View>
          ) : null}
          {report === null ? (
            query.error ? null : (
              <Text textRole="caption">
                <T>Loading requirements…</T>
              </Text>
            )
          ) : (
            <>
              {(report.truncated && !report.nextCursor) || report.designTruncated ? (
                <Text textRole="caption">
                  <T>Additional traceability references are omitted.</T>
                </Text>
              ) : null}
              {report.rows.length === 0 ? (
                <Text textRole="caption">
                  <T>No requirement references recorded.</T>
                </Text>
              ) : null}
              {report.rows.map((row) => (
                <View
                  key={`${row.capabilityId}:${row.requirementId}`}
                  className="gap-2 rounded-xl bg-subtle p-3"
                >
                  <Text textRole="label">
                    {row.requirementId} · {row.capabilityId}
                  </Text>
                  <Text textRole="caption">
                    {workflowBoardRequirementTraceStatusLabel(row.release.status, messages)}
                  </Text>
                  {row.decisionLinks?.length ? (
                    <View className="gap-1">
                      <Text textRole="label">
                        <T>Linked decisions</T>
                      </Text>
                      {row.decisionLinks.map((link) => (
                        <Text
                          key={JSON.stringify([link.cardId, link.decisionId])}
                          textRole="caption"
                          selectable
                        >
                          {link.cardId} · {link.decisionId} ·{" "}
                          {workflowBoardLinkedDecisionLabel(link.status, messages)}
                        </Text>
                      ))}
                    </View>
                  ) : null}
                  <Text textRole="label">
                    <T>Design artifacts</T>
                  </Text>
                  <Text textRole="caption">
                    {row.designArtifactIds.length
                      ? row.designArtifactIds.join(" · ")
                      : gt("No linked references recorded.")}
                  </Text>
                  {row.designDependencyArtifactIds?.length ? (
                    <>
                      <Text textRole="label">
                        <T>Transitive Design dependencies</T>
                      </Text>
                      <Text textRole="caption">{row.designDependencyArtifactIds.join(" · ")}</Text>
                    </>
                  ) : null}
                  {row.designDependenciesOmitted ? (
                    <Text textRole="caption">
                      <T>Some Design dependencies are omitted.</T>
                    </Text>
                  ) : null}
                  <Text textRole="label">
                    <T>Card and Plan references</T>
                  </Text>
                  {row.work.length ? (
                    row.work.map((work) => (
                      <View key={work.cardId} className="gap-1">
                        <Text textRole="caption">
                          {work.cardId} · {work.planApprovalId ?? gt("No approved Plan reference")}
                        </Text>
                        {work.planCriterionRefs.length ? (
                          work.planCriterionRefs.map((ref) => (
                            <Text key={`${ref.taskId}:${ref.criterionId}`} textRole="caption">
                              {ref.taskId} → {ref.criterionId}
                              {ref.checkIds?.length ? (
                                <>
                                  {" · "}
                                  <T>Checks</T> {ref.checkIds.join(", ")}
                                </>
                              ) : null}
                            </Text>
                          ))
                        ) : !work.planOutcomeRefs?.length && !work.planTraceGaps?.length ? (
                          <Text textRole="caption">
                            <T>No linked references recorded.</T>
                          </Text>
                        ) : null}
                        {work.planOutcomeRefs?.map((outcome) => (
                          <View key={outcome.outcomeId} className="gap-1">
                            <Text textRole="label">
                              <T>
                                Plan outcome <Var>{outcome.outcomeId}</Var>
                              </T>
                            </Text>
                            <Text textRole="caption" selectable>
                              <T>Criteria</T> {outcome.criterionIds.join(", ")}
                            </Text>
                            <Text textRole="caption" selectable>
                              <T>Tasks</T> {outcome.taskIds.join(", ")}
                            </Text>
                          </View>
                        ))}
                        {work.planTraceGaps?.map((gap) => (
                          <Text
                            key={`${gap.kind}:${gap.targetId ?? ""}`}
                            textRole="caption"
                            selectable
                          >
                            <PlanTraceGapLabel kind={gap.kind} />
                            {gap.targetId ? ` ${gap.targetId}` : ""}
                          </Text>
                        ))}
                        {work.truncated ? (
                          <Text textRole="caption">
                            <T>Additional traceability references are omitted.</T>
                          </Text>
                        ) : null}
                      </View>
                    ))
                  ) : (
                    <Text textRole="caption">
                      <T>No linked references recorded.</T>
                    </Text>
                  )}
                  {row.workTruncated ? (
                    <Text textRole="caption">
                      <T>Additional traceability references are omitted.</T>
                    </Text>
                  ) : null}
                  <Text textRole="label">
                    <T>Direct release evidence</T>
                  </Text>
                  {row.release.candidateId ? (
                    <Text textRole="caption">{row.release.candidateId}</Text>
                  ) : null}
                  {row.release.criteria.length ? (
                    row.release.criteria.map((criterion) => (
                      <Text key={criterion.criterionId} textRole="caption">
                        {criterion.criterionId} ·{" "}
                        {workflowBoardRequirementTraceStatusLabel(criterion.status, messages)} ·{" "}
                        {criterion.observationId ?? gt("No observation recorded")}
                      </Text>
                    ))
                  ) : (
                    <Text textRole="caption">
                      <T>No linked references recorded.</T>
                    </Text>
                  )}
                </View>
              ))}
            </>
          )}
        </View>
      ) : null}
    </View>
  );
}
