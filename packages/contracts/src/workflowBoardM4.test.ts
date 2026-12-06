import * as Exit from "effect/Exit";
import * as Schema from "effect/Schema";
import { describe, expect, it } from "vite-plus/test";

import { AuthOrchestrationOperateScope, AuthOrchestrationReadScope } from "./auth.ts";
import { CLIENT_GUARDED_RPC_SCOPES, clientRpcRequiredScopes } from "./clientRpcPermissions.ts";
import { WS_METHODS, WsRpcGroup } from "./rpc.ts";
import {
  WorkflowBoardApplyCliImportInput,
  WorkflowBoardApplyCliImportResult,
  WorkflowBoardCliImportReconciliation,
  WorkflowBoardPreviewCliImportInput,
  WorkflowBoardPreviewCliImportResult,
  WorkflowBoardStartStageInput,
  WorkflowCardDetail,
} from "./workflowBoard.ts";
import { WorkflowBoardShipBlockerKind } from "./workflowBoardM3.ts";
import {
  WorkflowBoardCliImportHistoricalReceipt,
  WorkflowBoardCliAcceptanceReceiptPreview,
  WorkflowBoardCliStrategyPreview,
  WorkflowBoardCliAcceptancePlanProposal,
  WorkflowBoardCliImportLockEntry,
  WorkflowBoardCliImportMissingLogNote,
  WorkflowBoardCliImportProvenance,
  WorkflowBoardCliImportSpecManifestEntry,
  WorkflowBoardCliImportTaskPreview,
  WorkflowBoardCliImportUnsupportedPolicy,
  WorkflowBoardCliMixedCatalogDraft,
} from "./workflowBoardM4.ts";

const decodeReconciliation = Schema.decodeSync(WorkflowBoardCliImportReconciliation);
const decodePreviewInput = Schema.decodeUnknownExit(WorkflowBoardPreviewCliImportInput);
const decodeApplyInput = Schema.decodeUnknownExit(WorkflowBoardApplyCliImportInput);
const decodePreviewResult = Schema.decodeUnknownExit(WorkflowBoardPreviewCliImportResult);
const decodeApplyResult = Schema.decodeUnknownExit(WorkflowBoardApplyCliImportResult);
const decodeStartStageInput = Schema.decodeUnknownExit(WorkflowBoardStartStageInput);
const decodeCardDetail = Schema.decodeUnknownExit(WorkflowCardDetail);
const decodeBlockerKind = Schema.decodeUnknownExit(WorkflowBoardShipBlockerKind);
const decodeLockEntry = Schema.decodeUnknownExit(WorkflowBoardCliImportLockEntry);
const decodeUnsupportedPolicy = Schema.decodeUnknownExit(WorkflowBoardCliImportUnsupportedPolicy);
const decodeHistoricalReceipt = Schema.decodeUnknownExit(WorkflowBoardCliImportHistoricalReceipt);
const decodeMissingLogNote = Schema.decodeUnknownExit(WorkflowBoardCliImportMissingLogNote);
const decodeTaskPreview = Schema.decodeUnknownExit(WorkflowBoardCliImportTaskPreview);
const decodeProvenance = Schema.decodeUnknownExit(WorkflowBoardCliImportProvenance);
const strategyPreviewCodec = Schema.toCodecJson(WorkflowBoardCliStrategyPreview);
const acceptanceReceiptCodec = Schema.toCodecJson(WorkflowBoardCliAcceptanceReceiptPreview);
const isAcceptanceReceiptPreview = Schema.is(WorkflowBoardCliAcceptanceReceiptPreview);
const decodeSpecManifestEntry = Schema.decodeUnknownSync(WorkflowBoardCliImportSpecManifestEntry);

it("accepts an ordered native validator alternative without local Check facts", () => {
  const decode = Schema.decodeUnknownExit(WorkflowBoardCliMixedCatalogDraft);
  const assurance = {
    id: "price-method",
    kind: "assurance",
    expectedObservation: { kind: "observation", text: "The product has a positive price." },
    sourceDigest: "sha256:assurance-source",
    requiredLocalFields: [],
  };
  const check = {
    id: "check",
    kind: "taskCheck",
    taskId: "task",
    sourceCommand: "git diff --exit-code",
    argv: ["git", "diff", "--exit-code"],
    expectedObservation: { kind: "checkObservation", text: "Input identity is preserved." },
    sourceDigest: "sha256:check-source",
    requiredLocalFields: ["procedure", "phase", "boundary", "fixtures", "route"],
  };
  const draft = (methods: readonly unknown[]) => ({
    sourceDigest: "sha256:source",
    manifestDigest: "sha256:manifest",
    historicalDigest: "sha256:history",
    criteria: [
      {
        criterionId: "AC-01",
        taskIds: ["task"],
        notApplicableWhen: null,
        methodSelection: "explicit_method",
        sourceKey: "acceptanceMappings/0",
        sourceDigest: "sha256:mapping",
        methods,
      },
    ],
  });
  expect(Exit.isSuccess(decode(draft([check, assurance])))).toBe(true);
  expect(Exit.isSuccess(decode(draft([assurance, check])))).toBe(true);
  for (const invalid of [
    { ...assurance, taskId: "task" },
    { ...assurance, sourceCommand: "git diff --exit-code" },
    { ...assurance, requiredLocalFields: ["procedure"] },
    { ...assurance, expectedObservation: check.expectedObservation },
  ]) {
    expect(Exit.isFailure(decode(draft([check, invalid])))).toBe(true);
  }
});

const sampleProvenance = {
  sourceSystem: "legion-cli" as const,
  sourceCliDir: ".legion-cli",
  sourceSpecId: "spec-t3-code",
  owner: "legioncode" as const,
  importedAt: "2026-11-26T00:00:00Z",
  lastSyncedAt: "2026-11-26T00:00:00Z",
  sourceDigest: "sha256:cli-source-1",
  decisionIds: ["D-001", "D-002"],
  assumptionIds: ["ASM-0001"],
  acceptanceCriterionIds: ["AC-P0-01"],
  historicalReceipts: [
    {
      id: "hist-apr-spec-card-1",
      kind: "spec_approval" as const,
      status: "historical" as const,
      sourcePath: ".legion-cli/workflow/spec-approval.yaml",
      recordedAt: "2026-10-22T01:00:17.476Z",
      recordedBy: "user",
      summary: "Historical spec approval from .legion-cli",
      requiresNativeRevalidation: true,
    },
  ],
  unsupportedPolicies: [
    {
      key: "sandbox.requireHardened",
      category: "sandbox",
      summary: "Hardened sandbox policy requires acknowledgement before Execute",
      configuredValue: "true",
      status: "unsupported" as const,
      blocksExecution: true,
      sourcePath: ".legion-cli/config.yaml",
    },
  ],
  acknowledgedPolicies: [],
  missingLogNotes: [
    {
      taskId: "TSK-0002",
      checkId: "chk-tsk-0002",
      relativePath: ".legion-cli/cache/runs/execute-mviwmzlq-24861406/verify-1.log",
      command: "node --test packages/provider-mimo/qualification/cli.test.mjs",
      note: "Gitignored cache log is absent on disk",
    },
  ],
  preservedArtifactPaths: [".legion-cli/specs/spec-t3-code/SPEC.md"],
  assurancePolicySummary: null,
};

const sampleCardDetailWire = {
  cardId: "cli-spec-t3-code",
  projectId: "proj-1",
  title: "T3 Code",
  stage: "execute" as const,
  status: "blocked" as const,
  revision: 1,
  currentTask: "TSK-0002",
  blockerSummary: "TSK-0002 is blocked",
  nextAction: "acknowledge_policies",
  specApprovedRevision: 1,
  specApprovalStatus: "historical" as const,
  activeThreadId: null,
  createdAt: "2026-11-26T00:00:00Z",
  updatedAt: "2026-11-26T00:00:00Z",
  planApprovedRevision: 1,
  planApprovalStatus: "historical" as const,
  workspaceStrategy: { type: "root" as const },
  modelSelection: null,
  runtimeMode: null,
  interactionMode: null,
  spec: {
    title: "T3 Code",
    brief: "Imported brief",
    sourceType: "codebase" as const,
    assistanceMode: "balanced" as const,
    acceptanceCriteria: [{ id: "AC-P0-01", text: "Provide reusable setup" }],
    constraints: ["Preserve existing providers"],
    sourceRefs: ["README.md"],
    wireframesIndex: null,
    specDigest: "sha256:spec-1",
    updatedAt: "2026-11-26T00:00:00Z",
  },
  specApproval: null,
  stageRuns: [],
  revisions: [],
  artifactKeys: ["card.json", "spec.md", "import-provenance.json"],
  cliImport: sampleProvenance,
};

it("round-trips passive selected-method receipts without claiming a recorded boundary", () => {
  const sourceDocument = {
    schemaVersion: "legion-cli-acceptance-receipt/v1",
    specId: "spec-1",
    planFingerprint: "a".repeat(64),
    approvalId: "approval-1",
    productFingerprint: "b".repeat(64),
    recordedAt: "2026-11-28T00:00:00Z",
    recordedBy: "original-reviewer",
    entries: [
      {
        id: "AC-1",
        status: "not_applicable",
        methodId: "external-report",
        note: "Partner unavailable",
        evidenceRef: "external:partner-report",
      },
    ],
  };
  const { entries: _entries, ...receipt } = sourceDocument;
  const wire = {
    sourcePath: ".legion-cli/workflow/acceptance.yaml",
    sourceDigest: "sha256:receipt",
    status: "historical",
    receipt,
    entries: [
      {
        criterionId: "AC-1",
        sourceStatus: "not_applicable",
        methodId: "external-report",
        note: "Partner unavailable",
        evidenceRef: "external:partner-report",
        notApplicableWhen: "Partner unavailable",
        selectedMethod: {
          id: "external-report",
          kind: "external",
          procedure: "Inspect partner report",
          expectedObservation: "Partner confirms output",
        },
        boundary: "unrecorded",
      },
    ],
    truncated: false,
    diagnostics: [],
    sourceDocument,
  };
  expect(
    Schema.encodeSync(acceptanceReceiptCodec)(Schema.decodeSync(acceptanceReceiptCodec)(wire)),
  ).toEqual(wire);
  expect(
    isAcceptanceReceiptPreview({ ...wire, entries: [{ ...wire.entries[0], boundary: "real" }] }),
  ).toBe(false);
  expect(isAcceptanceReceiptPreview({ ...wire, status: "current" })).toBe(false);
});

it("preserves source strategy references and absent choices without current readiness", () => {
  const wire = {
    strategy: {
      kind: "risk-first",
      outcomes: [
        {
          id: "outcome-restart",
          statement: "Retain records",
          acceptanceIds: ["AC-01"],
          taskIds: ["probe", "dependent"],
        },
      ],
      risk: {
        uncertainty: "Restart behavior",
        probeTaskId: "probe",
        dependentTaskIds: ["dependent"],
      },
    },
    diagnostics: ["[missing_rationale] Original rationale absent"],
    prerequisites: [],
    prerequisitesTruncated: false,
  };
  expect(
    Schema.encodeSync(strategyPreviewCodec)(Schema.decodeSync(strategyPreviewCodec)(wire)),
  ).toEqual(wire);
  const proposed = {
    ...wire,
    nativePlanStrategyProposal: {
      strategy: "outcomes",
      strategyRationale: "Keep results distinct",
      strategyMetadata: {
        outcomes: [
          {
            id: "stored",
            statement: "Records survive restart",
            criterionIds: ["AC-01"],
            taskIds: ["probe"],
          },
          {
            id: "read",
            statement: "Records can be read",
            criterionIds: ["AC-02"],
            taskIds: ["dependent"],
          },
        ],
      },
      authorityBoundary: "proposalOnly",
    },
  };
  const decoded = Schema.decodeSync(strategyPreviewCodec)(proposed);
  expect(decoded.nativePlanStrategyProposal?.granularity).toBeUndefined();
  expect(decoded.nativePlanStrategyProposal?.strategyMetadata.outcomes?.[1]?.statement).toBe(
    "Records can be read",
  );
  expect(Schema.encodeSync(strategyPreviewCodec)(decoded)).toEqual(proposed);
  const migration = {
    ...wire,
    strategy: {
      kind: "expand-contract",
      rationale: "Preserve compatibility",
      outcomes: wire.strategy.outcomes,
      migration: {
        compatibility: "Keep old API",
        transition: "Observe consumer upgrade",
        retirementTaskIds: ["dependent"],
        prerequisites: [{ path: "transition.md", digest: "a".repeat(64) }],
      },
    },
    prerequisites: [
      {
        path: "transition.md",
        expectedDigest: "a".repeat(64),
        observedDigest: "b".repeat(64),
        status: "mismatch",
      },
    ],
  };
  expect(
    Schema.encodeSync(strategyPreviewCodec)(Schema.decodeSync(strategyPreviewCodec)(migration)),
  ).toEqual(migration);
});

it("preserves exact CLI resync scope and native ownership without source promotion", () => {
  const input = {
    cardId: "cli-source-one",
    importedSourceDigest: "sha256:imported",
    currentSourceDigest: "sha256:changed",
    lastImportedRevision: 3,
    cardRevision: 4,
    nativeOwned: true,
    sourceChanged: true,
  };
  expect(decodeReconciliation(input)).toEqual(input);
  const withFileComparison = {
    ...input,
    sourceFileComparison: {
      complete: false,
      omittedChangeCount: 2,
      changes: [
        { path: ".legion-cli/prd.md", importedDigest: null, currentDigest: "sha256:added" },
        { path: ".legion-cli/plan.md", importedDigest: "sha256:removed", currentDigest: null },
      ],
    },
  };
  expect(decodeReconciliation(withFileComparison)).toEqual(withFileComparison);
});

describe("workflowBoard M4 CLI import contracts & permissions", () => {
  it("registers product target reads and commands with their guarded scopes", () => {
    expect(WS_METHODS.workflowBoardGetProductTarget).toBe("workflowBoard.getProductTarget");
    expect(WS_METHODS.workflowBoardExportProductIntent).toBe("workflowBoard.exportProductIntent");
    expect(WS_METHODS.workflowBoardApplyProductCommand).toBe("workflowBoard.applyProductCommand");
    expect(WsRpcGroup.requests.has(WS_METHODS.workflowBoardGetProductTarget)).toBe(true);
    expect(WsRpcGroup.requests.has(WS_METHODS.workflowBoardExportProductIntent)).toBe(true);
    expect(WsRpcGroup.requests.has(WS_METHODS.workflowBoardApplyProductCommand)).toBe(true);
    expect(CLIENT_GUARDED_RPC_SCOPES[WS_METHODS.workflowBoardGetProductTarget]).toBe(
      AuthOrchestrationReadScope,
    );
    expect(CLIENT_GUARDED_RPC_SCOPES[WS_METHODS.workflowBoardExportProductIntent]).toBe(
      AuthOrchestrationReadScope,
    );
    expect(CLIENT_GUARDED_RPC_SCOPES[WS_METHODS.workflowBoardApplyProductCommand]).toBe(
      AuthOrchestrationOperateScope,
    );
  });

  it("registers previewCliImport and applyCliImport in WS_METHODS, WsRpcGroup, and CLIENT_GUARDED_RPC_SCOPES", () => {
    expect(WS_METHODS.workflowBoardPreviewCliImport).toBe("workflowBoard.previewCliImport");
    expect(WS_METHODS.workflowBoardApplyCliImport).toBe("workflowBoard.applyCliImport");

    expect(WsRpcGroup.requests.has(WS_METHODS.workflowBoardPreviewCliImport)).toBe(true);
    expect(WsRpcGroup.requests.has(WS_METHODS.workflowBoardApplyCliImport)).toBe(true);

    expect(CLIENT_GUARDED_RPC_SCOPES[WS_METHODS.workflowBoardPreviewCliImport]).toBe(
      AuthOrchestrationOperateScope,
    );
    expect(CLIENT_GUARDED_RPC_SCOPES[WS_METHODS.workflowBoardApplyCliImport]).toBe(
      AuthOrchestrationOperateScope,
    );
    expect(clientRpcRequiredScopes(WS_METHODS.workflowBoardPreviewCliImport, {})).toEqual([
      AuthOrchestrationOperateScope,
    ]);
    expect(clientRpcRequiredScopes(WS_METHODS.workflowBoardApplyCliImport, {})).toEqual([
      AuthOrchestrationOperateScope,
    ]);
  });

  it("enforces path safety and non-nullable optional semantics on M4 RPC inputs", () => {
    expect(Exit.isSuccess(decodePreviewInput({ projectId: "proj-1" }))).toBe(true);
    expect(Exit.isSuccess(decodePreviewInput({ projectId: "proj-1", cliDir: ".legion-cli" }))).toBe(
      true,
    );
    expect(
      Exit.isFailure(decodePreviewInput({ projectId: "proj-1", cliDir: "../.legion-cli" })),
    ).toBe(true);
    expect(Exit.isFailure(decodePreviewInput({ projectId: "proj-1", cliDir: ".git" }))).toBe(true);
    expect(Exit.isFailure(decodePreviewInput({ projectId: "proj-1", cliDir: null }))).toBe(true);

    expect(
      Exit.isSuccess(
        decodeApplyInput({
          projectId: "proj-1",
          acknowledgeUnsupportedPolicies: true,
          acknowledgedPolicies: ["sandbox.requireHardened", "qa.passScore"],
        }),
      ),
    ).toBe(true);
    expect(
      Exit.isFailure(decodeApplyInput({ projectId: "proj-1", acknowledgedPolicies: null })),
    ).toBe(true);
    expect(
      Exit.isFailure(
        decodeApplyInput({ projectId: "proj-1", acknowledgeUnsupportedPolicies: null }),
      ),
    ).toBe(true);

    expect(
      Exit.isSuccess(
        decodeStartStageInput({
          cardId: "cli-spec-t3-code",
          expectedRevision: 1,
          stage: "execute",
          acknowledgeUnsupportedPolicies: true,
          acknowledgedPolicies: ["sandbox.requireHardened"],
        }),
      ),
    ).toBe(true);
    expect(
      Exit.isFailure(
        decodeStartStageInput({
          cardId: "cli-spec-t3-code",
          expectedRevision: 1,
          stage: "execute",
          acknowledgeUnsupportedPolicies: null,
        }),
      ),
    ).toBe(true);
  });

  it("decodes M4 preview/apply results, policy_unacknowledged blocker, and CardDetail.cliImport", () => {
    const knowledgePath = "knowledge/constraints.md";
    const knowledgeDigest = "a".repeat(64);
    const preparationEntry = {
      specId: "spec-one",
      specPath: ".legion-cli/specs/spec-one/SPEC.md",
      preparationPath: ".legion-cli/workflow/spec-one/preparation.yaml",
      preparationDigest: "sha256:source",
      preparationPolicyVersion: 2,
      preparationReview: {
        comparisonPreview: {
          comparisons: [
            {
              id: "CMP-store",
              decisionId: "D-store",
              stageId: "architecture",
              alternatives: [
                {
                  id: "local",
                  name: "Local",
                  behavior: "Store on device",
                  usageExample: "Read offline",
                  constraints: [],
                  failureImplications: ["Disk loss"],
                  testingApproach: "Recovery check",
                  tradeoffs: ["Local ownership"],
                },
                {
                  id: "remote",
                  name: "Remote",
                  behavior: "Store on service",
                  constraints: ["Account access"],
                  failureImplications: ["Network outage"],
                  testingApproach: "Service roundtrip",
                  tradeoffs: ["Cross-device access"],
                },
              ],
              recommendation: "Prefer local for offline use",
              selectedOptionId: "local",
              rationale: "Offline is required",
              revisionCount: 1,
            },
          ],
          history: [
            {
              sourcePath: ".legion-cli/workflow/spec-one/comparison-history/earlier.yaml",
              sourceDigest: "sha256:original-history",
              sourceDocument: { id: "CMP-store", recommendation: "Initial advice" },
            },
          ],
          diagnostics: ["[history_structure] Inspect the original earlier revision"],
          historyTruncated: false,
          authorityBoundary: "historical_source",
        },
        testingMethodPreview: {
          methods: [
            {
              taskId: "TSK-0001",
              method: "regression-first",
              behavior: "Records survive restart",
              testInterface: "Existing restart integration test",
              limitations: ["No external service exercised"],
            },
          ],
          diagnostics: ["[unknown_task] testingMethods[1] names an absent task"],
          evidenceBoundary: "declared_methodology",
        },
        nativeCheckTranslations: [
          {
            criterionId: "AC-1",
            methodId: "verify-core",
            kind: "task_check",
            sourceCommand: 'cargo test "core checks"',
            expectedObservation: "Core checks report no failures",
            taskIds: ["TSK-0001"],
            taskId: "TSK-0001",
            notApplicableWhen: "Core feature is excluded from the accepted scope",
            plannedCheck: {
              id: "verify-core",
              criterionId: "AC-1",
              argv: ["cargo", "test", "core checks"],
            },
            limitations: ["Proposed arguments only"],
          },
        ],
        nativeAcceptancePlanProposals: [
          {
            criterionId: "AC-1",
            methods: [
              {
                id: "verify-core",
                kind: "taskCheck",
                taskIds: ["TSK-0001"],
                taskId: "TSK-0001",
                sourceCommand: 'cargo test "core checks"',
                plannedCheck: {
                  id: "verify-core",
                  criterionId: "AC-1",
                  argv: ["cargo", "test", "core checks"],
                },
                expectedObservation: {
                  kind: "checkObservation",
                  text: "Core checks report no failures",
                },
              },
            ],
            notApplicableWhen: "Core feature is excluded from the accepted scope",
            authorityBoundary: "proposalOnly",
            requiresNativeProcedureConfirmation: true,
            requiresRouteConfirmation: true,
          },
        ],
        nativeAcceptancePlanProposalsTruncated: false,
        nativePreparationProposal: {
          source: {
            path: ".legion-cli/workflow/spec-one/preparation.yaml",
            digest: "sha256:exact-preparation",
            schemaVersion: "legion-cli-workflow-preparation/v1",
            assessmentSchemaVersion: "legion-cli-workflow-assessment/v1",
            policyVersion: 2,
            specId: "spec-one",
            inputFingerprint: "original-cli-fingerprint",
            predecessorSpecId: "spec-zero",
          },
          artifactIdentityRule: "sha256(scope,stage,path);initial-native-version-1",
          specPreparationObligations: {
            schemaVersion: "legioncode-preparation/v1",
            stageDecisions: [],
            specArtifacts: [],
            knowledgeSources: [{ path: knowledgePath, digest: `sha256:${knowledgeDigest}` }],
            unresolvedDecisionIds: ["D-001"],
          },
          planPreparationArtifacts: [],
          specReadiness: { gate: "spec", ready: false, stages: [], diagnostics: [] },
          planReadiness: { gate: "plan", ready: false, stages: [], diagnostics: [] },
          knowledgeSources: [{ path: knowledgePath, digest: knowledgeDigest }],
          diagnostics: [
            {
              field: "assessment",
              code: "native_authority_required",
              message: "Confirm current authority",
            },
          ],
          requiresNativeApproval: true,
        },
        nativeManualExternalProcedureProposals: [
          {
            criterionId: "AC-1",
            methodId: "inspect-core",
            kind: "manual",
            procedure: "Inspect the accepted result.",
            expectedObservation: "The accepted result is visible.",
            sourcePath: ".legion-cli/workflow/spec-one/preparation.yaml",
            sourceDigest: "sha256:source",
            taskIds: ["TSK-0001"],
            authorityBoundary: "proposalOnly",
            requiresNativePhaseConfirmation: true,
            requiresNativeRouteConfirmation: true,
            requiresNativeApproval: true,
          },
        ],
        nativeCheckTranslationDiagnostics: ["AC-2 has multiple approved methods"],
        schemaVersion: "legion-cli-workflow-preparation/v1",
        assessment: {
          schemaVersion: "legion-cli-workflow-assessment/v1",
          policyVersion: 2,
          specId: "spec-one",
          inputFingerprint: "original-cli-fingerprint",
          predecessorSpecId: "spec-zero",
          stageDecisions: [
            {
              stage: "architecture",
              decision: "required",
              rationale: "Preserve consumers",
              evidenceRefs: ["assumption:offline consumers"],
            },
          ],
          unresolvedDecisions: ["D-001"],
        },
        specArtifacts: [],
        planArtifacts: [
          {
            stage: "architecture",
            path: ".legion-cli/plans/spec-one/architecture.md",
            digest: "original-artifact-digest",
            inputs: [{ path: "intent.md", digest: "original-input-digest" }],
            fields: { decision: "Use SQLite" },
          },
        ],
        sourceDocument: {
          strategy: {
            kind: "expand-contract",
            migration: { prerequisites: [{ path: "intent.md", digest: "original-input-digest" }] },
          },
        },
      },
    };
    expect(decodeSpecManifestEntry(preparationEntry)).toEqual(preparationEntry);
    const precursor = preparationEntry.preparationReview.nativeAcceptancePlanProposals[0]!;
    const isProposal = Schema.is(WorkflowBoardCliAcceptancePlanProposal);
    expect(isProposal({ ...precursor, requiresNativeProcedureConfirmation: false })).toBe(false);
    expect(
      isProposal({
        ...precursor,
        methods: [
          { ...precursor.methods[0], expectedObservation: { kind: "exitCode", exitCode: 0 } },
        ],
      }),
    ).toBe(false);

    expect(Exit.isSuccess(decodeBlockerKind("policy_unacknowledged"))).toBe(true);
    expect(Exit.isSuccess(decodeProvenance(sampleProvenance))).toBe(true);
    const sourceInputManifest = {
      captureVersion: 1,
      sourceDigest: sampleProvenance.sourceDigest,
      fileCount: 2,
      omittedFileCount: 1,
      files: [{ path: sampleProvenance.preservedArtifactPaths[0], digest: "sha256:file" }],
    };
    expect(decodeProvenance({ ...sampleProvenance, sourceInputManifest })).toMatchObject({
      value: { sourceInputManifest },
    });
    expect(Exit.isSuccess(decodeCardDetail(sampleCardDetailWire))).toBe(true);
    expect(
      Exit.isSuccess(
        decodeLockEntry({
          kind: "engine_lock",
          relativePath: ".legion-cli/index/engine.lock",
          status: "active",
          pid: 1234,
          runId: null,
          startedAt: "2026-11-26T00:00:00Z",
          message: "Active CLI lock held",
        }),
      ),
    ).toBe(true);
    expect(Exit.isSuccess(decodeUnsupportedPolicy(sampleProvenance.unsupportedPolicies[0]))).toBe(
      true,
    );
    expect(Exit.isSuccess(decodeHistoricalReceipt(sampleProvenance.historicalReceipts[0]))).toBe(
      true,
    );
    const executionEvidence = {
      source: { path: ".legion-cli/workflow/spec-t3-code/evidence.json", digest: "sha256:source" },
      schemaVersion: "legion-cli-workflow-evidence/v1",
      specId: "spec-t3-code",
      approvalId: null,
      planFingerprint: "sha256:plan",
      productFingerprint: null,
      environmentFingerprint: null,
      documentStatus: "complete",
      updatedAt: "2026-11-26T00:00:00Z",
      executedAt: null,
      completedTaskIds: ["TSK-0002"],
      commands: [
        {
          index: 0,
          sourceValueDigest: "sha256:command",
          command: "pnpm test",
          ok: null,
          started: true,
          status: null,
          timedOut: null,
          error: null,
          trustTier: null,
          trustTierNote: null,
          log: {
            path: "logs/result.log",
            presence: "missing",
            contentCaptured: false,
            diagnostic: null,
          },
          diagnostics: [],
        },
      ],
      omittedCommandCount: 0,
      omittedCommandsDigest: null,
      diagnostics: [],
    };
    const execution = {
      ...sampleProvenance.historicalReceipts[0],
      kind: "execution",
      sourcePath: executionEvidence.source.path,
      executionEvidence,
    };
    expect(decodeHistoricalReceipt(execution)).toMatchObject({ value: { executionEvidence } });
    const [command] = executionEvidence.commands;
    expect(
      Exit.isFailure(
        decodeHistoricalReceipt({
          ...execution,
          executionEvidence: {
            ...executionEvidence,
            commands: [{ ...command, log: { ...command?.log, contentCaptured: true } }],
          },
        }),
      ),
    ).toBe(true);
    expect(
      Exit.isFailure(
        decodeHistoricalReceipt({
          ...execution,
          executionEvidence: {
            ...executionEvidence,
            commands: [{ ...command, status: Number.MAX_SAFE_INTEGER + 1 }],
          },
        }),
      ),
    ).toBe(true);
    expect(Exit.isSuccess(decodeMissingLogNote(sampleProvenance.missingLogNotes[0]))).toBe(true);
    expect(
      Exit.isSuccess(
        decodeTaskPreview({
          id: "TSK-0002",
          taskId: "TSK-0002",
          title: "Qualify MiMo",
          status: "blocked",
          blockerSummary: "Missing verify-1.log",
          verificationCommands: [
            ["node", "--test", "packages/provider-mimo/qualification/cli.test.mjs"],
          ],
          missingLogNotes: sampleProvenance.missingLogNotes,
        }),
      ),
    ).toBe(true);

    expect(
      Exit.isSuccess(
        decodePreviewResult({
          projectId: "proj-1",
          sourcePath: ".legion-cli",
          sourceDigest: sampleProvenance.sourceDigest,
          sourceInputManifest,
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
          decisionIds: ["D-001"],
          assumptionIds: ["ASM-0001"],
          acceptanceCriterionIds: ["AC-P0-01"],
          historicalReceipts: sampleProvenance.historicalReceipts,
          unsupportedPolicies: sampleProvenance.unsupportedPolicies,
          missingLogNotes: sampleProvenance.missingLogNotes,
          warnings: [],
        }),
      ),
    ).toBe(true);

    expect(
      Exit.isSuccess(
        decodeApplyResult({
          cardId: "cli-spec-t3-code",
          projectId: "proj-1",
          revision: 1,
          created: true,
          sourceSpecId: "spec-t3-code",
          tasks: [],
          historicalReceipts: sampleProvenance.historicalReceipts,
          unsupportedPolicies: sampleProvenance.unsupportedPolicies,
          missingLogNotes: sampleProvenance.missingLogNotes,
          card: sampleCardDetailWire,
        }),
      ),
    ).toBe(true);
  });
});
