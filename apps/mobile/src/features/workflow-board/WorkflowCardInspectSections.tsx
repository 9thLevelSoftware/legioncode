import { WorkflowDecisionFollowupSummary } from "./WorkflowDecisionFollowupSummary";
import { WorkflowAssuranceProfiles } from "./WorkflowAssuranceProfiles";
import { WorkflowPreparationInspect } from "./WorkflowPreparationInspect";
import {
  currentAcceptanceMethodSelection,
  supportsHumanAcceptanceObservation,
  workflowBoardChangeDispositionLabel,
} from "@legioncode/client-runtime/workflow-board";
import type {
  ContextPackReport,
  HarnessHealthReport,
  HumanGateCategory,
  WorkflowBoardArtifact,
  WorkflowBoardFindingResolveDisposition,
  WorkflowBoardGetCardDiffResult,
  WorkflowBoardManualAcceptanceVerdict,
  WorkflowBoardAcceptanceBoundary,
  WorkflowCardDetail,
} from "@legioncode/contracts";
import { T, useGT, useMessages, Var } from "gt-react-native";
import { useState } from "react";
import { View } from "react-native";

import { StatusPill } from "../../components/StatusPill";
import { AppText as Text, AppTextInput } from "../../components/ui/AppText";
import { Button } from "../../components/ui/Button";
import { Chip } from "../../components/ui/Chip";
import { ListSection } from "../../components/ui/ListSection";
import { Notice } from "../../components/ui/Notice";
import {
  WORKFLOW_BOARD_PLAN_LENSES,
  canApproveWorkflowBoardDelivery,
  canApproveWorkflowBoardPlan,
  canApproveWorkflowBoardSpec,
  collectPlanApprovalBlockers,
  isAcObservationStale,
  isCheckReceiptStale,
  isReviewReportStale,
  isWorkflowBoardCardShipped,
  mobileAutonomyModeLabel,
  mobileCanaryStateLabel,
  mobileFindingDispositionLabel,
  mobileHumanGateLabel,
  mobileManualAcceptanceVerdictLabel,
  mobilePlanApprovalBlockerMessage,
  mobileQualificationSummary,
  mobileSensorGroupSummary,
  workflowBoardAcEvidenceStatusLabel,
  workflowBoardCheckStatusLabel,
  workflowBoardCliImportHistoricalReceiptKindLabel,
  workflowBoardCliImportPolicyStatusLabel,
  workflowBoardDeliveryStatusLabel,
  workflowBoardPlanApprovalLabel,
  workflowBoardRecoverySummary,
  workflowBoardReviewVerdictLabel,
  workflowBoardSpecApprovalLabel,
  workflowBoardStageLabel,
  workflowBoardTaskStatusMap,
  workflowBoardUnresolvedFindings,
  type MobileReadinessBadgeTone,
  type WorkflowBoardFixNavigation,
  resolveFixPointerNavigation,
} from "./workflowBoard.logic";

function SectionCard(props: { readonly children: React.ReactNode }) {
  return (
    <View className="gap-3 rounded-2xl border border-border bg-card p-4">{props.children}</View>
  );
}

function readinessToneClasses(tone: MobileReadinessBadgeTone): {
  readonly pillClassName: string;
  readonly textClassName: string;
} {
  switch (tone) {
    case "ready":
      return { pillClassName: "bg-subtle-strong", textClassName: "text-primary-text" };
    case "warning":
      return { pillClassName: "bg-warning", textClassName: "text-warning-foreground" };
    case "danger":
      return { pillClassName: "bg-danger", textClassName: "text-danger-foreground" };
    case "muted":
      return { pillClassName: "bg-subtle", textClassName: "text-foreground-muted" };
  }
}

export function HarnessReadinessSummaryCard(props: {
  readonly health: HarnessHealthReport | null;
  readonly contextPack?: ContextPackReport | null | undefined;
  readonly activeHumanGates: ReadonlyArray<HumanGateCategory>;
}) {
  const gt = useGT();
  const messages = useMessages();
  const { health, contextPack, activeHumanGates } = props;

  if (
    health === null &&
    (contextPack === undefined || contextPack === null) &&
    activeHumanGates.length === 0
  ) {
    return null;
  }

  const qualification =
    health !== null ? mobileQualificationSummary(health.qualifications, messages) : null;
  const computational =
    health !== null ? mobileSensorGroupSummary(health.computationalSensors, messages) : null;
  const inferential =
    health !== null ? mobileSensorGroupSummary(health.inferentialSensors, messages) : null;

  return (
    <SectionCard>
      <View className="flex-row items-center justify-between gap-2">
        <Text textRole="headline" className="font-legion-semibold text-foreground">
          <T>Harness readiness</T>
        </Text>
        {health !== null ? (
          <StatusPill
            label={gt("Autonomy: {mode}", {
              mode: mobileAutonomyModeLabel(health.autonomyMode, messages),
            })}
            size="compact"
            pillClassName="bg-subtle-strong"
            textClassName="text-foreground"
          />
        ) : null}
      </View>

      {health !== null &&
      qualification !== null &&
      computational !== null &&
      inferential !== null ? (
        <View className="gap-2">
          <View className="flex-row flex-wrap items-center gap-1.5">
            <StatusPill
              label={gt("Qualification: {status}", { status: qualification.label })}
              size="compact"
              {...readinessToneClasses(qualification.tone)}
            />
            <StatusPill
              label={gt("Computational: {status}", { status: computational.label })}
              size="compact"
              {...readinessToneClasses(computational.tone)}
            />
            <StatusPill
              label={gt("Inferential: {status}", { status: inferential.label })}
              size="compact"
              {...readinessToneClasses(inferential.tone)}
            />
          </View>
          <Text textRole="caption" className="text-foreground-muted">
            <T>
              Canary: <Var>{mobileCanaryStateLabel(health.canary.state, messages)}</Var> · Policy
              overrides: <Var>{health.policyOverrides.length}</Var>
            </T>
          </Text>
        </View>
      ) : null}

      {contextPack !== undefined && contextPack !== null ? (
        <Text textRole="caption" className="text-foreground-secondary">
          <T>
            Context pack: <Var>{contextPack.repoMapLines}</Var> lines (
            <Var>{contextPack.repoMapWithinBudget ? gt("within budget") : gt("over budget")}</Var>)
            · MCP tools: <Var>{contextPack.exposedMcpToolsCount}</Var>
          </T>
        </Text>
      ) : null}

      {activeHumanGates.length > 0 ? (
        <View className="gap-1.5 rounded-xl bg-subtle p-3">
          <Text textRole="caption" className="font-legion-semibold text-warning-foreground">
            <T>Blast-radius human gates</T>
          </Text>
          <View className="flex-row flex-wrap gap-1.5">
            {activeHumanGates.map((gate) => (
              <StatusPill
                key={gate}
                label={mobileHumanGateLabel(gate, messages)}
                size="compact"
                pillClassName="bg-warning"
                textClassName="text-warning-foreground"
              />
            ))}
          </View>
          <Text textRole="caption" className="text-foreground-muted">
            <T>Operator review and explicit confirmation are required for gated scopes.</T>
          </Text>
        </View>
      ) : null}
    </SectionCard>
  );
}

export function SpecInspectSection(props: {
  readonly card: WorkflowCardDetail;
  readonly selectedArtifactKey: string | null;
  readonly onSelectArtifactKey: (key: string | null) => void;
  readonly artifact: WorkflowBoardArtifact | null;
  readonly artifactLoading: boolean;
  readonly artifactError: string | null;
  readonly canApproveSpec: boolean;
  readonly busyAction: string | null;
  readonly onApproveSpec: () => void;
}) {
  const gt = useGT();
  const messages = useMessages();
  const { card } = props;
  const canApprove = canApproveWorkflowBoardSpec({
    detail: card,
    canOperate: props.canApproveSpec,
  });
  const unresolvedCount = card.exploration?.unresolvedIds.length ?? 0;
  const challengeConcerns = card.challengeReceipt?.concerns ?? [];

  return (
    <View className="gap-4">
      <SectionCard>
        <View className="flex-row items-center justify-between gap-2">
          <Text textRole="headline" className="font-legion-semibold text-foreground">
            <T>Spec summary</T>
          </Text>
          <Text textRole="caption" className="text-foreground-muted">
            {workflowBoardSpecApprovalLabel(card.specApprovalStatus, messages)}
          </Text>
        </View>
        <Text textRole="caption" className="text-foreground-muted">
          <T>
            Source: <Var>{card.spec.sourceType}</Var> · Assistance:{" "}
            <Var>{card.spec.assistanceMode}</Var>
          </T>
        </Text>
        <Text textRole="body" className="leading-relaxed text-foreground" selectable>
          {card.spec.brief.trim() !== "" ? card.spec.brief : gt("No spec brief written yet.")}
        </Text>
        {card.specApproval ? (
          <Text textRole="caption" className="text-foreground-muted">
            <T>
              Approved rev <Var>{card.specApproval.revision}</Var> by{" "}
              <Var>{card.specApproval.approvedBy}</Var> at <Var>{card.specApproval.approvedAt}</Var>
            </T>
          </Text>
        ) : null}
        {card.stage === "spec" || card.specApprovalStatus !== "valid" ? (
          <Button
            label={
              props.busyAction === "approve-spec"
                ? gt("Approving…")
                : card.specApprovalStatus === "valid"
                  ? gt("Spec approved")
                  : gt("Approve spec")
            }
            tone="primary"
            icon="checkmark.circle"
            disabled={!canApprove || props.busyAction !== null}
            loading={props.busyAction === "approve-spec"}
            onPress={props.onApproveSpec}
          />
        ) : null}
      </SectionCard>

      {card.spec.preparationObligations ? (
        <WorkflowPreparationInspect
          obligations={card.spec.preparationObligations}
          artifacts={card.spec.preparationObligations.specArtifacts}
        />
      ) : null}

      <SectionCard>
        <Text textRole="headline" className="font-legion-semibold text-foreground">
          {gt("Acceptance criteria ({count})", { count: card.spec.acceptanceCriteria.length })}
        </Text>
        {card.spec.acceptanceCriteria.length === 0 ? (
          <Text textRole="footnote" className="text-foreground-muted">
            <T>No acceptance criteria recorded.</T>
          </Text>
        ) : (
          <View className="gap-2">
            {card.spec.acceptanceCriteria.map((criterion) => (
              <View key={criterion.id} className="rounded-xl bg-subtle p-3">
                <Text textRole="caption" className="font-legion-semibold text-foreground-muted">
                  {criterion.id}
                </Text>
                <Text textRole="footnote" className="mt-1 text-foreground">
                  {criterion.text}
                </Text>
                {criterion.notApplicableWhen ? (
                  <Text textRole="caption" className="mt-1 text-foreground-muted">
                    <T>
                      Does not apply when <Var>{criterion.notApplicableWhen}</Var>
                    </T>
                  </Text>
                ) : null}
              </View>
            ))}
          </View>
        )}
        {card.spec.constraints.length > 0 ? (
          <View className="gap-1.5 pt-1">
            <Text textRole="footnote" className="font-legion-semibold text-foreground-muted">
              <T>Constraints</T>
            </Text>
            {card.spec.constraints.map((constraint) => (
              <Text key={constraint} textRole="footnote" className="text-foreground">
                • {constraint}
              </Text>
            ))}
          </View>
        ) : null}
        {card.spec.sourceRefs.length > 0 ? (
          <View className="gap-1.5 pt-1">
            <Text textRole="footnote" className="font-legion-semibold text-foreground-muted">
              <T>Source references</T>
            </Text>
            {card.spec.sourceRefs.map((ref) => (
              <Text key={ref} textRole="caption" className="text-foreground-secondary" selectable>
                {ref}
              </Text>
            ))}
          </View>
        ) : null}
      </SectionCard>

      {card.exploration !== undefined && card.exploration !== null ? (
        <SectionCard>
          <Text textRole="headline" className="font-legion-semibold text-foreground">
            <T>Guided exploration</T>
          </Text>
          <Text textRole="caption" className="text-foreground-muted">
            <T>
              Round <Var>{card.exploration.roundIndex}</Var> · Unresolved:{" "}
              <Var>{unresolvedCount}</Var>
            </T>
            {card.exploration.paused ? ` · ${gt("Paused")}` : ""}
          </Text>
          {card.exploration.decisions.map((decision) => (
            <View key={decision.id} className="gap-1 rounded-xl bg-subtle p-3">
              <Text textRole="caption" className="font-legion-semibold text-foreground-muted">
                {decision.id} ({decision.status})
              </Text>
              <Text textRole="footnote" className="text-foreground">
                {decision.prompt}
              </Text>
              {decision.followup ? (
                <WorkflowDecisionFollowupSummary record={decision.followup} />
              ) : null}
              {decision.answer ? (
                <Text textRole="footnote" className="text-foreground-secondary">
                  <T>
                    Answer: <Var>{decision.answer}</Var>
                  </T>
                </Text>
              ) : null}
            </View>
          ))}
        </SectionCard>
      ) : null}

      {card.challengeReceipt !== undefined && card.challengeReceipt !== null ? (
        <SectionCard>
          <Text textRole="headline" className="font-legion-semibold text-foreground">
            <T>Bounded challenge</T>
          </Text>
          <Text textRole="caption" className="text-foreground-muted">
            <T>
              Status: <Var>{card.challengeReceipt.status}</Var> · Concerns:{" "}
              <Var>{challengeConcerns.length}</Var>
            </T>
          </Text>
          {challengeConcerns.map((concern) => (
            <View key={concern.id} className="gap-1 rounded-xl bg-subtle p-3">
              <Text textRole="caption" className="font-legion-semibold text-foreground-muted">
                {concern.id} ({concern.disposition})
              </Text>
              <Text textRole="footnote" className="text-foreground">
                {concern.summary}
              </Text>
              {concern.answer ? (
                <Text textRole="caption" className="text-foreground-secondary">
                  <T>
                    Answer: <Var>{concern.answer}</Var>
                  </T>
                </Text>
              ) : null}
              {concern.reason ? (
                <Text textRole="caption" className="text-foreground-secondary">
                  <T>
                    Reason: <Var>{concern.reason}</Var>
                  </T>
                </Text>
              ) : null}
            </View>
          ))}
        </SectionCard>
      ) : null}

      {card.artifactKeys.length > 0 ? (
        <SectionCard>
          <Text textRole="headline" className="font-legion-semibold text-foreground">
            <T>Artifacts</T>
          </Text>
          <View className="flex-row flex-wrap gap-2">
            {card.artifactKeys.map((key) => (
              <Chip
                key={key}
                label={key}
                size="small"
                selected={props.selectedArtifactKey === key}
                onPress={() =>
                  props.onSelectArtifactKey(props.selectedArtifactKey === key ? null : key)
                }
              />
            ))}
          </View>
          {props.selectedArtifactKey !== null ? (
            props.artifactError !== null ? (
              <Notice tone="danger" message={props.artifactError} />
            ) : props.artifactLoading && props.artifact === null ? (
              <Text textRole="footnote" className="text-foreground-muted">
                <T>Loading artifact…</T>
              </Text>
            ) : props.artifact !== null ? (
              <View className="gap-1.5 rounded-xl bg-subtle p-3">
                <Text textRole="caption" className="font-legion-medium text-foreground-muted">
                  {props.artifact.relativePath}
                </Text>
                <Text textRole="caption" className="text-foreground" selectable>
                  {props.artifact.content}
                </Text>
              </View>
            ) : null
          ) : null}
        </SectionCard>
      ) : null}
    </View>
  );
}

export function PlanInspectSection(props: {
  readonly card: WorkflowCardDetail;
  readonly canApprovePlan: boolean;
  readonly busyAction: string | null;
  readonly onApprovePlan: () => void;
}) {
  const gt = useGT();
  const messages = useMessages();
  const { card } = props;
  const plan = card.plan ?? null;
  const lenses = plan?.lenses ?? card.lenses ?? [];
  const alternatives = plan?.alternatives ?? card.alternatives ?? [];
  const selectedAlternativeId = plan?.selectedAlternativeId ?? card.selectedAlternativeId ?? null;
  const selectionRationale = plan?.selectionRationale ?? card.selectionRationale ?? null;
  const strategy = plan?.strategy ?? card.strategy ?? null;
  const strategyRationale = plan?.strategyRationale ?? card.strategyRationale ?? null;
  const strategyMetadata = plan?.strategyMetadata ?? card.strategyMetadata;
  const outcomes = strategyMetadata?.outcomes;
  const probeExit = strategyMetadata?.probeExitCriterion;
  const retirementGate = strategyMetadata?.retirementGate;
  const granularity = plan?.granularity ?? card.granularity ?? null;
  const tasks = plan?.tasks ?? card.tasks ?? [];
  const acMappings = plan?.acMappings ?? card.acMappings ?? [];
  const taskStatuses = workflowBoardTaskStatusMap(card);
  const blockers = collectPlanApprovalBlockers(card);
  const canApprove = canApproveWorkflowBoardPlan({
    detail: card,
    canOperate: props.canApprovePlan,
  });

  return (
    <View className="gap-4">
      {plan?.preparationArtifacts?.length ? (
        <WorkflowPreparationInspect artifacts={plan.preparationArtifacts} />
      ) : null}
      <SectionCard>
        <View className="flex-row items-center justify-between gap-2">
          <Text textRole="headline" className="font-legion-semibold text-foreground">
            <T>Plan summary</T>
          </Text>
          <Text textRole="caption" className="text-foreground-muted">
            {workflowBoardPlanApprovalLabel(card.planApprovalStatus, messages)}
          </Text>
        </View>
        <Text textRole="footnote" className="text-foreground-secondary">
          <T>
            Strategy: <Var>{strategy ?? gt("Unset")}</Var> · Granularity:{" "}
            <Var>{granularity ?? gt("Unset")}</Var>
          </T>
        </Text>
        {strategyRationale ? (
          <Text textRole="footnote" className="text-foreground-muted">
            {strategyRationale}
          </Text>
        ) : null}
        {probeExit ? (
          <View className="gap-1">
            <Text textRole="footnote" className="font-legion-semibold text-foreground">
              <T>Probe exit criterion</T>
            </Text>
            <Text textRole="caption" selectable>
              {strategyMetadata?.probeTaskId} · {probeExit.checkId}
            </Text>
            <Text textRole="caption" className="text-foreground-muted" selectable>
              <T>
                Dependent tasks: <Var>{strategyMetadata?.dependentTaskIds?.join(" · ") ?? ""}</Var>
              </T>
            </Text>
          </View>
        ) : null}
        {retirementGate ? (
          <View className="gap-1">
            <Text textRole="footnote" className="font-legion-semibold text-foreground">
              <T>Retirement evidence</T>
            </Text>
            <Text textRole="caption" selectable>
              <T>
                Retirement tasks:{" "}
                <Var>{strategyMetadata?.retirementTaskIds?.join(" · ") ?? ""}</Var>
              </T>
            </Text>
            {retirementGate.taskChecks.map((item) => (
              <Text
                key={item.taskId}
                textRole="caption"
                className="text-foreground-muted"
                selectable
              >
                {item.taskId} · {item.checkId}
              </Text>
            ))}
            {retirementGate.prerequisiteInputs.map((item) => (
              <Text key={item.path} textRole="caption" className="text-foreground-muted" selectable>
                {item.path} · {item.digest}
              </Text>
            ))}
          </View>
        ) : null}
        {outcomes != null ? (
          <View className="gap-2">
            <Text textRole="footnote" className="font-legion-semibold text-foreground">
              <T>Planned outcomes</T>
            </Text>
            {outcomes.map((outcome) => (
              <View key={outcome.id} className="gap-1 rounded-xl bg-subtle p-3">
                <Text textRole="footnote" className="text-foreground" selectable>
                  {outcome.id} · {outcome.statement}
                </Text>
                <Text textRole="caption" className="text-foreground-muted" selectable>
                  <T>Acceptance criterion references</T>: {outcome.criterionIds.join(" · ")}
                </Text>
                <Text textRole="caption" className="text-foreground-muted" selectable>
                  <T>Task references</T>: {outcome.taskIds.join(" · ")}
                </Text>
              </View>
            ))}
          </View>
        ) : null}
        {plan?.requiredPreventiveControls?.length ? (
          <View className="gap-1">
            <Text textRole="footnote" className="font-legion-semibold text-foreground">
              <T>Required network denial</T>
            </Text>
            {plan.requiredPreventiveControls.map((control) => (
              <Text
                key={control.stage === "check" ? `check:${control.checkId}` : control.stage}
                textRole="caption"
                selectable
              >
                {control.stage === "check" ? (
                  <T>
                    Check <Var>{control.checkId}</Var>
                  </T>
                ) : control.stage === "execute" ? (
                  <T>Execute</T>
                ) : (
                  <T>Review</T>
                )}
              </Text>
            ))}
          </View>
        ) : null}
        {plan?.exclusiveResources?.length ? (
          <View className="gap-1">
            <Text textRole="footnote" className="font-legion-semibold text-foreground">
              <T>Exclusive resources</T>
            </Text>
            {plan.exclusiveResources.map((resource) => (
              <Text
                key={JSON.stringify([resource.taskId, resource.kind, resource.key])}
                textRole="caption"
                selectable
              >
                {resource.taskId} · {resource.kind}/{resource.key}
              </Text>
            ))}
          </View>
        ) : null}
        {selectedAlternativeId ? (
          <Text textRole="footnote" className="text-foreground">
            <T>
              Selected alternative: <Var>{selectedAlternativeId}</Var>
            </T>
            {selectionRationale ? ` (${selectionRationale})` : ""}
          </Text>
        ) : null}
        {card.planApproval ? (
          <Text textRole="caption" className="text-foreground-muted">
            <T>
              Approved rev <Var>{card.planApproval.revision}</Var> by{" "}
              <Var>{card.planApproval.approvedBy}</Var>
            </T>
          </Text>
        ) : null}
        {blockers.length > 0 && card.planApprovalStatus !== "valid" ? (
          <View className="gap-1 rounded-xl bg-subtle p-3">
            <Text textRole="caption" className="font-legion-semibold text-foreground">
              <T>Remaining Plan approval gates</T>
            </Text>
            {blockers.map((code) => (
              <Text key={code} textRole="caption" className="text-foreground-muted">
                • {mobilePlanApprovalBlockerMessage(code, messages)}
              </Text>
            ))}
          </View>
        ) : null}
        {card.stage === "plan" || card.planApprovalStatus !== "valid" ? (
          <Button
            label={
              props.busyAction === "approve-plan"
                ? gt("Approving…")
                : card.planApprovalStatus === "valid"
                  ? gt("Plan approved")
                  : gt("Approve plan")
            }
            tone="primary"
            icon="checkmark.circle"
            disabled={!canApprove || props.busyAction !== null}
            loading={props.busyAction === "approve-plan"}
            onPress={props.onApprovePlan}
          />
        ) : null}
      </SectionCard>

      <SectionCard>
        <Text textRole="headline" className="font-legion-semibold text-foreground">
          <T>Design lenses</T>
        </Text>
        {WORKFLOW_BOARD_PLAN_LENSES.map((lens) => {
          const entry = lenses.find((candidate) => candidate.lens === lens);
          return (
            <View key={lens} className="gap-1 rounded-xl bg-subtle p-3">
              <Text textRole="caption" className="font-legion-semibold text-foreground">
                {lens}:{" "}
                {entry?.applicable === true
                  ? gt("Applicable")
                  : entry?.applicable === false
                    ? gt("Not applicable")
                    : gt("Undecided")}
              </Text>
              {entry?.summary ? (
                <Text textRole="caption" className="text-foreground-secondary">
                  {entry.summary}
                </Text>
              ) : entry?.reason ? (
                <Text textRole="caption" className="text-foreground-muted">
                  {entry.reason}
                </Text>
              ) : null}
            </View>
          );
        })}
      </SectionCard>

      {alternatives.length > 0 ? (
        <SectionCard>
          <Text textRole="headline" className="font-legion-semibold text-foreground">
            <T>Compared alternatives</T>
          </Text>
          {alternatives.map((alt) => (
            <View key={alt.id} className="gap-1 rounded-xl bg-subtle p-3">
              <Text textRole="footnote" className="font-legion-semibold text-foreground">
                {alt.title} ({alt.id})
                {selectedAlternativeId === alt.id ? ` · ${gt("Selected")}` : ""}
              </Text>
              <Text textRole="caption" className="text-foreground-secondary">
                {alt.summary}
              </Text>
              <Text textRole="caption" className="text-foreground-muted">
                <T>
                  Tradeoffs: <Var>{alt.tradeoffs}</Var>
                </T>
              </Text>
            </View>
          ))}
        </SectionCard>
      ) : null}

      <SectionCard>
        <Text textRole="headline" className="font-legion-semibold text-foreground">
          {gt("Task contracts ({count})", { count: tasks.length })}
        </Text>
        {tasks.length === 0 ? (
          <Text textRole="footnote" className="text-foreground-muted">
            <T>No tasks defined yet.</T>
          </Text>
        ) : (
          tasks.map((task) => {
            const status = taskStatuses.get(task.taskId) ?? task.status ?? "todo";
            const parentId = task.parentId;
            return (
              <View key={task.taskId} className="gap-1 rounded-xl bg-subtle p-3">
                <View className="flex-row items-center justify-between gap-2">
                  <Text textRole="footnote" className="font-legion-semibold text-foreground">
                    {task.taskId}: {task.title}
                  </Text>
                  <Text textRole="caption" className="text-foreground-muted">
                    {status}
                  </Text>
                </View>
                {parentId ? (
                  <Text textRole="caption" className="text-foreground-muted" selectable>
                    <T>
                      Parent task: <Var>{parentId}</Var>
                    </T>
                  </Text>
                ) : null}
                <Text textRole="caption" className="text-foreground-secondary" selectable>
                  <T>
                    Allowed: <Var>{task.filesAllowed.join(", ")}</Var>
                  </T>
                </Text>
                <Text textRole="caption" className="text-foreground-secondary" selectable>
                  <T>
                    Testing method:{" "}
                    <Var>
                      {task.testingMethod === "test-first"
                        ? gt("Test-first")
                        : task.testingMethod === "regression-first"
                          ? gt("Regression-first")
                          : gt("Existing checks")}
                    </Var>
                  </T>
                </Text>
                {task.testingIntent?.behavior ? (
                  <Text textRole="caption" selectable>
                    <T>
                      Behavior to test: <Var>{task.testingIntent.behavior}</Var>
                    </T>
                  </Text>
                ) : null}
                {task.testingIntent?.testInterface ? (
                  <Text textRole="caption" selectable>
                    <T>
                      Test interface: <Var>{task.testingIntent.testInterface}</Var>
                    </T>
                  </Text>
                ) : null}
                {task.testingIntent?.orderEvidence ? (
                  <View className="gap-1">
                    <Text textRole="caption" className="text-foreground">
                      <T>Ordered native check evidence</T>
                    </Text>
                    <Text textRole="caption" className="text-foreground-muted" selectable>
                      {task.testingIntent.orderEvidence.checkId}
                    </Text>
                    <Text textRole="caption" className="text-foreground-muted" selectable>
                      <T>
                        Test files:{" "}
                        <Var>{task.testingIntent.orderEvidence.testPaths.join(" · ")}</Var>
                      </T>
                    </Text>
                    <Text textRole="caption" className="text-foreground-muted" selectable>
                      <T>
                        Implementation files:{" "}
                        <Var>
                          {task.testingIntent.orderEvidence.implementationPaths.join(" · ")}
                        </Var>
                      </T>
                    </Text>
                  </View>
                ) : null}
                {task.testingLimitations ? (
                  <Text textRole="caption" selectable>
                    <T>
                      Testing limitations: <Var>{task.testingLimitations}</Var>
                    </T>
                  </Text>
                ) : null}
                {task.requiredOutputs?.length ? (
                  <View className="gap-1">
                    <Text textRole="caption">
                      <T>New or changed outputs</T>
                    </Text>
                    {task.requiredOutputs.map(({ path, content }) => (
                      <Text key={path} textRole="caption" selectable>
                        {path}
                        {content === "nonempty" ? (
                          <>
                            {" "}
                            · <T>Nonempty</T>
                          </>
                        ) : null}
                      </Text>
                    ))}
                  </View>
                ) : null}
                {(task.dependsOn?.length ?? 0) > 0 ? (
                  <Text textRole="caption" className="text-foreground-muted">
                    <T>
                      Depends on: <Var>{task.dependsOn?.join(", ") ?? ""}</Var>
                    </T>
                  </Text>
                ) : null}
              </View>
            );
          })
        )}
      </SectionCard>

      <SectionCard>
        <Text textRole="headline" className="font-legion-semibold text-foreground">
          {gt("Criterion evidence mappings ({count})", { count: acMappings.length })}
        </Text>
        {acMappings.length === 0 ? (
          <Text textRole="footnote" className="text-foreground-muted">
            <T>No criterion evidence mappings yet.</T>
          </Text>
        ) : (
          acMappings.map((mapping) => (
            <View key={mapping.criterionId} className="gap-1 rounded-xl bg-subtle p-3">
              <Text textRole="caption" className="font-legion-semibold text-foreground">
                {mapping.criterionId} · {mapping.method}
              </Text>
              {mapping.checkIds && mapping.checkIds.length > 0 ? (
                <Text textRole="caption" className="text-foreground-secondary">
                  <T>
                    Checks: <Var>{mapping.checkIds.join(", ")}</Var>
                  </T>
                </Text>
              ) : null}
              {mapping.procedure ? (
                <Text textRole="caption" className="text-foreground-secondary">
                  {mapping.procedure}
                </Text>
              ) : null}
              {mapping.externalRef ? (
                <Text textRole="caption" className="text-foreground-muted">
                  {mapping.externalRef}
                </Text>
              ) : null}
            </View>
          ))
        )}
      </SectionCard>
    </View>
  );
}

export function DiffSummaryCard(props: {
  readonly cardDiff: WorkflowBoardGetCardDiffResult | null;
  readonly loading: boolean;
  readonly error: string | null;
  readonly onRefresh: () => void;
}) {
  const gt = useGT();
  const [expandedFile, setExpandedFile] = useState<string | null>(null);

  return (
    <SectionCard>
      <View className="flex-row items-center justify-between gap-2">
        <Text textRole="headline" className="font-legion-semibold text-foreground">
          <T>Worktree diff</T>
        </Text>
        <Button label={gt("Refresh diff")} size="compact" tone="text" onPress={props.onRefresh} />
      </View>
      {props.error !== null ? <Notice tone="danger" message={props.error} /> : null}
      {props.loading && props.cardDiff === null ? (
        <Text textRole="footnote" className="text-foreground-muted">
          <T>Loading diff…</T>
        </Text>
      ) : props.cardDiff === null ? (
        <Text textRole="footnote" className="text-foreground-muted">
          <T>No diff recorded yet.</T>
        </Text>
      ) : (
        <View className="gap-2">
          {props.cardDiff.worktreePath ? (
            <Text textRole="caption" className="text-foreground-muted" selectable>
              {props.cardDiff.worktreePath}
            </Text>
          ) : null}
          {props.cardDiff.files.length === 0 ? (
            <Text textRole="footnote" className="text-foreground-muted">
              <T>Working tree is clean.</T>
            </Text>
          ) : (
            props.cardDiff.files.map((file) => {
              const isOpen = expandedFile === file.path;
              return (
                <View key={file.path} className="gap-1.5 rounded-xl bg-subtle p-3">
                  <View className="flex-row items-center justify-between gap-2">
                    <Text
                      textRole="caption"
                      className="min-w-0 flex-1 font-legion-medium text-foreground"
                      selectable
                    >
                      {file.path}
                    </Text>
                    <Text textRole="caption" className="text-foreground-muted">
                      +{file.additions} / -{file.deletions}
                    </Text>
                  </View>
                  <Text textRole="caption" className="text-foreground-muted">
                    {file.changeType}
                    {file.contractStatus ? ` · ${file.contractStatus}` : ""}
                  </Text>
                  {file.patch ? (
                    <Button
                      label={isOpen ? gt("Hide patch") : gt("Show patch")}
                      size="compact"
                      tone="text"
                      onPress={() => setExpandedFile(isOpen ? null : file.path)}
                    />
                  ) : null}
                  {isOpen && file.patch ? (
                    <Text textRole="caption" className="text-foreground-secondary" selectable>
                      {file.patch}
                    </Text>
                  ) : null}
                </View>
              );
            })
          )}
        </View>
      )}
    </SectionCard>
  );
}

const DISPOSITIONS: readonly WorkflowBoardFindingResolveDisposition[] = [
  "fix",
  "accept_risk",
  "dismiss",
  "defer",
];

export function ExecuteInspectSection(props: {
  readonly card: WorkflowCardDetail;
  readonly harnessHealth?: HarnessHealthReport | null | undefined;
  readonly cardDiff: WorkflowBoardGetCardDiffResult | null;
  readonly cardDiffLoading: boolean;
  readonly cardDiffError: string | null;
  readonly onRefreshDiff: () => void;
  readonly canRetryStep: boolean;
  readonly changeDispositionAvailable: boolean;
  readonly canResolveFinding: boolean;
  readonly reviewRemediationAvailable?: boolean;
  readonly remediationKnown?: boolean;
  readonly managedFindingIds?: readonly string[];
  readonly canOpenThread: boolean;
  readonly busyAction: string | null;
  readonly onOpenThread: (threadId: WorkflowCardDetail["activeThreadId"]) => void;
  readonly onRetryStep: (
    stepKind: "task" | "check" | "review" | "stage",
    targetId?: string,
  ) => void;
  readonly onCompleteWithoutChanges: (taskId: string) => void;
  readonly onRecordDefect: (stepKind: "task" | "check", targetId: string) => void;
  readonly onResolveFinding: (input: {
    readonly findingId: string;
    readonly disposition: WorkflowBoardFindingResolveDisposition;
    readonly reason: string;
  }) => void;
}) {
  const gt = useGT();
  const messages = useMessages();
  const { card } = props;
  const recovery = workflowBoardRecoverySummary(card);
  const currentSnapshotDigest =
    card.shipReadiness?.productSnapshotDigest ?? props.cardDiff?.productSnapshotDigest ?? null;
  const taskExecutions = card.taskExecutions ?? [];
  const contractReports = card.fileContractReports ?? [];
  const checkReceipts = card.checkReceipts ?? [];
  const reviewReport = card.reviewReport ?? null;
  const unresolvedFindings = workflowBoardUnresolvedFindings(card);
  const canRecordDefect =
    props.changeDispositionAvailable &&
    props.canRetryStep &&
    card.specApprovalStatus === "valid" &&
    card.planApprovalStatus === "valid" &&
    card.status !== "paused" &&
    card.status !== "completed" &&
    card.deliveryStatus !== "shipped";

  const [findingDrafts, setFindingDrafts] = useState<
    Readonly<
      Record<
        string,
        { readonly disposition: WorkflowBoardFindingResolveDisposition; readonly reason: string }
      >
    >
  >({});

  const draftFor = (findingId: string) =>
    findingDrafts[findingId] ?? { disposition: "fix" as const, reason: "" };

  return (
    <View className="gap-4">
      <WorkflowAssuranceProfiles profiles={card.assuranceProfiles ?? []} />
      {recovery.requiresReconciliation &&
      (recovery.workspaceGap === null ||
        recovery.pendingJournalEntries.length > 0 ||
        recovery.detectedExternalEdits.length > 0) ? (
        <SectionCard>
          <Text textRole="headline" className="font-legion-semibold text-warning-foreground">
            <T>Recovery and external edit reconciliation</T>
          </Text>
          <Text textRole="footnote" className="text-foreground">
            <T>
              Pending journal entries: <Var>{recovery.incompleteJournalCount}</Var> · Detected
              external edits: <Var>{recovery.detectedExternalEdits.length}</Var>
            </T>
          </Text>
          {recovery.pendingJournalEntries.map((entry) => (
            <View key={entry.id} className="rounded-xl bg-subtle p-3">
              <Text textRole="caption" className="font-legion-medium text-foreground" selectable>
                {entry.targetPath}
              </Text>
              {entry.lastError ? (
                <Text textRole="footnote" className="text-foreground" selectable>
                  {entry.lastError}
                </Text>
              ) : null}
            </View>
          ))}
          {recovery.detectedExternalEdits.map((edit) => (
            <View key={edit.id} className="rounded-xl bg-subtle p-3">
              <Text textRole="caption" className="font-legion-medium text-foreground" selectable>
                {edit.relativePath}
              </Text>
              <Text textRole="caption" className="text-foreground-muted">
                {edit.summary}
              </Text>
            </View>
          ))}
        </SectionCard>
      ) : null}

      <SectionCard>
        <View className="flex-row items-center justify-between gap-2">
          <Text textRole="headline" className="font-legion-semibold text-foreground">
            {gt("Task executions ({count})", { count: taskExecutions.length })}
          </Text>
          {props.canRetryStep &&
          card.stage === "execute" &&
          card.status !== "paused" &&
          card.status !== "completed" ? (
            <Button
              label={gt("Retry stage")}
              size="compact"
              tone="secondary"
              disabled={props.busyAction !== null}
              loading={props.busyAction === "retry:stage"}
              onPress={() => props.onRetryStep("stage")}
            />
          ) : null}
        </View>
        {taskExecutions.length === 0 ? (
          <Text textRole="footnote" className="text-foreground-muted">
            <T>No task executions started yet.</T>
          </Text>
        ) : (
          taskExecutions.map((exec) => (
            <View key={exec.taskId} className="gap-2 rounded-xl bg-subtle p-3">
              <View className="flex-row items-center justify-between gap-2">
                <Text textRole="footnote" className="font-legion-semibold text-foreground">
                  {exec.taskId} ·{" "}
                  <T>
                    Attempt <Var>{exec.attempt}</Var>
                  </T>
                </Text>
                <Text textRole="caption" className="text-foreground-muted">
                  {exec.status}
                </Text>
              </View>
              {exec.lastError ? (
                <Text textRole="caption" className="text-danger-foreground">
                  {exec.lastError}
                </Text>
              ) : null}
              <View className="flex-row flex-wrap gap-2">
                {exec.threadId !== null && props.canOpenThread ? (
                  <Button
                    label={gt("Open thread")}
                    size="compact"
                    tone="secondary"
                    icon="text.bubble"
                    onPress={() => props.onOpenThread(exec.threadId)}
                  />
                ) : null}
                {props.canRetryStep &&
                (exec.status === "failed" || exec.status === "blocked") &&
                card.status !== "paused" &&
                card.status !== "completed" ? (
                  <Button
                    label={gt("Retry task")}
                    size="compact"
                    tone="secondary"
                    icon="arrow.clockwise"
                    disabled={props.busyAction !== null}
                    loading={props.busyAction === `retry:task:${exec.taskId}`}
                    onPress={() => props.onRetryStep("task", exec.taskId)}
                  />
                ) : null}
                {props.canRetryStep &&
                exec.noChanges === true &&
                card.status !== "paused" &&
                card.status !== "completed" ? (
                  <Button
                    label={gt("Complete without changes")}
                    size="compact"
                    tone="secondary"
                    disabled={props.busyAction !== null}
                    loading={props.busyAction === `complete:task:${exec.taskId}`}
                    onPress={() => props.onCompleteWithoutChanges(exec.taskId)}
                  />
                ) : null}
                {canRecordDefect && (exec.status === "failed" || exec.status === "blocked") ? (
                  <Button
                    label={gt("Record defect")}
                    size="compact"
                    tone="secondary"
                    disabled={props.busyAction !== null}
                    onPress={() => props.onRecordDefect("task", exec.taskId)}
                  />
                ) : null}
              </View>
            </View>
          ))
        )}
      </SectionCard>

      {contractReports.length > 0 ? (
        <SectionCard>
          <Text textRole="headline" className="font-legion-semibold text-foreground">
            <T>File contract validation</T>
          </Text>
          {contractReports.map((report) => (
            <View
              key={`${report.taskId}:${report.updatedAt}`}
              className="gap-1 rounded-xl bg-subtle p-3"
            >
              <Text textRole="footnote" className="font-legion-semibold text-foreground">
                {report.taskId} · {report.status}
              </Text>
              {report.blockingReason ? (
                <Text textRole="caption" className="text-danger-foreground">
                  {report.blockingReason}
                </Text>
              ) : null}
              {report.unexpectedFiles.length > 0 ? (
                <Text textRole="caption" className="text-warning-foreground" selectable>
                  <T>
                    Unexpected: <Var>{report.unexpectedFiles.join(", ")}</Var>
                  </T>
                </Text>
              ) : null}
              {report.forbiddenFiles.length > 0 ? (
                <Text textRole="caption" className="text-danger-foreground" selectable>
                  <T>
                    Forbidden: <Var>{report.forbiddenFiles.join(", ")}</Var>
                  </T>
                </Text>
              ) : null}
            </View>
          ))}
        </SectionCard>
      ) : null}

      {props.harnessHealth !== undefined &&
      props.harnessHealth !== null &&
      (props.harnessHealth.computationalSensors.length > 0 ||
        props.harnessHealth.inferentialSensors.length > 0) ? (
        <SectionCard>
          <Text textRole="headline" className="font-legion-semibold text-foreground">
            <T>Dual sensor readiness</T>
          </Text>
          {props.harnessHealth.computationalSensors.map((sensor) => (
            <View key={`comp:${sensor.sensorId}`} className="gap-1 rounded-xl bg-subtle p-3">
              <View className="flex-row items-center justify-between gap-2">
                <Text textRole="footnote" className="font-legion-semibold text-foreground">
                  {sensor.label}
                </Text>
                <Text textRole="caption" className="text-foreground-muted">
                  <T>Computational</T> · {sensor.status}
                </Text>
              </View>
              {sensor.detail ? (
                <Text textRole="caption" className="text-foreground-secondary">
                  {sensor.detail}
                </Text>
              ) : null}
            </View>
          ))}
          {props.harnessHealth.inferentialSensors.map((sensor) => (
            <View key={`inf:${sensor.sensorId}`} className="gap-1 rounded-xl bg-subtle p-3">
              <View className="flex-row items-center justify-between gap-2">
                <Text textRole="footnote" className="font-legion-semibold text-foreground">
                  {sensor.label}
                </Text>
                <Text textRole="caption" className="text-foreground-muted">
                  <T>Inferential</T> · {sensor.status}
                </Text>
              </View>
              {sensor.detail ? (
                <Text textRole="caption" className="text-foreground-secondary">
                  {sensor.detail}
                </Text>
              ) : null}
            </View>
          ))}
        </SectionCard>
      ) : null}

      <SectionCard>
        <Text textRole="headline" className="font-legion-semibold text-foreground">
          {gt("Planned checks ({count})", { count: checkReceipts.length })}
        </Text>
        {checkReceipts.length === 0 ? (
          <Text textRole="footnote" className="text-foreground-muted">
            <T>No planned checks recorded yet.</T>
          </Text>
        ) : (
          checkReceipts.map((receipt) => {
            const stale = isCheckReceiptStale(receipt, currentSnapshotDigest);
            return (
              <View key={receipt.checkId} className="gap-2 rounded-xl bg-subtle p-3">
                <View className="flex-row items-center justify-between gap-2">
                  <Text textRole="footnote" className="font-legion-semibold text-foreground">
                    {receipt.checkId}
                  </Text>
                  <Text
                    textRole="caption"
                    className={
                      receipt.status === "failed"
                        ? "font-legion-medium text-danger-foreground"
                        : stale
                          ? "font-legion-medium text-warning-foreground"
                          : "text-foreground-muted"
                    }
                  >
                    {workflowBoardCheckStatusLabel(receipt.status, messages)}
                    {stale && receipt.status !== "stale" ? ` (${gt("Stale")})` : ""}
                  </Text>
                </View>
                <Text textRole="caption" className="text-foreground-secondary" selectable>
                  {receipt.argv.join(" ")}
                </Text>
                {receipt.immutableInput ? (
                  <>
                    <Text textRole="caption" className="text-foreground-secondary" selectable>
                      <T>Read-only candidate file</T> · {receipt.immutableInput.path} ·{" "}
                      {receipt.immutableInput.digest}
                    </Text>
                    <Text textRole="caption" className="text-foreground-muted" selectable>
                      <T>Sandbox digest</T> · {receipt.immutableInput.sandboxDigest}
                    </Text>
                  </>
                ) : null}
                {receipt.stderrExcerpt ? (
                  <Text textRole="caption" className="text-danger-foreground" selectable>
                    {receipt.stderrExcerpt}
                  </Text>
                ) : null}
                {props.canRetryStep &&
                card.status !== "paused" &&
                card.status !== "completed" &&
                (receipt.status === "failed" ||
                  receipt.status === "stale" ||
                  receipt.status === "pending" ||
                  stale) ? (
                  <Button
                    label={receipt.status === "pending" ? gt("Run check") : gt("Retry check")}
                    size="compact"
                    tone="secondary"
                    icon="arrow.clockwise"
                    disabled={props.busyAction !== null}
                    loading={props.busyAction === `retry:check:${receipt.checkId}`}
                    onPress={() => props.onRetryStep("check", receipt.checkId)}
                  />
                ) : null}
                {canRecordDefect && receipt.status !== "historical" ? (
                  <Button
                    label={gt("Record defect")}
                    size="compact"
                    tone="secondary"
                    disabled={props.busyAction !== null}
                    onPress={() => props.onRecordDefect("check", receipt.checkId)}
                  />
                ) : null}
              </View>
            );
          })
        )}
      </SectionCard>

      <SectionCard>
        <Text textRole="headline" className="font-legion-semibold text-foreground">
          <T>Independent review</T>
        </Text>
        {reviewReport === null ? (
          <Text textRole="footnote" className="text-foreground-muted">
            <T>No independent review recorded yet.</T>
          </Text>
        ) : (
          <View className="gap-2.5">
            <View className="flex-row items-center justify-between gap-2">
              <Text textRole="footnote" className="font-legion-semibold text-foreground">
                {workflowBoardReviewVerdictLabel(reviewReport.verdict, messages)}
              </Text>
              <Text textRole="caption" className="text-foreground-muted">
                {reviewReport.status}
                {isReviewReportStale(reviewReport, currentSnapshotDigest)
                  ? ` · ${gt("Stale")}`
                  : ""}
              </Text>
            </View>
            {reviewReport.summary ? (
              <Text textRole="footnote" className="text-foreground-secondary">
                {reviewReport.summary}
              </Text>
            ) : null}
            <View className="flex-row flex-wrap gap-2">
              {reviewReport.threadId !== null && props.canOpenThread ? (
                <Button
                  label={gt("Open Review thread")}
                  size="compact"
                  tone="secondary"
                  icon="text.bubble"
                  onPress={() => props.onOpenThread(reviewReport.threadId)}
                />
              ) : null}
              {props.canRetryStep &&
              (reviewReport.status === "failed" || reviewReport.verdict === "failed") &&
              card.status !== "paused" &&
              card.status !== "completed" ? (
                <Button
                  label={gt("Retry review")}
                  size="compact"
                  tone="secondary"
                  icon="arrow.clockwise"
                  disabled={props.busyAction !== null}
                  loading={props.busyAction === "retry:review"}
                  onPress={() => props.onRetryStep("review")}
                />
              ) : null}
            </View>
            {reviewReport.findings.length > 0 ? (
              <Text textRole="footnote" className="font-legion-medium text-foreground">
                {gt("Findings ({open} unresolved / {total} total)", {
                  open: unresolvedFindings.length,
                  total: reviewReport.findings.length,
                })}
              </Text>
            ) : null}
            {reviewReport.findings.map((finding) => {
              const draft = draftFor(finding.id);
              const isOpen =
                finding.status === "open" ||
                (finding.status === undefined && finding.disposition === "unresolved");
              return (
                <View key={finding.id} className="gap-2 rounded-xl bg-subtle p-3">
                  <Text textRole="caption" className="font-legion-semibold text-foreground-muted">
                    {finding.severity} · {finding.disposition}
                    {finding.file ? ` · ${finding.file}` : ""}
                  </Text>
                  <Text textRole="footnote" className="text-foreground">
                    {finding.message}
                  </Text>
                  {finding.resolutionNote ? (
                    <Text textRole="caption" className="text-foreground-secondary">
                      {finding.resolutionNote}
                    </Text>
                  ) : null}
                  {isOpen &&
                  props.reviewRemediationAvailable &&
                  (!props.remediationKnown || props.managedFindingIds?.includes(finding.id)) ? (
                    <Text textRole="footnote">
                      {props.managedFindingIds?.includes(finding.id) ? (
                        <T>Use the native remediation record for this tracked finding.</T>
                      ) : (
                        <T>Inspect native remediation before resolving this finding.</T>
                      )}
                    </Text>
                  ) : null}
                  {isOpen &&
                  props.canResolveFinding &&
                  card.status !== "completed" &&
                  (!props.reviewRemediationAvailable ||
                    (props.remediationKnown && !props.managedFindingIds?.includes(finding.id))) ? (
                    <View className="gap-2 pt-1">
                      <View className="flex-row flex-wrap gap-1.5">
                        {DISPOSITIONS.map((disp) => (
                          <Chip
                            key={disp}
                            size="small"
                            label={mobileFindingDispositionLabel(disp, messages)}
                            selected={draft.disposition === disp}
                            onPress={() =>
                              setFindingDrafts((current) => ({
                                ...current,
                                [finding.id]: { ...draft, disposition: disp },
                              }))
                            }
                          />
                        ))}
                      </View>
                      <AppTextInput
                        accessibilityLabel={gt("Finding resolution reason")}
                        placeholder={
                          draft.disposition === "dismiss" || draft.disposition === "accept_risk"
                            ? gt("Reason required for Dismiss or Accept risk")
                            : gt("Optional note")
                        }
                        value={draft.reason}
                        onChangeText={(reason) =>
                          setFindingDrafts((current) => ({
                            ...current,
                            [finding.id]: { ...draft, reason },
                          }))
                        }
                      />
                      <Button
                        label={gt("Resolve finding")}
                        size="compact"
                        tone="secondary"
                        disabled={props.busyAction !== null}
                        loading={props.busyAction === `finding:${finding.id}`}
                        onPress={() =>
                          props.onResolveFinding({
                            findingId: finding.id,
                            disposition: draft.disposition,
                            reason: draft.reason,
                          })
                        }
                      />
                    </View>
                  ) : null}
                </View>
              );
            })}
          </View>
        )}
      </SectionCard>

      <DiffSummaryCard
        cardDiff={props.cardDiff}
        loading={props.cardDiffLoading}
        error={props.cardDiffError}
        onRefresh={props.onRefreshDiff}
      />
    </View>
  );
}

const VERDICTS: readonly WorkflowBoardManualAcceptanceVerdict[] = [
  "pass",
  "fail",
  "not-applicable",
];

export function ShipInspectSection(props: {
  readonly card: WorkflowCardDetail;
  readonly activeHumanGates?: ReadonlyArray<HumanGateCategory> | undefined;
  readonly cardDiff: WorkflowBoardGetCardDiffResult | null;
  readonly cardDiffLoading: boolean;
  readonly cardDiffError: string | null;
  readonly onRefreshDiff: () => void;
  readonly canRecordAcceptance: boolean;
  readonly canApproveDelivery: boolean;
  readonly busyAction: string | null;
  readonly onRecordAcceptance: (input: {
    readonly criterionId: string;
    readonly verdict: WorkflowBoardManualAcceptanceVerdict;
    readonly note: string;
    readonly evidenceRef: string;
    readonly boundary: WorkflowBoardAcceptanceBoundary | null;
    readonly applicabilityObservation: string;
  }) => void;
  readonly onApproveDelivery: (note: string) => void;
  readonly onNavigateToFix: (target: WorkflowBoardFixNavigation) => void;
}) {
  const gt = useGT();
  const messages = useMessages();
  const { card } = props;
  const shipped = isWorkflowBoardCardShipped(card);
  const closed = shipped || card.status === "completed";
  const currentSnapshotDigest =
    card.shipReadiness?.productSnapshotDigest ?? props.cardDiff?.productSnapshotDigest ?? null;
  const blockers = card.shipReadiness?.blockers ?? [];
  const observationsByCriterion = new Map(
    (card.acObservations ?? []).map((obs) => [obs.criterionId, obs]),
  );
  const deliveryReceipt = card.deliveryReceipt ?? card.shipReadiness?.deliveryReceipt ?? null;
  const canApprove = canApproveWorkflowBoardDelivery({
    detail: card,
    canOperate: props.canApproveDelivery,
  });

  const [deliveryNote, setDeliveryNote] = useState("");
  const [acDrafts, setAcDrafts] = useState<
    Readonly<
      Record<
        string,
        {
          readonly selectionId: string | undefined;
          readonly verdict: WorkflowBoardManualAcceptanceVerdict;
          readonly note: string;
          readonly evidenceRef: string;
          readonly boundary: WorkflowBoardAcceptanceBoundary | null;
          readonly applicabilityObservation: string;
        }
      >
    >
  >({});

  const staleDraftIds = Object.keys(acDrafts).filter(
    (id) => acDrafts[id]?.selectionId !== currentAcceptanceMethodSelection(card, id)?.selectionId,
  );
  if (staleDraftIds.length > 0) {
    setAcDrafts(
      Object.fromEntries(Object.entries(acDrafts).filter(([id]) => !staleDraftIds.includes(id))),
    );
  }

  const draftForCriterion = (criterionId: string) => {
    const existing = acDrafts[criterionId];
    if (
      existing !== undefined &&
      existing.selectionId === currentAcceptanceMethodSelection(card, criterionId)?.selectionId
    )
      return existing;
    const obs = observationsByCriterion.get(criterionId);
    return {
      selectionId: currentAcceptanceMethodSelection(card, criterionId)?.selectionId,
      verdict:
        obs?.status === "fail"
          ? ("fail" as const)
          : obs?.status === "not_applicable"
            ? ("not-applicable" as const)
            : ("pass" as const),
      note: obs?.observationNote ?? "",
      evidenceRef: obs?.evidenceRef ?? "",
      boundary: null,
      applicabilityObservation: "",
    };
  };

  return (
    <View className="gap-4">
      <SectionCard>
        <View className="flex-row items-center justify-between gap-2">
          <Text textRole="headline" className="font-legion-semibold text-foreground">
            <T>Acceptance readiness</T>
          </Text>
          <Text textRole="caption" className="text-foreground-muted">
            {workflowBoardDeliveryStatusLabel(
              card.shipReadiness?.status ?? card.deliveryStatus,
              messages,
            )}
          </Text>
        </View>
        {blockers.length === 0
          ? (!closed || shipped) && (
              <Text textRole="footnote" className="text-foreground-secondary">
                {shipped
                  ? gt("This change has been accepted.")
                  : gt("No acceptance blockers remain.")}
              </Text>
            )
          : blockers.map((blocker) => (
              <View key={blocker.id} className="gap-2 rounded-xl bg-subtle p-3">
                <Text textRole="caption" className="font-legion-semibold text-danger-foreground">
                  {blocker.kind}
                </Text>
                <Text textRole="footnote" className="text-foreground">
                  {blocker.message}
                </Text>
                <Button
                  label={gt("Go to fix")}
                  size="compact"
                  tone="secondary"
                  onPress={() =>
                    props.onNavigateToFix(resolveFixPointerNavigation(blocker.pointer))
                  }
                />
              </View>
            ))}

        {props.activeHumanGates && props.activeHumanGates.length > 0 ? (
          <View className="gap-1.5 rounded-xl bg-subtle p-3">
            <Text textRole="caption" className="font-legion-semibold text-warning-foreground">
              <T>Active human gates</T>
            </Text>
            <Text textRole="caption" className="text-foreground-secondary">
              {props.activeHumanGates
                .map((gate) => mobileHumanGateLabel(gate, messages))
                .join(" · ")}
            </Text>
          </View>
        ) : null}

        {deliveryReceipt !== null ? (
          <View className="gap-1 rounded-xl bg-subtle p-3">
            <Text textRole="caption" className="font-legion-semibold text-foreground">
              <T>Change acceptance receipt</T>
            </Text>
            <Text textRole="caption" className="text-foreground-secondary">
              {workflowBoardDeliveryStatusLabel(deliveryReceipt.status, messages)}
            </Text>
            <Text textRole="caption" className="text-foreground-secondary">
              <T>
                Approved rev <Var>{deliveryReceipt.cardRevision}</Var> by{" "}
                <Var>{deliveryReceipt.approvedBy}</Var> at <Var>{deliveryReceipt.approvedAt}</Var>
              </T>
            </Text>
            <Text textRole="caption" className="text-foreground-muted">
              {deliveryReceipt.acVerdictsSummary}
            </Text>
          </View>
        ) : null}

        {!closed ? (
          <View className="gap-2.5 pt-1">
            <AppTextInput
              accessibilityLabel={gt("Acceptance note")}
              placeholder={gt("Optional acceptance note")}
              value={deliveryNote}
              editable={canApprove && props.busyAction === null}
              onChangeText={setDeliveryNote}
            />
            <Button
              label={
                props.busyAction === "approve-delivery"
                  ? gt("Accepting change…")
                  : gt("Accept change")
              }
              tone="primary"
              icon="checkmark.circle"
              disabled={!canApprove || props.busyAction !== null}
              loading={props.busyAction === "approve-delivery"}
              onPress={() => props.onApproveDelivery(deliveryNote)}
            />
          </View>
        ) : null}
      </SectionCard>

      <SectionCard>
        <Text textRole="headline" className="font-legion-semibold text-foreground">
          {gt("Criterion observations ({count})", { count: card.spec.acceptanceCriteria.length })}
        </Text>
        {card.spec.acceptanceCriteria.map((criterion) => {
          const obs = observationsByCriterion.get(criterion.id);
          const stale = obs !== undefined && isAcObservationStale(obs, currentSnapshotDigest);
          const draft = draftForCriterion(criterion.id);
          const procedure =
            (card.acMappings ?? card.plan?.acMappings ?? []).find(
              (mapping) => mapping.criterionId === criterion.id,
            )?.acceptanceProcedure ?? obs?.acceptanceProcedure;
          const humanSupported = !procedure || supportsHumanAcceptanceObservation(procedure);
          return (
            <View key={criterion.id} className="gap-2 rounded-xl bg-subtle p-3">
              <View className="flex-row items-center justify-between gap-2">
                <Text textRole="caption" className="font-legion-semibold text-foreground">
                  {criterion.id}
                </Text>
                <Text
                  textRole="caption"
                  className={
                    stale ? "font-legion-medium text-warning-foreground" : "text-foreground-muted"
                  }
                >
                  {obs ? workflowBoardAcEvidenceStatusLabel(obs.status, messages) : gt("Pending")}
                  {stale && obs?.status !== "stale" ? ` (${gt("Stale")})` : ""}
                </Text>
              </View>
              <Text textRole="footnote" className="text-foreground">
                {criterion.text}
              </Text>
              {procedure ? (
                <View className="gap-1">
                  <Text textRole="caption">
                    <T>Acceptance procedure intent</T>: {procedure.procedure}
                  </Text>
                  <Text textRole="caption">
                    <T>Expected observation</T>:{" "}
                    {procedure.expectedObservation.kind === "exitCode"
                      ? gt("Exit code zero")
                      : procedure.expectedObservation.text}
                  </Text>
                  <Text textRole="caption">
                    <T>Observation phase</T>:{" "}
                    {procedure.phase === "preDelivery"
                      ? gt("Before delivery")
                      : procedure.phase === "postDelivery"
                        ? gt("After delivery")
                        : gt("Ongoing")}{" "}
                    · <T>Planned observation boundary</T>: {procedure.boundary}
                  </Text>
                  {procedure.fixtures.length ? (
                    <Text textRole="caption">
                      <T>Fixture references</T>: {procedure.fixtures.join(", ")}
                    </Text>
                  ) : null}
                  {procedure.applicabilityCondition ? (
                    <Text textRole="caption">
                      <T>Applicability condition</T>: {procedure.applicabilityCondition}
                    </Text>
                  ) : null}
                  {procedure.observationWindow ? (
                    <Text textRole="caption">
                      <T>Observation window</T>: {procedure.observationWindow}
                    </Text>
                  ) : null}
                  <Text textRole="caption">
                    <T>Current procedure digest</T>: {obs?.procedureDigest ?? gt("Pending")}
                  </Text>
                  {obs?.observedProcedureDigest ? (
                    <Text textRole="caption">
                      <T>Observed procedure digest</T>: {obs.observedProcedureDigest}
                    </Text>
                  ) : null}
                  {obs?.observedBoundary ? (
                    <Text textRole="caption">
                      <T>Observed boundary</T>: {obs.observedBoundary}
                    </Text>
                  ) : null}
                  {obs?.applicabilityObservation ? (
                    <Text textRole="caption">
                      <T>Applicability observation</T>: {obs.applicabilityObservation}
                    </Text>
                  ) : null}
                  {!humanSupported ? (
                    <Text textRole="caption">
                      <T>
                        This intent cannot be satisfied by a human observation before delivery.
                        Evidence remains pending until supported verification is available.
                      </T>
                    </Text>
                  ) : null}
                </View>
              ) : null}
              {obs?.observationNote ? (
                <Text textRole="caption" className="text-foreground-secondary">
                  {obs.observationNote}
                </Text>
              ) : null}
              {!closed &&
              props.canRecordAcceptance &&
              card.status !== "paused" &&
              (!card.plan?.acceptanceMethodCatalog?.some(
                (entry) => entry.criterionId === criterion.id,
              ) ||
                currentAcceptanceMethodSelection(card, criterion.id)) ? (
                <View className="gap-2 pt-1">
                  <View className="flex-row flex-wrap gap-1.5">
                    {VERDICTS.map((verdict) => (
                      <Chip
                        key={verdict}
                        size="small"
                        label={mobileManualAcceptanceVerdictLabel(verdict, messages)}
                        selected={draft.verdict === verdict}
                        onPress={() =>
                          setAcDrafts((current) => ({
                            ...current,
                            [criterion.id]: { ...draft, verdict },
                          }))
                        }
                      />
                    ))}
                  </View>
                  <AppTextInput
                    accessibilityLabel={gt("Observation note for {criterionId}", {
                      criterionId: criterion.id,
                    })}
                    placeholder={
                      procedure
                        ? gt("Observation note (required)")
                        : draft.verdict === "fail" || draft.verdict === "not-applicable"
                          ? gt("Note required for Fail or Not applicable")
                          : gt("Optional observation note")
                    }
                    value={draft.note}
                    onChangeText={(note) =>
                      setAcDrafts((current) => ({
                        ...current,
                        [criterion.id]: { ...draft, note },
                      }))
                    }
                  />
                  {procedure ? (
                    <View className="gap-2">
                      <Text textRole="caption">
                        <T>Select observed boundary</T>
                      </Text>
                      <View className="flex-row gap-2">
                        {(["real", "simulated"] as const).map((boundary) => (
                          <Chip
                            key={boundary}
                            size="small"
                            label={boundary === "real" ? gt("Real") : gt("Simulated")}
                            selected={draft.boundary === boundary}
                            onPress={() =>
                              setAcDrafts((current) => ({
                                ...current,
                                [criterion.id]: { ...draft, boundary },
                              }))
                            }
                          />
                        ))}
                      </View>
                      {draft.verdict === "not-applicable" ? (
                        <AppTextInput
                          accessibilityLabel={gt("Applicability observation for {id}", {
                            id: criterion.id,
                          })}
                          placeholder={gt("Applicability observation")}
                          value={draft.applicabilityObservation}
                          onChangeText={(applicabilityObservation) =>
                            setAcDrafts((current) => ({
                              ...current,
                              [criterion.id]: { ...draft, applicabilityObservation },
                            }))
                          }
                        />
                      ) : null}
                    </View>
                  ) : null}
                  <AppTextInput
                    accessibilityLabel={gt("Evidence reference for {criterionId}", {
                      criterionId: criterion.id,
                    })}
                    placeholder={gt("Optional evidence reference")}
                    value={draft.evidenceRef}
                    onChangeText={(evidenceRef) =>
                      setAcDrafts((current) => ({
                        ...current,
                        [criterion.id]: { ...draft, evidenceRef },
                      }))
                    }
                  />
                  <Button
                    label={gt("Save observation")}
                    size="compact"
                    tone="secondary"
                    disabled={
                      props.busyAction !== null ||
                      !humanSupported ||
                      Boolean(
                        procedure &&
                        (!obs?.procedureDigest ||
                          !currentSnapshotDigest ||
                          !draft.boundary ||
                          draft.boundary !== "real" ||
                          !draft.note.trim() ||
                          (draft.verdict === "not-applicable" &&
                            (!procedure.applicabilityCondition ||
                              !draft.applicabilityObservation.trim()))),
                      )
                    }
                    loading={props.busyAction === `ac:${criterion.id}`}
                    onPress={() =>
                      props.onRecordAcceptance({
                        criterionId: criterion.id,
                        verdict: draft.verdict,
                        note: draft.note,
                        evidenceRef: draft.evidenceRef,
                        boundary: draft.boundary,
                        applicabilityObservation: draft.applicabilityObservation,
                      })
                    }
                  />
                </View>
              ) : null}
            </View>
          );
        })}
      </SectionCard>

      <DiffSummaryCard
        cardDiff={props.cardDiff}
        loading={props.cardDiffLoading}
        error={props.cardDiffError}
        onRefresh={props.onRefreshDiff}
      />
    </View>
  );
}

function StageUsageInspectSection({
  stageRuns,
  stageUsage,
}: Pick<WorkflowCardDetail, "stageRuns" | "stageUsage">) {
  const gt = useGT();
  const messages = useMessages();
  if (!stageUsage?.rows.length) return null;
  const stages = new Map(stageRuns.map((run) => [run.id, run]));
  const usageText = (
    entry: Pick<
      NonNullable<WorkflowCardDetail["stageUsage"]>["rows"][number],
      "status" | "inputTokens" | "outputTokens"
    >,
  ) =>
    [
      entry.status === "unknown" ? gt("Usage unknown") : null,
      entry.status === "partial" ? gt("Partial usage") : null,
      entry.inputTokens === undefined
        ? null
        : gt("{count} input tokens", { count: entry.inputTokens }),
      entry.outputTokens === undefined
        ? null
        : gt("{count} output tokens", { count: entry.outputTokens }),
    ]
      .filter(Boolean)
      .join(" · ");
  return (
    <SectionCard>
      <Text textRole="headline" className="font-legion-semibold text-foreground">
        <T>Provider token usage</T>
      </Text>
      <Text textRole="caption" className="text-foreground-muted">
        <T>Reported input and output counts for the main agent’s initial provider attempt.</T>
      </Text>
      {stageUsage.truncated ? (
        <Text textRole="caption" className="text-foreground-muted">
          <T>Only recent stage attempts are shown.</T>
        </Text>
      ) : null}
      {stageUsage.rows.map((entry) => {
        const stage = stages.get(entry.stageRunId)?.stage;
        return (
          <View key={entry.stageRunId} className="gap-0.5 rounded-xl bg-subtle p-3">
            <Text textRole="caption" className="font-legion-medium text-foreground">
              {stage === "review"
                ? gt("Review")
                : stage
                  ? workflowBoardStageLabel(stage, messages)
                  : entry.stageRunId}
            </Text>
            <Text textRole="caption" className="text-foreground-secondary">
              {usageText(entry)}
            </Text>
            {entry.laterAttempts?.rows.map((attempt) => (
              <View key={attempt.runAttemptId} className="gap-0.5 pt-2">
                <Text textRole="caption" className="font-legion-medium text-foreground">
                  {gt("Provider attempt {attempt}", { attempt: attempt.attemptOrdinal })}
                </Text>
                <Text textRole="caption" className="text-foreground-secondary">
                  {usageText(attempt)}
                </Text>
                <Text textRole="caption" selectable className="text-foreground-muted">
                  {[attempt.runAttemptId, attempt.providerTurnId].filter(Boolean).join(" · ")}
                </Text>
              </View>
            ))}
            {entry.laterAttempts?.truncated ? (
              <Text textRole="caption" className="text-foreground-muted">
                <T>Some later attempts are omitted.</T>
              </Text>
            ) : null}
            <Text textRole="caption" selectable className="text-foreground-muted">
              {[
                entry.stageRunId,
                entry.orchestrationRunId,
                entry.runAttemptId,
                entry.providerTurnId,
              ]
                .filter(Boolean)
                .join(" · ")}
            </Text>
          </View>
        );
      })}
    </SectionCard>
  );
}

export function HistoryInspectSection(props: { readonly card: WorkflowCardDetail }) {
  const gt = useGT();
  const messages = useMessages();
  const { card } = props;
  const [sourceFilesOpen, setSourceFilesOpen] = useState(false);
  const [sourceAssistanceOpen, setSourceAssistanceOpen] = useState(false);
  const sourceManifest = card.cliImport?.sourceInputManifest;
  const sourceAssistance = card.cliImport?.assistanceHistory;
  const revisions = card.history ?? card.revisions;
  const orderedRevisions = [...revisions].reverse();

  return (
    <View className="gap-4">
      {card.cliImport !== undefined ? (
        <SectionCard>
          <Text textRole="headline" className="font-legion-semibold text-foreground">
            <T>CLI import provenance</T>
          </Text>
          <Text textRole="caption" className="text-foreground-secondary">
            <T>
              Source spec: <Var>{card.cliImport.sourceSpecId}</Var> · Owner:{" "}
              <Var>{card.cliImport.owner}</Var>
            </T>
          </Text>
          <Text textRole="caption" className="text-foreground-muted" selectable>
            {card.cliImport.sourceCliDir} · {card.cliImport.importedAt}
          </Text>
          {sourceAssistance ? (
            <View className="gap-2">
              <Button
                size="compact"
                tone="text"
                label={
                  sourceAssistanceOpen
                    ? gt("Hide CLI assistance history")
                    : gt("CLI assistance history")
                }
                onPress={() => setSourceAssistanceOpen(!sourceAssistanceOpen)}
              />
              {sourceAssistanceOpen
                ? sourceAssistance.records.map((record) => (
                    <View key={record.sourcePath} className="gap-1">
                      <Text textRole="caption" selectable>
                        {record.sourcePath} · {record.sourceDigest}
                      </Text>
                      {record.session ? (
                        <>
                          <Text textRole="caption">
                            {record.session.sessionId} · {record.session.specId} ·{" "}
                            {record.session.guidance}
                          </Text>
                          <Text textRole="caption">
                            {record.session.paused ? (
                              <T>Source session paused</T>
                            ) : (
                              <T>Source session active</T>
                            )}
                            {" · "}
                            {gt("Source cursor {stage}, round {round}", record.session.cursor)}
                            {record.session.cursor.questionId
                              ? ` · ${record.session.cursor.questionId}`
                              : ""}
                          </Text>
                          {record.nativeGuidanceProposal ? (
                            <Text textRole="caption">
                              {gt("Proposed guidance {guidance}", {
                                guidance: record.nativeGuidanceProposal,
                              })}
                            </Text>
                          ) : null}
                          {record.session.decisionIds.length ? (
                            <Text textRole="caption">
                              <T>Source decision IDs</T> · {record.session.decisionIds.join(", ")}
                            </Text>
                          ) : null}
                          {record.session.comparisonIds.length ? (
                            <Text textRole="caption">
                              <T>Source comparison IDs</T> ·{" "}
                              {record.session.comparisonIds.join(", ")}
                            </Text>
                          ) : null}
                        </>
                      ) : null}
                      {record.diagnostics.map((diagnostic) => (
                        <Text textRole="caption" key={diagnostic}>
                          {diagnostic}
                        </Text>
                      ))}
                    </View>
                  ))
                : null}
            </View>
          ) : null}
          {sourceManifest ? (
            <View className="gap-2">
              <Button
                size="compact"
                tone="text"
                label={
                  sourceFilesOpen
                    ? gt("Hide captured CLI source files")
                    : gt("Captured CLI source files")
                }
                onPress={() => setSourceFilesOpen(!sourceFilesOpen)}
              />
              {sourceFilesOpen ? (
                <>
                  <Text textRole="caption" className="text-foreground-muted" selectable>
                    {sourceManifest.sourceDigest}
                  </Text>
                  <Text textRole="caption" className="text-foreground-secondary">
                    <T>
                      Showing <Var>{sourceManifest.files.length}</Var> of{" "}
                      <Var>{sourceManifest.fileCount}</Var> captured files.
                    </T>
                  </Text>
                  {sourceManifest.files.map((file) => (
                    <View key={file.path} className="gap-1 border-t border-border pt-2">
                      <Text textRole="caption" selectable>
                        {file.path}
                      </Text>
                      <Text textRole="caption" className="text-foreground-muted" selectable>
                        {file.digest}
                      </Text>
                    </View>
                  ))}
                </>
              ) : null}
            </View>
          ) : null}
          {card.cliImport.assurancePolicySummary ? (
            <Text textRole="footnote" className="text-foreground-secondary">
              {card.cliImport.assurancePolicySummary}
            </Text>
          ) : null}
          {card.cliImport.historicalReceipts.length > 0 ? (
            <View className="gap-1.5 pt-1">
              <Text textRole="footnote" className="font-legion-semibold text-foreground">
                <T>Historical CLI receipts</T>
              </Text>
              {card.cliImport.historicalReceipts.map((receipt) => (
                <View key={receipt.id} className="gap-0.5 rounded-xl bg-subtle p-3">
                  <Text textRole="caption" className="font-legion-medium text-foreground">
                    {workflowBoardCliImportHistoricalReceiptKindLabel(receipt.kind, messages)} ·{" "}
                    {gt("Historical")}
                  </Text>
                  <Text textRole="caption" className="text-foreground-secondary">
                    {receipt.summary}
                  </Text>
                  <Text textRole="caption" className="text-foreground-muted" selectable>
                    {receipt.sourcePath}
                  </Text>
                  {receipt.executionEvidence ? (
                    <View className="gap-1 border-t border-border pt-2">
                      <Text textRole="caption" className="font-legion-medium text-foreground">
                        <T>Recorded execution evidence</T>
                      </Text>
                      <Text textRole="caption" className="text-foreground-muted" selectable>
                        <T>Scope: </T>
                        {receipt.executionEvidence.specId ?? gt("Unknown")}
                      </Text>
                      {receipt.executionEvidence.commands.length === 0 ? (
                        <Text textRole="caption" className="text-foreground-muted">
                          <T>No recorded commands are available.</T>
                        </Text>
                      ) : null}
                      {receipt.executionEvidence.commands.map((command) => (
                        <View key={command.index} className="gap-0.5">
                          <Text textRole="caption" selectable>
                            {command.command ?? gt("Command unavailable")}
                          </Text>
                          <Text textRole="caption" className="text-foreground-muted" selectable>
                            <T>Result: </T>
                            {command.ok === null
                              ? gt("Unknown")
                              : command.ok
                                ? gt("Passed")
                                : gt("Failed")}
                            {" · "}
                            <T>Started: </T>
                            {command.started === null
                              ? gt("Unknown")
                              : command.started
                                ? gt("Yes")
                                : gt("No")}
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
                      {receipt.executionEvidence.omittedCommandCount > 0 ? (
                        <Text textRole="caption" className="text-foreground-muted">
                          <T>Some recorded commands were omitted.</T>
                        </Text>
                      ) : null}
                    </View>
                  ) : null}
                </View>
              ))}
            </View>
          ) : null}
          {card.cliImport.unsupportedPolicies.length > 0 ? (
            <View className="gap-1.5 pt-1">
              <Text textRole="footnote" className="font-legion-semibold text-foreground">
                <T>Adopted CLI policies</T>
              </Text>
              <Text textRole="caption">
                <T>Acknowledgement records the limitation. Unsupported controls remain inactive.</T>
              </Text>
              {card.cliImport.unsupportedPolicies.map((policy) => (
                <View key={policy.key} className="gap-0.5 rounded-xl bg-subtle p-3">
                  <Text textRole="caption" className="font-legion-medium text-foreground">
                    {policy.key} ·{" "}
                    {workflowBoardCliImportPolicyStatusLabel(policy.status, messages)}
                  </Text>
                  <Text textRole="caption" className="text-foreground-secondary">
                    {policy.summary}
                  </Text>
                </View>
              ))}
            </View>
          ) : null}
          {card.cliImport.missingLogNotes.length > 0 ? (
            <View className="gap-1.5 pt-1">
              <Text textRole="footnote" className="font-legion-semibold text-foreground">
                <T>Missing CLI check logs</T>
              </Text>
              {card.cliImport.missingLogNotes.map((note) => (
                <View
                  key={`${note.taskId ?? ""}:${note.relativePath}`}
                  className="gap-0.5 rounded-xl bg-subtle p-3"
                >
                  <Text
                    textRole="caption"
                    className="font-legion-medium text-foreground"
                    selectable
                  >
                    {note.relativePath}
                  </Text>
                  <Text textRole="caption" className="text-foreground-secondary">
                    {note.note}
                  </Text>
                </View>
              ))}
            </View>
          ) : null}
        </SectionCard>
      ) : null}

      <ListSection title={gt("Revision history ({count})", { count: orderedRevisions.length })}>
        {orderedRevisions.length === 0 ? (
          <View className="bg-grouped-card p-4">
            <Text textRole="footnote" className="text-foreground-muted">
              <T>No revisions recorded yet.</T>
            </Text>
          </View>
        ) : (
          orderedRevisions.map((entry, index) => (
            <View
              key={`${entry.revision}-${entry.createdAt}`}
              className={
                index > 0
                  ? "gap-1 border-t border-border-subtle bg-grouped-card p-4"
                  : "gap-1 bg-grouped-card p-4"
              }
            >
              <View className="flex-row items-center justify-between gap-2">
                <Text textRole="caption" className="font-legion-semibold text-foreground">
                  <T>
                    rev <Var>{entry.revision}</Var>
                  </T>{" "}
                  · {workflowBoardStageLabel(entry.stage, messages)} · {entry.kind}
                  {entry.changeDisposition
                    ? ` · ${workflowBoardChangeDispositionLabel(entry.changeDisposition, messages)}`
                    : ""}
                </Text>
                <Text textRole="caption" className="text-foreground-muted">
                  {entry.createdAt}
                </Text>
              </View>
              <Text textRole="footnote" className="text-foreground-secondary">
                {entry.summary}
              </Text>
            </View>
          ))
        )}
      </ListSection>
      <StageUsageInspectSection stageRuns={card.stageRuns} stageUsage={card.stageUsage} />
    </View>
  );
}
