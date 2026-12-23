import type {
  WorkflowBoardCliSourceReturnSubject,
  WorkflowBoardCliSourceReturnReceipt,
} from "@legioncode/contracts";
import { ArchivedCliSourceReviews } from "./WorkflowBoardArchivedCliTitles";
import type {
  WorkflowBoardCliTitleSourceRevisionProposal,
  WorkflowBoardCliTitleSourceReviewReceipt,
} from "@legioncode/contracts";
import { WorkflowReleaseAccessValidation } from "./WorkflowReleaseAccessValidation";
import { WorkflowCardVerificationOutput } from "./WorkflowCardVerificationOutput";
import { WorkflowCardCliTitleReconciliation } from "./WorkflowCardCliTitleReconciliation";
import { WorkflowCardComponentAssuranceSet } from "./WorkflowCardComponentAssuranceSet";
import { AsyncResult } from "effect/reactivity";
import { WorkflowCardStageDraftAuthorization } from "./WorkflowCardStageDraftAuthorization";
import { ExecuteInspectSection } from "./WorkflowCardInspectSections";
import { WorkflowCardReviewRemediation } from "./WorkflowCardReviewRemediation";
import { WorkflowBoardIntegrationRefRecovery } from "./WorkflowBoardIntegrationRefRecovery";
import { WorkflowBoardIntegrationRefInspection } from "./WorkflowBoardIntegrationRefInspection";
import {
  CommandId,
  type WorkflowBoardCliVerificationOutputPreview,
  type WorkflowBoardCliTitleReconciliation,
  type WorkflowBoardCliVerificationOutputHistory,
  type WorkflowBoardVerificationOutputReceipt,
  DEFAULT_SERVER_SETTINGS,
  EnvironmentId,
  IsoDateTime,
  NonNegativeInt,
  PositiveInt,
  type ExecutionObjectiveProjection,
  type ProductDesignSnapshot,
  type ProductIntegrationRefPreview,
  type ProductIntegrationRefRecovery,
  type ProductReleaseSnapshot,
  type RequirementTraceability,
  ProjectId,
  ProviderInstanceId,
  ProviderDriverKind,
  type ServerProvider,
  type WorkflowBoardStageDraftAuthorization,
  type WorkflowBoardComponentAssuranceSetState,
  RunAttemptId,
  ThreadId,
  WorkflowBoardApprovalId,
  WorkflowBoardArtifactKey,
  WorkflowBoardNonGitArtifactKey,
  WorkflowBoardRequestError,
  WorkflowBoardStageRunId,
  WorkflowCardId,
  type ContextPackReport,
  type HarnessHealthReport,
  type ProductTargetSnapshot,
  type ProjectWorkflowBoardSnapshot,
  type WorkflowBoardCliDecisionAdoptionPreview,
  type WorkflowBoardReviewRemediationSnapshot,
  type WorkflowCardDetail,
  type WorkflowDecisionGraphRecord,
} from "@legioncode/contracts";
import * as Cause from "effect/Cause";
import { act, type ComponentProps, type ReactNode } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vite-plus/test";
import { WorkflowCardCliComparisonChoices } from "./WorkflowCardCliComparisonChoices";
import { WorkflowCardComponentAssurance } from "./WorkflowCardComponentAssurance";

const { Children, mocks } = vi.hoisted(() => ({
  Children: ({ children }: { children?: ReactNode }) => children,
  mocks: {
    isReady: true,
    environments: [] as Array<{
      environmentId: EnvironmentId;
      label: string;
      connection: { phase: "connected" | "connecting" | "disconnected" };
      serverConfig: {
        settings: typeof DEFAULT_SERVER_SETTINGS;
        environment: { capabilities: Record<string, boolean | number | undefined> };
      } | null;
    }>,
    projects: [] as Array<{
      environmentId: EnvironmentId;
      id: ProjectId;
      title: string;
      workspaceRoot: string;
      archivedAt: null;
    }>,
    canReadBoard: true,
    canReadProduct: true,
    canReadRelease: true,
    titlePreviewData: null as WorkflowBoardCliTitleReconciliation | null,
    titlePreviewSettled: true,
    sourceReviewHistory: [] as WorkflowBoardCliTitleSourceReviewReceipt[],
    sourceReturnPreview: null as typeof WorkflowBoardCliSourceReturnSubject.Type | null,
    sourceReturnHistory: [] as WorkflowBoardCliSourceReturnReceipt[],
    titleHistoryData: null as {
      receipts: Array<{
        commandId: CommandId;
        subject: WorkflowBoardCliTitleReconciliation;
        revision: typeof PositiveInt.Type;
        specDigest: string;
        acceptedBy: string;
        acceptedAt: IsoDateTime;
      }>;
      truncated: boolean;
    } | null,
    previewCliTitleReconciliation: vi.fn(),
    cliTitleReconciliationHistory: vi.fn(),
    refreshTitleHistory: vi.fn(),
    refreshTitlePreview: vi.fn(),
    outputPreviewData: null as WorkflowBoardCliVerificationOutputPreview | null,
    outputPreviewSuccess: null as AsyncResult.Success<
      WorkflowBoardCliVerificationOutputPreview,
      never
    > | null,
    outputHistoryData: null as WorkflowBoardCliVerificationOutputHistory | null,
    previewCliVerificationOutput: vi.fn(),
    cliVerificationOutputHistory: vi.fn(),
    refreshOutputPreview: vi.fn(),
    refreshOutputHistory: vi.fn(),
    objectiveData: null as ExecutionObjectiveProjection | null,
    executionObjective: vi.fn(),
    productData: null as ProductTargetSnapshot | null,
    productTarget: vi.fn(),
    integrationRefData: null as ProductIntegrationRefPreview | null,
    assuranceSetData: null as WorkflowBoardComponentAssuranceSetState | null,
    assuranceSetSuccess: null as AsyncResult.Success<
      WorkflowBoardComponentAssuranceSetState,
      never
    > | null,
    cliComponentAssuranceSet: vi.fn(),
    refreshAssuranceSet: vi.fn(),
    draftAuthorizationData: null as WorkflowBoardStageDraftAuthorization | null,
    stageDraftAuthorization: vi.fn(),
    refreshDraftAuthorization: vi.fn(),
    remediationData: null as WorkflowBoardReviewRemediationSnapshot | null,
    reviewRemediation: vi.fn(),
    refreshRemediation: vi.fn(),
    recoveryData: null as ProductIntegrationRefRecovery | null,
    integrationRefRecovery: vi.fn(),
    refreshRecovery: vi.fn(),
    previewIntegrationRef: vi.fn(),
    refreshIntegrationRef: vi.fn(),
    releaseData: null as ProductReleaseSnapshot | null,
    designData: null as ProductDesignSnapshot | null,
    design: vi.fn(),
    release: vi.fn(),
    tracePage: vi.fn(),
    tracePageData: null as RequirementTraceability | null,
    tracePageError: null as string | null,
    canOperate: true,
    snapshotData: null as ProjectWorkflowBoardSnapshot | null,
    snapshotFailure: null as unknown,
    snapshotPending: false,
    cardData: null as WorkflowCardDetail | null,
    cardFailure: null as unknown,
    cardDiffData: null as unknown,
    decisionGraphData: null as WorkflowDecisionGraphRecord | null,
    cliDecisionAdoptionData: null as WorkflowBoardCliDecisionAdoptionPreview | null,
    decisionGraph: vi.fn(),
    artifactData: null as unknown,
    harnessHealthData: null as HarnessHealthReport | null,
    contextPackData: null as ContextPackReport | null,
    navigationDispatch: vi.fn(),
    openSettings: vi.fn(),
    startOpeningEnvironmentThread: vi.fn(),
    confirmAutoApprove: true,
    pendingConfirmCallbacks: null as {
      readonly onConfirm: () => void;
      readonly onCancel?: () => void;
    } | null,
    deferConfirm: false,
    confirmCalls: [] as Array<{ title: string }>,
    promptValue: null as string | null,
    commandMocks: {
      applyReleaseCommand: vi.fn(),
      acceptCliTitleReconciliation: vi.fn(),
      proposeCliTitleSourceRevision: vi.fn(),
      reviewCliTitleSourceRevision: vi.fn(),
      returnCliSourceForRevision: vi.fn(),
      runCliVerificationOutput: vi.fn(),
      exportProductIntent: vi.fn(),
      approveSpec: vi.fn(),
      approvePlan: vi.fn(),
      confirmCliSpecMapping: vi.fn(),
      confirmCliPlanMapping: vi.fn(),
      selectCliComparisonOption: vi.fn(),
      bindCliComponentAssurance: vi.fn(),
      runCliComponentAssurance: vi.fn(),
      selectAcceptanceMethod: vi.fn(),
      approveDelivery: vi.fn(),
      applyExecutionObjectiveCommand: vi.fn(),
      pauseCard: vi.fn(),
      resumeCard: vi.fn(),
      retryStep: vi.fn(),
      returnForRevision: vi.fn(),
      recordManualAcceptance: vi.fn(),
      resolveFinding: vi.fn(),
      qualifyReviewFinding: vi.fn(),
      authorizeStageDraft: vi.fn(),
      revokeStageDraftAuthorization: vi.fn(),
      updateSettings: vi.fn(),
    },
  },
}));

vi.mock("expo-file-system", () => ({
  Directory: class {
    create() {}
  },
  File: class {
    exists = false;
    create() {}
    write() {}
  },
  Paths: { document: "memory://stage-workspaces" },
}));

vi.mock("react-native-svg", () => ({
  default: ({ children }: { children?: ReactNode }) => <div>{children}</div>,
  Path: () => null,
}));

vi.mock("react-native", () => ({
  Platform: { OS: "ios", Version: 18 },
  View: ({ children }: { children?: ReactNode }) => <div>{children}</div>,
  ScrollView: ({ children }: { children?: ReactNode }) => <div>{children}</div>,
  Pressable: ({
    children,
    disabled,
    onPress,
    accessibilityLabel,
    accessibilityRole,
    accessibilityState,
  }: {
    children?: ReactNode;
    disabled?: boolean;
    onPress?: () => void;
    accessibilityLabel?: string;
    accessibilityRole?: string;
    accessibilityState?: { checked?: boolean };
  }) => (
    <button
      type="button"
      disabled={disabled}
      role={accessibilityRole}
      aria-label={accessibilityLabel}
      aria-checked={accessibilityState?.checked}
      onClick={onPress}
    >
      {children}
    </button>
  ),
}));

vi.mock("react-native-safe-area-context", () => ({
  useSafeAreaInsets: () => ({ top: 0, right: 0, bottom: 0, left: 0 }),
}));

vi.mock("../../lib/uuid", () => ({ uuidv4: () => "method-command-id" }));

vi.mock("@react-navigation/native", () => ({
  StackActions: {
    push: (name: string, params?: unknown) => ({ type: "PUSH", payload: { name, params } }),
  },
  useNavigation: () => ({
    canGoBack: () => true,
    goBack: vi.fn(),
    dispatch: mocks.navigationDispatch,
  }),
}));

vi.mock("@effect/atom-react", () => ({
  useAtomValue: (atom: { readonly _tag?: string; readonly kind?: string }) => {
    if (atom?.kind === "providers") return [];
    if (atom?.kind === "read") return mocks.canReadBoard;
    if (atom?.kind === "readProduct") return mocks.canReadProduct;
    if (atom?.kind === "readRelease") return mocks.canReadRelease;
    if (atom?.kind === "operate") return mocks.canOperate;
    return new Set(mocks.environments.map((e) => e.environmentId));
  },
  useAtomSet: () => () => {},
}));

vi.mock("../../state/environments", () => ({
  useEnvironments: () => ({
    isReady: mocks.isReady,
    networkStatus: "online",
    environments: mocks.environments,
    presentationById: new Map(mocks.environments.map((e) => [e.environmentId, e])),
  }),
}));

vi.mock("../../state/entities", () => ({
  useProjects: () => mocks.projects,
  useThreadShell: () => null,
}));

vi.mock("../../state/threads", () => ({
  startOpeningEnvironmentThread: mocks.startOpeningEnvironmentThread,
}));

vi.mock("../../state/session", () => ({
  useEnvironmentsWithScope: (envs: readonly { environmentId: EnvironmentId }[]) =>
    new Set(envs.map((e) => e.environmentId)),
}));

vi.mock("../../state/preferences", () => ({
  mobilePreferencesAtom: {},
  saveMobilePreferences: {},
}));

vi.mock("../../state/server", () => ({
  serverEnvironment: {
    updateSettings: { kind: "updateSettings" },
    providersValueAtom: () => ({ kind: "providers" }),
  },
}));

vi.mock("../../state/workflowBoard", () => ({
  workflowBoard: {
    applyReleaseCommand: {
      kind: "applyReleaseCommand",
      permissionAtom: () => ({ kind: "operate" }),
    },
    exportProductIntent: {
      kind: "exportProductIntent",
      permissionAtom: () => ({ kind: "readProduct" }),
    },
    readPermissionAtom: () => ({ kind: "read" }),
    cliComponentAssuranceSetReadPermissionAtom: () => ({ kind: "read" }),
    cliComponentAssuranceSet: (target: unknown) => {
      mocks.cliComponentAssuranceSet(target);
      return { kind: "assuranceSet" };
    },
    stageDraftAuthorizationPermissionAtom: () => ({ kind: "read" }),
    stageDraftAuthorization: (target: unknown) => {
      mocks.stageDraftAuthorization(target);
      return { kind: "draftAuthorization" };
    },
    authorizeStageDraft: {
      kind: "authorizeStageDraft",
      permissionAtom: () => ({ kind: "operate" }),
    },
    revokeStageDraftAuthorization: {
      kind: "revokeStageDraftAuthorization",
      permissionAtom: () => ({ kind: "operate" }),
    },
    reviewRemediationReadPermissionAtom: () => ({ kind: "read" }),
    reviewRemediation: (target: unknown) => {
      mocks.reviewRemediation(target);
      return { kind: "remediation" };
    },
    qualifyReviewFinding: {
      kind: "qualifyReviewFinding",
      permissionAtom: () => ({ kind: "operate" }),
    },
    productTargetReadPermissionAtom: () => ({ kind: "readProduct" }),
    releaseReadPermissionAtom: () => ({ kind: "readRelease" }),
    integrationRefReadPermissionAtom: () => ({ kind: "readRelease" }),
    integrationRefRecovery: (target: unknown) => {
      mocks.integrationRefRecovery(target);
      return { kind: "recovery" };
    },
    previewIntegrationRef: (target: unknown) => {
      mocks.previewIntegrationRef(target);
      return { kind: "integrationRef" };
    },
    executionObjective: (target: unknown) => {
      mocks.executionObjective(target);
      return { kind: "executionObjective" };
    },
    productTarget: (target: unknown) => {
      mocks.productTarget(target);
      return { kind: "productTarget" };
    },
    requirementTracePage: (target: unknown) => {
      mocks.tracePage(target);
      return { kind: "tracePage" };
    },
    release: (target: unknown) => {
      mocks.release(target);
      return { kind: "release" };
    },
    design: (target: unknown) => {
      mocks.design(target);
      return { kind: "design" };
    },
    previewCliVerificationOutput: (target: unknown) => {
      mocks.previewCliVerificationOutput(target);
      return { kind: "outputPreview" };
    },
    previewCliTitleReconciliation: (target: unknown) => {
      mocks.previewCliTitleReconciliation(target);
      return { kind: "titlePreview" };
    },
    cliTitleReconciliationHistory: (target: unknown) => {
      mocks.cliTitleReconciliationHistory(target);
      return { kind: "titleHistory" };
    },
    previewCliSourceReturn: () => ({ kind: "sourceReturnPreview" }),
    cliSourceReturnHistory: () => ({ kind: "sourceReturnHistory" }),
    returnCliSourceForRevision: {
      kind: "returnCliSourceForRevision",
      permissionAtom: () => ({ kind: "operate" }),
    },
    cliTitleSourceReviewHistory: () => ({ kind: "sourceReviewHistory" }),
    proposeCliTitleSourceRevision: {
      kind: "proposeCliTitleSourceRevision",
      permissionAtom: () => ({ kind: "operate" }),
    },
    reviewCliTitleSourceRevision: {
      kind: "reviewCliTitleSourceRevision",
      permissionAtom: () => ({ kind: "operate" }),
    },
    acceptCliTitleReconciliation: {
      kind: "acceptCliTitleReconciliation",
      permissionAtom: () => ({ kind: "operate" }),
    },
    cliVerificationOutputHistory: (target: unknown) => {
      mocks.cliVerificationOutputHistory(target);
      return { kind: "outputHistory" };
    },
    runCliVerificationOutput: {
      kind: "runCliVerificationOutput",
      permissionAtom: () => ({ kind: "operate" }),
    },
    boardSnapshot: () => ({ kind: "boardSnapshot" }),
    cardDetail: () => ({ kind: "cardDetail" }),
    artifact: () => ({ kind: "artifact" }),
    cardDiff: () => ({ kind: "cardDiff" }),
    harnessHealth: Object.assign(() => ({ kind: "harnessHealth" }), {
      permissionAtom: () => ({ kind: "read" }),
    }),
    contextPack: Object.assign(() => ({ kind: "contextPack" }), {
      permissionAtom: () => ({ kind: "read" }),
    }),
    decisionGraphPermissionAtom: () => ({ kind: "read" }),
    cliDecisionAdoptionReadPermissionAtom: () => ({ kind: "read" }),
    cliDecisionAdoption: () => ({ kind: "cliDecisionAdoption" }),
    cliComponentAssuranceReadPermissionAtom: () => ({ kind: "read" }),
    decisionGraph: (target: unknown) => {
      mocks.decisionGraph(target);
      return { kind: "decisionGraph" };
    },
    approveSpec: { kind: "approveSpec", permissionAtom: () => ({ kind: "operate" }) },
    approvePlan: { kind: "approvePlan", permissionAtom: () => ({ kind: "operate" }) },
    confirmCliSpecMapping: {
      kind: "confirmCliSpecMapping",
      permissionAtom: () => ({ kind: "operate" }),
    },
    confirmCliPlanMapping: {
      kind: "confirmCliPlanMapping",
      permissionAtom: () => ({ kind: "operate" }),
    },
    selectCliComparisonOption: {
      kind: "selectCliComparisonOption",
      permissionAtom: () => ({ kind: "operate" }),
    },
    bindCliComponentAssurance: {
      kind: "bindCliComponentAssurance",
      permissionAtom: () => ({ kind: "operate" }),
    },
    runCliComponentAssurance: {
      kind: "runCliComponentAssurance",
      permissionAtom: () => ({ kind: "operate" }),
    },
    selectAcceptanceMethod: {
      kind: "selectAcceptanceMethod",
      permissionAtom: () => ({ kind: "operate" }),
    },
    approveDelivery: { kind: "approveDelivery", permissionAtom: () => ({ kind: "operate" }) },
    applyExecutionObjectiveCommand: {
      kind: "applyExecutionObjectiveCommand",
      permissionAtom: () => ({ kind: "operate" }),
    },
    pauseCard: { kind: "pauseCard", permissionAtom: () => ({ kind: "operate" }) },
    resumeCard: { kind: "resumeCard", permissionAtom: () => ({ kind: "operate" }) },
    retryStep: { kind: "retryStep", permissionAtom: () => ({ kind: "operate" }) },
    returnForRevision: { kind: "returnForRevision", permissionAtom: () => ({ kind: "operate" }) },
    recordManualAcceptance: {
      kind: "recordManualAcceptance",
      permissionAtom: () => ({ kind: "operate" }),
    },
    resolveFinding: { kind: "resolveFinding", permissionAtom: () => ({ kind: "operate" }) },
  },
}));

vi.mock("../../state/query", () => ({
  useEnvironmentQuery: (atom: { readonly kind?: string } | null) => {
    if (atom === null) {
      return {
        data: null,
        successResult: null,
        error: null,
        failure: null,
        isPending: false,
        isSuccess: false,
        refresh: vi.fn(),
      };
    }
    if (atom.kind === "outputPreview")
      return {
        data: mocks.outputPreviewData,
        successResult: mocks.outputPreviewSuccess,
        error: null,
        failure: null,
        isPending: false,
        isSuccess: mocks.outputPreviewData !== null,
        refresh: mocks.refreshOutputPreview,
      };
    if (atom.kind === "titlePreview")
      return {
        data: mocks.titlePreviewData,
        successResult:
          mocks.titlePreviewSettled && mocks.titlePreviewData
            ? AsyncResult.success(mocks.titlePreviewData)
            : null,
        error: null,
        failure: null,
        isPending: !mocks.titlePreviewSettled,
        isSuccess: mocks.titlePreviewData !== null,
        refresh: mocks.refreshTitlePreview,
      };
    if (atom.kind === "sourceReturnPreview")
      return {
        data: mocks.sourceReturnPreview,
        successResult: mocks.sourceReturnPreview
          ? AsyncResult.success(mocks.sourceReturnPreview)
          : null,
        error: null,
        isPending: false,
        refresh: vi.fn(),
      };
    if (atom.kind === "sourceReturnHistory")
      return {
        data: { receipts: mocks.sourceReturnHistory, truncated: false },
        error: null,
        isPending: false,
        refresh: vi.fn(),
      };
    if (atom.kind === "sourceReviewHistory")
      return {
        data: { receipts: mocks.sourceReviewHistory, truncated: false },
        error: null,
        isPending: false,
        refresh: vi.fn(),
      };
    if (atom.kind === "titleHistory")
      return {
        data: mocks.titleHistoryData,
        successResult: null,
        error: null,
        failure: null,
        isPending: false,
        isSuccess: mocks.titleHistoryData !== null,
        refresh: mocks.refreshTitleHistory,
      };
    if (atom.kind === "outputHistory")
      return {
        data: mocks.outputHistoryData,
        successResult: null,
        error: null,
        failure: null,
        isPending: false,
        isSuccess: mocks.outputHistoryData !== null,
        refresh: mocks.refreshOutputHistory,
      };
    if (atom.kind === "assuranceSet") {
      return {
        data: mocks.assuranceSetData,
        successResult: mocks.assuranceSetSuccess,
        error: null,
        failure: null,
        isPending: false,
        isSuccess: mocks.assuranceSetData !== null,
        refresh: mocks.refreshAssuranceSet,
      };
    }
    if (atom.kind === "draftAuthorization") {
      return {
        data: mocks.draftAuthorizationData,
        successResult: null,
        error: null,
        failure: null,
        isPending: false,
        isSuccess: mocks.draftAuthorizationData !== null,
        refresh: mocks.refreshDraftAuthorization,
      };
    }
    if (atom.kind === "remediation") {
      return {
        data: mocks.remediationData,
        successResult: null,
        error: null,
        failure: null,
        isPending: false,
        isSuccess: mocks.remediationData !== null,
        refresh: mocks.refreshRemediation,
      };
    }
    if (atom.kind === "recovery") {
      return {
        data: mocks.recoveryData,
        successResult: null,
        error: null,
        failure: null,
        isPending: false,
        isSuccess: mocks.recoveryData !== null,
        refresh: mocks.refreshRecovery,
      };
    }
    if (atom.kind === "integrationRef") {
      return {
        data: mocks.integrationRefData,
        successResult: null,
        error: null,
        failure: null,
        isPending: false,
        isSuccess: mocks.integrationRefData !== null,
        refresh: mocks.refreshIntegrationRef,
      };
    }
    if (atom.kind === "boardSnapshot") {
      return {
        data: mocks.snapshotData,
        successResult: null,
        error: null,
        failure: mocks.snapshotFailure,
        isPending: mocks.snapshotPending,
        isSuccess: mocks.snapshotData !== null,
        refresh: vi.fn(),
      };
    }
    if (atom.kind === "productTarget") {
      return {
        data: mocks.productData,
        successResult: null,
        error: null,
        failure: null,
        isPending: false,
        isSuccess: mocks.productData !== null,
        refresh: vi.fn(),
      };
    }
    if (atom.kind === "cliDecisionAdoption") {
      return {
        data: mocks.cliDecisionAdoptionData,
        isSuccess: mocks.cliDecisionAdoptionData !== null,
        isPending: false,
        error: null,
        refresh: vi.fn(),
      };
    }
    if (atom.kind === "executionObjective") {
      return {
        data: mocks.objectiveData,
        successResult: null,
        error: null,
        failure: null,
        isPending: false,
        isSuccess: true,
        refresh: vi.fn(),
      };
    }
    if (atom.kind === "tracePage")
      return {
        data: mocks.tracePageData,
        error: mocks.tracePageError,
        failure: null,
        isPending: false,
        refresh: vi.fn(),
      };
    if (atom.kind === "design") {
      return {
        data: mocks.designData,
        successResult: null,
        error: null,
        failure: null,
        isPending: false,
        isSuccess: mocks.designData !== null,
        refresh: vi.fn(),
      };
    }
    if (atom.kind === "release") {
      return {
        data: mocks.releaseData,
        successResult: null,
        error: null,
        failure: null,
        isPending: false,
        isSuccess: mocks.releaseData !== null,
        refresh: vi.fn(),
      };
    }
    if (atom.kind === "cardDetail") {
      return {
        data: mocks.cardData,
        successResult: null,
        error: null,
        failure: mocks.cardFailure,
        isPending: false,
        isSuccess: mocks.cardData !== null,
        refresh: vi.fn(),
      };
    }
    if (atom.kind === "decisionGraph") {
      return {
        data: mocks.decisionGraphData,
        successResult: null,
        error: null,
        failure: null,
        isPending: false,
        isSuccess: true,
        refresh: vi.fn(),
      };
    }
    if (atom.kind === "cardDiff") {
      return {
        data: mocks.cardDiffData,
        successResult: null,
        error: null,
        failure: null,
        isPending: false,
        isSuccess: mocks.cardDiffData !== null,
        refresh: vi.fn(),
      };
    }
    if (atom.kind === "harnessHealth") {
      return {
        data: mocks.harnessHealthData,
        successResult: null,
        error: null,
        failure: null,
        isPending: false,
        isSuccess: mocks.harnessHealthData !== null,
        refresh: vi.fn(),
      };
    }
    if (atom.kind === "contextPack") {
      return {
        data: mocks.contextPackData,
        successResult: null,
        error: null,
        failure: null,
        isPending: false,
        isSuccess: mocks.contextPackData !== null,
        refresh: vi.fn(),
      };
    }
    return {
      data: mocks.artifactData,
      successResult: null,
      error: null,
      failure: null,
      isPending: false,
      isSuccess: mocks.artifactData !== null,
      refresh: vi.fn(),
    };
  },
}));

vi.mock("../../state/use-atom-command", () => ({
  useAtomCommand: (cmd: { readonly kind?: string }) => {
    const key = cmd?.kind as keyof typeof mocks.commandMocks | undefined;
    return (key && mocks.commandMocks[key]) || vi.fn();
  },
}));

vi.mock("../settings/settings-navigation", () => ({
  openSettings: mocks.openSettings,
}));

vi.mock("../settings/settings-environment-filter", () => ({
  useSettingsEnvironmentFilter: () => ({
    selectedTargets: [],
    projectGroups: [],
    selectedProjectKey: null,
  }),
}));

vi.mock("../settings/components/AutoSettleDaysField", () => ({ AutoSettleDaysField: () => null }));
vi.mock("../settings/components/SettingsScreen", () => ({ SettingsScreen: Children }));
vi.mock("../settings/components/SettingsSection", () => ({
  SettingsSection: ({ title, children }: { title?: string; children?: ReactNode }) => (
    <section>
      {title ? <h2>{title}</h2> : null}
      {children}
    </section>
  ),
}));
vi.mock("../settings/components/SettingsSwitchRow", () => ({
  SettingsSwitchRow: ({
    label,
    value,
    disabled,
    onValueChange,
  }: {
    label: string;
    value: boolean;
    disabled?: boolean;
    onValueChange: (next: boolean) => void;
  }) => (
    <button
      type="button"
      role="switch"
      aria-checked={value}
      disabled={disabled}
      onClick={() => onValueChange(!value)}
    >
      {label}
    </button>
  ),
}));

vi.mock("../../components/ui/AppBar", () => ({
  AppBar: ({ title, subtitle }: { title: string; subtitle?: string | null }) => (
    <header>
      <h1>{title}</h1>
      {subtitle ? <span>{subtitle}</span> : null}
    </header>
  ),
}));
vi.mock("../../components/ui/AppSymbol", () => ({ SymbolView: () => null }));
vi.mock("../../components/ui/AppText", () => ({
  AppText: ({ children }: { children?: ReactNode }) => <span>{children}</span>,
  AppTextInput: ({
    value,
    onChangeText,
    placeholder,
    accessibilityLabel,
    editable,
  }: {
    value: string;
    onChangeText: (v: string) => void;
    placeholder?: string;
    accessibilityLabel?: string;
    editable?: boolean;
  }) => (
    <input
      aria-label={accessibilityLabel}
      placeholder={placeholder}
      value={value}
      disabled={editable === false}
      onChange={(e) => onChangeText(e.target.value)}
    />
  ),
}));
vi.mock("../../components/ui/Button", () => ({
  Button: ({
    label,
    disabled,
    onPress,
  }: {
    label: string;
    disabled?: boolean;
    onPress: () => void;
  }) => (
    <button type="button" disabled={disabled} onClick={onPress}>
      {label}
    </button>
  ),
}));
vi.mock("../../components/ui/Chip", () => ({
  Chip: ({
    label,
    selected,
    onPress,
    disabled,
  }: {
    label: string;
    selected?: boolean;
    disabled?: boolean;
    onPress?: () => void;
  }) => (
    <button type="button" disabled={disabled} aria-pressed={selected} onClick={onPress}>
      {label}
    </button>
  ),
}));
vi.mock("../../components/ui/Dialog", () => ({
  prompt: (req: { onConfirm: (value: string) => void; onCancel?: () => void }) => {
    if (mocks.promptValue === null) req.onCancel?.();
    else req.onConfirm(mocks.promptValue);
  },
  confirm: (req: { title: string; onConfirm: () => void; onCancel?: () => void }) => {
    mocks.confirmCalls.push({ title: req.title });
    if (mocks.deferConfirm) {
      mocks.pendingConfirmCallbacks = {
        onConfirm: req.onConfirm,
        ...(req.onCancel ? { onCancel: req.onCancel } : {}),
      };
      return;
    }
    if (mocks.confirmAutoApprove) req.onConfirm();
    else req.onCancel?.();
  },
}));
vi.mock("../../components/ui/EmptyState", () => ({
  EmptyState: ({
    title,
    detail,
    actionLabel,
    onAction,
  }: {
    title: string;
    detail: string;
    actionLabel?: string;
    onAction?: () => void;
  }) => (
    <div>
      <h2>{title}</h2>
      <p>{detail}</p>
      {actionLabel && onAction ? (
        <button type="button" onClick={onAction}>
          {actionLabel}
        </button>
      ) : null}
    </div>
  ),
}));
vi.mock("../../components/ui/ListChoiceRow", () => ({ ListChoiceRow: () => null }));
vi.mock("../../components/ui/NavigationRow", () => ({ NavigationRow: () => null }));
vi.mock("../../components/ui/ListSection", () => ({
  ListSection: ({ title, children }: { title?: string; children?: ReactNode }) => (
    <section>
      {title ? <h3>{title}</h3> : null}
      {children}
    </section>
  ),
}));
vi.mock("../../components/ui/Notice", () => ({
  Notice: ({ message }: { message: string }) => <div role="status">{message}</div>,
}));
vi.mock("../../components/ui/ScreenContent", () => ({ ScreenContent: Children }));
vi.mock("../../components/ui/ScreenScrollView", () => ({ ScreenScrollView: Children }));
vi.mock("../../components/ui/SegmentedControl", () => ({
  SegmentedControl: ({
    options,
    selected,
    onSelect,
  }: {
    options: readonly { value: string; label: string }[];
    selected: string;
    onSelect: (value: string) => void;
  }) => (
    <div role="tablist">
      {options.map((opt) => (
        <button
          key={opt.value}
          type="button"
          role="tab"
          aria-selected={selected === opt.value}
          onClick={() => onSelect(opt.value)}
        >
          {opt.label}
        </button>
      ))}
    </div>
  ),
}));
vi.mock("../../components/StatusPill", () => ({
  StatusPill: ({ label }: { label: string }) => <span>{label}</span>,
}));

import { SettingsLabsRouteScreen } from "../settings/ThreadSettingsSections";
import { WorkflowBoardRouteScreen } from "./WorkflowBoardRouteScreen";
import { WorkflowCardRouteScreen } from "./WorkflowCardRouteScreen";

const ENV_1 = EnvironmentId.make("env-1");
const PROJ_1 = ProjectId.make("proj-1");
const CARD_1 = WorkflowCardId.make("card-1");

function makeDetail(overrides: Partial<WorkflowCardDetail> = {}): WorkflowCardDetail {
  return {
    cardId: CARD_1,
    projectId: PROJ_1,
    title: "Mobile feature delivery",
    stage: "spec",
    status: "active",
    revision: PositiveInt.make(2),
    currentTask: null,
    blockerSummary: null,
    nextAction: "approve_spec",
    specApprovedRevision: null,
    specApprovalStatus: null,
    activeThreadId: ThreadId.make("thread-spec"),
    createdAt: IsoDateTime.make("2026-11-27T00:00:00.000Z"),
    updatedAt: IsoDateTime.make("2026-11-27T01:00:00.000Z"),
    workspaceStrategy: { type: "root" },
    modelSelection: null,
    runtimeMode: null,
    interactionMode: null,
    spec: {
      title: "Mobile feature delivery",
      brief: "Inspect cards and approve from mobile.",
      sourceType: "idea",
      assistanceMode: "balanced",
      acceptanceCriteria: [{ id: "AC-1", text: "Mobile shows cards and approves spec." }],
      constraints: ["Never bypass auth"],
      sourceRefs: ["apps/mobile/src/Stack.tsx"],
      wireframesIndex: null,
      specDigest: "sha256:spec",
      updatedAt: IsoDateTime.make("2026-11-27T01:00:00.000Z"),
    },
    specApproval: null,
    stageRuns: [],
    revisions: [
      {
        revision: PositiveInt.make(1),
        stage: "spec",
        kind: "card_created",
        summary: "Created card",
        specDigest: "sha256:spec",
        createdAt: IsoDateTime.make("2026-11-27T00:00:00.000Z"),
      },
    ],
    artifactKeys: [WorkflowBoardArtifactKey.make("spec.md")],
    ...overrides,
  };
}

let container: HTMLDivElement;
let root: Root;
const previousActEnv = (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean })
  .IS_REACT_ACT_ENVIRONMENT;

beforeEach(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  container = document.createElement("div");
  document.body.appendChild(container);
  root = createRoot(container);

  mocks.isReady = true;
  mocks.environments = [
    {
      environmentId: ENV_1,
      label: "Local Host",
      connection: { phase: "connected" },
      serverConfig: {
        settings: { ...DEFAULT_SERVER_SETTINGS, workflowsEnabled: true },
        environment: { capabilities: { projectWorkflowBoard: true } },
      },
    },
  ];
  mocks.projects = [
    {
      environmentId: ENV_1,
      id: PROJ_1,
      title: "t3code",
      workspaceRoot: "/repo/t3code",
      archivedAt: null,
    },
  ];
  mocks.canReadBoard = true;
  mocks.canReadProduct = true;
  mocks.canReadRelease = true;
  mocks.titlePreviewData = null;
  mocks.titlePreviewSettled = true;
  mocks.titleHistoryData = null;
  mocks.sourceReviewHistory = [];
  mocks.sourceReturnPreview = null;
  mocks.sourceReturnHistory = [];
  mocks.commandMocks.returnCliSourceForRevision.mockReset();
  mocks.commandMocks.proposeCliTitleSourceRevision.mockReset();
  mocks.commandMocks.reviewCliTitleSourceRevision.mockReset();
  mocks.outputPreviewData = null;
  mocks.outputPreviewSuccess = null;
  mocks.outputHistoryData = null;
  mocks.objectiveData = null;
  mocks.productData = null;
  mocks.releaseData = null;
  mocks.integrationRefData = null;
  mocks.recoveryData = null;
  mocks.remediationData = null;
  mocks.draftAuthorizationData = null;
  mocks.assuranceSetData = null;
  mocks.assuranceSetSuccess = null;
  mocks.designData = null;
  mocks.tracePageData = null;
  mocks.tracePageError = null;
  mocks.canOperate = true;
  mocks.commandMocks.applyReleaseCommand.mockReset();
  mocks.snapshotData = null;
  mocks.snapshotFailure = null;
  mocks.snapshotPending = false;
  mocks.cardData = null;
  mocks.cardFailure = null;
  mocks.cardDiffData = null;
  mocks.decisionGraphData = null;
  mocks.cliDecisionAdoptionData = null;
  mocks.artifactData = null;
  mocks.harnessHealthData = null;
  mocks.contextPackData = null;
  mocks.confirmAutoApprove = true;
  mocks.deferConfirm = false;
  mocks.pendingConfirmCallbacks = null;
  mocks.confirmCalls = [];
  mocks.promptValue = null;
  vi.clearAllMocks();
});

afterEach(() => {
  act(() => {
    root.unmount();
  });
  container.remove();
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = previousActEnv;
});

function clickButton(label: string) {
  const button = [...container.querySelectorAll("button")].find((btn) =>
    btn.textContent?.includes(label),
  );
  if (!button) throw new Error(`Button "${label}" not found in: ${container.textContent}`);
  act(() => {
    button.click();
  });
  return button;
}

describe("WorkflowBoard mobile screens", () => {
  it("records access validation only for an operable exact release and preserves simulated and failed results", async () => {
    const props = {
      available: true,
      environmentId: ENV_1,
      projectId: PROJ_1,
      criterionId: "tenant-access",
      snapshot: {
        projectId: PROJ_1,
        revision: NonNegativeInt.make(7),
        currentBaselineId: "baseline-1",
      },
      candidate: {
        candidateId: "candidate-access",
        digest: "candidate-access-digest",
        baselineId: "baseline-1",
        baselineCurrent: true,
        content: {
          title: "Tenant candidate",
          acceptedChangeReceiptIds: [],
          capabilityIds: [],
          artifactIdentity: "artifact:exact",
          sourceIdentity: "commit:exact",
          destination: "validation-tenant",
          criteria: [
            {
              id: "tenant-access",
              subjectKind: "requirement",
              subjectId: "tenant",
              phase: "postDelivery",
              procedure: "Use tenant",
              expectedObservation: "Journey works",
              accessReady: false,
              accessSetup: {
                capability: "Test tenant",
                environment: "validation-tenant",
                owner: "Release operator",
                setupAction: "Create the missing tenant",
                validationProcedure: "Open the tenant dashboard",
                expectedObservation: "Tenant dashboard visible",
              },
            },
          ],
        },
      },
    } satisfies ComponentProps<typeof WorkflowReleaseAccessValidation>;
    const render = (input: ComponentProps<typeof WorkflowReleaseAccessValidation> = props) =>
      act(() => root.render(<WorkflowReleaseAccessValidation {...input} />));
    const fill = (label: string, value: string) => {
      const input = container.querySelector<HTMLInputElement>(`input[aria-label="${label}"]`)!;
      act(() => {
        Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(
          input,
          value,
        );
        input.dispatchEvent(new Event("input", { bubbles: true }));
      });
    };
    mocks.commandMocks.applyReleaseCommand.mockResolvedValue({ _tag: "Success", value: {} });
    mocks.canOperate = false;
    render();
    expect(clickButton("Record access validation").disabled).toBe(true);
    expect(mocks.commandMocks.applyReleaseCommand).not.toHaveBeenCalled();
    mocks.canOperate = true;
    render();
    clickButton("Record access validation");
    expect(container.textContent).toContain("Open the tenant dashboard");
    expect(container.textContent).toContain("Use references, not secret values.");
    expect(container.querySelectorAll("input")).toHaveLength(2);
    fill(
      "Access observation",
      "Observed the named test tenant using the protected account reference",
    );
    fill("Observation limitations", "Validation tenant only");
    clickButton("Passed");
    expect(clickButton("Save access observation").disabled).toBe(true);
    clickButton("Simulated");
    await act(async () => {
      clickButton("Save access observation");
    });
    expect(mocks.commandMocks.applyReleaseCommand).toHaveBeenCalledWith({
      environmentId: ENV_1,
      input: {
        projectId: PROJ_1,
        commandId: "method-command-id",
        expectedRevision: 7,
        expectedBaselineId: "baseline-1",
        action: {
          type: "recordObservation",
          candidateId: "candidate-access",
          candidateDigest: "candidate-access-digest",
          observation: {
            kind: "accessValidation",
            criterionId: "tenant-access",
            integratedReceiptIds: [],
            artifactIdentity: "artifact:exact",
            sourceIdentity: "commit:exact",
            destination: "validation-tenant",
            procedure: "Open the tenant dashboard",
            boundary: "simulated",
            result: "passed",
            observationSummary:
              "Observed the named test tenant using the protected account reference",
            limitations: "Validation tenant only",
          },
        },
      },
    });
    expect(container.textContent).not.toContain("Access validated");
    clickButton("Record access validation");
    clickButton("Real");
    clickButton("Failed");
    fill("Access observation", "Tenant login failed");
    await act(async () => {
      clickButton("Save access observation");
    });
    expect(
      mocks.commandMocks.applyReleaseCommand.mock.calls.at(-1)?.[0].input.action.observation,
    ).toMatchObject({
      boundary: "real",
      result: "failed",
      procedure: "Open the tenant dashboard",
      destination: "validation-tenant",
    });
    clickButton("Record access validation");
    render({ ...props, snapshot: { ...props.snapshot, revision: NonNegativeInt.make(8) } });
    expect(
      [...container.querySelectorAll("button")].some(
        (button) => button.textContent === "Save access observation",
      ),
    ).toBe(false);
    clickButton("Record access validation");
    mocks.canOperate = false;
    render({ ...props, snapshot: { ...props.snapshot, revision: NonNegativeInt.make(8) } });
    expect(clickButton("Save access observation").disabled).toBe(true);
    expect(mocks.commandMocks.applyReleaseCommand).toHaveBeenCalledTimes(2);
    render({ ...props, available: false });
    expect(container.querySelectorAll("button")).toHaveLength(0);
  });

  it("compares adopted titles explicitly and accepts only the exact current permitted subject", async () => {
    const time = IsoDateTime.make("2026-11-29T00:00:00Z");
    const digest = `sha256:${"b".repeat(64)}`;
    const base = makeDetail();
    let card = makeDetail({
      spec: { ...base.spec, specDigest: digest },
      cliImport: {
        sourceSystem: "legion-cli",
        sourceCliDir: WorkflowBoardArtifactKey.make(".legion-cli"),
        sourceSpecId: "SPEC",
        owner: "legioncode",
        importedAt: time,
        lastSyncedAt: time,
        sourceDigest: digest,
        decisionIds: [],
        assumptionIds: [],
        acceptanceCriterionIds: [],
        historicalReceipts: [],
        unsupportedPolicies: [],
        acknowledgedPolicies: [],
        missingLogNotes: [],
        preservedArtifactPaths: [],
        assurancePolicySummary: null,
        adoption: {
          schemaVersion: "legioncode-cli-adoption/v1",
          sourceDigest: digest,
          preparationProposalDigest: digest,
          preparationSource: {
            path: ".legion-cli/preparation.json",
            digest,
            schemaVersion: "preparation/v1",
            assessmentSchemaVersion: "assessment/v1",
            policyVersion: NonNegativeInt.make(2),
            specId: "SPEC",
            inputFingerprint: "input",
            predecessorSpecId: null,
          },
          artifactIdentityRule: "exact",
          adoptedBy: "Owner",
          adoptedAt: time,
          authorityDigest: digest,
          blockers: [],
        },
      },
    });
    const subject: WorkflowBoardCliTitleReconciliation = {
      schemaVersion: 1,
      projectId: PROJ_1,
      cardId: CARD_1,
      expectedRevision: card.revision,
      expectedSpecDigest: digest,
      importedSourceDigest: digest,
      currentSourceDigest: `sha256:${"c".repeat(64)}`,
      sourceSpecId: "SPEC",
      sourceSpecPath: WorkflowBoardArtifactKey.make(".legion-cli/SPEC.md"),
      sourceSpecDigest: digest,
      originalTitle: card.title,
      currentNativeTitle: card.title,
      proposedTitle: "Reconciled source title",
      subjectDigest: digest,
    };
    mocks.titlePreviewData = subject;
    mocks.titleHistoryData = {
      receipts: [
        {
          commandId: CommandId.make("old-title"),
          subject,
          revision: PositiveInt.make(1),
          specDigest: digest,
          acceptedBy: "Historical reviewer",
          acceptedAt: time,
        },
      ],
      truncated: false,
    };
    const view = (available = true) => (
      <WorkflowCardCliTitleReconciliation
        available={available}
        sourceReviewAvailable
        sourceReturnAvailable
        environmentId={ENV_1}
        card={{ ...card }}
      />
    );
    act(() => root.render(view(false)));
    expect(container.textContent).not.toContain("Reconcile CLI title");
    act(() => root.render(view()));
    expect(mocks.previewCliTitleReconciliation).not.toHaveBeenCalled();
    expect(mocks.cliTitleReconciliationHistory).not.toHaveBeenCalled();
    clickButton("Compare source title");
    expect(mocks.previewCliTitleReconciliation).toHaveBeenLastCalledWith({
      environmentId: ENV_1,
      input: { projectId: PROJ_1, cardId: CARD_1 },
    });
    expect(container.textContent).toContain("Reconciled source title");
    expect(mocks.commandMocks.acceptCliTitleReconciliation).not.toHaveBeenCalled();
    for (const changed of [
      { projectId: ProjectId.make("foreign") },
      { cardId: WorkflowCardId.make("foreign") },
      { expectedRevision: PositiveInt.make(99) },
      { expectedSpecDigest: `sha256:${"d".repeat(64)}` },
      { currentNativeTitle: "Different native title" },
      { importedSourceDigest: `sha256:${"d".repeat(64)}` },
    ]) {
      mocks.titlePreviewData = { ...subject, ...changed };
      act(() => root.render(view()));
      expect(container.textContent).not.toContain("Accept CLI title");
    }
    mocks.titlePreviewData = subject;
    mocks.titlePreviewSettled = false;
    act(() => root.render(view()));
    expect(clickButton("Accept CLI title").disabled).toBe(true);
    mocks.titlePreviewSettled = true;
    mocks.canOperate = false;
    act(() => root.render(view()));
    expect(container.textContent).not.toContain("Accept CLI title");
    clickButton("CLI title reconciliation history");
    expect(container.textContent).toContain("Historical reviewer");
    mocks.canOperate = true;
    act(() => root.render(view()));
    mocks.commandMocks.acceptCliTitleReconciliation.mockResolvedValue({
      _tag: "Failure",
      cause: Cause.interrupt(),
    });
    await act(async () => {
      clickButton("Accept CLI title");
    });
    const first = mocks.commandMocks.acceptCliTitleReconciliation.mock.calls[0]![0];
    expect(first).toEqual({
      environmentId: ENV_1,
      input: { commandId: expect.any(String), subject },
    });
    mocks.commandMocks.acceptCliTitleReconciliation.mockResolvedValue({
      _tag: "Success",
      value: { revision: 3 },
    });
    await act(async () => {
      clickButton("Accept CLI title");
    });
    expect(mocks.commandMocks.acceptCliTitleReconciliation.mock.calls[1]![0]).toEqual(first);
    expect(mocks.refreshTitleHistory).toHaveBeenCalledOnce();
    expect(container.textContent).toContain("The accepted title requires a new Spec review.");
    expect(container.textContent).not.toContain("Accept CLI title");
    card = { ...card, revision: PositiveInt.make(3) };
    card = { ...card, stage: "spec" };
    const titleReceipt = { ...mocks.titleHistoryData!.receipts[0]!, revision: card.revision };
    mocks.titleHistoryData = { receipts: [titleReceipt], truncated: false };
    const capture = {
      captureVersion: 1,
      sourceDigest: digest,
      fileCount: 1,
      omittedFileCount: 0,
      manifestDigest: digest,
    };
    const proposal: WorkflowBoardCliTitleSourceRevisionProposal = {
      schemaVersion: "selectedSpecTitle/v1",
      proposalId: CommandId.make("proposal"),
      expectedSourceEpoch: null,
      proposalDigest: digest,
      proof: {
        schemaVersion: 1,
        authority: "none",
        observationBoundary: "capturedSourceScan",
        receipt: titleReceipt,
        cardRevision: card.revision,
        specDigest: digest,
        originalCapture: capture,
        currentCapture: capture,
        originalSpecDigest: digest,
        reconstructedSpecDigest: digest,
        reconstructedSourceDigest: digest,
        capturedPartCount: 1,
        capturedSyntheticPartCount: 0,
        status: "blocked",
        blockers: [{ field: "source", code: "drift", message: "Unmapped source change" }],
        proofDigest: digest,
      },
    };
    mocks.commandMocks.proposeCliTitleSourceRevision.mockResolvedValue({
      _tag: "Success",
      value: proposal,
    });
    act(() => root.render(view()));
    clickButton("CLI title source review");
    await act(async () => {
      clickButton("Capture source comparison");
    });
    expect(mocks.commandMocks.proposeCliTitleSourceRevision).toHaveBeenCalledWith({
      environmentId: ENV_1,
      input: {
        proposalId: expect.any(String),
        subject: {
          projectId: PROJ_1,
          cardId: CARD_1,
          reconciliationCommandId: titleReceipt.commandId,
        },
      },
    });
    expect(container.textContent).toContain("Unmapped source change");
    expect(container.textContent).not.toContain("Accept source revision");
    expect(container.textContent).not.toContain("Reject source revision");
    expect(container.querySelector('input[aria-label="Source review reason"]')).toBeNull();
    expect(mocks.commandMocks.reviewCliTitleSourceRevision).not.toHaveBeenCalled();
    clickButton("Cancel");
    expect(container.textContent).not.toContain("Unmapped source change");
    mocks.commandMocks.reviewCliTitleSourceRevision.mockResolvedValue({
      _tag: "Success",
      value: {},
    });
    card = { ...card, revision: PositiveInt.make(4) };
    const nextTitle = { ...titleReceipt, revision: card.revision };
    mocks.titleHistoryData = { receipts: [nextTitle], truncated: false };
    const proven = {
      ...proposal,
      proof: {
        ...proposal.proof,
        receipt: nextTitle,
        cardRevision: card.revision,
        status: "proven" as const,
        blockers: [],
      },
    };
    mocks.commandMocks.proposeCliTitleSourceRevision.mockResolvedValue({
      _tag: "Success",
      value: proven,
    });
    act(() => root.render(view()));
    clickButton("CLI title source review");
    mocks.canOperate = false;
    act(() => root.render(view()));
    expect(container.textContent).not.toContain("Capture source comparison");
    mocks.canOperate = true;
    act(() => root.render(view()));
    await act(async () => {
      clickButton("Capture source comparison");
    });
    expect(clickButton("Accept source revision").disabled).toBe(true);
    act(() => {
      const input = container.querySelector('input[aria-label="Source review reason"]')!;
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(
        input,
        "Exact source accepted",
      );
      input.dispatchEvent(new Event("input", { bubbles: true }));
    });
    await act(async () => {
      clickButton("Accept source revision");
    });
    expect(mocks.commandMocks.reviewCliTitleSourceRevision).toHaveBeenLastCalledWith({
      environmentId: ENV_1,
      input: {
        commandId: expect.any(String),
        proposal: proven,
        decision: "accept",
        reason: "Exact source accepted",
      },
    });
    mocks.sourceReviewHistory = [
      {
        input: {
          commandId: CommandId.make("reviewed"),
          proposal: proven,
          decision: "accept",
          reason: "Exact source accepted",
        },
        reviewedBy: "Source reviewer",
        reviewedAt: time,
        sourceRevision: { epochId: "reviewed", subjectDigest: digest, sourceDigest: digest },
        mappingReceiptId: null,
        receiptDigest: digest,
      },
    ];
    act(() => root.render(view()));
    expect(container.textContent).not.toContain("Capture source comparison");
    card = { ...card, stage: "plan", revision: PositiveInt.make(5) };
    act(() => root.render(view()));
    clickButton("CLI title source review");
    expect(container.textContent).toContain("Source reviewer");
    expect(container.textContent).not.toContain("Capture source comparison");
    const sourceSubject: typeof WorkflowBoardCliSourceReturnSubject.Type = {
      schemaVersion: 1,
      projectId: PROJ_1,
      cardId: CARD_1,
      expectedRevision: card.revision,
      expectedSpecDigest: digest,
      expectedSourceEpoch: { epochId: "reviewed", subjectDigest: digest, sourceDigest: digest },
      genesisReviewCommandId: CommandId.make("reviewed"),
      sourceCapture: capture,
      nativeTitle: card.title,
      subjectDigest: digest,
    };
    mocks.sourceReturnPreview = sourceSubject;
    clickButton("Preview source return");
    expect(clickButton("Return to Spec for revision").disabled).toBe(true);
    const inputReason = () => container.querySelector('input[aria-label="Source return reason"]')!;
    act(() => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(
        inputReason(),
        "Revise the accepted scope",
      );
      inputReason().dispatchEvent(new Event("input", { bubbles: true }));
    });
    for (const patch of [
      { projectId: ProjectId.make("foreign") },
      { expectedRevision: PositiveInt.make(99) },
      { expectedSpecDigest: `sha256:${"e".repeat(64)}` },
      { genesisReviewCommandId: CommandId.make("foreign") },
    ]) {
      mocks.sourceReturnPreview = { ...sourceSubject, ...patch };
      act(() => root.render(view()));
      expect(container.textContent).not.toContain("Return to Spec for revision");
    }
    mocks.sourceReturnPreview = sourceSubject;
    mocks.canOperate = false;
    act(() => root.render(view()));
    expect(clickButton("Return to Spec for revision").disabled).toBe(true);
    mocks.canOperate = true;
    act(() => root.render(view()));
    mocks.commandMocks.returnCliSourceForRevision.mockResolvedValue({
      _tag: "Failure",
      cause: Cause.interrupt(),
    });
    await act(async () => {
      clickButton("Return to Spec for revision");
    });
    const returnRequest = mocks.commandMocks.returnCliSourceForRevision.mock.calls[0]![0];
    expect(returnRequest).toEqual({
      environmentId: ENV_1,
      input: {
        commandId: expect.any(String),
        subject: sourceSubject,
        reason: "Revise the accepted scope",
      },
    });
    const returned: WorkflowBoardCliSourceReturnReceipt = {
      input: returnRequest.input,
      revision: PositiveInt.make(6),
      specDigest: digest,
      sourceRevision: { epochId: "returned", subjectDigest: digest, sourceDigest: digest },
      returnedBy: "Return operator",
      returnedAt: time,
      receiptDigest: digest,
    };
    mocks.commandMocks.returnCliSourceForRevision.mockResolvedValue({
      _tag: "Success",
      value: returned,
    });
    await act(async () => {
      clickButton("Return to Spec for revision");
    });
    expect(mocks.commandMocks.returnCliSourceForRevision.mock.calls[1]![0]).toEqual(returnRequest);
    expect(container.textContent).toContain(
      "Source return recorded. Fresh Spec review and approval are required.",
    );
    mocks.sourceReturnHistory = [returned];
    card = { ...card, stage: "spec", revision: PositiveInt.make(6) };
    act(() => root.render(view()));
    clickButton("CLI title source review");
    clickButton("Source return history");
    expect(container.textContent).toContain("Return operator");
    expect(container.textContent).not.toContain("Preview source return");
    mocks.canReadBoard = false;
    act(() => root.render(view()));
    expect(container.textContent).not.toContain("Historical reviewer");
    act(() =>
      root.render(
        <ArchivedCliSourceReviews
          inspection={{ receipts: mocks.sourceReviewHistory, unavailableCount: 2, omittedCount: 3 }}
        />,
      ),
    );
    expect(container.textContent).toContain("Exact source accepted");
    expect(container.textContent).toContain("Source reviewer");
    expect(container.textContent).toContain(
      "Unavailable source reviews: 2. Omitted archive records: 3.",
    );
    expect(container.textContent).toContain("Historical record only");
    expect(container.querySelectorAll("button,input")).toHaveLength(0);
  });
  it("inspects adopted output explicitly, retries the same uncertain request and retains removed Check history", async () => {
    const time = IsoDateTime.make("2026-11-29T00:00:00Z");
    const digest = `sha256:${"a".repeat(64)}`;
    let card = makeDetail({
      stage: "execute",
      planApprovalStatus: "valid",
      planApproval: {
        id: WorkflowBoardApprovalId.make("output-plan"),
        gate: "plan",
        status: "valid",
        revision: PositiveInt.make(2),
        artifactDigest: digest,
        specDigest: "sha256:spec",
        planDigest: digest,
        wireframesDigest: null,
        approvedBy: "Owner",
        approvedAt: time,
      },
      plan: {
        lenses: [],
        alternatives: [],
        alternativesRevisionCount: NonNegativeInt.make(0),
        selectedAlternativeId: null,
        selectionRationale: null,
        strategy: null,
        strategyRationale: null,
        strategyMetadata: null,
        granularity: null,
        tasks: [
          {
            taskId: "task-output",
            title: "Write output",
            testingMethod: "existing-checks",
            filesAllowed: [WorkflowBoardNonGitArtifactKey.make("out.json")],
            expectedArtifacts: [WorkflowBoardArtifactKey.make("out.json")],
            verificationCommands: [["node", "write.js"]],
          },
        ],
        checks: [
          { id: "output-check", ownerTaskId: "task-output", argv: ["node", "write.js"] },
          { id: "unowned-check", argv: ["node", "write.js"] },
        ],
        acMappings: [],
        planDigest: digest,
        tasksDigest: null,
        updatedAt: time,
      },
      cliImport: {
        sourceSystem: "legion-cli",
        sourceCliDir: WorkflowBoardArtifactKey.make(".legion-cli"),
        sourceSpecId: "SPEC",
        owner: "legioncode",
        importedAt: time,
        lastSyncedAt: time,
        sourceDigest: "captured-source",
        decisionIds: [],
        assumptionIds: [],
        acceptanceCriterionIds: ["AC-1", "AC-2"],
        historicalReceipts: [],
        unsupportedPolicies: [],
        acknowledgedPolicies: [],
        missingLogNotes: [],
        preservedArtifactPaths: [],
        assurancePolicySummary: null,
        adoption: {
          schemaVersion: "legioncode-cli-adoption/v1",
          sourceDigest: "captured-source",
          preparationProposalDigest: "proposal",
          preparationSource: {
            path: ".legion-cli/preparation.json",
            digest: "preparation",
            schemaVersion: "preparation/v1",
            assessmentSchemaVersion: "assessment/v1",
            policyVersion: NonNegativeInt.make(2),
            specId: "SPEC",
            inputFingerprint: "input",
            predecessorSpecId: null,
          },
          artifactIdentityRule: "exact",
          adoptedBy: "Owner",
          adoptedAt: time,
          authorityDigest: "authority",
          blockers: [],
        },
      },
    });
    const source: WorkflowBoardCliVerificationOutputPreview["source"] = {
      projectId: PROJ_1,
      cardId: CARD_1,
      checkId: "output-check",
      cardRevision: card.revision,
      planApprovalId: card.planApproval!.id,
      planDigest: digest,
      specDigest: card.spec.specDigest!,
      planMappingDigest: digest,
      sourceDigest: digest,
      planManifestDigest: digest,
      sourceSpecId: "SPEC",
      sourceTaskKey: "task-output",
      sourceTaskDigest: digest,
      sourceRefs: [{ path: WorkflowBoardArtifactKey.make(".legion-cli/tasks.json"), digest }],
      taskId: "task-output",
      commandIndex: NonNegativeInt.make(0),
      argvDigest: digest,
      commandFingerprint: "a".repeat(64),
      taskContractDigest: digest,
      outputPath: WorkflowBoardNonGitArtifactKey.make("out.json"),
    };
    const preview = { source, sourceSubjectDigest: digest };
    mocks.outputPreviewData = preview;
    mocks.outputPreviewSuccess = AsyncResult.success(preview);
    mocks.outputHistoryData = { receipts: [], truncated: false };
    const view = (available = true) => (
      <WorkflowCardVerificationOutput
        available={available}
        environmentId={ENV_1}
        projectId={PROJ_1}
        card={{ ...card }}
      />
    );
    act(() => root.render(view(false)));
    expect(container.textContent).not.toContain("Adopted verification output");
    act(() => root.render(view()));
    expect(mocks.previewCliVerificationOutput).not.toHaveBeenCalled();
    expect(mocks.cliVerificationOutputHistory).not.toHaveBeenCalled();
    expect(container.textContent).not.toContain("Select Check unowned-check");
    clickButton("Select Check output-check");
    expect(mocks.previewCliVerificationOutput).not.toHaveBeenCalled();
    clickButton("Inspect verification output");
    expect(mocks.previewCliVerificationOutput).toHaveBeenLastCalledWith({
      environmentId: ENV_1,
      input: { projectId: PROJ_1, cardId: CARD_1, checkId: "output-check" },
    });
    mocks.outputPreviewData = {
      ...preview,
      source: { ...source, cardRevision: PositiveInt.make(99) },
    };
    mocks.outputPreviewSuccess = AsyncResult.success(mocks.outputPreviewData);
    act(() => root.render(view()));
    expect(container.textContent).not.toContain("Run to observe output");
    mocks.outputPreviewData = preview;
    mocks.outputPreviewSuccess = AsyncResult.success(preview);
    act(() => root.render(view()));
    mocks.commandMocks.runCliVerificationOutput.mockResolvedValue({
      _tag: "Failure",
      cause: Cause.die(new Error("connection lost")),
    });
    await act(async () => {
      clickButton("Run to observe output");
    });
    expect(mocks.commandMocks.runCliVerificationOutput).toHaveBeenCalledTimes(1);
    const first = mocks.commandMocks.runCliVerificationOutput.mock.calls[0]![0];
    clickButton("Retry same observation request");
    expect(mocks.commandMocks.runCliVerificationOutput).toHaveBeenCalledTimes(1);
    clickButton("Inspect verification output");
    expect(clickButton("Retry same observation request").disabled).toBe(true);
    mocks.outputPreviewSuccess = AsyncResult.success(preview);
    act(() => root.render(view()));
    await act(async () => {
      clickButton("Retry same observation request");
    });
    expect(mocks.commandMocks.runCliVerificationOutput).toHaveBeenCalledTimes(2);
    expect(mocks.commandMocks.runCliVerificationOutput.mock.calls[1]![0]).toEqual(first);
    const receipt: WorkflowBoardVerificationOutputReceipt = {
      schemaVersion: "legioncode-verification-output-receipt/v1",
      input: {
        source,
        commandId: CommandId.make("old-command"),
        requestDigest: digest,
        claimId: "claim",
        receiptId: "receipt",
        checkoutDigest: digest,
        runnerDigest: digest,
        beforeProductSnapshotDigest: digest,
        afterProductSnapshotDigest: digest,
        beforeSourceInputsDigest: digest,
        afterSourceInputsDigest: digest,
        beforeInventoryDigest: digest,
        afterInventoryDigest: digest,
        exitCode: 0,
        stdoutDigest: digest,
        before: null,
        after: { sha256: digest, mode: "100644", bytes: NonNegativeInt.make(42) },
        integrity: "untrusted",
        confidentiality: "sealed",
        observedBoundary: "native-check-product-inputs-plus-exact-output/v1",
      },
      claimRecordDigest: digest,
      recordedAt: time,
      receiptDigest: `sha256:${"b".repeat(64)}`,
    };
    mocks.outputHistoryData = { receipts: [receipt], truncated: false };
    card = { ...card, plan: { ...card.plan!, checks: [] } };
    act(() => root.render(view()));
    clickButton("Recorded output observations");
    expect(mocks.cliVerificationOutputHistory).toHaveBeenLastCalledWith({
      environmentId: ENV_1,
      input: { projectId: PROJ_1, cardId: CARD_1 },
    });
    expect(container.textContent).toContain(receipt.receiptDigest);
    expect(container.textContent).not.toContain("File bytes");
    clickButton("Inspect receipt");
    expect(container.textContent).toContain("File bytes: 42");
    expect(container.textContent).toContain("Not present before");
    expect(container.textContent).not.toContain("Run to observe output");
    expect(mocks.commandMocks.retryStep).not.toHaveBeenCalled();
  });

  it("loads an objective only when inspected and resumes its exact saved review scope", async () => {
    mocks.environments[0]!.serverConfig!.environment.capabilities.projectProductWorkflowVersion = 36;
    mocks.objectiveData = {
      objectiveId: "objective-review",
      projectId: PROJ_1,
      environmentId: ENV_1,
      baselineId: null,
      actor: "Owner",
      tasks: [],
      maxDispatches: PositiveInt.make(3),
      revision: NonNegativeInt.make(7),
      status: "blocked",
      blocker: "Reconcile the existing review thread.",
      waitForChangeAcceptance: true,
      review: { cardId: CARD_1, approvalId: "review-plan" },
      completedReviews: [
        {
          cardId: WorkflowCardId.make("reviewed-card"),
          approvalId: "prior-review-plan",
          reviewId: "prior-review-receipt",
        },
      ],
      pendingReviews: [
        { cardId: WorkflowCardId.make("future-review-card"), approvalId: "future-review-plan" },
      ],
    };
    mocks.commandMocks.applyExecutionObjectiveCommand.mockResolvedValue({
      _tag: "Success",
      value: mocks.objectiveData,
    });
    const route = { params: { environmentId: ENV_1, projectId: PROJ_1, stage: "execute" } };
    act(() => root.render(<WorkflowBoardRouteScreen route={route} />));
    expect(mocks.executionObjective).not.toHaveBeenCalled();
    clickButton("Inspect objective");
    expect(mocks.executionObjective).toHaveBeenLastCalledWith({
      environmentId: ENV_1,
      input: { projectId: PROJ_1 },
    });
    expect(container.textContent).toContain("Reconcile the existing review thread.");
    expect(container.textContent).toContain("Objective review");
    expect(container.textContent).toContain("No completion receipt recorded");
    expect(container.textContent).toContain("Recorded review");
    expect(container.textContent).toContain("prior-review-plan · prior-review-receipt");
    expect(container.textContent).toContain("Upcoming review");
    expect(container.textContent).toContain("future-review-plan");
    expect(container.textContent).toContain(
      "Accept each selected change in Ship, then resume continuation.",
    );
    await act(async () => {
      clickButton("Resume continuation");
    });
    expect(mocks.commandMocks.applyExecutionObjectiveCommand).toHaveBeenCalledWith({
      environmentId: ENV_1,
      input: {
        projectId: PROJ_1,
        action: {
          type: "setStatus",
          objectiveId: "objective-review",
          expectedRevision: 7,
          status: "running",
        },
      },
    });
    mocks.canOperate = false;
    act(() => root.render(<WorkflowBoardRouteScreen route={route} />));
    expect(container.textContent).not.toContain("Resume continuation");
    expect(container.textContent).toContain("Objective review");
    mocks.objectiveData = {
      ...mocks.objectiveData,
      status: "executionComplete",
      blocker: null,
      acceptedChanges: [
        {
          cardId: CARD_1,
          approvalId: "change-approval",
          receiptId: "accepted-change-receipt",
          snapshotDigest: "sha256:accepted-change",
        },
      ],
      releaseIntegration: {
        candidateId: "objective-candidate",
        candidateDigest: "sha256:candidate",
        sourceIdentity: `commit:${"a".repeat(40)}`,
        receiptIds: ["accepted-change-receipt"],
        phase: "recorded",
        observationId: "objective-inclusion-receipt",
      },
    };
    act(() => root.render(<WorkflowBoardRouteScreen route={route} />));
    expect(container.textContent).toContain("accepted-change-receipt · sha256:accepted-change");
    expect(container.textContent).toContain("Git inclusion recorded");
    expect(container.textContent).toContain("objective-inclusion-receipt");
    mocks.environments[0]!.serverConfig!.environment.capabilities.projectProductWorkflowVersion = 45;
    mocks.canOperate = true;
    const sourceIdentity = mocks.objectiveData.releaseIntegration!.sourceIdentity;
    mocks.objectiveData = { ...mocks.objectiveData, baselineId: "release-base" };
    mocks.releaseData = {
      projectId: PROJ_1,
      currentBaselineId: "release-base",
      revision: NonNegativeInt.make(8),
      eligibleAcceptedChanges: [],
      currentCandidate: {
        candidateId: "objective-candidate",
        digest: "sha256:candidate",
        baselineId: "release-base",
        baselineDigest: "sha256:baseline",
        baselineCurrent: true,
        content: {
          title: "Candidate",
          acceptedChangeReceiptIds: ["accepted-change-receipt"],
          capabilityIds: [],
          artifactIdentity: "artifact",
          sourceIdentity,
          destination: "local",
          criteria: [
            {
              id: "criterion-1",
              subjectKind: "requirement",
              subjectId: "req",
              phase: "preDelivery",
              accessReady: true,
              procedure: "Inspect the committed state.",
              expectedObservation: "Exit zero",
              nativeCheck: { argv: ["git", "diff"], expectedExitCode: 0 },
            },
          ],
        },
        approvedAt: "2026-11-24T00:00:00.000Z",
        approvedBy: "Owner",
        observations: [],
        integrationVerified: true,
        preDeliveryReady: false,
        scopeVerified: false,
        deliveryObserved: false,
        remainingCapabilityIds: [],
        blockers: [],
      },
    };
    act(() => root.render(<WorkflowBoardRouteScreen route={route} />));
    const criterion = container.querySelector<HTMLElement>(
      '[role="checkbox"][aria-label^="criterion-1"]',
    );
    expect(criterion).not.toBeNull();
    act(() => criterion!.click());
    await act(async () => clickButton("Authorize selected release Checks"));
    expect(mocks.commandMocks.applyExecutionObjectiveCommand).toHaveBeenLastCalledWith({
      environmentId: ENV_1,
      input: {
        projectId: PROJ_1,
        action: {
          type: "bindReleaseChecks",
          objectiveId: "objective-review",
          expectedRevision: 7,
          expectedReleaseRevision: 8,
          candidateId: "objective-candidate",
          candidateDigest: "sha256:candidate",
          criterionIds: ["criterion-1"],
        },
      },
    });
    mocks.objectiveData = {
      ...mocks.objectiveData,
      releaseChecks: {
        candidateId: "objective-candidate",
        candidateDigest: "sha256:candidate",
        sourceIdentity,
        integrationObservationId: "objective-inclusion-receipt",
        criterionIds: ["criterion-1"],
        cursor: NonNegativeInt.make(1),
        canReauthorize: false,
        targets: [
          {
            criterionId: "criterion-1",
            phase: "recorded",
            receiptId: "native-check-receipt",
            observationId: "release-observation",
          },
        ],
      },
    };
    act(() => root.render(<WorkflowBoardRouteScreen route={route} />));
    expect(container.textContent).toContain("native-check-receipt");
    expect(container.textContent).toContain("release-observation");
    expect(container.textContent).not.toContain("Reauthorize selected release Checks");
  });

  it("shows product coverage only for the selected supported checkout and keeps board access", async () => {
    const otherEnvironment = EnvironmentId.make("env-without-product-target");
    mocks.environments[0]!.serverConfig!.environment.capabilities.projectProductWorkflowVersion = 1;
    mocks.environments.push({
      ...mocks.environments[0]!,
      environmentId: otherEnvironment,
      label: "Older Host",
      serverConfig: {
        settings: { ...DEFAULT_SERVER_SETTINGS, workflowsEnabled: true },
        environment: { capabilities: { projectWorkflowBoard: true } },
      },
    });
    mocks.projects.push({ ...mocks.projects[0]!, environmentId: otherEnvironment });
    const target: NonNullable<ProductTargetSnapshot["accepted"]> = {
      baselineId: "intent",
      parentBaselineId: null,
      digest: "digest",
      status: "accepted",
      acceptedBy: "reviewer",
      acceptedAt: "2026-11-27T01:00:00.000Z",
      target: {
        title: "Mobile collaboration",
        purpose: "Keep work moving",
        users: [],
        outcomes: [],
        constraints: [],
        exclusions: [],
        finishConditions: [],
        capabilities: [
          { id: "inspect", title: "Inspect work", outcome: "" },
          { id: "steer", title: "Steer work", outcome: "" },
        ],
        journeys: [],
        requirements: [],
      },
    };
    const draftTarget = {
      ...target.target,
      finishConditions: ["Reports are exported"],
      exclusions: ["No guest access"],
      requirements: [
        {
          id: "inspect-details",
          capabilityId: "inspect",
          statement: "Show detail",
          expectedObservation: "Details are visible",
        },
        {
          id: "steer-actions",
          capabilityId: "steer",
          statement: "Show actions",
          expectedObservation: "Actions are available",
        },
      ],
    };
    mocks.productData = {
      projectId: PROJ_1,
      revision: NonNegativeInt.make(3),
      accepted: target,
      draft: {
        ...target,
        status: "inReview",
        acceptedBy: null,
        acceptedAt: null,
        target: draftTarget,
      },
      coverage: [
        { capabilityId: "inspect", cardIds: [CARD_1] },
        { capabilityId: "steer", cardIds: [] },
      ],
      legacyCardIds: [],
      cliAdoptionHistorySummary: {
        historicalOnly: true,
        observationBoundary: "exportSnapshot",
        restoredAuthority: "none",
        recordCount: NonNegativeInt.make(3),
        cardCount: NonNegativeInt.make(2),
        sourceProjectCount: NonNegativeInt.make(1),
        unavailableRecordCount: NonNegativeInt.make(0),
        omittedRecordCount: NonNegativeInt.make(0),
        digest: "sha256:restored-cli-history",
      },
      decisionProvenance: {
        historicalOnly: true,
        observationBoundary: "exportSnapshot",
        recordCount: NonNegativeInt.make(1),
        recordsTruncated: false,
        truncated: false,
        omittedLinkCount: NonNegativeInt.make(0),
        omitted: [],
        records: [
          {
            sourceProjectId: "old-project",
            baselineId: "old-baseline",
            baselineDigest: "sha256:old-baseline",
            requirementId: "REQ-OLD",
            cardId: CARD_1,
            decisionId: "DEC-OLD",
            status: "accepted",
            selectionDigest: "sha256:old-selection",
          },
        ],
      },
    };
    const route = { params: { environmentId: ENV_1, projectId: PROJ_1 } };
    act(() => {
      root.render(<WorkflowBoardRouteScreen route={route} />);
    });
    expect(mocks.productTarget).toHaveBeenLastCalledWith({
      environmentId: ENV_1,
      input: { projectId: PROJ_1 },
    });
    expect(container.textContent).toContain("Mobile collaboration");
    expect(container.textContent).toContain("Accepted capabilities (2)");
    expect(container.textContent).toContain("Without linked cards (1)");
    expect(container.textContent).toContain("Product draft in review");
    expect(container.textContent).toContain("2 requirements added");
    expect(container.textContent).toContain("Finish conditions changed");
    expect(container.textContent).toContain("Exclusions changed");
    expect(container.textContent).toContain("Restored CLI adoption history");
    expect(container.textContent).toContain("Start a fresh adoption to authorize native work.");
    expect(mocks.commandMocks.exportProductIntent).not.toHaveBeenCalled();
    mocks.commandMocks.exportProductIntent.mockResolvedValue({ _tag: "Success", value: null });
    await act(async () => {
      clickButton("Inspect archived validator evidence");
    });
    expect(mocks.commandMocks.exportProductIntent).toHaveBeenCalledExactlyOnceWith({
      environmentId: ENV_1,
      input: { projectId: PROJ_1 },
    });
    expect(container.textContent).toContain("Archived evidence unavailable");
    clickButton("Hide archived validator evidence");
    expect(container.textContent).not.toContain("Archived evidence unavailable");
    clickButton("Inspect archived decisions (1)");
    expect(container.textContent).toContain("Accepted in source");
    expect(container.textContent).toContain("sha256:old-selection");
    expect(container.textContent).not.toContain("Verification & Release");
    clickButton("Ship");
    expect(container.textContent).toContain("Verification & Release");
    expect(container.textContent).toContain(
      "Release tracking is not supported by this server version.",
    );
    expect(mocks.release).not.toHaveBeenCalled();
    clickButton("Spec");

    mocks.canReadProduct = false;
    mocks.productTarget.mockClear();
    act(() => {
      root.render(<WorkflowBoardRouteScreen route={route} />);
    });
    expect(container.textContent).toContain("Product target unavailable");
    expect(mocks.productTarget).not.toHaveBeenCalled();
    expect(container.querySelector('[role="tablist"]')).not.toBeNull();

    mocks.canReadProduct = true;
    clickButton("t3code (Older Host)");
    expect(container.textContent).toContain("Product target unavailable");
    expect(container.textContent).not.toContain("Mobile collaboration");
    expect(mocks.productTarget).not.toHaveBeenCalled();
  });

  it("shows release candidate and server-reported target completion only on supported hosts", () => {
    mocks.environments[0]!.serverConfig!.environment.capabilities.projectProductWorkflowVersion = 16;
    mocks.designData = {
      projectId: PROJ_1,
      revision: NonNegativeInt.make(3),
      currentBaselineId: "baseline-1",
      draft: null,
      accepted: {
        designId: "design-1",
        digest: "sha256:design",
        baselineId: "baseline-1",
        baselineDigest: "baseline-digest",
        baselineCurrent: true,
        status: "accepted",
        content: {
          title: "Access design",
          areas: [],
          artifacts: [
            {
              id: "artifact-1",
              title: "Roles",
              kind: "document",
              content: "Expected roles",
              requirementIds: [],
              sourceRefs: [],
              sourceInputs: [{ path: "src/access.ts", digest: "sha256:source" }],
            },
          ],
        },
        structuralIssues: [],
        review: null,
        createdBy: "Author",
        createdAt: "2026-11-27T01:00:00Z",
        acceptedBy: "Owner",
        acceptedAt: "2026-11-27T01:01:00Z",
      },
    };
    mocks.releaseData = {
      projectId: PROJ_1,
      revision: NonNegativeInt.make(7),
      currentBaselineId: "baseline-1",
      unresolvedNativeCheckClaims: [
        {
          receiptId: "older-release-claim",
          candidateId: "older-candidate",
          criterionId: "old-check",
          sourceIdentity: `commit:${"e".repeat(40)}`,
          claimedAt: IsoDateTime.make("2026-11-27T00:59:00Z"),
        },
      ],
      currentCandidate: {
        candidateId: "candidate-1",
        digest: "candidate-digest",
        baselineId: "baseline-1",
        baselineDigest: "baseline-digest",
        baselineCurrent: true,
        nativeCheckReceipts: [
          {
            receiptId: "native-release-receipt",
            commandId: "native-release-command",
            projectId: PROJ_1,
            candidateId: "candidate-1",
            candidateDigest: "candidate-digest",
            baselineId: "baseline-1",
            criterionId: "check-membership",
            checkDigest: "check-digest",
            sourceIdentity: `commit:${"a".repeat(40)}`,
            checkoutDigest: "checkout-digest",
            sourceDigest: "source-digest",
            runnerDigest: "release-runner-digest",
            authorizedBy: "reviewer",
            claimedAt: IsoDateTime.make("2026-11-27T01:00:00Z"),
            phase: "claimed",
            result: null,
            exitCode: null,
            stdoutDigest: null,
            stdoutExcerpt: null,
            stderrExcerpt: null,
            sourceDigestAfter: null,
            runnerDigestAfter: null,
            completedAt: null,
            limitations: "The native result is still pending",
          },
        ],
        releaseExceptions: [
          {
            exceptionId: "exception-tenant",
            digest: "exception-digest",
            candidateId: "candidate-1",
            candidateDigest: "candidate-digest",
            baselineId: "baseline-1",
            baselineDigest: "baseline-digest",
            requirementId: "req-tenant",
            criterionId: "access-tenant",
            operation: "Deploy staging",
            reason: "Limited pilot",
            consequences: "Incomplete tenant journey",
            owner: "Release maintainer",
            revisitCondition: "Before public release",
            authorizedBy: "reviewer",
            authorizedSession: "human",
            authorizedAt: "2026-11-27T01:00:00Z",
            revokedBy: "reviewer",
            revokedSession: "human",
            revokedAt: "2026-11-27T02:00:00Z",
          },
        ],
        accessDependencies: [
          {
            criterionId: "access-tenant",
            status: "simulated",
            observationId: "access-observation-1",
          },
        ],
        content: {
          title: "Mobile release candidate",
          acceptedChangeReceiptIds: [],
          capabilityIds: ["inspect"],
          artifactIdentity: "build-42",
          sourceIdentity: "commit-abc",
          destination: "staging",
          criteria: [
            {
              id: "access-tenant",
              subjectKind: "requirement",
              subjectId: "req-tenant",
              phase: "postDelivery",
              procedure: "Verify tenant journey",
              expectedObservation: "Journey succeeds",
              accessReady: false,
              accessSetup: {
                capability: "Validation tenant",
                environment: "Staging tenant",
                owner: "Release operator",
                setupAction: "Provision a non-production tenant",
                validationProcedure: "Sign in to the validation tenant",
                expectedObservation: "Tenant dashboard is visible",
              },
            },
          ],
        },
        approvedBy: "reviewer",
        approvedAt: "2026-11-27T01:00:00.000Z",
        observations: [
          {
            observationId: "observed-git-inclusion",
            input: {
              kind: "integration",
              criterionId: null,
              integratedReceiptIds: ["accepted-commit-receipt"],
              artifactIdentity: "build-42",
              sourceIdentity: `commit:${"a".repeat(40)}`,
              destination: "staging",
              result: "passed",
              boundary: "real",
              procedure: "Observe the staging build.",
              observationSummary: "Membership setup passed.",
              limitations: "Staging only.",
              gitIntegrationAnchor: "a".repeat(40),
            },
            observedBy: "reviewer",
            observedAt: "2026-11-27T01:00:00.000Z",
            gitIntegrationProof: {
              anchorCommit: "a".repeat(40),
              acceptedChanges: [
                {
                  receiptId: "accepted-commit-receipt",
                  commitSha: "b".repeat(40),
                  sourceDigest: "sha256:accepted-change",
                },
              ],
            },
          },
        ],
        preDeliveryReady: true,
        integrationVerified: true,
        deliveryObserved: true,
        scopeVerified: false,
        remainingCapabilityIds: ["steer"],
        blockers: [],
      },
      deliveryOperations: [
        {
          operationId: "operation-exception",
          digest: "operation-digest",
          candidateId: "candidate-1",
          candidateDigest: "candidate-digest",
          artifactIdentity: "build-42",
          sourceIdentity: "commit-abc",
          destination: "staging",
          operation: "Deploy staging",
          procedure: "Deploy exact build",
          authorizedBy: "reviewer",
          authorizedAt: "2026-11-27T01:00:00Z",
          status: "delivered",
          startedBy: "operator",
          startedAt: "2026-11-27T01:01:00Z",
          outcomes: [],
          exceptionIds: ["exception-tenant"],
        },
      ],
      targetCompletion: {
        status: "incomplete",
        baselineId: "baseline-1",
        baselineDigest: "baseline-digest",
        candidateId: "candidate-1",
        evidenceCandidateIds: ["candidate-compatible"],
        evidenceTruncated: true,
        acceptedCapabilityCount: 2,
        deliveredCapabilityIds: ["inspect"],
        verifiedCapabilityIds: [],
        remainingCapabilityIds: ["inspect", "steer"],
        previousBaselineId: null,
        addedCapabilityIds: [],
        removedCapabilityIds: [],
        finishConditions: [],
        requirementTraceability: {
          nextCursor: { baselineId: "baseline-1", afterRequirementId: "REQ-inspect" },
          truncated: true,
          designTruncated: true,
          rows: [
            {
              requirementId: "REQ-inspect",
              capabilityId: "inspect",
              designArtifactIds: ["design-inspect"],
              decisionLinks: [
                { cardId: "card-inspect", decisionId: "DEC-INSPECT", status: "open" },
              ],
              work: [
                {
                  cardId: "card-inspect",
                  planApprovalId: "approved-plan-1",
                  planOutcomeRefs: [
                    {
                      outcomeId: "OUT-shared",
                      criterionIds: ["AC-inspect", "AC-sibling"],
                      taskIds: ["task-inspect", "task-sibling"],
                    },
                    { outcomeId: "OUT-other", criterionIds: ["AC-other"], taskIds: ["task-other"] },
                  ],
                  planTraceGaps: [
                    { kind: "missingOperativeTask", targetId: "missing-plan-task" },
                    { kind: "stalePlanApproval" },
                  ],
                  planCriterionRefs: [
                    {
                      taskId: "task-inspect",
                      criterionId: "AC-inspect",
                      checkIds: ["check-inspect"],
                    },
                  ],
                  truncated: true,
                },
                {
                  cardId: "legacy-work-card",
                  planApprovalId: null,
                  planCriterionRefs: [],
                  truncated: false,
                },
              ],
              workTruncated: true,
              release: {
                status: "stale",
                candidateId: "candidate-1",
                criteria: [
                  {
                    criterionId: "release-inspect",
                    observationId: "observation-inspect",
                    status: "stale",
                  },
                ],
              },
            },
          ],
        },
      },
      eligibleAcceptedChanges: [],
    };
    const route = { params: { environmentId: ENV_1, projectId: PROJ_1 } };
    act(() => {
      root.render(<WorkflowBoardRouteScreen route={route} />);
    });

    expect(mocks.release).toHaveBeenCalledWith({
      environmentId: ENV_1,
      input: { projectId: PROJ_1 },
    });
    expect(mocks.design).not.toHaveBeenCalled();
    clickButton("Plan");
    clickButton("Inspect design");
    expect(mocks.design).toHaveBeenCalledWith({
      environmentId: ENV_1,
      input: { projectId: PROJ_1 },
    });
    expect(container.textContent).toContain("Access design");
    expect(container.textContent).toContain("src/access.ts · sha256:source");
    expect(container.textContent).not.toContain("Mobile release candidate");
    clickButton("Ship");
    expect(container.textContent).toContain("Mobile release candidate");
    expect(container.textContent).toContain("Verified Git commit");
    expect(container.textContent).toContain("a".repeat(40));
    expect(container.textContent).toContain("accepted-commit-receipt");
    expect(container.textContent).not.toContain("native-release-receipt");
    clickButton("Inspect release Check evidence");
    expect(container.textContent).toContain("Check outcome unrecorded · native-release-receipt");
    expect(container.textContent).toContain("release-runner-digest");
    expect(container.textContent).toContain("older-candidate · old-check · older-release-claim");
    expect(container.textContent).toContain("Validation tenant");
    expect(container.textContent).toContain("Staging tenant");
    expect(container.textContent).toContain("Release operator");
    expect(container.textContent).toContain("Provision a non-production tenant");
    expect(container.textContent).toContain("Sign in to the validation tenant");
    expect(container.textContent).toContain("Tenant dashboard is visible");
    expect(container.textContent).toContain("Simulated access validation");
    expect(
      [...container.querySelectorAll("button")].some(
        (button) => button.textContent === "Record access validation",
      ),
    ).toBe(true);
    expect(container.textContent).toContain("access-observation-1");
    expect(container.textContent).not.toContain("Access validated");

    expect(container.textContent).toContain("Candidate status: Delivery observed");
    clickButton("Delivery exceptions");
    expect(container.textContent).toContain("Delivered with exceptions");
    expect(container.textContent).toContain("Revoked exception");
    expect(container.textContent).toContain("exception-tenant");
    expect(container.textContent).toContain("Before public release");

    expect(container.textContent).toContain("1 of 2 capabilities delivered");
    expect(container.textContent).toContain("0 of 2 capabilities verified");
    expect(container.textContent).toContain("Remaining capabilities: 2");
    expect(container.textContent).toContain("Release candidates contributing evidence: 1");
    expect(container.textContent).toContain(
      "Some compatible candidate evidence is outside the report limit.",
    );
    expect(container.textContent).toContain(
      "Requirement traceability shows evidence for the current candidate.",
    );
    clickButton("Requirement traceability");
    expect(container.textContent).toContain("REQ-inspect");
    expect(container.textContent).toContain("design-inspect");
    expect(container.textContent).toContain("card-inspect · DEC-INSPECT · Open");
    expect(container.textContent).toContain("approved-plan-1");
    expect(container.textContent).toContain("task-inspect");
    expect(container.textContent).toContain("check-inspect");
    expect(container.textContent).toContain("AC-inspect");
    const outcomeGroup = [...container.querySelectorAll("div")].find(
      (element) => element.firstElementChild?.textContent === "Plan outcome OUT-shared",
    );
    expect(outcomeGroup?.textContent).toContain("AC-inspect, AC-sibling");
    expect(outcomeGroup?.textContent).toContain("task-inspect, task-sibling");
    expect(outcomeGroup?.textContent).not.toContain("task-other");
    expect(container.textContent).toContain("Plan outcome OUT-other");
    expect(container.textContent).not.toContain("task-sibling → AC-inspect");
    expect(container.textContent).toContain(
      "The linked task is missing from the active Plan. missing-plan-task",
    );
    expect(container.textContent).toContain("The Plan approval is stale.");
    expect(container.textContent).toContain("legacy-work-card");

    expect(container.textContent).toContain("observation-inspect");
    expect(container.textContent).toContain("Evidence stale");
    expect(container.textContent).toContain("Additional traceability references are omitted.");

    expect(mocks.tracePage).not.toHaveBeenCalled();
    mocks.tracePageData = {
      rows: [
        {
          requirementId: "REQ-second-page",
          capabilityId: "steer",
          designArtifactIds: [],
          work: [],
          workTruncated: false,
          release: { status: "missingCriterion", candidateId: "candidate-1", criteria: [] },
        },
      ],
      truncated: false,
      designTruncated: false,
    };
    clickButton("Next requirements");
    expect(mocks.tracePage).toHaveBeenLastCalledWith({
      environmentId: ENV_1,
      input: {
        projectId: PROJ_1,
        expectedBaselineId: "baseline-1",
        afterRequirementId: "REQ-inspect",
      },
    });
    expect(container.textContent).toContain("REQ-second-page");
    expect(container.textContent).not.toContain("REQ-inspect");
    clickButton("Previous requirements");
    expect(container.textContent).toContain("REQ-inspect");
    mocks.tracePageData = null;
    mocks.tracePageError = "Baseline changed";
    clickButton("Next requirements");
    expect(container.textContent).toContain("Could not load requirements");
    clickButton("First requirements");
    expect(container.textContent).toContain("REQ-inspect");

    const currentCandidate = mocks.releaseData.currentCandidate!;
    mocks.releaseData = {
      ...mocks.releaseData,
      currentCandidate: null,
      targetCompletion: {
        ...mocks.releaseData.targetCompletion!,
        candidateId: null,
        requirementTraceability: {
          rows: [
            {
              requirementId: "REQ-no-candidate",
              capabilityId: "steer",
              designArtifactIds: [],
              work: [],
              workTruncated: false,
              release: { status: "missingCandidate", candidateId: null, criteria: [] },
            },
          ],
          truncated: false,
          designTruncated: false,
        },
      },
    };
    act(() => root.render(<WorkflowBoardRouteScreen route={route} />));
    expect(container.textContent).toContain("REQ-no-candidate");
    expect(container.textContent).toContain("Release candidate missing");
    expect(container.textContent).toContain("No linked references recorded.");
    expect(container.textContent).not.toContain("observation-inspect");

    mocks.releaseData = {
      ...mocks.releaseData,
      currentCandidate: {
        ...currentCandidate,
        baselineCurrent: false,
        scopeVerified: true,
      },
      targetCompletion: undefined,
    };
    act(() => {
      root.render(<WorkflowBoardRouteScreen route={route} />);
    });
    expect(container.textContent).toContain("Candidate status: Candidate baseline is stale");
    expect(container.textContent).toContain("Target completion unavailable");

    mocks.canReadRelease = false;
    mocks.release.mockClear();
    act(() => {
      root.render(<WorkflowBoardRouteScreen route={route} />);
    });
    expect(container.textContent).toContain("You do not have permission to view release data.");
    expect(mocks.release).not.toHaveBeenCalled();
  });

  it("gates WorkflowBoardRouteScreen across loading, unsupported, labs-disabled, read-only, and enabled states", () => {
    // 1. Connecting / cold load holds loading without flashing Project not found
    mocks.isReady = false;
    mocks.projects = [];
    act(() => {
      root.render(
        <WorkflowBoardRouteScreen
          route={{
            params: { environmentId: ENV_1, projectId: PROJ_1 },
          }}
        />,
      );
    });
    expect(container.textContent).toContain("Loading workflow board…");
    expect(container.textContent).not.toContain("Project not found");

    // 2. Unsupported legacy server
    mocks.isReady = true;
    mocks.projects = [
      {
        environmentId: ENV_1,
        id: PROJ_1,
        title: "t3code",
        workspaceRoot: "/repo/t3code",
        archivedAt: null,
      },
    ];
    mocks.environments[0]!.serverConfig = {
      settings: { ...DEFAULT_SERVER_SETTINGS, workflowsEnabled: true },
      environment: { capabilities: {} },
    };
    act(() => {
      root.render(
        <WorkflowBoardRouteScreen
          route={{
            params: { environmentId: ENV_1, projectId: PROJ_1 },
          }}
        />,
      );
    });
    expect(container.textContent).toContain("Workflow board is not supported");

    // 3. Labs disabled -> Open Labs settings CTA
    mocks.environments[0]!.serverConfig = {
      settings: { ...DEFAULT_SERVER_SETTINGS, workflowsEnabled: false },
      environment: { capabilities: { projectWorkflowBoard: true } },
    };
    act(() => {
      root.render(
        <WorkflowBoardRouteScreen
          route={{
            params: { environmentId: ENV_1, projectId: PROJ_1 },
          }}
        />,
      );
    });
    expect(container.textContent).toContain("Workflows are off");
    clickButton("Open Labs settings");
    expect(mocks.openSettings).toHaveBeenCalledWith(expect.anything(), "SettingsLabs");

    // 4. Read permission denied
    mocks.environments[0]!.serverConfig = {
      settings: { ...DEFAULT_SERVER_SETTINGS, workflowsEnabled: true },
      environment: { capabilities: { projectWorkflowBoard: true } },
    };
    mocks.canReadBoard = false;
    act(() => {
      root.render(
        <WorkflowBoardRouteScreen
          route={{
            params: { environmentId: ENV_1, projectId: PROJ_1 },
          }}
        />,
      );
    });
    expect(container.textContent).toContain("Read permission required");

    // 5. Enabled board renders cards and pushes WorkflowCard on tap
    mocks.canReadBoard = true;
    mocks.snapshotData = {
      projectId: PROJ_1,
      revision: NonNegativeInt.make(2),
      generatedAt: IsoDateTime.make("2026-11-27T01:00:00.000Z"),
      cards: [
        {
          cardId: CARD_1,
          projectId: PROJ_1,
          title: "Mobile feature delivery",
          stage: "execute",
          status: "blocked",
          revision: PositiveInt.make(4),
          currentTask: "TSK-2",
          blockerSummary: "Check failed",
          nextAction: "retry_check",
          specApprovedRevision: PositiveInt.make(2),
          specApprovalStatus: "valid",
          planApprovedRevision: PositiveInt.make(3),
          planApprovalStatus: "valid",
          activeThreadId: ThreadId.make("thread-1"),
          createdAt: IsoDateTime.make("2026-11-27T00:00:00.000Z"),
          updatedAt: IsoDateTime.make("2026-11-27T01:00:00.000Z"),
          hasUnreconciledEdits: true,
        },
      ],
    };
    act(() => {
      root.render(
        <WorkflowBoardRouteScreen
          route={{
            params: { environmentId: ENV_1, projectId: PROJ_1 },
          }}
        />,
      );
    });
    expect(container.textContent).toContain("Mobile feature delivery");
    expect(container.textContent).toContain("Check failed");
    expect(container.textContent).toContain("Needs reconciliation");
    clickButton("Execute");
    clickButton("Mobile feature delivery");
    expect(mocks.navigationDispatch).not.toHaveBeenCalled();
    clickButton("Open focused tools");
    expect(mocks.navigationDispatch).toHaveBeenCalledWith({
      type: "PUSH",
      payload: {
        name: "WorkflowCard",
        params: {
          environmentId: ENV_1,
          projectId: PROJ_1,
          cardId: CARD_1,
          stage: "execute",
        },
      },
    });
  });

  it("renders SettingsLabsRouteScreen Workflows toggle and updates settings", async () => {
    mocks.commandMocks.updateSettings.mockResolvedValue({ _tag: "Success", value: {} });
    act(() => {
      root.render(<SettingsLabsRouteScreen />);
    });
    const switches = [...container.querySelectorAll('[role="switch"]')];
    expect(switches.length).toBeGreaterThan(0);
    await act(async () => {
      (switches.at(-1) as HTMLButtonElement).click();
    });
    expect(mocks.commandMocks.updateSettings).toHaveBeenCalledWith({
      environmentId: ENV_1,
      input: { patch: { workflowsEnabled: false } },
    });
  });

  it("confirms the saved imported Spec from mobile under the current card binding", async () => {
    mocks.environments[0]!.serverConfig!.environment.capabilities.projectProductWorkflowVersion = 40;
    const base = makeDetail();
    const spec = {
      status: "confirmable",
      manifestDigest: "sha256:spec-manifest",
      subjectDigest: base.spec.specDigest,
      predecessorReceiptId: "previous-spec-mapping",
      currentReceiptId: null,
      approvedSpecReceiptId: null,
      blocker: null,
    } as const;
    mocks.cardData = makeDetail({
      cliAdoptionReview: {
        sourceDigest: "sha256:source-bound",
        spec,
        plan: { ...spec, status: "pending", subjectDigest: null },
      },
    });
    mocks.commandMocks.confirmCliSpecMapping.mockResolvedValue({ _tag: "Success", value: {} });
    act(() => {
      root.render(
        <WorkflowCardRouteScreen
          route={{
            params: { environmentId: ENV_1, projectId: PROJ_1, cardId: CARD_1, stage: "spec" },
          }}
        />,
      );
    });
    expect(container.textContent).toContain("sha256:source-bound");
    await act(async () => {
      clickButton("Confirm Spec mapping").click();
    });
    expect(mocks.commandMocks.confirmCliSpecMapping).toHaveBeenCalledWith({
      environmentId: ENV_1,
      input: {
        cardId: CARD_1,
        projectId: PROJ_1,
        receiptId: "method-command-id",
        expectedRevision: base.revision,
        expectedSpecDigest: spec.subjectDigest,
        expectedManifestDigest: spec.manifestDigest,
        predecessorReceiptId: spec.predecessorReceiptId,
      },
    });
    expect(mocks.commandMocks.approveSpec).not.toHaveBeenCalled();
    expect(container.textContent).toContain(
      "Mapping confirmed. Review the native approval separately.",
    );

    const option = (id: string) => ({
      id,
      name: id,
      behavior: "Sets the native storage strategy.",
      constraints: [],
      failureImplications: [],
      testingApproach: "Run storage checks",
      tradeoffs: [],
    });
    mocks.cliDecisionAdoptionData = {
      projectId: PROJ_1,
      cardId: CARD_1,
      cardRevision: PositiveInt.make(base.revision),
      schemaVersion: "legioncode-cli-decision-adoption/v1",
      sourceDigest: "sha256:source-bound",
      specManifestDigest: "sha256:spec-manifest",
      existingGraphDigest: "sha256:graph",
      mappedGraphDigest: "sha256:graph",
      graphDigest: "sha256:graph",
      comparisonMappingDigest: "sha256:choices",
      comparisons: [
        {
          id: "storage",
          decisionId: "dec-storage",
          stageId: "architecture",
          alternatives: [option("SQLite"), option("File")],
          recommendation: "SQLite",
          selectedOptionId: "File",
        },
      ],
      comparisonSelections: [
        {
          comparisonId: "storage",
          optionId: "SQLite",
          rationale: "Transactions are required",
          resolutionRevision: PositiveInt.make(base.revision),
          recordedAt: IsoDateTime.make("2026-11-28T12:00:00Z"),
          recordedBy: "Operator",
        },
      ],
      authority: "unverifiedSource",
      requiresNativeResolution: true,
      proposal: null,
      verdict: "adoptable",
      blockers: [],
      adoptionDigest: "sha256:preview",
    };
    const choices = () => (
      <WorkflowCardCliComparisonChoices card={mocks.cardData!} environmentId={ENV_1} />
    );
    act(() => root.render(choices()));
    clickButton("Inspect source comparisons");
    expect(container.textContent).toContain("Historical selection File");
    expect(container.textContent).toContain("Native choice SQLite");
    expect(container.querySelector('input[aria-label="Native choice rationale"]')).not.toBeNull();
    mocks.canOperate = false;
    act(() => root.render(choices()));
    expect(container.textContent).toContain("Transactions are required");
    expect(container.querySelector('input[aria-label="Native choice rationale"]')).toBeNull();
    expect(mocks.commandMocks.selectCliComparisonOption).not.toHaveBeenCalled();
  });

  it("steers only the inspected current Codex Spec draft and revokes its exact authorization", async () => {
    const time = IsoDateTime.make("2026-11-29T00:00:00Z");
    const provider: ServerProvider = {
      instanceId: ProviderInstanceId.make("codex-spec"),
      driver: ProviderDriverKind.make("codex"),
      enabled: true,
      installed: true,
      version: null,
      status: "ready",
      auth: { status: "authenticated" },
      checkedAt: time,
      models: [],
      slashCommands: [],
      skills: [],
    };
    const run = {
      id: WorkflowBoardStageRunId.make("current-spec"),
      stage: "spec" as const,
      stableLaunchKey: "native-spec",
      status: "running" as const,
      cardRevision: PositiveInt.make(2),
      runId: null,
      threadId: ThreadId.make("current-spec-thread"),
      projectId: PROJ_1,
      workspaceStrategy: { type: "root" as const },
      worktreePath: null,
      branch: null,
      modelSelection: { instanceId: provider.instanceId, model: "codex-model" },
      runtimeMode: "approval-required" as const,
      interactionMode: "plan" as const,
      lastError: null,
      createdAt: time,
      updatedAt: time,
      endedAt: null,
    };
    let card = makeDetail({ stageRuns: [run] });
    let providers: readonly ServerProvider[] = [provider];
    const input = {
      projectId: PROJ_1,
      cardId: card.cardId,
      stageRunId: run.id,
      threadId: run.threadId,
      expectedRevision: card.revision,
    };
    mocks.draftAuthorizationData = {
      projectId: PROJ_1,
      cardId: card.cardId,
      stageRunId: run.id,
      threadId: run.threadId,
      authorizationId: null,
      status: "revoked",
      allowedProposalKinds: [],
      expiresAt: null,
      requiresFreshTurn: true,
    };
    const open = vi.fn();
    const view = () => (
      <WorkflowCardStageDraftAuthorization
        environmentId={ENV_1}
        projectId={PROJ_1}
        card={card}
        providers={providers}
        canOpenThread
        onOpenThread={(threadId) => open(threadId)}
      />
    );
    act(() => root.render(view()));
    expect(mocks.stageDraftAuthorization).toHaveBeenLastCalledWith({ environmentId: ENV_1, input });
    mocks.commandMocks.authorizeStageDraft.mockResolvedValue({ _tag: "Success", value: {} });
    await act(async () => {
      clickButton("Authorize draft proposals");
    });
    expect(mocks.commandMocks.authorizeStageDraft).toHaveBeenCalledWith({
      environmentId: ENV_1,
      input,
    });
    mocks.draftAuthorizationData = {
      ...mocks.draftAuthorizationData,
      status: "authorized",
      authorizationId: "native-grant",
      allowedProposalKinds: ["spec", "challenge"],
      expiresAt: "2026-11-29T01:00:00Z",
    };
    act(() => root.render(view()));
    expect(container.textContent).toContain(
      "The linked Spec thread can save drafts until its turn ends.",
    );
    clickButton("Open Spec thread");
    expect(open).toHaveBeenCalledWith(run.threadId);
    mocks.refreshDraftAuthorization.mockClear();
    mocks.commandMocks.revokeStageDraftAuthorization.mockResolvedValue({
      _tag: "Success",
      value: {},
    });
    await act(async () => {
      clickButton("Revoke draft authorization");
    });
    expect(mocks.commandMocks.revokeStageDraftAuthorization).toHaveBeenCalledWith({
      environmentId: ENV_1,
      input,
    });
    expect(mocks.refreshDraftAuthorization).toHaveBeenCalled();
    mocks.draftAuthorizationData = {
      ...mocks.draftAuthorizationData,
      threadId: ThreadId.make("wrong-thread"),
    };
    act(() => root.render(view()));
    expect(container.textContent).not.toContain("can save drafts until its turn ends");
    const authorizeButton = () =>
      [...container.querySelectorAll("button")].find(
        (button) => button.textContent === "Authorize draft proposals",
      );
    expect(authorizeButton()?.disabled).toBe(true);
    mocks.canOperate = false;
    act(() => root.render(view()));
    expect(authorizeButton()?.disabled).toBe(true);
    mocks.canOperate = true;
    act(() => root.render(view()));
    expect(authorizeButton()?.disabled).toBe(true);
    card = { ...card, revision: PositiveInt.make(card.revision + 1) };
    act(() => root.render(view()));
    expect(authorizeButton()?.disabled).toBe(true);
    mocks.canReadBoard = false;
    mocks.stageDraftAuthorization.mockClear();
    act(() => root.render(view()));
    expect(mocks.stageDraftAuthorization).not.toHaveBeenCalled();
    mocks.canReadBoard = true;
    providers = [];
    act(() => root.render(view()));
    expect(container.textContent).not.toContain("Spec draft authorization");
    providers = [{ ...provider, driver: ProviderDriverKind.make("claude") }];
    act(() => root.render(view()));
    expect(container.textContent).not.toContain("Spec draft authorization");
    providers = [provider];
    card = {
      ...card,
      stageRuns: [
        run,
        {
          ...run,
          id: WorkflowBoardStageRunId.make("later-spec"),
          status: "completed",
          updatedAt: IsoDateTime.make("2026-11-29T02:00:00Z"),
        },
      ],
    };
    act(() => root.render(view()));
    expect(container.textContent).not.toContain("Spec draft authorization");
    expect(mocks.commandMocks.authorizeStageDraft).toHaveBeenCalledTimes(1);
    expect(mocks.commandMocks.revokeStageDraftAuthorization).toHaveBeenCalledTimes(1);
    providers = [provider];
    card = {
      ...card,
      stage: "plan",
      stageRuns: [{ ...run, stage: "plan" }],
      specApprovalStatus: "valid",
      spec: { ...card.spec, specDigest: "sha256:accepted-spec" },
      specApproval: {
        id: WorkflowBoardApprovalId.make("plan-source-approval"),
        gate: "spec",
        status: "valid",
        revision: PositiveInt.make(2),
        artifactDigest: "sha256:accepted-spec",
        specDigest: "sha256:accepted-spec",
        wireframesDigest: null,
        approvedAt: time,
        approvedBy: "client",
      },
    };
    const planView = () => (
      <WorkflowCardStageDraftAuthorization
        environmentId={ENV_1}
        projectId={PROJ_1}
        card={card}
        stage="plan"
        providers={providers}
        canOpenThread
        onOpenThread={(id) => open(id)}
      />
    );
    mocks.draftAuthorizationData = {
      ...mocks.draftAuthorizationData!,
      threadId: run.threadId,
      stage: "plan",
      status: "revoked",
      specApprovalId: card.specApproval!.id,
      specDigest: "sha256:wrong",
    };
    act(() => root.render(planView()));
    expect(container.textContent).toContain("Plan draft authorization");
    expect(
      [...container.querySelectorAll("button")].find(
        (b) => b.textContent === "Authorize draft proposals",
      )?.disabled,
    ).toBe(true);
    for (const mismatch of [
      { stage: "spec" as const },
      { specApprovalId: WorkflowBoardApprovalId.make("other-approval") },
    ]) {
      mocks.draftAuthorizationData = {
        ...mocks.draftAuthorizationData!,
        stage: "plan",
        specApprovalId: card.specApproval!.id,
        specDigest: card.spec.specDigest,
        ...mismatch,
      };
      act(() => root.render(planView()));
      expect(
        [...container.querySelectorAll("button")].find(
          (b) => b.textContent === "Authorize draft proposals",
        )?.disabled,
      ).toBe(true);
    }
    mocks.draftAuthorizationData = {
      ...mocks.draftAuthorizationData,
      stage: "plan",
      specApprovalId: card.specApproval!.id,
      specDigest: card.spec.specDigest,
    };
    act(() => root.render(planView()));
    await act(async () => {
      clickButton("Authorize draft proposals");
    });
    expect(mocks.commandMocks.authorizeStageDraft).toHaveBeenLastCalledWith({
      environmentId: ENV_1,
      input: {
        ...input,
        expectedRevision: card.revision,
        stage: "plan",
        expectedSpecDigest: card.spec.specDigest,
      },
    });
    clickButton("Open Plan thread");
    expect(open).toHaveBeenLastCalledWith(run.threadId);
    card = { ...card, specApprovalStatus: "historical" };
    act(() => root.render(planView()));
    expect(container.textContent).not.toContain("Plan draft authorization");
  });

  it("qualifies only the inspected exact remediation subject and preserves deferred blockers", async () => {
    let card = makeDetail({
      stage: "execute",
      reviewReport: {
        reviewId: "origin-review",
        stageRunId: "origin-stage",
        threadId: ThreadId.make("original-review-thread"),
        status: "completed",
        verdict: "findings",
        summary: null,
        productSnapshotDigest: "snapshot",
        findings: [],
        createdAt: IsoDateTime.make("2026-11-29T00:00:00Z"),
        updatedAt: IsoDateTime.make("2026-11-29T00:00:00Z"),
        completedAt: IsoDateTime.make("2026-11-29T00:00:00Z"),
      },
    });
    mocks.remediationData = {
      cardRevision: card.revision,
      subjectDigest: "current-subject",
      obligations: [
        {
          findingId: "original-finding",
          originReviewId: "origin-review",
          originFindingDigest: "original-hash",
          summary: "Fix source handling",
          severity: "major",
          status: "pending",
          reason: "Current proof required",
          qualification: null,
        },
      ],
    };
    const open = vi.fn();
    const view = () => (
      <WorkflowCardReviewRemediation
        environmentId={ENV_1}
        projectId={PROJ_1}
        card={card}
        canOpenThread
        onOpenThread={open}
      />
    );
    act(() => root.render(view()));
    expect(mocks.reviewRemediation).not.toHaveBeenCalled();
    clickButton("Inspect remediation");
    expect(mocks.reviewRemediation).toHaveBeenLastCalledWith({
      environmentId: ENV_1,
      input: { projectId: PROJ_1, cardId: card.cardId },
    });
    clickButton("Open original Review thread");
    expect(open).toHaveBeenCalledWith(ThreadId.make("original-review-thread"));
    clickButton("Demonstrated fixed");
    expect(container.textContent).toContain("No current verification evidence is available");
    expect(
      [...container.querySelectorAll("button")].find(
        (button) => button.textContent === "Qualify finding",
      )?.disabled,
    ).toBe(true);
    clickButton("Defer");
    expect(container.textContent).toContain(
      "Deferral records ownership and scope but remains blocking.",
    );
    const fill = (label: string, value: string) => {
      const input = container.querySelector<HTMLInputElement>(`input[aria-label="${label}"]`)!;
      act(() => {
        Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(
          input,
          value,
        );
        input.dispatchEvent(new Event("input", { bubbles: true }));
      });
    };
    fill("Remediation reason", "Explicit follow-up");
    fill("Remediation scope", "Only parser input");
    expect(
      [...container.querySelectorAll("button")].find(
        (button) => button.textContent === "Qualify finding",
      )?.disabled,
    ).toBe(true);
    fill("Remediation owner", "Assigned owner");
    mocks.commandMocks.qualifyReviewFinding.mockResolvedValue({
      _tag: "Success",
      value: {
        qualificationId: "qualified",
        qualificationDigest: "proof",
        snapshot: mocks.remediationData,
      },
    });
    await act(async () => {
      clickButton("Qualify finding");
    });
    expect(mocks.commandMocks.qualifyReviewFinding).toHaveBeenCalledWith({
      environmentId: ENV_1,
      input: {
        projectId: PROJ_1,
        cardId: card.cardId,
        expectedRevision: card.revision,
        commandId: "method-command-id",
        expectedSubjectDigest: "current-subject",
        findingId: "original-finding",
        disposition: "defer",
        reason: "Explicit follow-up",
        scope: "Only parser input",
        owner: "Assigned owner",
        verificationReviewId: null,
        checkReceiptIds: [],
      },
    });
    expect(mocks.refreshRemediation).toHaveBeenCalledTimes(1);
    const time = IsoDateTime.make("2026-11-29T01:00:00Z");
    const task = {
      taskId: "task-remediation",
      title: "Fix parser",
      filesAllowed: [WorkflowBoardNonGitArtifactKey.make("src/parser.ts")] as const,
      testingMethod: "existing-checks" as const,
      verificationCommands: [["node", "verify.js"] as const],
    };
    card = {
      ...card,
      reviewReport: {
        ...card.reviewReport!,
        reviewId: "verification-review",
        stageRunId: "verification-stage",
        threadId: ThreadId.make("verification-thread"),
        verdict: "pass",
      },
      shipReadiness: {
        status: "blocked",
        ready: false,
        productSnapshotDigest: "snapshot",
        blockers: [],
        deliveryReceipt: null,
      },
      plan: {
        lenses: [],
        alternatives: [],
        alternativesRevisionCount: NonNegativeInt.make(0),
        selectedAlternativeId: null,
        selectionRationale: null,
        strategy: null,
        strategyRationale: null,
        strategyMetadata: null,
        granularity: null,
        tasks: [task],
        checks: [
          { id: "check-remediation", ownerTaskId: task.taskId, argv: ["node", "verify.js"] },
        ],
        acMappings: [],
        planDigest: "plan-current",
        tasksDigest: "tasks-current",
        updatedAt: time,
      },
      checkReceipts: [
        {
          id: "exact-receipt",
          checkId: "check-remediation",
          ownerTaskId: task.taskId,
          argv: ["node", "verify.js"],
          status: "passed",
          exitCode: 0,
          logRef: null,
          productSnapshotDigest: "snapshot",
          specDigest: card.spec.specDigest,
          planDigest: "plan-current",
          executedAt: time,
          updatedAt: time,
        },
        {
          id: "unowned-receipt",
          checkId: "other-check",
          argv: ["node", "other.js"],
          status: "passed",
          exitCode: 0,
          logRef: null,
          productSnapshotDigest: "snapshot",
          specDigest: card.spec.specDigest,
          planDigest: "plan-current",
          executedAt: time,
          updatedAt: time,
        },
      ],
    };
    mocks.remediationData = { ...mocks.remediationData!, subjectDigest: "fixed-current-subject" };
    act(() => root.render(view()));
    expect(container.textContent).toContain(
      "The original Review thread is not linked in this card.",
    );
    clickButton("Demonstrated fixed");
    expect(container.textContent).not.toContain("unowned-receipt");
    fill("Remediation reason", "Passing subsequent proof");
    fill("Remediation scope", "Parser task");
    clickButton("Verification Review verification-review");
    expect(
      [...container.querySelectorAll("button")].find(
        (button) => button.textContent === "Qualify finding",
      )?.disabled,
    ).toBe(true);
    clickButton("Check receipt exact-receipt");
    await act(async () => {
      clickButton("Qualify finding");
    });
    expect(mocks.commandMocks.qualifyReviewFinding).toHaveBeenLastCalledWith({
      environmentId: ENV_1,
      input: {
        projectId: PROJ_1,
        cardId: card.cardId,
        expectedRevision: card.revision,
        commandId: "method-command-id",
        expectedSubjectDigest: "fixed-current-subject",
        findingId: "original-finding",
        disposition: "fixed",
        reason: "Passing subsequent proof",
        scope: "Parser task",
        owner: null,
        verificationReviewId: "verification-review",
        checkReceiptIds: ["exact-receipt"],
      },
    });
    mocks.remediationData = {
      ...mocks.remediationData,
      cardRevision: PositiveInt.make(card.revision + 1),
      subjectDigest: "changed-subject",
    };
    act(() => root.render(view()));
    expect(container.textContent).toContain(
      "The card changed. Refresh remediation before qualifying a finding.",
    );
    mocks.canOperate = false;
    act(() => root.render(view()));
    expect(container.querySelector('input[aria-label="Remediation owner"]')).toBeNull();
    expect(mocks.commandMocks.qualifyReviewFinding).toHaveBeenCalledTimes(2);
    const findingCard = {
      ...card,
      reviewReport: {
        ...card.reviewReport!,
        findings: [
          {
            id: "original-finding",
            severity: "major" as const,
            criterionId: null,
            file: null,
            line: null,
            message: "Native tracked finding",
            disposition: "unresolved" as const,
            resolutionNote: null,
            resolvedBy: null,
            resolvedAt: null,
          },
        ],
      },
    };
    const legacy = (managedFindingIds: readonly string[]) => (
      <ExecuteInspectSection
        card={findingCard}
        cardDiff={null}
        cardDiffLoading={false}
        cardDiffError={null}
        onRefreshDiff={vi.fn()}
        canRetryStep={false}
        changeDispositionAvailable={false}
        canResolveFinding
        reviewRemediationAvailable
        remediationKnown
        managedFindingIds={managedFindingIds}
        canOpenThread={false}
        busyAction={null}
        onOpenThread={vi.fn()}
        onRetryStep={vi.fn()}
        onCompleteWithoutChanges={vi.fn()}
        onRecordDefect={vi.fn()}
        onResolveFinding={vi.fn()}
      />
    );
    act(() => root.render(legacy(["original-finding"])));
    expect(container.textContent).toContain(
      "Use the native remediation record for this tracked finding.",
    );
    expect(
      [...container.querySelectorAll("button")].some(
        (button) => button.textContent === "Resolve finding",
      ),
    ).toBe(false);
    act(() => root.render(legacy([])));
    expect(
      [...container.querySelectorAll("button")].some(
        (button) => button.textContent === "Resolve finding",
      ),
    ).toBe(true);
  });

  it("inspects integration refs only on request and keeps unknown outcomes read-only", () => {
    const subject = {
      authority: {
        releaseRevision: NonNegativeInt.make(3),
        candidateId: "candidate-ref",
        candidateDigest: "candidate-digest",
        baselineId: "baseline",
        baselineDigest: "baseline-digest",
        evidenceDigest: "evidence-digest",
      },
      repositoryDigest: "repository",
      checkoutDigest: "checkout",
      sourceDigest: "source",
      gitRunnerDigest: "runner",
      targetRef: "refs/legioncode/integration/project-hash",
      expectedOldCommit: null,
      desiredCommit: "desired-commit",
    };
    mocks.integrationRefData = {
      subject,
      targetState: "diverged",
      canAdvance: false,
      latestReceipt: null,
      currentClaim: {
        claimId: "claim-ref",
        receiptDigest: "receipt-digest",
        subject,
        phase: "claimed",
        observedCommit: null,
        note: "Process settlement is unknown",
        claimedAt: "2026-11-29T12:00:00Z",
        settledAt: null,
      },
    };
    const view = () => (
      <WorkflowBoardIntegrationRefInspection
        environmentId={ENV_1}
        projectId={PROJ_1}
        candidateId="candidate-ref"
      />
    );
    act(() => root.render(view()));
    expect(mocks.previewIntegrationRef).not.toHaveBeenCalled();
    clickButton("Inspect integration ref");
    expect(mocks.previewIntegrationRef).toHaveBeenLastCalledWith({
      environmentId: ENV_1,
      input: { projectId: PROJ_1, candidateId: "candidate-ref" },
    });
    expect(container.textContent).toContain(subject.targetRef);
    expect(container.textContent).toContain("Combine and verify the source on web or desktop");
    expect(container.textContent).toContain("Ref does not exist");
    expect(container.textContent).toContain("Ref update claimed; outcome unknown");
    expect(container.textContent).toContain("claim-ref");
    expect(
      [...container.querySelectorAll("button")].some((button) =>
        /advance/i.test(button.textContent ?? ""),
      ),
    ).toBe(false);
    clickButton("Refresh integration ref");
    expect(mocks.refreshIntegrationRef).toHaveBeenCalledTimes(1);
    mocks.canReadRelease = false;
    mocks.previewIntegrationRef.mockClear();
    act(() => root.render(view()));
    expect(mocks.previewIntegrationRef).not.toHaveBeenCalled();
    expect(container.textContent).not.toContain("claim-ref");
    expect(container.textContent).toContain(
      "You do not have permission to inspect the integration ref.",
    );
    mocks.canReadRelease = true;
    mocks.recoveryData = {
      unresolved: [
        {
          ...mocks.integrationRefData!.currentClaim!,
          subject: {
            ...subject,
            authority: { ...subject.authority, candidateId: "retired-candidate" },
          },
        },
      ],
      recentlyReconciled: [
        {
          ...mocks.integrationRefData!.currentClaim!,
          claimId: "settled-claim",
          phase: "reconciled",
          settledAt: "2026-11-29T13:00:00Z",
        },
      ],
      truncated: true,
    };
    act(() =>
      root.render(<WorkflowBoardIntegrationRefRecovery environmentId={ENV_1} projectId={PROJ_1} />),
    );
    expect(mocks.integrationRefRecovery).not.toHaveBeenCalled();
    clickButton("Inspect recovery journal");
    expect(mocks.integrationRefRecovery).toHaveBeenLastCalledWith({
      environmentId: ENV_1,
      input: { projectId: PROJ_1 },
    });
    expect(container.textContent).toContain("retired-candidate");
    expect(container.textContent).toContain(subject.targetRef);
    expect(container.textContent).toContain("Additional unresolved claims are not shown.");
    expect(
      [...container.querySelectorAll("button")].some((button) =>
        /reconcile|advance/i.test(button.textContent ?? ""),
      ),
    ).toBe(false);
    expect(container.textContent).toContain("Recently reconciled claims");
    expect(container.textContent).toContain("Integration ref claim reconciled");
    clickButton("Refresh recovery journal");
    expect(mocks.refreshRecovery).toHaveBeenCalledTimes(1);
    const original = {
      ...mocks.integrationRefData!.currentClaim!,
      sourceProjectId: "original-source-project",
      noteDigest: "original-note-hash",
    };
    mocks.recoveryData = {
      ...mocks.recoveryData!,
      integrationRefHistory: {
        schemaVersion: "integration-ref-history-v1",
        historicalOnly: true,
        restoredAuthority: "none",
        observationBoundary: "imported-source",
        omitted: ["authority"],
        digest: "history-hash",
        receipts: [original],
        reconciliations: [
          {
            sourceProjectId: original.sourceProjectId,
            claimId: original.claimId,
            reconciliationDigest: "reconciliation-proof-hash",
            priorReceiptDigest: "prior-receipt-hash",
            receiptDigest: original.receiptDigest,
            priorPhase: "inDoubt",
            observedCommit: "original-observed-commit",
            observedBy: "original-human",
            observedAt: "2026-11-29T14:00:00Z",
            noteDigest: "proof-note-hash",
          },
        ],
      },
    };
    act(() =>
      root.render(<WorkflowBoardIntegrationRefRecovery environmentId={ENV_1} projectId={PROJ_1} />),
    );
    expect(container.textContent).toContain("Restored integration ref history");
    expect(container.textContent).toContain("Read-only records from the original environment.");
    expect(container.textContent).not.toContain("reconciliation-proof-hash");
    clickButton("Show restored history");
    expect(container.textContent).toContain("original-source-project");
    expect(container.textContent).toContain("reconciliation-proof-hash");
    expect(container.textContent).toContain("original-observed-commit");
    expect(
      [...container.querySelectorAll("button")].some((button) =>
        /reconcile|advance/i.test(button.textContent ?? ""),
      ),
    ).toBe(false);
  });

  it("inspects every assurance member and runs only the explicitly chosen current binding", async () => {
    const time = IsoDateTime.make("2026-11-29T00:00:00Z");
    const members = [1, 2].map((number) => ({
      source: {
        planKey: "assurance-plan",
        methodKey: `method-record-${number}`,
        criterionId: `AC-${number}`,
        methodId: `validator-method-${number}`,
        validatorId: `validator-${number}`,
        assetEntryId: `configured-${number}`,
      },
      bindingDigest: `binding-${number}`,
      latestReceipt: null,
    }));
    const catalog: WorkflowBoardComponentAssuranceSetState["acceptanceMethodCatalog"] = members.map(
      (member) => ({
        criterionId: member.source.criterionId,
        methods: [
          {
            id: member.source.methodId,
            kind: "assurance",
            taskIds: [],
            assurance: {
              expectedObservation: "Matches the source contract",
              phase: "preDelivery",
              boundary: "real",
              predicate: {
                kind: "assuranceResult",
                validatorId: member.source.validatorId,
                assetEntryId: member.source.assetEntryId,
                assetEntryDigest: `asset-${member.source.assetEntryId}`,
                bindingDigest: member.bindingDigest,
              },
            },
          },
        ],
      }),
    );
    const recordBase = {
      sourcePath: ".legion-cli/assurance.yaml",
      source: null,
      sourcePointer: "/",
      sourceSpecId: "SPEC",
      sourceSpec: null,
      schemaVersion: null,
      payloadDigest: "payload",
      payload: null,
      validatorCount: null,
      validators: [],
      methods: [],
      blockers: [],
    };
    const validatorBase = {
      extensionRef: "extension:json-contract",
      extensionCheckId: "json-contract",
      componentDigest: null,
      inputUnitIds: null,
      inputFiles: ["src/input.json"],
      configuration: null,
      payloadDigest: "validator-payload",
      blockers: [],
    };
    let card = makeDetail({
      stage: "execute",
      specApprovalStatus: "valid",
      planApprovalStatus: "valid",
      planApproval: {
        id: WorkflowBoardApprovalId.make("approved-set-plan"),
        gate: "plan",
        status: "valid",
        revision: PositiveInt.make(2),
        artifactDigest: "plan-digest",
        specDigest: "sha256:spec",
        planDigest: "plan-digest",
        wireframesDigest: null,
        approvedBy: "Owner",
        approvedAt: time,
      },
      plan: {
        lenses: [],
        alternatives: [],
        alternativesRevisionCount: NonNegativeInt.make(0),
        selectedAlternativeId: null,
        selectionRationale: null,
        strategy: null,
        strategyRationale: null,
        strategyMetadata: null,
        granularity: null,
        tasks: [],
        checks: [],
        acMappings: [],
        planDigest: "plan-digest",
        tasksDigest: null,
        updatedAt: time,
        acceptanceMethodCatalog: catalog,
      },
      acceptanceMethodCatalogIdentity: {
        catalogDigest: "current-catalog",
        methods: members.map((member) => ({
          criterionId: member.source.criterionId,
          methodId: member.source.methodId,
          methodDigest: `definition-${member.source.methodId}`,
        })),
      },
      acceptanceMethodSelections: members.map((member) => ({
        selectionId: `selection-${member.source.methodId}`,
        criterionId: member.source.criterionId,
        methodId: member.source.methodId,
        catalogDigest: "current-catalog",
        methodDigest: `definition-${member.source.methodId}`,
        planApprovalId: "approved-set-plan",
        cardRevision: PositiveInt.make(2),
        selectedBy: "Operator",
        selectedSession: "operator-session",
        selectedAt: time,
      })),
      cliImport: {
        sourceSystem: "legion-cli",
        sourceCliDir: WorkflowBoardArtifactKey.make(".legion-cli"),
        sourceSpecId: "SPEC",
        owner: "legioncode",
        importedAt: time,
        lastSyncedAt: time,
        sourceDigest: "captured-source",
        decisionIds: [],
        assumptionIds: [],
        acceptanceCriterionIds: ["AC-1", "AC-2"],
        historicalReceipts: [],
        unsupportedPolicies: [],
        acknowledgedPolicies: [],
        missingLogNotes: [],
        preservedArtifactPaths: [],
        assurancePolicySummary: null,
        adoption: {
          schemaVersion: "legioncode-cli-adoption/v1",
          sourceDigest: "captured-source",
          preparationProposalDigest: "proposal",
          preparationSource: {
            path: ".legion-cli/preparation.json",
            digest: "preparation",
            schemaVersion: "preparation/v1",
            assessmentSchemaVersion: "assessment/v1",
            policyVersion: NonNegativeInt.make(2),
            specId: "SPEC",
            inputFingerprint: "input",
            predecessorSpecId: null,
          },
          artifactIdentityRule: "exact",
          adoptedBy: "Owner",
          adoptedAt: time,
          authorityDigest: "authority",
          blockers: [],
          assuranceSource: {
            schemaVersion: "legioncode-cli-assurance-source/v1",
            sourceDigest: "captured-source",
            specId: "SPEC",
            records: [
              {
                ...recordBase,
                key: "assurance-plan",
                kind: "plan",
                payload: { acceptanceIds: ["AC-1", "AC-2"] },
                validators: members.map((member, index) => ({
                  ...validatorBase,
                  index: NonNegativeInt.make(index),
                  id: member.source.validatorId,
                  acceptanceIds: [member.source.criterionId],
                })),
              },
              ...members.map((member, index) => ({
                ...recordBase,
                key: member.source.methodKey,
                kind: "acceptanceMethod" as const,
                methods: [
                  {
                    index: NonNegativeInt.make(index),
                    id: member.source.methodId,
                    validatorId: member.source.validatorId,
                    expectedObservation: "Matches the source contract",
                    payloadDigest: "method-payload",
                    blockers: [],
                  },
                ],
              })),
            ],
            unavailableCount: NonNegativeInt.make(0),
            omittedSourceCount: NonNegativeInt.make(0),
            omittedSourcesDigest: null,
            digest: "assurance-manifest",
          },
        },
      },
    });
    mocks.assuranceSetData = {
      setDigest: "complete-set",
      members,
      acceptanceMethodCatalog: catalog,
    };
    mocks.assuranceSetSuccess = AsyncResult.success(mocks.assuranceSetData);
    const view = () => <WorkflowCardComponentAssuranceSet environmentId={ENV_1} card={card} />;
    act(() => root.render(view()));
    expect(mocks.cliComponentAssuranceSet).not.toHaveBeenCalled();
    expect(mocks.commandMocks.runCliComponentAssurance).not.toHaveBeenCalled();
    clickButton("Inspect assurance set");
    expect(mocks.cliComponentAssuranceSet).toHaveBeenLastCalledWith({
      environmentId: ENV_1,
      input: { projectId: PROJ_1, cardId: CARD_1 },
    });
    expect(container.textContent).toContain("validator-method-1");
    expect(container.textContent).toContain("validator-method-2");
    mocks.commandMocks.runCliComponentAssurance.mockResolvedValue({ _tag: "Success", value: {} });
    await act(async () => {
      clickButton("Run trusted validator validator-method-2");
    });
    expect(mocks.commandMocks.runCliComponentAssurance).toHaveBeenCalledWith({
      environmentId: ENV_1,
      input: {
        projectId: PROJ_1,
        cardId: CARD_1,
        source: members[1]!.source,
        commandId: "method-command-id",
        expectedRevision: card.revision,
        expectedBindingDigest: "binding-2",
      },
    });
    expect(mocks.commandMocks.runCliComponentAssurance).toHaveBeenCalledTimes(1);
    expect(mocks.refreshAssuranceSet).toHaveBeenCalledTimes(1);
    const receipt = {
      claimId: "unobserved-member",
      receiptDigest: "claim-proof",
      phase: "claimed" as const,
      outcome: null,
      claimedAt: time,
      settledAt: null,
      subject: {
        bindingDigest: "binding-1",
        planApprovalId: "approved-set-plan",
        nativePlanDigest: "plan-digest",
        cardRevision: card.revision,
        methodEpoch: "selection-validator-method-1",
        checkoutDigest: "checkout",
        packetDigest: "packet",
        sourceSnapshotDigest: "source",
      },
    };
    mocks.assuranceSetData = {
      ...mocks.assuranceSetData,
      members: [{ ...members[0]!, latestReceipt: receipt }, members[1]!],
    };
    mocks.assuranceSetSuccess = AsyncResult.success(mocks.assuranceSetData);
    card = { ...card };
    act(() => root.render(view()));
    expect(container.textContent).toContain("A native validator has not settled.");
    expect(
      [...container.querySelectorAll("button")]
        .filter((button) => button.textContent?.startsWith("Run trusted validator"))
        .every((button) => button.disabled),
    ).toBe(true);
    mocks.assuranceSetData = {
      setDigest: "complete-set",
      members,
      acceptanceMethodCatalog: catalog,
    };
    mocks.assuranceSetSuccess = AsyncResult.success(mocks.assuranceSetData);
    card = {
      ...card,
      acceptanceMethodSelections: card.acceptanceMethodSelections!.map((selection) =>
        selection.criterionId === "AC-2"
          ? { ...selection, catalogDigest: "stale-catalog" }
          : selection,
      ),
    };
    act(() => root.render(view()));
    clickButton("Inspect assurance set");
    expect(
      [...container.querySelectorAll("button")].find(
        (button) => button.textContent === "Run trusted validator validator-method-2",
      )?.disabled,
    ).toBe(true);
    mocks.assuranceSetData = { setDigest: null, members: [], acceptanceMethodCatalog: [] };
    mocks.assuranceSetSuccess = AsyncResult.success(mocks.assuranceSetData);
    card = { ...card };
    act(() => root.render(view()));
    expect(container.textContent).toContain(
      "No assurance set is bound. Bind the complete set on web or desktop.",
    );
    expect(
      [...container.querySelectorAll("button")].some((button) =>
        button.textContent?.startsWith("Bind "),
      ),
    ).toBe(false);
    mocks.canReadBoard = false;
    mocks.cliComponentAssuranceSet.mockClear();
    act(() => root.render(view()));
    expect(mocks.cliComponentAssuranceSet).not.toHaveBeenCalled();
    expect(mocks.commandMocks.runCliComponentAssurance).toHaveBeenCalledTimes(1);
  });

  it("runs an exact imported validator in the selected environment under the current method", async () => {
    const source = {
      planKey: "assurance/plan",
      methodKey: "assurance/mapping",
      criterionId: "AC-1",
      methodId: "validator-method",
      validatorId: "project-json",
      assetEntryId: "local-json",
    };
    const phase = {
      status: "approved",
      manifestDigest: "sha256:manifest",
      subjectDigest: "sha256:subject",
      predecessorReceiptId: null,
      currentReceiptId: "source-confirmation",
      approvedSpecReceiptId: "confirmed-spec",
      blocker: null,
    } as const;
    const card = makeDetail({
      stage: "execute",
      status: "active",
      cliAdoptionReview: {
        sourceDigest: "sha256:source",
        spec: phase,
        plan: phase,
        componentAssurance: { source, bindingDigest: "sha256:binding", latestReceipt: null },
      },
      acceptanceMethodSelections: [
        {
          selectionId: "fresh-method-epoch",
          criterionId: source.criterionId,
          methodId: source.methodId,
          catalogDigest: "sha256:catalog",
          methodDigest: "sha256:method",
          planApprovalId: "plan-approval",
          cardRevision: PositiveInt.make(2),
          selectedBy: "Operator",
          selectedSession: "operator-session",
          selectedAt: IsoDateTime.make("2026-11-29T08:00:00Z"),
        },
      ],
    });
    mocks.commandMocks.runCliComponentAssurance.mockResolvedValue({ _tag: "Success", value: {} });
    const view = () => <WorkflowCardComponentAssurance card={card} environmentId={ENV_1} />;
    act(() => root.render(view()));
    await act(async () => {
      clickButton("Run trusted validator").click();
    });
    expect(mocks.commandMocks.runCliComponentAssurance).toHaveBeenCalledWith({
      environmentId: ENV_1,
      input: {
        cardId: CARD_1,
        projectId: PROJ_1,
        source,
        commandId: "method-command-id",
        expectedRevision: card.revision,
        expectedBindingDigest: "sha256:binding",
      },
    });
    mocks.canOperate = false;
    act(() => root.render(view()));
    expect(
      [...container.querySelectorAll("button")].some((button) =>
        button.textContent?.includes("Run trusted validator"),
      ),
    ).toBe(false);
  });

  it("navigates to linked Thread, enforces double-tap guard on approveSpec, and surfaces RPC errors", async () => {
    mocks.environments[0]!.serverConfig!.environment.capabilities.projectProductWorkflowVersion = 34;
    mocks.decisionGraphData = {
      graph: {
        schemaVersion: "legioncode-decisions/v1",
        nodes: [
          { decisionId: "decision-tenant", kind: "scope", blocking: true, prerequisiteIds: [] },
          {
            decisionId: "decision-storage",
            kind: "design",
            blocking: false,
            prerequisiteIds: ["decision-tenant"],
          },
        ],
      },
      digest: "sha256:exact-decisions",
      recordedBy: "Owner",
      recordedBySession: "human-session",
      recordedAt: "2026-11-27T16:00:00Z",
      cardRevision: PositiveInt.make(2),
    };
    const deferred = Promise.withResolvers<{
      _tag: "Success" | "Failure";
      cause?: Cause.Cause<unknown>;
    }>();
    mocks.commandMocks.approveSpec.mockReturnValue(deferred.promise);
    const spec = makeDetail().spec;
    mocks.cardData = makeDetail({
      spec: {
        ...spec,
        preparationObligations: {
          schemaVersion: "legioncode-preparation/v1",
          stageDecisions: [
            {
              stage: "context",
              decision: "required",
              rationale: "Preserve user access",
              evidenceRefs: ["prep/context.md"],
            },
          ],
          specArtifacts: [
            {
              id: "decision-context",
              version: PositiveInt.make(2),
              stage: "context",
              path: "prep/context.md",
              digest: "sha256:prepared-context",
              inputs: [],
              fields: { goal: "Preserve user access" },
            },
          ],
          unresolvedDecisionIds: ["decision-tenant"],
        },
        acceptanceCriteria: spec.acceptanceCriteria.map((criterion) => ({
          ...criterion,
          notApplicableWhen: "The selected checkout has no board feature.",
        })),
      },
      stageUsage: {
        rows: [
          {
            stageRunId: WorkflowBoardStageRunId.make("recent-provider-stage"),
            scope: "initialProviderAttemptMainAgent",
            status: "partial",
            inputTokens: NonNegativeInt.make(28),
            laterAttempts: {
              rows: [
                {
                  attemptOrdinal: PositiveInt.make(2),
                  runAttemptId: RunAttemptId.make("later-mobile-attempt"),
                  status: "partial",
                  outputTokens: NonNegativeInt.make(6),
                },
              ],
              truncated: false,
            },
          },
          {
            stageRunId: WorkflowBoardStageRunId.make("unknown-provider-stage"),
            scope: "initialProviderAttemptMainAgent",
            status: "unknown",
          },
        ],
        truncated: true,
      },
      cliImport: {
        sourceSystem: "legion-cli",
        sourceCliDir: WorkflowBoardArtifactKey.make(".legion-cli"),
        sourceSpecId: "spec-workflow-board",
        owner: "legioncode",
        importedAt: IsoDateTime.make("2026-11-02T12:00:00.000Z"),
        lastSyncedAt: IsoDateTime.make("2026-11-02T12:00:00.000Z"),
        sourceDigest: "sha256:source-capture",
        assistanceHistory: {
          schemaVersion: "legioncode-cli-assistance-history/v1",
          historicalOnly: true,
          restoredAuthority: "none",
          truncated: false,
          compatibilityBlockers: [],
          records: [
            {
              sourcePath: ".legion-cli/workflow/assistance.yaml",
              sourceDigest: "sha256:saved-assistance",
              sourceText: null,
              sourceDocument: null,
              association: "selectedSpec",
              nativeGuidanceProposal: "direct",
              diagnostics: [],
              session: {
                schemaVersion: "legion-cli-assistance/v1",
                sessionId: "source-session",
                specId: "spec-workflow-board",
                guidance: "direct",
                paused: true,
                cursor: { stage: "architecture", round: NonNegativeInt.make(3) },
                decisionIds: ["source-decision"],
                comparisonIds: [],
              },
            },
          ],
        },
        sourceInputManifest: {
          captureVersion: 1,
          sourceDigest: "sha256:source-capture",
          fileCount: 1,
          omittedFileCount: 0,
          files: [
            {
              path: WorkflowBoardArtifactKey.make(".legion-cli/specs/spec-workflow-board/SPEC.md"),
              digest: "sha256:exact-spec-file",
            },
          ],
        },
        decisionIds: ["decision-tenant", "decision-storage"],
        assumptionIds: [],
        acceptanceCriterionIds: [],
        historicalReceipts: [],
        unsupportedPolicies: [],
        acknowledgedPolicies: [],
        missingLogNotes: [],
        preservedArtifactPaths: [],
        assurancePolicySummary: null,
      },
    });

    act(() => {
      root.render(
        <WorkflowCardRouteScreen
          route={{
            params: { environmentId: ENV_1, projectId: PROJ_1, cardId: CARD_1 },
          }}
        />,
      );
    });

    clickButton("History");
    expect(container.textContent).toContain("Provider token usage");
    expect(container.textContent).toContain("28 input tokens");
    expect(container.textContent).toContain("Provider attempt 2");
    expect(container.textContent).toContain("6 output tokens");
    expect(container.textContent).toContain("Partial usage");
    expect(container.textContent).toContain("Usage unknown");
    expect(container.textContent).not.toContain("0 output tokens");
    clickButton("CLI assistance history");
    expect(container.textContent).toContain("Source cursor architecture, round 3");
    expect(container.textContent).toContain("Source session paused");
    expect(container.textContent).toContain("source-decision");
    expect(container.textContent).not.toContain("sha256:exact-spec-file");
    clickButton("Captured CLI source files");
    expect(container.textContent).toContain(".legion-cli/specs/spec-workflow-board/SPEC.md");
    expect(container.textContent).toContain("sha256:exact-spec-file");
    clickButton("Spec");
    expect(container.textContent).toContain(
      "Does not apply when The selected checkout has no board feature.",
    );
    expect(container.textContent).not.toContain("sha256:prepared-context");
    clickButton("Inspect preparation details");
    expect(container.textContent).toContain("Unresolved decisions: decision-tenant");
    clickButton("prep/context.md");
    expect(container.textContent).toContain("sha256:prepared-context");
    expect(container.textContent).toContain("decision-context · 2");
    expect(mocks.decisionGraph).not.toHaveBeenCalled();
    clickButton("Inspect decision prerequisites");
    expect(mocks.decisionGraph).toHaveBeenCalledWith({
      environmentId: ENV_1,
      input: { projectId: PROJ_1, cardId: CARD_1 },
    });
    expect(container.textContent).toContain("sha256:exact-decisions");
    expect(container.textContent).toContain("Required before approval");
    expect(container.textContent).toContain("Requires decision-tenant");

    // Linked thread navigation uses StackActions.push("Thread", ...)
    clickButton("Open active thread");
    expect(mocks.startOpeningEnvironmentThread).toHaveBeenCalledWith(ENV_1, "thread-spec");
    expect(mocks.navigationDispatch).toHaveBeenCalledWith({
      type: "PUSH",
      payload: {
        name: "Thread",
        params: { environmentId: ENV_1, threadId: "thread-spec" },
      },
    });

    // Double-tap guard on approveSpec
    const approveBtn = clickButton("Approve spec");
    act(() => {
      approveBtn.click();
    });
    expect(mocks.commandMocks.approveSpec).toHaveBeenCalledTimes(1);
    expect(mocks.commandMocks.approveSpec).toHaveBeenCalledWith({
      environmentId: ENV_1,
      input: {
        cardId: CARD_1,
        expectedRevision: 2,
        expectedDigest: "sha256:spec",
      },
    });

    // Surface revision_conflict error via workflowBoardErrorMessage
    await act(async () => {
      deferred.resolve({
        _tag: "Failure",
        cause: Cause.fail(
          new WorkflowBoardRequestError({
            code: "revision_conflict",
            message: "stale rev",
            currentRevision: PositiveInt.make(3),
          }),
        ),
      });
    });
    expect(container.textContent).toContain("revision 3");
    mocks.cardData = makeDetail({
      exploration: {
        roundIndex: NonNegativeInt.make(1),
        pendingRoundPrompt: false,
        paused: false,
        unresolvedIds: ["unknown-storage"],
        decisions: [
          {
            id: "unknown-storage",
            prompt: "Choose storage",
            status: "unresolved",
            lastAction: null,
            answer: null,
            updatedAt: IsoDateTime.make("2026-11-27T01:00:00.000Z"),
            followup: {
              content: {
                kind: "investigation",
                owner: "Storage maintainer",
                revisitWhen: "After restart probe",
                affectedWork: ["Persistence implementation"],
                investigation: {
                  question: "Does data survive restart?",
                  method: "Restart the local fixture",
                  expectedObservation: "All records retained",
                  decisionCriterion: "No lost fixture records",
                  outcome: {
                    observation: "Still inconclusive",
                    limitations: "One fixture only",
                    evidenceRefs: ["probe-log"],
                  },
                },
              },
              recordedBy: "reviewer",
              recordedBySession: "human-session",
              recordedAt: "2026-11-27T01:00:00Z",
              cardRevision: NonNegativeInt.make(2),
            },
          },
        ],
      },
    });
    act(() =>
      root.render(
        <WorkflowCardRouteScreen
          route={{ params: { environmentId: ENV_1, projectId: PROJ_1, cardId: CARD_1 } }}
        />,
      ),
    );
    expect(container.textContent).toContain("Storage maintainer");
    expect(container.textContent).toContain("After restart probe");
    expect(container.textContent).toContain("Persistence implementation");
    expect(container.textContent).toContain(
      "Recorded investigation observation: Still inconclusive",
    );
    expect(container.textContent).toContain("unknown-storage (unresolved)");
    expect(container.textContent).not.toContain("Save unresolved follow-up");
  });

  it("keeps Ship method choices readable without granting selection permission", async () => {
    mocks.environments[0]!.serverConfig!.environment.capabilities.projectProductWorkflowVersion = 21;
    mocks.canOperate = false;
    mocks.commandMocks.selectAcceptanceMethod.mockResolvedValue({ _tag: "Success", value: {} });
    const time = IsoDateTime.make("2026-11-27T00:00:00.000Z");
    mocks.cardData = makeDetail({
      stage: "ship",
      planApprovalStatus: "valid",
      planApproval: {
        id: WorkflowBoardApprovalId.make("appr-mobile"),
        gate: "plan",
        status: "valid",
        revision: PositiveInt.make(1),
        artifactDigest: "sha256:plan",
        specDigest: "sha256:spec",
        wireframesDigest: null,
        planDigest: "sha256:plan",
        approvedAt: time,
        approvedBy: "Owner",
      },
      plan: {
        lenses: [],
        alternatives: [],
        alternativesRevisionCount: NonNegativeInt.make(0),
        selectedAlternativeId: null,
        selectionRationale: null,
        strategy: null,
        strategyRationale: null,
        strategyMetadata: null,
        granularity: null,
        tasks: [],
        checks: [],
        acMappings: [],
        planDigest: "sha256:plan",
        tasksDigest: null,
        updatedAt: time,
        acceptanceMethodCatalog: [
          {
            criterionId: "AC-1",
            methods: [
              {
                id: "manual-mobile",
                kind: "manual",
                taskIds: [],
                mapping: {
                  criterionId: "AC-1",
                  method: "manual",
                  procedure: "Observe it on mobile",
                },
              },
            ],
          },
        ],
      },
      acceptanceMethodCatalogIdentity: {
        catalogDigest: "sha256:catalog",
        methods: [
          { criterionId: "AC-1", methodId: "manual-mobile", methodDigest: "sha256:mobile" },
        ],
      },
    });
    const route = { params: { environmentId: ENV_1, projectId: PROJ_1, cardId: CARD_1 } };
    act(() => root.render(<WorkflowCardRouteScreen route={route} />));
    act(() => clickButton("Inspect method choices"));
    expect(container.textContent).toContain("Selection pending");
    expect(container.textContent).toContain("Manual · manual-mobile");
    expect(container.textContent).not.toContain("Choose method manual-mobile");
    expect(mocks.commandMocks.selectAcceptanceMethod).not.toHaveBeenCalled();

    mocks.canOperate = true;
    mocks.cardData = { ...mocks.cardData };
    act(() => root.render(<WorkflowCardRouteScreen route={route} />));
    await act(async () => clickButton("Choose method manual-mobile"));
    expect(mocks.commandMocks.selectAcceptanceMethod).toHaveBeenCalledWith({
      environmentId: ENV_1,
      input: {
        commandId: "method-command-id",
        cardId: CARD_1,
        expectedRevision: 2,
        expectedPlanApprovalId: "appr-mobile",
        catalogDigest: "sha256:catalog",
        criterionId: "AC-1",
        methodId: "manual-mobile",
        methodDigest: "sha256:mobile",
      },
    });
  });

  it("supports Execute pause/reconcile-resume/retry and Ship manual acceptance + delivery approval", async () => {
    mocks.environments[0]!.serverConfig!.environment.capabilities.projectProductWorkflowVersion = 13;
    mocks.commandMocks.resumeCard.mockResolvedValue({
      _tag: "Success",
      value: { reconciledCount: 1 },
    });
    mocks.commandMocks.retryStep.mockResolvedValue({ _tag: "Success", value: {} });
    mocks.commandMocks.recordManualAcceptance.mockResolvedValue({ _tag: "Success", value: {} });
    mocks.commandMocks.approveDelivery.mockResolvedValue({ _tag: "Success", value: {} });

    mocks.cardData = makeDetail({
      checkReceipts: [
        {
          checkId: "immutable-py",
          argv: ["/usr/bin/python3", "-I", "/candidate/sample.py"],
          status: "passed",
          exitCode: 0,
          logRef: null,
          productSnapshotDigest: "snap-42",
          executedAt: IsoDateTime.make("2026-11-27T00:10:00.000Z"),
          updatedAt: IsoDateTime.make("2026-11-27T00:10:00.000Z"),
          immutableInput: {
            path: "verification/sample.py",
            digest: `sha256:${"a".repeat(64)}`,
            sandboxDigest: `sha256:${"b".repeat(64)}`,
          },
        },
      ],
      assuranceProfiles: [
        {
          profileVersion: NonNegativeInt.make(1),
          route: "providerStage",
          assessment: "currentRoute",
          stage: "execute",
          providerInstanceId: "provider-1",
          controls: [
            {
              control: "writeScope",
              assurance: "postRunDetection",
              scope: "Changes checked after the run",
              limitations: ["Cannot prevent transient writes"],
            },
            {
              control: "hardenedSandbox",
              assurance: "unsupported",
              scope: "No hardened route available",
              limitations: [],
            },
          ],
          limitations: ["Current route only"],
        },
      ],
      stage: "ship",
      status: "paused",
      hasUnreconciledEdits: true,
      specApprovalStatus: "valid",
      specApproval: {
        id: WorkflowBoardApprovalId.make("a-spec"),
        gate: "spec",
        status: "valid",
        revision: PositiveInt.make(2),
        artifactDigest: "sha256:spec",
        specDigest: "sha256:spec",
        wireframesDigest: null,
        approvedAt: IsoDateTime.make("2026-11-27T00:10:00.000Z"),
        approvedBy: "client",
      },
      planApprovalStatus: "valid",
      strategy: "risk-first",
      strategyMetadata: {
        uncertainty: "Do sessions survive the upgrade?",
        probeTaskId: "TSK-PROBE",
        dependentTaskIds: ["TSK-1"],
        probeExitCriterion: { checkId: "CHK-PROBE", expectedExitCode: 0 },
      },
      tasks: [
        {
          taskId: "TSK-1",
          title: "Implement mobile",
          filesAllowed: [
            WorkflowBoardNonGitArtifactKey.make("apps/mobile/src/Stack.tsx"),
            WorkflowBoardNonGitArtifactKey.make("apps/mobile/src/Stack.test.tsx"),
          ],
          requiredOutputs: [
            {
              path: WorkflowBoardNonGitArtifactKey.make("apps/mobile/src/Stack.tsx"),
              change: "newOrChanged",
              content: "nonempty",
            },
          ],
          testingMethod: "test-first",
          testingIntent: {
            orderEvidence: {
              checkId: "CHK-MOBILE",
              testPaths: ["apps/mobile/src/Stack.test.tsx"],
              implementationPaths: ["apps/mobile/src/Stack.tsx"],
            },
          },
          status: "failed",
        },
      ],
      taskExecutions: [
        {
          taskId: "TSK-1",
          status: "failed",
          threadId: ThreadId.make("thread-task"),
          runId: null,
          stageRunId: null,
          worktreePath: null,
          branch: null,
          attempt: PositiveInt.make(1),
          startedAt: null,
          endedAt: null,
          lastError: "Assertion failed",
          noChanges: true,
        },
      ],
      shipReadiness: {
        status: "ready",
        ready: true,
        productSnapshotDigest: "snap-42",
        blockers: [],
        deliveryReceipt: null,
      },
    });

    act(() => {
      root.render(
        <WorkflowCardRouteScreen
          route={{
            params: { environmentId: ENV_1, projectId: PROJ_1, cardId: CARD_1 },
          }}
        />,
      );
    });

    // Reconcile & resume when paused with recovery needed
    await act(async () => {
      clickButton("Reconcile & resume");
    });
    expect(mocks.commandMocks.resumeCard).toHaveBeenCalledWith({
      environmentId: ENV_1,
      input: { cardId: CARD_1, expectedRevision: 2, reconcileInterrupted: true },
    });

    // Record manual acceptance in Ship tab (card is paused? Wait: when active, Save observation shows!)
    mocks.cardData = { ...mocks.cardData, status: "active", hasUnreconciledEdits: false };
    act(() => {
      root.render(
        <WorkflowCardRouteScreen
          route={{
            params: { environmentId: ENV_1, projectId: PROJ_1, cardId: CARD_1 },
          }}
        />,
      );
    });

    await act(async () => {
      clickButton("Save observation");
    });
    expect(mocks.commandMocks.recordManualAcceptance).toHaveBeenCalledWith({
      environmentId: ENV_1,
      input: {
        cardId: CARD_1,
        expectedRevision: 2,
        criterionId: "AC-1",
        verdict: "pass",
        expectedProductSnapshotDigest: "snap-42",
      },
    });

    const acceptanceProcedure = {
      id: "procedure-1",
      procedure: "Open the real application",
      expectedObservation: { kind: "observation" as const, text: "The feature is visible" },
      phase: "preDelivery" as const,
      boundary: "real" as const,
      fixtures: [],
    };
    mocks.cardData = {
      ...mocks.cardData,
      acMappings: [{ criterionId: "AC-1", method: "manual", acceptanceProcedure }],
      acObservations: [
        {
          criterionId: "AC-1",
          method: "manual",
          status: "pending",
          checkIds: [],
          procedure: acceptanceProcedure.procedure,
          acceptanceProcedure,
          procedureDigest: "sha256:procedure-current",
          observationNote: "Observed the feature in the real app",
          evidenceRef: null,
          evidenceDigest: null,
          productSnapshotDigest: "snap-42",
          observedBy: null,
          observedAt: null,
          updatedAt: IsoDateTime.make("2026-11-27T00:10:00.000Z"),
        },
      ],
    };
    act(() =>
      root.render(
        <WorkflowCardRouteScreen
          route={{ params: { environmentId: ENV_1, projectId: PROJ_1, cardId: CARD_1 } }}
        />,
      ),
    );
    expect(container.textContent).toContain("Current procedure digest");
    expect(
      [...container.querySelectorAll("button")].find(
        (button) => button.textContent === "Save observation",
      )?.disabled,
    ).toBe(true);
    clickButton("Real");
    await act(async () => clickButton("Save observation"));
    expect(mocks.commandMocks.recordManualAcceptance).toHaveBeenLastCalledWith({
      environmentId: ENV_1,
      input: {
        cardId: CARD_1,
        expectedRevision: 2,
        criterionId: "AC-1",
        verdict: "pass",
        note: "Observed the feature in the real app",
        expectedProductSnapshotDigest: "snap-42",
        expectedProcedureDigest: "sha256:procedure-current",
        boundary: "real",
      },
    });

    await act(async () => {
      clickButton("Accept change");
    });
    expect(mocks.commandMocks.approveDelivery).toHaveBeenCalledWith({
      environmentId: ENV_1,
      input: {
        cardId: CARD_1,
        expectedRevision: 2,
        expectedProductSnapshotDigest: "snap-42",
      },
    });

    clickButton("Plan");
    expect(container.textContent).toContain("New or changed outputs");
    expect(container.textContent).toContain("apps/mobile/src/Stack.tsx · Nonempty");
    expect(container.textContent).toContain("Ordered native check evidence");
    expect(container.textContent).toContain("CHK-MOBILE");
    expect(container.textContent).toContain("Test files: apps/mobile/src/Stack.test.tsx");
    expect(container.textContent).toContain("Probe exit criterion");
    expect(container.textContent).toContain("TSK-PROBE · CHK-PROBE");
    expect(container.textContent).toContain("Dependent tasks: TSK-1");

    // Switch to Execute tab and retry failed task
    clickButton("Execute");
    expect(container.textContent).toContain("Read-only candidate file · verification/sample.py");
    expect(container.textContent).toContain(`Sandbox digest · sha256:${"b".repeat(64)}`);
    clickButton("Effective execution assurance");
    expect(container.textContent).toContain("Current route diagnostic");
    expect(container.textContent).toContain("Post-run detection");
    expect(container.textContent).toContain("Unsupported control");
    expect(container.textContent).toContain("Cannot prevent transient writes");
    expect(container.textContent).toContain("This diagnostic describes the current route.");
    await act(async () => {
      clickButton("Retry task");
    });
    expect(mocks.commandMocks.retryStep).toHaveBeenCalledWith({
      environmentId: ENV_1,
      input: {
        cardId: CARD_1,
        expectedRevision: 2,
        stepKind: "task",
        targetId: "TSK-1",
      },
    });
    await act(async () => clickButton("Complete without changes"));
    expect(mocks.commandMocks.retryStep).toHaveBeenLastCalledWith({
      environmentId: ENV_1,
      input: {
        cardId: CARD_1,
        expectedRevision: 2,
        stepKind: "task",
        targetId: "TSK-1",
        completeWithoutChanges: true,
      },
    });
    mocks.promptValue = "The task has an incorrect result";
    await act(async () => clickButton("Record defect"));
    expect(mocks.commandMocks.retryStep).toHaveBeenLastCalledWith({
      environmentId: ENV_1,
      input: {
        cardId: CARD_1,
        expectedRevision: 2,
        stepKind: "task",
        targetId: "TSK-1",
        changeDisposition: "defect",
        reason: "The task has an incorrect result",
      },
    });

    // Inspect read-only Harness readiness & gates
    mocks.environments[0]!.serverConfig = {
      settings: { ...DEFAULT_SERVER_SETTINGS, workflowsEnabled: true },
      environment: { capabilities: { projectWorkflowBoard: true, harnessWorkbench: true } },
    };
    mocks.harnessHealthData = {
      projectId: PROJ_1,
      autonomyMode: "delegate",
      harnessPresent: true,
      policyOverrides: [],
      canary: {
        available: true,
        initialized: true,
        state: "healthy",
        cliVersion: "0.4.0",
        policyPath: ".harness/policy.json",
        totalChecks: NonNegativeInt.make(3),
        passedChecks: NonNegativeInt.make(3),
        deniedIncidents: NonNegativeInt.make(0),
        askedIncidents: NonNegativeInt.make(1),
        checkedAt: IsoDateTime.make("2026-11-27T01:00:00.000Z"),
        message: "ok",
      },
      qualifications: [
        {
          providerInstanceId: ProviderInstanceId.make("prov-codex"),
          executablePath: "/usr/local/bin/codex",
          runtimeVersion: "1.2.0",
          binarySha256: "sha256:codex",
          sandboxBackend: "bwrap",
          status: "qualified",
          verifiedAt: IsoDateTime.make("2026-11-27T01:00:00.000Z"),
        },
      ],
      computationalSensors: [
        {
          sensorId: "tsgo",
          label: "Effect TSGO",
          kind: "computational",
          status: "passed",
          passCount: NonNegativeInt.make(2),
          failCount: NonNegativeInt.make(0),
          lastRunAt: IsoDateTime.make("2026-11-27T01:00:00.000Z"),
          detail: "0 diagnostics",
        },
      ],
      inferentialSensors: [
        {
          sensorId: "stage-review",
          label: "Independent reviewer",
          kind: "inferential",
          status: "passed",
          passCount: NonNegativeInt.make(1),
          failCount: NonNegativeInt.make(0),
          lastRunAt: IsoDateTime.make("2026-11-27T01:00:00.000Z"),
          detail: "No open findings",
        },
      ],
      activeHumanGates: ["auth", "permissions", "codify_promote"],
      generatedAt: IsoDateTime.make("2026-11-27T01:00:00.000Z"),
    };
    mocks.contextPackData = {
      repoMapPath: "AGENTS.md",
      repoMapLines: NonNegativeInt.make(118),
      repoMapWithinBudget: true,
      skillsLoaded: ["test-legioncode-mobile"],
      exposedMcpToolsCount: NonNegativeInt.make(4),
      baselineDigest: "sha256:base",
      staleSources: [],
      poisoningWarnings: [],
    };
    act(() => {
      root.render(
        <WorkflowCardRouteScreen
          route={{
            params: { environmentId: ENV_1, projectId: PROJ_1, cardId: CARD_1 },
          }}
        />,
      );
    });
    expect(container.textContent).toContain("Autonomy: Delegate");
    expect(container.textContent).toContain("Qualification: Qualified (1/1)");
    expect(container.textContent).toContain("Computational: 1/1 passed");
    expect(container.textContent).toContain("Inferential: 1/1 passed");
    expect(container.textContent).toContain("Context pack: 118 lines");
    expect(container.textContent).toContain("Auth");
    expect(container.textContent).toContain("Permissions");
    expect(container.textContent).toContain("Delivery ship");
    expect(container.textContent).toContain("Codify promote");
    expect(container.textContent).not.toMatch(/import hermes yaml|edit policy\.json|import cli/i);

    clickButton("Execute");
    expect(container.textContent).toContain("Dual sensor readiness");
    expect(container.textContent).toContain("Effect TSGO");
    expect(container.textContent).toContain("Independent reviewer");
  });

  it("switches cleanly to an EnvironmentId containing ':' without losing the selected project", () => {
    const COLON_ENV = EnvironmentId.make("peer:env-1");
    const COLON_PROJ = ProjectId.make("proj-colon");
    mocks.environments = [
      {
        environmentId: ENV_1,
        label: "Env One",
        connection: { phase: "connected" },
        serverConfig: {
          settings: { ...DEFAULT_SERVER_SETTINGS, workflowsEnabled: true },
          environment: { capabilities: { projectWorkflowBoard: true } },
        },
      },
      {
        environmentId: COLON_ENV,
        label: "Colon Env",
        connection: { phase: "connected" },
        serverConfig: {
          settings: { ...DEFAULT_SERVER_SETTINGS, workflowsEnabled: true },
          environment: { capabilities: { projectWorkflowBoard: true } },
        },
      },
    ];
    mocks.projects = [
      {
        environmentId: ENV_1,
        id: PROJ_1,
        title: "Alpha",
        workspaceRoot: "/repo/alpha",
        archivedAt: null,
      },
      {
        environmentId: COLON_ENV,
        id: COLON_PROJ,
        title: "Beta Colon",
        workspaceRoot: "/repo/beta",
        archivedAt: null,
      },
    ];
    mocks.snapshotData = {
      projectId: COLON_PROJ,
      revision: NonNegativeInt.make(1),
      generatedAt: IsoDateTime.make("2026-11-27T01:00:00.000Z"),
      cards: [
        {
          cardId: CARD_1,
          projectId: COLON_PROJ,
          title: "Colon environment card",
          stage: "spec",
          status: "active",
          revision: PositiveInt.make(1),
          currentTask: null,
          blockerSummary: null,
          nextAction: "approve_spec",
          specApprovedRevision: null,
          specApprovalStatus: null,
          activeThreadId: null,
          createdAt: IsoDateTime.make("2026-11-27T00:00:00.000Z"),
          updatedAt: IsoDateTime.make("2026-11-27T01:00:00.000Z"),
        },
      ],
    };

    act(() => {
      root.render(<WorkflowBoardRouteScreen route={{ params: undefined }} />);
    });
    clickButton("Beta Colon (Colon Env)");
    expect(container.textContent).not.toContain("Project not found");
    expect(container.textContent).toContain("Beta Colon · Colon Env");
    expect(container.textContent).toContain("Colon environment card");
  });

  it("renders Project not found fallback without crashing on blank WorkflowCardRouteScreen params", () => {
    act(() => {
      root.render(
        <WorkflowCardRouteScreen
          route={{
            params: { environmentId: "", projectId: PROJ_1, cardId: CARD_1 },
          }}
        />,
      );
    });
    expect(container.textContent).toContain("Project not found");

    act(() => {
      root.render(
        <WorkflowCardRouteScreen
          route={{
            params: { environmentId: ENV_1, projectId: "   ", cardId: "" },
          }}
        />,
      );
    });
    expect(container.textContent).toContain("Project not found");
  });

  it("prevents duplicate Dialog.confirm calls while a dialog or action is pending", async () => {
    const deferred = Promise.withResolvers<{ _tag: "Success" }>();
    mocks.commandMocks.pauseCard.mockReturnValue(deferred.promise);
    mocks.cardData = makeDetail();
    mocks.deferConfirm = true;

    act(() => {
      root.render(
        <WorkflowCardRouteScreen
          route={{
            params: { environmentId: ENV_1, projectId: PROJ_1, cardId: CARD_1 },
          }}
        />,
      );
    });

    // Double-tapping Approve spec before native dialog resolves opens only one dialog
    const approveBtn = clickButton("Approve spec");
    act(() => {
      approveBtn.click();
    });
    expect(mocks.confirmCalls).toHaveLength(1);

    // Cancelling releases the dialog guard so user can open it again
    act(() => {
      mocks.pendingConfirmCallbacks?.onCancel?.();
    });
    act(() => {
      approveBtn.click();
    });
    expect(mocks.confirmCalls).toHaveLength(2);
    act(() => {
      mocks.pendingConfirmCallbacks?.onCancel?.();
    });

    // Same-tick Approve spec while Pause is in-flight does not open Dialog.confirm
    const pauseBtn = [...container.querySelectorAll("button")].find((btn) =>
      btn.textContent?.includes("Pause"),
    )!;
    act(() => {
      pauseBtn.click();
      approveBtn.click();
    });
    expect(mocks.commandMocks.pauseCard).toHaveBeenCalledTimes(1);
    expect(mocks.confirmCalls).toHaveLength(2);

    await act(async () => {
      deferred.resolve({ _tag: "Success" });
    });
  });
});
