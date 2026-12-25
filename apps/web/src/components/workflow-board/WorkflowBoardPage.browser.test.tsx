import { AsyncResult, Atom } from "effect/reactivity";
import * as Cause from "effect/Cause";
import {
  DEFAULT_SERVER_SETTINGS,
  EnvironmentId,
  IsoDateTime,
  NonNegativeInt,
  PositiveInt,
  RunAttemptId,
  type ExecutionObjectiveCommandInput,
  type ExecutionObjectiveProjection,
  type ProductDesignCommandInput,
  type ProductDesignInspectSourcesResult,
  type ProductDesignSnapshot,
  type ProductReleaseCommandInput,
  type ProductReleaseDeliveryOperation,
  type ProductReleaseNativeCheckReceipt,
  type ProductReleaseSnapshot,
  type ProductIntegrationRefPreview,
  type ProductIntegrationRefReceipt,
  type ProductIntegrationRefRecovery,
  type ProductIntegrationRefSettlement,
  type RunReleaseNativeCheckInput,
  type ProductTargetCommandInput,
  type ProductIntentBundle,
  type ProductTargetContent,
  type ProductTargetSnapshot,
  ProjectId,
  ProviderInstanceId,
  RunId,
  ThreadId,
  WorkflowBoardApprovalId,
  WorkflowBoardArtifactKey,
  WorkflowBoardNonGitArtifactKey,
  WorkflowBoardStageRunId,
  WorkflowCardId,
  type GitRunStackedActionResult,
  type ProjectWorkflowBoardSnapshot,
  type RequirementTraceability,
  type SelectAcceptanceMethodInput,
  type ServerProvider,
  type VcsStatusResult,
  type WorkflowBoardApplyCliImportResult,
  type WorkflowBoardCliTitleReconciliation,
  type WorkflowBoardCliHistoricalExecutionEvidence,
  type WorkflowBoardCliVerificationOutputHistory,
  type WorkflowBoardCliVerificationOutputPreview,
  type WorkflowBoardRunCliVerificationOutputInput,
  type WorkflowBoardVerificationOutputReceipt,
  type WorkflowBoardArtifact,
  type WorkflowBoardCardSummary,
  type WorkflowBoardCliDecisionAdoptionPreview,
  type WorkflowBoardComponentAssurancePreview,
  type WorkflowBoardComponentAssuranceSetPreview,
  type WorkflowBoardComponentAssuranceSetState,
  type WorkflowBoardComponentAssuranceSelection,
  type WorkflowBoardComponentAssuranceSourceSubject,
  type WorkflowBoardComponentAssuranceReceiptView,
  type WorkflowBoardGetCardDiffResult,
  type WorkflowBoardPreviewCliImportResult,
  type WorkflowBoardPlanDocument,
  type WorkflowBoardReviewRemediationSnapshot,
  type WorkflowBoardRecordDecisionFollowupInput,
  type WorkflowBoardUpdateSpecInput,
  type WorkflowBoardPlannedCheck,
  type WorkflowBoardSetDecisionGraphInput,
  type WorkflowDecisionGraphRecord,
  type WorkflowBoardUpdatePlanInput,
  type WorkflowCardDetail,
  type WorkflowDecisionDelegationAction,
  type WorkflowDecisionDelegations,
} from "@legioncode/contracts";
import { describe, expect, it, vi } from "vite-plus/test";
import { page as browserPage, userEvent } from "vite-plus/test/browser";

import "~/index.css";
import { render } from "../../../test/render";
import { useStableCallback } from "../../hooks/useStableCallback";
import type { SidebarProjectSnapshot } from "../../sidebarProjectGrouping";
import { SidebarProjectFolderHeader } from "../sidebar/SidebarProjectFolderHeader";
import { WorkflowBoardPage } from "./WorkflowBoardPage";
import { WorkflowBoardCliComponentAssuranceSetPanel } from "./WorkflowBoardCliComponentAssuranceSetPanel";
import { WorkflowBoardCliComponentAssurancePanel } from "./WorkflowBoardCliComponentAssurancePanel";
import { WorkflowBoardCliVerificationOutput } from "./WorkflowBoardCliVerificationOutput";
import { WorkflowBoardCliTitleReconciliation as CliTitleReconciliation } from "./WorkflowBoardCliTitleReconciliation";
import { WorkflowBoardCliDecisionAdoption } from "./WorkflowBoardCliDecisionAdoption";
import { WorkflowBoardCliMethodAuthoring } from "./WorkflowBoardCliMethodCatalog";
import { WorkflowBoardReleaseCandidateEditor } from "./WorkflowBoardReleaseCandidateEditor";
import type { WorkflowBoardSearch } from "./workflowBoard.logic";

const ENV_ID = EnvironmentId.make("env-1");
const ENV_2_ID = EnvironmentId.make("env-2");
const PROJECT_ID = ProjectId.make("proj-1");
const PROJECT_2_ID = ProjectId.make("proj-2");
const CARD_1 = WorkflowCardId.make("card-1");
const CARD_2 = WorkflowCardId.make("card-2");
const THREAD_ID = ThreadId.make("thread-plan-1");

const DEV_REPLAY_PROVIDER = {
  instanceId: ProviderInstanceId.make("devReplay"),
  driver: "devReplay",
  enabled: true,
  installed: true,
  status: "ready",
  availability: "available",
  auth: { status: "authenticated" },
  models: [{ slug: "dev-replay", name: "Replay (dev)", isDefault: true, isCustom: false }],
} as unknown as ServerProvider;

const PROJECT_GROUP = {
  id: PROJECT_ID,
  environmentId: ENV_ID,
  name: "t3code",
  workspaceRoot: "/repo/t3code",
  repositoryIdentity: null,
  defaultModelSelection: null,
  scripts: [],
  trackedFolders: [],
  createdAt: IsoDateTime.make("2026-11-24T00:00:00.000Z"),
  updatedAt: IsoDateTime.make("2026-11-24T00:00:00.000Z"),
  isScratch: false,
  projectKey: "repo:t3code",
  displayName: "t3code",
  groupedProjectCount: 1,
  environmentPresence: "local-only",
  allRemoteMembersAreDesktopLocal: false,
  allRemoteMembersAreWsl: false,
  remoteEnvironmentLabels: [],
  pinned: false,
  archived: false,
  memberProjectRefs: [{ environmentId: ENV_ID, projectId: PROJECT_ID }],
  memberProjects: [
    {
      id: PROJECT_ID,
      environmentId: ENV_ID,
      name: "t3code",
      workspaceRoot: "/repo/t3code",
      repositoryIdentity: null,
      defaultModelSelection: null,
      scripts: [],
      trackedFolders: [],
      createdAt: IsoDateTime.make("2026-11-24T00:00:00.000Z"),
      updatedAt: IsoDateTime.make("2026-11-24T00:00:00.000Z"),
      isScratch: false,
      physicalProjectKey: "env-1:/repo/t3code",
      environmentLabel: "Local",
    },
  ],
} as unknown as SidebarProjectSnapshot;

const MULTI_CHECKOUT_GROUP = {
  ...PROJECT_GROUP,
  groupedProjectCount: 2,
  environmentPresence: "mixed",
  remoteEnvironmentLabels: ["Remote"],
  memberProjectRefs: [
    { environmentId: ENV_ID, projectId: PROJECT_ID },
    { environmentId: ENV_2_ID, projectId: PROJECT_2_ID },
  ],
  memberProjects: [
    ...PROJECT_GROUP.memberProjects,
    {
      id: PROJECT_2_ID,
      environmentId: ENV_2_ID,
      name: "t3code",
      workspaceRoot: "/srv/t3code",
      repositoryIdentity: null,
      defaultModelSelection: null,
      scripts: [],
      trackedFolders: [],
      createdAt: IsoDateTime.make("2026-11-24T00:00:00.000Z"),
      updatedAt: IsoDateTime.make("2026-11-24T00:00:00.000Z"),
      isScratch: false,
      physicalProjectKey: "env-2:/srv/t3code",
      environmentLabel: "Remote",
    },
  ],
} as unknown as SidebarProjectSnapshot;

const state = vi.hoisted(() => ({
  search: {} as WorkflowBoardSearch,
  connected: true,
  multiCheckout: false,
  workflowsEnabled: true,
  projectWorkflowBoard: true as boolean | undefined,
  tileAssistant: false,
  projectProductWorkflowVersion: undefined as number | undefined,
  remoteProductWorkflowVersion: undefined as number | undefined,
  platformOs: "windows" as "windows" | "linux",
  canRead: true,
  canOperate: true,
  snapshot: null as ProjectWorkflowBoardSnapshot | null,
  cardDetail: null as WorkflowCardDetail | null,
  artifact: null as WorkflowBoardArtifact | null,
  cardDiff: null as WorkflowBoardGetCardDiffResult | null,
  productTargetSnapshot: null as ProductTargetSnapshot | null,
  outputPreview: null as WorkflowBoardCliVerificationOutputPreview | null,
  titleReconciliationPreview: null as WorkflowBoardCliTitleReconciliation | null,
  outputHistory: null as WorkflowBoardCliVerificationOutputHistory | null,
  outputRunReceipt: null as WorkflowBoardVerificationOutputReceipt | null,
  designSnapshot: null as ProductDesignSnapshot | null,
  designCommandError: null as string | null,
  designQueryError: null as string | null,
  productQueryError: null as string | null,
  designSourceInspection: null as ProductDesignInspectSourcesResult | null,
  designSourceRequests: [] as unknown[],
  releaseSnapshot: null as ProductReleaseSnapshot | null,
  runReleaseNativeCheckHandler: null as
    | ((input: RunReleaseNativeCheckInput) => ProductReleaseNativeCheckReceipt)
    | null,
  requirementTracePage: null as RequirementTraceability | null,
  decisionDelegations: null as WorkflowDecisionDelegations | null,
  decisionGraphRecord: null as WorkflowDecisionGraphRecord | null,
  executionObjective: null as ExecutionObjectiveProjection | null,
  applyExecutionObjectiveHandler: null as
    | ((input: ExecutionObjectiveCommandInput) => ExecutionObjectiveProjection | null)
    | null,
  applyReleaseCommandHandler: null as
    | ((input: ProductReleaseCommandInput) => ProductReleaseSnapshot)
    | null,
  applyDesignCommandHandler: null as
    | ((input: ProductDesignCommandInput) => ProductDesignSnapshot)
    | null,
  productIntentExportBundle: null as ProductIntentBundle | null,
  decisionsResult: null as {
    readonly decisions: ReadonlyArray<{
      readonly cardId: WorkflowCardId;
      readonly cardTitle: string;
      readonly stage: "spec";
      readonly decision: NonNullable<WorkflowCardDetail["exploration"]>["decisions"][number];
    }>;
    readonly nextCursor?: {
      readonly updatedAt: IsoDateTime;
      readonly cardId: WorkflowCardId;
      readonly decisionId: string;
    };
  } | null,
  decisionsRequests: [] as Array<unknown>,
  decisionsError: null as string | null,
  applyProductCommandHandler: null as
    | ((
        input: unknown,
      ) => Promise<
        | { readonly _tag: "Success"; readonly value: ProductTargetSnapshot }
        | { readonly _tag: "Failure"; readonly cause: Cause.Cause<unknown> }
      >)
    | null,
  vcsStatus: null as VcsStatusResult | null,
  approveDeliveryError: null as Error | null,
  previewCliImportResult: null as WorkflowBoardPreviewCliImportResult | null,
  cliDecisionAdoption: null as WorkflowBoardCliDecisionAdoptionPreview | null,
  reviewRemediation: null as WorkflowBoardReviewRemediationSnapshot | null,
  componentAssuranceRunReceipts: {} as Record<string, WorkflowBoardComponentAssuranceReceiptView>,
  componentAssuranceSetPreview: null as WorkflowBoardComponentAssuranceSetPreview | null,
  componentAssuranceSet: null as WorkflowBoardComponentAssuranceSetState | null,
  componentAssurance: null as WorkflowBoardComponentAssurancePreview | null,
  integrationRef: null as ProductIntegrationRefPreview | null,
  integrationRefUpdatedAt: 1,
  integrationRefRecovery: null as ProductIntegrationRefRecovery | null,
  integrationRefSettlement: null as ProductIntegrationRefSettlement | null,
  integrationRefResult: null as ProductIntegrationRefReceipt | null,
  previewCliImportError: null as Error | null,
  previewCliImportHandler: null as
    | ((input: {
        readonly projectId: ProjectId;
        readonly cliDir?: string;
      }) => Promise<
        | { readonly _tag: "Success"; readonly value: WorkflowBoardPreviewCliImportResult }
        | { readonly _tag: "Failure"; readonly cause: Cause.Cause<unknown> }
      >)
    | null,
  applyCliImportResult: null as WorkflowBoardApplyCliImportResult | null,
  applyCliImportError: null as Error | null,
  applyCliImportHandler: null as
    | ((
        input: unknown,
      ) => Promise<
        | { readonly _tag: "Success"; readonly value: WorkflowBoardApplyCliImportResult }
        | { readonly _tag: "Failure"; readonly cause: Cause.Cause<unknown> }
      >)
    | null,
  proposeAmendmentHandler: null as
    | ((
        input: unknown,
      ) => Promise<
        | { readonly _tag: "Success"; readonly value: unknown }
        | { readonly _tag: "Failure"; readonly cause: Cause.Cause<unknown> }
      >)
    | null,
  providers: [] as ServerProvider[],
  threadShellPresent: true,
  requestedQueryKinds: new Set<string>(),
  calls: [] as Array<readonly [action: string, input: unknown]>,
  navigations: [] as Array<unknown>,
}));

vi.mock("@effect/atom-react", async (original) => {
  const actual = await original<typeof import("@effect/atom-react")>();
  return {
    ...actual,
    useAtomValue: (...args: Parameters<typeof actual.useAtomValue>) => {
      const value = actual.useAtomValue(...args);
      return args[0] === canOperateAtom || args[0] === cannotOperateAtom ? state.canOperate : value;
    },
  };
});

const canReadAtom = Atom.make(true);
const cannotReadAtom = Atom.make(false);
const canOperateAtom = Atom.make(true);
const cannotOperateAtom = Atom.make(false);
const emptyServerConfigAtom = Atom.make(null);
const noopVcsActionStateAtom = Atom.make({
  operation: null,
  isRunning: false,
  currentLabel: null,
  hookName: null,
  lastOutputLine: null,
  phaseStartedAtMs: null,
  hookStartedAtMs: null,
});
const noopRevalidateAtom = Atom.make(null);

function makeSummary(
  overrides: Partial<WorkflowBoardCardSummary> & Pick<WorkflowBoardCardSummary, "cardId" | "title">,
): WorkflowBoardCardSummary {
  return {
    projectId: PROJECT_ID,
    stage: "spec",
    status: "active",
    revision: PositiveInt.make(1),
    currentTask: null,
    blockerSummary: null,
    nextAction: "draft_spec",
    specApprovedRevision: null,
    specApprovalStatus: null,
    activeThreadId: null,
    createdAt: IsoDateTime.make("2026-11-24T00:00:00.000Z"),
    updatedAt: IsoDateTime.make("2026-11-24T00:01:00.000Z"),
    ...overrides,
  };
}

function makeDetail(overrides: Partial<WorkflowCardDetail> = {}): WorkflowCardDetail {
  return {
    ...makeSummary({ cardId: CARD_1, title: "Feature A" }),
    workspaceStrategy: { type: "root" },
    modelSelection: { instanceId: ProviderInstanceId.make("devReplay"), model: "dev-replay" },
    runtimeMode: "full-access",
    interactionMode: "default",
    spec: {
      title: "Feature A",
      brief: "Initial idea",
      sourceType: "idea",
      assistanceMode: "balanced",
      acceptanceCriteria: [{ id: "AC-1", text: "Board renders" }],
      constraints: [],
      sourceRefs: [],
      wireframesIndex: null,
      specDigest: "sha256:digest-1",
      updatedAt: IsoDateTime.make("2026-11-24T00:01:00.000Z"),
    },
    specApproval: null,
    stageRuns: [],
    revisions: [],
    artifactKeys: [WorkflowBoardArtifactKey.make("spec.md")],
    ...overrides,
  };
}

async function proveComponentAssuranceActions(
  screen: Awaited<ReturnType<typeof render>>,
  draft: WorkflowBoardPlanDocument,
) {
  const source = {
    planKey: "assurance-plan",
    methodKey: "assurance-method",
    criterionId: "AC-1",
    methodId: "price",
    validatorId: "native-price",
    assetEntryId: "configured-validator",
  };
  const subject = {
    sourceDigest: "sha256:cli-source",
    assuranceManifestDigest: "sha256:assurance",
    specManifestDigest: "sha256:spec",
    sourcePlanPath: ".legion-cli/assurance/plan.yaml",
    sourcePlanSha256: "sha256:plan",
    sourceMethodKey: source.methodKey,
    sourceMethodSha256: "sha256:method",
    criterionId: source.criterionId,
    methodId: source.methodId,
    validatorId: source.validatorId,
    assetEntryId: source.assetEntryId,
    assetEntryDigest: `sha256:${"a".repeat(64)}`,
  };
  const card = makeDetail({
    stage: "spec",
    cliAdoptionReview: {
      ...state.cardDetail!.cliAdoptionReview!,
      sourceDigest: subject.sourceDigest,
    },
    cliImport: {
      adoption: {
        assuranceSource: {
          specId: "SPEC",
          unavailableCount: 0,
          omittedSourceCount: 0,
          records: [
            {
              key: source.planKey,
              kind: "plan",
              sourceSpecId: "SPEC",
              validators: [
                {
                  id: source.validatorId,
                  extensionCheckId: "json-contract",
                  acceptanceIds: ["AC-1"],
                  inputFiles: ["src/input.ts"],
                  configuration: { assertions: [{ id: "price" }] },
                },
              ],
            },
            {
              key: source.methodKey,
              kind: "acceptanceMethod",
              sourceSpecId: "SPEC",
              methods: [{ id: source.methodId, validatorId: source.validatorId }],
            },
          ],
        },
      },
    } as unknown as NonNullable<WorkflowCardDetail["cliImport"]>,
  });
  state.componentAssurance = {
    cardRevision: card.revision,
    subject,
    bindingDigest: null,
    historicalApprovalCount: 1,
    acceptanceMethodCatalog: null,
    latestReceipt: null,
  };
  await screen.rerender(
    <WorkflowBoardCliComponentAssurancePanel
      card={card}
      environmentId={ENV_ID}
      onActionError={vi.fn()}
    />,
  );
  await expect
    .element(screen.getByRole("button", { name: "Bind reviewed validator" }))
    .not.toBeInTheDocument();
  await screen.getByLabelText("Configured validator asset ID").fill(source.assetEntryId);
  await screen.getByRole("button", { name: "Preview source validator" }).click();
  await screen.getByRole("button", { name: "Bind reviewed validator" }).click();
  expect(state.calls).toContainEqual([
    "bind source component assurance",
    expect.objectContaining({
      source,
      subject,
      expectedRevision: card.revision,
      expectedBindingDigest: null,
    }),
  ]);
  state.componentAssurance = {
    ...state.componentAssurance!,
    bindingDigest: `sha256:${"b".repeat(64)}`,
    acceptanceMethodCatalog: draft.acceptanceMethodCatalog ?? null,
  };
  const time = IsoDateTime.make("2026-11-29T00:00:00Z");
  const approval = {
    id: WorkflowBoardApprovalId.make("approved-plan"),
    gate: "plan",
    status: "valid",
    revision: PositiveInt.make(4),
    artifactDigest: "sha256:plan",
    specDigest: "sha256:spec",
    wireframesDigest: null,
    planDigest: "sha256:plan",
    approvedAt: time,
    approvedBy: "Owner",
  } as const;
  const selection = {
    selectionId: "fresh-native-selection",
    criterionId: source.criterionId,
    methodId: source.methodId,
    catalogDigest: "sha256:catalog",
    methodDigest: "sha256:method",
    planApprovalId: approval.id,
    cardRevision: card.revision,
    selectedBy: "Owner",
    selectedSession: "session",
    selectedAt: time,
  };
  const executing = {
    ...card,
    stage: "execute",
    planApproval: approval,
    acceptanceMethodCatalogIdentity: {
      catalogDigest: "sha256:catalog",
      methods: [
        {
          criterionId: source.criterionId,
          methodId: source.methodId,
          methodDigest: selection.methodDigest,
        },
      ],
    },
    cliAdoptionReview: {
      ...card.cliAdoptionReview!,
      componentAssurance: {
        source,
        bindingDigest: `sha256:${"b".repeat(64)}`,
        latestReceipt: null,
      },
    },
  } as const;
  await screen.rerender(
    <WorkflowBoardCliComponentAssurancePanel
      card={executing}
      environmentId={ENV_ID}
      onActionError={vi.fn()}
    />,
  );
  await expect.element(screen.getByRole("button", { name: "Run native validator" })).toBeDisabled();
  const selected = { ...executing, acceptanceMethodSelections: [selection] };
  state.componentAssurance = {
    ...state.componentAssurance!,
    latestReceipt: {
      claimId: "claim",
      receiptDigest: "sha256:receipt",
      subject: {
        bindingDigest: `sha256:${"b".repeat(64)}`,
        planApprovalId: approval.id,
        nativePlanDigest: "sha256:plan",
        cardRevision: card.revision,
        methodEpoch: selection.selectionId,
        checkoutDigest: "sha256:checkout",
        packetDigest: "sha256:packet",
        sourceSnapshotDigest: "sha256:snapshot",
      },
      phase: "settled",
      outcome: {
        result: "passed",
        evidenceDigest: "sha256:output",
        note: "Independent component assertion passed.",
      },
      claimedAt: time,
      settledAt: time,
    },
  };
  await screen.rerender(
    <WorkflowBoardCliComponentAssurancePanel
      card={selected}
      environmentId={ENV_ID}
      onActionError={vi.fn()}
    />,
  );
  await screen.getByRole("button", { name: "Run native validator" }).click();
  expect(state.calls).toContainEqual([
    "run native component assurance",
    expect.objectContaining({
      source,
      expectedRevision: card.revision,
      expectedBindingDigest: `sha256:${"b".repeat(64)}`,
    }),
  ]);
  await expect.element(screen.getByText("Native validator passed", { exact: true })).toBeVisible();
  await screen.rerender(
    <WorkflowBoardCliComponentAssurancePanel
      card={{
        ...selected,
        acceptanceMethodSelections: [{ ...selection, selectionId: "later-selection" }],
      }}
      environmentId={ENV_ID}
      onActionError={vi.fn()}
    />,
  );
  await expect
    .element(
      screen.getByText(
        "Historical validator receipt. The current binding or method selection differs.",
        { exact: true },
      ),
    )
    .toBeVisible();
}

async function proveComponentAssuranceSetActions(
  screen: Awaited<ReturnType<typeof render>>,
  draft: WorkflowBoardPlanDocument,
) {
  const source: readonly WorkflowBoardComponentAssuranceSelection[] = [
    {
      planKey: "set-plan",
      methodKey: "price-mapping",
      criterionId: "AC-1",
      methodId: "price",
      validatorId: "native-price",
      assetEntryId: "configured-price",
    },
    {
      planKey: "set-plan",
      methodKey: "tax-mapping",
      criterionId: "AC-2",
      methodId: "tax",
      validatorId: "native-tax",
      assetEntryId: "configured-tax",
    },
  ];
  const subjects: readonly WorkflowBoardComponentAssuranceSourceSubject[] = source.map((row) => ({
    sourceDigest: "sha256:set-source",
    assuranceManifestDigest: "sha256:set-manifest",
    specManifestDigest: "sha256:spec",
    sourcePlanPath: ".legion-cli/assurance/set.yaml",
    sourcePlanSha256: "sha256:plan-file",
    sourceMethodKey: row.methodKey,
    sourceMethodSha256: `sha256:${row.methodId}`,
    criterionId: row.criterionId,
    methodId: row.methodId,
    validatorId: row.validatorId,
    assetEntryId: row.assetEntryId,
    assetEntryDigest: `sha256:${"a".repeat(64)}`,
  }));
  const card = makeDetail({
    stage: "spec",
    cliAdoptionReview: {
      ...state.cardDetail!.cliAdoptionReview!,
      sourceDigest: "sha256:set-source",
    },
    cliImport: {
      adoption: {
        assuranceSource: {
          specId: "SPEC",
          unavailableCount: 0,
          omittedSourceCount: 0,
          records: [
            {
              key: "set-plan",
              kind: "plan",
              sourceSpecId: "SPEC",
              blockers: [],
              payload: { acceptanceIds: ["AC-1", "AC-2"] },
              validators: source.map((row) => ({
                id: row.validatorId,
                extensionRef: "extension:json-contract",
                extensionCheckId: "json-contract",
                acceptanceIds: [row.criterionId],
                inputFiles: [`src/${row.methodId}.json`],
                configuration: { assertions: [{ id: row.methodId }] },
                blockers: [],
              })),
            },
            ...[...source].reverse().map((row) => ({
              key: row.methodKey,
              kind: "acceptanceMethod",
              sourceSpecId: "SPEC",
              blockers: [],
              methods: [{ id: row.methodId, validatorId: row.validatorId, blockers: [] }],
            })),
          ],
        },
      },
    } as unknown as NonNullable<WorkflowCardDetail["cliImport"]>,
  });
  state.componentAssuranceSetPreview = {
    cardRevision: card.revision,
    setDigest: null,
    bindingDigest: null,
    members: subjects.map((subject) => ({
      cardRevision: card.revision,
      subject,
      bindingDigest: null,
      historicalApprovalCount: 1,
      acceptanceMethodCatalog: null,
      latestReceipt: null,
    })),
    acceptanceMethodCatalog: [],
  };
  state.componentAssuranceSet = { setDigest: null, members: [], acceptanceMethodCatalog: [] };
  const panel = () => (
    <WorkflowBoardCliComponentAssuranceSetPanel
      card={card}
      environmentId={ENV_ID}
      onActionError={vi.fn()}
    />
  );
  await screen.rerender(panel());
  const preview = screen.getByRole("button", { name: "Preview complete validator set" });
  const bind = screen.getByRole("button", { name: "Bind reviewed validator set" });
  await expect.element(preview).toBeDisabled();
  await expect.element(bind).toBeDisabled();
  await screen
    .getByLabelText("Configured validator asset ID for native-price")
    .fill("configured-price");
  await expect.element(preview).toBeDisabled();
  await screen
    .getByLabelText("Configured validator asset ID for native-tax")
    .fill("configured-tax");
  await preview.click();
  await bind.click();
  expect(state.calls).toContainEqual([
    "bind source component assurance set",
    expect.objectContaining({
      projectId: PROJECT_ID,
      cardId: CARD_1,
      expectedRevision: card.revision,
      expectedSetDigest: null,
      expectedBindingDigest: null,
      source,
      subjects,
      commandId: expect.any(String),
    }),
  ]);
  await screen
    .getByLabelText("Configured validator asset ID for native-price")
    .fill("changed-asset");
  await expect.element(bind).toBeDisabled();
  await screen
    .getByLabelText("Configured validator asset ID for native-price")
    .fill("configured-price");
  state.componentAssuranceSetPreview = {
    ...state.componentAssuranceSetPreview,
    members: [...state.componentAssuranceSetPreview.members].reverse(),
  };
  await screen.rerender(panel());
  await expect.element(bind).toBeDisabled();
  const time = IsoDateTime.make("2026-11-29T00:00:00Z");
  const approval = {
    id: WorkflowBoardApprovalId.make("set-plan-approval"),
    gate: "plan",
    status: "valid",
    revision: PositiveInt.make(4),
    artifactDigest: "sha256:set-plan",
    specDigest: "sha256:spec",
    wireframesDigest: null,
    planDigest: "sha256:set-plan",
    approvedAt: time,
    approvedBy: "Owner",
  } as const;
  const members = source.map((row) => ({
    source: row,
    bindingDigest: `sha256:binding-${row.methodId}`,
    latestReceipt: null,
  }));
  const catalog = source.map((row) => ({
    criterionId: row.criterionId,
    methods: [
      {
        id: row.methodId,
        kind: "assurance" as const,
        taskIds: [],
        assurance: {
          expectedObservation: `${row.methodId} assertion passes`,
          phase: "preDelivery" as const,
          boundary: "real" as const,
          predicate: {
            kind: "assuranceResult" as const,
            validatorId: row.validatorId,
            assetEntryId: row.assetEntryId,
            assetEntryDigest: `sha256:${"a".repeat(64)}`,
            bindingDigest: `sha256:binding-${row.methodId}`,
          },
        },
      },
    ],
  }));
  const selections = source.map((row) => ({
    selectionId: `selection-${row.methodId}`,
    criterionId: row.criterionId,
    methodId: row.methodId,
    catalogDigest: "sha256:set-catalog",
    methodDigest: `sha256:method-${row.methodId}`,
    planApprovalId: approval.id,
    cardRevision: card.revision,
    selectedBy: "Owner",
    selectedSession: "session",
    selectedAt: time,
  }));
  let executing: WorkflowCardDetail = {
    ...card,
    stage: "execute",
    plan: { ...draft, planDigest: "sha256:set-plan", acceptanceMethodCatalog: catalog },
    planApproval: approval,
    acceptanceMethodCatalogIdentity: {
      catalogDigest: "sha256:set-catalog",
      methods: selections.map((row) => ({
        criterionId: row.criterionId,
        methodId: row.methodId,
        methodDigest: row.methodDigest,
      })),
    },
    acceptanceMethodSelections: [selections[0]!],
  };
  state.componentAssuranceSet = {
    setDigest: "sha256:complete-set",
    members,
    acceptanceMethodCatalog: catalog,
  };
  await screen.rerender(
    <WorkflowBoardCliComponentAssuranceSetPanel
      card={executing}
      environmentId={ENV_ID}
      onActionError={vi.fn()}
    />,
  );
  await screen.getByRole("button", { name: "Inspect assurance set" }).click();
  const price = screen.getByRole("button", { name: "Run trusted validator price" });
  const tax = screen.getByRole("button", { name: "Run trusted validator tax" });
  await expect.element(price).toBeEnabled();
  await expect.element(tax).toBeDisabled();
  const receipt = (index: number): WorkflowBoardComponentAssuranceReceiptView => ({
    claimId: `claim-${index}`,
    receiptDigest: `sha256:receipt-${index}`,
    subject: {
      bindingDigest: members[index]!.bindingDigest,
      planApprovalId: approval.id,
      nativePlanDigest: "sha256:set-plan",
      cardRevision: card.revision,
      methodEpoch: selections[index]!.selectionId,
      checkoutDigest: "sha256:checkout",
      packetDigest: `sha256:packet-${index}`,
      sourceSnapshotDigest: `sha256:source-${index}`,
    },
    phase: "settled",
    outcome: {
      result: index === 0 ? "passed" : "failed",
      evidenceDigest: `sha256:output-${index}`,
      note: index === 0 ? "Price passed independently" : "Tax failed independently",
    },
    claimedAt: time,
    settledAt: time,
  });
  state.componentAssuranceRunReceipts = { price: receipt(0), tax: receipt(1) };
  await price.click();
  expect(state.calls).toContainEqual([
    "run native component assurance",
    expect.objectContaining({
      source: source[0],
      expectedBindingDigest: members[0]!.bindingDigest,
      expectedRevision: card.revision,
    }),
  ]);
  await expect.element(screen.getByText("Price passed independently")).toBeVisible();
  await expect.element(screen.getByText("Tax failed independently")).not.toBeInTheDocument();
  executing = { ...executing, acceptanceMethodSelections: selections };
  await screen.rerender(
    <WorkflowBoardCliComponentAssuranceSetPanel
      card={executing}
      environmentId={ENV_ID}
      onActionError={vi.fn()}
    />,
  );
  await tax.click();
  expect(state.calls).toContainEqual([
    "run native component assurance",
    expect.objectContaining({
      source: source[1],
      expectedBindingDigest: members[1]!.bindingDigest,
    }),
  ]);
  await expect.element(screen.getByText("Tax failed independently")).toBeVisible();
  await expect.element(screen.getByText("Price passed independently")).toBeVisible();
  executing = {
    ...executing,
    acceptanceMethodSelections: [
      { ...selections[0]!, selectionId: "later-price-selection" },
      selections[1]!,
    ],
  };
  await screen.rerender(
    <WorkflowBoardCliComponentAssuranceSetPanel
      card={executing}
      environmentId={ENV_ID}
      onActionError={vi.fn()}
    />,
  );
  await expect
    .element(
      screen.getByText(
        "Historical validator receipt. The current binding or method selection differs.",
      ),
    )
    .toBeVisible();
}

async function proveIntegrationRefControls(
  screen: Awaited<ReturnType<typeof render>>,
  snapshot: ProductReleaseSnapshot,
) {
  const candidate = snapshot.currentCandidate;
  if (!candidate) throw new Error("Expected native release candidate");
  const subject = {
    authority: {
      releaseRevision: snapshot.revision,
      candidateId: candidate.candidateId,
      candidateDigest: candidate.digest,
      baselineId: candidate.baselineId,
      baselineDigest: candidate.baselineDigest,
      evidenceDigest: `sha256:${"e".repeat(64)}`,
    },
    gitRunnerDigest: `sha256:${"5".repeat(64)}`,
    repositoryDigest: `sha256:${"1".repeat(64)}`,
    checkoutDigest: `sha256:${"2".repeat(64)}`,
    sourceDigest: `sha256:${"3".repeat(64)}`,
    targetRef: "refs/legioncode/integration/project",
    expectedOldCommit: null,
    desiredCommit: candidate.content.sourceIdentity.slice("commit:".length),
  };
  state.integrationRef = { subject, canAdvance: true, currentClaim: null, latestReceipt: null };
  state.integrationRefResult = {
    claimId: "advance-claim",
    receiptDigest: `sha256:${"4".repeat(64)}`,
    subject,
    phase: "inDoubt",
    observedCommit: null,
    note: "Inspect the existing native claim.",
    claimedAt: IsoDateTime.make("2026-11-29T00:00:00Z"),
    settledAt: null,
  };
  state.projectProductWorkflowVersion = 52;
  state.releaseSnapshot = {
    ...snapshot,
    currentCandidate: { ...candidate, preDeliveryReady: true, deliveryConstraintsReady: true },
  };
  state.canOperate = false;
  await screen.rerender(<WorkflowBoardPage />);
  expect(state.requestedQueryKinds.has("integrationRef")).toBe(false);
  await screen.getByRole("button", { name: "Inspect integration ref" }).click();
  await expect.element(screen.getByText(subject.targetRef, { exact: true })).toBeVisible();
  const advance = screen.getByRole("button", { name: "Advance integration ref", exact: true });
  await expect.element(advance).toBeDisabled();
  state.canOperate = true;
  state.integrationRef = {
    ...state.integrationRef!,
    canAdvance: false,
    targetState: "diverged",
    subject: { ...subject, expectedOldCommit: "d".repeat(40) },
  };
  await screen.rerender(<WorkflowBoardPage />);
  await expect
    .element(
      screen.getByText(
        "The integration ref has diverged. Create a merge containing both the current ref and the existing accepted commits, then independently approve and verify the combined candidate. Preserve accepted commit identities.",
        { exact: true },
      ),
    )
    .toBeVisible();
  await expect.element(screen.getByText("d".repeat(40), { exact: true })).toBeVisible();
  await expect.element(advance).toBeDisabled();
  state.integrationRef = {
    ...state.integrationRef!,
    canAdvance: true,
    targetState: "canAdvance",
    subject: {
      ...subject,
      authority: { ...subject.authority, releaseRevision: snapshot.revision - 1 },
    },
  };
  await screen.rerender(<WorkflowBoardPage />);
  await expect.element(advance).toBeDisabled();
  state.integrationRef = { ...state.integrationRef!, subject };
  await screen.rerender(<WorkflowBoardPage />);
  await advance.click();
  expect(state.calls.filter(([name]) => name === "workflow board advance integration ref")).toEqual(
    [
      [
        "workflow board advance integration ref",
        { projectId: PROJECT_ID, commandId: expect.any(String), subject },
      ],
    ],
  );
  await expect
    .element(
      screen.getByText(
        "Integration ref outcome requires reconciliation. Preserve this claim and confirm the ref state before another attempt.",
        { exact: true },
      ),
    )
    .toBeVisible();
  await expect.element(advance).toBeDisabled();
  await screen.getByRole("button", { name: "Inspect integration ref" }).click();
  await expect.element(advance).toBeDisabled();
  expect(
    state.calls.filter(([name]) => name === "workflow board advance integration ref"),
  ).toHaveLength(1);
  state.integrationRef = {
    ...state.integrationRef!,
    canAdvance: false,
    targetState: "current",
    latestReceipt: {
      ...state.integrationRefResult!,
      phase: "advanced",
      observedCommit: subject.desiredCommit,
    },
  };
  state.integrationRefUpdatedAt = 2;
  await screen.rerender(<WorkflowBoardPage />);
  await expect.element(screen.getByText("Integration ref advanced", { exact: true })).toBeVisible();
  await proveIntegrationRecoveryControls(screen, snapshot);
}

async function proveIntegrationRecoveryControls(
  screen: Awaited<ReturnType<typeof render>>,
  snapshot: ProductReleaseSnapshot,
) {
  const original = state.integrationRefResult;
  if (!original) throw new Error("Expected earlier native integration claim");
  const claim = {
    ...original,
    claimId: "prior-candidate-claim",
    receiptDigest: `sha256:${"6".repeat(64)}`,
    subject: {
      ...original.subject,
      authority: { ...original.subject.authority, candidateId: "earlier-candidate" },
    },
  };
  state.projectProductWorkflowVersion = 53;
  state.releaseSnapshot = { ...snapshot, currentCandidate: null };
  state.integrationRefRecovery = { unresolved: [claim], truncated: true, recentlyReconciled: [] };
  state.integrationRefSettlement = {
    receipt: claim,
    observation: "different",
    observedCommit: "d".repeat(40),
  };
  state.canOperate = false;
  await screen.rerender(<WorkflowBoardPage />);
  await expect
    .element(screen.getByRole("button", { name: "Inspect unresolved integration claims" }))
    .toBeEnabled();
  expect(state.requestedQueryKinds.has("integrationRefRecovery")).toBe(false);
  await screen.getByRole("button", { name: "Inspect unresolved integration claims" }).click();
  await expect
    .element(
      screen.getByText("More integration claims exist than this view can show.", { exact: true }),
    )
    .toBeVisible();
  await expect.element(screen.getByText(/earlier-candidate ·/)).toBeVisible();
  const reconcile = screen.getByRole("button", { name: "Reconcile claim prior-candidate-claim" });
  await expect.element(reconcile).toBeDisabled();
  state.canOperate = true;
  await screen.rerender(<WorkflowBoardPage />);
  await reconcile.click();
  expect(
    state.calls.filter(([name]) => name === "workflow board reconcile integration ref"),
  ).toEqual([
    [
      "workflow board reconcile integration ref",
      { projectId: PROJECT_ID, claimId: claim.claimId, expectedReceiptDigest: claim.receiptDigest },
    ],
  ]);
  await expect
    .element(
      screen.getByText(
        "The observed ref differs from the original desired commit. Review this dispute; reconciliation does not advance the ref.",
        { exact: true },
      ),
    )
    .toBeVisible();
  expect(
    state.calls.filter(([name]) => name === "workflow board advance integration ref"),
  ).toHaveLength(1);
  state.integrationRefRecovery = {
    unresolved: [],
    truncated: false,
    recentlyReconciled: [
      {
        ...claim,
        phase: "advanced",
        observedCommit: claim.subject.desiredCommit,
        settledAt: IsoDateTime.make("2026-11-29T00:00:01Z"),
      },
    ],
  };
  await screen.rerender(<WorkflowBoardPage />);
  await expect
    .element(screen.getByText("Recently reconciled integration claims", { exact: true }))
    .toBeVisible();
  await expect.element(screen.getByText("Advanced", { exact: true })).toBeVisible();
  await expect.element(reconcile).not.toBeInTheDocument();
  await expect
    .element(screen.getByText(claim.subject.desiredCommit, { exact: true }).first())
    .toBeVisible();
  await expect.element(screen.getByText("Observed commit", { exact: true })).toBeVisible();
  await expect
    .element(screen.getByText(claim.subject.desiredCommit, { exact: true }).nth(1))
    .toBeVisible();
  const archived = {
    sourceProjectId: "original-project",
    claimId: "restored-original-claim",
    receiptDigest: `sha256:${"7".repeat(64)}`,
    subject: {
      ...claim.subject,
      authority: { ...claim.subject.authority, candidateId: "restored-candidate" },
    },
    phase: "inDoubt",
    observedCommit: null,
    claimedAt: claim.claimedAt,
    settledAt: null,
    noteDigest: `sha256:${"8".repeat(64)}`,
  } as const;
  const reconciliation = {
    sourceProjectId: archived.sourceProjectId,
    claimId: archived.claimId,
    reconciliationDigest: `sha256:${"9".repeat(64)}`,
    priorReceiptDigest: archived.receiptDigest,
    receiptDigest: `sha256:${"a".repeat(64)}`,
    priorPhase: archived.phase,
    observedCommit: archived.subject.desiredCommit,
    observedBy: "original-observer",
    observedAt: IsoDateTime.make("2026-11-29T00:00:02Z"),
    noteDigest: `sha256:${"b".repeat(64)}`,
  };
  state.integrationRefRecovery = {
    ...state.integrationRefRecovery!,
    integrationRefHistory: {
      schemaVersion: "legioncode-integration-ref-history/v1",
      historicalOnly: true,
      observationBoundary: "original-environment-native-ref-observation",
      restoredAuthority: "none",
      omitted: ["noteText"],
      receipts: [archived],
      reconciliations: [reconciliation],
      digest: `sha256:${"c".repeat(64)}`,
    },
  };
  await screen.rerender(<WorkflowBoardPage />);
  const history = screen.getByRole("group", { name: "Restored integration ref history" });
  await expect
    .element(history.getByText("original-project", { exact: true }).first())
    .not.toBeVisible();
  const calls = state.calls.length;
  await screen.getByText("Restored integration ref history", { exact: true }).click();
  await expect
    .element(history.getByText("Read-only records from the original environment.", { exact: true }))
    .toBeVisible();
  await expect
    .element(history.getByText("original-project", { exact: true }).first())
    .toBeVisible();
  await expect
    .element(history.getByText(archived.receiptDigest, { exact: true }).first())
    .toBeVisible();
  await expect
    .element(history.getByText(reconciliation.reconciliationDigest, { exact: true }))
    .toBeVisible();
  await expect.element(history.getByText("original-observer", { exact: true })).toBeVisible();
  await history.getByText("Integration authority identities", { exact: true }).click();
  await expect
    .element(history.getByText(archived.subject.sourceDigest, { exact: true }))
    .toBeVisible();
  await expect
    .element(history.getByText(archived.subject.gitRunnerDigest, { exact: true }))
    .toBeVisible();
  await expect.element(history.getByRole("button")).not.toBeInTheDocument();
  await expect.element(history.getByText(claim.note!, { exact: true })).not.toBeInTheDocument();
  expect(state.calls).toHaveLength(calls);
}

async function proveObjectiveOwningCardNavigation(screen: Awaited<ReturnType<typeof render>>) {
  const objective = state.executionObjective;
  if (!objective) throw new Error("Expected frozen execution objective");
  const absent = WorkflowCardId.make("history-only-card");
  state.executionObjective = {
    ...objective,
    status: "blocked",
    blocker: "The authorized task contract changed. Inspect its owning card before continuing.",
    tasks: [
      {
        cardId: CARD_1,
        taskId: "TSK-live",
        contractDigest: "sha256:authorized-task-contract",
        approvalId: "frozen-plan-before-interruption",
      },
      {
        cardId: CARD_2,
        taskId: "TSK-foreign",
        contractDigest: "sha256:foreign-task",
        approvalId: "historical-plan",
      },
      {
        cardId: absent,
        taskId: "TSK-history",
        contractDigest: "sha256:history-task",
        approvalId: "historical-plan",
      },
    ],
  };
  state.snapshot = {
    ...state.snapshot!,
    cards: [
      makeSummary({
        cardId: CARD_1,
        title: "Membership permissions",
        stage: "execute",
        planApprovalStatus: "stale",
      }),
      makeSummary({
        cardId: CARD_2,
        title: "Other project card",
        projectId: PROJECT_2_ID,
        stage: "execute",
      }),
    ],
  };
  state.canOperate = false;
  await screen.rerender(<WorkflowBoardPage />);
  await screen.getByText("Authorized tasks", { exact: true }).click();
  await expect
    .element(screen.getByText("sha256:authorized-task-contract", { exact: true }))
    .toBeVisible();
  await expect
    .element(screen.getByText("frozen-plan-before-interruption", { exact: true }))
    .toBeVisible();
  const open = screen.getByRole("button", { name: "Open task TSK-live in Membership permissions" });
  await expect.element(open).toBeEnabled();
  await expect
    .element(screen.getByRole("button", { name: "Open task TSK-foreign in Other project card" }))
    .not.toBeInTheDocument();
  await expect
    .element(
      screen
        .getByText("The owning card is unavailable in the selected board.", { exact: true })
        .first(),
    )
    .toBeVisible();
  state.executionObjective = { ...state.executionObjective!, environmentId: ENV_2_ID };
  await screen.rerender(<WorkflowBoardPage />);
  await expect.element(open).not.toBeInTheDocument();
  state.executionObjective = { ...state.executionObjective!, environmentId: ENV_ID };
  await screen.rerender(<WorkflowBoardPage />);
  const mutations = state.calls.length;
  await open.click();
  expect(state.navigations.at(-1)).toMatchObject({
    search: { env: ENV_ID, projectId: PROJECT_ID, card: CARD_1, stage: "execute" },
  });
  expect(state.calls).toHaveLength(mutations);
}

/** A worker lays the canvas out before it draws, which can outlast `vi.waitFor`'s one second. */
async function expectLayeredCanvas(): Promise<void> {
  await expect
    .element(browserPage.elementLocator(document.body))
    .toSatisfy(
      (body: Element) => body.querySelector('[data-stage-arrangement="layered"]') !== null,
    );
}

async function proveNativeReviewRemediation(
  screen: Awaited<ReturnType<typeof render>>,
  original: WorkflowCardDetail,
) {
  state.projectProductWorkflowVersion = 54;
  const argv = ["node", "-e", "process.exit(0)"] as const;
  state.cardDetail = {
    ...original,
    revision: PositiveInt.make(11),
    fileContractReports: [],
    plan: {
      ...original.plan!,
      tasks: original.plan!.tasks.map((task) =>
        task.taskId === "TSK-01" ? { ...task, verificationCommands: [argv] } : task,
      ),
      checks: [{ ...original.plan!.checks![0]!, ownerTaskId: "TSK-01", argv }],
    },
    reviewReport: {
      ...original.reviewReport!,
      reviewId: "review-B",
      stageRunId: WorkflowBoardStageRunId.make("review-run-B"),
      threadId: ThreadId.make("independent-review-B"),
      verdict: "pass",
      findings: [],
    },
    checkReceipts: [
      {
        ...original.checkReceipts![0]!,
        id: "receipt-current",
        ownerTaskId: "TSK-01",
        argv,
        productSnapshotDigest: "sha256:snap-new",
        specDigest: original.spec.specDigest,
        planDigest: original.plan!.planDigest,
      },
      { ...original.checkReceipts![0]!, id: "receipt-stale" },
    ],
  };
  state.reviewRemediation = {
    cardRevision: PositiveInt.make(11),
    subjectDigest: "sha256:remediation-current",
    obligations: [
      {
        findingId: "fnd-1",
        originReviewId: "review-A",
        originFindingDigest: "sha256:original-finding",
        summary: "Earlier empty input defect",
        severity: "major",
        status: "pending",
        reason: null,
        qualification: null,
      },
    ],
  };
  await screen.rerender(<WorkflowBoardPage />);
  const panel = screen.getByRole("region", { name: "Native Review remediation" });
  await expect.element(panel.getByText("Earlier empty input defect")).toBeVisible();
  await expect.element(panel.getByText("Finding remediation remains pending")).toBeVisible();
  await panel.getByText("Original finding identities").click();
  await expect.element(panel.getByText("review-A", { exact: true })).toBeVisible();
  await expect.element(panel.getByText("sha256:original-finding", { exact: true })).toBeVisible();
  await panel.getByText("Record explicit remediation", { exact: true }).click();
  const save = panel.getByRole("button", { name: "Record remediation qualification" });
  await expect.element(save).toBeDisabled();
  await panel.getByRole("combobox", { name: "Disposition for fnd-1" }).click();
  await browserPage.getByRole("option", { name: "Fixed with evidence" }).click();
  await panel.getByLabelText("Scope for fnd-1").fill("Current empty input behavior");
  await panel.getByLabelText("Reason for fnd-1").fill("Corrected and independently verified");
  await expect.element(save).toBeDisabled();
  await panel.getByRole("combobox", { name: "Passing Review for fnd-1" }).click();
  await browserPage.getByRole("option", { name: "review-B", exact: true }).click();
  await expect.element(save).toBeDisabled();
  await expect.element(panel.getByText("receipt-stale", { exact: false })).not.toBeInTheDocument();
  await panel.getByRole("checkbox", { name: "CHK-01 · receipt-current" }).click();
  await save.click();
  await vi.waitFor(() =>
    expect(
      state.calls.find(([label]) => label === "workflow board qualify review finding")?.[1],
    ).toMatchObject({
      projectId: PROJECT_ID,
      cardId: CARD_1,
      expectedRevision: 11,
      expectedSubjectDigest: "sha256:remediation-current",
      findingId: "fnd-1",
      disposition: "fixed",
      scope: "Current empty input behavior",
      reason: "Corrected and independently verified",
      verificationReviewId: "review-B",
      checkReceiptIds: ["receipt-current"],
      owner: null,
      commandId: expect.any(String),
    }),
  );
  await panel.getByRole("combobox", { name: "Disposition for fnd-1" }).click();
  await browserPage.getByRole("option", { name: "Defer (remains blocking)" }).click();
  await expect.element(save).toBeDisabled();
  await panel.getByLabelText("Owner for fnd-1").fill("Release owner");
  await expect
    .element(panel.getByText("Deferral records an owner and scope; the finding remains blocking."))
    .toBeVisible();
  await save.click();
  await vi.waitFor(() =>
    expect(
      state.calls
        .filter(([label]) => label === "workflow board qualify review finding")
        .at(-1)?.[1],
    ).toMatchObject({
      disposition: "defer",
      owner: "Release owner",
      verificationReviewId: null,
      checkReceiptIds: [],
    }),
  );
  state.cardDetail = { ...state.cardDetail!, revision: PositiveInt.make(12) };
  await screen.rerender(<WorkflowBoardPage />);
  await expect.element(save).toBeDisabled();
  await expect
    .element(
      panel.getByText(
        "Finding context changed. Refresh the current card and remediation before deciding.",
      ),
    )
    .toBeVisible();
}

function setup(overrides: Partial<typeof state> = {}) {
  // The spatial board saves its viewport and tile layout here.
  localStorage.clear();
  state.search = {};
  state.connected = true;
  state.multiCheckout = false;
  state.workflowsEnabled = true;
  state.projectWorkflowBoard = true;
  state.tileAssistant = false;
  state.projectProductWorkflowVersion = undefined;
  state.remoteProductWorkflowVersion = undefined;
  state.platformOs = "windows";
  state.canRead = true;
  state.canOperate = true;
  state.snapshot = {
    projectId: PROJECT_ID,
    revision: NonNegativeInt.make(1),
    cards: [],
    generatedAt: IsoDateTime.make("2026-11-24T00:01:00.000Z"),
  };
  state.cardDetail = null;
  state.artifact = null;
  state.cardDiff = null;
  state.productTargetSnapshot = null;
  state.outputPreview = null;
  state.titleReconciliationPreview = null;
  state.outputHistory = null;
  state.outputRunReceipt = null;
  state.designSnapshot = null;
  state.designCommandError = null;
  state.designQueryError = null;
  state.productQueryError = null;
  state.designSourceInspection = null;
  state.designSourceRequests = [];
  state.releaseSnapshot = null;
  state.runReleaseNativeCheckHandler = null;
  state.requirementTracePage = null;
  state.decisionDelegations = null;
  state.decisionGraphRecord = null;
  state.executionObjective = null;
  state.applyExecutionObjectiveHandler = null;
  state.applyReleaseCommandHandler = null;
  state.applyDesignCommandHandler = null;
  state.productIntentExportBundle = null;
  state.decisionsResult = null;
  state.decisionsRequests = [];
  state.decisionsError = null;
  state.applyProductCommandHandler = null;
  state.vcsStatus = null;
  state.approveDeliveryError = null;
  state.previewCliImportResult = null;
  state.cliDecisionAdoption = null;
  state.reviewRemediation = null;
  state.componentAssuranceRunReceipts = {};
  state.componentAssuranceSetPreview = null;
  state.componentAssuranceSet = null;
  state.componentAssurance = null;
  state.integrationRef = null;
  state.integrationRefUpdatedAt = 1;
  state.integrationRefRecovery = null;
  state.integrationRefSettlement = null;
  state.integrationRefResult = null;
  state.previewCliImportError = null;
  state.previewCliImportHandler = null;
  state.applyCliImportResult = null;
  state.applyCliImportError = null;
  state.applyCliImportHandler = null;
  state.proposeAmendmentHandler = null;
  state.providers = [DEV_REPLAY_PROVIDER];
  state.threadShellPresent = true;
  state.requestedQueryKinds = new Set<string>();
  state.calls = [];
  state.navigations = [];
  Object.assign(state, overrides);
}

vi.mock("@tanstack/react-router", async (original) => {
  const actual = await original<typeof import("@tanstack/react-router")>();
  return {
    ...actual,
    useParams: () => ({ projectKey: "repo:t3code" }),
    useSearch: () => state.search,
    useNavigate: () => (opts: unknown) => {
      state.navigations.push(opts);
      const nextSearch = (opts as { readonly search?: WorkflowBoardSearch }).search;
      if (nextSearch !== undefined) {
        state.search = nextSearch;
      }
      return Promise.resolve();
    },
    Link: ({
      to,
      children,
      className,
    }: {
      readonly to: string;
      readonly children?: React.ReactNode;
      readonly className?: string;
    }) => (
      <a href={to} className={className}>
        {children}
      </a>
    ),
  };
});

vi.mock("@legioncode/client-runtime/state/tileAssistant", () => ({
  createTileAssistantEnvironmentAtoms: () => ({
    propose: {
      label: "tile-propose",
      permissionAtom: () => (state.canOperate ? canOperateAtom : cannotOperateAtom),
    },
    validate: { label: "tile-validate" },
    cancel: { label: "tile-cancel" },
  }),
}));
vi.mock("../../state/workflowBoard", () => {
  const readPerm = () => (state.canRead ? canReadAtom : cannotReadAtom);
  const operatePerm = () => (state.canOperate ? canOperateAtom : cannotOperateAtom);
  return {
    workflowBoard: {
      readPermissionAtom: readPerm,
      boardSnapshot: () => ({ kind: "snapshot" }),
      productTarget: () => ({ kind: "productTarget" }),
      design: () => ({ kind: "design" }),
      inspectDesignSources: (request: unknown) => {
        state.designSourceRequests.push(request);
        return { kind: "designSourceInspection" };
      },
      designSourceReadPermissionAtom: readPerm,
      release: () => ({ kind: "release" }),
      releaseReadPermissionAtom: readPerm,
      requirementTracePage: () => ({ kind: "requirementTracePage" }),
      decisionDelegations: () => ({ kind: "decisionDelegations" }),
      decisionGraph: () => ({ kind: "decisionGraph" }),
      decisionGraphPermissionAtom: readPerm,
      setDecisionGraph: { permissionAtom: operatePerm },
      decisionDelegationsPermissionAtom: operatePerm,
      manageDecisionDelegation: { permissionAtom: operatePerm },
      recordDecisionFollowup: { permissionAtom: operatePerm },
      executionObjective: () => ({ kind: "objective" }),
      listDecisions: (request: unknown) => {
        state.decisionsRequests.push(request);
        return { kind: "decisions" };
      },
      productTargetReadPermissionAtom: readPerm,
      cardDetail: () => ({ kind: "cardDetail" }),
      artifact: () => ({ kind: "artifact" }),
      cardDiff: () => ({ kind: "cardDiff" }),
      invalidateCard: vi.fn(),
      previewCliImport: { permissionAtom: operatePerm },
      applyCliImport: { permissionAtom: operatePerm },
      adoptAssessedCliDraft: { permissionAtom: operatePerm },
      completeCliMethodCatalog: { permissionAtom: operatePerm },
      reviewRemediationReadPermissionAtom: readPerm,
      reviewRemediation: () => ({ kind: "reviewRemediation" }),
      qualifyReviewFinding: { permissionAtom: operatePerm },
      integrationRefReadPermissionAtom: readPerm,
      integrationRefRecovery: () => ({ kind: "integrationRefRecovery" }),
      integrationRefReconcile: { permissionAtom: operatePerm },
      previewIntegrationRef: () => ({ kind: "integrationRef" }),
      advanceIntegrationRef: { permissionAtom: operatePerm },
      cliComponentAssuranceSetReadPermissionAtom: readPerm,
      cliComponentAssuranceSet: () => ({ kind: "componentAssuranceSet" }),
      previewCliComponentAssuranceSet: () => ({ kind: "componentAssuranceSetPreview" }),
      bindCliComponentAssuranceSet: { permissionAtom: operatePerm },
      cliComponentAssuranceReadPermissionAtom: readPerm,
      cliComponentAssurance: () => ({ kind: "componentAssurance" }),
      bindCliComponentAssurance: { permissionAtom: operatePerm },
      runCliComponentAssurance: { permissionAtom: operatePerm },
      previewCliVerificationOutput: () => ({ kind: "outputPreview" }),
      cliVerificationOutputHistory: () => ({ kind: "outputHistory" }),
      runCliVerificationOutput: { permissionAtom: operatePerm },
      previewCliTitleReconciliation: () => ({ kind: "titleReconciliationPreview" }),
      cliTitleReconciliationHistory: () => ({ kind: "titleReconciliationHistory" }),
      acceptCliTitleReconciliation: { permissionAtom: operatePerm },
      cliDecisionAdoptionReadPermissionAtom: readPerm,
      cliDecisionAdoption: () => ({ kind: "cliDecisionAdoption" }),
      adoptCliDecisionGraph: { permissionAtom: operatePerm },
      selectCliComparisonOption: { permissionAtom: operatePerm },
      confirmCliSpecMapping: { permissionAtom: operatePerm },
      confirmCliPlanMapping: { permissionAtom: operatePerm },
      createCard: { permissionAtom: operatePerm },
      applyProductCommand: { permissionAtom: operatePerm },
      applyDesignCommand: { permissionAtom: operatePerm },
      applyReleaseCommand: { permissionAtom: operatePerm },
      runReleaseNativeCheck: { permissionAtom: operatePerm },
      applyExecutionObjectiveCommand: { permissionAtom: operatePerm },
      exportProductIntent: {
        permissionAtom: readPerm,
        label: "workflow board product intent export",
      },
      updateSpec: { permissionAtom: operatePerm },
      approveSpec: { permissionAtom: operatePerm },
      exploreStep: { permissionAtom: operatePerm },
      challengeStep: { permissionAtom: operatePerm },
      updatePlan: { permissionAtom: operatePerm },
      approvePlan: { permissionAtom: operatePerm },
      selectAcceptanceMethod: { permissionAtom: operatePerm },
      returnForRevision: { permissionAtom: operatePerm },
      startStage: { permissionAtom: operatePerm },
      pauseCard: { permissionAtom: operatePerm },
      resumeCard: { permissionAtom: operatePerm },
      retryStep: { permissionAtom: operatePerm },
      proposeAmendment: { permissionAtom: operatePerm },
      resolveFinding: { permissionAtom: operatePerm },
      recordManualAcceptance: { permissionAtom: operatePerm },
      approveDelivery: { permissionAtom: operatePerm },
    },
  };
});

vi.mock(import("../../state/query"), async (original) => ({
  ...(await original()),
  useEnvironmentQuery: ((request: { readonly kind?: string } | null) => {
    if (request === null) {
      return {
        data: null,
        dataUpdatedAt: 0,
        error: null,
        failure: null,
        isPending: false,
        isSuccess: false,
        refresh: vi.fn(),
      };
    }
    if (request.kind !== undefined) {
      state.requestedQueryKinds.add(request.kind);
    }
    if (request.kind === "outputPreview" || request.kind === "outputHistory") {
      const data = request.kind === "outputPreview" ? state.outputPreview : state.outputHistory;
      return {
        data,
        dataUpdatedAt: 1,
        error: null,
        failure: null,
        isPending: false,
        isSuccess: data !== null,
        refresh: vi.fn(),
      };
    }
    if (
      request.kind === "titleReconciliationPreview" ||
      request.kind === "titleReconciliationHistory"
    ) {
      const data =
        request.kind === "titleReconciliationPreview"
          ? state.titleReconciliationPreview
          : { receipts: [], truncated: false };
      return {
        data,
        dataUpdatedAt: 1,
        error: null,
        failure: null,
        isPending: false,
        isSuccess: data !== null,
        refresh: vi.fn(),
      };
    }
    if (request.kind === "reviewRemediation")
      return {
        data: state.reviewRemediation,
        dataUpdatedAt: 1,
        error: null,
        failure: null,
        isPending: false,
        isSuccess: state.reviewRemediation !== null,
        refresh: vi.fn(),
      };
    if (request.kind === "integrationRefRecovery")
      return {
        data: state.integrationRefRecovery,
        error: null,
        failure: null,
        isPending: false,
        isSuccess: state.integrationRefRecovery !== null,
        dataUpdatedAt: 1,
        refresh: vi.fn(),
      };
    if (request.kind === "integrationRef")
      return {
        data: state.integrationRef,
        error: null,
        failure: null,
        isPending: false,
        isSuccess: state.integrationRef !== null,
        dataUpdatedAt: state.integrationRefUpdatedAt,
        refresh: vi.fn(),
      };
    if (
      request.kind === "componentAssuranceSet" ||
      request.kind === "componentAssuranceSetPreview"
    ) {
      const data =
        request.kind === "componentAssuranceSet"
          ? state.componentAssuranceSet
          : state.componentAssuranceSetPreview;
      return {
        data,
        dataUpdatedAt: 1,
        error: null,
        failure: null,
        isPending: false,
        isSuccess: data !== null,
        refresh: vi.fn(),
      };
    }
    if (request.kind === "componentAssurance") {
      return {
        data: state.componentAssurance,
        error: null,
        failure: null,
        isPending: false,
        isSuccess: state.componentAssurance !== null,
        dataUpdatedAt: 1,
        refresh: vi.fn(),
      };
    }
    if (request.kind === "cliDecisionAdoption") {
      return {
        data: state.cliDecisionAdoption,
        error: null,
        failure: null,
        isPending: false,
        isSuccess: state.cliDecisionAdoption !== null,
        dataUpdatedAt: 1,
        refresh: vi.fn(),
      };
    }
    if (request.kind === "designSourceInspection") {
      return {
        data: state.designSourceInspection,
        dataUpdatedAt: 1,
        error: null,
        failure: null,
        isPending: false,
        isSuccess: state.designSourceInspection !== null,
        refresh: vi.fn(),
      };
    }
    if (request.kind === "requirementTracePage" || request.kind === "decisionDelegations") {
      const data =
        request.kind === "requirementTracePage"
          ? state.requirementTracePage
          : state.decisionDelegations;
      return {
        data,
        dataUpdatedAt: 1,
        error: null,
        failure: null,
        isPending: false,
        isSuccess: data !== null,
        refresh: vi.fn(),
      };
    }
    if (request.kind === "decisionGraph") {
      return {
        data: state.decisionGraphRecord,
        dataUpdatedAt: 1,
        error: null,
        failure: null,
        isPending: false,
        isSuccess: true,
        refresh: vi.fn(),
      };
    }
    const data =
      request.kind === "snapshot"
        ? state.snapshot
        : request.kind === "cardDetail"
          ? state.cardDetail
          : request.kind === "artifact"
            ? state.artifact
            : request.kind === "cardDiff"
              ? state.cardDiff
              : request.kind === "productTarget"
                ? state.productTargetSnapshot
                : request.kind === "decisions"
                  ? state.decisionsResult
                  : request.kind === "design"
                    ? state.designSnapshot
                    : request.kind === "release"
                      ? state.releaseSnapshot
                      : request.kind === "objective"
                        ? state.executionObjective
                        : request.kind === "vcsStatus"
                          ? state.vcsStatus
                          : null;
    return {
      data,
      dataUpdatedAt: 1,
      error:
        request.kind === "decisions"
          ? state.decisionsError
          : request.kind === "design"
            ? state.designQueryError
            : request.kind === "productTarget"
              ? state.productQueryError
              : null,
      failure: null,
      isPending: false,
      isSuccess: data !== null || request.kind === "objective",
      refresh: vi.fn(),
    };
  }) as never,
}));

vi.mock(import("../../state/use-atom-command"), async (original) => ({
  ...(await original()),
  useAtomCommand: ((_command: unknown, options: { readonly label: string }) =>
    useStableCallback((payload: { readonly input: unknown }) => {
      const label =
        options.label ??
        (typeof _command === "object" &&
        _command !== null &&
        "label" in _command &&
        typeof _command.label === "string"
          ? _command.label
          : undefined);
      state.calls.push([label, payload.input]);
      if (label === "tile-propose") {
        const { messages } = payload.input as { messages: string[] };
        return Promise.resolve({
          _tag: "Success",
          value: {
            summary: "Connect remote behavior",
            revision: "base",
            limitations: [],
            nodeCount: 4,
            edgeCount: 2,
            isolatedCount: 1,
            operations:
              messages[0] === "Add feature"
                ? [
                    {
                      op: "create",
                      target: { kind: "feature", id: "counter" },
                      fields: { title: "Daily counter", brief: "Count daily views" },
                      reason: "Track usage.",
                    },
                  ]
                : [
                    {
                      op: "edit",
                      target: { kind: "criterion", cardId: CARD_1, id: "AC-1" },
                      fields: {
                        text:
                          messages.length > 1 ? "Board renders remotely" : "Board renders locally",
                      },
                      reason: "Cover the selected environment.",
                    },
                  ],
          },
        });
      }
      if (label === "tile-validate")
        return Promise.resolve({ _tag: "Success", value: { cards: [state.cardDetail] } });
      if (label === "workflow board accept CLI title reconciliation") {
        const input = payload.input as {
          commandId: string;
          subject: WorkflowBoardCliTitleReconciliation;
        };
        return Promise.resolve({
          _tag: "Success",
          value: { ...input, revision: input.subject.expectedRevision + 1 },
        });
      }
      if (label === "workflow board observe verification output")
        return Promise.resolve(
          state.outputRunReceipt
            ? { _tag: "Success", value: state.outputRunReceipt }
            : { _tag: "Failure", cause: Cause.fail(new Error("Unconfirmed output request")) },
        );
      if (label === "workflow board qualify review finding")
        return Promise.resolve({
          _tag: "Success",
          value: {
            qualificationId: "qualification-1",
            qualificationDigest: "sha256:qualification-1",
            snapshot: state.reviewRemediation,
          },
        });
      if (label === "workflow board reconcile integration ref")
        return Promise.resolve({ _tag: "Success", value: state.integrationRefSettlement });
      if (label === "workflow board advance integration ref")
        return Promise.resolve({ _tag: "Success", value: state.integrationRefResult });
      if (label === "bind source component assurance set")
        return Promise.resolve({ _tag: "Success", value: state.componentAssuranceSetPreview });
      if (label === "run native component assurance")
        return Promise.resolve({
          _tag: "Success",
          value:
            state.componentAssuranceRunReceipts[
              (payload.input as { source: WorkflowBoardComponentAssuranceSelection }).source
                .methodId
            ] ?? state.componentAssurance?.latestReceipt,
        });
      if (label === "workflow board set decision graph") {
        const input = payload.input as WorkflowBoardSetDecisionGraphInput;
        state.decisionGraphRecord = {
          graph: input.graph,
          digest: "sha256:graph",
          recordedBy: "Owner",
          recordedBySession: "human-session",
          recordedAt: "2026-11-27T16:00:00Z",
          cardRevision: PositiveInt.make(input.expectedRevision + 1),
        };
        return Promise.resolve({ _tag: "Success", value: state.decisionGraphRecord });
      }
      if (label === "workflow board select acceptance method" && state.cardDetail) {
        const input = payload.input as SelectAcceptanceMethodInput;
        const revision = PositiveInt.make(state.cardDetail.revision + 1);
        const selection = {
          selectionId: "selection-1",
          criterionId: input.criterionId,
          methodId: input.methodId,
          catalogDigest: input.catalogDigest,
          methodDigest: input.methodDigest,
          planApprovalId: input.expectedPlanApprovalId,
          cardRevision: revision,
          selectedBy: "Owner",
          selectedSession: "human-session",
          selectedAt: "2026-11-24T00:04:00.000Z",
        };
        state.cardDetail = {
          ...state.cardDetail,
          revision,
          acceptanceMethodSelections: [selection],
        };
        return Promise.resolve({ _tag: "Success", value: { card: state.cardDetail, selection } });
      }
      if (label === "record decision follow-up" && state.cardDetail?.exploration) {
        const input = payload.input as WorkflowBoardRecordDecisionFollowupInput;
        const current = state.cardDetail;
        const exploration = current.exploration;
        if (exploration) {
          const revision = PositiveInt.make(current.revision + 1);
          const decisions = exploration.decisions.map((decision) => {
            if (decision.id !== input.decisionId) return decision;
            const { followup: _previous, ...rest } = decision;
            return input.followup
              ? {
                  ...rest,
                  followup: {
                    content: input.followup,
                    cardRevision: NonNegativeInt.make(revision),
                    recordedBy: "Owner",
                    recordedBySession: "human-session",
                    recordedAt: "2026-11-24T00:02:00.000Z",
                  },
                }
              : rest;
          });
          state.cardDetail = { ...current, revision, exploration: { ...exploration, decisions } };
          return Promise.resolve({ _tag: "Success", value: { card: state.cardDetail } });
        }
      }
      if (label === "workflow board product target command") {
        return (
          state.applyProductCommandHandler?.(payload.input) ??
          Promise.resolve({
            _tag: "Failure",
            cause: Cause.fail(new Error("No product target command fixture installed")),
          })
        );
      }
      if (label === "workflow board product intent export") {
        return Promise.resolve({ _tag: "Success", value: state.productIntentExportBundle });
      }
      if (label === "workflow board design command") {
        if (state.designCommandError)
          return Promise.resolve({
            _tag: "Failure",
            cause: Cause.fail(new Error(state.designCommandError)),
          });
        return Promise.resolve({
          _tag: "Success",
          value: state.applyDesignCommandHandler?.(payload.input as ProductDesignCommandInput),
        });
      }
      if (label === "workflow decision delegation" && state.decisionDelegations) {
        const input = payload.input as WorkflowDecisionDelegationAction;
        const current = state.decisionDelegations;
        const grantedAt = "2026-11-24T00:01:00.000Z";
        if (input.type === "grant") {
          const grant = {
            grantId: "grant-spec-1",
            grantVersion: NonNegativeInt.make(1),
            cardId: input.cardId,
            decisionId: input.decisionId,
            cardRevision: input.expectedRevision,
            frozenAnswer: input.expectedRecommendation,
            grantedBy: "Owner",
            grantorSessionId: "human-session",
            granteeSubject: "thread:spec-thread",
            granteeSessionId: input.granteeSessionId,
            stageRunId: input.stageRunId,
            threadId: "spec-thread",
            grantedAt,
            expiresAt: null,
            revokedAt: null,
            consumedAt: null,
          };
          state.decisionDelegations = { ...current, grants: [{ grant, status: "pending" }] };
          return Promise.resolve({ _tag: "Success", value: grant });
        }
        const revoked = current.grants.find((item) => item.grant.grantId === input.grantId)?.grant;
        if (revoked) {
          const grant = { ...revoked, revokedAt: grantedAt };
          state.decisionDelegations = { ...current, grants: [{ grant, status: "revoked" }] };
          return Promise.resolve({ _tag: "Success", value: grant });
        }
      }
      if (label === "workflow board release command") {
        return Promise.resolve({
          _tag: "Success",
          value: state.applyReleaseCommandHandler?.(payload.input as ProductReleaseCommandInput),
        });
      }
      if (label === "workflow board native release check") {
        return Promise.resolve({
          _tag: "Success",
          value: state.runReleaseNativeCheckHandler?.(payload.input as RunReleaseNativeCheckInput),
        });
      }
      if (label === "workflow board execution objective command") {
        return Promise.resolve({
          _tag: "Success",
          value: state.applyExecutionObjectiveHandler?.(
            payload.input as ExecutionObjectiveCommandInput,
          ),
        });
      }
      if (label === "workflow board preview cli import") {
        if (state.previewCliImportHandler !== null) {
          return state.previewCliImportHandler(
            payload.input as { readonly projectId: ProjectId; readonly cliDir?: string },
          );
        }
        if (state.previewCliImportError !== null) {
          return Promise.resolve({
            _tag: "Failure",
            cause: Cause.fail(state.previewCliImportError),
          });
        }
        return Promise.resolve({
          _tag: "Success",
          value:
            state.previewCliImportResult ??
            ({
              projectId: PROJECT_ID,
              sourcePath: WorkflowBoardArtifactKey.make(".legion-cli"),
              specId: "spec-t3-code",
              title: "T3 Code",
              stage: "execute",
              status: "blocked",
              existingCardId: null,
              alreadyImported: false,
              activeLocks: [],
              staleLocks: [],
              canApply: true,
              refusalReason: null,
              tasks: [],
              decisionIds: [],
              assumptionIds: [],
              acceptanceCriterionIds: [],
              historicalReceipts: [],
              unsupportedPolicies: [],
              missingLogNotes: [],
              warnings: [],
            } satisfies WorkflowBoardPreviewCliImportResult),
        });
      }
      if (label === "confirm CLI Spec mapping" || label === "confirm CLI Plan mapping") {
        return Promise.resolve({ _tag: "Success", value: {} });
      }
      if (label === "workflow board adopt CLI decision graph") {
        return Promise.resolve({
          _tag: "Success",
          value: { graphDigest: state.cliDecisionAdoption?.graphDigest },
        });
      }
      if (
        label === "workflow board apply cli import" ||
        label === "workflow board adopt assessed CLI draft"
      ) {
        if (state.applyCliImportHandler !== null) {
          return state.applyCliImportHandler(payload.input);
        }
        if (state.applyCliImportError !== null) {
          return Promise.resolve({
            _tag: "Failure",
            cause: Cause.fail(state.applyCliImportError),
          });
        }
        const fallbackCard = makeDetail({
          cardId: WorkflowCardId.make("cli-spec-t3-code"),
          stage: "execute",
        });
        return Promise.resolve({
          _tag: "Success",
          value:
            state.applyCliImportResult ??
            ({
              cardId: fallbackCard.cardId,
              projectId: PROJECT_ID,
              revision: PositiveInt.make(1),
              created: true,
              sourceSpecId: "spec-t3-code",
              tasks: [],
              historicalReceipts: [],
              unsupportedPolicies: [],
              missingLogNotes: [],
              card: fallbackCard,
            } satisfies WorkflowBoardApplyCliImportResult),
        });
      }
      if (label === "workflow board create card") {
        return Promise.resolve({
          _tag: "Success",
          value: makeDetail({ cardId: CARD_1 }),
        });
      }
      if (label === "workflow board update spec") {
        return Promise.resolve({
          _tag: "Success",
          value: {
            cardId: CARD_1,
            revision: PositiveInt.make(2),
            specDigest: "sha256:digest-2",
            specApprovalStatus: null,
            card: makeDetail({ revision: PositiveInt.make(2) }),
          },
        });
      }
      if (label === "workflow board approve spec") {
        return Promise.resolve({
          _tag: "Success",
          value: {
            cardId: CARD_1,
            revision: PositiveInt.make(3),
            specApproval: {
              id: WorkflowBoardApprovalId.make("appr-1"),
              gate: "spec",
              status: "valid",
              revision: PositiveInt.make(3),
              artifactDigest: "sha256:digest-2",
              specDigest: "sha256:digest-2",
              wireframesDigest: null,
              approvedAt: IsoDateTime.make("2026-11-24T00:02:00.000Z"),
              approvedBy: "client",
            },
            card: makeDetail({ revision: PositiveInt.make(3), stage: "plan" }),
          },
        });
      }
      if (label === "workflow board explore step") {
        return Promise.resolve({
          _tag: "Success",
          value: {
            cardId: CARD_1,
            revision: PositiveInt.make(2),
            roundIndex: NonNegativeInt.make(1),
            pendingRoundPrompt: false,
            paused: (payload.input as { readonly action?: string }).action === "pause",
            exploration: {
              roundIndex: NonNegativeInt.make(1),
              pendingRoundPrompt: false,
              paused: (payload.input as { readonly action?: string }).action === "pause",
              unresolvedIds: [],
              decisions: [],
            },
            decisions: [],
            card: makeDetail({ revision: PositiveInt.make(2) }),
          },
        });
      }
      if (label === "workflow board challenge step") {
        return Promise.resolve({
          _tag: "Success",
          value: {
            cardId: CARD_1,
            revision: PositiveInt.make(3),
            challengeReceipt: {
              status: "complete",
              concerns: [],
              synthesisCount: NonNegativeInt.make(0),
              specDigest: "sha256:digest-1",
              interviewDigest: null,
              manualFallback: null,
              updatedAt: IsoDateTime.make("2026-11-24T00:03:00.000Z"),
            },
            concerns: [],
            card: makeDetail({ revision: PositiveInt.make(3) }),
          },
        });
      }
      if (label === "workflow board update plan") {
        return Promise.resolve({
          _tag: "Success",
          value: {
            cardId: CARD_1,
            revision: PositiveInt.make(4),
            planDigest: "sha256:plan-1",
            specApproval: null,
            planApproval: null,
            lenses: [],
            alternatives: [],
            selectedAlternativeId: null,
            selectionRationale: null,
            strategy: "outcomes",
            strategyMetadata: null,
            granularity: "balanced",
            tasks: [],
            acMappings: [],
            card: makeDetail({ revision: PositiveInt.make(4), stage: "plan" }),
          },
        });
      }
      if (label === "workflow board approve plan") {
        return Promise.resolve({
          _tag: "Success",
          value: {
            cardId: CARD_1,
            revision: PositiveInt.make(5),
            planApproval: {
              id: WorkflowBoardApprovalId.make("appr-plan-1"),
              gate: "plan",
              status: "valid",
              revision: PositiveInt.make(5),
              artifactDigest: "sha256:plan-1",
              specDigest: "sha256:digest-1",
              wireframesDigest: null,
              planDigest: "sha256:plan-1",
              approvedAt: IsoDateTime.make("2026-11-24T00:04:00.000Z"),
              approvedBy: "client",
            },
            card: makeDetail({ revision: PositiveInt.make(5), stage: "execute" }),
          },
        });
      }
      if (label === "workflow board return for revision") {
        return Promise.resolve({
          _tag: "Success",
          value: {
            cardId: CARD_1,
            revision: PositiveInt.make(6),
            stage: "spec",
            specApproval: null,
            planApproval: null,
            history: [],
            card: makeDetail({ revision: PositiveInt.make(6), stage: "spec" }),
          },
        });
      }
      if (label === "workflow board pause card") {
        return Promise.resolve({
          _tag: "Success",
          value: {
            cardId: CARD_1,
            revision: PositiveInt.make(6),
            status: "paused",
            card: makeDetail({
              revision: PositiveInt.make(6),
              stage: "execute",
              status: "paused",
            }),
          },
        });
      }
      if (label === "workflow board resume card") {
        return Promise.resolve({
          _tag: "Success",
          value: {
            cardId: CARD_1,
            revision: PositiveInt.make(7),
            status: "active",
            reconciledCount: NonNegativeInt.make(1),
            card: makeDetail({
              revision: PositiveInt.make(7),
              stage: "execute",
              status: "active",
            }),
          },
        });
      }
      if (label === "workflow board retry step") {
        const input = payload.input as { readonly stepKind: string; readonly targetId?: string };
        return Promise.resolve({
          _tag: "Success",
          value: {
            cardId: CARD_1,
            revision: PositiveInt.make(7),
            stepKind: input.stepKind,
            targetId: input.targetId ?? null,
            card: makeDetail({ revision: PositiveInt.make(7), stage: "execute" }),
          },
        });
      }
      if (label === "workflow board propose amendment") {
        if (state.proposeAmendmentHandler !== null) {
          return state.proposeAmendmentHandler(payload.input);
        }
        return Promise.resolve({
          _tag: "Success",
          value: {
            cardId: CARD_1,
            revision: PositiveInt.make(7),
            stage: "plan",
            amendment: {
              id: "amd-1",
              cardRevision: PositiveInt.make(7),
              targetStage: "plan",
              status: "applied",
              reason: "Updated scope",
              summary: null,
              sourceTaskId: "TSK-01",
              unexpectedFiles: [],
              createdAt: IsoDateTime.make("2026-11-24T00:05:00.000Z"),
            },
            specApproval: null,
            planApproval: null,
            card: makeDetail({ revision: PositiveInt.make(7), stage: "plan" }),
          },
        });
      }
      if (label === "workflow board resolve finding") {
        return Promise.resolve({
          _tag: "Success",
          value: {
            cardId: CARD_1,
            revision: PositiveInt.make(8),
            finding: {
              id: "fnd-1",
              severity: "major",
              status: "resolved",
              criterionId: "AC-1",
              file: WorkflowBoardArtifactKey.make("src/core.ts"),
              line: PositiveInt.make(10),
              message: "Handle empty input",
              disposition: "dismiss",
              resolutionNote: "Checked upstream",
              resolvedBy: "client",
              resolvedAt: IsoDateTime.make("2026-11-24T00:06:00.000Z"),
            },
            reviewReport: {
              reviewId: "rev-1",
              stageRunId: "sr-rev-1",
              threadId: ThreadId.make("thread-review-1"),
              status: "completed",
              verdict: "pass",
              summary: "Resolved",
              productSnapshotDigest: "sha256:snap-1",
              findings: [],
              createdAt: IsoDateTime.make("2026-11-24T00:05:00.000Z"),
              updatedAt: IsoDateTime.make("2026-11-24T00:06:00.000Z"),
              completedAt: IsoDateTime.make("2026-11-24T00:06:00.000Z"),
            },
            card: makeDetail({ revision: PositiveInt.make(8), stage: "execute" }),
          },
        });
      }
      if (label === "workflow board record manual acceptance") {
        const input = payload.input as { readonly criterionId: string };
        return Promise.resolve({
          _tag: "Success",
          value: {
            cardId: CARD_1,
            revision: PositiveInt.make(9),
            observation: {
              criterionId: input.criterionId,
              method: "manual",
              status: "pass",
              checkIds: [],
              procedure: "Verify UI",
              observationNote: "Verified",
              evidenceRef: null,
              evidenceDigest: null,
              productSnapshotDigest: "sha256:snap-1",
              observedBy: "client",
              observedAt: IsoDateTime.make("2026-11-24T00:07:00.000Z"),
              updatedAt: IsoDateTime.make("2026-11-24T00:07:00.000Z"),
            },
            shipReadiness: {
              status: "ready",
              ready: true,
              productSnapshotDigest: "sha256:snap-1",
              blockers: [],
              deliveryReceipt: null,
            },
            card: makeDetail({ revision: PositiveInt.make(9), stage: "ship" }),
          },
        });
      }
      if (label === "workflow board approve delivery") {
        if (state.approveDeliveryError !== null) {
          return Promise.resolve({
            _tag: "Failure",
            cause: Cause.fail(state.approveDeliveryError),
          });
        }
        return Promise.resolve({
          _tag: "Success",
          value: {
            cardId: CARD_1,
            revision: PositiveInt.make(10),
            status: "completed",
            deliveryStatus: "shipped",
            deliveryReceipt: {
              id: "del-1",
              approvalId: WorkflowBoardApprovalId.make("appr-del-1"),
              cardRevision: PositiveInt.make(10),
              productSnapshotDigest: "sha256:snap-1",
              commitSha: null,
              specDigest: "sha256:digest-1",
              planDigest: "sha256:plan-1",
              tasksDigest: "sha256:tasks-1",
              checksDigest: "sha256:checks-1",
              reviewId: "rev-1",
              acVerdictsSummary: "1/1 pass",
              approvedBy: "client",
              approvedAt: IsoDateTime.make("2026-11-24T00:08:00.000Z"),
              status: "shipped",
            },
            deliveryApproval: {
              id: WorkflowBoardApprovalId.make("appr-del-1"),
              gate: "delivery",
              status: "valid",
              revision: PositiveInt.make(10),
              artifactDigest: "sha256:snap-1",
              specDigest: "sha256:digest-1",
              wireframesDigest: null,
              approvedAt: IsoDateTime.make("2026-11-24T00:08:00.000Z"),
              approvedBy: "client",
            },
            card: makeDetail({
              revision: PositiveInt.make(10),
              stage: "ship",
              status: "completed",
              deliveryStatus: "shipped",
            }),
          },
        });
      }
      const startInput = (payload.input ?? {}) as {
        readonly stage?: string;
        readonly taskId?: string;
      };
      const nextThreadId =
        startInput.stage === "review"
          ? ThreadId.make("thread-review-1")
          : startInput.stage === "execute"
            ? ThreadId.make("thread-exec-1")
            : THREAD_ID;
      return Promise.resolve({
        _tag: "Success",
        value: {
          cardId: CARD_1,
          revision: PositiveInt.make(4),
          stage: startInput.stage ?? "plan",
          taskId: startInput.taskId ?? null,
          stageRunId: WorkflowBoardStageRunId.make("sr-1"),
          runId: RunId.make("run-1"),
          threadId: nextThreadId,
          resumed: false,
        },
      });
    })) as never,
}));

vi.mock("../settings/useSettingsProjectGroups", () => ({
  useSettingsProjectGroups: () => [state.multiCheckout ? MULTI_CHECKOUT_GROUP : PROJECT_GROUP],
}));

vi.mock(import("../../state/entities"), async (original) => ({
  ...(await original()),
  useAllEnvironmentProjectSnapshotsReady: () => true,
  useServerConfigs: (() =>
    new Map([
      [
        ENV_ID,
        {
          settings: {
            ...DEFAULT_SERVER_SETTINGS,
            ...(state.tileAssistant
              ? {
                  providerInstances: {
                    devReplay: { driver: "devReplay", enabled: true, config: {} },
                  },
                  textGenerationModelSelection: { instanceId: "devReplay", model: "dev-replay" },
                }
              : {}),
            workflowsEnabled: state.workflowsEnabled,
          },
          environment: {
            platform: { os: state.platformOs, arch: "x64" },
            capabilities: {
              nativeTileAssistant: state.tileAssistant,
              repositoryIdentity: true,
              ...(state.projectWorkflowBoard === undefined
                ? {}
                : { projectWorkflowBoard: state.projectWorkflowBoard }),
              ...(state.projectProductWorkflowVersion === undefined
                ? {}
                : { projectProductWorkflowVersion: state.projectProductWorkflowVersion }),
            },
          },
        },
      ],
      ...(state.multiCheckout
        ? [
            [
              ENV_2_ID,
              {
                settings: {
                  ...DEFAULT_SERVER_SETTINGS,
                  workflowsEnabled: state.workflowsEnabled,
                },
                environment: {
                  capabilities: {
                    repositoryIdentity: true,
                    projectWorkflowBoard: true,
                    ...(state.remoteProductWorkflowVersion === undefined
                      ? {}
                      : { projectProductWorkflowVersion: state.remoteProductWorkflowVersion }),
                  },
                },
              },
            ] as const,
          ]
        : []),
    ])) as never,
  useThreadShellsForProjectRefs: () => [],
  useQuietThreadShell: (() =>
    state.threadShellPresent
      ? { environmentId: ENV_ID, id: THREAD_ID, title: "Plan thread" }
      : null) as never,
}));

vi.mock(import("../../state/environments"), async (original) => ({
  ...(await original()),
  useConnectedEnvironmentIds: () =>
    state.connected ? (state.multiCheckout ? [ENV_ID, ENV_2_ID] : [ENV_ID]) : [],
  usePrimaryEnvironmentId: () => ENV_ID,
  useEnvironmentProviders: () =>
    new Map([
      [ENV_ID, state.providers],
      ...(state.multiCheckout ? ([[ENV_2_ID, state.providers]] as const) : []),
    ]),
}));

vi.mock(import("../../state/shell"), async (original) => ({
  ...(await original()),
  useEnvironmentShellHasSnapshot: () => true,
}));

vi.mock(import("../../state/managedPolicy"), async (original) => ({
  ...(await original()),
  useManagedPolicy: () => undefined,
}));

vi.mock(import("../../state/session"), async (original) => ({
  ...(await original()),
  useEnvironmentScope: () => state.canOperate,
  readEnvironmentScope: () => state.canOperate,
}));

vi.mock(import("../../state/server"), async (original) => {
  const actual = await original();
  return {
    ...actual,
    serverEnvironment: {
      ...actual.serverEnvironment,
      configValueAtom: () => emptyServerConfigAtom as never,
    },
  };
});

vi.mock(import("../../state/filesystem"), async (original) => ({
  ...(await original()),
  useFilesystemReadAccess: () => ({ canReadFiles: true }) as never,
}));

vi.mock(import("../../state/vcs"), async (original) => {
  const actual = await original();
  return {
    ...actual,
    vcsEnvironment: {
      ...actual.vcsEnvironment,
      status: (() => ({ kind: "vcsStatus" })) as never,
      refreshStatus: { kind: "refreshStatus" } as never,
    },
    vcsStatusRevalidation: (() => noopRevalidateAtom) as never,
    vcsActionManager: {
      ...actual.vcsActionManager,
      stateAtom: (() => noopVcsActionStateAtom) as never,
    },
  };
});

vi.mock("../../state/sourceControlActions", () => ({
  useVcsInitAction: () => ({
    isPending: false,
    isAllowed: state.canOperate,
    error: null,
    resetError: vi.fn(),
    run: async () => AsyncResult.success({}),
  }),
  useVcsPullAction: () => ({
    isPending: false,
    isAllowed: state.canOperate,
    error: null,
    resetError: vi.fn(),
    run: async () => AsyncResult.success({ status: "up_to_date", refName: "feat/m3" }),
  }),
  useSourceControlPublishRepositoryAction: () => ({
    isPending: false,
    isAllowed: state.canOperate,
    error: null,
    resetError: vi.fn(),
    run: async () => AsyncResult.success({}),
  }),
  useSourceControlActionRunning: () => false,
  useGitStackedAction: () => ({
    isPending: false,
    isAllowed: state.canOperate,
    error: null,
    resetError: vi.fn(),
    run: async (input: { readonly action: string; readonly filePaths?: ReadonlyArray<string> }) => {
      state.calls.push(["git run stacked action", input]);
      const result: GitRunStackedActionResult = {
        action: input.action as GitRunStackedActionResult["action"],
        branch: { status: "skipped_not_requested" },
        commit:
          input.action === "commit"
            ? { status: "created", commitSha: "abc1234", subject: "Commit changes" }
            : { status: "skipped_not_requested" },
        push:
          input.action === "push"
            ? { status: "pushed", branch: "feat/m3", upstreamBranch: "origin/feat/m3" }
            : { status: "skipped_not_requested" },
        pr:
          input.action === "create_pr"
            ? {
                status: "created",
                number: 42,
                title: "Feature A",
                url: "https://github.com/org/repo/pull/42",
                baseBranch: "main",
                headBranch: "feat/m3",
              }
            : { status: "skipped_not_requested" },
        toast: { title: `${input.action} succeeded`, cta: { kind: "none" } },
      };
      return AsyncResult.success(result);
    },
  }),
}));

vi.mock("../diffs/StyledDiffCodeView", () => ({
  StyledDiffCodeView: (props: {
    readonly items?: ReadonlyArray<{
      readonly id: string;
      readonly fileDiff: { readonly name: string };
    }>;
  }) => (
    <div data-testid="mock-styled-diff">
      {(props.items ?? []).map((item) => (
        <div key={item.id} data-diff-item={item.fileDiff.name}>
          {item.fileDiff.name}
        </div>
      ))}
    </div>
  ),
}));

vi.mock("../ChatMarkdown", () => ({
  default: ({ text }: { readonly text: string }) => <div data-testid="board-markdown">{text}</div>,
}));

vi.mock("../ChatView", () => ({
  default: (props: {
    readonly environmentId: string;
    readonly threadId: string;
    readonly routeKind: string;
    readonly embedded?: unknown;
  }) => (
    <div
      data-testid="embedded-chat-view"
      data-env={props.environmentId}
      data-thread={props.threadId}
      data-route-kind={props.routeKind}
      data-embedded={String(props.embedded !== undefined)}
    >
      {props.threadId}
    </div>
  ),
}));

function setupInvitationPlan(cardId: WorkflowCardId) {
  const title = "Team invitations";
  const detail = makeDetail({
    cardId,
    title,
    stage: "plan",
    currentTask: "Review the delivery plan",
    activeThreadId: THREAD_ID,
    spec: {
      ...makeDetail().spec,
      title,
      acceptanceCriteria: [{ id: "AC-1", text: "Only invited members can join" }],
    },
    tasks: [
      {
        taskId: "T1",
        title: "Issue invitation link",
        filesAllowed: [WorkflowBoardNonGitArtifactKey.make("server/invites.ts")],
        testingMethod: "test-first",
      },
      {
        taskId: "T2",
        title: "Accept invitation",
        filesAllowed: [WorkflowBoardNonGitArtifactKey.make("web/Join.tsx")],
        testingMethod: "test-first",
        blockedBy: ["T1"],
      },
      {
        taskId: "T3",
        title: "Deliver email",
        filesAllowed: [WorkflowBoardNonGitArtifactKey.make("server/mail.ts")],
        testingMethod: "test-first",
        blockedBy: ["T1"],
      },
    ],
  });
  setup({ cardDetail: detail, search: { card: cardId, stage: "plan" } });
  state.snapshot = { ...state.snapshot!, cards: [detail] };
}

async function desktop() {
  const width = window.innerWidth;
  const height = window.innerHeight;
  await browserPage.viewport(1280, 800);
  return { [Symbol.asyncDispose]: () => browserPage.viewport(width, height) };
}

describe("WorkflowBoardPage", () => {
  it("opens project decisions on demand, pages them, and opens their existing card actions", async () => {
    const cursor = {
      updatedAt: IsoDateTime.make("2026-11-24T00:01:00.000Z"),
      cardId: CARD_1,
      decisionId: "DEC-1",
    };
    setup({
      projectProductWorkflowVersion: 2,
      decisionsResult: {
        decisions: [
          {
            cardId: CARD_1,
            cardTitle: "Feature A",
            stage: "spec",
            decision: {
              id: "DEC-1",
              prompt: "Who may edit the schedule?",
              status: "unresolved",
              lastAction: null,
              answer: null,
              recommendation: "Project administrators",
              updatedAt: cursor.updatedAt,
            },
          },
        ],
        nextCursor: cursor,
      },
    });
    await using screen = await render(<WorkflowBoardPage />);
    expect(state.decisionsRequests).toHaveLength(0);
    await screen.getByRole("tab", { name: "Decisions" }).click();
    await screen.rerender(<WorkflowBoardPage />);
    await expect.element(screen.getByText("Who may edit the schedule?")).toBeVisible();
    expect(state.decisionsRequests.at(-1)).toMatchObject({
      environmentId: ENV_ID,
      input: { projectId: PROJECT_ID, status: "unresolved" },
    });
    await screen.getByRole("button", { name: "Next page" }).click();
    expect(state.decisionsRequests.at(-1)).toMatchObject({ input: { cursor } });
    await screen.getByRole("button", { name: "Accepted" }).click();
    expect(state.decisionsRequests.at(-1)).toMatchObject({ input: { status: "resolved" } });
    expect(state.decisionsRequests.at(-1)).not.toHaveProperty("input.cursor");
    const decisions = state.decisionsResult;
    state.decisionsResult = null;
    await screen.rerender(<WorkflowBoardPage />);
    await expect.element(screen.getByText("Loading decisions…")).toBeVisible();
    state.decisionsError = "Disconnected from this environment";
    await screen.rerender(<WorkflowBoardPage />);
    await expect.element(screen.getByText("Disconnected from this environment")).toBeVisible();
    state.decisionsError = null;
    state.decisionsResult = decisions;
    await screen.rerender(<WorkflowBoardPage />);
    await screen.getByRole("button", { name: "Open decision" }).click();
    expect(state.search).toMatchObject({
      env: ENV_ID,
      projectId: PROJECT_ID,
      card: CARD_1,
      stage: "spec",
      decision: "DEC-1",
    });
    expect(state.search).not.toHaveProperty("decisions");
    setup({ projectProductWorkflowVersion: 1, search: { decisions: true } });
    await screen.rerender(<WorkflowBoardPage />);
    await expect.element(screen.getByRole("tab", { name: "Decisions" })).not.toBeInTheDocument();
    expect(state.decisionsRequests).toHaveLength(0);
  });

  it("reports unsupported server and Labs-disabled states cleanly while keeping Open workflows", async () => {
    setup({ projectWorkflowBoard: undefined });
    await using screen = await render(<WorkflowBoardPage />);

    await expect.element(screen.getByText("Workflow board is not supported")).toBeVisible();
    await expect.element(screen.getByRole("link", { name: "Open workflows" })).toBeVisible();
    expect([...state.requestedQueryKinds]).toEqual([]);

    setup({ projectWorkflowBoard: false });
    await screen.rerender(<WorkflowBoardPage />);
    await expect.element(screen.getByText("Workflow board is not supported")).toBeVisible();
    expect([...state.requestedQueryKinds]).toEqual([]);

    setup({ projectWorkflowBoard: true, workflowsEnabled: false });
    await screen.rerender(<WorkflowBoardPage />);
    await expect.element(screen.getByText("Workflows are off")).toBeVisible();
    await expect.element(screen.getByRole("link", { name: "Settings → Labs" })).toBeVisible();
    expect([...state.requestedQueryKinds]).toEqual([]);

    // Switching checkouts resets Ship filter state, clears selected card, and remounts CardWorkspace
    const shipCardSummary = makeSummary({
      cardId: CARD_1,
      title: "Shipped checkout card",
      stage: "ship",
      status: "completed",
      deliveryStatus: "shipped",
    });
    setup({
      multiCheckout: true,
      search: { stage: "ship", card: CARD_1 },
      snapshot: {
        projectId: PROJECT_ID,
        revision: NonNegativeInt.make(1),
        cards: [shipCardSummary],
        generatedAt: IsoDateTime.make("2026-11-24T00:01:00.000Z"),
      },
      cardDetail: makeDetail({
        stage: "ship",
        status: "completed",
        deliveryStatus: "shipped",
        stageUsage: {
          rows: [
            {
              stageRunId: WorkflowBoardStageRunId.make("run-with-counts"),
              scope: "initialProviderAttemptMainAgent",
              status: "partial",
              inputTokens: NonNegativeInt.make(64),
              laterAttempts: {
                rows: [
                  {
                    attemptOrdinal: PositiveInt.make(2),
                    runAttemptId: RunAttemptId.make("later-provider-attempt"),
                    status: "complete",
                    inputTokens: NonNegativeInt.make(0),
                    outputTokens: NonNegativeInt.make(11),
                  },
                ],
                truncated: true,
              },
            },
            {
              stageRunId: WorkflowBoardStageRunId.make("run-without-counts"),
              scope: "initialProviderAttemptMainAgent",
              status: "unknown",
            },
          ],
          truncated: true,
        },
      }),
    });
    await screen.rerender(<WorkflowBoardPage />);
    await screen.getByRole("button", { name: "Accepted" }).click();
    await expect
      .element(screen.getByRole("button", { name: "Accepted" }))
      .toHaveAttribute("aria-pressed", "true");
    await screen.getByRole("tab", { name: /History/ }).click();
    await expect.element(screen.getByRole("heading", { name: "Revision ledger" })).toBeVisible();
    await screen.getByText("Provider token usage", { exact: true }).click();
    await expect.element(screen.getByText("64 input tokens", { exact: true })).toBeVisible();
    await expect.element(screen.getByText("Partial usage", { exact: true })).toBeVisible();
    await expect.element(screen.getByText("Usage unknown", { exact: true })).toBeVisible();
    await expect.element(screen.getByText("Only recent stage attempts are shown.")).toBeVisible();
    await expect.element(screen.getByText("Provider attempt 2", { exact: true })).toBeVisible();
    await expect.element(screen.getByText("0 input tokens", { exact: true })).toBeVisible();
    await expect.element(screen.getByText("Some later attempts are omitted.")).toBeVisible();
    await expect
      .element(screen.getByText("0 output tokens", { exact: true }))
      .not.toBeInTheDocument();

    await screen.getByRole("combobox", { name: "Checkout" }).click();
    await browserPage.getByRole("option", { name: "Remote" }).click();
    await vi.waitFor(() => {
      expect(state.search.env).toBe(ENV_2_ID);
      expect(state.search.projectId).toBe(PROJECT_2_ID);
      expect(state.search.card).toBeUndefined();
    });
    await screen.rerender(<WorkflowBoardPage />);
    await expect
      .element(screen.getByRole("button", { name: "All" }))
      .toHaveAttribute("aria-pressed", "true");

    // Selecting a card with the same cardId on the second checkout starts at default sub-tab (not stale History)
    state.search = { env: ENV_2_ID, projectId: PROJECT_2_ID, stage: "ship", card: CARD_1 };
    await screen.rerender(<WorkflowBoardPage />);
    await expect
      .element(screen.getByRole("heading", { name: "Acceptance readiness" }))
      .toBeVisible();
  });

  it("opens requested project tools without changing the mounted stage", async () => {
    setup({
      projectProductWorkflowVersion: 68,
      productTargetSnapshot: {
        projectId: PROJECT_ID,
        revision: NonNegativeInt.make(0),
        draft: null,
        accepted: null,
        coverage: [],
        legacyCardIds: [],
      },
    });
    await using _desktop = await desktop();
    await using screen = await render(<WorkflowBoardPage spatialDefault />);
    state.search = { stage: "spec", product: true };
    await screen.rerender(<WorkflowBoardPage spatialDefault />);
    await expect
      .element(screen.getByRole("heading", { name: "Product target", exact: true }))
      .toBeVisible();
    state.search = { stage: "spec", decisions: true };
    await screen.rerender(<WorkflowBoardPage spatialDefault />);
    await expect
      .element(screen.getByRole("group", { name: "Decision status", exact: true }))
      .toBeVisible();
  });

  it("opens a feature from the spatial map and carries its draft across stage navigation", async () => {
    setup({ cardDetail: makeDetail() });
    state.snapshot = {
      ...state.snapshot!,
      cards: [makeSummary({ cardId: CARD_1, title: "Feature A" })],
    };
    await using _desktop = await desktop();
    await using screen = await render(<WorkflowBoardPage spatialDefault />);
    await expect
      .element(screen.getByRole("tab", { name: /Spec/ }))
      .toHaveAttribute("aria-selected", "true");
    await screen.getByText("Feature A", { exact: true }).first().click();
    expect(state.search.card).toBe(CARD_1);
    await screen.rerender(<WorkflowBoardPage spatialDefault />);
    await screen.getByRole("button", { name: "Acceptance criterion", exact: true }).click();
    await screen
      .getByRole("textbox", { name: "Acceptance criterion" })
      .fill("Works on a remote checkout");
    await screen.getByRole("button", { name: "Apply", exact: true }).click();
    await expect.element(screen.getByText("Works on a remote checkout")).toBeVisible();
    await screen.getByRole("tab", { name: /Plan/ }).click();
    expect(state.search).toMatchObject({ card: CARD_1, stage: "plan" });
    await screen.rerender(<WorkflowBoardPage spatialDefault />);
    await screen.getByRole("tab", { name: /Spec/ }).click();
    await screen.rerender(<WorkflowBoardPage spatialDefault />);
    await expect.element(screen.getByText("Works on a remote checkout")).toBeVisible();
    expect(state.calls).toEqual([]);
  });

  it("refines a tile across stages, applies the preview to a draft and undoes without saving", async () => {
    setup({
      tileAssistant: true,
      cardDetail: makeDetail(),
      search: { card: CARD_1, stage: "spec" },
    });
    state.snapshot = {
      ...state.snapshot!,
      cards: [makeSummary({ cardId: CARD_1, title: "Feature A" })],
    };
    await using _desktop = await desktop();
    await using screen = await render(<WorkflowBoardPage spatialDefault />);
    await screen.getByRole("button", { name: "Ask AI · Board renders" }).click();
    const prompt = screen.getByRole("textbox", { name: "Ask AI" });
    await prompt.fill("Specify the environment");
    await screen.getByRole("button", { name: "Generate proposal" }).click();
    await expect
      .element(screen.getByRole("button", { name: "Ask AI · Board renders locally" }))
      .toBeVisible();
    await screen.getByRole("tab", { name: /Plan/ }).click();
    await screen.rerender(<WorkflowBoardPage spatialDefault />);
    await prompt.fill("Use the remote one");
    await screen.getByRole("button", { name: "Refine", exact: true }).click();
    await screen.getByRole("tab", { name: /Spec/ }).click();
    await screen.rerender(<WorkflowBoardPage spatialDefault />);
    await expect
      .element(screen.getByRole("button", { name: "Ask AI · Board renders remotely" }))
      .toBeVisible();
    await screen.getByRole("button", { name: "Apply to draft" }).click();
    await expect.element(screen.getByRole("button", { name: "Review draft" })).toBeVisible();
    await screen.getByRole("button", { name: "Undo AI changes" }).click();
    await expect
      .element(screen.getByRole("button", { name: "Ask AI · Board renders", exact: true }))
      .toBeVisible();
    expect(state.calls.map(([name]) => name)).toEqual([
      "tile-propose",
      "tile-propose",
      "tile-validate",
    ]);
  });

  it("uses a model override only until the tile conversation is dismissed", async () => {
    setup({
      tileAssistant: true,
      cardDetail: makeDetail(),
      search: { card: CARD_1, stage: "spec" },
      providers: [
        {
          ...DEV_REPLAY_PROVIDER,
          supportsTextGeneration: true,
          models: [
            ...DEV_REPLAY_PROVIDER.models,
            { slug: "alternative", name: "Alternative", isCustom: true, capabilities: null },
          ],
        },
      ],
    });
    state.snapshot = {
      ...state.snapshot!,
      cards: [makeSummary({ cardId: CARD_1, title: "Feature A" })],
    };
    await using _desktop = await desktop();
    await using screen = await render(<WorkflowBoardPage spatialDefault />);
    const open = screen.getByRole("button", { name: "Ask AI · Board renders", exact: true });
    await open.click();
    const picker = screen.getByRole("combobox", { name: "Model", exact: true });
    await picker.selectOptions("alternative");
    await screen.getByRole("textbox", { name: "Ask AI" }).fill("Specify the environment");
    await screen.getByRole("button", { name: "Generate proposal" }).click();
    await expect.element(screen.getByRole("button", { name: "Apply to draft" })).toBeVisible();
    expect(state.calls[0]?.[1]).toMatchObject({
      modelSelection: { instanceId: "devReplay", model: "alternative" },
    });
    await screen.getByRole("button", { name: "Discard", exact: true }).click();
    await open.click();
    await expect.element(picker).toHaveValue("dev-replay");
    await expect
      .element(screen.getByRole("button", { name: "Apply to draft" }))
      .not.toBeInTheDocument();
  });

  it("reviews and discards a proposed feature without creating a card", async () => {
    setup({
      tileAssistant: true,
      cardDetail: makeDetail(),
      search: { card: CARD_1, stage: "spec" },
    });
    state.snapshot = {
      ...state.snapshot!,
      cards: [makeSummary({ cardId: CARD_1, title: "Feature A" })],
    };
    await using _desktop = await desktop();
    await using screen = await render(<WorkflowBoardPage spatialDefault />);
    await screen.getByRole("button", { name: "Ask AI · Board renders" }).click();
    await screen.getByRole("textbox", { name: "Ask AI" }).fill("Add feature");
    await screen.getByRole("button", { name: "Generate proposal" }).click();
    await screen.getByRole("button", { name: "Apply to draft" }).click();
    await expect
      .element(screen.getByPlaceholder("Feature or spec title"))
      .toHaveValue("Daily counter");
    await screen.getByRole("button", { name: "Discard feature draft" }).click();
    await expect
      .element(screen.getByRole("button", { name: "Review new feature" }))
      .not.toBeInTheDocument();
    expect(state.calls.map(([name]) => name)).toEqual(["tile-propose", "tile-validate"]);
  });

  it("opens a planning tool on the map and preserves its session draft when closed", async () => {
    setup({
      cardDetail: makeDetail({
        stage: "plan",
        tasks: [
          {
            taskId: "TSK-01",
            title: "Create a recovery token",
            filesAllowed: [WorkflowBoardNonGitArtifactKey.make("src/recovery.ts")],
            testingMethod: "test-first",
          },
        ],
      }),
    });
    state.search = { stage: "plan", card: CARD_1 };
    await using _desktop = await desktop();
    await using screen = await render(<WorkflowBoardPage spatialDefault />);
    await expect.element(screen.getByText("Create a recovery token")).toBeVisible();
    await screen.getByRole("button", { name: "Task", exact: true }).click();
    await screen.getByRole("textbox", { name: "Task", exact: true }).fill("Send verification link");
    await screen.getByRole("textbox", { name: "File path" }).fill("src/mail.ts");
    await screen.getByRole("button", { name: "Apply", exact: true }).click();
    await screen.getByRole("button", { name: "Review draft" }).click();
    await expect
      .element(screen.getByRole("button", { name: "Save plan", exact: true }).first())
      .toBeInTheDocument();
    await screen.getByRole("button", { name: "Close", exact: true }).first().click();
    await expect
      .element(screen.getByText("Send verification link", { exact: true }))
      .toBeInTheDocument();
    expect(state.calls).toEqual([]);
  });

  it("remembers pinned work per stage and previews task impact before saving", async () => {
    setupInvitationPlan(CARD_2);
    await using _desktop = await desktop();
    await using screen = await render(<WorkflowBoardPage spatialDefault />);
    await expect.element(screen.getByText("Issue invitation link")).toBeVisible();
    await screen.getByRole("button", { name: "Pin", exact: true }).first().click();
    await screen.getByRole("tab", { name: /Execute/ }).click();
    await screen.rerender(<WorkflowBoardPage spatialDefault />);
    await expect
      .element(screen.getByRole("button", { name: "Unpin", exact: true }))
      .not.toBeInTheDocument();
    await screen.getByRole("tab", { name: /Plan/ }).click();
    await screen.rerender(<WorkflowBoardPage spatialDefault />);
    await screen.getByRole("button", { name: "Unpin", exact: true }).click();
    await screen.getByRole("button", { name: "Task", exact: true }).click();
    await screen
      .getByRole("textbox", { name: "Task", exact: true })
      .fill("Expire unused invitations");
    await screen.getByRole("textbox", { name: "File path" }).fill("server/cleanup.ts");
    await screen.getByRole("button", { name: "Apply", exact: true }).click();
    await expect.element(screen.getByText("Affected work · 2")).toBeVisible();
    await vi.waitFor(() =>
      expect(document.querySelectorAll(".react-flow__edge").length).toBeGreaterThanOrEqual(9),
    );
    await screen.getByText("Affected work · 2").click();
    await expect.element(screen.getByText("File · cleanup.ts")).toBeVisible();
    expect(state.calls).toEqual([]);
  });

  it("lays out the plan in a worker with prerequisites to the left of dependent tasks", async () => {
    setupInvitationPlan(CARD_1);
    await using _desktop = await desktop();
    await using screen = await render(<WorkflowBoardPage spatialDefault />);
    await expectLayeredCanvas();
    await screen.getByRole("button", { name: "Fit view", exact: true }).click();
    const first = screen.getByText("Issue invitation link").element().getBoundingClientRect();
    const second = screen.getByText("Accept invitation").element().getBoundingClientRect();
    expect(first.right).toBeLessThan(second.left);
    await vi.waitFor(() =>
      expect(screen.container.querySelectorAll(".react-flow__edge-path").length).toBe(7),
    );

    // Selecting a tile draws the canvas again, which must leave every connection in place.
    const edges = [...document.querySelectorAll(".react-flow__edge-path")];
    await screen.getByText("Issue invitation link").click();
    await vi.waitFor(() =>
      expect(document.querySelector(".react-flow__node.selected")).not.toBeNull(),
    );
    expect(edges.filter((edge) => !edge.isConnected)).toEqual([]);
  });

  it("connects a release to its acceptance checks and folds them without changing the release", async () => {
    setup({
      search: { stage: "ship" },
      projectProductWorkflowVersion: 5,
      releaseSnapshot: {
        projectId: PROJECT_ID,
        revision: NonNegativeInt.make(1),
        currentBaselineId: "baseline-1",
        eligibleAcceptedChanges: [],
        currentCandidate: {
          candidateId: "candidate",
          digest: "v1",
          baselineId: "baseline-1",
          baselineDigest: "v1",
          baselineCurrent: true,
          content: {
            title: "Membership staging",
            artifactIdentity: "artifact",
            sourceIdentity: "commit:A",
            destination: "staging",
            acceptedChangeReceiptIds: [],
            capabilityIds: [],
            criteria: [
              {
                id: "login",
                subjectKind: "journey",
                subjectId: "login",
                phase: "preDelivery",
                procedure: "Sign in",
                expectedObservation: "Members reach their dashboard",
                accessReady: true,
              },
            ],
          },
          approvedBy: "Owner",
          approvedAt: "2026-11-24T00:00:00.000Z",
          observations: [],
          integrationVerified: true,
          preDeliveryReady: false,
          deliveryObserved: false,
          scopeVerified: false,
          remainingCapabilityIds: [],
          blockers: ["Verify login"],
        },
      },
    });
    await using _desktop = await desktop();
    await using screen = await render(<WorkflowBoardPage spatialDefault />);
    const check = screen.getByText("Members reach their dashboard");
    await expect.element(check).toBeVisible();
    await vi.waitFor(() => expect(document.querySelectorAll(".react-flow__edge").length).toBe(2));
    await screen.getByRole("button", { name: "Collapse", exact: true }).click();
    await expect.element(check).not.toBeInTheDocument();
    await screen.getByRole("button", { name: "Expand", exact: true }).click();
    await expect.element(check).toBeVisible();
    expect(state.calls).toEqual([]);
  });

  it("renders four columns, blocked cards, completed shelf, and navigates to stage tabs", async () => {
    setup({
      snapshot: {
        projectId: PROJECT_ID,
        revision: NonNegativeInt.make(2),
        cards: [
          makeSummary({
            cardId: CARD_1,
            title: "Alpha card",
            stage: "spec",
            status: "blocked",
            blockerSummary: "Missing decision",
          }),
          makeSummary({
            cardId: CARD_2,
            title: "Beta card",
            stage: "plan",
            specApprovalStatus: "valid",
            nextAction: "start_plan",
          }),
          makeSummary({
            cardId: WorkflowCardId.make("card-done"),
            title: "Shipped feature",
            stage: "ship",
            status: "completed",
          }),
        ],
        generatedAt: IsoDateTime.make("2026-11-24T00:01:00.000Z"),
      },
    });
    await using _desktop = await desktop();
    await using screen = await render(<WorkflowBoardPage />);

    const specColumn = screen.getByRole("region", { name: "Spec" });
    const planColumn = screen.getByRole("region", { name: "Plan" });
    await expect.element(specColumn.getByText("Alpha card")).toBeVisible();
    await expect.element(specColumn.getByText("Missing decision").first()).toBeVisible();
    await expect.element(planColumn.getByText("Beta card")).toBeVisible();
    await expect.element(screen.getByText("Shipped feature")).toBeVisible();

    const overviewTab = screen.container.querySelector<HTMLElement>(
      "#workflow-board-tab-overview",
    )!;
    overviewTab.focus();
    await userEvent.keyboard("{Alt>}{ArrowRight}{/Alt}");
    expect(state.search.stage).toBeUndefined();
    expect(document.activeElement?.id).toBe("workflow-board-tab-overview");

    await userEvent.keyboard("{ArrowRight}");
    await vi.waitFor(() => expect(state.search.stage).toBe("spec"));
    expect(document.activeElement?.id).toBe("workflow-board-tab-spec");
    await screen.rerender(<WorkflowBoardPage />);
    await expect
      .element(screen.getByRole("tab", { name: /Spec/ }))
      .toHaveAttribute("aria-selected", "true");

    const specTab = screen.container.querySelector<HTMLElement>("#workflow-board-tab-spec")!;
    specTab.focus();
    await userEvent.keyboard("{End}");
    await vi.waitFor(() => expect(state.search.stage).toBe("ship"));
    expect(document.activeElement?.id).toBe("workflow-board-tab-ship");
    await screen.rerender(<WorkflowBoardPage />);
    await expect
      .element(screen.getByRole("tab", { name: /Ship/ }))
      .toHaveAttribute("aria-selected", "true");

    const shipTab = screen.container.querySelector<HTMLElement>("#workflow-board-tab-ship")!;
    shipTab.focus();
    await userEvent.keyboard("{Home}");
    await vi.waitFor(() => expect(state.search.stage).toBeUndefined());
    expect(document.activeElement?.id).toBe("workflow-board-tab-overview");
    await screen.rerender(<WorkflowBoardPage />);
    await expect
      .element(screen.getByRole("tab", { name: "Overview" }))
      .toHaveAttribute("aria-selected", "true");

    await specColumn.getByRole("button", { name: /Spec/ }).first().click();
    expect(state.search.stage).toBe("spec");
  });

  it("creates a card, drafts and approves spec without sending specDigest, and starts Plan beside ChatView", async () => {
    const approvedDetail = makeDetail({
      revision: PositiveInt.make(3),
      stage: "plan",
      specApprovedRevision: PositiveInt.make(3),
      specApprovalStatus: "valid",
      specApproval: {
        id: WorkflowBoardApprovalId.make("appr-1"),
        gate: "spec",
        status: "valid",
        revision: PositiveInt.make(3),
        artifactDigest: "sha256:digest-1",
        specDigest: "sha256:digest-1",
        wireframesDigest: null,
        approvedAt: IsoDateTime.make("2026-11-24T00:02:00.000Z"),
        approvedBy: "client",
      },
    });
    setup({
      search: { stage: "spec", card: CARD_1 },
      projectProductWorkflowVersion: 20,
      snapshot: {
        projectId: PROJECT_ID,
        revision: NonNegativeInt.make(3),
        cards: [makeSummary({ cardId: CARD_1, title: "Feature A", stage: "spec" })],
        generatedAt: IsoDateTime.make("2026-11-24T00:01:00.000Z"),
      },
      cardDetail: makeDetail(),
    });
    await using _desktop = await desktop();
    await using screen = await render(<WorkflowBoardPage />);

    // Create card modal
    await screen.getByRole("button", { name: "New card" }).click();
    await browserPage.getByLabelText("Title").fill("Board Feature");
    await browserPage.getByLabelText("Initial spec or idea").fill("Implement workflow board");
    await browserPage.getByRole("button", { name: "Create card" }).click();
    await vi.waitFor(() =>
      expect(state.calls.some(([label]) => label === "workflow board create card")).toBe(true),
    );

    // Save spec and approve spec
    await expect.element(screen.getByText(/sha256:digest-1/)).toBeVisible();
    await screen.getByLabelText("Spec title").fill("Updated Feature A");
    await screen.getByText("Acceptance criteria applicability", { exact: true }).click();
    await screen
      .getByLabelText("When AC-1 does not apply")
      .fill("The selected checkout has no board feature.");
    const newestSpec = makeDetail();
    state.cardDetail = {
      ...newestSpec,
      revision: PositiveInt.make(2),
      spec: { ...newestSpec.spec, title: "Updated from another client" },
    };
    await screen.rerender(<WorkflowBoardPage />);
    await expect.element(screen.getByText("Newer server revision available")).toBeVisible();
    await expect.element(screen.getByLabelText("Spec title")).toHaveValue("Updated Feature A");
    await expect.element(screen.getByRole("button", { name: "Save spec" })).toBeDisabled();
    await screen.getByRole("button", { name: "Reset to server" }).click();
    await expect
      .element(screen.getByLabelText("Spec title"))
      .toHaveValue("Updated from another client");
    await screen.getByLabelText("Spec title").fill("Updated Feature A");
    await screen
      .getByLabelText("When AC-1 does not apply")
      .fill("The selected checkout has no board feature.");
    await screen.getByRole("button", { name: "Save spec" }).click();
    await vi.waitFor(() => {
      const saved = state.calls.find(([label]) => label === "workflow board update spec");
      expect(saved?.[1]).toMatchObject({
        expectedRevision: 2,
        acceptanceCriteria: [
          expect.objectContaining({
            id: "AC-1",
            notApplicableWhen: "The selected checkout has no board feature.",
          }),
        ],
      });
    });

    await screen.getByRole("button", { name: "Approve spec" }).click();
    await vi.waitFor(() => {
      const approveCall = state.calls.find(([label]) => label === "workflow board approve spec");
      expect(approveCall).toBeDefined();
      expect(approveCall![1]).toEqual({ cardId: CARD_1, expectedRevision: 2 });
      expect("specDigest" in (approveCall![1] as Record<string, unknown>)).toBe(false);
    });

    // After approval, Start Plan opens Plan brief alongside embedded ChatView
    state.cardDetail = {
      ...approvedDetail,
      activeThreadId: THREAD_ID,
      stageRuns: [
        {
          id: WorkflowBoardStageRunId.make("plan-persisted"),
          stage: "plan",
          stableLaunchKey: "plan-persisted",
          status: "completed",
          cardRevision: PositiveInt.make(3),
          runId: null,
          threadId: THREAD_ID,
          projectId: PROJECT_ID,
          workspaceStrategy: { type: "worktree", baseRef: "main", branch: "codex/persisted-plan" },
          worktreePath: "/repo/.worktrees/persisted-plan",
          branch: "codex/persisted-plan",
          modelSelection: { instanceId: ProviderInstanceId.make("devReplay"), model: "dev-replay" },
          runtimeMode: "approval-required",
          interactionMode: "plan",
          lastError: null,
          createdAt: IsoDateTime.make("2026-11-24T00:03:00.000Z"),
          updatedAt: IsoDateTime.make("2026-11-24T00:04:00.000Z"),
          endedAt: IsoDateTime.make("2026-11-24T00:04:00.000Z"),
        },
      ],
      artifactKeys: [
        WorkflowBoardArtifactKey.make("spec.md"),
        WorkflowBoardArtifactKey.make("plan-brief.md"),
      ],
    };
    state.artifact = {
      cardId: CARD_1,
      key: WorkflowBoardArtifactKey.make("plan-brief.md"),
      kind: "plan",
      relativePath: WorkflowBoardArtifactKey.make("plan-brief.md"),
      digest: "sha256:brief-1",
      content: "# Plan Brief: Feature A",
      revision: PositiveInt.make(4),
      updatedAt: IsoDateTime.make("2026-11-24T00:04:00.000Z"),
    };
    state.search = { stage: "plan", card: CARD_1 };
    await screen.rerender(<WorkflowBoardPage />);

    await expect
      .element(screen.getByRole("combobox", { name: "Workspace" }))
      .toHaveTextContent("New worktree");
    await screen.getByRole("button", { name: "Resume Plan" }).click();
    await vi.waitFor(() => {
      const startCall = state.calls.find(([label]) => label === "workflow board start stage");
      expect(startCall).toBeDefined();
      expect(startCall![1]).toMatchObject({
        cardId: CARD_1,
        stage: "plan",
        modelSelection: { instanceId: "devReplay", model: "dev-replay" },
        workspaceStrategy: { type: "worktree", baseRef: "main", branch: "codex/persisted-plan" },
        runtimeMode: "approval-required",
        interactionMode: "plan",
      });
    });

    await expect
      .element(screen.getByTestId("board-markdown"))
      .toHaveTextContent("# Plan Brief: Feature A");
    const embeddedChat = screen.getByTestId("embedded-chat-view");
    await expect.element(embeddedChat).toBeVisible();
    await expect.element(embeddedChat).toHaveAttribute("data-thread", THREAD_ID);
    await expect.element(embeddedChat).toHaveAttribute("data-route-kind", "server");
    await expect.element(embeddedChat).toHaveAttribute("data-embedded", "true");
    expect(screen.container.querySelector("[data-side-chat-pane]")).not.toBeNull();
  });

  it("gates the sidebar folder workflow board entry behind onWorkflowBoard", async () => {
    const onWorkflowBoard = vi.fn();
    await using screen = await render(
      <ul>
        <SidebarProjectFolderHeader
          group={PROJECT_GROUP}
          collapsed={false}
          hiddenThreads={[]}
          onToggle={vi.fn()}
          onNewThread={vi.fn()}
          onContextMenu={vi.fn()}
        />
      </ul>,
    );

    await expect
      .element(screen.getByRole("button", { name: "Workflow board for t3code" }))
      .not.toBeInTheDocument();

    await screen.rerender(
      <ul>
        <SidebarProjectFolderHeader
          group={PROJECT_GROUP}
          collapsed={false}
          hiddenThreads={[]}
          onToggle={vi.fn()}
          onNewThread={vi.fn()}
          onWorkflowBoard={onWorkflowBoard}
          onContextMenu={vi.fn()}
        />
      </ul>,
    );

    const boardButton = screen.getByRole("button", { name: "Workflow board for t3code" });
    await boardButton.click({ force: true });
    expect(onWorkflowBoard).toHaveBeenCalledWith(PROJECT_GROUP);
  });

  it("authors native preparation in Spec and binds exact inspected prerequisites in Plan", async () => {
    const specDigest = `sha256:${"a".repeat(64)}`;
    const planDigest = `sha256:${"b".repeat(64)}`;
    setup({
      search: { stage: "spec", card: CARD_1 },
      projectProductWorkflowVersion: 29,
      snapshot: {
        projectId: PROJECT_ID,
        revision: NonNegativeInt.make(1),
        cards: [makeSummary({ cardId: CARD_1, title: "Feature A", stage: "spec" })],
        generatedAt: IsoDateTime.make("2026-11-27T10:00:00Z"),
      },
      cardDetail: makeDetail(),
      designSourceInspection: {
        projectId: PROJECT_ID,
        cardId: CARD_1,
        sources: [{ path: "prep/context.md", digest: specDigest }],
        limitations: [],
      },
    });
    await using screen = await render(<WorkflowBoardPage />);
    const enable = screen.getByRole("button", { name: "Set preparation requirements" });
    await expect.element(enable).not.toBeInTheDocument();
    state.projectProductWorkflowVersion = 30;
    await screen.rerender(<WorkflowBoardPage />);
    await enable.click();
    await screen.getByText("Context · Unassessed", { exact: true }).click();
    await screen.getByRole("combobox", { name: "Preparation applicability" }).click();
    await browserPage.getByRole("option", { name: "Required", exact: true }).click();
    await screen
      .getByLabelText("Applicability rationale")
      .fill("Existing users depend on this behavior.");
    await screen.getByLabelText("Supporting references (one per line)").fill("prep/context.md");
    const specArtifacts = screen.getByRole("group", { name: "Spec preparation artifacts" });
    await specArtifacts.getByRole("button", { name: "Add preparation artifact" }).click();
    await specArtifacts.getByText("Context", { exact: true }).click();
    await expect.element(screen.getByRole("button", { name: "Save spec" })).toBeDisabled();
    await specArtifacts
      .getByLabelText("Workspace source path", { exact: true })
      .fill("prep/context.md");
    await specArtifacts.getByRole("button", { name: "Inspect sources" }).first().click();
    await specArtifacts.getByRole("button", { name: "Use inspected sources" }).click();
    await specArtifacts.getByLabelText("Goal", { exact: true }).fill("Retain sign-in");
    await screen.getByRole("button", { name: "Save spec" }).click();
    const savedSpec = state.calls.find(
      ([name]) => name === "workflow board update spec",
    )?.[1] as WorkflowBoardUpdateSpecInput;
    const prep = savedSpec.preparationObligations!;
    expect(prep).toMatchObject({
      schemaVersion: "legioncode-preparation/v1",
      stageDecisions: [
        {
          stage: "context",
          decision: "required",
          rationale: "Existing users depend on this behavior.",
          evidenceRefs: ["prep/context.md"],
        },
      ],
      specArtifacts: [
        {
          path: "prep/context.md",
          digest: specDigest,
          stage: "context",
          fields: { goal: "Retain sign-in" },
        },
      ],
    });
    expect(state.designSourceRequests).toContainEqual(
      expect.objectContaining({
        input: { projectId: PROJECT_ID, cardId: CARD_1, paths: ["prep/context.md"] },
      }),
    );

    const detail = makeDetail({ stage: "plan", specApprovalStatus: "valid" });
    state.cardDetail = { ...detail, spec: { ...detail.spec, preparationObligations: prep } };
    state.search = { stage: "plan", card: CARD_1 };
    state.snapshot = {
      ...state.snapshot!,
      cards: [makeSummary({ cardId: CARD_1, title: "Feature A", stage: "plan" })],
    };
    state.designSourceInspection = {
      projectId: PROJECT_ID,
      cardId: CARD_1,
      sources: [{ path: "prep/ux.md", digest: planDigest }],
      limitations: [],
    };
    await screen.rerender(<WorkflowBoardPage />);
    const planArtifacts = screen.getByRole("group", { name: "Plan preparation artifacts" });
    await planArtifacts.getByRole("button", { name: "Add preparation artifact" }).click();
    await planArtifacts.getByText("User experience", { exact: true }).click();
    await planArtifacts.getByLabelText("Workspace source path", { exact: true }).fill("prep/ux.md");
    await planArtifacts.getByRole("button", { name: "Inspect sources" }).first().click();
    await planArtifacts.getByRole("button", { name: "Use inspected sources" }).click();
    await planArtifacts.getByLabelText("Bind an exact prerequisite artifact").click();
    await browserPage.getByRole("option", { name: "prep/context.md", exact: true }).click();
    await screen.getByRole("button", { name: "Save plan" }).click();
    expect(state.calls.find(([name]) => name === "workflow board update plan")?.[1]).toMatchObject({
      preparationArtifacts: [
        {
          stage: "user-experience",
          path: "prep/ux.md",
          digest: planDigest,
          inputs: [
            {
              path: "prep/context.md",
              digest: specDigest,
              producer: { artifactId: prep.specArtifacts[0]!.id, version: 1 },
            },
          ],
        },
      ],
    });
  });

  it("disables Create card and Start Plan when Existing worktree has an empty path", async () => {
    const approvedDetail = makeDetail({
      revision: PositiveInt.make(3),
      stage: "plan",
      specApprovedRevision: PositiveInt.make(3),
      specApprovalStatus: "valid",
      specApproval: {
        id: WorkflowBoardApprovalId.make("appr-1"),
        gate: "spec",
        status: "valid",
        revision: PositiveInt.make(3),
        artifactDigest: "sha256:digest-1",
        specDigest: "sha256:digest-1",
        wireframesDigest: null,
        approvedAt: IsoDateTime.make("2026-11-24T00:02:00.000Z"),
        approvedBy: "client",
      },
    });
    setup({
      search: { stage: "plan", card: CARD_1 },
      snapshot: {
        projectId: PROJECT_ID,
        revision: NonNegativeInt.make(3),
        cards: [
          makeSummary({
            cardId: CARD_1,
            title: "Feature A",
            stage: "plan",
            specApprovalStatus: "valid",
          }),
        ],
        generatedAt: IsoDateTime.make("2026-11-24T00:01:00.000Z"),
      },
      cardDetail: approvedDetail,
    });
    await using _desktop = await desktop();
    await using screen = await render(<WorkflowBoardPage />);

    // Create card dialog with Existing worktree and empty path
    await screen.getByRole("button", { name: "New card" }).click();
    await browserPage.getByLabelText("Title").fill("Worktree card");
    await browserPage.getByRole("dialog").getByRole("combobox", { name: "Workspace" }).click();
    await browserPage.getByRole("option", { name: "Existing worktree" }).click();

    await expect
      .element(
        browserPage.getByRole("dialog").getByText("Enter an existing worktree path to continue."),
      )
      .toBeVisible();
    await expect
      .element(browserPage.getByRole("dialog").getByLabelText("Worktree path"))
      .toHaveAttribute("aria-invalid", "true");
    await expect.element(browserPage.getByRole("button", { name: "Create card" })).toBeDisabled();
    expect(state.calls).toHaveLength(0);

    await browserPage
      .getByRole("dialog")
      .getByLabelText("Worktree path")
      .fill("/repo/.worktrees/wt-1");
    await expect
      .element(
        browserPage.getByRole("dialog").getByText("Enter an existing worktree path to continue."),
      )
      .not.toBeInTheDocument();
    await expect.element(browserPage.getByRole("button", { name: "Create card" })).toBeEnabled();
    await browserPage.getByRole("button", { name: "Cancel" }).click();

    // Card workspace Start Plan with Existing worktree and empty path
    await screen.getByRole("combobox", { name: "Workspace" }).click();
    await browserPage.getByRole("option", { name: "Existing worktree" }).click();

    await expect
      .element(screen.getByText("Enter an existing worktree path to continue."))
      .toBeVisible();
    await expect
      .element(screen.getByLabelText("Worktree path"))
      .toHaveAttribute("aria-invalid", "true");
    await expect.element(screen.getByRole("button", { name: "Start Plan" })).toBeDisabled();
    expect(state.calls).toHaveLength(0);

    await screen.getByLabelText("Worktree path").fill("/repo/.worktrees/wt-plan");
    await expect
      .element(screen.getByText("Enter an existing worktree path to continue."))
      .not.toBeInTheDocument();
    await expect.element(screen.getByRole("button", { name: "Start Plan" })).toBeEnabled();
    await screen.getByRole("button", { name: "Start Plan" }).click();
    await vi.waitFor(() => {
      const startCall = state.calls.find(([label]) => label === "workflow board start stage");
      expect(startCall).toBeDefined();
      expect(startCall![1]).toMatchObject({
        workspaceStrategy: {
          type: "existing_worktree",
          worktreePath: "/repo/.worktrees/wt-plan",
        },
      });
    });
  });

  it("hydrates default modelSelection when providers load after initial mount", async () => {
    const approvedWithoutModel = makeDetail({
      revision: PositiveInt.make(3),
      stage: "plan",
      modelSelection: null,
      specApprovedRevision: PositiveInt.make(3),
      specApprovalStatus: "valid",
      specApproval: {
        id: WorkflowBoardApprovalId.make("appr-1"),
        gate: "spec",
        status: "valid",
        revision: PositiveInt.make(3),
        artifactDigest: "sha256:digest-1",
        specDigest: "sha256:digest-1",
        wireframesDigest: null,
        approvedAt: IsoDateTime.make("2026-11-24T00:02:00.000Z"),
        approvedBy: "client",
      },
    });
    setup({
      providers: [],
      search: { stage: "plan", card: CARD_1 },
      snapshot: {
        projectId: PROJECT_ID,
        revision: NonNegativeInt.make(3),
        cards: [
          makeSummary({
            cardId: CARD_1,
            title: "Feature A",
            stage: "plan",
            specApprovalStatus: "valid",
          }),
        ],
        generatedAt: IsoDateTime.make("2026-11-24T00:01:00.000Z"),
      },
      cardDetail: approvedWithoutModel,
    });
    await using _desktop = await desktop();
    await using screen = await render(<WorkflowBoardPage />);

    await expect.element(screen.getByRole("button", { name: "Start Plan" })).toBeDisabled();

    state.providers = [DEV_REPLAY_PROVIDER];
    await screen.rerender(<WorkflowBoardPage />);

    await expect.element(screen.getByRole("button", { name: "Start Plan" })).toBeEnabled();
    await screen.getByRole("button", { name: "Start Plan" }).click();
    await vi.waitFor(() => {
      const startCall = state.calls.find(([label]) => label === "workflow board start stage");
      expect(startCall).toBeDefined();
      expect(startCall![1]).toMatchObject({
        cardId: CARD_1,
        stage: "plan",
        modelSelection: { instanceId: "devReplay", model: "dev-replay" },
      });
    });
  });

  it("allows clearing and editing Base ref in New worktree mode without snapping back to HEAD", async () => {
    setup({
      search: { stage: "spec", card: CARD_1 },
      snapshot: {
        projectId: PROJECT_ID,
        revision: NonNegativeInt.make(1),
        cards: [makeSummary({ cardId: CARD_1, title: "Feature A", stage: "spec" })],
        generatedAt: IsoDateTime.make("2026-11-24T00:01:00.000Z"),
      },
      cardDetail: makeDetail(),
    });
    await using _desktop = await desktop();
    await using screen = await render(<WorkflowBoardPage />);

    await screen.getByRole("button", { name: "New card" }).click();
    await browserPage.getByLabelText("Title").fill("Worktree Base Ref Card");
    await browserPage.getByRole("dialog").getByRole("combobox", { name: "Workspace" }).click();
    await browserPage.getByRole("option", { name: "New worktree" }).click();

    const baseRefInput = browserPage.getByRole("dialog").getByLabelText("Base ref");
    await expect.element(baseRefInput).toHaveValue("HEAD");
    await baseRefInput.fill("");
    await expect.element(baseRefInput).toHaveValue("");
    await expect
      .element(browserPage.getByRole("dialog").getByText("Enter a base ref to continue."))
      .toBeVisible();
    await expect.element(baseRefInput).toHaveAttribute("aria-invalid", "true");
    await expect.element(browserPage.getByRole("button", { name: "Create card" })).toBeDisabled();

    await baseRefInput.fill("main");
    await expect.element(baseRefInput).toHaveValue("main");
    await expect.element(browserPage.getByRole("button", { name: "Create card" })).toBeEnabled();
    await browserPage.getByRole("button", { name: "Create card" }).click();
    await vi.waitFor(() => {
      const createCall = state.calls.find(([label]) => label === "workflow board create card");
      expect(createCall).toBeDefined();
      expect(createCall![1]).toMatchObject({
        workspaceStrategy: { type: "worktree", baseRef: "main" },
        wireframesEnabled: false,
        wireframesIndex: null,
      });
    });
  });

  it("authors brownfield observations, preservation, changes and uncertainties as structured Spec input", async () => {
    setup({
      search: { stage: "spec", card: CARD_1 },
      projectProductWorkflowVersion: 6,
      cardDetail: makeDetail({ revision: PositiveInt.make(1) }),
    });
    await using screen = await render(<WorkflowBoardPage />);
    await expect
      .element(screen.getByRole("region", { name: "Brownfield context" }))
      .not.toBeInTheDocument();
    state.projectProductWorkflowVersion = 7;
    await screen.rerender(<WorkflowBoardPage />);

    const context = screen.getByRole("region", { name: "Brownfield context" });
    await context.getByRole("button", { name: "Add observation" }).click();
    await context
      .getByLabelText("Observed behavior statement")
      .fill("Signed-out visitors see the welcome view.");
    await context.getByLabelText("Observation source files (one per line)").fill("src/welcome.ts");
    await context.getByLabelText("Observation limitations").fill("Read the view source only.");

    await context.getByRole("button", { name: "Add preservation obligation" }).click();
    await context
      .getByLabelText("Behavior to preserve")
      .fill("Keep the welcome view available to signed-out visitors.");
    await expect.element(screen.getByRole("button", { name: "Save spec" })).toBeDisabled();
    await context
      .getByRole("checkbox", { name: /Signed-out visitors see the welcome view/ })
      .click();

    await context.getByRole("button", { name: "Add intended change" }).click();
    await context
      .getByLabelText("Intended change statement")
      .fill("Add the project switcher for signed-in users.");

    await context.getByRole("button", { name: "Add uncertainty" }).click();
    await context.getByLabelText("Open question").fill("Does the switcher fit the narrow layout?");
    await context.getByLabelText("Planned investigation").fill("Inspect the narrow viewport.");
    await context.getByLabelText("Investigation owner").fill("Frontend owner");
    await context.getByLabelText("Revisit trigger").fill("When the prototype is ready.");
    await screen.getByRole("button", { name: "Save spec" }).click();

    await vi.waitFor(() => {
      const request = state.calls.find(([label]) => label === "workflow board update spec")?.[1] as
        | WorkflowBoardUpdateSpecInput
        | undefined;
      expect(request?.brownfieldContext).toEqual({
        observations: [
          {
            id: expect.any(String),
            statement: "Signed-out visitors see the welcome view.",
            sourcePaths: ["src/welcome.ts"],
            limitations: "Read the view source only.",
          },
        ],
        preservation: [
          {
            id: expect.any(String),
            statement: "Keep the welcome view available to signed-out visitors.",
            observationIds: [request?.brownfieldContext?.observations[0]?.id],
          },
        ],
        intendedChanges: [
          { id: expect.any(String), statement: "Add the project switcher for signed-in users." },
        ],
        uncertainties: [
          {
            id: expect.any(String),
            question: "Does the switcher fit the narrow layout?",
            investigation: "Inspect the narrow viewport.",
            owner: "Frontend owner",
            revisitWhen: "When the prototype is ready.",
          },
        ],
      });
    });

    const savedRequest = state.calls.find(
      ([label]) => label === "workflow board update spec",
    )?.[1] as WorkflowBoardUpdateSpecInput | undefined;
    const savedContext = savedRequest?.brownfieldContext;
    if (!savedContext) throw new Error("Expected a saved brownfield context");
    state.cardDetail = makeDetail({
      revision: PositiveInt.make(2),
      spec: {
        ...makeDetail().spec,
        brownfieldContext: {
          ...savedContext,
          sources: [{ path: "src/welcome.ts", digest: "sha256:observed" }],
        },
      },
    });
    await screen.rerender(<WorkflowBoardPage />);
    await context.getByText("Source provenance").click();
    await expect.element(context.getByText("sha256:observed")).toBeVisible();
    const refresh = context.getByRole("button", { name: "Refresh source provenance" });
    const preservation = context.getByLabelText("Behavior to preserve");
    await preservation.fill("Revise this preservation obligation.");
    await expect.element(refresh).toBeDisabled();
    await preservation.fill(savedContext.preservation[0]!.statement);
    await refresh.click();
    await screen.getByRole("button", { name: "Save spec" }).click();
    await vi.waitFor(() => {
      const updateCalls = state.calls.filter(([label]) => label === "workflow board update spec");
      expect(updateCalls).toHaveLength(2);
      const refreshRequest = updateCalls[1]?.[1] as WorkflowBoardUpdateSpecInput | undefined;
      expect(refreshRequest?.brownfieldContext).toEqual(savedContext);
    });
  });

  function setupSpecExploration() {
    const createdAt = IsoDateTime.make("2026-11-24T00:01:00.000Z");
    const specRunId = WorkflowBoardStageRunId.make("spec-run");
    const specThreadId = ThreadId.make("spec-thread");
    const wireframeDetail = makeDetail({
      stageRuns: [
        {
          id: specRunId,
          stage: "spec",
          stableLaunchKey: "spec-run",
          status: "running",
          cardRevision: PositiveInt.make(1),
          runId: RunId.make("workflow-spec"),
          threadId: specThreadId,
          projectId: PROJECT_ID,
          workspaceStrategy: { type: "root" },
          worktreePath: null,
          branch: null,
          modelSelection: { instanceId: ProviderInstanceId.make("devReplay"), model: "dev-replay" },
          runtimeMode: "approval-required",
          interactionMode: "default",
          lastError: null,
          createdAt,
          updatedAt: createdAt,
          endedAt: null,
        },
      ],
      spec: {
        title: "UI Feature",
        brief: "Build settings screen",
        sourceType: "codebase",
        assistanceMode: "guided",
        intakeGoal: "change",
        intakeAnalysis: {
          suppliedDecisions: ["Core UI requirement supplied"],
          inferredDecisions: ["Detected package.json"],
          missingDecisions: ["Confirm layout density"],
          sourceDigest: "sha256:src-1",
        },
        acceptanceCriteria: [{ id: "AC-1", text: "Preview renders safely" }],
        constraints: [],
        sourceRefs: ["package.json"],
        wireframesIndex: WorkflowBoardArtifactKey.make("wireframes/index.html"),
        specDigest: "sha256:digest-wf",
        updatedAt: IsoDateTime.make("2026-11-24T00:01:00.000Z"),
      },
      wireframesIndex: WorkflowBoardArtifactKey.make("wireframes/index.html"),
      exploration: {
        roundIndex: NonNegativeInt.make(1),
        pendingRoundPrompt: false,
        paused: false,
        unresolvedIds: ["DEC-1", "DEC-2", "DEC-3", "DEC-4"],
        decisions: [
          {
            id: "DEC-1",
            prompt: "Choose layout density",
            status: "unresolved",
            lastAction: null,
            answer: null,
            explanation: null,
            recommendation: "Use a spacious layout for touch targets",
            updatedAt: IsoDateTime.make("2026-11-24T00:01:00.000Z"),
          },
          ...["Choose accent contrast", "Choose empty state", "Choose offline recovery"].map(
            (prompt, index) => ({
              id: `DEC-${index + 2}`,
              prompt,
              status: "unresolved" as const,
              lastAction: null,
              answer: null,
              updatedAt: IsoDateTime.make("2026-11-24T00:01:00.000Z"),
            }),
          ),
        ],
      },
      challengeReceipt: {
        status: "in_progress",
        concerns: [
          {
            id: "CON-1",
            summary: "Verify sandbox isolation",
            whyMatters: "Prevents session access",
            evidence: "BrowserDocumentFrame.tsx",
            assumption: "Opaque null origin",
            disposition: "unresolved",
            answer: null,
            reason: null,
          },
        ],
        synthesisCount: NonNegativeInt.make(0),
        specDigest: "sha256:digest-wf",
        interviewDigest: null,
        manualFallback: null,
        updatedAt: IsoDateTime.make("2026-11-24T00:01:00.000Z"),
      },
    });

    setup({
      search: { stage: "spec", card: CARD_1 },
      projectProductWorkflowVersion: 11,
      decisionDelegations: {
        cardId: CARD_1,
        stageRunId: specRunId,
        threadId: specThreadId,
        cardRevision: NonNegativeInt.make(1),
        eligibleSessions: [{ sessionId: "agent-session", label: "Scoped Spec agent" }],
        sessionsTruncated: false,
        grants: [],
        grantsTruncated: false,
      },
      snapshot: {
        projectId: PROJECT_ID,
        revision: NonNegativeInt.make(1),
        cards: [makeSummary({ cardId: CARD_1, title: "UI Feature", stage: "spec" })],
        generatedAt: IsoDateTime.make("2026-11-24T00:01:00.000Z"),
      },
      cardDetail: wireframeDetail,
      artifact: {
        cardId: CARD_1,
        key: WorkflowBoardArtifactKey.make("wireframes/index.html"),
        kind: "wireframes",
        relativePath: WorkflowBoardArtifactKey.make("wireframes/index.html"),
        digest: "sha256:html-1",
        content: "<!doctype html><html><body><h1>Mock Wireframe</h1></body></html>",
        revision: PositiveInt.make(1),
        updatedAt: IsoDateTime.make("2026-11-24T00:01:00.000Z"),
      },
    });
    return { wireframeDetail, specRunId, specThreadId };
  }

  it("delegates a Spec recommendation and records its investigated follow-up", async () => {
    const { specRunId } = setupSpecExploration();
    await using _desktop = await desktop();
    await using screen = await render(<WorkflowBoardPage />);

    expect(state.requestedQueryKinds.has("decisionDelegations")).toBe(false);
    const delegation = screen.getByText("Delegate a recorded recommendation", { exact: true });
    await delegation.click();
    const grantButton = screen.getByRole("button", { name: "Delegate this exact recommendation" });
    await expect.element(grantButton).toBeDisabled();
    await screen.getByRole("combobox", { name: "Eligible Spec session" }).click();
    await browserPage.getByRole("option", { name: /Scoped Spec agent/ }).click();
    await grantButton.click();
    expect(
      state.calls.find(([label]) => label === "workflow decision delegation")?.[1],
    ).toMatchObject({
      type: "grant",
      cardId: CARD_1,
      decisionId: "DEC-1",
      expectedRevision: 1,
      expectedRecommendation: "Use a spacious layout for touch targets",
      stageRunId: specRunId,
      granteeSessionId: "agent-session",
    });
    await screen.rerender(<WorkflowBoardPage />);
    await screen.getByText("DEC-1 · Pending", { exact: true }).click();
    await screen.getByRole("button", { name: "Revoke delegation" }).click();
    expect(
      state.calls.findLast(([label]) => label === "workflow decision delegation")?.[1],
    ).toMatchObject({
      type: "revoke",
      cardId: CARD_1,
      grantId: "grant-spec-1",
      grantVersion: 1,
    });
    await screen.rerender(<WorkflowBoardPage />);
    await expect.element(screen.getByText("DEC-1 · Revoked", { exact: true })).toBeVisible();
    await delegation.click();

    const followup = screen.getByText("Uncertainty and follow-up", { exact: true }).first();
    await followup.click();
    await screen.getByRole("combobox", { name: "Follow-up disposition" }).click();
    await browserPage.getByRole("option", { name: "Investigation", exact: true }).click();
    await screen.getByRole("textbox", { name: "Accountable owner" }).fill("Design reviewer");
    await screen
      .getByRole("textbox", { name: "Revisit condition" })
      .fill("After the touch-target trial");
    await screen
      .getByRole("textbox", { name: "Investigation method" })
      .fill("Try both layouts with touch input");
    await screen
      .getByRole("textbox", { name: "Expected observation" })
      .fill("Both layouts remain operable");
    await screen
      .getByRole("textbox", { name: "Decision criterion" })
      .fill("Choose the layout with fewer missed touches");
    await screen.getByRole("button", { name: "Record investigation outcome" }).click();
    await screen
      .getByRole("textbox", { name: "Recorded investigation observation" })
      .fill("Both layouts were operable; spacious had fewer missed touches.");
    await screen
      .getByRole("textbox", { name: "Observation limitations" })
      .fill("Only a single phone was tested.");
    await screen.getByRole("button", { name: "Save unresolved follow-up" }).click();
    expect(
      state.calls.findLast(([label]) => label === "record decision follow-up")?.[1],
    ).toMatchObject({
      cardId: CARD_1,
      decisionId: "DEC-1",
      expectedRevision: 1,
      followup: {
        kind: "investigation",
        owner: "Design reviewer",
        revisitWhen: "After the touch-target trial",
        investigation: { outcome: { limitations: "Only a single phone was tested." } },
      },
    });
    await screen.rerender(<WorkflowBoardPage />);
    if (!followup.element().closest("details")?.open) await followup.click();
    await expect
      .element(screen.getByRole("textbox", { name: "Recorded investigation observation" }))
      .toHaveValue("Both layouts were operable; spacious had fewer missed touches.");
  });

  it("supports M2 Spec exploration, sandboxed wireframe preview, and non-UI clear", async () => {
    const { wireframeDetail } = setupSpecExploration();
    await using _desktop = await desktop();
    await using screen = await render(<WorkflowBoardPage />);

    // Brownfield intake scan rendered
    await expect.element(screen.getByText("Brownfield intake scan")).toBeVisible();
    await expect.element(screen.getByText("Detected package.json")).toBeVisible();

    // Sandboxed wireframe iframe strictly uses allow-scripts allow-forms without allow-same-origin
    await vi.waitFor(() => {
      const iframe = screen.container.querySelector("iframe");
      expect(iframe).not.toBeNull();
      expect(iframe?.getAttribute("sandbox")).toBe("allow-scripts allow-forms");
    });

    // Preserve active History tab across revision bump (key={cardId})
    await screen.getByRole("tab", { name: /History/ }).click();
    await expect.element(screen.getByText("Revision ledger")).toBeVisible();
    state.cardDetail = { ...wireframeDetail, revision: PositiveInt.make(2) };
    await screen.rerender(<WorkflowBoardPage />);
    await expect.element(screen.getByText("Revision ledger")).toBeVisible();

    await screen.getByRole("tab", { name: "Spec" }).click();

    await screen.getByRole("button", { name: "Next decisions" }).click();
    await expect.element(screen.getByText("Choose offline recovery")).toBeVisible();
    await screen.getByRole("button", { name: "Previous decisions" }).click();

    // Pause exploration preserves answers without approving
    await screen.getByRole("button", { name: "Pause" }).click();
    await vi.waitFor(() => {
      const pauseCall = state.calls.find(([label]) => label === "workflow board explore step");
      expect(pauseCall).toBeDefined();
      expect(pauseCall![1]).toMatchObject({ action: "pause" });
    });

    await screen.getByRole("button", { name: "Accept recommendation" }).click();
    await vi.waitFor(() => {
      const acceptCall = state.calls.findLast(([label]) => label === "workflow board explore step");
      expect(acceptCall?.[1]).toMatchObject({
        action: "step",
        expectedRevision: 2,
        answers: [
          {
            decisionId: "DEC-1",
            action: "edit",
            answer: "Use a spacious layout for touch targets",
          },
        ],
      });
    });

    // Skip wireframes (non-UI) sends wireframesIndex: null
    await screen.getByRole("button", { name: "Skip wireframes (non-UI)" }).click();
    await vi.waitFor(() => {
      const skipCall = state.calls.find(([label]) => label === "workflow board update spec");
      expect(skipCall).toBeDefined();
      expect(skipCall![1]).toMatchObject({ wireframesIndex: null });
    });
  });

  it("resolves Spec challenge concerns and gates the bounded manual fallback", async () => {
    const { wireframeDetail } = setupSpecExploration();
    await using _desktop = await desktop();
    await using screen = await render(<WorkflowBoardPage />);

    // Challenge response
    await screen.getByRole("combobox", { name: "Disposition for CON-1" }).click();
    await browserPage.getByRole("option", { name: "Answer" }).click();
    await screen
      .getByLabelText("Answer for CON-1")
      .fill("HtmlRenderDocument omits allow-same-origin.");
    await screen.getByRole("button", { name: "Save challenge responses" }).click();
    await vi.waitFor(() => {
      const resolveCall = state.calls.find(([label]) => label === "workflow board challenge step");
      expect(resolveCall).toBeDefined();
      expect(resolveCall![1]).toMatchObject({
        action: "resolve",
        answers: [
          {
            concernId: "CON-1",
            disposition: "answer",
            response: "HtmlRenderDocument omits allow-same-origin.",
          },
        ],
      });
    });

    // Manual 3-question fallback gating requires 0 unresolved concerns & exact "I acknowledge"
    state.cardDetail = {
      ...wireframeDetail,
      challengeReceipt: {
        ...wireframeDetail.challengeReceipt!,
        status: "resolved",
        concerns: [],
      },
    };
    await screen.rerender(<WorkflowBoardPage />);
    await screen.getByRole("button", { name: "Manual fallback" }).click();
    await expect
      .element(screen.getByRole("button", { name: "Submit manual fallback" }))
      .toBeDisabled();
    await screen.getByLabelText(/1\. What failure mode/).fill("Sandbox escape");
    await screen.getByLabelText(/2\. Which acceptance criteria/).fill("AC-1 iframe attribute");
    await screen.getByLabelText(/3\. How will Plan verification/).fill("Playwright assertion");
    await screen.getByLabelText(/to confirm manual challenge completion/).fill("I acknowledge");
    await expect
      .element(screen.getByRole("button", { name: "Submit manual fallback" }))
      .toBeEnabled();
    await screen.getByRole("button", { name: "Submit manual fallback" }).click();
    await vi.waitFor(() => {
      const manualCall = state.calls
        .filter(([label]) => label === "workflow board challenge step")
        .at(-1);
      expect(manualCall).toBeDefined();
      expect(manualCall![1]).toMatchObject({
        action: "manualFallback",
        acknowledgementToken: "I acknowledge",
        unresolvedConcernIds: [],
        answers: ["Sandbox escape", "AC-1 iframe attribute", "Playwright assertion"],
      });
    });
  });

  function setupPlanAuthoring() {
    const spec = makeDetail().spec;
    const applicability = "The selected checkout has no board feature.";
    const planDetail = makeDetail({
      spec: {
        ...spec,
        acceptanceCriteria: spec.acceptanceCriteria.map((criterion) => ({
          ...criterion,
          notApplicableWhen: applicability,
        })),
      },
      revision: PositiveInt.make(4),
      stage: "plan",
      specApprovedRevision: PositiveInt.make(3),
      specApprovalStatus: "valid",
      specApproval: {
        id: WorkflowBoardApprovalId.make("appr-1"),
        gate: "spec",
        status: "valid",
        revision: PositiveInt.make(3),
        artifactDigest: "sha256:digest-1",
        specDigest: "sha256:digest-1",
        wireframesDigest: null,
        approvedAt: IsoDateTime.make("2026-11-24T00:02:00.000Z"),
        approvedBy: "client",
      },
      planApprovalStatus: "stale",
      planApproval: {
        id: WorkflowBoardApprovalId.make("appr-plan-stale"),
        gate: "plan",
        status: "stale",
        revision: PositiveInt.make(3),
        artifactDigest: "sha256:plan-0",
        specDigest: "sha256:digest-1",
        wireframesDigest: null,
        planDigest: "sha256:plan-0",
        approvedAt: IsoDateTime.make("2026-11-24T00:02:30.000Z"),
        approvedBy: "client",
      },
      plan: {
        lenses: [
          { lens: "ux", applicable: false, reason: "CLI only" },
          { lens: "functional", applicable: true, summary: "Covers AC-1" },
          { lens: "architecture", applicable: true, summary: "Modular handlers" },
          { lens: "quality", applicable: true, summary: "Automated suite" },
          { lens: "infrastructure", applicable: false, reason: "Local SQLite" },
          { lens: "delivery", applicable: true, summary: "Single task" },
        ],
        alternatives: [
          { id: "alt-1", title: "Direct", summary: "Simple path", tradeoffs: "Low risk" },
          { id: "alt-2", title: "Layered", summary: "Extra adapter", tradeoffs: "Higher cost" },
        ],
        alternativesRevisionCount: NonNegativeInt.make(0),
        selectedAlternativeId: "alt-1",
        selectionRationale: "Lower complexity and minimal surface area.",
        strategy: "outcomes",
        strategyRationale: null,
        strategyMetadata: null,
        granularity: "balanced",
        tasks: [
          {
            taskId: "TSK-01",
            title: "Implement core",
            filesAllowed: [
              WorkflowBoardNonGitArtifactKey.make("src/core.ts"),
              WorkflowBoardNonGitArtifactKey.make("src/core.test.ts"),
            ],
            testingMethod: "test-first",
            verificationCommands: [["vp", "test", "run"]],
          },
        ],
        checks: [{ id: "CHK-01", argv: ["vp", "test", "run"] }],
        acMappings: [{ criterionId: "AC-1", method: "automated", checkIds: ["CHK-01"] }],
        planDigest: "sha256:plan-1",
        tasksDigest: "sha256:tasks-1",
        updatedAt: IsoDateTime.make("2026-11-24T00:03:00.000Z"),
      },
    });

    setup({
      search: { stage: "plan", card: CARD_1 },
      projectProductWorkflowVersion: 21,
      snapshot: {
        projectId: PROJECT_ID,
        revision: NonNegativeInt.make(4),
        cards: [
          makeSummary({
            cardId: CARD_1,
            title: "Feature A",
            stage: "plan",
            specApprovalStatus: "valid",
            planApprovalStatus: "stale",
          }),
        ],
        generatedAt: IsoDateTime.make("2026-11-24T00:03:00.000Z"),
      },
      cardDetail: planDetail,
    });
    const authoredMapping: NonNullable<WorkflowBoardUpdatePlanInput["acMappings"]>[number] = {
      criterionId: "AC-1",
      method: "automated",
      checkIds: ["CHK-01"],
      acceptanceProcedure: {
        id: "PROC-1",
        procedure: "Run the core test suite",
        expectedObservation: { kind: "stdoutEquals", text: "ready\ncomplete\n" },
        phase: "preDelivery",
        boundary: "real",
        fixtures: [],
        applicabilityCondition: applicability,
      },
    };
    return { applicability, authoredMapping, planDetail };
  }

  it("authors Plan acceptance procedures and ordered test evidence against the current revision", async () => {
    const { applicability, authoredMapping, planDetail } = setupPlanAuthoring();
    await using _desktop = await desktop();
    await using screen = await render(<WorkflowBoardPage />);

    await expect.element(screen.getByText("Plan-only edit preserves Spec approval")).toBeVisible();
    await expect.element(screen.getByText("Plan approval is stale")).toBeVisible();

    await screen.getByRole("button", { name: "Add acceptance procedure" }).click();
    state.cardDetail = { ...planDetail, revision: PositiveInt.make(5) };
    await screen.rerender(<WorkflowBoardPage />);
    await expect.element(screen.getByText("Newer server revision available")).toBeVisible();
    await expect
      .element(screen.getByLabelText("Applicability condition"))
      .toHaveValue(applicability);
    await expect.element(screen.getByRole("button", { name: "Save plan" })).toBeDisabled();
    await screen.getByRole("button", { name: "Reset to server" }).click();
    await screen.getByRole("button", { name: "Add acceptance procedure" }).click();
    await expect
      .element(screen.getByLabelText("Applicability condition"))
      .toHaveValue(applicability);
    await screen.getByLabelText("Procedure ID").fill("PROC-1");
    await screen.getByLabelText("Acceptance procedure steps").fill("Run the core test suite");
    await screen.getByRole("combobox", { name: "Expected observation type" }).click();
    await expect
      .element(browserPage.getByRole("option", { name: "Exact stdout" }))
      .not.toBeInTheDocument();
    await expect
      .element(browserPage.getByRole("option", { name: "Check and human observation" }))
      .not.toBeInTheDocument();
    await browserPage.getByRole("option", { name: "Exit code zero" }).click();
    state.projectProductWorkflowVersion = 22;
    await screen.rerender(<WorkflowBoardPage />);
    await screen.getByRole("combobox", { name: "Expected observation type" }).click();
    await browserPage.getByRole("option", { name: "Exact stdout" }).click();
    await screen.getByRole("textbox", { name: /^Exact stdout/ }).fill("ready\ncomplete\n");
    await expect.element(screen.getByLabelText("Behavior to test")).not.toBeInTheDocument();
    state.projectProductWorkflowVersion = 23;
    await screen.rerender(<WorkflowBoardPage />);
    await screen.getByLabelText("Behavior to test").fill("Preserve the approved task boundary");
    await screen
      .getByLabelText("Test interface")
      .fill("Task service command and persisted receipt");
    await screen
      .getByLabelText("Testing limitations")
      .fill("External devices are outside this task");
    const requireOrder = screen.getByRole("button", {
      name: "Require ordered native check evidence",
    });
    await expect.element(requireOrder).not.toBeInTheDocument();
    state.projectProductWorkflowVersion = 29;
    await screen.rerender(<WorkflowBoardPage />);
    await requireOrder.click();
    await screen.getByLabelText("Test files (one per line)").fill("src/core.test.ts");
    await screen.getByLabelText("Implementation files (one per line)").fill("src/core.ts");

    await screen
      .getByRole("textbox", {
        name: "Task 1 required output files (one worktree-relative path per line)",
      })
      .fill("src/core.ts");
    await screen.getByLabelText("Task 1 changed nonempty output files").fill("src/core.ts");
    await screen.getByRole("button", { name: "Save plan" }).click();
    await vi.waitFor(() => {
      const savePlanCall = state.calls.find(([label]) => label === "workflow board update plan");
      expect(savePlanCall).toBeDefined();
      expect(savePlanCall![1]).toMatchObject({
        expectedRevision: 5,
        selectedAlternativeId: "alt-1",
        selectionRationale: "Lower complexity and minimal surface area.",
        strategy: "outcomes",
        granularity: "balanced",
        tasks: [
          expect.objectContaining({
            taskId: "TSK-01",
            testingIntent: {
              behavior: "Preserve the approved task boundary",
              testInterface: "Task service command and persisted receipt",
              orderEvidence: {
                checkId: "CHK-01",
                testPaths: ["src/core.test.ts"],
                implementationPaths: ["src/core.ts"],
              },
            },
            testingLimitations: "External devices are outside this task",
            expectedArtifacts: ["src/core.ts"],
            requiredOutputs: [{ path: "src/core.ts", change: "newOrChanged", content: "nonempty" }],
          }),
        ],
        acMappings: [authoredMapping],
      });
    });
  });

  it("moves an acceptance procedure into the method catalog before approving the Plan", async () => {
    const { authoredMapping, planDetail } = setupPlanAuthoring();
    state.cardDetail = {
      ...planDetail,
      plan: { ...planDetail.plan!, acMappings: [authoredMapping] },
    };
    state.projectProductWorkflowVersion = 25;
    await using _desktop = await desktop();
    await using screen = await render(<WorkflowBoardPage />);
    await screen.getByRole("button", { name: "Use method catalog" }).click();
    await screen.getByLabelText("Method ID", { exact: true }).fill("automated-core");
    await screen.getByRole("checkbox", { name: "TSK-01: Implement core" }).click();
    await screen.getByRole("combobox", { name: "Expected observation type" }).click();
    await browserPage.getByRole("option", { name: "Check and human observation" }).click();
    await screen
      .getByRole("textbox", { name: "Expected observation", exact: true })
      .fill("The saved task is visible after reload.");
    await screen.getByRole("button", { name: "Save plan" }).click();
    await vi.waitFor(() => {
      const catalogSave = state.calls
        .filter(([label]) => label === "workflow board update plan")
        .at(-1);
      expect(catalogSave?.[1]).toMatchObject({
        acceptanceMethodCatalog: [
          {
            criterionId: "AC-1",
            methods: [
              {
                id: "automated-core",
                kind: "integrationCheck",
                mapping: {
                  criterionId: "AC-1",
                  checkIds: ["CHK-01"],
                  acceptanceProcedure: {
                    expectedObservation: {
                      kind: "checkObservation",
                      text: "The saved task is visible after reload.",
                    },
                  },
                },
              },
            ],
          },
        ],
      });
    });
    expect(state.calls.some(([label]) => label === "workflow board select acceptance method")).toBe(
      false,
    );
    await screen.getByRole("button", { name: "Approve plan" }).click();
    await vi.waitFor(() => {
      expect(state.calls.some(([label]) => label === "workflow board approve plan")).toBe(true);
    });
  });

  it("saves single-field external evidence and a renamed alternative, and rejects an empty check ID", async () => {
    const { planDetail } = setupPlanAuthoring();
    // Single-field external AC mappings (externalRef-only and externalSource-only), renamed selected alternative ID, and empty check.id guard
    const twoCriteriaPlanDetail = makeDetail({
      ...planDetail,
      spec: {
        ...planDetail.spec,
        acceptanceCriteria: [
          { id: "AC-1", text: "First criterion" },
          { id: "AC-2", text: "Second criterion" },
        ],
      },
      plan: {
        ...planDetail.plan!,
        acMappings: [
          { criterionId: "AC-1", method: "automated", checkIds: ["CHK-01"] },
          { criterionId: "AC-2", method: "automated", checkIds: ["CHK-01"] },
        ],
      },
    });
    state.cardDetail = twoCriteriaPlanDetail;
    state.projectProductWorkflowVersion = 25;
    await using _desktop = await desktop();
    await using screen = await render(<WorkflowBoardPage />);

    await screen.getByLabelText("Evidence method for AC-1").click();
    await browserPage.getByRole("option", { name: "External" }).click();
    await screen.getByLabelText("External reference for AC-1").fill("JIRA-42");

    await screen.getByLabelText("Evidence method for AC-2").click();
    await browserPage.getByRole("option", { name: "External" }).click();
    await screen.getByLabelText("External source for AC-2").fill("GitHub Actions");

    // Rename selected Alternative 1 ID and verify selectedAlternativeId stays synchronized
    await screen.getByLabelText("Alternative 1 ID").fill("alt-1-renamed");

    // Clearing Check 1 ID surfaces inline alert and blocks Save plan pre-submit
    await screen.getByLabelText("Check 1 ID").fill("");
    await expect.element(screen.getByText("Check ID cannot be empty.")).toBeVisible();
    await screen.getByRole("button", { name: "Save plan" }).click();
    await expect
      .element(screen.getByText("Every planned check requires a non-empty ID."))
      .toBeVisible();
    expect(state.calls).toHaveLength(0);

    // Restore Check 1 ID and confirm single-field external mappings + renamed selectedAlternativeId save cleanly
    await screen.getByLabelText("Check 1 ID").fill("CHK-01");
    await screen.getByRole("button", { name: "Save plan" }).click();
    await vi.waitFor(() => {
      const savePlanCall = state.calls.find(([label]) => label === "workflow board update plan");
      expect(savePlanCall).toBeDefined();
      expect(savePlanCall![1]).toMatchObject({
        selectedAlternativeId: "alt-1-renamed",
        acMappings: [
          { criterionId: "AC-1", method: "external", externalRef: "JIRA-42" },
          { criterionId: "AC-2", method: "external", externalSource: "GitHub Actions" },
        ],
      });
      const payload = savePlanCall![1] as {
        readonly acMappings: ReadonlyArray<Record<string, unknown>>;
      };
      expect("externalSource" in payload.acMappings[0]!).toBe(false);
      expect("externalRef" in payload.acMappings[1]!).toBe(false);
    });
  });

  it("moves a Plan card by button, keyboard, and drag", async () => {
    setupPlanAuthoring();
    // Overview button, keyboard, and pointer drag parity
    state.search = {};
    state.snapshot = {
      projectId: PROJECT_ID,
      revision: NonNegativeInt.make(5),
      cards: [
        makeSummary({
          cardId: CARD_1,
          title: "Feature A",
          stage: "plan",
          specApprovalStatus: "valid",
        }),
      ],
      generatedAt: IsoDateTime.make("2026-11-24T00:04:00.000Z"),
    };
    await using _desktop = await desktop();
    await using screen = await render(<WorkflowBoardPage />);

    // Button parity: Return opens TransitionDialog and submits returnForRevision
    await screen.getByRole("button", { name: "Return Feature A for revision" }).click();
    await expect.element(browserPage.getByRole("alertdialog")).toBeVisible();
    await browserPage.getByLabelText("Reason for revision").fill("Tighten acceptance criteria");
    await browserPage.getByRole("button", { name: "Confirm return for revision" }).click();
    await vi.waitFor(() => {
      const returnCall = state.calls.find(
        ([label]) => label === "workflow board return for revision",
      );
      expect(returnCall).toBeDefined();
      expect(returnCall![1]).toMatchObject({
        cardId: CARD_1,
        targetStage: "spec",
        reason: "Tighten acceptance criteria",
      });
    });

    // Keyboard parity: Alt+ArrowRight triggers Approve plan confirmation dialog
    state.search = {};
    state.calls = [];
    await screen.rerender(<WorkflowBoardPage />);
    const cardButton = screen.container.querySelector<HTMLElement>(
      `[data-board-card-id="${CARD_1}"] button:not([data-board-drag-handle])`,
    )!;
    cardButton.focus();
    await userEvent.keyboard("{Alt>}{ArrowRight}{/Alt}");
    await expect.element(browserPage.getByRole("alertdialog")).toBeVisible();
    await expect.element(browserPage.getByText("Approve plan and move to Execute")).toBeVisible();
    await browserPage.getByRole("button", { name: "Confirm plan approval" }).click();
    await vi.waitFor(() => {
      expect(state.calls.some(([label]) => label === "workflow board approve plan")).toBe(true);
    });

    // Pointer drag parity: drag card across columns to Execute column
    state.search = {};
    state.calls = [];
    await screen.rerender(<WorkflowBoardPage />);
    const dragHandle = screen.container.querySelector<HTMLElement>(
      `[data-board-drag-handle="${CARD_1}"]`,
    )!;
    const executeColumn = screen.container.querySelector<HTMLElement>(
      '[data-board-stage-column="execute"]',
    )!;
    const startRect = dragHandle.getBoundingClientRect();
    const endRect = executeColumn.getBoundingClientRect();
    const startX = startRect.left + startRect.width / 2;
    const startY = startRect.top + startRect.height / 2;
    const endX = endRect.left + endRect.width / 2;
    const endY = endRect.top + 40;
    const pointer = (type: string, x: number, y: number) =>
      new PointerEvent(type, {
        bubbles: true,
        cancelable: true,
        pointerId: 1,
        isPrimary: true,
        button: 0,
        buttons: type === "pointerup" ? 0 : 1,
        clientX: x,
        clientY: y,
      });
    using _release = {
      [Symbol.dispose]: () => document.dispatchEvent(pointer("pointerup", endX, endY)),
    };
    dragHandle.dispatchEvent(pointer("pointerdown", startX, startY));
    document.dispatchEvent(pointer("pointermove", startX + 20, startY));
    await vi.waitFor(() => {
      expect(
        screen.container.querySelector(`[data-board-card-id="${CARD_1}"]`)?.className ?? "",
      ).toContain("opacity-50");
    });
    document.dispatchEvent(pointer("pointermove", endX, endY));
    await vi.waitFor(() => {
      expect(executeColumn.className).toContain("border-primary");
    });
    document.dispatchEvent(pointer("pointerup", endX, endY));
    await expect.element(browserPage.getByRole("alertdialog")).toBeVisible();
    // dnd-kit swallows clicks for 50 ms after a drop, which can include the one on Cancel.
    const clicked = vi.fn();
    dragHandle.addEventListener("click", clicked, { once: true });
    await vi.waitFor(() => {
      dragHandle.click();
      expect(clicked).toHaveBeenCalled();
    });
    await browserPage.getByRole("button", { name: "Cancel" }).click();
    await expect.element(browserPage.getByRole("alertdialog")).not.toBeInTheDocument();
    expect(state.calls).toHaveLength(0);

    // Releasing drag inside the card's own source column cancels cleanly without opening dialog
    const planColumn = screen.container.querySelector<HTMLElement>(
      '[data-board-stage-column="plan"]',
    )!;
    const planRect = planColumn.getBoundingClientRect();
    const insidePlanX = planRect.left + planRect.width / 2;
    const insidePlanY = planRect.top + 40;
    dragHandle.dispatchEvent(pointer("pointerdown", startX, startY));
    document.dispatchEvent(pointer("pointermove", startX + 20, startY));
    await vi.waitFor(() => {
      expect(
        screen.container.querySelector(`[data-board-card-id="${CARD_1}"]`)?.className ?? "",
      ).toContain("opacity-50");
    });
    document.dispatchEvent(pointer("pointermove", insidePlanX, insidePlanY));
    document.dispatchEvent(pointer("pointerup", insidePlanX, insidePlanY));
    await expect.element(browserPage.getByRole("alertdialog")).not.toBeInTheDocument();
    expect(state.calls).toHaveLength(0);
  });

  it("authors an exact risk probe exit check and explicitly removes it from the Plan", async () => {
    const check = { id: "CHK-PROBE", argv: ["node", "probe.mjs"] as [string, ...string[]] };
    const detail = makeDetail({
      stage: "plan",
      specApprovalStatus: "valid",
      plan: {
        lenses: [],
        alternatives: [],
        alternativesRevisionCount: NonNegativeInt.make(0),
        selectedAlternativeId: null,
        selectionRationale: null,
        strategy: "risk-first",
        strategyRationale: null,
        strategyMetadata: {
          uncertainty: "Can the storage upgrade preserve active sessions?",
          probeTaskId: "TSK-PROBE",
        },
        granularity: "balanced",
        checks: [check, { id: "CHK-UNRELATED", argv: ["node", "different.mjs"] }],
        tasks: [
          {
            taskId: "TSK-PROBE",
            title: "Probe session storage",
            filesAllowed: [WorkflowBoardNonGitArtifactKey.make("probe.mjs")],
            testingMethod: "existing-checks",
            verificationCommands: [check.argv],
          },
          {
            taskId: "TSK-DEPENDENT",
            title: "Migrate active sessions",
            filesAllowed: [WorkflowBoardNonGitArtifactKey.make("src/session.ts")],
            testingMethod: "test-first",
            blockedBy: ["TSK-PROBE"],
          },
        ],
        acMappings: [],
        planDigest: null,
        tasksDigest: null,
        updatedAt: IsoDateTime.make("2026-11-27T16:00:00Z"),
      },
    });
    setup({
      projectProductWorkflowVersion: 31,
      search: { stage: "plan", card: CARD_1 },
      cardDetail: detail,
      snapshot: {
        projectId: PROJECT_ID,
        revision: NonNegativeInt.make(1),
        generatedAt: detail.updatedAt,
        cards: [
          makeSummary({
            cardId: CARD_1,
            title: "Session storage",
            stage: "plan",
            specApprovalStatus: "valid",
          }),
        ],
      },
    });
    await using screen = await render(<WorkflowBoardPage />);
    await expect
      .element(screen.getByRole("group", { name: "Probe exit criterion" }))
      .not.toBeInTheDocument();
    state.projectProductWorkflowVersion = 32;
    await screen.rerender(<WorkflowBoardPage />);
    await screen.getByRole("combobox", { name: "Probe exit check" }).click();
    await expect
      .element(browserPage.getByRole("option", { name: "CHK-UNRELATED" }))
      .not.toBeInTheDocument();
    await browserPage.getByRole("option", { name: "CHK-PROBE" }).click();
    await screen.getByRole("checkbox", { name: "TSK-DEPENDENT · Migrate active sessions" }).click();
    await screen.getByRole("button", { name: "Save plan" }).click();
    const save = state.calls.find(
      ([name]) => name === "workflow board update plan",
    )?.[1] as WorkflowBoardUpdatePlanInput;
    expect(save.strategyMetadata).toMatchObject({
      probeTaskId: "TSK-PROBE",
      dependentTaskIds: ["TSK-DEPENDENT"],
      probeExitCriterion: { checkId: "CHK-PROBE", expectedExitCode: 0 },
    });
    state.cardDetail = {
      ...detail,
      plan: { ...detail.plan!, strategyMetadata: save.strategyMetadata ?? null },
    };
    await screen.rerender(<WorkflowBoardPage />);
    await screen.getByRole("button", { name: "Remove probe exit check" }).click();
    await screen.getByRole("button", { name: "Save plan" }).click();
    expect(
      state.calls.findLast(([name]) => name === "workflow board update plan")?.[1],
    ).toMatchObject({
      strategyMetadata: { probeExitCriterion: null },
    });
  });

  it("binds exact expand-contract retirement evidence to its named migration tasks", async () => {
    const checks: [WorkflowBoardPlannedCheck, WorkflowBoardPlannedCheck] = [
      { id: "CHK-COMPAT", argv: ["node", "compat.mjs"] },
      { id: "CHK-TRANSITION", argv: ["node", "transition.mjs"] },
    ];
    const prerequisites = [{ path: "prep/cutover.md", digest: `sha256:${"c".repeat(64)}` }];
    const detail = makeDetail({
      stage: "plan",
      specApprovalStatus: "valid",
      plan: {
        lenses: [],
        alternatives: [],
        alternativesRevisionCount: NonNegativeInt.make(0),
        selectedAlternativeId: null,
        selectionRationale: null,
        strategy: "expand-contract",
        strategyRationale: null,
        strategyMetadata: {
          compatibilityWindow: "Support both versions",
          transitionStep: "Move active sessions",
          retirementPrereq: "Confirm the older readers are gone",
        },
        granularity: "balanced",
        checks,
        tasks: [
          {
            taskId: "TSK-COMPAT",
            title: "Support both versions",
            filesAllowed: [WorkflowBoardNonGitArtifactKey.make("compat.mjs")],
            testingMethod: "existing-checks",
            verificationCommands: [checks[0].argv],
          },
          {
            taskId: "TSK-TRANSITION",
            title: "Move sessions",
            filesAllowed: [WorkflowBoardNonGitArtifactKey.make("transition.mjs")],
            testingMethod: "existing-checks",
            verificationCommands: [checks[1].argv],
          },
          {
            taskId: "TSK-RETIRE",
            title: "Retire the older reader",
            filesAllowed: [WorkflowBoardNonGitArtifactKey.make("src/legacy.ts")],
            testingMethod: "existing-checks",
          },
        ],
        acMappings: [],
        planDigest: null,
        tasksDigest: null,
        updatedAt: IsoDateTime.make("2026-11-27T16:00:00Z"),
      },
    });
    setup({
      projectProductWorkflowVersion: 32,
      search: { stage: "plan", card: CARD_1 },
      cardDetail: detail,
      snapshot: {
        projectId: PROJECT_ID,
        revision: NonNegativeInt.make(1),
        generatedAt: detail.updatedAt,
        cards: [
          makeSummary({
            cardId: CARD_1,
            title: "Session migration",
            stage: "plan",
            specApprovalStatus: "valid",
          }),
        ],
      },
      designSourceInspection: {
        projectId: PROJECT_ID,
        cardId: CARD_1,
        sources: prerequisites,
        limitations: [],
      },
    });
    await using screen = await render(<WorkflowBoardPage />);
    const enable = screen.getByRole("button", { name: "Require retirement evidence" });
    await expect.element(enable).not.toBeInTheDocument();
    state.projectProductWorkflowVersion = 33;
    await screen.rerender(<WorkflowBoardPage />);
    await enable.click();
    const gate = screen.getByRole("group", { name: "Retirement evidence" });
    for (const [task, role] of [
      ["TSK-COMPAT", "Compatibility"],
      ["TSK-TRANSITION", "Transition"],
      ["TSK-RETIRE", "Retirement"],
    ] as const) {
      await gate.getByRole("combobox", { name: `Migration role for ${task}` }).click();
      await browserPage.getByRole("option", { name: role, exact: true }).click();
    }
    await gate.getByRole("combobox", { name: "Evidence check for TSK-COMPAT" }).click();
    await expect
      .element(browserPage.getByRole("option", { name: "CHK-TRANSITION" }))
      .not.toBeInTheDocument();
    await browserPage.getByRole("option", { name: "CHK-COMPAT" }).click();
    await gate.getByRole("combobox", { name: "Evidence check for TSK-TRANSITION" }).click();
    await browserPage.getByRole("option", { name: "CHK-TRANSITION" }).click();
    await gate.getByLabelText("Workspace source paths (one per line)").fill("prep/cutover.md");
    await gate.getByRole("button", { name: "Inspect sources" }).click();
    await gate.getByRole("button", { name: "Use inspected sources" }).click();
    await screen.getByRole("button", { name: "Save plan" }).click();
    expect(state.calls.find(([name]) => name === "workflow board update plan")?.[1]).toMatchObject({
      strategyMetadata: {
        compatibilityTaskIds: ["TSK-COMPAT"],
        transitionTaskIds: ["TSK-TRANSITION"],
        retirementTaskIds: ["TSK-RETIRE"],
        prerequisiteEvidencePaths: ["prep/cutover.md"],
        retirementGate: {
          taskChecks: [
            { taskId: "TSK-COMPAT", checkId: "CHK-COMPAT", expectedExitCode: 0 },
            { taskId: "TSK-TRANSITION", checkId: "CHK-TRANSITION", expectedExitCode: 0 },
          ],
          prerequisiteInputs: prerequisites,
        },
      },
    });
  });

  it("authors exclusive resources only on Plan save and clears the declaration explicitly", async () => {
    const detail = makeDetail({
      stage: "plan",
      specApprovalStatus: "valid",
      plan: {
        lenses: [],
        alternatives: [],
        alternativesRevisionCount: NonNegativeInt.make(0),
        selectedAlternativeId: null,
        selectionRationale: null,
        strategy: "outcomes",
        strategyRationale: null,
        strategyMetadata: null,
        granularity: "balanced",
        tasks: [
          {
            taskId: "TSK-A",
            title: "Schema owner",
            filesAllowed: [WorkflowBoardNonGitArtifactKey.make("src/a.ts")],
            testingMethod: "existing-checks",
          },
          {
            taskId: "TSK-B",
            title: "Database consumer",
            filesAllowed: [WorkflowBoardNonGitArtifactKey.make("src/b.ts")],
            testingMethod: "existing-checks",
          },
        ],
        checks: [],
        acMappings: [],
        planDigest: null,
        tasksDigest: null,
        updatedAt: IsoDateTime.make("2026-11-27T16:00:00Z"),
        exclusiveResources: [{ taskId: "TSK-A", kind: "port", key: "tcp:5432" }],
      },
    });
    setup({
      search: { stage: "plan", card: CARD_1 },
      projectProductWorkflowVersion: 50,
      cardDetail: detail,
      snapshot: {
        projectId: PROJECT_ID,
        revision: NonNegativeInt.make(1),
        generatedAt: detail.updatedAt,
        cards: [makeSummary({ cardId: CARD_1, title: detail.title, stage: "plan" })],
      },
    });
    await using screen = await render(<WorkflowBoardPage />);
    await screen.getByRole("button", { name: "Save plan" }).click();
    expect(
      state.calls.findLast(([name]) => name === "workflow board update plan")?.[1],
    ).not.toHaveProperty("exclusiveResources");
    state.projectProductWorkflowVersion = 51;
    await screen.rerender(<WorkflowBoardPage />);
    const resources = screen.getByRole("group", { name: "Exclusive resources" });
    await expect.element(resources).toBeVisible();
    await resources.getByRole("textbox", { name: "Resource key 1" }).fill("tcp:05432");
    await screen.getByRole("button", { name: "Save plan" }).click();
    expect(state.calls.filter(([name]) => name === "workflow board update plan")).toHaveLength(1);
    await resources.getByRole("textbox", { name: "Resource key 1" }).fill("tcp:5432");
    await resources.getByRole("button", { name: "Add resource" }).click();
    await resources.getByRole("textbox", { name: "Resource key 2" }).fill("service-main");
    await resources.getByRole("combobox", { name: "Resource task 2" }).click();
    await browserPage.getByRole("option", { name: /TSK-B/ }).click();
    await resources.getByRole("combobox", { name: "Resource kind 2" }).click();
    await browserPage.getByRole("option", { name: "Database", exact: true }).click();
    expect(state.calls.filter(([name]) => name === "workflow board update plan")).toHaveLength(1);
    await screen.getByRole("button", { name: "Save plan" }).click();
    const declarations = [
      { taskId: "TSK-A", kind: "port" as const, key: "tcp:5432" },
      { taskId: "TSK-B", kind: "database" as const, key: "service-main" },
    ];
    expect(
      state.calls.findLast(([name]) => name === "workflow board update plan")?.[1],
    ).toMatchObject({ exclusiveResources: declarations });
    state.cardDetail = { ...detail, plan: { ...detail.plan!, exclusiveResources: declarations } };
    await screen.rerender(<WorkflowBoardPage />);
    await resources.getByRole("button", { name: "Remove resource 1" }).click();
    await resources.getByRole("button", { name: "Remove resource 1" }).click();
    await screen.getByRole("button", { name: "Save plan" }).click();
    expect(
      state.calls.findLast(([name]) => name === "workflow board update plan")?.[1],
    ).toMatchObject({ exclusiveResources: [] });
  });

  it("binds one inspected read-only Check input and clears it explicitly", async () => {
    const candidate = { path: "verification/sample.py", digest: `sha256:${"c".repeat(64)}` };
    const detail = makeDetail({
      stage: "plan",
      specApprovalStatus: "valid",
      plan: {
        lenses: [],
        alternatives: [],
        alternativesRevisionCount: NonNegativeInt.make(0),
        selectedAlternativeId: null,
        selectionRationale: null,
        strategy: "outcomes",
        strategyRationale: null,
        strategyMetadata: null,
        granularity: "balanced",
        tasks: [],
        checks: [{ id: "candidate", argv: ["/usr/bin/python3", "-I", "/candidate/sample.py"] }],
        acMappings: [],
        planDigest: null,
        tasksDigest: null,
        updatedAt: IsoDateTime.make("2026-11-27T16:00:00Z"),
      },
    });
    setup({
      search: { stage: "plan", card: CARD_1 },
      projectProductWorkflowVersion: 37,
      cardDetail: detail,
      snapshot: {
        projectId: PROJECT_ID,
        revision: NonNegativeInt.make(1),
        generatedAt: detail.updatedAt,
        cards: [makeSummary({ cardId: CARD_1, title: detail.title, stage: "plan" })],
      },
      designSourceInspection: {
        projectId: PROJECT_ID,
        cardId: CARD_1,
        sources: [candidate],
        limitations: [],
      },
    });
    await using screen = await render(<WorkflowBoardPage />);
    const inputs = screen.getByRole("group", { name: "Read-only Check inputs" });
    await expect.element(inputs).not.toBeInTheDocument();
    const controls = screen.getByRole("region", { name: "Required network denial" });
    await expect.element(controls).not.toBeInTheDocument();
    state.platformOs = "linux";
    await screen.rerender(<WorkflowBoardPage />);
    await inputs.getByRole("combobox", { name: "Check with a read-only input" }).click();
    await browserPage.getByRole("option", { name: "candidate", exact: true }).click();
    await inputs.getByLabelText("Workspace source path").fill(candidate.path);
    await inputs.getByRole("button", { name: "Inspect sources" }).click();
    await inputs.getByRole("button", { name: "Use inspected sources" }).click();
    await screen.getByRole("button", { name: "Save plan" }).click();
    const candidates = [{ checkId: "candidate", ...candidate }];
    expect(
      state.calls.findLast(([name]) => name === "workflow board update plan")?.[1],
    ).toMatchObject({ immutableCheckCandidates: candidates });
    state.cardDetail = {
      ...detail,
      plan: { ...detail.plan!, immutableCheckCandidates: candidates },
    };
    await screen.rerender(<WorkflowBoardPage />);
    await inputs.getByRole("button", { name: "Remove read-only input for candidate" }).click();
    await screen.getByRole("button", { name: "Save plan" }).click();
    expect(
      state.calls.findLast(([name]) => name === "workflow board update plan")?.[1],
    ).toMatchObject({ immutableCheckCandidates: [] });
    state.projectProductWorkflowVersion = 59;
    await screen.rerender(<WorkflowBoardPage />);
    await controls.getByRole("combobox", { name: "Check requiring network denial" }).click();
    await browserPage.getByRole("option", { name: "candidate", exact: true }).click();
    await controls.getByRole("button", { name: "Require for Check" }).click();
    await controls.getByRole("button", { name: "Require for Review" }).click();
    await screen.getByRole("button", { name: "Save plan" }).click();
    const requiredPreventiveControls = [
      { control: "networkDenied" as const, stage: "check" as const, checkId: "candidate" },
      { control: "networkDenied" as const, stage: "review" as const },
    ];
    expect(
      state.calls.findLast(([name]) => name === "workflow board update plan")?.[1],
    ).toMatchObject({ requiredPreventiveControls });
    state.cardDetail = { ...detail, plan: { ...detail.plan!, requiredPreventiveControls } };
    await screen.rerender(<WorkflowBoardPage />);
    await controls.getByRole("button", { name: "Remove network denial for candidate" }).click();
    await controls.getByRole("button", { name: "Remove network denial for Review" }).click();
    await screen.getByRole("button", { name: "Save plan" }).click();
    expect(
      state.calls.findLast(([name]) => name === "workflow board update plan")?.[1],
    ).toMatchObject({ requiredPreventiveControls: [] });
  });

  it("classifies native decisions and records their exact approval prerequisites", async () => {
    const detail = makeDetail({
      stage: "spec",
      exploration: {
        roundIndex: NonNegativeInt.make(1),
        pendingRoundPrompt: false,
        paused: false,
        unresolvedIds: ["DEC-1", "DEC-2"],
        decisions: ["Choose owner access", "Choose the account layout"].map((prompt, index) => ({
          id: `DEC-${index + 1}`,
          prompt,
          status: "unresolved" as const,
          lastAction: null,
          answer: null,
          updatedAt: IsoDateTime.make("2026-11-27T16:00:00Z"),
        })),
      },
    });
    setup({
      search: { stage: "spec", card: CARD_1 },
      projectProductWorkflowVersion: 33,
      cardDetail: detail,
      snapshot: {
        projectId: PROJECT_ID,
        revision: NonNegativeInt.make(1),
        generatedAt: detail.updatedAt,
        cards: [makeSummary({ cardId: CARD_1, title: detail.title, stage: "spec" })],
      },
    });
    await using screen = await render(<WorkflowBoardPage />);
    const graph = screen.getByText("Decision prerequisites", { exact: true });
    await expect.element(graph).not.toBeInTheDocument();
    state.projectProductWorkflowVersion = 34;
    await screen.rerender(<WorkflowBoardPage />);
    await graph.click();
    await screen.getByRole("button", { name: "Edit decision prerequisites" }).click();
    const save = screen.getByRole("button", { name: "Save decision prerequisites" });
    await expect.element(save).toBeDisabled();
    const first = screen.getByText("DEC-1 · Choose owner access", { exact: true });
    await first.click();
    const kind = screen.getByRole("combobox", { name: "Decision kind" });
    const requirement = screen.getByRole("combobox", { name: "Approval requirement" });
    await kind.click();
    await browserPage.getByRole("option", { name: "Scope", exact: true }).click();
    await requirement.click();
    await browserPage
      .getByRole("option", { name: "Required before approval", exact: true })
      .click();
    await first.click();
    await screen.getByText("DEC-2 · Choose the account layout", { exact: true }).click();
    await kind.click();
    await browserPage.getByRole("option", { name: "Design", exact: true }).click();
    await requirement.click();
    await browserPage.getByRole("option", { name: "Record without blocking approval" }).click();
    await screen.getByRole("checkbox", { name: "Requires DEC-1 · Choose owner access" }).click();
    await save.click();
    expect(state.calls.find(([name]) => name === "workflow board set decision graph")?.[1]).toEqual(
      {
        cardId: detail.cardId,
        expectedRevision: detail.revision,
        graph: {
          schemaVersion: "legioncode-decisions/v1",
          nodes: [
            { decisionId: "DEC-1", kind: "scope", blocking: true, prerequisiteIds: [] },
            { decisionId: "DEC-2", kind: "design", blocking: false, prerequisiteIds: ["DEC-1"] },
          ],
        },
      },
    );
    await expect.element(screen.getByText("Requires DEC-1", { exact: true })).toBeVisible();
  });

  it("authors scoped Plan outcomes only on capable hosts and removes declarations explicitly", async () => {
    const detail = makeDetail({
      stage: "plan",
      strategy: "outcomes",
      lenses: ["ux", "functional", "architecture", "quality", "infrastructure", "delivery"].map(
        (lens) => ({
          lens: lens as
            | "ux"
            | "functional"
            | "architecture"
            | "quality"
            | "infrastructure"
            | "delivery",
          applicable: false,
          reason: "Local fixture",
        }),
      ),
      tasks: [
        {
          taskId: "TSK-01",
          title: "Core task",
          filesAllowed: [WorkflowBoardNonGitArtifactKey.make("src/core.ts")],
          testingMethod: "existing-checks",
        },
      ],
    });
    setup({
      search: { stage: "plan", card: CARD_1 },
      projectProductWorkflowVersion: 25,
      cardDetail: detail,
      snapshot: {
        projectId: PROJECT_ID,
        revision: NonNegativeInt.make(1),
        cards: [makeSummary({ cardId: CARD_1, title: "Feature A", stage: "plan" })],
        generatedAt: IsoDateTime.make("2026-11-24T00:00:00.000Z"),
      },
    });
    await using _desktop = await desktop();
    await using screen = await render(<WorkflowBoardPage />);
    await expect
      .element(screen.getByRole("button", { name: "Declare planned outcomes" }))
      .not.toBeInTheDocument();
    state.projectProductWorkflowVersion = 26;
    await screen.rerender(<WorkflowBoardPage />);
    await screen.getByRole("button", { name: "Declare planned outcomes" }).click();
    await screen.getByLabelText("Outcome ID", { exact: true }).fill("OUTCOME-core");
    await screen
      .getByLabelText("Outcome statement", { exact: true })
      .fill("Core task preserves the accepted behavior");
    const outcomes = screen.getByRole("region", { name: "Planned outcomes" });
    await outcomes.getByRole("checkbox", { name: "AC-1", exact: true }).click();
    await outcomes.getByRole("checkbox", { name: "TSK-01", exact: true }).click();
    await screen.getByRole("button", { name: "Save plan" }).click();
    const declaration = {
      id: "OUTCOME-core",
      statement: "Core task preserves the accepted behavior",
      criterionIds: ["AC-1"],
      taskIds: ["TSK-01"],
    };
    await vi.waitFor(() =>
      expect(
        state.calls.filter(([label]) => label === "workflow board update plan").at(-1)?.[1],
      ).toMatchObject({ strategyMetadata: { outcomes: [declaration] } }),
    );
    state.cardDetail = { ...detail, strategyMetadata: { outcomes: [declaration] } };
    await screen.rerender(<WorkflowBoardPage />);
    await screen.getByRole("button", { name: "Remove outcome", exact: true }).click();
    await screen.getByRole("button", { name: "Save plan" }).click();
    await vi.waitFor(() =>
      expect(
        state.calls.filter(([label]) => label === "workflow board update plan").at(-1)?.[1],
      ).toMatchObject({ strategyMetadata: { outcomes: [] } }),
    );
    state.cardDetail = { ...detail, strategyMetadata: { outcomes: [] } };
    state.projectProductWorkflowVersion = 35;
    await screen.rerender(<WorkflowBoardPage />);
    await screen.getByRole("button", { name: "Remove outcome declarations" }).click();
    await screen.getByRole("button", { name: "Save plan" }).click();
    await vi.waitFor(() => {
      const input = state.calls
        .filter(([label]) => label === "workflow board update plan")
        .at(-1)?.[1] as WorkflowBoardUpdatePlanInput;
      expect(input.strategyMetadata).toEqual({ outcomes: null });
      expect(state.calls.filter(([label]) => label === "workflow board update plan")).toHaveLength(
        3,
      );
    });
  });

  it("chooses one approved acceptance method with the exact Plan and card identity", async () => {
    const time = IsoDateTime.make("2026-11-24T00:03:00.000Z");
    const summary = makeSummary({
      cardId: CARD_1,
      title: "Choose an acceptance method",
      stage: "execute",
      status: "active",
      revision: PositiveInt.make(6),
      specApprovalStatus: "valid",
      planApprovalStatus: "valid",
    });
    const card = makeDetail({
      ...summary,
      planApproval: {
        id: WorkflowBoardApprovalId.make("appr-catalog"),
        gate: "plan",
        status: "valid",
        revision: PositiveInt.make(4),
        artifactDigest: "sha256:plan",
        specDigest: "sha256:digest-1",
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
                id: "manual-local",
                kind: "manual",
                taskIds: [],
                mapping: { criterionId: "AC-1", method: "manual", procedure: "Try it locally" },
              },
              {
                id: "external-remote",
                kind: "external",
                taskIds: [],
                mapping: { criterionId: "AC-1", method: "external", externalSource: "Audit" },
              },
            ],
          },
        ],
      },
      acceptanceMethodCatalogIdentity: {
        catalogDigest: "sha256:catalog",
        methods: [
          { criterionId: "AC-1", methodId: "manual-local", methodDigest: "sha256:local" },
          { criterionId: "AC-1", methodId: "external-remote", methodDigest: "sha256:remote" },
        ],
      },
    });
    setup({
      search: { stage: "execute", card: CARD_1 },
      projectProductWorkflowVersion: 21,
      snapshot: {
        projectId: PROJECT_ID,
        revision: NonNegativeInt.make(6),
        cards: [summary],
        generatedAt: time,
      },
      cardDetail: card,
    });
    await using _desktop = await desktop();
    await using screen = await render(<WorkflowBoardPage />);
    const choices = screen.getByText("Acceptance method choices", { exact: true });
    await expect.element(choices).toBeVisible();
    await choices.click();
    await expect.element(screen.getByText("Selection pending", { exact: true })).toBeVisible();
    expect(state.calls).toHaveLength(0);
    const chooseRemote = screen.getByRole("button", { name: "Choose method external-remote" });
    await expect.element(chooseRemote).toBeEnabled();
    await chooseRemote.click();
    await screen.rerender(<WorkflowBoardPage />);
    await expect.element(screen.getByText("Selected", { exact: true })).toBeVisible();
    expect(state.calls).toContainEqual([
      "workflow board select acceptance method",
      {
        commandId: expect.any(String),
        cardId: CARD_1,
        expectedRevision: 6,
        expectedPlanApprovalId: "appr-catalog",
        catalogDigest: "sha256:catalog",
        criterionId: "AC-1",
        methodId: "external-remote",
        methodDigest: "sha256:remote",
      },
    ]);
    await expect
      .element(screen.getByRole("button", { name: "Choose method manual-local" }))
      .toBeEnabled();
    await expect
      .element(screen.getByRole("button", { name: "Choose method external-remote" }))
      .not.toBeInTheDocument();

    const selectedCard = state.cardDetail!;
    state.cardDetail = {
      ...selectedCard,
      spec: {
        ...selectedCard.spec!,
        acceptanceCriteria: [
          { id: "AC-1", text: "Board renders" },
          { id: "AC-2", text: "Legacy behavior remains" },
        ],
      },
    };
    await screen.rerender(<WorkflowBoardPage />);
    await screen.getByRole("tab", { name: "Ship", exact: true }).click();
    await screen.getByLabelText("Observation note for AC-1").fill("Remote method draft");
    await screen.getByLabelText("Observation note for AC-2").fill("Unrelated legacy draft");
    const firstSelection = selectedCard.acceptanceMethodSelections![0]!;
    state.cardDetail = {
      ...state.cardDetail,
      acceptanceMethodSelections: [
        {
          ...firstSelection,
          selectionId: "selection-2",
          methodId: "manual-local",
          methodDigest: "sha256:local",
        },
      ],
    };
    await screen.rerender(<WorkflowBoardPage />);
    await expect.element(screen.getByLabelText("Observation note for AC-1")).toHaveValue("");
    await expect
      .element(screen.getByLabelText("Observation note for AC-2"))
      .toHaveValue("Unrelated legacy draft");
    state.cardDetail = { ...state.cardDetail, acceptanceMethodSelections: [firstSelection] };
    await screen.rerender(<WorkflowBoardPage />);
    await expect.element(screen.getByLabelText("Observation note for AC-1")).toHaveValue("");
    state.cardDetail = { ...state.cardDetail, acceptanceMethodSelections: [] };
    await screen.rerender(<WorkflowBoardPage />);
    await expect
      .element(screen.getByLabelText("Observation note for AC-1"))
      .not.toBeInTheDocument();
    await expect
      .element(screen.getByLabelText("Observation note for AC-2"))
      .toHaveValue("Unrelated legacy draft");
  });

  function setupExecuteCard() {
    const executeDetail = makeDetail({
      revision: PositiveInt.make(6),
      stage: "execute",
      status: "blocked",
      blockerSummary: "Unexpected edits preserved",
      assuranceProfiles: [
        {
          profileVersion: 1,
          route: "providerStage",
          assessment: "currentRoute",
          stage: "execute",
          providerInstanceId: "codex",
          controls: [
            {
              control: "writeScope",
              assurance: "postRunDetection",
              scope: "Compares the committed task file scope with changed files.",
              limitations: [],
            },
            {
              control: "filesystemConfinement",
              assurance: "unknown",
              scope: "The provider did not attest filesystem confinement.",
              limitations: [],
            },
          ],
          limitations: [],
        },
      ],
      specApprovedRevision: PositiveInt.make(3),
      specApprovalStatus: "valid",
      planApprovedRevision: PositiveInt.make(4),
      planApprovalStatus: "valid",
      planApproval: {
        id: WorkflowBoardApprovalId.make("appr-plan"),
        gate: "plan",
        status: "valid",
        revision: PositiveInt.make(4),
        artifactDigest: "sha256:plan-1",
        specDigest: "sha256:digest-1",
        wireframesDigest: null,
        planDigest: "sha256:plan-1",
        approvedAt: IsoDateTime.make("2026-11-24T00:02:00.000Z"),
        approvedBy: "client",
      },
      plan: {
        lenses: [],
        alternatives: [],
        alternativesRevisionCount: NonNegativeInt.make(0),
        selectedAlternativeId: "alt-1",
        selectionRationale: "Simple",
        strategy: "outcomes",
        strategyRationale: null,
        strategyMetadata: null,
        granularity: "balanced",
        tasks: [
          {
            taskId: "TSK-01",
            title: "Core change",
            filesAllowed: [WorkflowBoardNonGitArtifactKey.make("src/core.ts")],
            blocks: ["TSK-02"],
            testingMethod: "test-first",
            status: "completed",
          },
          {
            taskId: "TSK-02",
            title: "Follow-up task",
            dependsOn: ["TSK-01"],
            filesAllowed: [WorkflowBoardNonGitArtifactKey.make("src/next.ts")],
            testingMethod: "test-first",
            status: "todo",
          },
        ],
        checks: [{ id: "CHK-01", criterionId: "AC-1", argv: ["node", "-e", "process.exit(0)"] }],
        acMappings: [{ criterionId: "AC-1", method: "automated", checkIds: ["CHK-01"] }],
        planDigest: "sha256:plan-1",
        tasksDigest: "sha256:tasks-1",
        updatedAt: IsoDateTime.make("2026-11-24T00:03:00.000Z"),
      },
      taskExecutions: [
        {
          taskId: "TSK-01",
          status: "completed",
          threadId: ThreadId.make("thread-exec-0"),
          runId: RunId.make("run-0"),
          stageRunId: "sr-exec-0",
          worktreePath: "/repo/.worktrees/card-1",
          branch: "feat/card-1",
          attempt: PositiveInt.make(1),
          startedAt: IsoDateTime.make("2026-11-24T00:04:00.000Z"),
          endedAt: IsoDateTime.make("2026-11-24T00:04:30.000Z"),
          lastError: null,
        },
      ],
      fileContractReports: [
        {
          id: "fcr-1",
          taskId: "TSK-01",
          threadId: ThreadId.make("thread-exec-0"),
          runId: RunId.make("run-0"),
          status: "violation_pending",
          changedFiles: [
            WorkflowBoardArtifactKey.make("src/core.ts"),
            WorkflowBoardArtifactKey.make("src/extra.ts"),
          ],
          allowedFiles: [WorkflowBoardArtifactKey.make("src/core.ts")],
          unexpectedFiles: [WorkflowBoardArtifactKey.make("src/extra.ts")],
          forbiddenFiles: [],
          preservedInWorktree: true,
          blockingReason: "Unexpected file src/extra.ts edited",
          updatedAt: IsoDateTime.make("2026-11-24T00:04:30.000Z"),
        },
      ],
      checkReceipts: [
        {
          checkId: "CHK-01",
          criterionId: "AC-1",
          ownerTaskId: "TSK-01",
          argv: ["node", "-e", "process.exit(0)"],
          description: "Run core test",
          status: "passed",
          exitCode: 0,
          stdoutExcerpt: "ok",
          stderrExcerpt: null,
          logRef: ".legion/workflows/card-1/logs/CHK-01.log",
          productSnapshotDigest: "sha256:snap-old",
          executedAt: IsoDateTime.make("2026-11-24T00:04:40.000Z"),
          updatedAt: IsoDateTime.make("2026-11-24T00:04:40.000Z"),
        },
      ],
      reviewReport: {
        reviewId: "rev-1",
        stageRunId: "sr-rev-1",
        threadId: ThreadId.make("thread-review-1"),
        status: "completed",
        verdict: "findings",
        summary: "Found 1 issue",
        productSnapshotDigest: "sha256:snap-new",
        findings: [
          {
            id: "fnd-1",
            severity: "major",
            status: "open",
            criterionId: "AC-1",
            file: WorkflowBoardArtifactKey.make("src/core.ts"),
            line: PositiveInt.make(10),
            message: "Handle empty input",
            disposition: "unresolved",
            resolutionNote: null,
            resolvedBy: null,
            resolvedAt: null,
          },
        ],
        createdAt: IsoDateTime.make("2026-11-24T00:05:00.000Z"),
        updatedAt: IsoDateTime.make("2026-11-24T00:05:30.000Z"),
        completedAt: IsoDateTime.make("2026-11-24T00:05:30.000Z"),
      },
      shipReadiness: {
        status: "blocked",
        ready: false,
        productSnapshotDigest: "sha256:snap-new",
        blockers: [],
        deliveryReceipt: null,
      },
    });

    const diffResult: WorkflowBoardGetCardDiffResult = {
      cardId: CARD_1,
      worktreePath: "/repo/.worktrees/card-1",
      baseRef: "main",
      productSnapshotDigest: "sha256:snap-new",
      diffDigest: "sha256:diff-1",
      files: [
        {
          path: WorkflowBoardArtifactKey.make("src/core.ts"),
          previousPath: null,
          changeType: "change",
          additions: NonNegativeInt.make(2),
          deletions: NonNegativeInt.make(1),
          patch:
            "diff --git a/src/core.ts b/src/core.ts\n--- a/src/core.ts\n+++ b/src/core.ts\n@@ -1 +1,2 @@\n-a\n+a\n+b\n",
          contractStatus: "allowed",
        },
        {
          path: WorkflowBoardArtifactKey.make("src/extra.ts"),
          previousPath: null,
          changeType: "new",
          additions: NonNegativeInt.make(1),
          deletions: NonNegativeInt.make(0),
          patch:
            "diff --git a/src/extra.ts b/src/extra.ts\n--- /dev/null\n+++ b/src/extra.ts\n@@ -0,0 +1 @@\n+x\n",
          contractStatus: "unexpected",
        },
      ],
      truncated: false,
      generatedAt: IsoDateTime.make("2026-11-24T00:05:30.000Z"),
    };

    setup({
      search: { stage: "execute", card: CARD_1 },
      projectProductWorkflowVersion: 13,
      snapshot: {
        projectId: PROJECT_ID,
        revision: NonNegativeInt.make(6),
        cards: [
          makeSummary({
            cardId: CARD_1,
            title: "Feature A",
            stage: "execute",
            status: "blocked",
            blockerSummary: "Unexpected edits preserved",
            specApprovalStatus: "valid",
            planApprovalStatus: "valid",
          }),
        ],
        generatedAt: IsoDateTime.make("2026-11-24T00:05:30.000Z"),
      },
      cardDetail: executeDetail,
      cardDiff: diffResult,
    });
    return executeDetail;
  }

  it("supports M3 Execute assurance, planned checks, unexpected-edit amendment, and finding dispositions", async () => {
    setupExecuteCard();
    await using _desktop = await desktop();
    await using screen = await render(<WorkflowBoardPage />);

    const assuranceToggle = screen.getByText("Effective execution assurance", { exact: true });
    await expect.element(assuranceToggle).toBeVisible();
    await assuranceToggle.click();
    await expect
      .element(screen.getByRole("heading", { name: /Current route diagnostic/ }))
      .toBeVisible();
    await expect.element(screen.getByText("Post-run detection", { exact: true })).toBeVisible();
    await expect.element(screen.getByText("Unknown assurance", { exact: true })).toBeVisible();

    // Unexpected edit banner preserves worktree edits and opens pre-filled amendment
    await expect.element(screen.getByText(/Unexpected edits preserved for review/)).toBeVisible();
    await expect.element(screen.getByText(/preserved intact in the worktree/)).toBeVisible();
    const violationCard = screen.container.querySelector(
      '[data-contract-violation-task="TSK-01"]',
    )!;
    expect(violationCard.textContent).toContain("src/extra.ts");

    // Stale check receipt shows Stale badge & Re-run check works
    const checkItem = screen.container.querySelector('[data-check-id="CHK-01"]')!;
    expect(checkItem.textContent).toContain("Stale");
    await screen.getByRole("button", { name: "Re-run check" }).click();
    await vi.waitFor(() => {
      const retryCall = state.calls.find(([label]) => label === "workflow board retry step");
      expect(retryCall).toBeDefined();
      expect(retryCall![1]).toMatchObject({ stepKind: "check", targetId: "CHK-01" });
    });
    await screen.getByRole("button", { name: "Record defect", exact: true }).last().click();
    const defect = screen.getByRole("dialog", { name: "Record defect" });
    const submitDefect = defect.getByRole("button", { name: "Record and run check" });
    await expect.element(submitDefect).toBeDisabled();
    await defect.getByRole("textbox", { name: "Reason" }).fill("The check passed on old bytes");
    await submitDefect.click();
    expect(
      state.calls.findLast(([label]) => label === "workflow board retry step")?.[1],
    ).toMatchObject({
      changeDisposition: "defect",
      stepKind: "check",
      targetId: "CHK-01",
      reason: "The check passed on old bytes",
    });

    // Propose plan amendment from violation banner includes unexpectedFiles
    await screen.getByRole("button", { name: "Propose plan amendment" }).nth(1).click();
    await expect
      .element(screen.getByRole("combobox", { name: "Change type" }))
      .toHaveTextContent("Implementation refinement");
    await screen.getByRole("button", { name: "Submit amendment" }).click();
    await vi.waitFor(() => {
      const amendCall = state.calls.find(([label]) => label === "workflow board propose amendment");
      expect(amendCall).toBeDefined();
      expect(amendCall![1]).toMatchObject({
        targetStage: "plan",
        changeDisposition: "implementationRefinement",
        sourceTaskId: "TSK-01",
        unexpectedFiles: ["src/extra.ts"],
      });
    });

    // Finding resolution validates reason required for dismiss, then resolves with reviewId
    await screen.getByRole("combobox", { name: "Disposition for fnd-1" }).click();
    await browserPage.getByRole("option", { name: "Dismiss" }).click();
    await screen.getByRole("button", { name: "Resolve finding" }).click();
    await expect
      .element(
        screen.getByText("A reason is required when dismissing or accepting risk for a finding."),
      )
      .toBeVisible();
    await screen.getByLabelText("Resolution reason for fnd-1").fill("Checked upstream");
    await screen.getByRole("button", { name: "Resolve finding" }).click();
    await vi.waitFor(() => {
      const resolveCall = state.calls.find(([label]) => label === "workflow board resolve finding");
      expect(resolveCall).toBeDefined();
      expect(resolveCall![1]).toMatchObject({
        reviewId: "rev-1",
        findingId: "fnd-1",
        disposition: "dismiss",
        reason: "Checked upstream",
      });
    });
  });

  it("rejects Git metadata in a plan amendment inline until it is unchecked", async () => {
    const executeDetail = setupExecuteCard();
    state.cardDetail = {
      ...executeDetail,
      fileContractReports: [
        {
          ...executeDetail.fileContractReports![0]!,
          changedFiles: [
            WorkflowBoardArtifactKey.make("src/core.ts"),
            WorkflowBoardArtifactKey.make(".git/config"),
          ],
          unexpectedFiles: [WorkflowBoardArtifactKey.make(".git/config")],
          blockingReason: "Unexpected file .git/config edited",
        },
      ],
    };
    await using _desktop = await desktop();
    await using screen = await render(<WorkflowBoardPage />);

    const unhandledRejections: unknown[] = [];
    const onUnhandled = (event: PromiseRejectionEvent) => {
      unhandledRejections.push(event.reason);
    };
    window.addEventListener("unhandledrejection", onUnhandled);
    using _unhandled = {
      [Symbol.dispose]: () => window.removeEventListener("unhandledrejection", onUnhandled),
    };

    await screen.getByRole("button", { name: "Propose plan amendment" }).nth(1).click();
    await screen.getByRole("button", { name: "Submit amendment" }).click();
    const gitPathAlert = screen
      .getByRole("alert")
      .filter({ hasText: "Git metadata paths (.git) cannot be added to a task's allowed files" });
    await expect.element(gitPathAlert).toBeVisible();
    const amendmentReasonInput = screen.container.querySelector("#workflow-amendment-reason")!;
    expect(amendmentReasonInput.getAttribute("aria-invalid")).toBe("true");
    expect(amendmentReasonInput.getAttribute("aria-describedby")).toBeTruthy();
    expect(unhandledRejections).toEqual([]);
    expect(state.calls.some(([label]) => label === "workflow board propose amendment")).toBe(false);

    await screen.getByRole("checkbox").click();
    await expect.element(gitPathAlert).not.toBeInTheDocument();

    const amendDeferred = Promise.withResolvers<{
      readonly _tag: "Success";
      readonly value: unknown;
    }>();
    state.proposeAmendmentHandler = () => amendDeferred.promise;
    await screen.getByRole("button", { name: "Submit amendment" }).click();
    await expect.element(screen.getByRole("checkbox")).toBeDisabled();
    amendDeferred.resolve({
      _tag: "Success",
      value: {
        cardId: CARD_1,
        revision: PositiveInt.make(7),
        stage: "plan",
        amendment: {
          id: "amd-1",
          cardRevision: PositiveInt.make(7),
          targetStage: "plan",
          status: "applied",
          reason: "Updated scope",
          summary: null,
          sourceTaskId: "TSK-01",
          unexpectedFiles: [],
          createdAt: IsoDateTime.make("2026-11-24T00:05:00.000Z"),
        },
        specApproval: null,
        planApproval: null,
        card: makeDetail({ revision: PositiveInt.make(7), stage: "plan" }),
      },
    });
    await vi.waitFor(() => {
      const amendCall = state.calls.find(([label]) => label === "workflow board propose amendment");
      expect(amendCall).toBeDefined();
      expect(amendCall![1]).toMatchObject({
        targetStage: "plan",
        sourceTaskId: "TSK-01",
        unexpectedFiles: [".git/config"],
      });
      expect("tasks" in (amendCall![1] as Record<string, unknown>)).toBe(false);
    });
  });

  it("launches DAG-ready Execute tasks and fresh-thread review, then reconciles an interrupted card", async () => {
    const executeDetail = setupExecuteCard();
    // Clean Execute card allows launching DAG-ready TSK-02 and fresh-thread review (no stableLaunchKey)
    state.cardDetail = {
      ...executeDetail,
      status: "active",
      blockerSummary: null,
      fileContractReports: [],
      reviewReport: null,
    };
    await using _desktop = await desktop();
    await using screen = await render(<WorkflowBoardPage />);

    const task2El = screen.container.querySelector('[data-execute-task-id="TSK-02"]')!;
    const startTask2Btn = task2El.querySelector("button")!;
    startTask2Btn.click();
    await vi.waitFor(() => {
      const startCall = state.calls.find(([label]) => label === "workflow board start stage");
      expect(startCall).toBeDefined();
      expect(startCall![1]).toMatchObject({
        stage: "execute",
        taskId: "TSK-02",
      });
    });

    state.calls = [];
    await screen.getByRole("button", { name: "Start independent review" }).click();
    await vi.waitFor(() => {
      const reviewCall = state.calls.find(([label]) => label === "workflow board start stage");
      expect(reviewCall).toBeDefined();
      expect(reviewCall![1]).toMatchObject({ stage: "review" });
      expect("stableLaunchKey" in (reviewCall![1] as Record<string, unknown>)).toBe(false);
    });

    // Paused card needing reconciliation invokes resumeCard({ reconcileInterrupted: true })
    state.calls = [];
    state.cardDetail = {
      ...executeDetail,
      status: "paused",
      incompleteJournalCount: 1,
      recoveryState: {
        incompleteJournalCount: 1,
        pendingJournalEntries: [
          {
            id: "j-1",
            targetPath: WorkflowBoardArtifactKey.make("plan.md"),
            operation: "write",
            status: "file_written",
            expectedDigest: "a",
            previousDigest: null,
            revision: PositiveInt.make(5),
            lastError: "Workflow artifact plan.md changed since staging.",
            createdAt: IsoDateTime.make("2026-11-24T00:04:00.000Z"),
            updatedAt: IsoDateTime.make("2026-11-24T00:04:00.000Z"),
            completedAt: null,
          },
        ],
        externalEdits: [],
        requiresReconciliation: true,
      },
    };
    await screen.rerender(<WorkflowBoardPage />);
    await expect.element(screen.getByText("Reconciliation required")).toBeVisible();
    await expect
      .element(screen.getByText("Workflow artifact plan.md changed since staging."))
      .toBeVisible();
    await screen.getByRole("button", { name: "Reconcile & resume" }).first().click();
    await vi.waitFor(() => {
      const resumeCall = state.calls.find(([label]) => label === "workflow board resume card");
      expect(resumeCall).toBeDefined();
      expect(resumeCall![1]).toMatchObject({ reconcileInterrupted: true });
    });
    await proveNativeReviewRemediation(screen, executeDetail);
  });

  it("supports M3 Ship diff, Go to fix pointer navigation, manual acceptance, DeliveryReceipt, and discrete Git actions", async () => {
    const blockedShipDetail = makeDetail({
      revision: PositiveInt.make(8),
      stage: "ship",
      status: "blocked",
      blockerSummary: "AC-1 requires verification",
      deliveryStatus: "blocked",
      specApprovedRevision: PositiveInt.make(3),
      specApprovalStatus: "valid",
      planApprovedRevision: PositiveInt.make(4),
      planApprovalStatus: "valid",
      shipReadiness: {
        status: "blocked",
        ready: false,
        productSnapshotDigest: "sha256:snap-1",
        blockers: [
          {
            id: "blk-ac",
            kind: "ac_unverified",
            message: "Acceptance criterion AC-1 is pending",
            pointer: { stage: "ship", tab: "acceptance", targetId: "AC-1" },
            blocking: true,
          },
          {
            id: "blk-chk",
            kind: "check_stale",
            message: "Planned check CHK-01 is stale",
            pointer: { stage: "execute", tab: "checks", targetId: "CHK-01" },
            blocking: true,
          },
        ],
        deliveryReceipt: null,
      },
      checkReceipts: [
        {
          checkId: "CHK-01",
          criterionId: "AC-1",
          ownerTaskId: "TSK-01",
          argv: ["node", "-e", "process.exit(0)"],
          status: "stale",
          exitCode: 0,
          logRef: null,
          productSnapshotDigest: "sha256:snap-0",
          executedAt: IsoDateTime.make("2026-11-24T00:04:00.000Z"),
          updatedAt: IsoDateTime.make("2026-11-24T00:04:00.000Z"),
        },
      ],
    });

    const cardDiff: WorkflowBoardGetCardDiffResult = {
      cardId: CARD_1,
      worktreePath: "/repo/.worktrees/card-1",
      baseRef: "main",
      productSnapshotDigest: "sha256:snap-1",
      diffDigest: "sha256:diff-1",
      files: [
        {
          path: WorkflowBoardArtifactKey.make("src/core.ts"),
          previousPath: null,
          changeType: "change",
          additions: NonNegativeInt.make(3),
          deletions: NonNegativeInt.make(0),
          patch:
            "diff --git a/src/core.ts b/src/core.ts\n--- a/src/core.ts\n+++ b/src/core.ts\n@@ -1 +1 @@\n-old\n+new\n",
          contractStatus: "allowed",
        },
      ],
      truncated: false,
      generatedAt: IsoDateTime.make("2026-11-24T00:05:00.000Z"),
    };

    const vcsStatus: VcsStatusResult = {
      isRepo: true,
      hasPrimaryRemote: true,
      isDefaultRef: false,
      refName: "feat/card-1",
      hasWorkingTreeChanges: true,
      workingTree: {
        rootPath: "/repo/.worktrees/card-1",
        files: [
          { path: "src/core.ts", insertions: 3, deletions: 0 },
          { path: ".legion/workflows/card-1/spec.md", insertions: 10, deletions: 0 },
        ],
        insertions: 13,
        deletions: 0,
      },
      hasUpstream: true,
      aheadCount: 1,
      behindCount: 0,
      pr: null,
    };

    setup({
      search: { stage: "ship", card: CARD_1 },
      snapshot: {
        projectId: PROJECT_ID,
        revision: NonNegativeInt.make(8),
        cards: [
          makeSummary({
            cardId: CARD_1,
            title: "Feature A",
            stage: "ship",
            status: "blocked",
            blockerSummary: "AC-1 requires verification",
            deliveryStatus: "blocked",
            specApprovalStatus: "valid",
            planApprovalStatus: "valid",
          }),
        ],
        generatedAt: IsoDateTime.make("2026-11-24T00:05:00.000Z"),
      },
      cardDetail: blockedShipDetail,
      cardDiff,
      vcsStatus,
    });
    await using _desktop = await desktop();
    await using screen = await render(<WorkflowBoardPage />);

    // Diff viewer renders card file & contract status
    await expect.element(screen.getByTestId("mock-styled-diff")).toBeVisible();
    await expect.element(screen.getByText("Allowed")).toBeVisible();

    // Approve delivery is disabled while blocked
    await expect.element(screen.getByRole("button", { name: "Accept change" })).toBeDisabled();

    // Go to fix pointer jumps to Execute Checks tab, highlights CHK-01, and moves focus to it
    const goToFixButton = screen.getByRole("button", { name: "Go to fix" }).nth(1);
    await expect
      .element(goToFixButton)
      .toHaveAttribute("aria-describedby", "ship-blocker-msg-blk-chk");
    await goToFixButton.click();
    await expect
      .element(screen.getByRole("heading", { name: "Planned checks & receipts" }))
      .toBeVisible();
    const checkTarget = screen.container.querySelector('[data-check-id="CHK-01"]');
    expect(checkTarget?.className ?? "").toContain("border-primary");
    await vi.waitFor(() => {
      expect(document.activeElement).toBe(checkTarget);
    });

    // Return to Ship tab & validate manual acceptance (fail requires note)
    await screen.getByRole("tab", { name: "Ship" }).click();
    await screen.getByRole("combobox", { name: "Verdict for AC-1" }).click();
    await browserPage.getByRole("option", { name: "Fail" }).click();
    await screen.getByRole("button", { name: "Record observation" }).click();
    await expect
      .element(screen.getByText("A note is required when recording Fail or Not applicable."))
      .toBeVisible();

    await screen.getByRole("combobox", { name: "Verdict for AC-1" }).click();
    await browserPage.getByRole("option", { name: "Pass" }).click();
    await screen.getByLabelText("Observation note for AC-1").fill("Verified in Chromium");
    await screen.getByRole("button", { name: "Record observation" }).click();
    await vi.waitFor(() => {
      const acCall = state.calls.find(
        ([label]) => label === "workflow board record manual acceptance",
      );
      expect(acCall).toBeDefined();
      expect(acCall![1]).toMatchObject({
        criterionId: "AC-1",
        verdict: "pass",
        note: "Verified in Chromium",
      });
    });

    state.calls = [];
    state.cardDetail = {
      ...blockedShipDetail,
      acObservations: [
        {
          criterionId: "AC-1",
          method: "manual",
          status: "pending",
          checkIds: [],
          procedure: "Inspect the member view in Chromium",
          acceptanceProcedure: {
            id: "PROC-1",
            procedure: "Inspect the member view in Chromium",
            expectedObservation: { kind: "observation", text: "Members cannot approve" },
            phase: "preDelivery",
            boundary: "real",
            fixtures: [],
          },
          procedureDigest: "sha256:approved-procedure",
          observationNote: null,
          evidenceRef: null,
          evidenceDigest: null,
          productSnapshotDigest: null,
          observedBy: null,
          observedAt: null,
          updatedAt: IsoDateTime.make("2026-11-24T00:05:00.000Z"),
        },
      ],
    };
    await screen.rerender(<WorkflowBoardPage />);
    await expect.element(screen.getByText(/Members cannot approve/)).toBeVisible();
    await screen.getByLabelText("Observation note for AC-1").fill("Approve was unavailable.");
    await screen.getByRole("button", { name: "Record observation" }).click();
    expect(state.calls.some(([label]) => label === "workflow board record manual acceptance")).toBe(
      false,
    );
    await screen.getByRole("combobox", { name: "Observed boundary for AC-1" }).click();
    await browserPage.getByRole("option", { name: "Real" }).click();
    await screen.getByRole("button", { name: "Record observation" }).click();
    await vi.waitFor(() => {
      expect(
        state.calls.find(([label]) => label === "workflow board record manual acceptance")?.[1],
      ).toMatchObject({
        criterionId: "AC-1",
        verdict: "pass",
        note: "Approve was unavailable.",
        expectedProductSnapshotDigest: "sha256:snap-1",
        expectedProcedureDigest: "sha256:approved-procedure",
        boundary: "real",
      });
    });

    // Ready card enables Approve delivery and transitions to Shipped + DeliveryReceipt
    state.calls = [];
    state.cardDetail = {
      ...blockedShipDetail,
      status: "active",
      blockerSummary: null,
      deliveryStatus: "ready",
      shipReadiness: {
        status: "ready",
        ready: true,
        productSnapshotDigest: "sha256:snap-1",
        blockers: [],
        deliveryReceipt: null,
      },
    };
    await screen.rerender(<WorkflowBoardPage />);
    await expect.element(screen.getByRole("button", { name: "Accept change" })).toBeEnabled();
    await screen.getByLabelText("Acceptance note").fill("Ship it");
    await screen.getByRole("button", { name: "Accept change" }).click();
    await vi.waitFor(() => {
      const shipCall = state.calls.find(([label]) => label === "workflow board approve delivery");
      expect(shipCall).toBeDefined();
      expect(shipCall![1]).toMatchObject({
        expectedProductSnapshotDigest: "sha256:snap-1",
        note: "Ship it",
      });
    });

    // Discrete GitActionsControl commits ONLY card implementation files (no auto-commit, no stacked quick action)
    await screen.getByRole("button", { name: "Commit" }).click();
    const commitDialog = screen.getByRole("dialog", { name: "Commit changes" });
    const commitMessage = commitDialog.getByRole("textbox");
    await expect.element(commitMessage).toHaveValue("Feature A");
    expect(state.calls.some(([label]) => label === "git run stacked action")).toBe(false);
    await commitMessage.fill("Edited commit message");
    await commitDialog.getByRole("button", { name: "Commit", exact: true }).click();
    await vi.waitFor(() => {
      const gitCall = state.calls.find(([label]) => label === "git run stacked action");
      expect(gitCall).toBeDefined();
      expect(gitCall![1]).toMatchObject({
        action: "commit",
        commitMessage: "Edited commit message",
        filePaths: ["src/core.ts"],
      });
    });

    // Discrete Push & Create PR via dropdown menu
    state.calls = [];
    await screen.getByRole("button", { name: "Git action options" }).click();
    await browserPage.getByRole("menuitem", { name: "Push" }).click();
    await vi.waitFor(() => {
      const pushCall = state.calls.find(([label]) => label === "git run stacked action");
      expect(pushCall).toBeDefined();
      expect(pushCall![1]).toMatchObject({ action: "push" });
    });

    // Shipped card remains visible in Ship sidebar & renders DeliveryReceipt
    state.search = { stage: "ship", card: CARD_1 };
    state.snapshot = {
      projectId: PROJECT_ID,
      revision: NonNegativeInt.make(10),
      cards: [
        makeSummary({
          cardId: CARD_1,
          title: "Feature A",
          stage: "ship",
          status: "completed",
          deliveryStatus: "shipped",
        }),
      ],
      generatedAt: IsoDateTime.make("2026-11-24T00:08:00.000Z"),
    };
    state.cardDetail = {
      ...blockedShipDetail,
      revision: PositiveInt.make(10),
      status: "completed",
      deliveryStatus: "shipped",
      deliveryReceipt: {
        id: "del-1",
        approvalId: WorkflowBoardApprovalId.make("appr-del-1"),
        cardRevision: PositiveInt.make(10),
        productSnapshotDigest: "sha256:snap-1",
        commitSha: null,
        specDigest: "sha256:digest-1",
        planDigest: "sha256:plan-1",
        tasksDigest: "sha256:tasks-1",
        checksDigest: "sha256:checks-1",
        reviewId: "rev-1",
        acVerdictsSummary: "1/1 pass",
        approvedBy: "client",
        approvedAt: IsoDateTime.make("2026-11-24T00:08:00.000Z"),
        status: "shipped",
      },
      shipReadiness: {
        status: "shipped",
        ready: true,
        productSnapshotDigest: "sha256:snap-1",
        blockers: [],
        deliveryReceipt: null,
      },
    };
    await screen.rerender(<WorkflowBoardPage />);
    await expect
      .element(screen.getByRole("heading", { name: "Change acceptance receipt" }))
      .toBeVisible();
    await expect.element(screen.getByText("del-1")).toBeVisible();
    await expect.element(screen.getByRole("button", { name: /Feature A/ })).toBeVisible();

    state.cardDetail = {
      ...state.cardDetail,
      deliveryStatus: "blocked",
      deliveryReceipt: { ...state.cardDetail.deliveryReceipt!, status: "stale" },
      shipReadiness: { ...state.cardDetail.shipReadiness!, status: "blocked", ready: false },
    };
    await screen.rerender(<WorkflowBoardPage />);
    await expect
      .element(screen.getByRole("region", { name: "Change acceptance receipt" }).getByText("Stale"))
      .toBeVisible();
    await expect
      .element(screen.getByText("This change has been accepted."))
      .not.toBeInTheDocument();

    // Overview execute -> ship Alt+ArrowRight transition dialog surfaces blockers and Inspect Ship blockers jumps to Ship
    state.search = {};
    state.calls = [];
    state.approveDeliveryError = new Error("Ship blocker remains");
    state.snapshot = {
      projectId: PROJECT_ID,
      revision: NonNegativeInt.make(11),
      cards: [
        makeSummary({
          cardId: CARD_1,
          title: "Feature A",
          stage: "execute",
          status: "blocked",
          blockerSummary: "Ship blocker remains",
          specApprovalStatus: "valid",
          planApprovalStatus: "valid",
        }),
      ],
      generatedAt: IsoDateTime.make("2026-11-24T00:09:00.000Z"),
    };
    state.cardDetail = blockedShipDetail;
    await screen.rerender(<WorkflowBoardPage />);
    const execCardButton = screen.container.querySelector<HTMLElement>(
      `[data-board-card-id="${CARD_1}"] button:not([data-board-drag-handle])`,
    )!;
    execCardButton.focus();
    await userEvent.keyboard("{Alt>}{ArrowRight}{/Alt}");
    await expect
      .element(browserPage.getByRole("heading", { name: "Accept change?" }))
      .toBeVisible();
    await browserPage.getByRole("button", { name: "Accept change" }).click();
    await expect
      .element(browserPage.getByRole("button", { name: "Inspect acceptance blockers" }))
      .toBeVisible();
    await browserPage.getByRole("button", { name: "Inspect acceptance blockers" }).click();
    expect(state.search.stage).toBe("ship");
    expect(state.search.card).toBe(CARD_1);
  });

  it("accepts only a compared current CLI title with operate permission", async () => {
    const digest = `sha256:${"a".repeat(64)}`;
    const base = makeDetail();
    const card = { ...base, spec: { ...base.spec, specDigest: digest } };
    const subject: WorkflowBoardCliTitleReconciliation = {
      schemaVersion: 1,
      projectId: card.projectId,
      cardId: card.cardId,
      expectedRevision: card.revision,
      expectedSpecDigest: digest,
      importedSourceDigest: digest,
      currentSourceDigest: `sha256:${"b".repeat(64)}`,
      sourceSpecId: "source-title",
      sourceSpecPath: WorkflowBoardArtifactKey.make(".legion-cli/specs/source-title.md"),
      sourceSpecDigest: digest,
      originalTitle: card.title,
      currentNativeTitle: card.title,
      proposedTitle: "Revised source title",
      subjectDigest: digest,
    };
    setup({ titleReconciliationPreview: subject, canOperate: false });
    await using screen = await render(
      <CliTitleReconciliation environmentId={ENV_ID} card={card} historyOnly={false} />,
    );
    await screen.getByText("Reconcile CLI title", { exact: true }).click();
    expect(state.requestedQueryKinds.has("titleReconciliationPreview")).toBe(false);
    await screen.getByRole("button", { name: "Compare source title" }).click();
    await expect.element(screen.getByText("Revised source title", { exact: true })).toBeVisible();
    const accept = screen.getByRole("button", { name: "Accept CLI title" });
    await expect.element(accept).not.toBeInTheDocument();
    state.canOperate = true;
    await screen.rerender(
      <CliTitleReconciliation
        environmentId={ENV_ID}
        card={{ ...card, revision: PositiveInt.make(card.revision + 1) }}
        historyOnly={false}
      />,
    );
    await expect.element(accept).not.toBeInTheDocument();
    await screen.rerender(
      <CliTitleReconciliation environmentId={ENV_ID} card={card} historyOnly={false} />,
    );
    await accept.click();
    expect(state.calls.at(-1)).toEqual([
      "workflow board accept CLI title reconciliation",
      { commandId: expect.any(String), subject },
    ]);
    await expect
      .element(screen.getByRole("status"))
      .toHaveTextContent("The accepted title requires a new Spec review.");
  });

  it("runs only the inspected adopted output subject and retains receipts after Check removal", async () => {
    const digest = `sha256:${"b".repeat(64)}`;
    const time = IsoDateTime.make("2026-11-24T00:03:00.000Z");
    const approvalId = WorkflowBoardApprovalId.make("output-approval");
    const path = WorkflowBoardNonGitArtifactKey.make("observed/result.txt");
    const argv = ["node", "observe.mjs"] as const;
    const card = makeDetail({
      stage: "execute",
      revision: PositiveInt.make(6),
      planApprovalStatus: "valid",
      spec: { ...makeDetail().spec, specDigest: digest },
      planApproval: {
        id: approvalId,
        gate: "plan",
        status: "valid",
        revision: PositiveInt.make(4),
        artifactDigest: digest,
        specDigest: digest,
        wireframesDigest: null,
        planDigest: digest,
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
        tasks: [
          {
            taskId: "OUTPUT-TASK",
            title: "Observe output",
            filesAllowed: [path],
            expectedArtifacts: [WorkflowBoardArtifactKey.make(path)],
            verificationCommands: [argv],
            testingMethod: "existing-checks",
          },
        ],
        checks: [{ id: "OUTPUT-CHECK", ownerTaskId: "OUTPUT-TASK", argv }],
        acMappings: [],
        planDigest: digest,
        tasksDigest: digest,
        updatedAt: time,
      },
    });
    const source = {
      projectId: card.projectId,
      cardId: card.cardId,
      cardRevision: card.revision,
      planApprovalId: approvalId,
      planDigest: digest,
      specDigest: digest,
      planMappingDigest: digest,
      sourceDigest: digest,
      planManifestDigest: digest,
      sourceSpecId: "SOURCE-SPEC",
      sourceTaskKey: "source-task",
      sourceTaskDigest: digest,
      sourceRefs: [{ path: WorkflowBoardArtifactKey.make("source/tasks.json"), digest }],
      taskId: "OUTPUT-TASK",
      checkId: "OUTPUT-CHECK",
      commandIndex: NonNegativeInt.make(0),
      argvDigest: digest,
      commandFingerprint: "b".repeat(64),
      taskContractDigest: digest,
      outputPath: path,
    };
    setup({
      canOperate: false,
      outputPreview: { source, sourceSubjectDigest: digest },
      outputHistory: { receipts: [], truncated: false },
    });
    await using screen = await render(
      <WorkflowBoardCliVerificationOutput environmentId={ENV_ID} card={card} showRun />,
    );
    expect(state.requestedQueryKinds.has("outputHistory")).toBe(false);
    await screen.getByText("Adopted verification output", { exact: true }).click();
    await expect.element(screen.getByText("No output observations recorded.")).toBeVisible();
    expect(state.requestedQueryKinds.has("outputPreview")).toBe(false);
    await screen.getByRole("combobox", { name: "Inspect verification output" }).click();
    await browserPage.getByRole("option", { name: "OUTPUT-CHECK" }).click();
    await expect.element(screen.getByText(path, { exact: true })).toBeVisible();
    const run = screen.getByRole("button", { name: "Run to observe output" });
    await expect.element(run).not.toBeInTheDocument();

    state.canOperate = true;
    const updated = { ...card, revision: PositiveInt.make(7) };
    await screen.rerender(
      <WorkflowBoardCliVerificationOutput environmentId={ENV_ID} card={updated} showRun />,
    );
    await expect
      .element(screen.getByText("The approved output scope changed. Refresh to inspect it again."))
      .toBeVisible();
    await expect.element(run).not.toBeInTheDocument();
    await screen.rerender(
      <WorkflowBoardCliVerificationOutput environmentId={ENV_ID} card={card} showRun />,
    );
    await run.click();
    const retry = screen.getByRole("button", { name: "Retry same output attempt" });
    await expect.element(retry).toBeVisible();
    const input = state.calls.at(-1)?.[1] as WorkflowBoardRunCliVerificationOutputInput;
    expect(input).toMatchObject({
      projectId: PROJECT_ID,
      cardId: CARD_1,
      checkId: source.checkId,
      expectedRevision: card.revision,
      expectedSourceSubjectDigest: digest,
    });
    const receipt: WorkflowBoardVerificationOutputReceipt = {
      schemaVersion: "legioncode-verification-output-receipt/v1",
      receiptDigest: `sha256:${"c".repeat(64)}`,
      claimRecordDigest: digest,
      recordedAt: time,
      input: {
        source,
        commandId: input.commandId,
        requestDigest: digest,
        claimId: "owned-output-claim",
        receiptId: "output-receipt",
        checkoutDigest: digest,
        runnerDigest: digest,
        beforeProductSnapshotDigest: digest,
        afterProductSnapshotDigest: digest,
        beforeSourceInputsDigest: digest,
        afterSourceInputsDigest: digest,
        beforeInventoryDigest: digest,
        afterInventoryDigest: `sha256:${"d".repeat(64)}`,
        exitCode: 0,
        stdoutDigest: digest,
        before: null,
        after: { sha256: digest, mode: "100644", bytes: NonNegativeInt.make(42) },
        integrity: "untrusted",
        confidentiality: "sealed",
        observedBoundary: "native-check-product-inputs-plus-exact-output/v1",
      },
    };
    state.outputRunReceipt = receipt;
    await retry.click();
    expect(state.calls.at(-1)?.[1]).toEqual(input);
    state.outputHistory = { receipts: [receipt], truncated: false };
    await screen.rerender(
      <WorkflowBoardCliVerificationOutput
        environmentId={ENV_ID}
        card={{ ...updated, plan: { ...card.plan!, checks: [] } }}
        showRun
      />,
    );
    await expect
      .element(screen.getByRole("combobox", { name: "Inspect verification output" }))
      .not.toBeInTheDocument();
    await screen.getByText(path, { exact: true }).click();
    await expect.element(screen.getByText(receipt.receiptDigest, { exact: true })).toBeVisible();
  });

  it("requires explicit local details for each imported manual or external method", async () => {
    setup();
    const useCatalog = vi.fn();
    await using screen = await render(
      <WorkflowBoardCliMethodAuthoring
        disabled={false}
        onUseCatalog={useCatalog}
        source={{
          sourceDigest: "sha256:source-methods",
          manifestDigest: "sha256:method-manifest",
          historicalDigest: "sha256:method-history",
          requiredLocalFields: ["phase", "boundary", "fixtures", "route"],
          criteria: [
            {
              criterionId: "AC-1",
              taskIds: ["task"],
              notApplicableWhen: "Account creation is disabled.",
              methodSelection: "explicit_method",
              sourceKey: "acceptanceMappings/0",
              sourceDigest: "sha256:criterion-methods",
              methods: [
                {
                  id: "review-account",
                  kind: "manual",
                  procedure: "Read the sample account.",
                  expectedObservation: "The account can be opened.",
                  sourceDigest: "sha256:manual",
                },
                {
                  id: "external-report",
                  kind: "external",
                  procedure: "Read the signed report.",
                  expectedObservation: "The report identifies the sampled account.",
                  sourceDigest: "sha256:external",
                },
              ],
            },
          ],
        }}
      />,
    );
    await screen.getByText("Prepare imported acceptance methods", { exact: true }).click();
    const load = screen.getByRole("button", { name: "Load authored methods into Plan" });
    await expect.element(load).toBeDisabled();
    const manual = screen.getByRole("group", { name: "review-account" });
    await manual
      .getByRole("checkbox", { name: "Use real pre-delivery manual observation" })
      .click();
    await manual.getByRole("checkbox", { name: "No fixtures required" }).click();
    const external = screen.getByRole("group", { name: "external-report" });
    await external
      .getByRole("checkbox", { name: "Use real pre-delivery external observation" })
      .click();
    await expect.element(load).toBeDisabled();
    await external
      .getByRole("textbox", { name: "Local fixtures for external-report" })
      .fill("Report sample\nValidation account");
    await external
      .getByRole("textbox", { name: "External evidence source for external-report" })
      .fill("Release evidence store");
    await load.click();
    expect(useCatalog).toHaveBeenCalledExactlyOnceWith([
      {
        criterionId: "AC-1",
        methods: [
          {
            id: "review-account",
            kind: "manual",
            taskIds: ["task"],
            mapping: {
              criterionId: "AC-1",
              method: "manual",
              acceptanceProcedure: {
                id: "review-account",
                procedure: "Read the sample account.",
                expectedObservation: { kind: "observation", text: "The account can be opened." },
                phase: "preDelivery",
                boundary: "real",
                fixtures: [],
                applicabilityCondition: "Account creation is disabled.",
              },
            },
          },
          {
            id: "external-report",
            kind: "external",
            taskIds: ["task"],
            mapping: {
              criterionId: "AC-1",
              method: "external",
              externalSource: "Release evidence store",
              acceptanceProcedure: {
                id: "external-report",
                procedure: "Read the signed report.",
                expectedObservation: {
                  kind: "observation",
                  text: "The report identifies the sampled account.",
                },
                phase: "preDelivery",
                boundary: "real",
                fixtures: ["Report sample", "Validation account"],
                applicabilityCondition: "Account creation is disabled.",
              },
            },
          },
        ],
      },
    ]);
  });

  it("authors the exact integrated Check with a fresh local procedure", async () => {
    setup();
    const useCatalog = vi.fn();
    await using screen = await render(
      <WorkflowBoardCliMethodAuthoring
        disabled={false}
        onUseCatalog={useCatalog}
        source={{
          sourceDigest: "sha256:source-integration",
          manifestDigest: "sha256:integration-manifest",
          historicalDigest: "sha256:integration-history",
          integrationSource: {
            path: ".legion-cli/workflow/plan-approval.yaml",
            digest: "sha256:source-plan",
          },
          requiredLocalFields: ["procedure", "phase", "boundary", "fixtures", "route"],
          criteria: [
            {
              criterionId: "AC-1",
              taskIds: ["core", "client"],
              notApplicableWhen: null,
              methodSelection: "explicit_method",
              sourceKey: "acceptanceMappings/0",
              sourceDigest: "sha256:source-mapping",
              methods: [
                {
                  id: "integrated-check",
                  kind: "integrationCheck",
                  sourceCommand: "node scripts/integration.mjs",
                  argv: ["node", "scripts/integration.mjs"],
                  expectedObservation: {
                    kind: "checkObservation",
                    text: "The client reads the server response.",
                  },
                  sourceDigest: "sha256:integration-option",
                },
              ],
            },
          ],
        }}
      />,
    );
    await screen.getByText("Prepare imported acceptance methods", { exact: true }).click();
    await expect
      .element(screen.getByText("node scripts/integration.mjs", { exact: true }))
      .toBeVisible();
    const load = screen.getByRole("button", { name: "Load authored methods into Plan" });
    await screen
      .getByRole("checkbox", { name: "Use a real pre-delivery integration Check" })
      .click();
    await screen.getByRole("checkbox", { name: "No fixtures required" }).click();
    await expect.element(load).toBeDisabled();
    await screen
      .getByRole("textbox", { name: "Native integration procedure for integrated-check" })
      .fill("Inspect the assembled client and server run.");
    await load.click();
    expect(useCatalog).toHaveBeenCalledExactlyOnceWith(
      [
        {
          criterionId: "AC-1",
          methods: [
            {
              id: "integrated-check",
              kind: "integrationCheck",
              taskIds: ["core", "client"],
              mapping: {
                criterionId: "AC-1",
                method: "automated",
                checkIds: ["integrated-check"],
                acceptanceProcedure: {
                  id: "integrated-check",
                  procedure: "Inspect the assembled client and server run.",
                  expectedObservation: {
                    kind: "checkObservation",
                    text: "The client reads the server response.",
                  },
                  phase: "preDelivery",
                  boundary: "real",
                  fixtures: [],
                },
              },
            },
          ],
        },
      ],
      [
        {
          id: "integrated-check",
          criterionId: "AC-1",
          argv: ["node", "scripts/integration.mjs"],
          description: "The client reads the server response.",
        },
      ],
    );
  });

  it("adopts the reviewed source decision graph while its answers remain historical", async () => {
    const base = makeDetail();
    const alternative = (id: string) => ({
      id,
      name: id,
      behavior: `Use ${id} for storage`,
      constraints: [],
      failureImplications: ["Storage unavailable"],
      testingApproach: "Run the migration",
      tradeoffs: ["Local only"],
    });
    const pending = {
      status: "pending",
      manifestDigest: null,
      subjectDigest: null,
      predecessorReceiptId: null,
      currentReceiptId: null,
      approvedSpecReceiptId: null,
      blocker: null,
    } as const;
    const card = {
      ...base,
      cliAdoptionReview: { sourceDigest: "sha256:cli-decisions", spec: pending, plan: pending },
    };
    setup({
      cliDecisionAdoption: {
        schemaVersion: "legioncode-cli-decision-adoption/v1",
        projectId: PROJECT_ID,
        cardId: CARD_1,
        cardRevision: PositiveInt.make(base.revision),
        sourceDigest: "sha256:cli-decisions",
        specManifestDigest: "sha256:original-spec-manifest",
        existingGraphDigest: "sha256:source-graph",
        mappedGraphDigest: null,
        comparisonMappingDigest: null,
        comparisons: [
          {
            id: "storage-design",
            decisionId: "D-next",
            stageId: "architecture",
            alternatives: [alternative("sqlite"), alternative("flat-file")],
            recommendation: "sqlite",
            selectedOptionId: "flat-file",
            rationale: "Prior tool choice",
          },
        ],
        authority: "unverifiedSource",
        requiresNativeResolution: true,
        verdict: "adoptable",
        blockers: [],
        graphDigest: "sha256:source-graph",
        adoptionDigest: "sha256:previewed-graph",
        proposal: {
          graph: {
            schemaVersion: "legioncode-decisions/v1",
            nodes: [
              { decisionId: "D-base", kind: "fact", blocking: true, prerequisiteIds: [] },
              { decisionId: "D-next", kind: "design", blocking: true, prerequisiteIds: ["D-base"] },
            ],
          },
          decisions: [
            {
              id: "D-base",
              statement: "Existing storage",
              status: "accepted",
              planning: {
                id: "D-base",
                name: "Storage",
                question: "Which storage is required?",
                kind: "fact",
                blocking: true,
                prerequisiteIds: [],
                evidence: [],
                options: [],
                resolution: {
                  disposition: "answered",
                  response: "SQLite",
                  resolvedAt: "2026-11-28T12:00:00Z",
                },
              },
            },
          ],
        },
      },
    });
    await using screen = await render(
      <WorkflowBoardCliDecisionAdoption
        card={card}
        environmentId={ENV_ID}
        onActionError={vi.fn()}
      />,
    );
    expect(state.requestedQueryKinds.has("cliDecisionAdoption")).toBe(false);
    await screen.getByRole("button", { name: "Review imported decisions" }).click();
    await expect
      .element(screen.getByText("Historical answer SQLite", { exact: true }))
      .toBeVisible();
    await expect.element(screen.getByText("Requires D-base", { exact: true })).toBeVisible();
    await screen.getByRole("button", { name: "Adopt decision prerequisites" }).click();
    expect(state.calls).toContainEqual([
      "workflow board adopt CLI decision graph",
      {
        projectId: PROJECT_ID,
        cardId: CARD_1,
        expectedRevision: base.revision,
        expectedSpecManifestDigest: "sha256:original-spec-manifest",
        expectedAdoptionDigest: "sha256:previewed-graph",
      },
    ]);
    await expect
      .element(screen.getByText("Decision prerequisites adopted.", { exact: true }))
      .toBeVisible();
    const choice = screen.getByRole("button", { name: "Record native design choice" });
    await screen.getByText("storage-design · architecture", { exact: true }).click();
    await expect.element(screen.getByText("Prior tool choice", { exact: true })).toBeVisible();
    await expect.element(choice).not.toBeInTheDocument();
    if (!state.cliDecisionAdoption) throw new Error("Expected decision preview");
    state.cliDecisionAdoption = {
      ...state.cliDecisionAdoption,
      mappedGraphDigest: "sha256:source-graph",
      comparisonMappingDigest: "sha256:comparison-mapping",
    };
    await screen.rerender(
      <WorkflowBoardCliDecisionAdoption
        card={card}
        environmentId={ENV_ID}
        onActionError={vi.fn()}
      />,
    );
    await expect.element(choice).toBeDisabled();
    await screen.getByLabelText("Choose a native design option").click();
    await screen.getByRole("option", { name: "sqlite", exact: true }).click();
    await screen.getByLabelText("Native choice rationale").fill("Keep the required transactions.");
    await choice.click();
    expect(state.calls).toContainEqual([
      "workflow board select CLI comparison option",
      {
        projectId: PROJECT_ID,
        cardId: CARD_1,
        comparisonId: "storage-design",
        optionId: "sqlite",
        rationale: "Keep the required transactions.",
        expectedRevision: base.revision,
        expectedMappingDigest: "sha256:comparison-mapping",
      },
    ]);
  });

  it("keeps a task-owned Check and human procedure as separate imported methods", async () => {
    const use = vi.fn();
    await using screen = await render(
      <WorkflowBoardCliMethodAuthoring
        disabled={false}
        onUseCatalog={use}
        source={{
          sourceDigest: "sha256:exact-source",
          manifestDigest: "sha256:exact-manifest",
          historicalDigest: "sha256:historical-method",
          criteria: [
            {
              criterionId: "AC-1",
              taskIds: ["task"],
              notApplicableWhen: null,
              methodSelection: "explicit_method",
              sourceKey: "acceptanceMappings/AC-1",
              sourceDigest: "sha256:source-methods",
              methods: [
                {
                  id: "task-command",
                  kind: "taskCheck",
                  taskId: "task",
                  sourceCommand: "node scripts/task.mjs",
                  argv: ["node", "scripts/task.mjs"],
                  expectedObservation: {
                    kind: "checkObservation",
                    text: "Input identity is retained.",
                  },
                  sourceDigest: "sha256:source-check",
                  requiredLocalFields: ["procedure", "phase", "boundary", "fixtures", "route"],
                },
                {
                  id: "manual-alternative",
                  kind: "manual",
                  procedure: "Inspect the task output.",
                  expectedObservation: { kind: "observation", text: "The output is unchanged." },
                  sourceDigest: "sha256:source-manual",
                  requiredLocalFields: ["phase", "boundary", "fixtures", "route"],
                },
              ],
            },
          ],
        }}
      />,
    );
    await screen.getByText("Prepare imported acceptance methods", { exact: true }).click();
    await screen
      .getByLabelText("Native task Check procedure for task-command")
      .fill("Run the exact task input Check.");
    await screen.getByRole("checkbox", { name: "Use a real pre-delivery task Check" }).click();
    await screen
      .getByRole("checkbox", { name: "Use real pre-delivery manual observation" })
      .click();
    const commit = screen.getByRole("button", { name: "Load authored methods into Plan" });
    await expect.element(commit).toBeDisabled();
    for (const method of ["task-command", "manual-alternative"]) {
      await screen
        .getByRole("group", { name: method })
        .getByRole("checkbox", { name: "No fixtures required" })
        .click();
    }
    await commit.click();
    expect(use).toHaveBeenCalledWith(
      [
        expect.objectContaining({
          methods: [
            expect.objectContaining({
              id: "task-command",
              kind: "taskCheck",
              mapping: expect.objectContaining({ method: "automated", checkIds: ["task-command"] }),
            }),
            expect.objectContaining({ id: "manual-alternative", kind: "manual" }),
          ],
        }),
      ],
      [
        {
          id: "task-command",
          criterionId: "AC-1",
          ownerTaskId: "task",
          argv: ["node", "scripts/task.mjs"],
          description: "Input identity is retained.",
        },
      ],
    );
  });

  it.each([
    { mode: "complete source", required: [] },
    { mode: "risk exit", required: ["riskProbeExit"] },
    { mode: "retirement checks", required: ["retirementChecks"] },
  ] as const)(
    "adopts the exact reviewed CLI source through the distinct native draft action with $mode",
    async ({ required }) => {
      const proposal = {
        source: {
          path: ".legion-cli/workflow/spec-checked/preparation.yaml",
          digest: "sha256:prep",
          schemaVersion: "legion-cli-workflow-preparation/v1",
          assessmentSchemaVersion: "legion-cli-workflow-assessment/v1",
          policyVersion: NonNegativeInt.make(2),
          specId: "spec-checked",
          inputFingerprint: "source-input",
          predecessorSpecId: null,
        },
        artifactIdentityRule: "Deterministic initial source artifact IDs",
        specPreparationObligations: null,
        planPreparationArtifacts: [],
        specReadiness: null,
        planReadiness: null,
        knowledgeSources: [],
        diagnostics: [],
        requiresNativeApproval: true,
      } as const;
      setup({
        projectProductWorkflowVersion: required.length === 0 ? 40 : 42,
        previewCliImportResult: {
          projectId: PROJECT_ID,
          sourcePath: WorkflowBoardArtifactKey.make(".legion-cli"),
          specId: "spec-checked",
          title: "Prepared CLI work",
          stage: "spec",
          status: "blocked",
          existingCardId: null,
          alreadyImported: false,
          activeLocks: [],
          staleLocks: [],
          canApply: false,
          refusalReason: "Policy-2 preparation requires native adoption.",
          tasks: [],
          decisionIds: [],
          assumptionIds: [],
          acceptanceCriterionIds: [],
          historicalReceipts: [],
          unsupportedPolicies: [],
          missingLogNotes: [],
          warnings: [],
          sourceDigest: "sha256:captured-source",
          adoptionCompatibility: {
            schemaVersion: "legioncode-cli-adoption-compatibility/v1",
            verdict: required.length === 0 ? "supportedDraft" : "needsNativeInput",
            ...(required.length === 0 ? {} : { requiredNativeInputs: required }),
            blockers: [],
            sourceDigest: "sha256:captured-source",
            proposalDigest: "sha256:exact-proposal",
            specManifestDigest: "sha256:exact-spec",
            planManifestDigest: "sha256:exact-plan",
            compatibilityDigest: "sha256:reviewed",
          },
          specManifest: [
            {
              specId: "spec-checked",
              specPath: WorkflowBoardArtifactKey.make(".legion-cli/specs/spec-checked/SPEC.md"),
              preparationPath: WorkflowBoardArtifactKey.make(proposal.source.path),
              preparationDigest: proposal.source.digest,
              preparationPolicyVersion: PositiveInt.make(2),
              preparationReview: {
                schemaVersion: proposal.source.schemaVersion,
                nativePreparationProposal: proposal,
                assessment: {
                  schemaVersion: proposal.source.assessmentSchemaVersion,
                  policyVersion: PositiveInt.make(2),
                  specId: proposal.source.specId,
                  inputFingerprint: proposal.source.inputFingerprint,
                  stageDecisions: [],
                  unresolvedDecisions: [],
                },
                specArtifacts: [],
                planArtifacts: [],
                sourceDocument: {},
              },
            },
          ],
        },
      });
      await using screen = await render(<WorkflowBoardPage />);
      await screen.getByRole("button", { name: "Import CLI project" }).click();
      await browserPage.getByRole("button", { name: "Preview import" }).click();
      await expect
        .element(browserPage.getByRole("button", { name: "Apply import" }))
        .toBeDisabled();
      const adopt = browserPage.getByRole("button", { name: "Adopt native draft" });
      if (required.length > 0) {
        await expect.element(adopt).not.toBeInTheDocument();
        state.projectProductWorkflowVersion = 43;
        await screen.rerender(<WorkflowBoardPage />);
        await expect.element(adopt).toBeEnabled();
      }
      await expect.element(adopt).toBeEnabled();
      await expect
        .element(browserPage.getByText("CLI import blocked", { exact: true }))
        .not.toBeInTheDocument();
      await adopt.click();
      expect(state.calls).toContainEqual([
        "workflow board adopt assessed CLI draft",
        expect.objectContaining({
          expectedCompatibilityDigest: "sha256:reviewed",
          draft: expect.objectContaining({
            source: expect.objectContaining({
              projectId: PROJECT_ID,
              specId: "spec-checked",
              expectedSourceDigest: "sha256:captured-source",
            }),
            preparationProposal: proposal,
          }),
        }),
      ]);
      expect(state.calls.map(([name]) => name)).not.toContain("workflow board apply cli import");
    },
  );

  it("confirms exact CLI draft mappings separately from native approval", async () => {
    const spec = {
      status: "confirmable",
      manifestDigest: "sha256:cli-spec-manifest",
      subjectDigest: "sha256:digest-1",
      predecessorReceiptId: "prior-spec-mapping",
      currentReceiptId: null,
      approvedSpecReceiptId: null,
      blocker: null,
    } as const;
    const plan = {
      ...spec,
      status: "pending",
      manifestDigest: "sha256:cli-plan-manifest",
      subjectDigest: null,
      predecessorReceiptId: null,
    } as const;
    const review = { sourceDigest: "sha256:cli-source", spec, plan };
    setup({
      projectProductWorkflowVersion: 40,
      search: { card: CARD_1, stage: "spec" },
      cardDetail: makeDetail({ cliAdoptionReview: review }),
    });
    state.snapshot = {
      ...state.snapshot!,
      cards: [makeSummary({ cardId: CARD_1, title: "Feature A" })],
    };
    await using screen = await render(<WorkflowBoardPage />);
    await expect
      .element(screen.getByRole("button", { name: "Approve spec", exact: true }))
      .toBeDisabled();
    await screen.getByRole("button", { name: "Confirm Spec mapping" }).click();
    expect(state.calls).toContainEqual([
      "confirm CLI Spec mapping",
      {
        cardId: CARD_1,
        projectId: PROJECT_ID,
        receiptId: expect.any(String),
        expectedRevision: state.cardDetail!.revision,
        expectedSpecDigest: spec.subjectDigest,
        expectedManifestDigest: spec.manifestDigest,
        predecessorReceiptId: "prior-spec-mapping",
      },
    ]);
    await expect
      .element(screen.getByText("Mapping confirmed. Review the native approval separately."))
      .toBeVisible();
    expect(state.calls.map(([name]) => name)).not.toContain("workflow board approve spec");

    const draft = {
      lenses: [],
      alternatives: [],
      alternativesRevisionCount: NonNegativeInt.make(0),
      selectedAlternativeId: null,
      selectionRationale: null,
      strategy: "custom",
      strategyRationale: "Keep the original interface",
      strategyMetadata: {
        outcomes: [
          {
            id: "outcome",
            statement: "Retain interface",
            criterionIds: ["AC-1"],
            taskIds: ["task"],
          },
        ],
      },
      granularity: null,
      tasks: [
        {
          taskId: "task",
          title: "Mapped source task",
          blockedBy: [],
          blocks: [],
          filesAllowed: ["src/input.ts"],
          filesForbidden: [],
          expectedArtifacts: [],
          verificationCommands: [["git", "diff", "--exit-code"]],
          testingMethod: "existing-checks",
          testingIntent: { behavior: "Retain exact input", testInterface: "git diff --exit-code" },
        },
      ],
      checks: [
        {
          id: "source-check",
          ownerTaskId: "task",
          argv: ["git", "diff", "--exit-code"],
          description: "exit code 0",
        },
      ],
      acMappings: [],
      acceptanceMethodCatalog: [
        {
          criterionId: "AC-1",
          methods: [
            {
              id: "price",
              kind: "assurance",
              taskIds: ["task"],
              assurance: {
                expectedObservation: "Original price assertion",
                phase: "preDelivery",
                boundary: "real",
                predicate: {
                  kind: "assuranceResult",
                  validatorId: "native-price",
                  assetEntryId: "configured-validator",
                  assetEntryDigest: `sha256:${"a".repeat(64)}`,
                  bindingDigest: `sha256:${"b".repeat(64)}`,
                },
              },
            },
          ],
        },
      ],
      planDigest: null,
      tasksDigest: null,
      updatedAt: IsoDateTime.make("2026-11-28T00:00:00Z"),
    } satisfies WorkflowBoardPlanDocument;
    const planReview = {
      ...review,
      sourceOmitsGranularity: true,
      spec: { ...spec, status: "approved", currentReceiptId: "exact-spec" },
      plan: {
        ...plan,
        status: "blocked",
        blocker: "Save the exact Plan.",
        approvedSpecReceiptId: "exact-spec",
      },
      suggestedPlan: draft,
    } as const;
    state.search = { card: CARD_1, stage: "plan" };
    state.snapshot = {
      ...state.snapshot!,
      cards: [makeSummary({ cardId: CARD_1, title: "Feature A", stage: "plan" })],
    };
    state.cardDetail = makeDetail({
      stage: "plan",
      specApprovalStatus: "valid",
      cliAdoptionReview: planReview,
    });
    await screen.rerender(<WorkflowBoardPage />);
    await screen.getByRole("button", { name: "Load mapped Plan fields" }).click();
    await expect.element(screen.getByText("Unset in the source", { exact: true })).toBeVisible();
    await screen.getByRole("button", { name: "Save plan" }).click();
    const savedPlan = state.calls.find(([name]) => name === "workflow board update plan")?.[1];
    expect(savedPlan).toMatchObject({
      strategy: "custom",
      strategyRationale: draft.strategyRationale,
      strategyMetadata: draft.strategyMetadata,
      tasks: draft.tasks,
      checks: draft.checks,
      acMappings: draft.acMappings,
      acceptanceMethodCatalog: draft.acceptanceMethodCatalog ?? null,
    });
    expect(savedPlan).not.toHaveProperty("granularity");

    const planDigest = "sha256:exact-saved-plan";
    state.cardDetail = makeDetail({
      revision: PositiveInt.make(3),
      stage: "plan",
      specApprovalStatus: "valid",
      plan: { ...draft, planDigest },
      cliAdoptionReview: {
        ...review,
        sourceOmitsGranularity: true,
        spec: planReview.spec,
        plan: {
          ...planReview.plan,
          status: "confirmable",
          blocker: null,
          subjectDigest: planDigest,
        },
      },
    });
    await screen.rerender(<WorkflowBoardPage />);
    await screen.getByRole("button", { name: "Confirm Plan mapping" }).click();
    expect(state.calls).toContainEqual([
      "confirm CLI Plan mapping",
      {
        cardId: CARD_1,
        projectId: PROJECT_ID,
        receiptId: expect.any(String),
        expectedRevision: 3,
        expectedPlanDigest: planDigest,
        expectedManifestDigest: plan.manifestDigest,
        specReceiptId: "exact-spec",
      },
    ]);
    expect(state.calls.map(([name]) => name)).not.toContain("workflow board approve plan");
    await proveComponentAssuranceActions(screen, draft);
    await proveComponentAssuranceSetActions(screen, draft);
  });

  function setupCliImport() {
    const importedCardId = WorkflowCardId.make("cli-spec-t3-code-1");
    const blockingPolicy = {
      key: "sandbox.requireHardened",
      category: "sandbox",
      summary: "Requires hardened sandbox enforcement",
      configuredValue: "true",
      status: "unsupported" as const,
      blocksExecution: true,
      sourcePath: WorkflowBoardArtifactKey.make(".legion-cli/config.yaml"),
    };
    const missingLogNote = {
      taskId: "TSK-0002",
      checkId: "chk-cli-exec-1",
      relativePath: WorkflowBoardArtifactKey.make(
        ".legion-cli/cache/runs/execute-mviwmzlq-24861406/verify-1.log",
      ),
      command: "node --test packages/provider-mimo/qualification/cli.test.mjs",
      note: "Gitignored cache log missing on disk; verification command failed with exit 1.",
    };
    const executionEvidence: WorkflowBoardCliHistoricalExecutionEvidence = {
      source: {
        path: WorkflowBoardArtifactKey.make(".legion-cli/workflow/integration.yaml"),
        digest: "sha256:historical-integration",
      },
      schemaVersion: "legion-cli-integration/v1",
      specId: "spec-t3-code",
      approvalId: "original-cli-approval",
      planFingerprint: "original-plan",
      productFingerprint: "original-product",
      environmentFingerprint: "original-environment",
      documentStatus: "failed",
      updatedAt: null,
      executedAt: "2026-10-22T01:00:17.476Z",
      completedTaskIds: null,
      commands: [
        {
          index: NonNegativeInt.make(0),
          sourceValueDigest: "sha256:command",
          command: "node --test historical-integration.mjs",
          ok: false,
          started: true,
          status: 7,
          timedOut: true,
          error: "Recorded timeout",
          trustTier: "untrusted",
          trustTierNote: "Imported result; no native execution.",
          log: {
            path: "https://example.invalid/historical.log",
            presence: "missing",
            contentCaptured: false,
            diagnostic: "Recorded log is absent.",
          },
          diagnostics: [],
        },
        {
          index: NonNegativeInt.make(1),
          sourceValueDigest: "sha256:unknown-command",
          command: null,
          ok: null,
          started: null,
          status: null,
          timedOut: null,
          error: null,
          trustTier: null,
          trustTierNote: null,
          log: null,
          diagnostics: [],
        },
      ],
      omittedCommandCount: NonNegativeInt.make(1),
      omittedCommandsDigest: "sha256:omitted",
      diagnostics: ["One source command was omitted."],
    };
    const histReceipt = {
      id: "hist-execution",
      kind: "execution" as const,
      status: "historical" as const,
      sourcePath: WorkflowBoardArtifactKey.make(".legion-cli/workflow/integration.yaml"),
      recordedAt: "2026-10-22T01:00:17.476Z",
      recordedBy: "user",
      summary: "Recorded CLI execution",
      requiresNativeRevalidation: true,
      executionEvidence,
    };

    const importedDetail = makeDetail({
      cardId: importedCardId,
      title: "T3 Code",
      stage: "execute",
      status: "blocked",
      blockerSummary: "verification command failed with exit 1",
      nextAction: "acknowledge_policies",
      specApprovalStatus: "historical",
      planApprovalStatus: "historical",
      tasks: [
        {
          taskId: "TSK-0001",
          title: "Ready task",
          filesAllowed: [WorkflowBoardNonGitArtifactKey.make("apps/mobile/vite.config.ts")],
          testingMethod: "test-first",
          status: "todo",
        },
        {
          taskId: "TSK-0002",
          title: "Provider mimo qualification",
          filesAllowed: [
            WorkflowBoardNonGitArtifactKey.make(
              "packages/provider-mimo/qualification/cli.test.mjs",
            ),
          ],
          testingMethod: "test-first",
          status: "blocked",
        },
      ],
      checkReceipts: [
        {
          checkId: "chk-cli-exec-1",
          argv: ["node", "--test", "packages/provider-mimo/qualification/cli.test.mjs"],
          status: "historical",
          exitCode: 1,
          logRef: null,
          productSnapshotDigest: null,
          executedAt: null,
          updatedAt: IsoDateTime.make("2026-10-22T02:28:41.128Z"),
          staleReason: "imported_historical_cli_receipt",
        },
      ],
      reviewReport: {
        reviewId: "rev-cli-hist",
        stageRunId: "sr-cli-hist",
        threadId: null,
        status: "historical",
        verdict: "stale",
        summary: "Imported historical review",
        productSnapshotDigest: null,
        findings: [],
        createdAt: IsoDateTime.make("2026-10-22T02:28:41.128Z"),
        updatedAt: IsoDateTime.make("2026-10-22T02:28:41.128Z"),
        completedAt: null,
      },
      cliImport: {
        sourceSystem: "legion-cli",
        sourceCliDir: WorkflowBoardArtifactKey.make(".legion-cli"),
        sourceSpecId: "spec-t3-code",
        owner: "legioncode",
        importedAt: IsoDateTime.make("2026-11-27T00:00:00.000Z"),
        lastSyncedAt: IsoDateTime.make("2026-11-27T00:00:00.000Z"),
        sourceDigest: "sha256:cli-1",
        decisionIds: ["D-001", "D-002"],
        assumptionIds: ["ASM-0001"],
        acceptanceCriterionIds: ["AC-P0-01"],
        historicalReceipts: [histReceipt],
        unsupportedPolicies: [blockingPolicy],
        acknowledgedPolicies: [],
        missingLogNotes: [missingLogNote],
        preservedArtifactPaths: [WorkflowBoardArtifactKey.make("spec.md")],
        assurancePolicySummary: null,
      },
    });

    setup({
      previewCliImportResult: {
        projectId: PROJECT_ID,
        sourcePath: WorkflowBoardArtifactKey.make(".legion-cli"),
        sourceDigest: "sha256:preview-cli-source",
        adoptionCompatibility: {
          schemaVersion: "legioncode-cli-adoption-compatibility/v1",
          sourceDigest: "sha256:preview-cli-source",
          proposalDigest: "sha256:preparation-proposal",
          specManifestDigest: "sha256:spec-manifest",
          planManifestDigest: "sha256:plan-manifest",
          verdict: "unsupported",
          blockers: [
            {
              field: "plan.testingMethods",
              code: "unsupported",
              message: "The selected source Plan has an unsupported method route.",
            },
          ],
          compatibilityDigest: "sha256:compatibility-review",
        },
        specId: "spec-t3-code",
        title: "T3 Code",
        stage: "execute",
        status: "blocked",
        existingCardId: null,
        alreadyImported: false,
        specManifest: [
          {
            specId: "spec-t3-code",
            specPath: WorkflowBoardArtifactKey.make(".legion-cli/specs/spec-t3-code/SPEC.md"),
            preparationPath: WorkflowBoardArtifactKey.make(
              ".legion-cli/workflow/spec-t3-code/preparation.yaml",
            ),
            preparationDigest: "sha256:preparation",
            preparationPolicyVersion: PositiveInt.make(2),
            acceptanceReceipt: {
              sourcePath: ".legion-cli/workflow/spec-t3-code/acceptance.yaml",
              sourceDigest: "sha256:historical-acceptance",
              status: "historical",
              receipt: {
                schemaVersion: "legion-cli-acceptance-receipt/v1",
                specId: "spec-t3-code",
                approvalId: "cli-approval-exact",
                planFingerprint: "approved-plan",
                productFingerprint: "prior-product",
                recordedAt: "2026-10-22T01:00:17.476Z",
                recordedBy: "CLI reviewer",
              },
              entries: [
                {
                  criterionId: "AC-P0-02",
                  sourceStatus: "passed",
                  boundary: "unrecorded",
                  methodId: "exercise-owner-access",
                  selectedMethod: {
                    id: "exercise-owner-access",
                    kind: "manual",
                    expectedObservation: "Owner access is visible",
                    procedure: "Open the owner console with the staged credentials",
                  },
                  note: "Owner panel opened in the CLI session",
                  evidenceRef: "evidence/access.txt",
                },
              ],
              truncated: false,
              diagnostics: [],
              sourceDocument: { specId: "spec-t3-code" },
            },
            preparationReview: {
              strategyPreview: {
                nativePlanStrategyProposal: {
                  strategy: "outcomes",
                  strategyRationale: "Provisional scoped native outcomes",
                  authorityBoundary: "proposalOnly",
                  strategyMetadata: {
                    outcomes: [
                      {
                        id: "OUTCOME-storage",
                        statement: "Preserve current readers",
                        criterionIds: ["AC-P0-01"],
                        taskIds: ["TSK-0001"],
                      },
                    ],
                  },
                },
                strategy: {
                  kind: "expand-contract",
                  rationale: "Keep current reads while the new index loads",
                  outcomes: [
                    {
                      id: "O-storage",
                      statement: "Existing readers stay available",
                      acceptanceIds: ["AC-P0-01"],
                      taskIds: ["TSK-0001"],
                    },
                  ],
                  migration: {
                    compatibility: "Existing readers can query the old format",
                    transition: "Switch readers after the new index is available",
                    retirementTaskIds: ["TSK-0002"],
                    prerequisites: [
                      { path: "consumer-readiness.txt", digest: "declared-consumer-source" },
                    ],
                  },
                },
                diagnostics: [],
                prerequisites: [
                  {
                    path: "consumer-readiness.txt",
                    expectedDigest: "declared-consumer-source",
                    observedDigest: "changed-consumer-source",
                    status: "mismatch",
                  },
                ],
                prerequisitesTruncated: false,
              },
              comparisonPreview: {
                authorityBoundary: "historical_source",
                comparisons: [
                  {
                    id: "CMP-storage",
                    decisionId: "D-storage",
                    stageId: "architecture",
                    alternatives: [
                      {
                        id: "local",
                        name: "Local storage",
                        behavior: "Store archived data on this machine.",
                        usageExample: "Read an archived record offline.",
                        constraints: ["One checkout per archive."],
                        failureImplications: ["Recover a lost disk from backup."],
                        testingApproach: "Restore and read a local fixture.",
                        tradeoffs: ["Simple local access."],
                      },
                      {
                        id: "service",
                        name: "Hosted storage",
                        behavior: "Store archived data on the service.",
                        constraints: [],
                        failureImplications: ["No archive access during a service outage."],
                        testingApproach: "Check service recovery.",
                        tradeoffs: ["Requires a reachable service."],
                      },
                    ],
                    recommendation: "Prefer local storage for offline access.",
                    selectedOptionId: "local",
                    rationale: "Archive reads need to work offline.",
                    revisionCount: 1,
                  },
                ],
                history: [
                  {
                    sourcePath: ".legion-cli/workflow/spec-t3-code/comparison-history/earlier.yaml",
                    sourceDigest: "sha256:earlier-storage-comparison",
                    sourceDocument: null,
                    sourceText: "Earlier record preserved for inspection",
                  },
                ],
                diagnostics: ["Earlier comparison lacks structured alternatives."],
                historyTruncated: false,
              },
              planningDecisionPreview: {
                authority: "unverifiedSource",
                structurallyValid: false,
                sources: [
                  {
                    path: ".legion-cli/specs/spec-t3-code/SPEC.md",
                    digest: "sha256:planning-spec-source",
                    role: "selectedSpec",
                    unparsedDecisions: [],
                  },
                  {
                    path: ".legion-cli/discuss/DISCUSS.md",
                    digest: "sha256:planning-discuss-source",
                    role: "canonicalDiscuss",
                    unparsedDecisions: [{ id: "PLAN-MALFORMED", status: "unknown" }],
                  },
                ],
                selectedDecisions: [
                  {
                    id: "PLAN-SOURCE-1",
                    statement: "Preserve storage",
                    status: "accepted",
                    planning: {
                      id: "PLAN-SOURCE-1",
                      name: "Storage choice",
                      question: "Which original storage boundary?",
                      kind: "design",
                      blocking: false,
                      prerequisiteIds: [],
                      evidence: [
                        {
                          kind: "verified_execution",
                          statement: "Source claims storage execution",
                          path: "vendor/store.ts",
                          digest: "a".repeat(64),
                        },
                      ],
                      options: [
                        { id: "local", label: "Local storage", consequence: "Keep existing data" },
                      ],
                      recommendedOptionId: "local",
                      resolution: {
                        disposition: "answered",
                        response: "Keep local storage for now",
                        selectedOptionId: "local",
                        resolvedAt: "source-resolution-time",
                      },
                    },
                  },
                  {
                    id: "PLAN-SOURCE-2",
                    statement: "Check migration prerequisite",
                    status: "proposed",
                    planning: {
                      id: "PLAN-SOURCE-2",
                      name: "Migration prerequisite",
                      question: "Unresolved second source question",
                      kind: "fact",
                      blocking: true,
                      prerequisiteIds: ["PLAN-MISSING"],
                      evidence: [],
                      options: [],
                    },
                  },
                ],
                canonicalDecisions: [
                  {
                    id: "PLAN-SOURCE-1",
                    statement: "Preserve storage",
                    status: "proposed",
                    planning: {
                      id: "PLAN-SOURCE-1",
                      name: "Storage choice",
                      question: "Different current canonical storage boundary?",
                      kind: "design",
                      blocking: true,
                      prerequisiteIds: [],
                      evidence: [],
                      options: [],
                    },
                  },
                ],
                unresolvedBlockingIds: ["PLAN-SOURCE-2"],
                diagnostics: [
                  {
                    code: "source_equivocation",
                    decisionIds: ["PLAN-SOURCE-1"],
                    message:
                      ".legion-cli/discuss/DISCUSS.md differs from selected Spec; neither source grants native authority.",
                  },
                  {
                    code: "missing_prerequisite",
                    decisionIds: ["PLAN-SOURCE-2", "PLAN-MISSING"],
                    message: "Missing source prerequisite PLAN-MISSING",
                  },
                ],
              },
              testingMethodPreview: {
                evidenceBoundary: "declared_methodology",
                methods: [
                  {
                    taskId: "TSK-0001",
                    method: "regression-first",
                    behavior: "Existing membership remains valid after storage migration.",
                    testInterface: "Storage integration fixture with a prior account.",
                    limitations: ["Coverage requires a separate migration run."],
                  },
                ],
                diagnostics: ["testingMethods[2] refers to an unavailable task."],
              },
              nativeCheckTranslations: [
                {
                  criterionId: "AC-P0-01",
                  methodId: "check-storage",
                  kind: "task_check",
                  sourceCommand: 'cargo test "storage contracts"',
                  expectedObservation: "No storage regressions",
                  taskIds: ["TSK-0001"],
                  taskId: "TSK-0001",
                  plannedCheck: {
                    id: "check-storage",
                    criterionId: "AC-P0-01",
                    argv: ["cargo", "test", "storage contracts"],
                  },
                  limitations: ["Preview preserves evidence requirements"],
                },
              ],
              nativeAcceptancePlanProposals: [
                {
                  criterionId: "AC-P0-01",
                  methods: [
                    {
                      id: "check-storage",
                      kind: "taskCheck",
                      taskIds: ["TSK-0001"],
                      taskId: "TSK-0001",
                      sourceCommand: 'cargo test "storage contracts"',
                      plannedCheck: {
                        id: "check-storage",
                        criterionId: "AC-P0-01",
                        argv: ["cargo", "test", "storage contracts"],
                      },
                      expectedObservation: {
                        kind: "checkObservation",
                        text: "Storage survives restart and remains readable.",
                      },
                    },
                    {
                      id: "check-storage-integration",
                      kind: "integrationCheck",
                      taskIds: ["TSK-0001", "TSK-0002"],
                      sourceCommand: "node test/storage-integration.js",
                      plannedCheck: {
                        id: "check-storage-integration",
                        criterionId: "AC-P0-01",
                        argv: ["node", "test/storage-integration.js"],
                      },
                      expectedObservation: {
                        kind: "checkObservation",
                        text: "Existing accounts retain access after restart.",
                      },
                    },
                  ],
                  notApplicableWhen: "Storage feature is outside this deployment.",
                  authorityBoundary: "proposalOnly",
                  requiresNativeProcedureConfirmation: true,
                  requiresRouteConfirmation: true,
                },
              ],
              nativeAcceptancePlanProposalsTruncated: true,
              nativePreparationProposal: {
                source: {
                  path: ".legion-cli/workflow/spec-t3-code/preparation.yaml",
                  digest: "sha256:converted-preparation",
                  schemaVersion: "legion-cli-workflow-preparation/v1",
                  assessmentSchemaVersion: "legion-cli-workflow-assessment/v1",
                  policyVersion: NonNegativeInt.make(2),
                  specId: "spec-t3-code",
                  inputFingerprint: "source-input-fingerprint",
                  predecessorSpecId: "spec-initial",
                },
                artifactIdentityRule: "deterministic",
                specPreparationObligations: null,
                planPreparationArtifacts: [],
                specReadiness: null,
                planReadiness: {
                  gate: "plan",
                  ready: false,
                  stages: [{ stage: "architecture", state: "stale" }],
                  diagnostics: [
                    {
                      stage: "architecture",
                      code: "input_stale",
                      path: "intent.md",
                      message: "The exact prerequisite bytes changed.",
                    },
                  ],
                },
                knowledgeSources: [],
                diagnostics: [
                  {
                    field: "approval",
                    code: "native_authority_required",
                    message: "Native approval is required.",
                  },
                ],
                requiresNativeApproval: true,
              },
              nativeManualExternalProcedureProposals: [
                {
                  criterionId: "AC-P0-01",
                  methodId: "inspect-storage",
                  kind: "external",
                  procedure: "Read the signed storage validation report.",
                  expectedObservation:
                    "The report identifies this source and confirms account recovery.",
                  sourcePath: ".legion-cli/workflow/spec-t3-code/preparation.yaml",
                  sourceDigest: "sha256:procedure-source",
                  taskIds: ["TSK-0001"],
                  authorityBoundary: "proposalOnly",
                  requiresNativePhaseConfirmation: true,
                  requiresNativeRouteConfirmation: true,
                  requiresNativeApproval: true,
                },
              ],
              nativeCheckTranslationDiagnostics: ["AC-P0-02 requires an explicit method selection"],
              schemaVersion: "legion-cli-workflow-preparation/v1",
              assessment: {
                schemaVersion: "legion-cli-workflow-assessment/v1",
                policyVersion: PositiveInt.make(2),
                specId: "spec-t3-code",
                inputFingerprint: "source-input-fingerprint",
                predecessorSpecId: "spec-initial",
                unresolvedDecisions: ["D-storage"],
                stageDecisions: [
                  {
                    stage: "infrastructure-design",
                    decision: "not_applicable",
                    rationale: "Runs locally.",
                    evidenceRefs: ["assumption:local installation"],
                  },
                ],
              },
              specArtifacts: [],
              planArtifacts: [
                {
                  stage: "architecture",
                  path: ".legion-cli/plans/spec-t3-code/architecture.md",
                  digest: "source-artifact-digest",
                  inputs: [{ path: "intent.md", digest: "source-intent-digest" }],
                  fields: { decision: "Use SQLite" },
                },
              ],
              sourceDocument: {
                strategy: { kind: "expand-contract", rationale: "Keep local consumers working" },
              },
            },
          },
        ],
        activeLocks: [
          {
            kind: "engine_lock",
            relativePath: WorkflowBoardArtifactKey.make(".legion-cli/index/engine.lock"),
            status: "active",
            pid: PositiveInt.make(4242),
            runId: "run-active-1",
            startedAt: null,
            message: "CLI engine lock active",
          },
        ],
        staleLocks: [],
        canApply: false,
        refusalReason: "Active CLI run lock conflict detected; refusing takeover",
        tasks: [],
        decisionIds: ["D-001"],
        assumptionIds: ["ASM-0001"],
        acceptanceCriterionIds: ["AC-P0-01"],
        historicalReceipts: [histReceipt],
        unsupportedPolicies: [blockingPolicy],
        missingLogNotes: [missingLogNote],
        warnings: [],
      },
    });
    return { importedCardId, blockingPolicy, missingLogNote, histReceipt, importedDetail };
  }

  it("previews CLI import evidence while an active lock refuses takeover", async () => {
    setupCliImport();
    await using _desktop = await desktop();
    await using screen = await render(<WorkflowBoardPage />);

    await screen.getByRole("button", { name: "Import CLI project" }).click();
    await expect
      .element(browserPage.getByText("Active CLI run detected: takeover refused"))
      .toBeVisible();
    await expect
      .element(browserPage.getByText("Active CLI run lock conflict detected; refusing takeover"))
      .toBeVisible();
    await expect.element(browserPage.getByRole("button", { name: "Apply import" })).toBeDisabled();
    await browserPage.getByText("Preparation source review", { exact: true }).click();
    await browserPage.getByText("Source procedure proposals", { exact: true }).click();
    await expect
      .element(browserPage.getByText("Read the signed storage validation report.", { exact: true }))
      .toBeVisible();
    await expect
      .element(browserPage.getByText("sha256:procedure-source", { exact: true }))
      .toBeVisible();
    await expect
      .element(
        browserPage.getByText(
          "Confirm the native phase and execution route, then approve the procedure before collecting current evidence.",
          { exact: true },
        ),
      )
      .toBeVisible();
    const planningSource = browserPage.getByRole("region", {
      name: "Planning decision source review",
    });
    await expect.element(planningSource).toBeVisible();
    await expect
      .element(planningSource.getByText("Which original storage boundary?", { exact: true }))
      .not.toBeInTheDocument();
    await planningSource.getByText("Planning decision source bindings", { exact: true }).click();
    await expect
      .element(planningSource.getByText("sha256:planning-spec-source", { exact: true }))
      .toBeVisible();
    await expect
      .element(planningSource.getByText("sha256:planning-discuss-source", { exact: true }))
      .toBeVisible();
    await planningSource.getByText("Unparsed source decision records", { exact: true }).click();
    await expect.element(planningSource.getByText(/PLAN-MALFORMED/)).toBeVisible();
    await planningSource.getByText("Selected Spec decisions", { exact: true }).click();
    await planningSource.getByText("PLAN-SOURCE-1 · accepted", { exact: true }).click();
    await expect
      .element(planningSource.getByText("Which original storage boundary?", { exact: true }))
      .toBeVisible();
    await expect
      .element(planningSource.getByText("Keep local storage for now", { exact: true }))
      .toBeVisible();
    await expect
      .element(planningSource.getByText("source-resolution-time", { exact: true }))
      .toBeVisible();
    await planningSource.getByText("Source-authored evidence", { exact: true }).click();
    await expect
      .element(planningSource.getByText("verified_execution", { exact: true }))
      .toBeVisible();
    await expect
      .element(planningSource.getByText("vendor/store.ts", { exact: true }))
      .toBeVisible();
    await planningSource.getByText("Source decision options", { exact: true }).click();
    await expect
      .element(planningSource.getByText("Keep existing data", { exact: true }))
      .toBeVisible();
    await planningSource.getByText("PLAN-SOURCE-2 · proposed", { exact: true }).click();
    await expect
      .element(planningSource.getByText("Not recorded in source", { exact: true }).first())
      .toBeVisible();
    await planningSource
      .getByText("Current canonical discussion decisions", { exact: true })
      .click();
    await planningSource.getByText("PLAN-SOURCE-1 · proposed", { exact: true }).click();
    await expect
      .element(
        planningSource.getByText("Different current canonical storage boundary?", { exact: true }),
      )
      .toBeVisible();
    await planningSource.getByText("Planning decision diagnostics", { exact: true }).click();
    await expect
      .element(
        planningSource.getByText("Missing source prerequisite PLAN-MISSING", { exact: true }),
      )
      .toBeVisible();
    await expect.element(browserPage.getByText("Runs locally.", { exact: true })).toBeVisible();
    await browserPage.getByText("Source planning strategy", { exact: true }).click();
    await expect
      .element(
        browserPage.getByText("Switch readers after the new index is available", { exact: true }),
      )
      .toBeVisible();
    await expect.element(browserPage.getByText("Not recorded", { exact: true })).toBeVisible();
    await expect.element(browserPage.getByText("Digest mismatch", { exact: true })).toBeVisible();
    await expect
      .element(browserPage.getByText(/Observed digest.*changed-consumer-source/))
      .toBeVisible();
    await expect
      .element(browserPage.getByText("Provisional native Plan proposal", { exact: true }))
      .toBeVisible();
    await expect
      .element(browserPage.getByText("Provisional scoped native outcomes", { exact: true }))
      .toBeVisible();
    await expect.element(browserPage.getByRole("button", { name: "Apply import" })).toBeDisabled();
    await browserPage.getByText("Source design comparisons", { exact: true }).click();
    await browserPage.getByText("CMP-storage · architecture", { exact: true }).click();
    await expect
      .element(browserPage.getByText("Archive reads need to work offline.", { exact: true }))
      .toBeVisible();
    await expect
      .element(browserPage.getByText("Restore and read a local fixture.", { exact: true }))
      .toBeVisible();
    await browserPage
      .getByText(".legion-cli/workflow/spec-t3-code/comparison-history/earlier.yaml", {
        exact: true,
      })
      .click();
    await expect
      .element(browserPage.getByText("sha256:earlier-storage-comparison", { exact: true }))
      .toBeVisible();
    await browserPage.getByText("Source document", { exact: true }).first().click();
    await expect
      .element(browserPage.getByText("Earlier record preserved for inspection", { exact: true }))
      .toBeVisible();
    await browserPage.getByText("Declared testing methods", { exact: true }).click();
    await expect
      .element(browserPage.getByText("TSK-0001 · regression-first", { exact: true }))
      .toBeVisible();
    await expect
      .element(
        browserPage.getByText("Storage integration fixture with a prior account.", { exact: true }),
      )
      .toBeVisible();
    await expect
      .element(
        browserPage.getByText("testingMethods[2] refers to an unavailable task.", { exact: true }),
      )
      .toBeVisible();
    await expect
      .element(browserPage.getByRole("heading", { name: "Proposed native checks" }))
      .toBeVisible();
    await expect
      .element(browserPage.getByText('["cargo","test","storage contracts"]', { exact: true }))
      .toBeVisible();
    await expect
      .element(browserPage.getByText("AC-P0-02 requires an explicit method selection"))
      .toBeVisible();
    const provisional = browserPage.getByRole("region", { name: "Provisional acceptance Plan" });
    await expect.element(provisional).toBeVisible();
    await expect
      .element(
        provisional.getByText("Selection pending. The source stays under CLI ownership.", {
          exact: true,
        }),
      )
      .toBeVisible();
    await expect
      .element(provisional.getByText("Native procedure confirmation required", { exact: true }))
      .toBeVisible();
    await expect
      .element(provisional.getByText("Route confirmation required", { exact: true }))
      .toBeVisible();
    await expect
      .element(
        provisional.getByText(
          "The preview includes up to 100 criteria, 128 methods, and 256 KiB.",
          { exact: true },
        ),
      )
      .toBeVisible();
    await expect
      .element(
        provisional.getByText(
          "Some criterion proposals are omitted. Inspect the source document and diagnostics for remaining methods.",
          { exact: true },
        ),
      )
      .toBeVisible();
    await provisional.getByText("Criterion AC-P0-01", { exact: true }).click();
    await expect.element(provisional.getByText("check-storage", { exact: true })).toBeVisible();
    await expect
      .element(provisional.getByText("check-storage-integration", { exact: true }))
      .toBeVisible();
    await expect
      .element(
        provisional.getByText("Storage survives restart and remains readable.", { exact: true }),
      )
      .toBeVisible();
    await expect
      .element(
        provisional.getByText("Existing accounts retain access after restart.", { exact: true }),
      )
      .toBeVisible();
    await expect
      .element(provisional.getByText('["node","test/storage-integration.js"]', { exact: true }))
      .toBeVisible();
    await expect
      .element(provisional.getByText("TSK-0001 · TSK-0002", { exact: true }))
      .toBeVisible();
    await expect
      .element(
        provisional.getByText("Storage feature is outside this deployment.", { exact: true }),
      )
      .toBeVisible();
    await browserPage.getByText("Historical acceptance receipt", { exact: true }).click();
    await expect.element(browserPage.getByText("Boundary not recorded by source")).toBeVisible();
    await expect
      .element(browserPage.getByText(/Inspected method definition.*exercise-owner-access/))
      .toBeVisible();
    await expect
      .element(browserPage.getByText(/Expected observation.*Owner access is visible/))
      .toBeVisible();
    await expect
      .element(browserPage.getByText(/Recorded observation.*Owner panel opened in the CLI session/))
      .toBeVisible();
    await expect.element(browserPage.getByRole("button", { name: "Apply import" })).toBeDisabled();
    await expect
      .element(browserPage.getByRole("listitem").filter({ hasText: /^D-storage$/ }))
      .toBeVisible();
    await expect
      .element(browserPage.getByText("source-input-fingerprint", { exact: true }))
      .toBeVisible();
    await browserPage
      .getByText("architecture · .legion-cli/plans/spec-t3-code/architecture.md", { exact: true })
      .click();
    await expect.element(browserPage.getByText("Use SQLite", { exact: true })).toBeVisible();
    await browserPage.getByText("Source document", { exact: true }).last().click();
    await expect.element(browserPage.getByText(/Keep local consumers working/)).toBeVisible();
    await browserPage.getByText("Native preparation proposal", { exact: true }).click();
    await expect
      .element(browserPage.getByText("Proposed Plan readiness", { exact: true }))
      .toBeVisible();
    await expect
      .element(browserPage.getByText(/The exact prerequisite bytes changed.*intent.md/))
      .toBeVisible();
    await expect.element(browserPage.getByText(/sha256:converted-preparation/)).toBeVisible();
    await browserPage.getByText("Native adoption compatibility", { exact: true }).click();
    await expect
      .element(browserPage.getByText("Source obligations block native adoption", { exact: true }))
      .toBeVisible();
    await expect
      .element(browserPage.getByText(/The selected source Plan has an unsupported method route/))
      .toBeVisible();
    await expect
      .element(browserPage.getByText("sha256:compatibility-review", { exact: true }))
      .toBeVisible();
    await expect.element(browserPage.getByRole("button", { name: "Apply import" })).toBeDisabled();

    // Unsafe path validation
    await browserPage.getByLabelText("CLI directory (relative to workspace)").fill("../escape");
    await expect
      .element(
        browserPage.getByText(
          "Enter a safe workspace-relative path (no traversal, .git, or credential files).",
        ),
      )
      .toBeVisible();
    await expect
      .element(browserPage.getByRole("button", { name: "Preview import" }))
      .toBeDisabled();
  });

  it("reviews a CLI source that changed after native edits without applying it", async () => {
    const { importedCardId } = setupCliImport();
    state.previewCliImportResult = {
      ...state.previewCliImportResult!,
      existingCardId: importedCardId,
      alreadyImported: true,
      activeLocks: [],
      canApply: false,
      refusalReason: "The native card has edits.",
      assistanceHistory: {
        schemaVersion: "legioncode-cli-assistance-history/v1",
        historicalOnly: true,
        restoredAuthority: "none",
        records: [
          {
            sourcePath: ".legion-cli/workflow/assistance.yaml",
            sourceDigest: "sha256:source-guidance",
            sourceText: null,
            sourceDocument: null,
            association: "selectedSpec",
            nativeGuidanceProposal: "direct",
            diagnostics: [],
            session: {
              schemaVersion: "legion-cli-assistance/v1",
              sessionId: "source-guidance",
              specId: "spec-t3-code",
              guidance: "direct",
              paused: true,
              cursor: {
                stage: "architecture",
                round: NonNegativeInt.make(4),
                questionId: "old-question",
              },
              decisionIds: ["historical-decision"],
              comparisonIds: [],
            },
          },
        ],
        truncated: false,
        compatibilityBlockers: [],
      },
      sourceInputManifest: {
        captureVersion: 1,
        sourceDigest: "sha256:changed-cli-source",
        fileCount: 2,
        omittedFileCount: 1,
        files: [
          {
            path: WorkflowBoardArtifactKey.make(".legion-cli/assumptions/ASM-0019.md"),
            digest: "sha256:changed-input",
          },
        ],
      },
      reconciliation: {
        cardId: importedCardId,
        importedSourceDigest: "sha256:source-before-native-edits",
        currentSourceDigest: "sha256:changed-cli-source",
        lastImportedRevision: PositiveInt.make(1),
        cardRevision: PositiveInt.make(3),
        nativeOwned: true,
        sourceChanged: true,
        sourceFileComparison: {
          complete: false,
          omittedChangeCount: 0,
          changes: [
            {
              path: WorkflowBoardArtifactKey.make(".legion-cli/assumptions/ASM-0019.md"),
              importedDigest: "sha256:previous-input",
              currentDigest: "sha256:changed-input",
            },
          ],
        },
      },
    };
    await using _desktop = await desktop();
    await using screen = await render(<WorkflowBoardPage />);
    await screen.getByRole("button", { name: "Import CLI project" }).click();
    await browserPage.getByLabelText("CLI directory (relative to workspace)").fill(".legion-cli");
    await browserPage.getByRole("button", { name: "Preview import" }).click();
    await expect
      .element(browserPage.getByText("CLI source changed after native edits", { exact: true }))
      .toBeVisible();
    await browserPage.getByText("CLI assistance history", { exact: true }).click();
    await expect
      .element(browserPage.getByText(/Source cursor architecture, round 4 · old-question/))
      .toBeVisible();
    await expect
      .element(browserPage.getByText(/Source decision IDs · historical-decision/))
      .toBeVisible();
    await expect.element(browserPage.getByRole("button", { name: "Apply import" })).toBeDisabled();
    await browserPage.getByText("CLI source reconciliation", { exact: true }).click();
    await expect
      .element(browserPage.getByText("sha256:source-before-native-edits", { exact: true }))
      .toBeVisible();
    await expect
      .element(browserPage.getByText("sha256:changed-cli-source", { exact: true }))
      .toBeVisible();
    await expect
      .element(browserPage.getByText("The file comparison is incomplete.", { exact: true }))
      .toBeVisible();
    await expect
      .element(browserPage.getByText("sha256:previous-input", { exact: true }))
      .toBeVisible();
    await browserPage.getByText("Captured CLI source files", { exact: true }).click();
    await expect
      .element(browserPage.getByText("Showing 1 of 2 captured files.", { exact: true }))
      .toBeVisible();
    expect(state.calls.some(([label]) => label === "workflow board apply CLI import")).toBe(false);
  });

  it("applies a clean CLI import and opens the returned card", async () => {
    const { importedCardId, blockingPolicy, missingLogNote, histReceipt, importedDetail } =
      setupCliImport();
    state.previewCliImportResult = {
      projectId: PROJECT_ID,
      sourcePath: WorkflowBoardArtifactKey.make(".legion-cli"),
      specId: "spec-t3-code",
      title: "T3 Code",
      stage: "execute",
      status: "blocked",
      existingCardId: null,
      alreadyImported: false,
      activeLocks: [],
      staleLocks: [
        {
          kind: "live_spawn",
          relativePath: WorkflowBoardArtifactKey.make(".legion-cli/cache/live-spawn/dead.json"),
          status: "stale",
          pid: PositiveInt.make(999999),
          runId: "dead-1",
          startedAt: null,
          message: "Stale PID ignored",
        },
      ],
      canApply: true,
      refusalReason: null,
      tasks: [
        {
          id: "t-1",
          taskId: "TSK-0001",
          title: "Ready task",
          status: "todo",
          blockerSummary: null,
          verificationCommands: [],
          missingLogNotes: [],
        },
        {
          id: "t-2",
          taskId: "TSK-0002",
          title: "Provider mimo qualification",
          status: "blocked",
          blockerSummary: "verification command failed with exit 1",
          verificationCommands: [
            ["node", "--test", "packages/provider-mimo/qualification/cli.test.mjs"],
          ],
          missingLogNotes: [missingLogNote],
        },
      ],
      decisionIds: ["D-001", "D-002"],
      assumptionIds: ["ASM-0001"],
      acceptanceCriterionIds: ["AC-P0-01"],
      historicalReceipts: [histReceipt],
      unsupportedPolicies: [blockingPolicy],
      missingLogNotes: [missingLogNote],
      warnings: [],
    };
    state.applyCliImportResult = {
      cardId: importedCardId,
      projectId: PROJECT_ID,
      revision: PositiveInt.make(1),
      created: true,
      sourceSpecId: "spec-t3-code",
      tasks: importedDetail.tasks!,
      historicalReceipts: [histReceipt],
      unsupportedPolicies: [blockingPolicy],
      missingLogNotes: [missingLogNote],
      card: importedDetail,
    };

    await using _desktop = await desktop();
    await using screen = await render(<WorkflowBoardPage />);
    await screen.getByRole("button", { name: "Import CLI project" }).click();
    await browserPage.getByLabelText("CLI directory (relative to workspace)").fill(".legion-cli");
    await browserPage.getByRole("button", { name: "Preview import" }).click();
    await browserPage.getByText("Historical integration execution", { exact: true }).click();
    await expect
      .element(browserPage.getByText("node --test historical-integration.mjs", { exact: true }))
      .toBeVisible();
    await expect
      .element(
        browserPage.getByText("Result No · started Yes · timed out Yes · exit 7", { exact: true }),
      )
      .toBeVisible();
    await expect
      .element(
        browserPage.getByText(
          "Result Unknown · started Unknown · timed out Unknown · exit Unknown",
          { exact: true },
        ),
      )
      .toBeVisible();
    await expect
      .element(browserPage.getByText("https://example.invalid/historical.log", { exact: true }))
      .toBeVisible();
    await expect
      .element(browserPage.getByRole("link", { name: "https://example.invalid/historical.log" }))
      .not.toBeInTheDocument();
    await expect.element(browserPage.getByText("Stale CLI locks")).toBeVisible();
    await expect.element(browserPage.getByText("sandbox.requireHardened")).toBeVisible();
    await expect.element(browserPage.getByText("TSK-0002")).toBeVisible();
    await expect.element(browserPage.getByRole("button", { name: "Apply import" })).toBeEnabled();

    await browserPage.getByRole("button", { name: "Apply import" }).click();
    await vi.waitFor(() => {
      expect(state.calls.some(([label]) => label === "workflow board apply cli import")).toBe(true);
      expect(state.search.card).toBe(importedCardId);
      expect(state.search.stage).toBe("execute");
    });
  });

  it("gates Execute for an imported card on policy acknowledgement and the blocked TSK-0002", async () => {
    const { importedCardId, blockingPolicy, importedDetail } = setupCliImport();
    state.snapshot = {
      projectId: PROJECT_ID,
      revision: NonNegativeInt.make(2),
      cards: [
        makeSummary({
          cardId: importedCardId,
          title: "T3 Code",
          stage: "execute",
          status: "blocked",
          blockerSummary: "verification command failed with exit 1",
          nextAction: "acknowledge_policies",
          specApprovalStatus: "historical",
          planApprovalStatus: "historical",
        }),
      ],
      generatedAt: IsoDateTime.make("2026-11-27T00:00:00.000Z"),
    };
    state.cardDetail = importedDetail;
    state.search = { card: importedCardId, stage: "execute" };
    await using _desktop = await desktop();
    await using screen = await render(<WorkflowBoardPage />);

    await expect.element(screen.getByText("Imported from .legion-cli")).toBeVisible();
    await screen.getByText("CLI import provenance (spec-t3-code)", { exact: true }).click();
    await screen.getByText("Historical integration execution", { exact: true }).click();
    await expect
      .element(screen.getByText("node --test historical-integration.mjs", { exact: true }))
      .toBeVisible();
    await expect
      .element(screen.getByText("Log contents were not captured.", { exact: true }).first())
      .toBeVisible();
    await expect.element(screen.getByText("Omitted commands 1", { exact: true })).toBeVisible();
    await expect.element(screen.getByText("Managed by LegionCode")).toBeVisible();
    await expect.element(screen.getByText("CLI import provenance (spec-t3-code)")).toBeVisible();
    await expect.element(screen.getByText("Unsupported .legion-cli policies (1)")).toBeVisible();

    const task1Row = screen.container.querySelector('[data-execute-task-id="TSK-0001"]')!;
    const task2Row = screen.container.querySelector('[data-execute-task-id="TSK-0002"]')!;
    expect(task1Row.querySelector("button:last-of-type")?.hasAttribute("disabled")).toBe(true);
    expect(task2Row.textContent).toContain("verify-1.log");

    // Acknowledge unsupported policies -> TSK-0001 Start task becomes enabled while TSK-0002 remains blocked until Retry task
    await screen
      .getByRole("checkbox", {
        name: "I acknowledge these unsupported .legion-cli policies and want to run Execute in LegionCode",
      })
      .click();
    expect(task1Row.querySelector("button:last-of-type")?.hasAttribute("disabled")).toBe(false);
    expect(task2Row.querySelector("button:last-of-type")?.hasAttribute("disabled")).toBe(true);

    await (task1Row.querySelector("button:last-of-type") as HTMLButtonElement).click();
    await vi.waitFor(() => {
      const startCall = state.calls.find(([label]) => label === "workflow board start stage");
      expect(startCall).toBeDefined();
      expect(startCall![1]).toMatchObject({
        cardId: importedCardId,
        stage: "execute",
        taskId: "TSK-0001",
        acknowledgeUnsupportedPolicies: true,
        acknowledgedPolicies: ["sandbox.requireHardened"],
      });
    });

    // Review panel renders Historical badge alongside Stale
    const reviewHeading = screen.getByRole("heading", { name: "Independent review" });
    await expect.element(reviewHeading).toBeVisible();
    expect(
      screen.container.querySelector('[aria-labelledby="execute-review-heading"]')?.textContent,
    ).toContain("Historical");

    // Case B re-import introducing a new blocking policy resets local policiesAcknowledged checkbox
    state.cardDetail = {
      ...importedDetail,
      revision: PositiveInt.make(2),
      cliImport: {
        ...importedDetail.cliImport!,
        unsupportedPolicies: [
          blockingPolicy,
          {
            key: "qa.passScore",
            category: "qa",
            summary: "Requires minimum QA pass score",
            configuredValue: "90",
            status: "unsupported",
            blocksExecution: true,
            sourcePath: WorkflowBoardArtifactKey.make(".legion-cli/config.yaml"),
          },
        ],
      },
    };
    await screen.rerender(<WorkflowBoardPage />);
    await expect.element(screen.getByText("Unsupported .legion-cli policies (2)")).toBeVisible();
    await expect
      .element(
        screen.getByRole("checkbox", {
          name: "I acknowledge these unsupported .legion-cli policies and want to run Execute in LegionCode",
        }),
      )
      .not.toBeChecked();
    expect(task1Row.querySelector("button:last-of-type")?.hasAttribute("disabled")).toBe(true);

    // [A] -> [] -> [A] policy transition resets prior acknowledgement so re-introduced policy A requires fresh ack
    await screen
      .getByRole("checkbox", {
        name: "I acknowledge these unsupported .legion-cli policies and want to run Execute in LegionCode",
      })
      .click();
    await expect
      .element(
        screen.getByRole("checkbox", {
          name: "I acknowledge these unsupported .legion-cli policies and want to run Execute in LegionCode",
        }),
      )
      .toBeChecked();

    state.cardDetail = {
      ...importedDetail,
      revision: PositiveInt.make(3),
      cliImport: {
        ...importedDetail.cliImport!,
        unsupportedPolicies: [],
      },
    };
    await screen.rerender(<WorkflowBoardPage />);
    state.cardDetail = {
      ...importedDetail,
      revision: PositiveInt.make(4),
      cliImport: {
        ...importedDetail.cliImport!,
        unsupportedPolicies: [blockingPolicy],
      },
    };
    await screen.rerender(<WorkflowBoardPage />);
    await expect
      .element(
        screen.getByRole("checkbox", {
          name: "I acknowledge these unsupported .legion-cli policies and want to run Execute in LegionCode",
        }),
      )
      .not.toBeChecked();
    expect(task1Row.querySelector("button:last-of-type")?.hasAttribute("disabled")).toBe(true);

    // [A] -> [B] -> [A] without passing through [] or changing timestamps also resets prior acknowledgement
    await screen
      .getByRole("checkbox", {
        name: "I acknowledge these unsupported .legion-cli policies and want to run Execute in LegionCode",
      })
      .click();
    await expect
      .element(
        screen.getByRole("checkbox", {
          name: "I acknowledge these unsupported .legion-cli policies and want to run Execute in LegionCode",
        }),
      )
      .toBeChecked();

    state.cardDetail = {
      ...importedDetail,
      revision: PositiveInt.make(5),
      cliImport: {
        ...importedDetail.cliImport!,
        unsupportedPolicies: [
          {
            key: "qa.passScore",
            category: "qa",
            summary: "Requires minimum QA pass score",
            configuredValue: "90",
            status: "unsupported",
            blocksExecution: true,
            sourcePath: WorkflowBoardArtifactKey.make(".legion-cli/config.yaml"),
          },
        ],
      },
    };
    await screen.rerender(<WorkflowBoardPage />);
    state.cardDetail = {
      ...importedDetail,
      revision: PositiveInt.make(6),
      cliImport: {
        ...importedDetail.cliImport!,
        unsupportedPolicies: [blockingPolicy],
      },
    };
    await screen.rerender(<WorkflowBoardPage />);
    await expect
      .element(
        screen.getByRole("checkbox", {
          name: "I acknowledge these unsupported .legion-cli policies and want to run Execute in LegionCode",
        }),
      )
      .not.toBeChecked();
    expect(task1Row.querySelector("button:last-of-type")?.hasAttribute("disabled")).toBe(true);
  });

  it("invalidates stale CLI import preview when cliDir is edited and drops out-of-order initial preview responses", async () => {
    const makePreview = (cliDir: string, title: string): WorkflowBoardPreviewCliImportResult => ({
      projectId: PROJECT_ID,
      sourcePath: WorkflowBoardArtifactKey.make(cliDir),
      specId: `spec-${title.toLowerCase().replaceAll(/\s+/g, "-")}`,
      title,
      stage: "execute",
      status: "active",
      existingCardId: null,
      alreadyImported: false,
      activeLocks: [],
      staleLocks: [],
      canApply: true,
      refusalReason: null,
      tasks: [],
      decisionIds: [],
      assumptionIds: [],
      acceptanceCriterionIds: [],
      historicalReceipts: [],
      unsupportedPolicies: [],
      missingLogNotes: [],
      warnings: [],
    });

    const initialDeferred = Promise.withResolvers<{
      readonly _tag: "Success";
      readonly value: WorkflowBoardPreviewCliImportResult;
    }>();
    let reopenCount = 0;

    setup({
      previewCliImportHandler: async (input) => {
        const dir = input.cliDir ?? ".legion-cli";
        if (dir === ".legion-cli") {
          reopenCount += 1;
          if (reopenCount === 1) {
            return initialDeferred.promise;
          }
          return {
            _tag: "Success",
            value: makePreview(".legion-cli", "Reopened Default CLI"),
          };
        }
        if (dir === ".legion-cli-alt") {
          return {
            _tag: "Success",
            value: makePreview(".legion-cli-alt", "Custom Alt CLI"),
          };
        }
        return {
          _tag: "Success",
          value: makePreview(dir, "Other CLI"),
        };
      },
    });

    await using _desktop = await desktop();
    await using screen = await render(<WorkflowBoardPage />);

    // 1. Open dialog: initial .legion-cli preview is in-flight -> loading state shown, Apply disabled
    await screen.getByRole("button", { name: "Import CLI project" }).click();
    await expect.element(browserPage.getByRole("button", { name: "Previewing…" })).toBeDisabled();
    await expect.element(browserPage.getByRole("button", { name: "Apply import" })).toBeDisabled();

    // 2. Edit cliDir to custom path and click Preview import while initial preview is still pending
    await browserPage
      .getByLabelText("CLI directory (relative to workspace)")
      .fill(".legion-cli-alt");
    await expect.element(browserPage.getByRole("button", { name: "Preview import" })).toBeEnabled();
    await browserPage.getByRole("button", { name: "Preview import" }).click();
    await expect.element(browserPage.getByText("Custom Alt CLI")).toBeVisible();
    await expect.element(browserPage.getByRole("button", { name: "Apply import" })).toBeEnabled();

    // 3. Slow initial .legion-cli preview resolves AFTER custom preview -> must NOT overwrite custom preview
    initialDeferred.resolve({
      _tag: "Success",
      value: makePreview(".legion-cli", "Slow Default CLI"),
    });
    await initialDeferred.promise;
    await expect.element(browserPage.getByText("Custom Alt CLI")).toBeVisible();
    await expect.element(browserPage.getByText("Slow Default CLI")).not.toBeInTheDocument();
    await expect.element(browserPage.getByRole("button", { name: "Apply import" })).toBeEnabled();

    // 4. Editing cliDir after preview invalidates stale preview and disables Apply import until re-previewed
    await browserPage
      .getByLabelText("CLI directory (relative to workspace)")
      .fill(".legion-cli-other");
    await expect.element(browserPage.getByText("Custom Alt CLI")).not.toBeInTheDocument();
    await expect.element(browserPage.getByRole("button", { name: "Apply import" })).toBeDisabled();

    await browserPage.getByRole("button", { name: "Preview import" }).click();
    await expect.element(browserPage.getByText("Other CLI")).toBeVisible();
    await expect.element(browserPage.getByRole("button", { name: "Apply import" })).toBeEnabled();

    // 5. Closing and reopening resets cliDir to ".legion-cli" and previews default directory cleanly
    await browserPage.getByRole("button", { name: "Cancel" }).click();
    await screen.getByRole("button", { name: "Import CLI project" }).click();
    await expect
      .element(browserPage.getByLabelText("CLI directory (relative to workspace)"))
      .toHaveValue(".legion-cli");
    await expect.element(browserPage.getByText("Reopened Default CLI")).toBeVisible();

    // 6. While applying is true: Cancel is disabled, Escape does not close, failure keeps dialog open and re-enables Cancel, success closes cleanly
    const applyFailDeferred = Promise.withResolvers<{
      readonly _tag: "Failure";
      readonly cause: Cause.Cause<unknown>;
    }>();
    state.applyCliImportHandler = () => applyFailDeferred.promise;
    await browserPage.getByRole("button", { name: "Apply import" }).click();
    await expect.element(browserPage.getByRole("button", { name: "Importing…" })).toBeDisabled();
    await expect.element(browserPage.getByRole("button", { name: "Cancel" })).toBeDisabled();
    await userEvent.keyboard("{Escape}");
    await expect.element(browserPage.getByRole("button", { name: "Importing…" })).toBeVisible();

    applyFailDeferred.resolve({
      _tag: "Failure",
      cause: Cause.fail(new Error("Import failed on server")),
    });
    await expect.element(browserPage.getByText("Import failed on server")).toBeVisible();
    await expect.element(browserPage.getByRole("button", { name: "Cancel" })).toBeEnabled();

    const importedCardId = WorkflowCardId.make("cli-spec-reopened");
    state.applyCliImportHandler = () =>
      Promise.resolve({
        _tag: "Success",
        value: {
          cardId: importedCardId,
          projectId: PROJECT_ID,
          revision: PositiveInt.make(1),
          created: true,
          sourceSpecId: "spec-reopened",
          tasks: [],
          historicalReceipts: [],
          unsupportedPolicies: [],
          missingLogNotes: [],
          card: makeDetail({ cardId: importedCardId, stage: "execute" }),
        },
      });
    await browserPage.getByRole("button", { name: "Apply import" }).click();
    await vi.waitFor(() => {
      expect(state.search.card).toBe(importedCardId);
    });
    await expect
      .element(browserPage.getByRole("heading", { name: "Import CLI project" }))
      .not.toBeInTheDocument();
  });

  it("reviews and accepts the exact design revision for the selected checkout", async () => {
    const inspected = { path: "src/membership.ts", digest: `sha256:${"a".repeat(64)}` };
    const draft = {
      designId: "design-one",
      digest: "sha256:design-one",
      baselineId: "baseline-one",
      baselineDigest: "sha256:baseline-one",
      baselineCurrent: true,
      status: "inReview",
      content: {
        title: "Membership design",
        areas: (
          [
            "product",
            "ux",
            "domain",
            "architecture",
            "interfaces",
            "quality",
            "operations",
          ] as const
        ).map((area) => ({
          area,
          disposition: "required" as const,
          rationale: "Covers membership responsibilities.",
          sourceRefs: ["Accepted membership journey"],
          artifactIds: ["artifact-one"],
        })),
        artifacts: [
          {
            id: "artifact-one",
            title: "Permission states",
            kind: "prototype",
            content: '<h1>Members</h1><a href="https://example.test">Example</a>',
            requirementIds: ["REQ-MEMBERSHIP"],
            sourceRefs: ["Accepted membership journey"],
          },
        ],
      },
      structuralIssues: [],
      review: null,
      createdBy: "Author",
      createdAt: "2026-11-24T00:01:00.000Z",
      acceptedBy: null,
      acceptedAt: null,
    } as const;
    const initial: ProductDesignSnapshot = {
      projectId: PROJECT_ID,
      currentBaselineId: "baseline-one",
      revision: NonNegativeInt.make(2),
      accepted: null,
      draft,
    };
    setup({
      projectProductWorkflowVersion: 16,
      designSnapshot: initial,
      designSourceInspection: { projectId: PROJECT_ID, sources: [inspected], limitations: [] },
      applyDesignCommandHandler: ({ action }) => {
        if (action.type === "recordReview") {
          state.designSnapshot = {
            ...initial,
            revision: NonNegativeInt.make(3),
            draft: {
              ...draft,
              review: {
                ...action.review,
                reviewedBy: "Reviewer",
                reviewedAt: "2026-11-24T00:02:00.000Z",
              },
            },
          };
        } else if (action.type === "acceptDesign") {
          state.designSnapshot = {
            ...initial,
            revision: NonNegativeInt.make(4),
            draft: null,
            accepted: {
              ...(state.designSnapshot?.draft ?? draft),
              status: "accepted",
              acceptedBy: "Owner",
              acceptedAt: "2026-11-24T00:03:00.000Z",
            },
          };
        }
        return state.designSnapshot ?? initial;
      },
    });
    await using screen = await render(<WorkflowBoardPage />);
    expect(state.requestedQueryKinds.has("design")).toBe(false);
    await screen.getByRole("tab", { name: "Design", exact: true }).click();
    await screen.rerender(<WorkflowBoardPage />);
    await expect.element(screen.getByText("Membership design", { exact: true })).toBeVisible();
    const preview = screen.getByTitle("Design prototype for Permission states");
    await expect.element(preview).not.toBeInTheDocument();
    await screen.getByText("Permission states · Prototype", { exact: true }).click();
    await screen.getByText("Static prototype preview", { exact: true }).click();
    await expect.element(preview).toHaveAttribute("sandbox", "");
    expect(preview.element().getAttribute("srcdoc")).toContain("<h1>Members</h1>");
    expect(preview.element().getAttribute("srcdoc")).not.toContain("href=");
    await expect.element(screen.getByRole("button", { name: "Accept design" })).toBeDisabled();
    await screen.getByRole("button", { name: "Record review", exact: true }).click();
    await screen.getByLabelText("Review scope").fill("Membership permissions");
    await screen
      .getByLabelText("Review procedure")
      .fill("Compare the permission states to the accepted journey");
    await screen.getByLabelText("Review limitations").fill("Static design only");
    await screen.getByRole("button", { name: "Save review" }).click();
    await screen.rerender(<WorkflowBoardPage />);
    await expect.element(screen.getByText("Membership permissions", { exact: true })).toBeVisible();
    await screen.getByRole("button", { name: "Accept design" }).click();
    expect(
      state.calls.findLast(([label]) => label === "workflow board design command")?.[1],
    ).toMatchObject({
      projectId: PROJECT_ID,
      expectedRevision: 3,
      expectedBaselineId: "baseline-one",
      action: { type: "acceptDesign", designId: "design-one", digest: "sha256:design-one" },
    });
    await screen.rerender(<WorkflowBoardPage />);
    await expect.element(screen.getByText("Accepted design", { exact: true })).toBeVisible();

    await screen.getByRole("button", { name: "Revise design" }).click();
    await screen.getByLabelText("Design title").fill("Revised membership design");
    await screen.getByRole("button", { name: "Add artifact" }).click();
    await screen.getByRole("textbox", { name: "Artifact title" }).fill("Membership endpoint");
    await screen
      .getByRole("textbox", { name: "Artifact content" })
      .fill("Membership requires owner authorization.");
    const dependency = screen.getByRole("checkbox", {
      name: "Permission states · artifact-one",
      exact: true,
    });
    await expect.element(dependency).not.toBeInTheDocument();
    state.projectProductWorkflowVersion = 58;
    await screen.rerender(<WorkflowBoardPage />);
    await dependency.click();
    await expect.element(dependency).toBeChecked();
    await screen
      .getByRole("textbox", { name: "Source references" })
      .fill("Product requirement\nDecision record");
    expect(state.designSourceRequests).toHaveLength(0);
    const workspacePaths = screen.getByRole("textbox", {
      name: "Workspace source paths (one per line)",
    });
    await workspacePaths.fill(inspected.path);
    await screen.getByRole("button", { name: "Inspect sources" }).click();
    expect(state.designSourceRequests.at(-1)).toEqual({
      environmentId: ENV_ID,
      input: { projectId: PROJECT_ID, paths: [inspected.path] },
    });
    await expect
      .element(screen.getByText(`${inspected.path} · ${inspected.digest}`, { exact: true }))
      .toBeVisible();
    await workspacePaths.fill("src/other.ts");
    await expect
      .element(screen.getByRole("button", { name: "Use inspected sources" }))
      .not.toBeInTheDocument();
    await workspacePaths.fill(inspected.path);
    await screen.getByRole("button", { name: "Inspect sources" }).click();
    await screen.getByRole("button", { name: "Use inspected sources" }).click();
    await proveDesignDraftRetention(screen);
    await screen.getByRole("button", { name: "Save design draft" }).click();
    expect(
      state.calls.findLast(([label]) => label === "workflow board design command")?.[1],
    ).toMatchObject({
      projectId: PROJECT_ID,
      expectedRevision: 4,
      expectedBaselineId: "baseline-one",
      action: {
        type: "saveDraft",
        content: {
          title: "Revised membership design",
          artifacts: expect.arrayContaining([
            expect.objectContaining({
              title: "Membership endpoint",
              dependsOnArtifactIds: ["artifact-one"],
              sourceRefs: ["Product requirement", "Decision record"],
              sourceInputs: [inspected],
            }),
          ]),
        },
      },
    });
  });

  it("authors exact native Check argv and byte-sensitive stdout in a release candidate", async () => {
    const save = vi.fn();
    const target = {
      title: "Accounts",
      purpose: "Inspect persisted membership",
      users: [],
      outcomes: [],
      constraints: [],
      exclusions: [],
      finishConditions: [],
      journeys: [],
      capabilities: [{ id: "member", title: "Manage members", outcome: "Membership is available" }],
      requirements: [
        {
          id: "REQ-MEMBER",
          capabilityId: "member",
          statement: "Inspect saved membership",
          expectedObservation: "Member access is ready",
        },
      ],
    } satisfies ProductTargetContent;
    const renderCandidate = (nativeCheckAvailable: boolean) => (
      <WorkflowBoardReleaseCandidateEditor
        target={target}
        nativeCheckAvailable={nativeCheckAvailable}
        targetCompletionSupported={false}
        changes={[
          {
            id: "r-member",
            cardId: CARD_1,
            title: "Membership change",
            sourceDigest: "sha256:change",
          },
        ]}
        busy={false}
        onCancel={vi.fn()}
        onSave={save}
      />
    );
    await using screen = await render(renderCandidate(false));
    await screen.getByLabelText("Candidate name").fill("Committed membership");
    await screen.getByLabelText("Delivery destination").fill("Local verification");
    await screen.getByLabelText("Integrated source identity").fill(`commit:${"a".repeat(40)}`);
    await screen.getByLabelText("Artifact identity").fill("sha256:artifact");
    await screen.getByRole("checkbox", { name: "Manage members" }).click();
    await screen.getByRole("checkbox", { name: /Membership change/ }).click();
    await screen.getByText("Inspect saved membership", { exact: true }).click();
    await screen
      .getByLabelText("Verification procedure")
      .fill("Run the exact direct command and inspect the saved membership");
    await screen.getByRole("checkbox", { name: "Access available (legacy declaration)" }).click();
    const add = screen.getByRole("button", { name: "Add native release check" });
    await expect.element(add).not.toBeInTheDocument();
    await screen.rerender(renderCandidate(true));
    await add.click();
    const submit = screen.getByRole("button", { name: "Create release candidate" });
    await expect.element(submit).toBeDisabled();
    await screen.getByLabelText("Release check command").fill('node "release check.js"');
    await screen.getByRole("checkbox", { name: "Match complete standard output" }).click();
    await screen.getByLabelText("Expected standard output").fill("Member access is ready\n");
    await submit.click();
    expect(save).toHaveBeenCalledWith(
      expect.objectContaining({
        criteria: [
          expect.objectContaining({
            id: "requirement:REQ-MEMBER",
            nativeCheck: {
              argv: ["node", "release check.js"],
              expectedExitCode: 0,
              expectedStdout: "Member access is ready\n",
            },
          }),
        ],
      }),
    );
  });

  it("runs the exact approved release Check and binds its receipt to human observation", async () => {
    const sourceIdentity = `commit:${"b".repeat(40)}`;
    const time = IsoDateTime.make("2026-11-27T16:00:00Z");
    const candidate = {
      candidateId: "native-candidate",
      digest: "sha256:candidate",
      baselineId: "baseline",
      baselineDigest: "sha256:baseline",
      baselineCurrent: true,
      content: {
        title: "Release Check candidate",
        acceptedChangeReceiptIds: ["change-receipt"],
        capabilityIds: ["members"],
        artifactIdentity: "artifact:exact",
        sourceIdentity,
        destination: "local fixture",
        criteria: [
          {
            id: "membership-check",
            subjectKind: "requirement",
            subjectId: "members",
            phase: "preDelivery",
            accessReady: true,
            procedure: "Check the actual membership fixture",
            expectedObservation: "Exact fixture output",
            nativeCheck: { argv: ["node", "verify.js"], expectedExitCode: 0 },
          },
        ],
      },
      approvedBy: "Owner",
      approvedAt: time,
      observations: [],
      integrationVerified: true,
      preDeliveryReady: false,
      deliveryObserved: false,
      scopeVerified: false,
      remainingCapabilityIds: [],
      blockers: [],
    } satisfies NonNullable<ProductReleaseSnapshot["currentCandidate"]>;
    const snapshot = {
      projectId: PROJECT_ID,
      revision: NonNegativeInt.make(7),
      currentBaselineId: "baseline",
      currentCandidate: candidate,
      eligibleAcceptedChanges: [],
    } satisfies ProductReleaseSnapshot;
    const claimed: ProductReleaseNativeCheckReceipt = {
      receiptId: "unresolved-release-check",
      commandId: "previous-run",
      projectId: PROJECT_ID,
      candidateId: candidate.candidateId,
      candidateDigest: candidate.digest,
      baselineId: "baseline",
      criterionId: "membership-check",
      checkDigest: "sha256:check",
      sourceIdentity,
      checkoutDigest: "sha256:checkout",
      sourceDigest: "sha256:source",
      runnerDigest: "sha256:runner",
      authorizedBy: "Owner",
      claimedAt: time,
      completedAt: null,
      phase: "claimed",
      result: null,
      exitCode: null,
      stdoutDigest: null,
      stdoutExcerpt: null,
      stderrExcerpt: null,
      sourceDigestAfter: null,
      runnerDigestAfter: null,
      limitations: "Compared the checkout and runner at both endpoints",
    };
    setup({
      search: { release: true },
      projectProductWorkflowVersion: 39,
      releaseSnapshot: {
        ...snapshot,
        currentCandidate: { ...candidate, nativeCheckReceipts: [claimed] },
      },
      runReleaseNativeCheckHandler: (input) => {
        const receipt: ProductReleaseNativeCheckReceipt = {
          ...claimed,
          receiptId: "trusted-release-check",
          commandId: input.commandId,
          completedAt: time,
          phase: "completed",
          result: "passed",
          exitCode: 0,
          stdoutDigest: "sha256:stdout",
          stdoutExcerpt: "membership verified",
          sourceDigestAfter: "sha256:source",
          runnerDigestAfter: "sha256:runner",
        };
        state.releaseSnapshot = {
          ...snapshot,
          currentCandidate: { ...candidate, nativeCheckReceipts: [receipt] },
        };
        return receipt;
      },
    });
    await using screen = await render(<WorkflowBoardPage />);
    const record = screen.getByRole("button", { name: "Record verification observation" });
    await expect.element(record).toBeDisabled();
    const run = screen.getByRole("button", { name: "Run approved release check" });
    await expect.element(run).toBeDisabled();
    state.releaseSnapshot = {
      ...snapshot,
      currentCandidate: {
        ...candidate,
        nativeCheckReceipts: [{ ...claimed, phase: "settled", completedAt: time }],
      },
    };
    await screen.rerender(<WorkflowBoardPage />);
    await expect.element(screen.getByText("Unavailable · unresolved-release-check")).toBeVisible();
    await expect.element(record).toBeDisabled();
    await run.click();
    expect(
      state.calls.find(([label]) => label === "workflow board native release check")?.[1],
    ).toMatchObject({
      projectId: PROJECT_ID,
      expectedRevision: 7,
      expectedBaselineId: "baseline",
      candidateId: candidate.candidateId,
      candidateDigest: candidate.digest,
      criterionId: "membership-check",
    });
    await screen.rerender(<WorkflowBoardPage />);
    await record.click();
    const observation = screen.getByRole("dialog", { name: "Record verification observation" });
    await expect
      .element(observation.getByText("Trusted release Check receipt · trusted-release-check"))
      .toBeVisible();
    await expect
      .element(observation.getByRole("combobox", { name: "Observation result" }))
      .not.toBeInTheDocument();
    await observation
      .getByLabelText("Actual observation")
      .fill("Confirmed the membership fixture output");
    await observation.getByRole("button", { name: "Save observation" }).click();
    expect(
      state.calls.find(([label]) => label === "workflow board release command")?.[1],
    ).toMatchObject({
      action: {
        type: "recordObservation",
        candidateId: candidate.candidateId,
        observation: {
          criterionId: "membership-check",
          sourceIdentity,
          result: "passed",
          boundary: "real",
          nativeCheckReceiptId: "trusted-release-check",
        },
      },
    });
    state.releaseSnapshot = {
      ...snapshot,
      unresolvedNativeCheckClaims: [
        {
          receiptId: "older-claim",
          candidateId: "previous-candidate",
          criterionId: "old-check",
          sourceIdentity,
          claimedAt: time,
        },
      ],
    };
    await screen.rerender(<WorkflowBoardPage />);
    await expect
      .element(screen.getByText(/previous-candidate · old-check · older-claim/))
      .toBeVisible();
    await proveIntegrationRefControls(screen, snapshot);
  });

  function setupReleaseCandidate() {
    const finishCondition = "Owners can complete membership setup";
    const sourceCommit = "a".repeat(40);
    const sourceIdentity = `commit:${sourceCommit}`;
    const initial = {
      projectId: PROJECT_ID,
      revision: NonNegativeInt.make(0),
      currentBaselineId: "baseline-members",
      currentCandidate: null,
      candidateHistory: {
        candidates: [
          {
            candidateId: "candidate-old",
            digest: "sha256:candidate-old",
            baselineId: "baseline-old",
            baselineDigest: "sha256:baseline-old",
            title: "Earlier staging candidate",
            artifactIdentity: "build-old",
            sourceIdentity: "commit-old",
            destination: "staging-old",
            approvedBy: "Previous owner",
            approvedAt: "2026-11-23T00:00:00.000Z",
            historicalOnly: true,
          },
        ],
        truncated: false,
      },
      targetCompletion: {
        status: "incomplete",
        baselineId: "baseline-members",
        baselineDigest: "sha256:baseline",
        candidateId: null,
        acceptedCapabilityCount: NonNegativeInt.make(1),
        deliveredCapabilityIds: [],
        verifiedCapabilityIds: [],
        remainingCapabilityIds: ["cap-members"],
        previousBaselineId: null,
        addedCapabilityIds: [],
        removedCapabilityIds: [],
        finishConditions: [
          { id: "1", statement: finishCondition, status: "missingCriterion", observationId: null },
        ],
        requirementTraceability: {
          truncated: true,
          designTruncated: false,
          nextCursor: { baselineId: "baseline-members", afterRequirementId: "REQ-MEMBER" },
          rows: [
            {
              requirementId: "REQ-MEMBER",
              capabilityId: "cap-members",
              designArtifactIds: ["design-membership-policy"],
              decisionLinks: [
                { cardId: CARD_1, decisionId: "DEC-MEMBER", status: "open" },
                { cardId: "archived-card", decisionId: "DEC-HISTORICAL", status: "unavailable" },
              ],
              work: [
                {
                  cardId: CARD_1,
                  planApprovalId: "approval-membership-plan",
                  planCriterionRefs: [
                    { taskId: "TSK-MEMBER", criterionId: "AC-MEMBER", checkIds: ["CHK-MEMBER"] },
                  ],
                  planOutcomeRefs: [
                    {
                      outcomeId: "outcome-membership-validation",
                      criterionIds: ["AC-MANUAL-MEMBER"],
                      taskIds: ["TSK-REHEARSE-MEMBER"],
                    },
                  ],
                  planTraceGaps: [
                    {
                      kind: "missingOperativeTask",
                      targetId: "TSK-MISSING-MEMBER",
                    },
                  ],
                  truncated: false,
                },
              ],
              workTruncated: false,
              release: { status: "missingCandidate", candidateId: null, criteria: [] },
            },
          ],
        },
      },
      eligibleAcceptedChanges: [
        {
          id: "change-receipt",
          cardId: CARD_1,
          title: "Membership changes",
          sourceDigest: "sha256:change",
        },
      ],
    } satisfies ProductReleaseSnapshot;
    setup({
      projectProductWorkflowVersion: 9,
      releaseSnapshot: initial,
      requirementTracePage: {
        truncated: false,
        designTruncated: false,
        rows: [
          {
            requirementId: "REQ-LATER",
            capabilityId: "cap-members",
            designArtifactIds: [],
            work: [],
            workTruncated: false,
            release: { status: "missingCandidate", candidateId: null, criteria: [] },
          },
        ],
      },
      productTargetSnapshot: {
        projectId: PROJECT_ID,
        revision: NonNegativeInt.make(1),
        draft: null,
        coverage: [],
        legacyCardIds: [],
        accepted: {
          baselineId: "baseline-members",
          parentBaselineId: null,
          digest: "sha256:baseline",
          status: "accepted",
          acceptedBy: "Owner",
          acceptedAt: "2026-11-24T00:00:00.000Z",
          target: {
            title: "Accounts",
            purpose: "Manage memberships",
            users: ["Owners"],
            outcomes: ["Manage access"],
            constraints: [],
            exclusions: [],
            finishConditions: [finishCondition],
            capabilities: [
              { id: "cap-members", title: "Membership access", outcome: "Control access" },
            ],
            journeys: [],
            requirements: [
              {
                id: "REQ-MEMBER",
                capabilityId: "cap-members",
                statement: "Only owners can add members",
                expectedObservation: "Member is added by an owner",
              },
            ],
          },
        },
      },
      applyReleaseCommandHandler: ({ action }) => {
        if (action.type === "createCandidate") {
          state.releaseSnapshot = {
            ...initial,
            revision: NonNegativeInt.make(1),
            targetCompletion: {
              ...initial.targetCompletion,
              candidateId: "candidate-1",
              evidenceCandidateIds: ["candidate-compatible"],
              evidenceTruncated: true,
              deliveredCapabilityIds: ["cap-members"],
            },
            currentCandidate: {
              candidateId: "candidate-1",
              digest: "sha256:candidate",
              baselineId: "baseline-members",
              baselineDigest: "sha256:baseline",
              baselineCurrent: true,
              content: action.content,
              approvedBy: "Owner",
              approvedAt: "2026-11-24T00:00:00.000Z",
              observations: [],
              accessDependencies: action.content.criteria.flatMap((criterion) =>
                criterion.accessSetup
                  ? [{ criterionId: criterion.id, status: "pending" as const, observationId: null }]
                  : [],
              ),
              preDeliveryReady: false,
              integrationVerified: false,
              deliveryObserved: false,
              scopeVerified: false,
              remainingCapabilityIds: [],
              blockers: ["Integrated verification is pending"],
            },
          };
        } else if (
          action.type === "recordObservation" &&
          action.observation.kind === "accessValidation"
        ) {
          const snapshot = state.releaseSnapshot;
          const currentCandidate = snapshot?.currentCandidate;
          if (snapshot && currentCandidate) {
            state.releaseSnapshot = {
              ...snapshot,
              revision: NonNegativeInt.make(2),
              currentCandidate: {
                ...currentCandidate,
                accessDependencies: [
                  {
                    criterionId: "requirement:REQ-MEMBER",
                    status: "validated",
                    observationId: "access-observation",
                  },
                ],
              },
            };
          }
        }
        return state.releaseSnapshot ?? initial;
      },
    });
    return { finishCondition, sourceCommit, sourceIdentity };
  }

  it("traces requirements and past candidates before a release candidate is recorded", async () => {
    setupReleaseCandidate();
    await using screen = await render(<WorkflowBoardPage />);
    expect(state.requestedQueryKinds.has("release")).toBe(false);
    await screen.getByRole("tab", { name: "Verification & Release" }).click();
    await screen.rerender(<WorkflowBoardPage />);
    await expect.element(screen.getByText("No release candidate has been recorded.")).toBeVisible();
    await screen.getByText("Historical release candidates (1)", { exact: true }).click();
    await expect
      .element(screen.getByText("Earlier staging candidate", { exact: true }))
      .toBeVisible();
    await expect.element(screen.getByText("Historical only", { exact: true })).toBeVisible();
    await expect
      .element(screen.getByText("candidate-old · sha256:candidate-old", { exact: true }))
      .toBeVisible();
    await expect.element(screen.getByText("baseline-old", { exact: true })).toBeVisible();
    await expect.element(screen.getByText("commit-old", { exact: true })).toBeVisible();
    await expect.element(screen.getByText("Target incomplete", { exact: true })).toBeVisible();
    await expect.element(screen.getByText("Procedure missing", { exact: true })).toBeVisible();
    await expect
      .element(screen.getByText("0 of 1 capabilities verified", { exact: true }))
      .toBeVisible();
    await screen.getByText("Requirement traceability", { exact: true }).click();
    await expect.element(screen.getByText("REQ-MEMBER · cap-members")).toBeVisible();
    await expect.element(screen.getByText("design-membership-policy")).toBeVisible();
    await expect.element(screen.getByText(`${CARD_1} · DEC-MEMBER`, { exact: true })).toBeVisible();
    await expect
      .element(screen.getByText("archived-card · DEC-HISTORICAL", { exact: true }))
      .toBeVisible();
    await expect.element(screen.getByText("Unavailable", { exact: true })).toBeVisible();
    await expect.element(screen.getByText(/approval-membership-plan/)).toBeVisible();
    await expect
      .element(screen.getByText(/TSK-MEMBER → AC-MEMBER · Checks CHK-MEMBER/))
      .toBeVisible();
    await expect
      .element(screen.getByText("Plan outcome outcome-membership-validation"))
      .toBeVisible();
    await expect.element(screen.getByText("Tasks TSK-REHEARSE-MEMBER")).toBeVisible();
    await expect
      .element(
        screen.getByText("The linked task is missing from the active Plan. TSK-MISSING-MEMBER"),
      )
      .toBeVisible();
    await expect.element(screen.getByText("Release candidate missing")).toBeVisible();
    expect(state.requestedQueryKinds.has("requirementTracePage")).toBe(false);
    await screen.getByRole("button", { name: "Next requirements" }).click();
    await expect.element(screen.getByText("REQ-LATER · cap-members")).toBeVisible();
    await expect.element(screen.getByRole("button", { name: "Next requirements" })).toBeDisabled();
    await screen.getByRole("button", { name: "Previous requirements" }).click();
    await expect.element(screen.getByText("REQ-MEMBER · cap-members")).toBeVisible();
  });

  it("creates a release candidate and records integrated evidence for its exact identity", async () => {
    const { finishCondition, sourceCommit, sourceIdentity } = setupReleaseCandidate();
    await using screen = await render(<WorkflowBoardPage />);
    await screen.getByRole("tab", { name: "Verification & Release" }).click();
    await screen.rerender(<WorkflowBoardPage />);
    await screen.getByRole("button", { name: "New release candidate" }).click();
    await screen.getByLabelText("Candidate name").fill("Membership preview");
    await screen.getByLabelText("Delivery destination").fill("staging");
    await screen.getByLabelText("Integrated source identity").fill(sourceIdentity);
    await screen.getByLabelText("Artifact identity").fill("sha256:build");
    await screen.getByRole("checkbox", { name: "Membership access" }).click();
    await screen.getByRole("checkbox", { name: /Membership changes/ }).click();
    await screen.getByText("Only owners can add members", { exact: true }).click();
    await screen
      .getByRole("textbox", { name: "Verification procedure" })
      .fill("Exercise owner and member roles against staging");
    await screen.getByRole("button", { name: "Add setup handoff" }).click();
    await screen.getByLabelText("Needed capability").fill("Staging mail tenant");
    await screen.getByLabelText("Affected environment").fill("Staging identity service");
    await screen.getByLabelText("Accountable owner").fill("Release operator");
    await screen.getByLabelText("Smallest setup action").fill("Create a mail tenant for staging");
    await screen
      .getByLabelText("Access validation procedure")
      .fill("Sign in to the staging mail tenant");
    await screen.getByLabelText("Expected access observation").fill("Tenant dashboard opens");
    await screen.getByText("Only owners can add members", { exact: true }).click();
    await screen.getByText(finishCondition, { exact: true }).first().click();
    await screen
      .getByRole("textbox", { name: "Verification procedure" })
      .fill("Complete the full membership setup");
    await screen.getByRole("checkbox", { name: "Access available (legacy declaration)" }).click();
    state.projectProductWorkflowVersion = 23;
    await screen.rerender(<WorkflowBoardPage />);
    await screen.getByLabelText("Observation timing").last().click();
    await expect
      .element(browserPage.getByRole("option", { name: "Ongoing observation window" }))
      .not.toBeInTheDocument();
    await browserPage.getByRole("option", { name: "Before delivery" }).click();
    state.projectProductWorkflowVersion = 24;
    await screen.rerender(<WorkflowBoardPage />);
    await screen.getByLabelText("Observation timing").last().click();
    await browserPage.getByRole("option", { name: "Ongoing observation window" }).click();
    await screen.getByLabelText("Observation window (seconds)").fill("60");

    await screen.getByRole("button", { name: "Create release candidate" }).click();
    expect(
      state.calls.findLast(([label]) => label === "workflow board release command")?.[1],
    ).toMatchObject({
      action: {
        type: "createCandidate",
        content: {
          criteria: expect.arrayContaining([
            expect.objectContaining({
              id: "requirement:REQ-MEMBER",
              accessSetup: {
                capability: "Staging mail tenant",
                environment: "Staging identity service",
                owner: "Release operator",
                setupAction: "Create a mail tenant for staging",
                validationProcedure: "Sign in to the staging mail tenant",
                expectedObservation: "Tenant dashboard opens",
              },
            }),
            expect.objectContaining({
              id: "finishCondition:1",
              phase: "ongoing",
              observationWindowSeconds: 60,
              subjectKind: "finishCondition",
              subjectId: "1",
              procedure: "Complete the full membership setup",
              expectedObservation: finishCondition,
            }),
          ]),
        },
      },
    });
    await screen.rerender(<WorkflowBoardPage />);
    await expect.element(screen.getByText("Pre-delivery evidence incomplete")).toBeVisible();
    await expect.element(screen.getByText("Integration pending")).toBeVisible();
    await expect.element(screen.getByText("Delivery pending")).toBeVisible();
    await expect
      .element(screen.getByText("Some compatible candidate evidence is outside the report limit."))
      .toBeVisible();
    await expect
      .element(
        screen.getByText("Requirement traceability shows evidence for the current candidate."),
      )
      .toBeVisible();
    await screen.getByText("Completion details", { exact: true }).click();
    await expect.element(screen.getByText("candidate-compatible", { exact: true })).toBeVisible();
    await expect.element(screen.getByText("Access validation pending")).toBeVisible();
    await expect
      .element(screen.getByRole("button", { name: "Record verification observation" }).first())
      .toBeDisabled();
    await screen.getByRole("button", { name: "Record access validation" }).click();
    await screen.getByLabelText("Observed artifact identity").fill("sha256:build");
    await screen.getByLabelText("Observed source identity").fill(sourceIdentity);
    await screen.getByLabelText("Observed destination").fill("staging");
    await screen.getByLabelText("Observation result").click();
    await browserPage.getByRole("option", { name: "Passed" }).click();
    await screen.getByLabelText("Actual observation").fill("Tenant dashboard opened.");
    await screen.getByLabelText("Observation limitations").fill("Staging only.");
    await screen.getByRole("button", { name: "Save observation" }).click();
    expect(
      state.calls.findLast(([label]) => label === "workflow board release command")?.[1],
    ).toMatchObject({
      action: {
        type: "recordObservation",
        candidateId: "candidate-1",
        candidateDigest: "sha256:candidate",
        observation: {
          kind: "accessValidation",
          criterionId: "requirement:REQ-MEMBER",
          procedure: "Sign in to the staging mail tenant",
          boundary: "real",
          result: "passed",
        },
      },
    });
    await screen.rerender(<WorkflowBoardPage />);
    await expect.element(screen.getByText("Access validated")).toBeVisible();
    await screen.getByRole("button", { name: "Record verification observation" }).first().click();
    await screen.getByLabelText("Observed artifact identity").fill("sha256:build");
    await screen.getByLabelText("Observed source identity").fill(sourceIdentity);
    await screen.getByLabelText("Observed destination").fill("staging");
    await screen
      .getByLabelText("Actual observation")
      .fill("Member permissions were denied as expected.");
    await screen.getByLabelText("Observation limitations").fill("Staging only.");
    await screen.getByRole("button", { name: "Save observation" }).click();
    expect(
      state.calls.findLast(([label]) => label === "workflow board release command")?.[1],
    ).toMatchObject({
      projectId: PROJECT_ID,
      expectedRevision: 2,
      expectedBaselineId: "baseline-members",
      action: {
        type: "recordObservation",
        candidateId: "candidate-1",
        candidateDigest: "sha256:candidate",
        observation: {
          criterionId: "requirement:REQ-MEMBER",
          artifactIdentity: "sha256:build",
          sourceIdentity,
          destination: "staging",
          observationSummary: "Member permissions were denied as expected.",
        },
      },
    });
    await screen.getByRole("button", { name: "Record integration observation" }).click();
    const dialog = screen.getByRole("dialog", { name: "Record integration observation" });
    await expect
      .element(dialog.getByRole("checkbox", { name: /Membership changes/ }))
      .not.toBeChecked();
    await expect.element(dialog.getByRole("button", { name: "Save observation" })).toBeDisabled();
    await expect
      .element(dialog.getByText("Verify the accepted changes in Git"))
      .not.toBeInTheDocument();
    await dialog.getByRole("button", { name: "Cancel" }).click();
    state.projectProductWorkflowVersion = 28;
    await screen.rerender(<WorkflowBoardPage />);
    await screen.getByRole("button", { name: "Record integration observation" }).click();
    await dialog.getByLabelText("Observed artifact identity").fill("sha256:build");
    await dialog.getByLabelText("Observed source identity").fill("commit:different");
    await dialog.getByLabelText("Observed destination").fill("staging");
    await dialog.getByLabelText("Integration procedure").fill("Observe the staging build.");
    await dialog.getByLabelText("Actual observation").fill("Membership setup passed.");
    await dialog.getByLabelText("Observation limitations").fill("Staging only.");
    await dialog.getByLabelText("Observation result").click();
    await browserPage.getByRole("option", { name: "Passed" }).click();
    await dialog.getByRole("checkbox", { name: /Membership changes/ }).click();
    await dialog.getByRole("checkbox", { name: /Verify the accepted changes in Git/ }).click();
    await expect.element(dialog.getByRole("button", { name: "Save observation" })).toBeDisabled();
    await dialog.getByLabelText("Observed source identity").fill(sourceIdentity);
    await dialog.getByRole("button", { name: "Save observation" }).click();
    expect(
      state.calls.findLast(([label]) => label === "workflow board release command")?.[1],
    ).toMatchObject({
      action: {
        candidateId: "candidate-1",
        observation: {
          kind: "integration",
          sourceIdentity,
          result: "passed",
          boundary: "real",
          gitIntegrationAnchor: sourceCommit,
        },
      },
    });
    const traceDisclosure = screen.getByText("Requirement traceability", { exact: true });
    await expect.element(traceDisclosure).toBeVisible();
    if (!traceDisclosure.element().closest("details")?.open) await traceDisclosure.click();
    await screen.getByRole("button", { name: "Open decision", exact: true }).click();
    expect(state.search).toMatchObject({ card: CARD_1, stage: "spec", decision: "DEC-MEMBER" });
  });

  it("binds manual delivery to the authorized operation and keeps an unknown outcome blocked", async () => {
    const operation: ProductReleaseDeliveryOperation = {
      operationId: "delivery-1",
      digest: "sha256:operation",
      candidateId: "candidate-1",
      candidateDigest: "sha256:candidate",
      artifactIdentity: "sha256:artifact",
      sourceIdentity: "commit:A",
      destination: "staging",
      operation: "Install the staging build",
      procedure: "Apply the staged artifact and check its deployment ID",
      authorizedBy: "Owner",
      authorizedAt: "2026-11-24T00:00:00.000Z",
      startedBy: null,
      startedAt: null,
      status: "authorized",
      outcomes: [],
    };
    const initial: ProductReleaseSnapshot = {
      projectId: PROJECT_ID,
      revision: NonNegativeInt.make(1),
      currentBaselineId: "baseline-1",
      eligibleAcceptedChanges: [],
      deliveryOperations: [],
      currentCandidate: {
        candidateId: operation.candidateId,
        digest: operation.candidateDigest,
        baselineId: "baseline-1",
        baselineDigest: "sha256:baseline",
        baselineCurrent: true,
        content: {
          title: "Membership staging",
          artifactIdentity: operation.artifactIdentity,
          sourceIdentity: operation.sourceIdentity,
          destination: operation.destination,
          acceptedChangeReceiptIds: ["receipt-1"],
          capabilityIds: ["members"],
          criteria: [],
        },
        approvedBy: "Owner",
        approvedAt: operation.authorizedAt,
        observations: [],
        integrationVerified: true,
        preDeliveryReady: true,
        deliveryObserved: false,
        scopeVerified: false,
        remainingCapabilityIds: [],
        blockers: [],
      },
    };
    setup({
      projectProductWorkflowVersion: 5,
      search: { release: true },
      releaseSnapshot: initial,
      applyReleaseCommandHandler: ({ action, expectedRevision }) => {
        const status =
          action.type === "authorizeDelivery"
            ? "authorized"
            : action.type === "startDelivery"
              ? "started"
              : "unknown";
        state.releaseSnapshot = {
          ...initial,
          revision: NonNegativeInt.make(expectedRevision + 1),
          deliveryOperations: [{ ...operation, status }],
        };
        return state.releaseSnapshot;
      },
    });
    await using screen = await render(<WorkflowBoardPage />);
    await screen.getByRole("button", { name: "Authorize manual delivery" }).click();
    await screen.getByLabelText("Manual delivery operation").fill(operation.operation);
    await screen.getByLabelText("Delivery procedure").fill(operation.procedure);
    await screen.getByRole("button", { name: "Authorize operation" }).click();
    expect(state.calls.at(-1)?.[1]).toMatchObject({
      expectedRevision: 1,
      action: {
        type: "authorizeDelivery",
        candidateId: operation.candidateId,
        candidateDigest: operation.candidateDigest,
        operation: operation.operation,
        procedure: operation.procedure,
      },
    });
    await screen.rerender(<WorkflowBoardPage />);
    await screen.getByRole("button", { name: "Begin manual delivery" }).click();
    expect(state.calls.at(-1)?.[1]).toMatchObject({
      expectedRevision: 2,
      action: {
        type: "startDelivery",
        operationId: operation.operationId,
        operationDigest: operation.digest,
      },
    });
    await screen.rerender(<WorkflowBoardPage />);
    await screen.getByRole("button", { name: "Record delivery outcome" }).click();
    await screen.getByLabelText("Observed artifact identity").fill(operation.artifactIdentity);
    await screen.getByLabelText("Observed source identity").fill(operation.sourceIdentity);
    await screen.getByLabelText("Observed destination").fill(operation.destination);
    await screen
      .getByLabelText("Actual observation")
      .fill("The destination cannot confirm the operation yet.");
    await screen.getByLabelText("Observation limitations").fill("Status lookup unavailable.");
    await screen.getByRole("button", { name: "Save outcome" }).click();
    expect(state.calls.at(-1)?.[1]).toMatchObject({
      expectedRevision: 3,
      action: {
        type: "recordDeliveryOutcome",
        outcome: "unknown",
        operationId: operation.operationId,
        operationDigest: operation.digest,
        procedure: operation.procedure,
      },
    });
    await screen.rerender(<WorkflowBoardPage />);
    await expect.element(screen.getByText("Outcome unknown", { exact: true })).toBeVisible();
    await expect
      .element(screen.getByRole("button", { name: "Begin manual delivery" }))
      .not.toBeInTheDocument();
    await expect
      .element(screen.getByRole("button", { name: "Record delivery outcome" }))
      .toBeEnabled();

    state.projectProductWorkflowVersion = 24;
    const deliveredAt = "2026-11-24T00:00:00.123Z";
    state.releaseSnapshot = {
      ...initial,
      revision: NonNegativeInt.make(5),
      deliveryOperations: [
        {
          ...operation,
          status: "delivered",
          outcomes: [
            {
              sequence: NonNegativeInt.make(1),
              outcome: "delivered",
              observedAt: deliveredAt,
              observedBy: "Owner",
              observationSummary: "Installed",
              limitations: "Staging",
              remoteIdentity: null,
            },
          ],
        },
      ],
      currentCandidate: {
        ...initial.currentCandidate!,
        deliveryObserved: true,
        content: {
          ...initial.currentCandidate!.content,
          criteria: [
            {
              id: "window",
              subjectKind: "requirement",
              subjectId: "REQ-1",
              phase: "ongoing",
              observationWindowSeconds: 60,
              procedure: "Observe the delivered service",
              expectedObservation: "Service stays available",
              accessReady: true,
            },
          ],
        },
      },
    };
    await screen.rerender(<WorkflowBoardPage />);
    await screen.getByRole("button", { name: "Record verification observation" }).click();
    await expect.element(screen.getByText(/2026-11-24T00:01:00.123Z/)).toBeVisible();
    await screen.getByLabelText("Observed artifact identity").fill(operation.artifactIdentity);
    await screen.getByLabelText("Observed source identity").fill(operation.sourceIdentity);
    await screen.getByLabelText("Observed destination").fill(operation.destination);
    await screen
      .getByLabelText("Actual observation")
      .fill("Service remained available for the approved window");
    await screen.getByLabelText("Observation limitations").fill("Staging only");
    state.projectProductWorkflowVersion = 26;
    await screen.rerender(<WorkflowBoardPage />);
    await screen.getByLabelText("Observation result").click();
    await expect
      .element(browserPage.getByRole("option", { name: "Procedure error" }))
      .not.toBeInTheDocument();
    await browserPage.getByRole("option", { name: "Pending", exact: true }).click();
    state.projectProductWorkflowVersion = 27;
    await screen.rerender(<WorkflowBoardPage />);
    await screen.getByLabelText("Observation result").click();
    await browserPage.getByRole("option", { name: "Procedure error" }).click();
    await screen.getByLabelText("Observation result").click();
    await browserPage.getByRole("option", { name: "Inconclusive", exact: true }).click();
    await screen.getByRole("button", { name: "Save observation" }).click();
    expect(state.calls.at(-1)?.[1]).toMatchObject({
      action: {
        type: "recordObservation",
        observation: {
          procedure: "Observe the delivered service",
          result: "inconclusive",
          observationWindow: {
            operationId: operation.operationId,
            operationDigest: operation.digest,
            deliveredOutcomeSequence: 1,
            startedAt: deliveredAt,
            endedAt: "2026-11-24T00:01:00.123Z",
          },
        },
      },
    });
  });

  it("authorizes an exact release exception while keeping strict proof incomplete", async () => {
    const date = "2026-11-24T00:00:00.000Z";
    const criterionId = "requirement:REQ-ACCESS";
    const requirementId = "REQ-ACCESS";
    const operation = "Install the staging build";
    const candidate = {
      candidateId: "candidate-exception",
      digest: "sha256:candidate",
      baselineId: "baseline-exception",
      baselineDigest: "sha256:baseline",
      baselineCurrent: true,
      approvedBy: "Owner",
      approvedAt: date,
      content: {
        title: "Access staging",
        artifactIdentity: "sha256:artifact",
        sourceIdentity: "commit:A",
        destination: "staging",
        acceptedChangeReceiptIds: ["receipt-1"],
        capabilityIds: ["access"],
        criteria: [
          {
            id: criterionId,
            subjectKind: "requirement" as const,
            subjectId: requirementId,
            phase: "preDelivery" as const,
            procedure: "Exercise staging access",
            expectedObservation: "Owner access is visible",
            accessReady: true,
          },
        ],
      },
      observations: [],
      integrationVerified: true,
      preDeliveryReady: false,
      deliveryObserved: false,
      scopeVerified: false,
      deliveryConstraintsReady: true,
      requiredExceptionCriterionIds: [criterionId],
      remainingCapabilityIds: ["access"],
      blockers: ["Staging access verification remains pending"],
    } satisfies NonNullable<ProductReleaseSnapshot["currentCandidate"]>;
    const initial: ProductReleaseSnapshot = {
      projectId: PROJECT_ID,
      revision: NonNegativeInt.make(4),
      currentBaselineId: candidate.baselineId,
      eligibleAcceptedChanges: [],
      currentCandidate: candidate,
    };
    const exception = {
      exceptionId: "exception-1",
      digest: "sha256:exception",
      candidateId: candidate.candidateId,
      candidateDigest: candidate.digest,
      baselineId: candidate.baselineId,
      baselineDigest: candidate.baselineDigest,
      requirementId,
      criterionId,
      operation,
      reason: "Staging tenant is waiting for approval",
      consequences: "Access remains unverified",
      owner: "Release owner",
      revisitCondition: "When the tenant is available",
      authorizedBy: "Owner",
      authorizedSession: "pairing:release-owner",
      authorizedAt: date,
    };
    setup({
      projectProductWorkflowVersion: 12,
      search: { release: true },
      releaseSnapshot: initial,
      productTargetSnapshot: {
        projectId: PROJECT_ID,
        revision: NonNegativeInt.make(1),
        draft: null,
        coverage: [],
        legacyCardIds: [],
        accepted: {
          baselineId: candidate.baselineId,
          parentBaselineId: null,
          digest: candidate.baselineDigest,
          status: "accepted",
          acceptedBy: "Owner",
          acceptedAt: date,
          target: {
            title: "Access",
            purpose: "Control access",
            users: ["Owners"],
            outcomes: ["Manage access"],
            constraints: [],
            exclusions: [],
            finishConditions: ["Owners can sign in"],
            capabilities: [{ id: "access", title: "Access", outcome: "Control access" }],
            journeys: [],
            requirements: [
              {
                id: requirementId,
                capabilityId: "access",
                statement: "Owners can manage access",
                expectedObservation: "Owner access is visible",
                allowReleaseException: true,
              },
            ],
          },
        },
      },
      applyReleaseCommandHandler: ({ action, expectedRevision }) => {
        const current = state.releaseSnapshot ?? initial;
        if (action.type === "authorizeException") {
          state.releaseSnapshot = {
            ...current,
            revision: NonNegativeInt.make(expectedRevision + 1),
            currentCandidate: { ...candidate, releaseExceptions: [exception] },
          };
        }
        if (action.type === "revokeException" && current.currentCandidate) {
          state.releaseSnapshot = {
            ...current,
            revision: NonNegativeInt.make(expectedRevision + 1),
            currentCandidate: {
              ...current.currentCandidate,
              releaseExceptions: [
                {
                  ...exception,
                  revokedAt: date,
                  revokedBy: "Owner",
                  revokedSession: "pairing:release-owner",
                },
              ],
            },
          };
        }
        return state.releaseSnapshot ?? initial;
      },
    });
    await using screen = await render(<WorkflowBoardPage />);
    await expect.element(screen.getByText("Pre-delivery evidence incomplete")).toBeVisible();
    await screen.getByRole("button", { name: "Authorize requirement exception" }).click();
    const dialog = screen.getByRole("dialog", { name: "Authorize requirement exception" });
    await dialog.getByRole("textbox", { name: "Manual delivery operation" }).fill(operation);
    await dialog.getByRole("textbox", { name: "Reason" }).fill(exception.reason);
    await dialog.getByRole("textbox", { name: "Consequences" }).fill(exception.consequences);
    await dialog.getByRole("textbox", { name: "Accountable owner" }).fill(exception.owner);
    await dialog
      .getByRole("textbox", { name: "Revisit condition" })
      .fill(exception.revisitCondition);
    await dialog.getByRole("button", { name: "Authorize exception" }).click();
    expect(state.calls.at(-1)?.[1]).toMatchObject({
      expectedRevision: 4,
      action: {
        type: "authorizeException",
        candidateId: candidate.candidateId,
        candidateDigest: candidate.digest,
        requirementId,
        criterionId,
        operation,
      },
    });
    await screen.rerender(<WorkflowBoardPage />);
    await screen.getByRole("button", { name: "Authorize manual delivery" }).click();
    const delivery = screen.getByRole("dialog", { name: "Authorize manual delivery" });
    const operationField = delivery.getByRole("textbox", { name: "Manual delivery operation" });
    await operationField.fill("Install a different build");
    await delivery
      .getByRole("textbox", { name: "Delivery procedure" })
      .fill("Install and verify the staging deployment ID");
    await expect
      .element(delivery.getByRole("button", { name: "Authorize operation" }))
      .toBeDisabled();
    await operationField.fill(operation);
    await delivery.getByRole("button", { name: "Authorize operation" }).click();
    expect(state.calls.at(-1)?.[1]).toMatchObject({
      expectedRevision: 5,
      action: { type: "authorizeDelivery", operation },
    });
    const current = state.releaseSnapshot ?? initial;
    state.releaseSnapshot = {
      ...current,
      revision: NonNegativeInt.make(6),
      currentCandidate: { ...candidate, deliveryObserved: true, releaseExceptions: [exception] },
      deliveryOperations: [
        {
          operationId: "operation-1",
          digest: "sha256:operation",
          candidateId: candidate.candidateId,
          candidateDigest: candidate.digest,
          artifactIdentity: candidate.content.artifactIdentity,
          sourceIdentity: candidate.content.sourceIdentity,
          destination: candidate.content.destination,
          operation,
          procedure: "Install and verify the staging deployment ID",
          status: "delivered",
          authorizedBy: "Owner",
          authorizedAt: date,
          startedBy: "Owner",
          startedAt: date,
          exceptionIds: [exception.exceptionId],
          outcomes: [],
        },
      ],
    };
    await screen.rerender(<WorkflowBoardPage />);
    await expect
      .element(screen.getByText("Delivered with exceptions", { exact: true }).first())
      .toBeVisible();
    await screen.getByText(/Active exception/).click();
    await screen.getByRole("button", { name: "Revoke exception" }).click();
    expect(state.calls.at(-1)?.[1]).toMatchObject({
      expectedRevision: 6,
      action: {
        type: "revokeException",
        exceptionId: exception.exceptionId,
        exceptionDigest: exception.digest,
      },
    });
    await screen.rerender(<WorkflowBoardPage />);
    await expect.element(screen.getByText(/Revoked exception/)).toBeVisible();
    await expect
      .element(screen.getByText("Delivered with exceptions", { exact: true }).first())
      .toBeVisible();
    await expect.element(screen.getByText("Pre-delivery evidence incomplete")).toBeVisible();
  });

  it("authorizes an explicit multi-card execution objective and pauses its continuation", async () => {
    const first = makeSummary({
      cardId: CARD_1,
      title: "Membership permissions",
      stage: "execute",
      planApprovalStatus: "valid",
    });
    const second = makeSummary({
      cardId: CARD_2,
      title: "Account sessions",
      stage: "execute",
      planApprovalStatus: "valid",
    });
    const approvalId = WorkflowBoardApprovalId.make("objective-verification-plan");
    setup({
      projectProductWorkflowVersion: 18,
      cardDetail: makeDetail({
        cardId: CARD_1,
        stage: "execute",
        specApprovalStatus: "valid",
        planApprovalStatus: "valid",
        planApprovedRevision: PositiveInt.make(2),
        planApproval: {
          id: approvalId,
          gate: "plan",
          status: "valid",
          revision: PositiveInt.make(2),
          artifactDigest: "sha256:verification-plan",
          specDigest: "sha256:spec",
          wireframesDigest: null,
          approvedAt: first.updatedAt,
          approvedBy: "Owner",
        },
        checks: [{ id: "verify-memberships", argv: ["node", "verify.mjs"] }],
      }),
      snapshot: {
        projectId: PROJECT_ID,
        revision: NonNegativeInt.make(1),
        cards: [first, second],
        generatedAt: first.updatedAt,
      },
      applyExecutionObjectiveHandler: ({ action }) => {
        if (action.type === "authorize")
          state.executionObjective = {
            projectId: PROJECT_ID,
            environmentId: ENV_ID,
            objectiveId: action.objectiveId,
            baselineId: "baseline-1",
            actor: "Owner",
            tasks: [],
            maxDispatches: action.maxDispatches,
            revision: NonNegativeInt.make(1),
            status: "running",
            blocker: null,
            ...(action.waitForChangeAcceptance ? { waitForChangeAcceptance: true } : {}),
            ...(action.verification
              ? { verification: { ...action.verification, approvalId } }
              : {}),
            ...(action.review ? { review: { ...action.review, approvalId } } : {}),
            ...(action.reviews
              ? {
                  review: { ...action.reviews[0], approvalId },
                  pendingReviews: action.reviews
                    .slice(1)
                    .map((target) => ({ ...target, approvalId })),
                }
              : {}),
          };
        else if (action.type === "setStatus" && state.executionObjective !== null)
          state.executionObjective = {
            ...state.executionObjective,
            revision: NonNegativeInt.make(action.expectedRevision + 1),
            status: action.status,
          };
        return state.executionObjective;
      },
    });
    await using screen = await render(<WorkflowBoardPage />);
    expect(state.requestedQueryKinds.has("objective")).toBe(false);
    await screen.getByText("Execution objective", { exact: true }).click();
    await screen.getByRole("button", { name: "Set execution objective" }).click();
    await screen.getByRole("checkbox", { name: "Membership permissions" }).click();
    await screen.getByRole("checkbox", { name: "Account sessions" }).click();
    await screen.getByLabelText("Maximum task starts (1–100)").fill("2");
    await screen
      .getByRole("checkbox", { name: "Require a native verification check before completion" })
      .click();
    await expect
      .element(screen.getByRole("button", { name: "Authorize continuation" }))
      .toBeDisabled();
    await screen.getByRole("combobox", { name: "Verification card" }).click();
    await browserPage.getByRole("option", { name: "Membership permissions" }).click();
    await screen.getByRole("combobox", { name: "Verification check" }).click();
    await browserPage.getByRole("option", { name: "verify-memberships" }).click();
    await expect.element(screen.getByText('["node","verify.mjs"]', { exact: true })).toBeVisible();
    const automatic = screen.getByRole("checkbox", {
      name: "Run the selected check automatically after execution settles",
    });
    await expect.element(automatic).not.toBeChecked();
    await automatic.click();
    const independentReview = screen.getByRole("checkbox", {
      name: "Run an independent review before completion",
    });
    await expect.element(independentReview).not.toBeChecked();
    await independentReview.click();
    await expect
      .element(screen.getByRole("button", { name: "Authorize continuation" }))
      .toBeDisabled();
    await screen.getByRole("combobox", { name: "Review card" }).click();
    await browserPage.getByRole("option", { name: "Account sessions" }).click();
    await screen.getByLabelText("Maximum task and review starts (1–100)").fill("3");
    await screen.getByRole("button", { name: "Authorize continuation" }).click();
    expect(state.calls.at(-1)?.[1]).toMatchObject({
      projectId: PROJECT_ID,
      action: {
        type: "authorize",
        cardIds: [CARD_1, CARD_2],
        maxDispatches: 3,
        verification: { cardId: CARD_1, checkId: "verify-memberships", automatic: true },
        review: { cardId: CARD_2 },
      },
    });
    const objectiveId = state.executionObjective?.objectiveId;
    expect(objectiveId).toBeTruthy();
    await screen.rerender(<WorkflowBoardPage />);
    await expect.element(screen.getByText("Objective verification", { exact: true })).toBeVisible();
    await expect.element(screen.getByText("Automatic verification", { exact: true })).toBeVisible();
    await expect.element(screen.getByText("Objective review", { exact: true })).toBeVisible();
    await expect
      .element(
        screen.getByText("Verification receipt: No completion receipt recorded", { exact: true }),
      )
      .toBeVisible();
    await expect
      .element(screen.getByText("Review receipt: No completion receipt recorded", { exact: true }))
      .toBeVisible();
    expect(state.calls.some(([label]) => label === "workflow board retry step")).toBe(false);
    await screen.getByRole("button", { name: "Pause continuation" }).click();
    expect(state.calls.at(-1)?.[1]).toMatchObject({
      projectId: PROJECT_ID,
      action: { type: "setStatus", objectiveId, expectedRevision: 1, status: "paused" },
    });
    await screen.rerender(<WorkflowBoardPage />);
    await expect.element(screen.getByRole("button", { name: "Resume continuation" })).toBeEnabled();
    await screen.getByRole("button", { name: "Cancel continuation" }).click();
    state.projectProductWorkflowVersion = 31;
    await screen.rerender(<WorkflowBoardPage />);
    await screen.getByRole("button", { name: "Set execution objective" }).click();
    await screen.getByRole("checkbox", { name: "Membership permissions" }).click();
    await screen.getByRole("checkbox", { name: "Account sessions" }).click();
    await screen
      .getByRole("checkbox", { name: "Run independent reviews before completion" })
      .click();
    await screen.getByRole("checkbox", { name: "Review Membership permissions" }).click();
    await screen.getByRole("checkbox", { name: "Review Account sessions" }).click();
    await screen.getByRole("button", { name: "Move Account sessions earlier" }).click();
    await screen.getByLabelText("Maximum task and review starts (1–100)").fill("4");
    const waitForShip = screen.getByRole("checkbox", {
      name: "Wait for change acceptance in Ship",
    });
    await expect.element(waitForShip).not.toBeInTheDocument();
    state.projectProductWorkflowVersion = 36;
    await screen.rerender(<WorkflowBoardPage />);
    await waitForShip.click();
    await screen.getByRole("button", { name: "Authorize continuation" }).click();
    const ordered = state.calls.at(-1)?.[1] as ExecutionObjectiveCommandInput;
    expect(ordered.action).toMatchObject({
      type: "authorize",
      cardIds: [CARD_1, CARD_2],
      maxDispatches: 4,
      reviews: [{ cardId: CARD_2 }, { cardId: CARD_1 }],
      waitForChangeAcceptance: true,
    });
    expect(ordered.action).not.toHaveProperty("review");
    await screen.rerender(<WorkflowBoardPage />);
    await expect
      .element(screen.getByText("Accept each selected change in Ship, then resume continuation."))
      .toBeVisible();
    await screen.getByText("Other objective reviews", { exact: true }).click();
    await expect
      .element(screen.getByText("Membership permissions · Upcoming review", { exact: true }))
      .toBeVisible();
    if (!state.executionObjective) throw new Error("Expected an authorized objective");
    state.executionObjective = {
      ...state.executionObjective,
      status: "executionComplete",
      revision: NonNegativeInt.make(9),
      acceptedChanges: [
        {
          cardId: CARD_1,
          approvalId: "a-accept",
          receiptId: "r-accept",
          snapshotDigest: "sha256:accepted",
        },
      ],
    };
    const candidate = {
      candidateId: "objective-candidate",
      digest: "sha256:exact-candidate",
      baselineId: "baseline-1",
      baselineDigest: "sha256:baseline",
      baselineCurrent: true,
      content: {
        title: "Objective release",
        artifactIdentity: "artifact",
        sourceIdentity: `commit:${"a".repeat(40)}`,
        destination: "local fixture",
        acceptedChangeReceiptIds: ["another-receipt"],
        capabilityIds: ["members"],
        criteria: [],
      },
      approvedBy: "Owner",
      approvedAt: "2026-11-24T00:00:00.000Z",
      observations: [],
      integrationVerified: false,
      preDeliveryReady: false,
      deliveryObserved: false,
      scopeVerified: false,
      remainingCapabilityIds: [],
      blockers: [],
    } satisfies NonNullable<ProductReleaseSnapshot["currentCandidate"]>;
    state.releaseSnapshot = {
      projectId: PROJECT_ID,
      revision: NonNegativeInt.make(4),
      currentBaselineId: "baseline-1",
      eligibleAcceptedChanges: [],
      currentCandidate: candidate,
    };
    const bind = screen.getByRole("button", { name: "Verify Git inclusion for this candidate" });
    state.projectProductWorkflowVersion = 38;
    await screen.rerender(<WorkflowBoardPage />);
    await expect.element(bind).not.toBeInTheDocument();
    state.releaseSnapshot = {
      ...state.releaseSnapshot,
      currentCandidate: {
        ...candidate,
        content: { ...candidate.content, acceptedChangeReceiptIds: ["r-accept"] },
      },
    };
    await screen.rerender(<WorkflowBoardPage />);
    await bind.click();
    expect(state.calls.at(-1)?.[1]).toEqual({
      projectId: PROJECT_ID,
      action: {
        type: "bindReleaseIntegration",
        objectiveId: state.executionObjective.objectiveId,
        expectedRevision: 9,
        expectedReleaseRevision: 4,
        candidateId: "objective-candidate",
        candidateDigest: "sha256:exact-candidate",
      },
    });
    state.executionObjective = {
      ...state.executionObjective,
      revision: NonNegativeInt.make(10),
      releaseIntegration: {
        candidateId: candidate.candidateId,
        candidateDigest: candidate.digest,
        sourceIdentity: candidate.content.sourceIdentity,
        receiptIds: ["r-accept"],
        phase: "recorded",
        observationId: "included",
      },
    };
    state.releaseSnapshot = {
      ...state.releaseSnapshot,
      currentCandidate: {
        ...candidate,
        content: {
          ...candidate.content,
          acceptedChangeReceiptIds: ["r-accept"],
          criteria: ["first", "second"].map((id) => ({
            id,
            subjectKind: "requirement",
            subjectId: "req",
            phase: "preDelivery",
            procedure: `Check ${id}`,
            expectedObservation: "Exact evidence",
            accessReady: true,
            nativeCheck: { argv: ["git", "diff"], expectedExitCode: 0 },
          })),
        },
      },
    };
    const authorizeChecks = screen.getByRole("button", {
      name: "Authorize selected release Checks",
    });
    await screen.rerender(<WorkflowBoardPage />);
    await expect.element(authorizeChecks).not.toBeInTheDocument();
    state.projectProductWorkflowVersion = 45;
    await screen.rerender(<WorkflowBoardPage />);
    await expect.element(authorizeChecks).toBeDisabled();
    await screen.getByRole("checkbox", { name: /second · Check second/ }).click();
    await screen.getByRole("checkbox", { name: /first · Check first/ }).click();
    await authorizeChecks.click();
    expect(state.calls.at(-1)?.[1]).toEqual({
      projectId: PROJECT_ID,
      action: {
        type: "bindReleaseChecks",
        objectiveId: state.executionObjective.objectiveId,
        expectedRevision: 10,
        expectedReleaseRevision: 4,
        candidateId: candidate.candidateId,
        candidateDigest: candidate.digest,
        criterionIds: ["second", "first"],
      },
    });
    state.executionObjective = {
      ...state.executionObjective,
      revision: NonNegativeInt.make(11),
      status: "blocked",
      releaseChecks: {
        candidateId: candidate.candidateId,
        candidateDigest: candidate.digest,
        sourceIdentity: candidate.content.sourceIdentity,
        integrationObservationId: "included",
        criterionIds: ["second", "first"],
        cursor: NonNegativeInt.make(1),
        canReauthorize: false,
        targets: [
          {
            criterionId: "second",
            phase: "recorded",
            receiptId: "check-2",
            observationId: "obs-2",
          },
          { criterionId: "first", phase: "pending", receiptId: null, observationId: null },
        ],
      },
    };
    await screen.rerender(<WorkflowBoardPage />);
    const reauthorize = screen.getByRole("button", { name: "Reauthorize selected release Checks" });
    await expect.element(reauthorize).not.toBeInTheDocument();
    await expect.element(screen.getByText(/Observation recorded · check-2 · obs-2/)).toBeVisible();
    state.executionObjective = {
      ...state.executionObjective,
      releaseChecks: { ...state.executionObjective.releaseChecks!, canReauthorize: true },
    };
    await screen.rerender(<WorkflowBoardPage />);
    await reauthorize.click();
    expect(state.calls.at(-1)?.[1]).toMatchObject({
      action: {
        type: "bindReleaseChecks",
        expectedRevision: 11,
        criterionIds: ["first"],
      },
    });
    await proveObjectiveOwningCardNavigation(screen);
  });

  async function proveProductDraftRetention(
    screen: Awaited<ReturnType<typeof render>>,
    initial: ProductTargetSnapshot,
  ) {
    const handler = state.applyProductCommandHandler;
    await screen.getByLabelText("Product name").fill("Retained local product text");
    if (initial.accepted === null) throw new Error("Expected accepted Product fixture");
    const remoteAccepted = {
      ...initial.accepted,
      baselineId: "remote-baseline",
      digest: "sha256:remote-baseline",
      target: { ...initial.accepted.target, purpose: "Remote untouched purpose" },
    };
    const remote: ProductTargetSnapshot = {
      ...initial,
      revision: NonNegativeInt.make(initial.revision + 1),
      accepted: remoteAccepted,
      draft: {
        ...remoteAccepted,
        baselineId: "remote-proposal",
        parentBaselineId: "remote-baseline",
        status: "draft",
        acceptedBy: null,
        acceptedAt: null,
      },
    };
    state.productTargetSnapshot = remote;
    state.applyProductCommandHandler = async () => ({
      _tag: "Failure",
      cause: Cause.fail(new Error("product revision changed")),
    });
    await screen.rerender(<WorkflowBoardPage />);
    await expect
      .element(screen.getByRole("button", { name: "Submit for review", exact: true }))
      .toBeDisabled();
    await screen.getByRole("button", { name: "Save draft", exact: true }).click();
    expect(state.calls.at(-1)?.[1]).toMatchObject({
      expectedRevision: initial.revision,
      expectedBaselineId: initial.accepted?.baselineId ?? null,
      action: {
        type: "saveDraft",
        target: { title: "Retained local product text", purpose: initial.accepted?.target.purpose },
      },
    });
    await expect
      .element(screen.getByText("product revision changed", { exact: true }))
      .toBeVisible();
    state.productTargetSnapshot = { ...remote, draft: { ...remote.draft!, status: "inReview" } };
    await screen.rerender(<WorkflowBoardPage />);
    await expect
      .element(screen.getByRole("button", { name: "Accept reviewed baseline", exact: true }))
      .toBeDisabled();
    state.connected = false;
    await screen.rerender(<WorkflowBoardPage />);
    state.connected = true;
    await screen.rerender(<WorkflowBoardPage />);
    await expect
      .element(screen.getByLabelText("Product name"))
      .toHaveValue("Retained local product text");
    state.productQueryError = "Temporary product refresh failure";
    await screen.rerender(<WorkflowBoardPage />);
    state.productQueryError = null;
    await screen.rerender(<WorkflowBoardPage />);
    await expect
      .element(screen.getByLabelText("Product name"))
      .toHaveValue("Retained local product text");
    const originalSearch = state.search;
    state.multiCheckout = true;
    state.remoteProductWorkflowVersion = 15;
    state.search = { ...originalSearch, env: ENV_2_ID, projectId: PROJECT_2_ID };
    state.productTargetSnapshot = {
      ...remote,
      projectId: PROJECT_2_ID,
      accepted: {
        ...remoteAccepted,
        target: { ...remoteAccepted.target, title: "Other destination saved target" },
      },
      draft: null,
    };
    await screen.rerender(<WorkflowBoardPage />);
    await expect
      .element(screen.getByLabelText("Product name"))
      .toHaveValue("Other destination saved target");
    await screen.getByLabelText("Product name").fill("Other destination local text");
    state.search = originalSearch;
    state.productTargetSnapshot = { ...remote, draft: { ...remote.draft!, status: "inReview" } };
    await screen.rerender(<WorkflowBoardPage />);
    await expect
      .element(screen.getByLabelText("Product name"))
      .toHaveValue("Retained local product text");
    await screen.getByText("View current saved draft", { exact: true }).click();
    await expect.element(screen.getByText(/Remote untouched purpose/)).toBeVisible();
    await screen.getByRole("button", { name: "Discard local draft", exact: true }).click();
    await screen.getByRole("button", { name: "Keep local draft", exact: true }).click();
    await expect
      .element(screen.getByLabelText("Product name"))
      .toHaveValue("Retained local product text");
    await screen.getByRole("button", { name: "Discard local draft", exact: true }).click();
    await screen.getByRole("button", { name: "Discard and load saved draft", exact: true }).click();
    await expect.element(screen.getByLabelText("Purpose")).toHaveValue("Remote untouched purpose");
    state.multiCheckout = false;
    state.remoteProductWorkflowVersion = undefined;
    state.productTargetSnapshot = initial;
    state.applyProductCommandHandler = handler;
    await screen.rerender(<WorkflowBoardPage />);
  }
  async function proveProductPendingSave(
    screen: Awaited<ReturnType<typeof render>>,
    initial: ProductTargetSnapshot,
  ) {
    const handler = state.applyProductCommandHandler;
    const pending = Promise.withResolvers<{
      readonly _tag: "Success";
      readonly value: ProductTargetSnapshot;
    }>();
    state.applyProductCommandHandler = () => pending.promise;
    await screen.getByLabelText("Product name").fill("Submitted product draft");
    await screen.getByRole("button", { name: "Save draft", exact: true }).click();
    await expect
      .element(screen.getByRole("button", { name: "Saving…", exact: true }))
      .toBeDisabled();
    const input = state.calls.at(-1)?.[1] as ProductTargetCommandInput;
    expect(input).toMatchObject({
      expectedRevision: initial.revision,
      expectedBaselineId: initial.accepted?.baselineId ?? null,
      action: { type: "saveDraft", target: { title: "Submitted product draft" } },
    });
    if (input.action.type !== "saveDraft") throw new Error("Expected whole-target save");
    await expect.element(screen.getByLabelText("Product name")).toBeDisabled();
    state.connected = false;
    await screen.rerender(<WorkflowBoardPage />);
    state.connected = true;
    await screen.rerender(<WorkflowBoardPage />);
    await screen.getByLabelText("Product name").fill("New text while save is pending");
    const saved: ProductTargetSnapshot = {
      ...initial,
      revision: NonNegativeInt.make(initial.revision + 1),
      draft: {
        baselineId: "pending-save-draft",
        parentBaselineId: initial.accepted?.baselineId ?? null,
        digest: "sha256:pending-draft",
        status: "draft",
        target: input.action.target,
        acceptedBy: null,
        acceptedAt: null,
      },
    };
    state.productTargetSnapshot = saved;
    pending.resolve({ _tag: "Success", value: saved });
    await expect
      .element(screen.getByRole("button", { name: "Save draft", exact: true }))
      .toBeEnabled();
    await expect
      .element(screen.getByLabelText("Product name"))
      .toHaveValue("New text while save is pending");
    await screen.rerender(<WorkflowBoardPage />);
    await expect
      .element(screen.getByRole("button", { name: "Submit for review", exact: true }))
      .toBeDisabled();
    await screen.getByRole("button", { name: "Discard local draft", exact: true }).click();
    await screen.getByRole("button", { name: "Discard and load saved draft", exact: true }).click();
    await expect
      .element(screen.getByLabelText("Product name"))
      .toHaveValue("Submitted product draft");
    state.productTargetSnapshot = initial;
    state.applyProductCommandHandler = handler;
    await screen.rerender(<WorkflowBoardPage />);
  }
  async function proveDesignDraftRetention(screen: Awaited<ReturnType<typeof render>>) {
    const initial = state.designSnapshot!;
    state.designSnapshot = { ...initial, revision: NonNegativeInt.make(initial.revision + 1) };
    state.designCommandError = "design revision changed";
    await screen.rerender(<WorkflowBoardPage />);
    await screen.getByRole("button", { name: "Save design draft", exact: true }).click();
    expect(state.calls.at(-1)?.[1]).toMatchObject({
      expectedRevision: initial.revision,
      expectedBaselineId: initial.currentBaselineId,
      action: { type: "saveDraft", content: { title: "Revised membership design" } },
    });
    await expect
      .element(screen.getByText("design revision changed", { exact: true }))
      .toBeVisible();
    state.connected = false;
    await screen.rerender(<WorkflowBoardPage />);
    state.connected = true;
    await screen.rerender(<WorkflowBoardPage />);
    await expect
      .element(screen.getByLabelText("Design title"))
      .toHaveValue("Revised membership design");
    const retainedSummary = Array.from(screen.container.querySelectorAll("details > summary")).find(
      (summary) => summary.textContent === "Membership endpoint",
    );
    if (!retainedSummary) throw new Error("Expected retained Membership endpoint artifact");
    expect(retainedSummary.parentElement?.getAttribute("open")).toBeNull();
    await browserPage.elementLocator(retainedSummary).click();
    await expect
      .element(screen.getByRole("textbox", { name: "Artifact content" }))
      .toHaveValue("Membership requires owner authorization.");
    state.designQueryError = "Temporary design refresh failure";
    await screen.rerender(<WorkflowBoardPage />);
    state.designQueryError = null;
    await screen.rerender(<WorkflowBoardPage />);
    await expect
      .element(screen.getByLabelText("Design title"))
      .toHaveValue("Revised membership design");
    state.designSnapshot = initial;
    state.designCommandError = null;
    await screen.rerender(<WorkflowBoardPage />);
  }
  function setupProductTarget() {
    const productCard = makeSummary({ cardId: CARD_1, title: "Accounts" });
    const reportingCard = makeSummary({ cardId: CARD_2, title: "Archived reporting rollout" });
    const acceptedTarget: ProductTargetContent = {
      title: "Accounts",
      purpose: "Manage customer accounts.",
      users: ["Account teams"],
      outcomes: ["Teams can manage account records."],
      constraints: [],
      exclusions: ["Support spreadsheets"],
      finishConditions: ["Archived reports are retained"],
      capabilities: [
        { id: "cap-accounts", title: "Account management", outcome: "Manage account records." },
        { id: "cap-reporting", title: "Legacy reporting", outcome: "Generate archived reports." },
      ],
      milestones: [],
      journeys: [],
      requirements: [
        {
          id: "REQ-ACCOUNT",
          capabilityId: "cap-accounts",
          statement: "Account teams can manage their records",
          expectedObservation: "An account change is saved",
        },
      ],
    };
    const initial: ProductTargetSnapshot = {
      projectId: PROJECT_ID,
      revision: NonNegativeInt.make(0),
      accepted: {
        baselineId: "baseline-accepted",
        parentBaselineId: null,
        digest: "sha256:accepted-product",
        status: "accepted",
        target: acceptedTarget,
        acceptedBy: "client",
        acceptedAt: "2026-11-27T12:00:00.000Z",
      },
      draft: null,
      coverage: [
        { capabilityId: "cap-accounts", cardIds: [] },
        { capabilityId: "cap-reporting", cardIds: [CARD_2] },
      ],
      legacyCardIds: [CARD_1],
    };
    setup({
      projectProductWorkflowVersion: 15,
      decisionsResult: {
        decisions: [
          {
            cardId: CARD_1,
            cardTitle: productCard.title,
            stage: "spec",
            decision: {
              id: "DEC-ACCOUNT",
              prompt: "Who can view an account?",
              status: "unresolved",
              lastAction: null,
              answer: null,
              recommendation: null,
              updatedAt: productCard.updatedAt,
            },
          },
        ],
      },
      snapshot: {
        projectId: PROJECT_ID,
        revision: NonNegativeInt.make(1),
        cards: [productCard, reportingCard],
        generatedAt: IsoDateTime.make("2026-11-24T00:01:00.000Z"),
      },
      productTargetSnapshot: initial,
    });
    state.applyProductCommandHandler = async (rawInput) => {
      const input = rawInput as ProductTargetCommandInput;
      const action = input.action;
      const prior = state.productTargetSnapshot ?? initial;
      const target =
        action.type === "saveDraft" ? action.target : (prior.draft ?? prior.accepted)!.target;
      const base = {
        baselineId:
          "baselineId" in action ? action.baselineId : (prior.draft?.baselineId ?? "baseline-1"),
        parentBaselineId: null,
        digest:
          "digest" in action ? action.digest : (prior.draft?.digest ?? "sha256:product-target"),
        status: "draft" as const,
        target,
        acceptedBy: null,
        acceptedAt: null,
      };
      let next: ProductTargetSnapshot;
      if (action.type === "submitDraft") {
        next = {
          ...prior,
          revision: NonNegativeInt.make(prior.revision + 1),
          draft: { ...base, status: "inReview" },
        };
      } else if (action.type === "acceptBaseline") {
        next = {
          ...prior,
          revision: NonNegativeInt.make(prior.revision + 1),
          accepted: {
            ...base,
            baselineId: action.baselineId,
            digest: action.digest,
            status: "accepted",
            acceptedBy: "client",
            acceptedAt: "2026-11-28T12:00:00.000Z",
          },
          draft: null,
          coverage: target.capabilities.map((capability) => ({
            capabilityId: capability.id,
            cardIds: [],
          })),
        };
      } else if (action.type === "linkCard") {
        next = {
          ...prior,
          revision: NonNegativeInt.make(prior.revision + 1),
          coverage: prior.coverage.map((entry) => ({
            ...entry,
            cardIds: action.capabilityIds.includes(entry.capabilityId)
              ? [...new Set([...entry.cardIds.filter((id) => id !== action.cardId), action.cardId])]
              : entry.cardIds.filter((id) => id !== action.cardId),
          })),
          legacyCardIds: prior.legacyCardIds.filter((id) => id !== action.cardId),
        };
      } else {
        next = { ...prior, revision: NonNegativeInt.make(prior.revision + 1), draft: base };
      }
      state.productTargetSnapshot = next;
      return { _tag: "Success", value: next };
    };
    return { acceptedTarget, initial, reportingCard };
  }

  it("keeps local product edits across a revision conflict and a pending save", async () => {
    const { initial } = setupProductTarget();
    await using screen = await render(<WorkflowBoardPage />);
    await expect.element(screen.getByRole("tab", { name: "Product" })).toBeVisible();
    await screen.getByRole("tab", { name: "Product" }).click();
    await screen.rerender(<WorkflowBoardPage />);
    await expect.element(screen.getByRole("heading", { name: "Product target" })).toBeVisible();
    await proveProductDraftRetention(screen, initial);
    await proveProductPendingSave(screen, initial);
  });

  it("keeps product fields mounted while their IDs are edited", async () => {
    setupProductTarget();
    await using screen = await render(<WorkflowBoardPage />);
    await expect.element(screen.getByRole("tab", { name: "Product" })).toBeVisible();
    await screen.getByRole("tab", { name: "Product" }).click();
    await screen.rerender(<WorkflowBoardPage />);
    await expect.element(screen.getByRole("heading", { name: "Product target" })).toBeVisible();
    const capabilityId = screen.getByLabelText("Capability ID", { exact: true }).first();
    const capabilityIdNode = capabilityId.element();
    const outcomeNode = screen.getByLabelText("Observable outcome").first().element();
    await capabilityId.click();
    await userEvent.keyboard("{End}-typed");
    await expect.element(capabilityId).toHaveValue("cap-accounts-typed");
    expect(capabilityId.element()).toBe(capabilityIdNode);
    expect(document.activeElement).toBe(capabilityIdNode);
    expect(screen.getByLabelText("Observable outcome").first().element()).toBe(outcomeNode);
    await capabilityId.fill("cap-accounts");
    await screen.getByRole("button", { name: "Remove" }).nth(1).click();
    async function proveStableProductId(label: string, index = 0) {
      const control = screen.getByLabelText(label, { exact: true }).nth(index);
      const node = control.element() as HTMLInputElement;
      const original = node.value;
      await control.click();
      await userEvent.keyboard("{End}-typed");
      await expect.element(control).toHaveValue(`${original}-typed`);
      expect(control.element()).toBe(node);
      expect(document.activeElement).toBe(node);
      await control.fill(original);
    }
    await proveStableProductId("Requirement ID");
    await screen.getByRole("button", { name: "Add capability" }).click();
    await screen.getByRole("button", { name: "Add capability" }).click();
    const survivingCapabilityNode = screen
      .getByLabelText("Capability ID", { exact: true })
      .nth(2)
      .element();
    await screen.getByRole("button", { name: "Remove", exact: true }).nth(1).click();
    expect(screen.getByLabelText("Capability ID", { exact: true }).nth(1).element()).toBe(
      survivingCapabilityNode,
    );
    await proveStableProductId("Capability ID", 1);
    await screen.getByRole("button", { name: "Remove", exact: true }).nth(1).click();
    await screen.getByRole("button", { name: "Add milestone" }).click();
    await proveStableProductId("Milestone ID");
    await screen.getByRole("button", { name: "Add journey" }).click();
    await proveStableProductId("Journey ID");
    await screen.getByRole("button", { name: "Remove journey", exact: true }).click();
  });

  it("authors and accepts a product target, reports unlinked scope, and links a legacy card", async () => {
    const { acceptedTarget, reportingCard } = setupProductTarget();
    await using screen = await render(<WorkflowBoardPage />);
    await expect.element(screen.getByRole("tab", { name: "Product" })).toBeVisible();
    await screen.getByRole("tab", { name: "Product" }).click();
    await screen.rerender(<WorkflowBoardPage />);
    await expect.element(screen.getByRole("heading", { name: "Product target" })).toBeVisible();
    await screen.getByLabelText("Product name").fill("Accounts product");
    await screen.getByLabelText("Purpose").fill("Let teams manage accounts.");
    await screen.getByLabelText("Finish conditions").fill("Account changes are retained");
    await screen.getByLabelText("Exclusions").fill("Support archived reports");
    await screen
      .getByLabelText("Expected observation", { exact: true })
      .fill("Saved changes reappear after reload");
    await screen.getByLabelText("Capability").first().fill("Manage accounts");
    await screen
      .getByLabelText("Observable outcome")
      .first()
      .fill("Users can create and update accounts.");
    await screen.getByRole("button", { name: "Remove" }).nth(1).click();
    await screen.getByRole("button", { name: "Add milestone" }).click();
    await screen.getByLabelText("Milestone").fill("Account management v1");
    await screen.getByRole("checkbox", { name: "Manage accounts" }).click();
    expect(state.decisionsRequests).toHaveLength(0);
    await screen.getByRole("button", { name: "Link a decision" }).click();
    const chooser = screen.getByRole("dialog", { name: "Link a decision" });
    await expect.element(chooser.getByText("Who can view an account?")).toBeVisible();
    await chooser.getByRole("button", { name: "Link decision" }).click();
    await expect
      .element(screen.getByText(`${CARD_1} · DEC-ACCOUNT`, { exact: true }))
      .toBeVisible();
    await screen.getByRole("button", { name: "Save draft" }).click();
    expect(state.calls.at(-1)?.[1]).toMatchObject({
      expectedBaselineId: "baseline-accepted",
      action: {
        type: "saveDraft",
        target: {
          title: "Accounts product",
          requirements: [
            { id: "REQ-ACCOUNT", decisionLinks: [{ cardId: CARD_1, decisionId: "DEC-ACCOUNT" }] },
          ],
        },
      },
    });
    await screen.rerender(<WorkflowBoardPage />);
    await screen.getByRole("button", { name: "Submit for review" }).click();
    expect(state.calls.at(-1)?.[1]).toMatchObject({
      action: { type: "submitDraft", baselineId: "baseline-1" },
    });
    await screen.rerender(<WorkflowBoardPage />);
    const proposalChanges = screen.getByRole("region", { name: "Proposal scope changes" });
    await expect.element(proposalChanges.getByText("Legacy reporting")).toBeVisible();
    await expect.element(proposalChanges.getByText("Changed capabilities")).toBeVisible();
    await expect
      .element(proposalChanges.getByText(/Account management → Manage accounts/))
      .toBeVisible();
    await proposalChanges
      .getByText("Requirements · 0 added, 0 removed, 1 changed", { exact: true })
      .click();
    await expect
      .element(proposalChanges.getByText("REQ-ACCOUNT · Changed", { exact: true }))
      .toBeVisible();
    await expect
      .element(proposalChanges.getByText("Accepted: An account change is saved", { exact: true }))
      .toBeVisible();
    await expect
      .element(
        proposalChanges.getByText("Proposed: Saved changes reappear after reload", { exact: true }),
      )
      .toBeVisible();
    await expect
      .element(proposalChanges.getByText(`Proposed: ${CARD_1} · DEC-ACCOUNT`, { exact: true }))
      .toBeVisible();
    await proposalChanges.getByText("Changed finish conditions", { exact: true }).click();
    await expect
      .element(proposalChanges.getByText("Removed: Archived reports are retained", { exact: true }))
      .toBeVisible();
    await expect
      .element(proposalChanges.getByText("Added: Account changes are retained", { exact: true }))
      .toBeVisible();
    await proposalChanges.getByText("Changed exclusions", { exact: true }).click();
    await expect
      .element(proposalChanges.getByText("Added: Support archived reports", { exact: true }))
      .toBeVisible();
    await proposalChanges.getByText("Linked work to review (1)", { exact: true }).click();
    await proposalChanges.getByRole("button", { name: "Archived reporting rollout" }).click();
    expect(state.search).toMatchObject({ card: CARD_2, stage: reportingCard.stage });
    await screen.rerender(<WorkflowBoardPage />);
    await screen.getByRole("tab", { name: "Product" }).click();
    await screen.rerender(<WorkflowBoardPage />);
    expect(state.productTargetSnapshot?.accepted?.target).toEqual(acceptedTarget);
    await screen.getByRole("button", { name: "Revise draft" }).click();
    expect(state.calls.at(-1)?.[1]).toMatchObject({
      action: { type: "saveDraft", target: { title: "Accounts product" } },
    });
    await screen.rerender(<WorkflowBoardPage />);
    const revisedProposalChanges = screen.getByRole("region", {
      name: "Proposal scope changes",
    });
    await expect.element(revisedProposalChanges.getByText("Legacy reporting")).toBeVisible();
    await screen.getByRole("button", { name: "Submit for review" }).click();
    await screen.rerender(<WorkflowBoardPage />);
    await screen.getByRole("button", { name: "Accept reviewed baseline" }).click();
    expect(state.calls.at(-1)?.[1]).toMatchObject({
      action: { type: "acceptBaseline", baselineId: "baseline-1", digest: "sha256:product-target" },
    });
    await screen.rerender(<WorkflowBoardPage />);
    await expect
      .element(
        screen.getByRole("region", { name: "Capability coverage" }).getByText("Legacy reporting"),
      )
      .not.toBeInTheDocument();
    await expect
      .element(screen.getByText("1 accepted capabilities have no linked work card."))
      .toBeVisible();
    await screen.getByRole("button", { name: "Account management v1" }).click();
    await expect
      .element(
        screen.getByText("1 of 1 capabilities in Account management v1 have no linked work card."),
      )
      .toBeVisible();
    await screen.getByRole("button", { name: "Full product" }).click();
    const accountLinks = screen.getByRole("group", { name: "Capabilities for Accounts" });
    await accountLinks.getByLabelText("Manage accounts").click();
    const saveAccountLinks = screen
      .getByRole("button", { name: "Save links" })
      .all()
      .find((button) => !button.element().hasAttribute("disabled"));
    expect(saveAccountLinks).toBeDefined();
    await saveAccountLinks!.click();
    expect(state.calls.at(-1)?.[1]).toMatchObject({
      action: { type: "linkCard", cardId: CARD_1, capabilityIds: [expect.stringMatching(/^cap-/)] },
    });
    await screen.rerender(<WorkflowBoardPage />);
    await expect
      .element(screen.getByText("0 accepted capabilities have no linked work card."))
      .toBeVisible();
    await expect.element(screen.getByText("1 of 1 linked")).toBeVisible();
  });

  it("downloads, reviews, and explicitly restores product intent with historical decision provenance", async () => {
    const historical: NonNullable<ProductTargetSnapshot["decisionProvenance"]> = {
      historicalOnly: true,
      observationBoundary: "exportSnapshot",
      recordCount: NonNegativeInt.make(1),
      recordsTruncated: false,
      truncated: false,
      omittedLinkCount: NonNegativeInt.make(0),
      omitted: [],
      records: [
        {
          sourceProjectId: "source-project",
          baselineId: "baseline-accepted",
          baselineDigest: "sha256:accepted-intent",
          requirementId: "REQ-OLD",
          cardId: CARD_1,
          decisionId: "DEC-OLD",
          status: "accepted",
          selectionDigest: "sha256:old-decision-selection",
        },
      ],
    };
    const archivedPlan = {
      sourceProjectId: "source-project",
      baselineId: "baseline-accepted",
      baselineDigest: "sha256:accepted-intent",
      linkSetDigest: "sha256:archived-links",
      cardId: "archived-card",
      planApprovalId: "archived-plan-approval",
      planDigest: "sha256:archived-plan",
      specDigest: "sha256:archived-spec",
    };
    const acceptanceHistory: NonNullable<ProductTargetSnapshot["acceptanceHistory"]> = {
      historicalOnly: true,
      observationBoundary: "exportSnapshot",
      omitted: ["rawObservations", "sessions", "logs", "liveAuthority"],
      omittedRecordCount: NonNegativeInt.make(7),
      recordCount: NonNegativeInt.make(2),
      recordsTruncated: false,
      records: [
        {
          ...archivedPlan,
          criterionId: "AC-OLD",
          eventId: "archived-observation",
          recordDigest: "sha256:observation-fingerprint",
          identityDigest: "sha256:observation-identity",
          event: { kind: "procedureObservation", procedureDigest: "sha256:archived-procedure" },
        },
        {
          ...archivedPlan,
          criterionId: "AC-OLD",
          eventId: "archived-selection",
          recordDigest: "sha256:selection-fingerprint",
          identityDigest: "sha256:selection-identity",
          event: {
            kind: "methodSelection",
            methodId: "archived-manual-method",
            catalogDigest: "sha256:archived-catalog",
            methodDigest: "sha256:archived-method",
          },
        },
      ],
    };
    const restoredTarget: ProductTargetContent = {
      title: "Restored accounts",
      purpose: "Restore product intent.",
      users: [],
      outcomes: [],
      constraints: [],
      exclusions: [],
      finishConditions: [],
      capabilities: [{ id: "accounts", title: "Accounts", outcome: "Read an account" }],
      journeys: [],
      requirements: [
        {
          id: "REQ-OLD",
          capabilityId: "accounts",
          statement: "Account records are available",
          expectedObservation: "Existing owner can read an account",
          decisionLinks: [{ cardId: CARD_1, decisionId: "DEC-OLD" }],
        },
      ],
    };
    const bundle: ProductIntentBundle = {
      schemaVersion: 6,
      checksum: "sha256:intent-bundle",
      intent: {
        sourceProjectId: "source-project",
        acceptedBaselineId: "baseline-accepted",
        acceptedHistory: [{ target: restoredTarget }],
        draft: null,
        decisionProvenance: historical,
        cliAdoptionHistory: {
          schemaVersion: "legioncode-cli-adoption-history/v1",
          historicalOnly: true,
          observationBoundary: "exportSnapshot",
          restoredAuthority: "none",
          omitted: ["activeHeadAuthority"],
          unavailableRecordCount: 1,
          omittedRecordCount: 2,
          omittedDigest: "sha256:archive-omissions",
          records: [
            {
              sourceProjectId: "source-project",
              cardId: CARD_1,
              kind: "sourceProvenance",
              recordId: "archived-cli-source",
              payloadByteLength: 900000,
              payloadDigest: "sha256:large-source",
              unavailableReason: "recordPayloadTooLarge",
              identityDigest: "sha256:archived-source-id",
            },
          ],
          digest: "sha256:cli-archive",
        },
        acceptanceHistory: {
          historicalOnly: true,
          observationBoundary: "exportSnapshot",
          omitted: acceptanceHistory.omitted,
          omittedRecordCount: 7,
          plans: [archivedPlan],
          records: acceptanceHistory.records,
        },
        design: {
          acceptedDesignId: "design-one",
          revisions: [{ content: { title: "Restored account system design" } }],
        },
        releaseEvidence: {
          omitted: ["rawEvidenceArtifacts", "executionLogs", "operatorFreeText", "liveAuthority"],
          candidates: [
            {
              sourceProjectId: "source-project",
              candidateId: "restored-release-candidate",
              digest: "sha256:release-candidate",
              baselineId: "baseline-accepted",
              baselineDigest: "sha256:accepted-intent",
              artifactIdentityDigest: "sha256:release-artifact-identity",
              sourceIdentityDigest: "sha256:release-source-identity",
              destinationDigest: "sha256:release-destination",
              approvedBy: "user",
              approvedAt: "2026-11-28T12:10:00.000Z",
              capabilityIds: [],
              criteria: [],
              acceptedChanges: [],
              observations: [],
              operations: [],
            },
          ],
        },
      },
    };
    const initial: ProductTargetSnapshot = {
      projectId: PROJECT_ID,
      revision: NonNegativeInt.make(0),
      accepted: null,
      draft: null,
      coverage: [],
      legacyCardIds: [],
    };
    const acceptedSnapshot: ProductTargetSnapshot = {
      ...initial,
      accepted: {
        baselineId: "baseline-accepted",
        parentBaselineId: null,
        digest: "sha256:accepted-intent",
        status: "accepted",
        target: restoredTarget,
        acceptedBy: "user",
        acceptedAt: "2026-11-28T12:00:00.000Z",
      },
    };
    setup({
      projectProductWorkflowVersion: 1,
      productTargetSnapshot: acceptedSnapshot,
      productIntentExportBundle: bundle,
    });

    await using screen = await render(<WorkflowBoardPage />);
    await screen.getByRole("tab", { name: "Product" }).click();
    await screen.rerender(<WorkflowBoardPage />);
    using createObjectUrl = vi.spyOn(URL, "createObjectURL").mockReturnValue("blob:product-intent");
    using anchorClick = vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(() => {});
    await screen.getByRole("button", { name: "Download intent bundle" }).click();
    const downloaded = createObjectUrl.mock.calls[0]?.[0];
    if (!(downloaded instanceof Blob)) throw new Error("Expected an intent bundle download");
    expect(JSON.parse(await downloaded.text())).toEqual(bundle);
    expect(anchorClick).toHaveBeenCalled();
    expect(state.calls.at(-1)).toMatchObject([
      "workflow board product intent export",
      { projectId: PROJECT_ID },
    ]);
    state.productTargetSnapshot = initial;
    await screen.rerender(<WorkflowBoardPage />);

    const file = new File([downloaded], "intent.json", { type: "application/json" });
    await userEvent.upload(screen.getByLabelText("Upload intent bundle"), file);
    await expect.element(screen.getByText(/sha256:intent-bundle/)).toBeVisible();
    await screen.getByText("Review intent data").click();
    await expect.element(screen.getByText(/Restored accounts/)).toBeVisible();
    await expect.element(screen.getByText(/Restored account system design/)).toBeVisible();
    await expect.element(screen.getByText(/restored-release-candidate/)).toBeVisible();
    await expect.element(screen.getByText(/sha256:release-artifact-identity/)).toBeVisible();

    state.applyProductCommandHandler = async (rawInput) => {
      const input = rawInput as ProductTargetCommandInput;
      expect(input).toMatchObject({
        projectId: PROJECT_ID,
        expectedBaselineId: null,
        action: { type: "restoreIntent", bundle },
      });
      return {
        _tag: "Failure",
        cause: Cause.fail(new Error("Server rejected this bundle")),
      };
    };
    await screen.getByRole("button", { name: "Restore this intent" }).click();
    await expect.element(screen.getByText("Server rejected this bundle")).toBeVisible();
    await expect.element(screen.getByText(/sha256:intent-bundle/)).toBeVisible();
    await expect.element(screen.getByRole("button", { name: "Restore this intent" })).toBeEnabled();

    state.applyProductCommandHandler = async () => {
      state.productTargetSnapshot = {
        ...acceptedSnapshot,
        decisionProvenance: historical,
        acceptanceHistory,
        cliAdoptionHistorySummary: {
          historicalOnly: true,
          observationBoundary: "exportSnapshot",
          restoredAuthority: "none",
          recordCount: NonNegativeInt.make(1),
          cardCount: NonNegativeInt.make(1),
          sourceProjectCount: NonNegativeInt.make(1),
          unavailableRecordCount: NonNegativeInt.make(1),
          omittedRecordCount: NonNegativeInt.make(2),
          digest: "sha256:cli-archive",
        },
      };
      return { _tag: "Success", value: state.productTargetSnapshot };
    };
    await screen.getByRole("button", { name: "Restore this intent" }).click();
    await screen.rerender(<WorkflowBoardPage />);
    await screen.getByText("Restored CLI adoption history", { exact: true }).click();
    await expect.element(screen.getByText("sha256:cli-archive", { exact: true })).toBeVisible();
    state.productIntentExportBundle = null;
    await screen.getByRole("button", { name: "Inspect archived validator evidence" }).click();
    await expect
      .element(screen.getByText("Archived evidence unavailable", { exact: true }))
      .toBeVisible();
    await screen.getByRole("button", { name: "Hide archived validator evidence" }).click();
    await expect
      .element(screen.getByText("Archived evidence unavailable", { exact: true }))
      .not.toBeInTheDocument();
    await screen.getByRole("button", { name: "Inspect archived CLI execution" }).click();
    await expect
      .element(screen.getByText("Archived evidence unavailable", { exact: true }))
      .toBeVisible();
    await screen.getByRole("button", { name: "Hide archived CLI execution" }).click();
    const archivedEvidence: WorkflowBoardCliHistoricalExecutionEvidence = {
      source: null,
      schemaVersion: null,
      specId: null,
      approvalId: null,
      planFingerprint: null,
      productFingerprint: null,
      environmentFingerprint: null,
      documentStatus: null,
      updatedAt: null,
      executedAt: null,
      completedTaskIds: null,
      commands: [],
      omittedCommandCount: NonNegativeInt.make(0),
      omittedCommandsDigest: null,
      diagnostics: [],
    };
    const archivedPayload = JSON.stringify({
      historicalReceipts: [
        {
          id: "original-execution-receipt",
          kind: "execution",
          status: "historical",
          sourcePath: ".legion-cli/workflow/execution.yaml",
          recordedAt: null,
          recordedBy: null,
          summary: "Prior execution claims",
          requiresNativeRevalidation: true,
          executionEvidence: archivedEvidence,
        },
      ],
    });
    state.productIntentExportBundle = {
      schemaVersion: 6,
      checksum: "sha256:passive-execution",
      intent: {
        sourceProjectId: PROJECT_ID,
        cliAdoptionHistory: {
          schemaVersion: "legioncode-cli-adoption-history/v1",
          historicalOnly: true,
          observationBoundary: "exportSnapshot",
          restoredAuthority: "none",
          omitted: [],
          unavailableRecordCount: 1,
          omittedRecordCount: 0,
          digest: "sha256:passive-history",
          records: [
            {
              sourceProjectId: "original-source-project",
              cardId: "original-source-card",
              kind: "sourceProvenance",
              recordId: "original-source",
              payloadByteLength: archivedPayload.length,
              payloadDigest: "sha256:payload",
              identityDigest: "sha256:identity",
              payloadJson: archivedPayload,
            },
            {
              sourceProjectId: "original-source-project",
              cardId: "missing-card",
              kind: "sourceProvenance",
              recordId: "missing-source",
              payloadByteLength: 900000,
              identityDigest: "sha256:missing",
              unavailableReason: "recordPayloadTooLarge",
            },
          ],
        },
      },
    };
    await screen.getByRole("button", { name: "Inspect archived CLI execution" }).click();
    await expect
      .element(
        screen.getByText(
          "original-source-project · original-source-card · original-execution-receipt",
          { exact: true },
        ),
      )
      .toBeVisible();
    await screen.getByText("Historical integration execution", { exact: true }).click();
    await expect
      .element(screen.getByText("No command details were captured.", { exact: true }))
      .toBeVisible();
    await expect
      .element(screen.getByText("Archived execution records unavailable: 1", { exact: true }))
      .toBeVisible();
    await screen.getByRole("button", { name: "Hide archived CLI execution" }).click();
    await expect
      .element(screen.getByText("Historical integration execution", { exact: true }))
      .not.toBeInTheDocument();
    await expect
      .element(screen.getByText("1 unavailable and 2 omitted records.", { exact: true }))
      .toBeVisible();
    await screen.getByText("Archived acceptance identities (2)", { exact: true }).click();
    await expect
      .element(
        screen.getByText(
          "Archived records are for reference. Current work requires local approval.",
          { exact: true },
        ),
      )
      .toBeVisible();
    await expect
      .element(screen.getByText("Source records omitted: 7", { exact: true }))
      .toBeVisible();
    await expect
      .element(screen.getByText("sha256:archived-procedure", { exact: true }))
      .toBeVisible();
    await expect.element(screen.getByText("archived-manual-method", { exact: true })).toBeVisible();
    await expect
      .element(screen.getByText("sha256:selection-fingerprint", { exact: true }))
      .toBeVisible();
    await screen.getByText("Archived decision provenance (1)", { exact: true }).click();
    await expect.element(screen.getByText("Accepted in source", { exact: true })).toBeVisible();
    await expect
      .element(screen.getByText("sha256:old-decision-selection", { exact: true }))
      .toBeVisible();
    await expect
      .element(screen.getByRole("button", { name: "Open decision" }))
      .not.toBeInTheDocument();
  });
});
