import { WorkflowReleaseAccessValidation } from "./WorkflowReleaseAccessValidation";
import { WorkflowBoardArchivedValidatorEvidence } from "./WorkflowBoardArchivedValidatorEvidence";
import { WorkflowBoardArchivedCliTitles } from "./WorkflowBoardArchivedCliTitles";
import { WorkflowBoardIntegrationRefRecovery } from "./WorkflowBoardIntegrationRefRecovery";
import { WorkflowBoardIntegrationRefInspection } from "./WorkflowBoardIntegrationRefInspection";
import { WorkflowBoardAcceptanceHistory } from "./WorkflowBoardAcceptanceHistory";
import { WorkflowReleaseExceptions } from "./WorkflowReleaseExceptions";
import { WorkflowReleaseNativeCheckSummary } from "./WorkflowReleaseNativeCheckSummary";

import { WorkflowRequirementTraceability } from "./WorkflowRequirementTraceability";

import { WorkflowBoardDesignSummary } from "./WorkflowBoardDesignSummary";

import { WorkflowBoardObjectiveSummary } from "./WorkflowBoardObjectiveSummary";

import { WorkflowBoardDecisionProvenance } from "./WorkflowBoardDecisionProvenance";

import { useAtomValue } from "@effect/atom-react";

import { StackActions, useNavigation, type StaticScreenProps } from "@react-navigation/native";

import { T, useGT, useMessages, Var } from "gt-react-native";

import { useState } from "react";

import { Pressable, ScrollView as HorizontalScrollView, View } from "react-native";

import { useSafeAreaInsets } from "react-native-safe-area-context";

import {
  compareProductScope,
  isExecutionObjectiveSupported,
  isProjectProductWorkflowSupported,
  isProjectDesignWorkflowSupported,
  isProjectReleaseWorkflowSupported,
} from "@legioncode/client-runtime/workflow-board";

import type {
  EnvironmentId,
  ProductReleaseSnapshot,
  ProductTargetSnapshot,
  ProjectId,
  WorkflowBoardCardSummary,
} from "@legioncode/contracts";

import { StatusPill, type StatusTone } from "../../components/StatusPill";

import { AppBar } from "../../components/ui/AppBar";

import { SymbolView } from "../../components/ui/AppSymbol";

import { AppText as Text } from "../../components/ui/AppText";

import { Button } from "../../components/ui/Button";

import { Chip } from "../../components/ui/Chip";

import { EmptyState } from "../../components/ui/EmptyState";

import { ListSection } from "../../components/ui/ListSection";

import { Notice } from "../../components/ui/Notice";

import { ScreenContent } from "../../components/ui/ScreenContent";

import { ScreenScrollView as ScrollView } from "../../components/ui/ScreenScrollView";

import { SegmentedControl } from "../../components/ui/SegmentedControl";

import { useProjects } from "../../state/entities";

import { useEnvironments } from "../../state/environments";

import { useEnvironmentQuery } from "../../state/query";

import { workflowBoard } from "../../state/workflowBoard";

import { openSettings } from "../settings/settings-navigation";
import { HarnessReadinessSummaryCard } from "./WorkflowCardInspectSections";

import {
  MOBILE_BOARD_STAGE_FILTERS,
  defaultMobileBoardStageFilter,
  groupWorkflowBoardCards,
  mobileBoardStageFilterLabel,
  resolveMobileWorkflowBoardTarget,
  selectMobileBoardStageCards,
  workflowBoardAvailabilityNotice,
  workflowBoardCardBlocker,
  workflowBoardCardNextAction,
  workflowBoardCardStatusLabel,
  workflowBoardDeliveryStatusLabel,
  workflowBoardErrorMessage,
  workflowBoardNeedsRecovery,
  workflowBoardPlanApprovalLabel,
  workflowBoardPlanApprovalState,
  workflowBoardProjectNotFoundNotice,
  workflowBoardReadPermissionNotice,
  workflowBoardSpecApprovalLabel,
  workflowBoardSpecApprovalState,
  workflowBoardStageLabel,
  isWorkflowBoardCardShipped,
  type MobileBoardStageFilter,
  type MobileWorkflowBoardCandidate,
} from "./workflowBoard.logic";

export type WorkflowBoardRouteParams =
  | {
      readonly environmentId?: string | undefined;

      readonly projectId?: string | undefined;

      readonly stage?: string | undefined;
    }
  | undefined;

function cardStatusTone(status: WorkflowBoardCardSummary["status"], label: string): StatusTone {
  switch (status) {
    case "blocked":
      return {
        label,

        pillClassName: "bg-danger",

        textClassName: "text-danger-foreground",
      };

    case "paused":
      return {
        label,

        pillClassName: "bg-warning",

        textClassName: "text-warning-foreground",
      };

    case "completed":
      return {
        label,

        pillClassName: "bg-primary",

        textClassName: "text-primary-foreground",
      };

    case "active":
      return {
        label,

        pillClassName: "bg-subtle",

        textClassName: "text-foreground-secondary",
      };
  }
}

function approvalBadgeClassName(state: "approved" | "stale" | "unapproved"): {
  readonly pill: string;

  readonly text: string;
} {
  switch (state) {
    case "approved":
      return { pill: "bg-subtle-strong", text: "text-primary-text" };

    case "stale":
      return { pill: "bg-warning", text: "text-warning-foreground" };

    case "unapproved":
      return { pill: "bg-subtle", text: "text-foreground-muted" };
  }
}

function WorkflowBoardCardRow(props: {
  readonly card: WorkflowBoardCardSummary;

  readonly separated: boolean;

  readonly onPress: () => void;
}) {
  const gt = useGT();

  const messages = useMessages();

  const statusLabel = workflowBoardCardStatusLabel(props.card.status, messages);

  const blocker = workflowBoardCardBlocker(props.card, messages);

  const nextAction = workflowBoardCardNextAction(props.card, messages);

  const specState = workflowBoardSpecApprovalState(props.card);

  const specClasses = approvalBadgeClassName(specState);

  const planState = workflowBoardPlanApprovalState(props.card);

  const planClasses = approvalBadgeClassName(planState);

  const needsRecovery = workflowBoardNeedsRecovery(props.card);

  const shipped = isWorkflowBoardCardShipped(props.card);

  return (
    <Pressable
      accessibilityRole="button"

      accessibilityLabel={props.card.title}

      onPress={props.onPress}

      className={
        props.separated
          ? "gap-2.5 border-t border-border-subtle bg-grouped-card p-4 active:opacity-75"
          : "gap-2.5 bg-grouped-card p-4 active:opacity-75"
      }
    >
      <View className="flex-row items-start justify-between gap-3">
        <View className="min-w-0 flex-1 gap-1">
          <Text
            textRole="headline"

            className="font-legion-semibold text-foreground"

            numberOfLines={2}
          >
            {props.card.title}
          </Text>

          <Text textRole="caption" className="text-foreground-muted">
            {workflowBoardStageLabel(props.card.stage, messages)} ·{" "}
            <T>
              rev <Var>{props.card.revision}</Var>
            </T>
          </Text>
        </View>

        <View className="flex-row items-center gap-2">
          <StatusPill {...cardStatusTone(props.card.status, statusLabel)} size="compact" />

          <SymbolView
            name="chevron.right"

            size={14}

            tintColorClassName="accent-chevron"

            type="monochrome"

            weight="semibold"
          />
        </View>
      </View>

      {blocker !== null ? (
        <Text
          textRole="footnote"

          className="font-legion-medium text-danger-foreground"

          numberOfLines={2}
        >
          {blocker}
        </Text>
      ) : props.card.currentTask !== null ? (
        <Text textRole="footnote" className="text-foreground-secondary" numberOfLines={2}>
          {props.card.currentTask}
        </Text>
      ) : null}

      <Text textRole="footnote" className="text-foreground-muted" numberOfLines={1}>
        <T>
          Next: <Var>{nextAction}</Var>
        </T>
      </Text>

      <View className="flex-row flex-wrap items-center gap-1.5">
        <View className={`rounded-full px-2.5 py-0.5 ${specClasses.pill}`}>
          <Text className={`font-legion-medium text-xs ${specClasses.text}`}>
            {workflowBoardSpecApprovalLabel(props.card.specApprovalStatus, messages)}
          </Text>
        </View>

        {props.card.planApprovalStatus !== undefined && props.card.planApprovalStatus !== null ? (
          <View className={`rounded-full px-2.5 py-0.5 ${planClasses.pill}`}>
            <Text className={`font-legion-medium text-xs ${planClasses.text}`}>
              {workflowBoardPlanApprovalLabel(props.card.planApprovalStatus, messages)}
            </Text>
          </View>
        ) : null}

        {shipped ? (
          <View className="rounded-full bg-primary px-2.5 py-0.5">
            <Text className="font-legion-medium text-xs text-primary-foreground">
              {workflowBoardDeliveryStatusLabel("shipped", messages)}
            </Text>
          </View>
        ) : null}

        {needsRecovery ? (
          <View className="rounded-full bg-warning px-2.5 py-0.5">
            <Text className="font-legion-medium text-xs text-warning-foreground">
              {gt("Needs reconciliation")}
            </Text>
          </View>
        ) : null}

        {props.card.specApprovalStatus === "historical" ||
        props.card.planApprovalStatus === "historical" ? (
          <View className="rounded-full bg-subtle px-2.5 py-0.5">
            <Text className="font-legion-medium text-xs text-foreground-muted">
              {gt("CLI import")}
            </Text>
          </View>
        ) : null}
      </View>
    </Pressable>
  );
}

function WorkflowBoardProductSummary({
  environmentId,
  projectId,
  target,
  archivedCliTitlesAvailable,

  loading,
}: {
  readonly environmentId: EnvironmentId | null;
  readonly projectId: ProjectId | null;
  readonly target: ProductTargetSnapshot | null;
  readonly archivedCliTitlesAvailable: boolean;

  readonly loading: boolean;
}) {
  const gt = useGT();

  const accepted = target?.accepted;

  const draft = target?.draft;

  const scopeChanges =
    accepted && draft ? compareProductScope(accepted.target, draft.target) : null;

  return (
    <ListSection title={gt("Product target")}>
      <View className="gap-1 p-4">
        {target && accepted ? (
          <>
            <Text textRole="headline" className="text-foreground">
              {accepted.target.title}
            </Text>

            <Text textRole="footnote" className="text-foreground-muted">
              {gt("Accepted capabilities ({count})", {
                count: accepted.target.capabilities.length,
              })}

              {" · "}

              {gt("Without linked cards ({count})", {
                count: target.coverage.filter(({ cardIds }) => cardIds.length === 0).length,
              })}
            </Text>
          </>
        ) : (
          <Text textRole="footnote" className="text-foreground-muted">
            {target
              ? gt("No accepted product target")
              : loading
                ? gt("Loading product target…")
                : gt("Product target unavailable")}
          </Text>
        )}

        {draft ? (
          <>
            <Text textRole="footnote" className="text-foreground-muted">
              {draft.status === "inReview"
                ? gt("Product draft in review")
                : gt("Product draft in progress")}
            </Text>

            {scopeChanges?.hasChanges ? (
              <View className="gap-1 pt-1">
                {scopeChanges.requirements.added.length ? (
                  <Text textRole="footnote" className="text-foreground-muted">
                    {gt("{count} requirements added", {
                      count: scopeChanges.requirements.added.length,
                    })}
                  </Text>
                ) : null}

                {scopeChanges.requirements.removed.length ? (
                  <Text textRole="footnote" className="text-foreground-muted">
                    {gt("{count} requirements removed", {
                      count: scopeChanges.requirements.removed.length,
                    })}
                  </Text>
                ) : null}

                {scopeChanges.requirements.changed.length ? (
                  <Text textRole="footnote" className="text-foreground-muted">
                    {gt("{count} requirements changed", {
                      count: scopeChanges.requirements.changed.length,
                    })}
                  </Text>
                ) : null}

                {scopeChanges.finishConditions.added.length ||
                scopeChanges.finishConditions.removed.length ? (
                  <Text textRole="footnote" className="text-foreground-muted">
                    <T>Finish conditions changed</T>
                  </Text>
                ) : null}

                {scopeChanges.exclusions.added.length || scopeChanges.exclusions.removed.length ? (
                  <Text textRole="footnote" className="text-foreground-muted">
                    <T>Exclusions changed</T>
                  </Text>
                ) : null}
              </View>
            ) : null}
          </>
        ) : null}

        {target?.acceptanceHistory ? (
          <WorkflowBoardAcceptanceHistory history={target.acceptanceHistory} />
        ) : null}
        {target?.decisionProvenance ? (
          <WorkflowBoardDecisionProvenance history={target.decisionProvenance} />
        ) : null}
        {target?.cliAdoptionHistorySummary ? (
          <View className="gap-1">
            <Text textRole="label">
              <T>Restored CLI adoption history</T>
            </Text>
            <Text textRole="footnote">
              <T>
                <Var>{target.cliAdoptionHistorySummary.recordCount}</Var> archived records across{" "}
                <Var>{target.cliAdoptionHistorySummary.cardCount}</Var> cards.
              </T>
            </Text>
            <Text textRole="footnote">
              <T>
                Restored records are historical. Start a fresh adoption to authorize native work.
              </T>
            </Text>
            {environmentId && projectId ? (
              <WorkflowBoardArchivedValidatorEvidence
                key={JSON.stringify([environmentId, projectId])}
                environmentId={environmentId}
                projectId={projectId}
              />
            ) : null}
            {environmentId && projectId && archivedCliTitlesAvailable ? (
              <WorkflowBoardArchivedCliTitles
                key={`${environmentId}:${projectId}:cli-titles`}
                environmentId={environmentId}
                projectId={projectId}
              />
            ) : null}
          </View>
        ) : null}
      </View>
    </ListSection>
  );
}

function WorkflowBoardReleaseSummary({
  accessSetupAvailable,
  integrationRefRecoveryAvailable,
  integrationRefAvailable,
  snapshot,

  availability,

  environmentId,

  projectId,
}: {
  readonly environmentId: EnvironmentId | null;

  readonly projectId: ProjectId | null;

  readonly accessSetupAvailable: boolean;
  readonly integrationRefRecoveryAvailable: boolean;
  readonly integrationRefAvailable: boolean;
  readonly snapshot: ProductReleaseSnapshot | null;

  readonly availability: "unsupported" | "denied" | "loading" | "unavailable" | "available";
}) {
  const gt = useGT();

  const candidate = snapshot?.currentCandidate ?? null;
  const earlierClaims =
    snapshot?.unresolvedNativeCheckClaims?.filter(
      (claim) => claim.candidateId !== candidate?.candidateId,
    ) ?? [];

  const completion = snapshot?.targetCompletion;
  const gitIntegrationProof = candidate?.observations.findLast(
    (observation) => observation.input.kind === "integration",
  )?.gitIntegrationProof;

  return (
    <ListSection title={gt("Verification & Release")}>
      <View className="gap-1 p-4">
        {availability === "unsupported" ? (
          <Text textRole="footnote" className="text-foreground-muted">
            {gt("Release tracking is not supported by this server version.")}
          </Text>
        ) : availability === "denied" ? (
          <Text textRole="footnote" className="text-foreground-muted">
            {gt("You do not have permission to view release data.")}
          </Text>
        ) : availability === "loading" ? (
          <Text textRole="footnote" className="text-foreground-muted">
            {gt("Loading release data…")}
          </Text>
        ) : availability === "unavailable" || snapshot === null ? (
          <Text textRole="footnote" className="text-foreground-muted">
            {gt("Release data unavailable")}
          </Text>
        ) : candidate === null ? (
          <Text textRole="footnote" className="text-foreground-muted">
            {gt("No release candidate has been recorded.")}
          </Text>
        ) : (
          <>
            <Text textRole="headline" className="text-foreground">
              {candidate.content.title}
            </Text>

            <Text textRole="footnote" className="text-foreground-muted">
              {gt("Candidate status: {status}", {
                status: !candidate.baselineCurrent
                  ? gt("Candidate baseline is stale")
                  : candidate.scopeVerified
                    ? gt("Candidate scope verified")
                    : candidate.deliveryObserved
                      ? gt("Delivery observed")
                      : candidate.preDeliveryReady && candidate.integrationVerified
                        ? gt("Pre-delivery evidence ready")
                        : gt("Candidate verification pending"),
              })}
            </Text>

            <Text textRole="footnote" className="text-foreground-muted">
              {gt("Delivery destination")}: {candidate.content.destination}
              {" · "}
              {gt("Artifact identity")}: {candidate.content.artifactIdentity}
            </Text>
            {gitIntegrationProof ? (
              <View className="gap-1">
                <Text textRole="footnote" className="text-foreground">
                  {gt("Verified Git commit")}
                </Text>
                <Text textRole="caption" className="text-foreground-muted" selectable>
                  {gitIntegrationProof.anchorCommit}
                </Text>
                {gitIntegrationProof.acceptedChanges.map((change) => (
                  <Text
                    key={change.receiptId}
                    textRole="caption"
                    className="text-foreground-muted"
                    selectable
                  >
                    {change.receiptId} · {change.commitSha} · {change.sourceDigest}
                  </Text>
                ))}
              </View>
            ) : null}
          </>
        )}

        {candidate?.content.criteria
          .filter((criterion) => criterion.phase === "ongoing")
          .map((criterion) => {
            const window = candidate.observations.findLast(
              (row) => row.input.kind === "verification" && row.input.criterionId === criterion.id,
            )?.input.observationWindow;

            return (
              <View key={criterion.id} className="gap-1 rounded-xl bg-subtle p-3">
                <Text textRole="label">
                  <T>Ongoing observation window</T>: {criterion.id}
                </Text>

                <Text textRole="caption">
                  <T>Observation window (seconds)</T>: {criterion.observationWindowSeconds}
                </Text>

                {window ? (
                  <>
                    <Text textRole="caption" selectable>
                      <T>Delivery operation</T>: {window.operationId} · {window.operationDigest}
                    </Text>

                    <Text textRole="caption">
                      <T>Delivered outcome sequence</T>: {window.deliveredOutcomeSequence}
                    </Text>

                    <Text textRole="caption" selectable>
                      <T>Observation window starts</T>: {window.startedAt}
                    </Text>

                    <Text textRole="caption" selectable>
                      <T>Observation window ends</T>: {window.endedAt}
                    </Text>
                  </>
                ) : (
                  <Text textRole="caption">
                    <T>Pending</T>
                  </Text>
                )}
              </View>
            );
          })}

        {candidate?.content.criteria.map((criterion) => {
          const latest = candidate.observations.findLast(
            (record) =>
              record.input.kind === "verification" && record.input.criterionId === criterion.id,
          );
          return latest?.input.result === "error" || latest?.input.result === "inconclusive" ? (
            <Text key={criterion.id} textRole="caption">
              {criterion.id}:{" "}
              {latest.input.result === "error" ? gt("Procedure error") : gt("Inconclusive")} ·{" "}
              {latest.input.boundary === "real" ? gt("Real environment") : gt("Simulation")}
            </Text>
          ) : null;
        })}
        <WorkflowReleaseExceptions
          candidate={candidate}

          operations={snapshot?.deliveryOperations ?? []}
        />
        {integrationRefRecoveryAvailable && environmentId && projectId ? (
          <WorkflowBoardIntegrationRefRecovery
            key={JSON.stringify([environmentId, projectId])}
            environmentId={environmentId}
            projectId={projectId}
          />
        ) : null}
        {integrationRefAvailable && environmentId && projectId && candidate ? (
          <WorkflowBoardIntegrationRefInspection
            key={JSON.stringify([environmentId, projectId, candidate.candidateId])}
            environmentId={environmentId}
            projectId={projectId}
            candidateId={candidate.candidateId}
          />
        ) : null}
        <WorkflowReleaseNativeCheckSummary receipts={candidate?.nativeCheckReceipts ?? []} />
        {earlierClaims.length > 0 || snapshot?.unresolvedNativeCheckClaimsTruncated ? (
          <View className="gap-1 rounded-xl bg-subtle p-3">
            <Text textRole="label">
              <T>Unresolved release checks</T>
            </Text>
            {earlierClaims.map((claim) => (
              <Text key={claim.receiptId} textRole="caption" selectable>
                {claim.candidateId} · {claim.criterionId} · {claim.receiptId} ·{" "}
                {claim.sourceIdentity} · {claim.claimedAt}
              </Text>
            ))}
            {snapshot?.unresolvedNativeCheckClaimsTruncated ? (
              <Text textRole="footnote">
                <T>Additional unresolved release checks are outside this view.</T>
              </Text>
            ) : null}
          </View>
        ) : null}

        {candidate?.content.criteria.some((criterion) => criterion.accessSetup) ? (
          <View className="gap-2 pt-2">
            <Text textRole="label">
              <T>Access setup handoff</T>
            </Text>

            {candidate.content.criteria

              .filter((criterion) => criterion.accessSetup)

              .map((criterion) => {
                const setup = criterion.accessSetup!;

                const dependency = candidate.accessDependencies?.find(
                  (row) => row.criterionId === criterion.id,
                );

                return (
                  <View key={criterion.id} className="gap-1 rounded-xl bg-subtle p-3">
                    <Text textRole="label">{criterion.id}</Text>

                    <Text textRole="caption">
                      <T>Needed capability</T>: {setup.capability}
                    </Text>

                    <Text textRole="caption">
                      <T>Affected environment</T>: {setup.environment}
                    </Text>

                    <Text textRole="caption">
                      <T>Accountable owner</T>: {setup.owner}
                    </Text>

                    <Text textRole="caption">
                      <T>Smallest setup action</T>: {setup.setupAction}
                    </Text>

                    <Text textRole="caption">
                      <T>Access validation procedure</T>: {setup.validationProcedure}
                    </Text>

                    <Text textRole="caption">
                      <T>Expected access observation</T>: {setup.expectedObservation}
                    </Text>

                    <Text textRole="caption">
                      {dependency?.status === "validated"
                        ? gt("Access validated")
                        : dependency?.status === "failed"
                          ? gt("Access validation failed")
                          : dependency?.status === "simulated"
                            ? gt("Simulated access validation")
                            : gt("Access validation pending")}
                    </Text>

                    {dependency?.observationId ? (
                      <Text textRole="caption">
                        <T>Access observation</T>: {dependency.observationId}
                      </Text>
                    ) : null}
                    {environmentId && projectId && snapshot ? (
                      <WorkflowReleaseAccessValidation
                        available={accessSetupAvailable}
                        environmentId={environmentId}
                        projectId={projectId}
                        snapshot={snapshot}
                        candidate={candidate}
                        criterionId={criterion.id}
                      />
                    ) : null}
                  </View>
                );
              })}
          </View>
        ) : null}

        <Text textRole="label" className="pt-2 text-foreground">
          {gt("Target completion")}
        </Text>

        {completion ? (
          <>
            <Text textRole="footnote" className="text-foreground-muted">
              {completion.status === "complete" ? gt("Complete") : gt("Incomplete")}
            </Text>

            <Text textRole="footnote" className="text-foreground-muted">
              {gt("{delivered} of {total} capabilities delivered", {
                delivered: completion.deliveredCapabilityIds.length,

                total: completion.acceptedCapabilityCount,
              })}
              {" · "}
              {gt("{verified} of {total} capabilities verified", {
                verified: completion.verifiedCapabilityIds.length,

                total: completion.acceptedCapabilityCount,
              })}
              {" · "}
              {gt("Remaining capabilities")}: {completion.remainingCapabilityIds.length}
            </Text>

            {completion.evidenceCandidateIds?.length ? (
              <Text textRole="caption" className="text-foreground-muted">
                <T>Release candidates contributing evidence</T>:{" "}
                {completion.evidenceCandidateIds.length}
              </Text>
            ) : null}

            {completion.evidenceTruncated ? (
              <Text textRole="caption" className="text-foreground-muted">
                <T>Some compatible candidate evidence is outside the report limit.</T>
              </Text>
            ) : null}

            {completion.requirementTraceability &&
            completion.evidenceCandidateIds?.some((id) => id !== completion.candidateId) ? (
              <Text textRole="caption" className="text-foreground-muted">
                <T>Requirement traceability shows evidence for the current candidate.</T>
              </Text>
            ) : null}

            {completion.requirementTraceability && environmentId && projectId ? (
              <WorkflowRequirementTraceability
                key={`${environmentId}:${projectId}:${completion.baselineId}`}

                environmentId={environmentId}

                projectId={projectId}

                report={completion.requirementTraceability}
              />
            ) : null}
          </>
        ) : (
          <Text textRole="footnote" className="text-foreground-muted">
            {gt("Target completion unavailable")}
          </Text>
        )}
      </View>
    </ListSection>
  );
}

export function WorkflowBoardRouteScreen({ route }: StaticScreenProps<WorkflowBoardRouteParams>) {
  const gt = useGT();

  const messages = useMessages();

  const navigation = useNavigation();

  const insets = useSafeAreaInsets();

  const { isReady, environments } = useEnvironments();

  const projects = useProjects();

  const routeTargetKey = JSON.stringify([
    route?.params?.environmentId ?? "",

    route?.params?.projectId ?? "",

    route?.params?.stage ?? "",
  ]);

  const [selectedOverride, setSelectedOverride] = useState<{
    readonly routeKey: string;

    readonly environmentId: EnvironmentId;

    readonly projectId: ProjectId;
  } | null>(null);

  const [stageOverride, setStageOverride] = useState<{
    readonly scopeKey: string;

    readonly stage: MobileBoardStageFilter;
  } | null>(null);

  const activeOverride = selectedOverride?.routeKey === routeTargetKey ? selectedOverride : null;

  const requestedEnvironmentId = activeOverride
    ? activeOverride.environmentId
    : route?.params?.environmentId;

  const requestedProjectId = activeOverride ? activeOverride.projectId : route?.params?.projectId;

  const target = resolveMobileWorkflowBoardTarget({
    isReady,

    environments,

    projects,

    requestedEnvironmentId,

    requestedProjectId,
  });

  const activeCandidate = target.selected;

  const activeEnvironmentId = activeCandidate?.environmentId ?? null;

  const activeProjectId = activeCandidate?.projectId ?? null;

  const activeScopeKey = activeCandidate
    ? JSON.stringify([activeCandidate.environmentId, activeCandidate.projectId])
    : routeTargetKey;

  const canReadBoard = useAtomValue(workflowBoard.readPermissionAtom(activeEnvironmentId));
  const canReadHarnessHealth = useAtomValue(
    workflowBoard.harnessHealth
      ? workflowBoard.harnessHealth.permissionAtom(activeEnvironmentId)
      : workflowBoard.readPermissionAtom(activeEnvironmentId),
  );

  const boardEnabled =
    !target.loading &&
    !target.missingRequestedProject &&
    target.availability === "enabled" &&
    activeEnvironmentId !== null &&
    activeProjectId !== null;

  const snapshotQuery = useEnvironmentQuery(
    boardEnabled && canReadBoard
      ? workflowBoard.boardSnapshot({
          environmentId: activeEnvironmentId,

          input: { projectId: activeProjectId },
        })
      : null,
  );

  const canReadProduct = useAtomValue(
    workflowBoard.productTargetReadPermissionAtom(activeEnvironmentId),
  );

  const activeCapabilities = environments.find(
    ({ environmentId }) => environmentId === activeEnvironmentId,
  )?.serverConfig?.environment.capabilities;

  const productEnabled =
    boardEnabled &&
    canReadBoard &&
    canReadProduct &&
    isProjectProductWorkflowSupported(activeCapabilities);

  const productQuery = useEnvironmentQuery(
    productEnabled
      ? workflowBoard.productTarget({
          environmentId: activeEnvironmentId,

          input: { projectId: activeProjectId },
        })
      : null,
  );

  const canReadRelease = useAtomValue(workflowBoard.releaseReadPermissionAtom(activeEnvironmentId));

  const releaseSupported = isProjectReleaseWorkflowSupported(activeCapabilities);

  const releaseEnabled = boardEnabled && canReadBoard && canReadRelease && releaseSupported;

  const releaseQuery = useEnvironmentQuery(
    releaseEnabled
      ? workflowBoard.release({
          environmentId: activeEnvironmentId,

          input: { projectId: activeProjectId },
        })
      : null,
  );

  const harnessHealthQuery = useEnvironmentQuery(
    boardEnabled &&
      canReadHarnessHealth &&
      activeCandidate?.supportsHarnessWorkbench === true &&
      workflowBoard.harnessHealth !== undefined
      ? workflowBoard.harnessHealth({
          environmentId: activeEnvironmentId,
          input: { projectId: activeProjectId },
        })
      : null,
  );

  const selectCandidate = (candidate: MobileWorkflowBoardCandidate) => {
    setSelectedOverride({
      routeKey: routeTargetKey,

      environmentId: candidate.environmentId,

      projectId: candidate.projectId,
    });

    setStageOverride(null);
  };

  const columns = groupWorkflowBoardCards(snapshotQuery.data?.cards ?? []);

  const selectedStage: MobileBoardStageFilter =
    stageOverride !== null && stageOverride.scopeKey === activeScopeKey
      ? stageOverride.stage
      : defaultMobileBoardStageFilter(columns, route?.params?.stage);

  const visibleCards = selectMobileBoardStageCards(columns, selectedStage);

  const loadingNotice = workflowBoardAvailabilityNotice("loading", messages);

  const availabilityNotice = workflowBoardAvailabilityNotice(target.availability, messages);

  const readPermissionNotice = workflowBoardReadPermissionNotice(messages);

  const projectNotFoundNotice = workflowBoardProjectNotFoundNotice(messages);

  const snapshotErrorText =
    snapshotQuery.failure !== null
      ? (workflowBoardErrorMessage(snapshotQuery.failure, messages) ??
        snapshotQuery.error ??
        gt("Could not load workflow board."))
      : null;

  return (
    <View className="flex-1 bg-screen">
      <AppBar
        title={gt("Workflow board")}

        subtitle={
          activeCandidate
            ? `${activeCandidate.projectTitle} · ${activeCandidate.environmentLabel}`
            : null
        }

        onBack={navigation.canGoBack() ? () => navigation.goBack() : undefined}

        refresh={
          boardEnabled && canReadBoard
            ? {
                accessibilityLabel: gt("Refresh workflow board"),

                disabled: snapshotQuery.isPending,

                onPress: () => {
                  snapshotQuery.refresh();

                  if (productEnabled) productQuery.refresh();

                  if (releaseEnabled) releaseQuery.refresh();
                },
              }
            : undefined
        }
      />

      <ScreenContent surface="screen">
        <ScrollView
          className="flex-1"

          contentInsetAdjustmentBehavior="automatic"

          showsVerticalScrollIndicator={false}

          contentContainerClassName="gap-5 px-5 pt-4"

          contentContainerStyle={{ paddingBottom: Math.max(insets.bottom, 20) + 16 }}
        >
          {target.candidates.length > 1 ? (
            <View className="gap-2">
              <Text textRole="footnote" className="px-1 font-legion-medium text-foreground-muted">
                <T>Project checkout</T>
              </Text>

              <HorizontalScrollView
                horizontal

                showsHorizontalScrollIndicator={false}

                contentContainerStyle={{ gap: 8 }}
              >
                {target.candidates.map((candidate) => (
                  <Chip
                    key={JSON.stringify([candidate.environmentId, candidate.projectId])}

                    label={`${candidate.projectTitle} (${candidate.environmentLabel})`}

                    selected={
                      activeCandidate?.environmentId === candidate.environmentId &&
                      activeCandidate?.projectId === candidate.projectId
                    }

                    onPress={() => selectCandidate(candidate)}
                  />
                ))}
              </HorizontalScrollView>
            </View>
          ) : null}

          {target.loading || target.availability === "loading" ? (
            <EmptyState
              title={loadingNotice?.title ?? gt("Loading workflow board…")}

              detail={
                loadingNotice?.description ?? gt("Checking server workflow board capabilities.")
              }
            />
          ) : target.missingRequestedProject ? (
            <EmptyState
              title={projectNotFoundNotice.title}

              detail={projectNotFoundNotice.description}
            />
          ) : availabilityNotice !== null ? (
            <EmptyState
              title={availabilityNotice.title}

              detail={availabilityNotice.description}

              actionLabel={
                availabilityNotice.action === "open-labs-settings"
                  ? gt("Open Labs settings")
                  : undefined
              }

              onAction={
                availabilityNotice.action === "open-labs-settings"
                  ? () => openSettings(navigation, "SettingsLabs")
                  : undefined
              }
            />
          ) : !canReadBoard ? (
            <EmptyState
              title={readPermissionNotice.title}

              detail={readPermissionNotice.description}
            />
          ) : snapshotErrorText !== null && snapshotQuery.data === null ? (
            <View className="gap-3">
              <Notice tone="danger" message={snapshotErrorText} />

              <Button
                label={gt("Retry")}

                tone="secondary"

                onPress={() => snapshotQuery.refresh()}
              />
            </View>
          ) : snapshotQuery.isPending && snapshotQuery.data === null ? (
            <EmptyState
              title={gt("Loading workflow board…")}

              detail={gt("Fetching workflow cards for this project.")}
            />
          ) : (
            <>
              {snapshotErrorText !== null ? (
                <Notice tone="danger" message={snapshotErrorText} />
              ) : null}
              {harnessHealthQuery.data !== null ? (
                <HarnessReadinessSummaryCard
                  health={harnessHealthQuery.data}
                  activeHumanGates={harnessHealthQuery.data.activeHumanGates}
                />
              ) : null}

              <WorkflowBoardProductSummary
                key={`product:${activeScopeKey}`}
                environmentId={activeEnvironmentId}
                projectId={activeProjectId}
                archivedCliTitlesAvailable={
                  (activeCapabilities?.projectProductWorkflowVersion ?? 0) >= 60
                }

                target={productEnabled && productQuery.failure === null ? productQuery.data : null}

                loading={productEnabled && productQuery.isPending}
              />

              {activeEnvironmentId &&
              activeProjectId &&
              isExecutionObjectiveSupported(activeCapabilities) ? (
                <WorkflowBoardObjectiveSummary
                  key={`objective:${activeScopeKey}`}

                  environmentId={activeEnvironmentId}

                  projectId={activeProjectId}

                  cards={snapshotQuery.data?.cards ?? []}
                  releaseChecksAvailable={
                    (activeCapabilities?.projectProductWorkflowVersion ?? 0) >= 45
                  }
                />
              ) : null}

              {activeEnvironmentId &&
              activeProjectId &&
              isProjectDesignWorkflowSupported(activeCapabilities) ? (
                <WorkflowBoardDesignSummary
                  key={activeScopeKey}

                  environmentId={activeEnvironmentId}

                  projectId={activeProjectId}
                />
              ) : null}

              <WorkflowBoardReleaseSummary
                accessSetupAvailable={(activeCapabilities?.projectProductWorkflowVersion ?? 0) >= 9}
                integrationRefRecoveryAvailable={
                  (activeCapabilities?.projectProductWorkflowVersion ?? 0) >= 53
                }
                integrationRefAvailable={
                  (activeCapabilities?.projectProductWorkflowVersion ?? 0) >= 52
                }
                environmentId={activeEnvironmentId}

                projectId={activeProjectId}

                snapshot={
                  releaseEnabled && releaseQuery.failure === null ? releaseQuery.data : null
                }

                availability={
                  !releaseSupported
                    ? "unsupported"
                    : !canReadRelease
                      ? "denied"
                      : releaseQuery.isPending
                        ? "loading"
                        : releaseQuery.failure !== null || releaseQuery.data === null
                          ? "unavailable"
                          : "available"
                }
              />

              <SegmentedControl
                options={MOBILE_BOARD_STAGE_FILTERS.map((stage) => ({
                  value: stage,

                  label: mobileBoardStageFilterLabel(stage, messages),
                }))}

                selected={selectedStage}

                onSelect={(stage) => setStageOverride({ scopeKey: activeScopeKey, stage })}
              />

              {visibleCards.length === 0 ? (
                <EmptyState
                  title={gt("No cards in {stage}", {
                    stage: mobileBoardStageFilterLabel(selectedStage, messages),
                  })}

                  detail={
                    selectedStage === "completed"
                      ? gt("Accepted changes appear here.")
                      : gt("Cards in this stage will appear here as work progresses.")
                  }
                />
              ) : (
                <ListSection
                  title={gt("{stage} ({count})", {
                    stage: mobileBoardStageFilterLabel(selectedStage, messages),

                    count: visibleCards.length,
                  })}
                >
                  {visibleCards.map((card, index) => (
                    <WorkflowBoardCardRow
                      key={card.cardId}

                      card={card}

                      separated={index > 0}

                      onPress={() =>
                        navigation.dispatch(
                          StackActions.push("WorkflowCard", {
                            environmentId: String(activeEnvironmentId),

                            projectId: String(activeProjectId),

                            cardId: String(card.cardId),

                            stage: card.stage,
                          }),
                        )
                      }
                    />
                  ))}
                </ListSection>
              )}
            </>
          )}
        </ScrollView>
      </ScreenContent>
    </View>
  );
}
