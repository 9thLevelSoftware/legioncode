import { WorkflowBoardAuthoringDrafts } from "./WorkflowBoardAuthoringDrafts";
import { useAtomValue } from "@effect/atom-react";
import { scopeProjectRef } from "@legioncode/client-runtime/environment";
import { isHarnessWorkbenchEnabled } from "@legioncode/client-runtime/workbench";
import {
  WORKFLOW_BOARD_STAGES,
  groupWorkflowBoardCards,
  isWorkflowBoardCardShipped,
  workflowBoardAvailabilityNotice,
  workflowBoardCardBlocker,
  workflowBoardCardNextAction,
  workflowBoardCardStatusLabel,
  workflowBoardDeliveryStatusLabel,
  workflowBoardPlanApprovalLabel,
  workflowBoardPlanApprovalState,
  workflowBoardProjectNotFoundNotice,
  workflowBoardReadPermissionNotice,
  workflowBoardSpecApprovalLabel,
  workflowBoardSpecApprovalState,
  workflowBoardStageLabel,
  isProjectProductWorkflowSupported,
  isProjectDecisionsWorkflowSupported,
  isProjectDesignWorkflowSupported,
  isProjectReleaseWorkflowSupported,
  isManagedReleaseDeliverySupported,
  isExecutionObjectiveSupported,
  isAcceptanceMethodCatalogSupported,
} from "@legioncode/client-runtime/workflow-board";
import {
  DEFAULT_SERVER_SETTINGS,
  WorkflowCardId,
  type ThreadId,
  type WorkflowBoardCardSummary,
  type WorkflowBoardStage,
  type WorkflowRunReference,
} from "@legioncode/contracts";
import { Link, useNavigate, useParams, useSearch } from "@tanstack/react-router";
import { T, useGT, useMessages } from "gt-react";
import { FolderInputIcon, KanbanIcon, PlusIcon, WorkflowIcon } from "lucide-react";
import { lazy, Suspense, useState, type KeyboardEvent, type ReactNode } from "react";

import { isElectron } from "~/env";
import { cn } from "../../lib/utils";
import { workspaceAreaProps } from "../../lib/workspaceFocus";
import {
  useAllEnvironmentProjectSnapshotsReady,
  useServerConfigs,
  useThreadShellsForProjectRefs,
} from "../../state/entities";
import {
  useConnectedEnvironmentIds,
  useEnvironmentProviders,
  usePrimaryEnvironmentId,
} from "../../state/environments";
import { useEnvironmentQuery } from "../../state/query";
import { workflowBoard } from "../../state/workflowBoard";
import { useSettingsProjectGroups } from "../settings/useSettingsProjectGroups";
import { Badge } from "../ui/badge";
import { Button } from "../ui/button";
import { Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from "../ui/empty";
import { Select, SelectItem, SelectPopup, SelectTrigger, SelectValue } from "../ui/select";
import { WorkbenchPage } from "../workbench/WorkbenchPage";
import { resolveWorkbenchLayer, type WorkbenchLayer } from "../workbench/workbench.logic";
import {
  activeWorkflowPaneTab,
  toggleWorkflowPaneTab,
  type WorkflowPaneState,
} from "../workflows/workflowPane.logic";
import {
  WorkspaceBreadcrumb,
  WorkspaceBreadcrumbItem,
  WorkspaceBreadcrumbSeparator,
  WorkspaceBreadcrumbText,
} from "../WorkspaceBreadcrumb";
import { WorkspacePageHeader } from "../WorkspacePageHeader";
import { WorkflowBoardCardWorkspace } from "./WorkflowBoardCardWorkspace";
import { WorkflowBoardCliImportDialog } from "./WorkflowBoardCliImportDialog";
import { WorkflowBoardCreateCardDialog } from "./WorkflowBoardCreateCardDialog";
import { WorkflowBoardDecisionsWorkspace } from "./WorkflowBoardDecisionsWorkspace";
import { WorkflowBoardDesignWorkspace } from "./WorkflowBoardDesignWorkspace";
import { WorkflowBoardOverview } from "./WorkflowBoardOverview";
import { WorkflowBoardExecutionObjective } from "./WorkflowBoardExecutionObjective";
import { WorkflowBoardProductWorkspace } from "./WorkflowBoardProductWorkspace";
import { WorkflowBoardReleaseWorkspace } from "./WorkflowBoardReleaseWorkspace";
import {
  WorkflowBoardTransitionDialog,
  type WorkflowBoardPendingTransition,
} from "./WorkflowBoardTransitionDialog";
import {
  resolveWorkflowBoardProjectTarget,
  type WorkflowBoardSearch,
  type WorkflowBoardTab,
} from "./workflowBoard.logic";

const StageWorkspace = lazy(() => import("./spatial/StageWorkspace"));
const WorkflowPane = lazy(() => import("../workflows/WorkflowPane"));

function BoardNotice(props: { readonly title: string; readonly description: ReactNode }) {
  return (
    <div className="flex min-h-0 flex-1 items-center justify-center p-6">
      <Empty>
        <EmptyHeader>
          <EmptyMedia variant="icon">
            <KanbanIcon />
          </EmptyMedia>
          <EmptyTitle>{props.title}</EmptyTitle>
          <EmptyDescription>{props.description}</EmptyDescription>
        </EmptyHeader>
      </Empty>
    </div>
  );
}

function StageSidebarCardButton(props: {
  readonly card: WorkflowBoardCardSummary;
  readonly selected: boolean;
  readonly onSelect: (card: WorkflowBoardCardSummary) => void;
}) {
  const messages = useMessages();
  const blocker = workflowBoardCardBlocker(props.card, messages);
  const nextAction = workflowBoardCardNextAction(props.card, messages);
  const approvalState = workflowBoardSpecApprovalState(props.card);
  const approvalVariant =
    approvalState === "approved" ? "success" : approvalState === "stale" ? "warning" : "secondary";
  const planState = workflowBoardPlanApprovalState(props.card);
  const planVariant =
    planState === "approved" ? "success" : planState === "stale" ? "warning" : "secondary";

  return (
    <button
      type="button"
      onClick={() => props.onSelect(props.card)}
      aria-pressed={props.selected}
      className={cn(
        "flex w-full cursor-pointer flex-col gap-2 rounded-lg border bg-card p-3 text-left transition-colors hover:bg-accent/50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring",
        props.selected ? "border-primary ring-1 ring-primary" : "border-border",
      )}
    >
      <div className="flex items-start justify-between gap-2">
        <span className="line-clamp-2 text-sm font-medium text-foreground">{props.card.title}</span>
        <Badge variant={props.card.status === "blocked" ? "error" : "outline"} size="sm">
          {workflowBoardCardStatusLabel(props.card.status, messages)}
        </Badge>
      </div>
      {blocker !== null ? (
        <p className="line-clamp-2 text-xs text-destructive-foreground">{blocker}</p>
      ) : props.card.currentTask !== null ? (
        <p className="line-clamp-2 text-xs text-muted-foreground">{props.card.currentTask}</p>
      ) : null}
      <div className="flex flex-wrap items-center justify-between gap-2">
        <span className="text-xs font-medium text-muted-foreground">{nextAction}</span>
        <div className="flex flex-wrap items-center gap-1">
          {isWorkflowBoardCardShipped(props.card) ? (
            <Badge variant="success" size="sm">
              {workflowBoardDeliveryStatusLabel("shipped", messages)}
            </Badge>
          ) : null}
          <Badge variant={approvalVariant} size="sm">
            {workflowBoardSpecApprovalLabel(props.card.specApprovalStatus, messages)}
          </Badge>
          {props.card.planApprovalStatus !== undefined && props.card.planApprovalStatus !== null ? (
            <Badge variant={planVariant} size="sm">
              {workflowBoardPlanApprovalLabel(props.card.planApprovalStatus, messages)}
            </Badge>
          ) : null}
        </div>
      </div>
    </button>
  );
}

const BOARD_TABS: readonly WorkflowBoardTab[] = ["overview", ...WORKFLOW_BOARD_STAGES];

export function WorkflowBoardPage({
  spatialDefault = false,
}: { readonly spatialDefault?: boolean } = {}) {
  const [spatial, setSpatial] = useState(() => {
    if (!spatialDefault) return false;
    try {
      return localStorage.getItem("legioncode:workspace:view") !== "board";
    } catch {
      return true;
    }
  });
  const gt = useGT();
  const messages = useMessages();
  const navigate = useNavigate();
  const { projectKey } = useParams({ from: "/_chat/projects/$projectKey/board" });
  const search = useSearch({ from: "/_chat/projects/$projectKey/board" });

  const projectGroups = useSettingsProjectGroups();
  const allProjectSnapshotsReady = useAllEnvironmentProjectSnapshotsReady();
  const serverConfigs = useServerConfigs();
  const connectedEnvironmentIds = useConnectedEnvironmentIds();
  const primaryEnvironmentId = usePrimaryEnvironmentId();
  const providersByEnvironment = useEnvironmentProviders();

  const target = resolveWorkflowBoardProjectTarget({
    projectGroups,
    projectKey,
    requestedEnvironmentId: search.env,
    requestedProjectId: search.projectId,
    serverConfigs,
    connectedEnvironmentIds,
    primaryEnvironmentId,
  });

  const activeEnvironmentId = target.environmentId;
  const activeProjectId = target.projectId;
  const activeMember = target.member;
  const canReadBoard = useAtomValue(workflowBoard.readPermissionAtom(activeEnvironmentId));
  const canCreateCard = useAtomValue(workflowBoard.createCard.permissionAtom(activeEnvironmentId));

  const boardEnabled =
    target.availability === "enabled" && activeEnvironmentId !== null && activeProjectId !== null;
  const environment =
    activeEnvironmentId !== null ? serverConfigs.get(activeEnvironmentId)?.environment : undefined;
  const capabilities = environment?.capabilities;
  const activeServerConfig =
    activeEnvironmentId !== null ? serverConfigs.get(activeEnvironmentId) : undefined;
  const workbenchSupported =
    boardEnabled &&
    canReadBoard &&
    isHarnessWorkbenchEnabled({
      settings: activeServerConfig?.settings,
      capabilities,
    });

  const activeLayer: WorkbenchLayer = resolveWorkbenchLayer(search.layer, "overview");
  const productTargetSupported = isProjectProductWorkflowSupported(capabilities);
  const decisionsSupported = isProjectDecisionsWorkflowSupported(capabilities);
  const designSupported = isProjectDesignWorkflowSupported(capabilities);
  const releaseSupported = isProjectReleaseWorkflowSupported(capabilities);
  const workflowContextAvailable = (capabilities?.projectProductWorkflowVersion ?? 0) >= 7;

  const snapshotQuery = useEnvironmentQuery(
    boardEnabled && canReadBoard
      ? workflowBoard.boardSnapshot({
          environmentId: activeEnvironmentId,
          input: { projectId: activeProjectId },
        })
      : null,
  );

  const productTargetQuery = useEnvironmentQuery(
    boardEnabled && productTargetSupported && canReadBoard
      ? workflowBoard.productTarget({
          environmentId: activeEnvironmentId,
          input: { projectId: activeProjectId },
        })
      : null,
  );

  const requestedStage =
    search.stage ?? snapshotQuery.data?.cards.find((c) => c.cardId === search.card)?.stage;
  const designQuery = useEnvironmentQuery(
    boardEnabled &&
      designSupported &&
      canReadBoard &&
      (search.design || (spatial && requestedStage === "plan"))
      ? workflowBoard.design({
          environmentId: activeEnvironmentId,
          input: { projectId: activeProjectId },
        })
      : null,
  );

  const releaseQuery = useEnvironmentQuery(
    boardEnabled &&
      releaseSupported &&
      canReadBoard &&
      (search.release || (spatial && requestedStage === "ship"))
      ? workflowBoard.release({
          environmentId: activeEnvironmentId,
          input: { projectId: activeProjectId },
        })
      : null,
  );

  const selectedCardId =
    search.card !== undefined && search.card.trim() !== ""
      ? WorkflowCardId.make(search.card.trim())
      : null;

  const cardDetailQuery = useEnvironmentQuery(
    boardEnabled && canReadBoard && selectedCardId !== null && activeLayer === "overview"
      ? workflowBoard.cardDetail({
          environmentId: activeEnvironmentId,
          input: { cardId: selectedCardId, projectId: activeProjectId },
        })
      : null,
  );

  const projectThreads = useThreadShellsForProjectRefs(
    activeEnvironmentId !== null && activeProjectId !== null
      ? [scopeProjectRef(activeEnvironmentId, activeProjectId)]
      : [],
  );
  const existingWorktreePaths = [
    ...new Set(
      projectThreads.flatMap((thread) =>
        thread.worktreePath !== null && thread.worktreePath.trim() !== ""
          ? [thread.worktreePath]
          : [],
      ),
    ),
  ];

  const [createOpen, setCreateOpen] = useState(false);
  const [importOpen, setImportOpen] = useState(false);
  const [shipSidebarFilter, setShipSidebarFilter] = useState<"all" | "active" | "shipped">("all");
  const [inspectShipNonce, setInspectShipNonce] = useState(0);
  const [pendingTransition, setPendingTransition] = useState<WorkflowBoardPendingTransition | null>(
    null,
  );
  const [fileActions, setFileActions] = useState<HTMLElement | null>(null);

  const boardTabs: readonly WorkflowBoardTab[] = productTargetSupported
    ? [
        "overview",
        "product",
        ...(designSupported ? ["design" as const] : []),
        ...(decisionsSupported ? ["decisions" as const] : []),
        ...WORKFLOW_BOARD_STAGES,
        ...(releaseSupported ? ["release" as const] : []),
      ]
    : BOARD_TABS;
  const projectTab = (["release", "design", "decisions", "product"] as const).find(
    (tab) => boardTabs.includes(tab) && search[tab],
  );
  const stage =
    projectTab === "release"
      ? "ship"
      : projectTab === "design"
        ? "plan"
        : projectTab
          ? "spec"
          : (requestedStage ?? "spec");
  const activeTab: WorkflowBoardTab = projectTab ?? search.stage ?? "overview";

  const updateSearch = (next: WorkflowBoardSearch) => {
    void navigate({
      to: "/projects/$projectKey/board",
      params: { projectKey },
      search: next,
      replace: !spatial,
    });
  };

  const selectTab = (tab: WorkflowBoardTab) => {
    if (tab === "product" || tab === "design" || tab === "decisions" || tab === "release") {
      updateSearch({
        ...(activeEnvironmentId !== null ? { env: activeEnvironmentId } : {}),
        ...(activeProjectId !== null ? { projectId: activeProjectId } : {}),
        [tab]: true,
      });
      return;
    }
    updateSearch({
      ...(activeEnvironmentId !== null ? { env: activeEnvironmentId } : {}),
      ...(activeProjectId !== null ? { projectId: activeProjectId } : {}),
      ...(selectedCardId !== null ? { card: selectedCardId } : {}),
      ...(tab === "overview" ? {} : { stage: tab }),
    });
  };

  const handleTabListKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
    const currentIndex = boardTabs.indexOf(activeTab);
    let nextTab: WorkflowBoardTab | undefined;
    if (event.key === "ArrowRight") {
      nextTab = boardTabs[(currentIndex + 1) % boardTabs.length];
    } else if (event.key === "ArrowLeft") {
      nextTab = boardTabs[(currentIndex - 1 + boardTabs.length) % boardTabs.length];
    } else if (event.key === "Home") {
      nextTab = boardTabs[0];
    } else if (event.key === "End") {
      nextTab = boardTabs[boardTabs.length - 1];
    }
    if (nextTab === undefined) return;
    event.preventDefault();
    selectTab(nextTab);
    document.getElementById(`workflow-board-tab-${nextTab}`)?.focus();
  };

  const selectCard = (cardId: WorkflowCardId, stage?: WorkflowBoardStage) => {
    const nextStage = stage ?? search.stage;
    updateSearch({
      ...(activeEnvironmentId !== null ? { env: activeEnvironmentId } : {}),
      ...(activeProjectId !== null ? { projectId: activeProjectId } : {}),
      card: cardId,
      ...(nextStage === undefined ? {} : { stage: nextStage }),
    });
  };

  const baseBoardParams = (): WorkflowBoardSearch => ({
    ...(activeEnvironmentId !== null ? { env: activeEnvironmentId } : {}),
    ...(activeProjectId !== null ? { projectId: activeProjectId } : {}),
    ...(selectedCardId !== null ? { card: selectedCardId } : {}),
    ...(search.stage !== undefined ? { stage: search.stage } : {}),
  });

  const selectLayer = (nextLayer: WorkbenchLayer) => {
    updateSearch({
      ...baseBoardParams(),
      ...(nextLayer === "overview" ? {} : { layer: nextLayer }),
    });
  };

  const editingDefinitions =
    activeLayer === "loops" && (search.definitions === true || search.file !== undefined);
  const loopPane: WorkflowPaneState =
    activeLayer !== "loops" ||
    activeEnvironmentId === null ||
    editingDefinitions ||
    search.pane === undefined
      ? {}
      : search.tab === undefined
        ? { pane: search.pane }
        : { pane: search.pane, tab: search.tab };
  const loopPaneOpen = loopPane.pane !== undefined;
  const shownLoopTab = activeWorkflowPaneTab(loopPane);

  const toggleLoopPane = (runId: string, tab: Parameters<typeof toggleWorkflowPaneTab>[1]) =>
    updateSearch({
      ...baseBoardParams(),
      layer: "loops",
      run: runId,
      ...toggleWorkflowPaneTab(loopPane, tab),
    });

  const availabilityNotice = workflowBoardAvailabilityNotice(target.availability, messages);
  const projectNotFoundNotice = workflowBoardProjectNotFoundNotice(messages);
  const readPermissionNotice = workflowBoardReadPermissionNotice(messages);

  const allCards = snapshotQuery.data?.cards ?? [];
  const columns = groupWorkflowBoardCards(allCards);
  const activeStageCards =
    activeTab === "overview" ||
    activeTab === "product" ||
    activeTab === "design" ||
    activeTab === "release" ||
    activeTab === "decisions"
      ? []
      : activeTab === "ship"
        ? shipSidebarFilter === "active"
          ? columns.ship
          : shipSidebarFilter === "shipped"
            ? columns.completed
            : [...columns.ship, ...columns.completed]
        : columns[activeTab];
  const providers =
    activeEnvironmentId !== null ? (providersByEnvironment.get(activeEnvironmentId) ?? []) : [];
  const serverSettings = activeServerConfig?.settings ?? DEFAULT_SERVER_SETTINGS;

  const headerNode = (
    <WorkspacePageHeader
      electron={isElectron}
      reserveNativeControls={!loopPaneOpen}
      className="border-b"
    >
      <WorkspaceBreadcrumb ariaLabel={gt("Workflow board breadcrumb")} className="flex-1">
        <WorkspaceBreadcrumbItem>
          <Link
            to="/projects/$projectKey/board"
            params={{ projectKey }}
            search={{
              ...(activeEnvironmentId ? { env: activeEnvironmentId } : {}),
              ...(activeProjectId ? { projectId: activeProjectId } : {}),
              stage,
            }}
            className="inline-flex min-w-0 max-w-full cursor-pointer items-center rounded-sm text-muted-foreground transition-colors hover:text-foreground focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring"
          >
            <WorkspaceBreadcrumbText>
              {target.group?.displayName ?? projectKey}
            </WorkspaceBreadcrumbText>
          </Link>
        </WorkspaceBreadcrumbItem>
        <WorkspaceBreadcrumbSeparator>
          <WorkspaceBreadcrumbText>/</WorkspaceBreadcrumbText>
        </WorkspaceBreadcrumbSeparator>
        <WorkspaceBreadcrumbItem current={!editingDefinitions}>
          {editingDefinitions ? (
            <button
              type="button"
              onClick={() =>
                updateSearch({
                  ...baseBoardParams(),
                  layer: "loops",
                  ...(search.run !== undefined ? { run: search.run } : {}),
                })
              }
              className="inline-flex min-w-0 max-w-full cursor-pointer items-center rounded-sm text-muted-foreground transition-colors hover:text-foreground focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring"
            >
              <WorkspaceBreadcrumbText>
                <T>Workflow board</T>
              </WorkspaceBreadcrumbText>
            </button>
          ) : (
            <h1 className="truncate">{spatial ? gt("Workspace") : gt("Workflow board")}</h1>
          )}
        </WorkspaceBreadcrumbItem>
      </WorkspaceBreadcrumb>

      {target.candidates.length > 1 && activeMember !== null ? (
        <Select
          value={`${activeMember.environmentId}:${activeMember.id}`}
          onValueChange={(value) => {
            if (typeof value !== "string") return;
            const picked = target.candidates.find(
              (candidate) => `${candidate.environmentId}:${candidate.id}` === value,
            );
            if (picked === undefined) return;
            setCreateOpen(false);
            setImportOpen(false);
            setPendingTransition(null);
            setShipSidebarFilter("all");
            updateSearch({
              env: picked.environmentId,
              projectId: picked.id,
              ...(activeLayer === "overview" ? {} : { layer: activeLayer }),
              ...(projectTab !== undefined
                ? { [projectTab]: true }
                : search.stage !== undefined
                  ? { stage: search.stage }
                  : {}),
            });
          }}
        >
          <SelectTrigger size="sm" aria-label={gt("Checkout")}>
            <SelectValue>{activeMember.environmentLabel ?? activeMember.environmentId}</SelectValue>
          </SelectTrigger>
          <SelectPopup>
            {target.candidates.map((candidate) => (
              <SelectItem
                key={`${candidate.environmentId}:${candidate.id}`}
                value={`${candidate.environmentId}:${candidate.id}`}
              >
                {candidate.environmentLabel ?? candidate.environmentId}
              </SelectItem>
            ))}
          </SelectPopup>
        </Select>
      ) : null}

      {editingDefinitions && search.file !== undefined ? (
        <div ref={setFileActions} className="flex shrink-0 items-center gap-2" />
      ) : null}

      {spatialDefault && boardEnabled && activeLayer === "overview" ? (
        <Button
          size="sm"
          variant="ghost"
          onClick={() => {
            setSpatial(!spatial);
            try {
              localStorage.setItem("legioncode:workspace:view", spatial ? "board" : "map");
            } catch {
              /* Session-only preference. */
            }
          }}
        >
          {spatial ? gt("Board view") : gt("Map view")}
        </Button>
      ) : null}
      <Button size="sm" variant="outline" render={<Link to="/workflows" />}>
        <WorkflowIcon />
        <T>Open workflows</T>
      </Button>

      {boardEnabled && activeLayer === "overview" ? (
        <>
          <Button
            size="sm"
            variant="outline"
            disabled={!canCreateCard}
            onClick={() => setImportOpen(true)}
          >
            <FolderInputIcon />
            <T>Import CLI project</T>
          </Button>
          <Button size="sm" disabled={!canCreateCard} onClick={() => setCreateOpen(true)}>
            <PlusIcon />
            {spatial ? gt("New feature") : gt("New card")}
          </Button>
        </>
      ) : null}
    </WorkspacePageHeader>
  );

  const renderFeature = (onOpenAgent?: (thread: ThreadId) => void) => {
    if (activeEnvironmentId === null || activeProjectId === null || !activeMember) return null;
    return selectedCardId === null ? (
      <BoardNotice
        title={gt("Select a card")}
        description={gt("Pick a card from this stage or create a new card.")}
      />
    ) : cardDetailQuery.error !== null ? (
      <BoardNotice title={gt("Could not load card")} description={cardDetailQuery.error} />
    ) : cardDetailQuery.data === null ? (
      <p className="p-6 text-sm text-muted-foreground" role="status">
        <T>Loading card…</T>
      </p>
    ) : (
      <WorkflowBoardCardWorkspace
        key={`${activeEnvironmentId}:${activeProjectId}:${cardDetailQuery.data.cardId}`}
        environmentId={activeEnvironmentId}
        workflowContextAvailable={workflowContextAvailable}
        nativeAdoptionAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 40}
        nativeMethodCompletionAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 41}
        nativeIntegrationMethodsAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 44}
        nativeReviewRemediationAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 54}
        nativeStageDraftAuthorizationAvailable={
          (capabilities?.projectProductWorkflowVersion ?? 0) >= 55
        }
        nativePlanDraftAuthorizationAvailable={
          (capabilities?.projectProductWorkflowVersion ?? 0) >= 57
        }
        nativeComponentAssuranceAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 50}
        nativeComponentAssuranceSetAvailable={
          (capabilities?.projectProductWorkflowVersion ?? 0) >= 56
        }
        nativeVerificationOutputAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 58}
        nativeTitleReconciliationAvailable={
          (capabilities?.projectProductWorkflowVersion ?? 0) >= 59
        }
        nativeTitleSourceReviewAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 61}
        nativeCliSourceReturnAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 63}
        nativeCliOriginalSourceRestorationAvailable={
          (capabilities?.projectProductWorkflowVersion ?? 0) >= 65
        }
        intakeSourceAssessmentAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 66}
        nativeMixedMethodsAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 49}
        nativeCliDecisionAdoptionAvailable={
          (capabilities?.projectProductWorkflowVersion ?? 0) >= 42
        }
        planOutcomesAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 26}
        explicitOutcomeClearAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 35}
        exclusiveResourcesAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 51}
        immutableCheckCandidatesAvailable={
          environment?.platform?.os === "linux" &&
          (capabilities?.projectProductWorkflowVersion ?? 0) >= 37
        }
        preventiveControlsAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 59}
        taskHierarchyAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 64}
        testingIntentAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 23}
        testingOrderEvidenceAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 29}
        preparationAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 30}
        riskProbeAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 32}
        retirementGateAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 33}
        decisionGraphAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 34}
        stdoutEqualsSupported={(capabilities?.projectProductWorkflowVersion ?? 0) >= 22}
        checkObservationSupported={(capabilities?.projectProductWorkflowVersion ?? 0) >= 25}
        acceptanceMethodCatalogAvailable={isAcceptanceMethodCatalogSupported(capabilities)}
        criterionApplicabilityAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 20}
        changedTaskOutputsAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 19}
        decisionFollowupAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 11}
        decisionInvestigationProbeAvailable={
          (capabilities?.projectProductWorkflowVersion ?? 0) >= 67
        }
        decisionRevisionAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 68}
        decisionDelegationAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 10}
        acceptanceProceduresAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 8}
        changeDispositionAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 13}
        projectId={activeProjectId}
        workspaceRoot={activeMember.workspaceRoot}
        card={cardDetailQuery.data}
        spatial={spatial}
        onOpenAgent={onOpenAgent}
        requestedStage={spatial ? stage : search.stage}
        selectedDecisionId={
          cardDetailQuery.data.cardId === selectedCardId ? search.decision : undefined
        }
        inspectShipNonce={inspectShipNonce}
        providers={providers}
        settings={serverSettings}
        existingWorktreePaths={existingWorktreePaths}
        onStageStarted={(startedThread: ThreadId) => {
          onOpenAgent?.(startedThread);
          cardDetailQuery.refresh();
        }}
        onCardRefresh={() => {
          cardDetailQuery.refresh();
        }}
        onRequestTransition={(card, transition) => setPendingTransition({ card, transition })}
      />
    );
  };
  const renderProjectTool = (tab: "product" | "design" | "release" | "decisions") => {
    if (activeEnvironmentId === null || activeProjectId === null) return null;
    return tab === "decisions" ? (
      <WorkflowBoardDecisionsWorkspace
        key={JSON.stringify([activeEnvironmentId, activeProjectId])}
        environmentId={activeEnvironmentId}
        projectId={activeProjectId}
        onOpenCard={(cardId, decisionId) =>
          updateSearch({
            env: activeEnvironmentId,
            projectId: activeProjectId,
            card: cardId,
            stage: "spec",
            decision: decisionId,
          })
        }
      />
    ) : tab === "design" ? (
      designQuery.error !== null ? (
        <BoardNotice title={gt("Could not load design")} description={designQuery.error} />
      ) : designQuery.data === null ? (
        <p className="p-6 text-sm text-muted-foreground" role="status">
          <T>Loading design…</T>
        </p>
      ) : (
        <WorkflowBoardDesignWorkspace
          artifactDependenciesAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 58}
          sourceInspectionAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 16}
          key={JSON.stringify([activeEnvironmentId, activeProjectId])}
          environmentId={activeEnvironmentId}
          snapshot={designQuery.data}
          requirements={
            productTargetQuery.data?.accepted != null &&
            productTargetQuery.data.accepted.baselineId === designQuery.data.currentBaselineId
              ? productTargetQuery.data.accepted.target.requirements
              : []
          }
          onRefresh={designQuery.refresh}
        />
      )
    ) : tab === "release" ? (
      releaseQuery.error !== null ? (
        <BoardNotice
          title={gt("Could not load release candidates")}
          description={releaseQuery.error}
        />
      ) : releaseQuery.data === null ? (
        <p className="p-6 text-sm text-muted-foreground" role="status">
          <T>Loading release candidates…</T>
        </p>
      ) : (
        <WorkflowBoardReleaseWorkspace
          key={JSON.stringify([activeEnvironmentId, activeProjectId])}
          environmentId={activeEnvironmentId}
          snapshot={releaseQuery.data}
          classifiedObservationsAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 27}
          ongoingObservationsAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 24}
          gitIntegrationAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 28}
          nativeCheckAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 39}
          localDeliveryAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 60}
          integrationRefAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 52}
          integrationRefRecoveryAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 53}
          managedDelivery={isManagedReleaseDeliverySupported(capabilities)}
          accessSetupSupported={(capabilities?.projectProductWorkflowVersion ?? 0) >= 9}
          releaseExceptionsAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 12}
          target={
            productTargetQuery.data?.accepted != null &&
            productTargetQuery.data.accepted.baselineId === releaseQuery.data.currentBaselineId
              ? productTargetQuery.data.accepted.target
              : null
          }
          onRefresh={releaseQuery.refresh}
          onOpenDecision={(cardId, decisionId) =>
            updateSearch({
              env: activeEnvironmentId,
              projectId: activeProjectId,
              card: cardId,
              stage: "spec",
              decision: decisionId,
            })
          }
        />
      )
    ) : productTargetQuery.error !== null ? (
      <BoardNotice
        title={gt("Could not load product target")}
        description={productTargetQuery.error}
      />
    ) : productTargetQuery.data === null || snapshotQuery.data === null ? (
      <p className="p-6 text-sm text-muted-foreground" role="status">
        <T>Loading product target…</T>
      </p>
    ) : (
      <WorkflowBoardProductWorkspace
        key={JSON.stringify([activeEnvironmentId, activeProjectId])}
        decisionLinksAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 15}
        archivedCliTitlesAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 60}
        releaseExceptionsAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 12}
        environmentId={activeEnvironmentId}
        projectId={activeProjectId}
        snapshot={productTargetQuery.data}
        cards={allCards}
        onOpenCard={(card) => selectCard(card.cardId, card.stage)}
        onRefresh={productTargetQuery.refresh}
      />
    );
  };
  const renderObjective = () => {
    if (activeEnvironmentId === null || activeProjectId === null) return null;
    return isExecutionObjectiveSupported(capabilities) ? (
      <WorkflowBoardExecutionObjective
        verificationAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 14}
        automaticVerificationAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 17}
        reviewAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 18}
        orderedReviewAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 31}
        shipAcceptanceAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 36}
        releaseIntegrationAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 38}
        releaseChecksAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 45}
        onOpenExecutionCard={(cardId) => selectCard(cardId, "execute")}
        key={JSON.stringify([activeEnvironmentId, activeProjectId])}
        environmentId={activeEnvironmentId}
        projectId={activeProjectId}
        cards={allCards}
      />
    ) : null;
  };
  const overviewBody = (
    <>
      {target.group === null && !allProjectSnapshotsReady ? (
        <p className="p-6 text-sm text-muted-foreground" role="status">
          <T>Loading workflow board…</T>
        </p>
      ) : target.group === null ||
        activeMember === null ||
        activeEnvironmentId === null ||
        activeProjectId === null ? (
        <BoardNotice
          title={projectNotFoundNotice.title}
          description={projectNotFoundNotice.description}
        />
      ) : target.availability === "loading" ? (
        <p className="p-6 text-sm text-muted-foreground" role="status">
          <T>Loading workflow board…</T>
        </p>
      ) : availabilityNotice !== null ? (
        <BoardNotice
          title={availabilityNotice.title}
          description={
            availabilityNotice.action === "open-labs-settings" ? (
              <T>
                Enable Workflows in{" "}
                <Link
                  to="/settings/labs"
                  className="rounded-sm underline underline-offset-2 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring"
                >
                  Settings → Labs
                </Link>{" "}
                to use the project workflow board.
              </T>
            ) : (
              availabilityNotice.description
            )
          }
        />
      ) : !canReadBoard ? (
        <BoardNotice
          title={readPermissionNotice.title}
          description={readPermissionNotice.description}
        />
      ) : spatial ? (
        <Suspense
          fallback={
            <p className="p-6">
              <T>Loading workspace…</T>
            </p>
          }
        >
          <StageWorkspace
            key={JSON.stringify([activeEnvironmentId, activeProjectId])}
            environmentId={activeEnvironmentId}
            projectId={activeProjectId}
            workspaceRoot={activeMember.workspaceRoot}
            title={target.group.displayName}
            stage={stage}
            cards={allCards}
            cardId={selectedCardId}
            card={cardDetailQuery.data?.cardId === selectedCardId ? cardDetailQuery.data : null}
            error={snapshotQuery.error ?? cardDetailQuery.error}
            loading={snapshotQuery.data === null}
            product={productTargetQuery.data}
            design={designQuery.data}
            release={releaseQuery.error ? null : releaseQuery.data}
            architectureEnabled={capabilities?.nativeArchitecture === true}
            assistantEnabled={capabilities?.nativeTileAssistant === true}
            providers={providers}
            settings={serverSettings}
            maintenanceAvailable={productTargetSupported}
            existingWorktreePaths={existingWorktreePaths}
            canCreate={canCreateCard}
            onCreate={() => setCreateOpen(true)}
            onFocus={(nextStage, card) =>
              updateSearch({
                env: activeEnvironmentId,
                projectId: activeProjectId,
                stage: nextStage,
                ...(card ? { card } : {}),
              })
            }
            feature={renderFeature}
            initialTool={
              projectTab ??
              (search.decision || (stage === "ship" && inspectShipNonce) ? "feature" : undefined)
            }
            toolRequest={JSON.stringify([projectTab, search.decision, inspectShipNonce])}
            projectTools={{
              ...(productTargetSupported ? { product: renderProjectTool("product") } : {}),
              ...(decisionsSupported ? { decisions: renderProjectTool("decisions") } : {}),
              ...(designSupported ? { design: renderProjectTool("design") } : {}),
              ...(releaseSupported ? { release: renderProjectTool("release") } : {}),
              ...(isExecutionObjectiveSupported(capabilities)
                ? { objective: renderObjective() }
                : {}),
            }}
            workbench={workbenchSupported ? selectLayer : undefined}
            artifactDependencies={(capabilities?.projectProductWorkflowVersion ?? 0) >= 58}
          />
        </Suspense>
      ) : (
        <div className="flex min-h-0 flex-1 flex-col">
          <div
            role="tablist"
            aria-label={gt("Workflow board stages")}
            onKeyDown={handleTabListKeyDown}
            className="flex shrink-0 items-center gap-1 overflow-x-auto border-b px-4 py-2"
          >
            <Button
              id="workflow-board-tab-overview"
              role="tab"
              type="button"
              size="xs"
              variant={activeTab === "overview" ? "secondary" : "ghost"}
              aria-selected={activeTab === "overview"}
              aria-controls="workflow-board-tabpanel-overview"
              tabIndex={activeTab === "overview" ? 0 : -1}
              onClick={() => selectTab("overview")}
            >
              <T>Overview</T>
            </Button>
            {productTargetSupported ? (
              <Button
                id="workflow-board-tab-product"
                role="tab"
                type="button"
                size="xs"
                variant={activeTab === "product" ? "secondary" : "ghost"}
                aria-selected={activeTab === "product"}
                aria-controls="workflow-board-tabpanel-product"
                tabIndex={activeTab === "product" ? 0 : -1}
                onClick={() => selectTab("product")}
              >
                <T>Product</T>
              </Button>
            ) : null}
            {designSupported ? (
              <Button
                id="workflow-board-tab-design"
                role="tab"
                type="button"
                size="xs"
                variant={activeTab === "design" ? "secondary" : "ghost"}
                aria-selected={activeTab === "design"}
                aria-controls="workflow-board-tabpanel-design"
                tabIndex={activeTab === "design" ? 0 : -1}
                onClick={() => selectTab("design")}
              >
                <T>Design</T>
              </Button>
            ) : null}
            {decisionsSupported ? (
              <Button
                id="workflow-board-tab-decisions"
                role="tab"
                type="button"
                size="xs"
                variant={activeTab === "decisions" ? "secondary" : "ghost"}
                aria-selected={activeTab === "decisions"}
                aria-controls="workflow-board-tabpanel-decisions"
                tabIndex={activeTab === "decisions" ? 0 : -1}
                onClick={() => selectTab("decisions")}
              >
                <T>Decisions</T>
              </Button>
            ) : null}
            {WORKFLOW_BOARD_STAGES.map((stage) => (
              <Button
                key={stage}
                id={`workflow-board-tab-${stage}`}
                role="tab"
                type="button"
                size="xs"
                variant={activeTab === stage ? "secondary" : "ghost"}
                aria-selected={activeTab === stage}
                aria-controls={`workflow-board-tabpanel-${stage}`}
                tabIndex={activeTab === stage ? 0 : -1}
                onClick={() => selectTab(stage)}
              >
                {workflowBoardStageLabel(stage, messages)} ({columns[stage].length})
              </Button>
            ))}
            {releaseSupported ? (
              <Button
                id="workflow-board-tab-release"
                role="tab"
                type="button"
                size="xs"
                variant={activeTab === "release" ? "secondary" : "ghost"}
                aria-selected={activeTab === "release"}
                aria-controls="workflow-board-tabpanel-release"
                tabIndex={activeTab === "release" ? 0 : -1}
                onClick={() => selectTab("release")}
              >
                <T>Verification &amp; Release</T>
              </Button>
            ) : null}
          </div>

          <div
            role="tabpanel"
            id={`workflow-board-tabpanel-${activeTab}`}
            aria-labelledby={`workflow-board-tab-${activeTab}`}
            className="flex min-h-0 flex-1 flex-col"
          >
            {activeTab === "product" ||
            activeTab === "design" ||
            activeTab === "decisions" ||
            activeTab === "release" ? (
              renderProjectTool(activeTab)
            ) : snapshotQuery.error !== null ? (
              <BoardNotice
                title={gt("Could not load workflow board")}
                description={snapshotQuery.error}
              />
            ) : snapshotQuery.data === null ? (
              <p className="p-6 text-sm text-muted-foreground" role="status">
                <T>Loading workflow board…</T>
              </p>
            ) : activeTab === "overview" ? (
              <WorkflowBoardOverview
                objectivePanel={renderObjective()}
                columns={columns}
                allCards={allCards}
                selectedCardId={selectedCardId}
                canOperate={canCreateCard}
                onSelectTab={selectTab}
                onSelectCard={(picked) => selectCard(picked.cardId, picked.stage)}
                onRequestTransition={(card, transition) =>
                  setPendingTransition({ card, transition })
                }
              />
            ) : (
              <div className="flex min-h-0 flex-1 flex-col md:flex-row">
                <div
                  {...workspaceAreaProps(
                    "board-stage-list",
                    1,
                    workflowBoardStageLabel(activeTab, messages),
                  )}
                  className="flex min-h-0 w-full shrink-0 flex-col gap-2 overflow-y-auto border-b p-3 md:w-72 md:border-e md:border-b-0"
                >
                  <div className="flex items-center justify-between px-1">
                    <h2 className="text-xs font-semibold uppercase text-muted-foreground">
                      {workflowBoardStageLabel(activeTab, messages)}
                    </h2>
                    <Badge variant="outline" size="sm">
                      {activeStageCards.length}
                    </Badge>
                  </div>
                  {activeTab === "ship" &&
                  (columns.ship.length > 0 || columns.completed.length > 0) ? (
                    <div
                      role="group"
                      aria-label={gt("Filter Ship cards")}
                      className="flex flex-wrap items-center gap-1 px-1"
                    >
                      <Button
                        type="button"
                        size="xs"
                        variant={shipSidebarFilter === "all" ? "secondary" : "ghost"}
                        aria-pressed={shipSidebarFilter === "all"}
                        onClick={() => setShipSidebarFilter("all")}
                      >
                        <T>All</T>
                      </Button>
                      <Button
                        type="button"
                        size="xs"
                        variant={shipSidebarFilter === "active" ? "secondary" : "ghost"}
                        aria-pressed={shipSidebarFilter === "active"}
                        onClick={() => setShipSidebarFilter("active")}
                      >
                        <T>In Ship</T>
                      </Button>
                      <Button
                        type="button"
                        size="xs"
                        variant={shipSidebarFilter === "shipped" ? "secondary" : "ghost"}
                        aria-pressed={shipSidebarFilter === "shipped"}
                        onClick={() => setShipSidebarFilter("shipped")}
                      >
                        <T>Accepted</T>
                      </Button>
                    </div>
                  ) : null}
                  {activeStageCards.length === 0 ? (
                    <div className="flex flex-col items-start gap-2 rounded-lg border border-dashed p-3">
                      <p className="text-xs text-muted-foreground">
                        <T>No cards in this stage.</T>
                      </p>
                      {activeTab === "spec" ? (
                        <div className="flex flex-wrap items-center gap-2">
                          <Button
                            size="xs"
                            variant="outline"
                            disabled={!canCreateCard}
                            onClick={() => setCreateOpen(true)}
                          >
                            <PlusIcon />
                            {spatial ? gt("New feature") : gt("New card")}
                          </Button>
                          <Button
                            size="xs"
                            variant="outline"
                            disabled={!canCreateCard}
                            onClick={() => setImportOpen(true)}
                          >
                            <FolderInputIcon />
                            <T>Import CLI project</T>
                          </Button>
                        </div>
                      ) : null}
                    </div>
                  ) : (
                    activeStageCards.map((card) => (
                      <StageSidebarCardButton
                        key={card.cardId}
                        card={card}
                        selected={selectedCardId === card.cardId}
                        onSelect={(picked) => selectCard(picked.cardId, activeTab)}
                      />
                    ))
                  )}
                </div>

                <div className="flex min-h-0 min-w-0 flex-1 flex-col">{renderFeature()}</div>
              </div>
            )}
          </div>
        </div>
      )}
    </>
  );

  const dialogsNode = (
    <>
      {boardEnabled && createOpen && activeEnvironmentId !== null && activeProjectId !== null ? (
        <WorkflowBoardCreateCardDialog
          open={createOpen}
          onOpenChange={setCreateOpen}
          environmentId={activeEnvironmentId}
          projectId={activeProjectId}
          providers={providers}
          settings={serverSettings}
          maintenanceAvailable={productTargetSupported}
          existingWorktreePaths={existingWorktreePaths}
          onCreated={(cardId) => selectCard(cardId, "spec")}
        />
      ) : null}

      {boardEnabled && importOpen && activeEnvironmentId !== null && activeProjectId !== null ? (
        <WorkflowBoardCliImportDialog
          open={importOpen}
          onOpenChange={setImportOpen}
          environmentId={activeEnvironmentId}
          projectId={activeProjectId}
          providers={providers}
          settings={serverSettings}
          existingWorktreePaths={existingWorktreePaths}
          onImported={(cardId, stage) => selectCard(cardId, stage)}
          nativeAdoptionAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 40}
          nativeMethodCompletionAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 41}
          nativeStrategyInputsAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 43}
          nativeOrderedTestingAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 46}
          nativeIntegrationMethodsAvailable={
            (capabilities?.projectProductWorkflowVersion ?? 0) >= 44
          }
          nativeComponentAssuranceAvailable={
            (capabilities?.projectProductWorkflowVersion ?? 0) >= 50
          }
          nativeMixedMethodsAvailable={(capabilities?.projectProductWorkflowVersion ?? 0) >= 49}
          nativeTitleReconciliationAvailable={
            (capabilities?.projectProductWorkflowVersion ?? 0) >= 59
          }
        />
      ) : null}

      {boardEnabled && activeEnvironmentId !== null ? (
        <WorkflowBoardTransitionDialog
          pending={pendingTransition}
          environmentId={activeEnvironmentId}
          onClose={() => setPendingTransition(null)}
          onCompleted={(nextStage) => {
            if (pendingTransition !== null) {
              selectCard(pendingTransition.card.cardId, nextStage);
            }
            cardDetailQuery.refresh();
          }}
          onInspectShip={(cardId) => {
            setPendingTransition(null);
            setInspectShipNonce((n) => n + 1);
            selectCard(cardId, "ship");
          }}
        />
      ) : null}
    </>
  );

  return (
    <WorkflowBoardAuthoringDrafts>
      <WorkbenchPage
        header={headerNode}
        activeLayer={boardEnabled && canReadBoard ? activeLayer : "overview"}
        onSelectLayer={selectLayer}
        showLayerNav={boardEnabled && canReadBoard && (!spatial || activeLayer !== "overview")}
        environmentId={activeEnvironmentId}
        projectId={activeProjectId}
        cardId={selectedCardId}
        runId={search.run ?? null}
        workbenchSupported={workbenchSupported}
        providers={providers}
        overviewContent={overviewBody}
        loopsProps={{
          environmentId: activeEnvironmentId,
          fileEnvironmentId: activeEnvironmentId,
          projectId: activeProjectId,
          workbenchSupported,
          editing: editingDefinitions,
          file: search.file ?? null,
          away: null,
          turnedOff: false,
          fileActions,
          selectedRunId: search.run ?? null,
          paneOpen: loopPaneOpen,
          shownTab: shownLoopTab,
          onOpenDefinitions: (file) =>
            updateSearch({
              ...baseBoardParams(),
              layer: "loops",
              ...(search.run !== undefined ? { run: search.run } : {}),
              definitions: true,
              ...(file === null ? {} : { file }),
            }),
          onSelectRun: (runId) =>
            updateSearch({
              ...baseBoardParams(),
              layer: "loops",
              ...(runId === null ? {} : { run: runId }),
            }),
          onOpenThread: (runId, thread) =>
            toggleLoopPane(runId, {
              thread: thread.threadId,
              ...(thread.environmentId === null ? {} : { env: thread.environmentId }),
            }),
          onOpenReference: (runId, reference: WorkflowRunReference) =>
            toggleLoopPane(runId, { kind: reference.kind, key: reference.key }),
        }}
        sidePane={
          activeEnvironmentId !== null && loopPaneOpen ? (
            <Suspense fallback={null}>
              <WorkflowPane
                environmentId={activeEnvironmentId}
                runId={search.run ?? null}
                state={loopPane}
                onChange={(next) =>
                  updateSearch({
                    ...baseBoardParams(),
                    layer: "loops",
                    ...(search.run !== undefined ? { run: search.run } : {}),
                    ...next,
                  })
                }
              />
            </Suspense>
          ) : null
        }
        sidePaneOpen={loopPaneOpen}
        dialogs={dialogsNode}
      />
    </WorkflowBoardAuthoringDrafts>
  );
}
