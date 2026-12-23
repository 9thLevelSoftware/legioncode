import { WorkflowBoardRecordDecisionFollowupInput } from "./workflowBoard.ts";
import { WorkflowDecisionFollowupContent } from "./workflowBoardDecisionFollowup.ts";
import {
  WorkflowBoardDecisionInvestigationProbeResult,
  WorkflowBoardDecisionInvestigationProbeState,
} from "./workflowBoardDecisionInvestigationProbe.ts";
import {
  WorkflowBoardDecisionRevisionHistory,
  WorkflowBoardDecisionRevisionReceipt,
  WorkflowBoardDecisionRevisionSubject,
} from "./workflowBoardDecisionRevision.ts";
import {
  WorkflowDecisionDelegationAction,
  WorkflowDecisionDelegations,
} from "./workflowBoardDecisions.ts";
import { WorkflowBoardEffectiveAssurance } from "./workflowBoardAssurance.ts";
import {
  ProductReleaseAccessSetup,
  ProductReleaseCommandInput,
  ProductReleaseSnapshot,
} from "./workflowBoardRelease.ts";
import { WorkflowBoardAcceptanceProcedure } from "./workflowBoardAcceptance.ts";
import { WorkflowBoardAcEvidenceMapping } from "./workflowBoardPlanning.ts";
import * as Exit from "effect/Exit";
import * as Schema from "effect/Schema";
import { describe, expect, it } from "vite-plus/test";

import {
  AuthFilesystemReadScope,
  AuthOrchestrationOperateScope,
  AuthOrchestrationReadScope,
} from "./auth.ts";
import { CLIENT_GUARDED_RPC_SCOPES, clientRpcRequiredScopes } from "./clientRpcPermissions.ts";
import { WS_METHODS, WsRpcGroup } from "./rpc.ts";
import {
  WorkflowBoardApprovalReceipt,
  WorkflowBoardApproveDeliveryInput,
  WorkflowBoardApproveDeliveryResult,
  WorkflowBoardApproveSpecInput,
  WorkflowBoardCardSummary,
  WorkflowBoardCreateCardInput,
  WorkflowBoardGetArtifactInput,
  WorkflowBoardGetCardDiffInput,
  WorkflowBoardGetCardDiffResult,
  WorkflowBoardGetCardInput,
  WorkflowBoardPauseCardInput,
  WorkflowBoardProposeAmendmentInput,
  WorkflowBoardRecordManualAcceptanceInput,
  WorkflowBoardResolveFindingInput,
  WorkflowBoardResumeCardInput,
  WorkflowBoardRetryStepInput,
  WorkflowBoardStartStageInput,
  WorkflowBoardStartStageResult,
  WorkflowBoardUpdateSpecInput,
  WorkflowCardDetail,
} from "./workflowBoard.ts";
import {
  WorkflowBoardAcEvidenceStatus,
  WorkflowBoardCheckStatus,
  WorkflowBoardDeliveryStatus,
  WorkflowBoardFileContractResolution,
  WorkflowBoardFileContractStatus,
  WorkflowBoardFindingDisposition,
  WorkflowBoardManualAcceptanceVerdict,
  WorkflowBoardPlanAmendmentRecord,
  WorkflowBoardPlannedCheckReceipt,
  WorkflowBoardRecoveryEntry,
  WorkflowBoardReviewFinding,
  WorkflowBoardReviewReport,
  WorkflowBoardReviewSeverity,
  WorkflowBoardReviewStatus,
  WorkflowBoardReviewVerdict,
  WorkflowBoardShipBlockerKind,
  WorkflowBoardStageRunStage,
  WorkflowBoardTaskFileContractReport,
} from "./workflowBoardM3.ts";

const decodeStageRunStage = Schema.decodeUnknownExit(WorkflowBoardStageRunStage);
const decodeDeliveryStatus = Schema.decodeUnknownExit(WorkflowBoardDeliveryStatus);
const decodeFileContractStatus = Schema.decodeUnknownExit(WorkflowBoardFileContractStatus);
const decodeFileContractResolution = Schema.decodeUnknownExit(WorkflowBoardFileContractResolution);
const decodeCheckStatus = Schema.decodeUnknownExit(WorkflowBoardCheckStatus);
const decodeReviewSeverity = Schema.decodeUnknownExit(WorkflowBoardReviewSeverity);
const decodeReviewStatus = Schema.decodeUnknownExit(WorkflowBoardReviewStatus);
const decodeReviewVerdict = Schema.decodeUnknownExit(WorkflowBoardReviewVerdict);
const decodeFindingDisposition = Schema.decodeUnknownExit(WorkflowBoardFindingDisposition);
const decodeAcStatus = Schema.decodeUnknownExit(WorkflowBoardAcEvidenceStatus);
const decodeManualVerdict = Schema.decodeUnknownExit(WorkflowBoardManualAcceptanceVerdict);
const decodeBlockerKind = Schema.decodeUnknownExit(WorkflowBoardShipBlockerKind);

const decodeStartStage = Schema.decodeUnknownExit(WorkflowBoardStartStageInput);
const decodePauseCard = Schema.decodeUnknownExit(WorkflowBoardPauseCardInput);
const decodeResumeCard = Schema.decodeUnknownExit(WorkflowBoardResumeCardInput);
const decodeRetryStep = Schema.decodeUnknownExit(WorkflowBoardRetryStepInput);
const decodeProposeAmendment = Schema.decodeUnknownExit(WorkflowBoardProposeAmendmentInput);
const decodeResolveFinding = Schema.decodeUnknownExit(WorkflowBoardResolveFindingInput);
const decodeManualAcceptance = Schema.decodeUnknownExit(WorkflowBoardRecordManualAcceptanceInput);
const decodeApproveDelivery = Schema.decodeUnknownExit(WorkflowBoardApproveDeliveryInput);
const decodeGetCardDiff = Schema.decodeUnknownExit(WorkflowBoardGetCardDiffInput);

const delegationActionCodec = Schema.toCodecJson(WorkflowDecisionDelegationAction);
const delegationsCodec = Schema.toCodecJson(WorkflowDecisionDelegations);
const followupCommandCodec = Schema.toCodecJson(WorkflowBoardRecordDecisionFollowupInput);
const isFollowupContent = Schema.is(WorkflowDecisionFollowupContent);
const isFollowupCommand = Schema.is(WorkflowBoardRecordDecisionFollowupInput);
const isDecisionRevisionSubject = Schema.is(WorkflowBoardDecisionRevisionSubject);
const isDecisionRevisionReceipt = Schema.is(WorkflowBoardDecisionRevisionReceipt);
const isDecisionRevisionHistory = Schema.is(WorkflowBoardDecisionRevisionHistory);
const isEffectiveAssurance = Schema.is(WorkflowBoardEffectiveAssurance);
const isAccessSetup = Schema.is(ProductReleaseAccessSetup);
const releaseCommandCodec = Schema.toCodecJson(ProductReleaseCommandInput);
const isProductReleaseSnapshot = Schema.is(ProductReleaseSnapshot);
const releaseSnapshotCodec = Schema.toCodecJson(ProductReleaseSnapshot);
const cardDetailCodec = Schema.toCodecJson(WorkflowCardDetail);
const startStageResultCodec = Schema.toCodecJson(WorkflowBoardStartStageResult);
const getCardDiffResultCodec = Schema.toCodecJson(WorkflowBoardGetCardDiffResult);
const approveDeliveryResultCodec = Schema.toCodecJson(WorkflowBoardApproveDeliveryResult);

const m3DetailWire = {
  cardId: "card-m3",
  projectId: "proj-1",
  title: "M3 Execute and Ship",
  stage: "ship",
  status: "completed",
  revision: 9,
  currentTask: null,
  blockerSummary: null,
  nextAction: "git_actions",
  specApprovedRevision: 3,
  specApprovalStatus: "valid",
  activeThreadId: "thr-rev-1",
  createdAt: "2026-11-24T00:00:00Z",
  updatedAt: "2026-11-24T03:00:00Z",
  planApprovedRevision: 5,
  planApprovalStatus: "valid",
  incompleteJournalCount: 0,
  hasUnreconciledEdits: false,
  deliveryStatus: "shipped",
  workspaceStrategy: { type: "root" },
  modelSelection: { instanceId: "devReplay", model: "dev-replay" },
  runtimeMode: "auto-accept-edits",
  interactionMode: "default",
  spec: {
    title: "M3 Execute and Ship",
    brief: "Deliver execution and ship gates",
    sourceType: "idea",
    assistanceMode: "balanced",
    acceptanceCriteria: [{ id: "AC-01", text: "Ship requires zero blockers" }],
    constraints: ["No auto-commits"],
    sourceRefs: ["README.md"],
    wireframesIndex: null,
    specDigest: "sha256:spec-m3",
    updatedAt: "2026-11-24T00:30:00Z",
  },
  specApproval: null,
  stageRuns: [
    {
      id: "sr-rev-1",
      stage: "review",
      taskId: null,
      attempt: 1,
      stableLaunchKey: "board:card-m3:review:1",
      status: "completed",
      cardRevision: 8,
      runId: "run-rev-1",
      threadId: "thr-rev-1",
      projectId: "proj-1",
      workspaceStrategy: { type: "root" },
      worktreePath: "/repo/.worktrees/card-m3",
      branch: "feat/card-m3",
      modelSelection: { instanceId: "devReplay", model: "dev-replay" },
      runtimeMode: "auto-accept-edits",
      interactionMode: "default",
      lastError: null,
      createdAt: "2026-11-24T02:00:00Z",
      updatedAt: "2026-11-24T02:30:00Z",
      endedAt: "2026-11-24T02:30:00Z",
    },
  ],
  revisions: [],
  artifactKeys: ["card.json", "spec.md", "plan.md"],
  taskExecutions: [
    {
      taskId: "TSK-0001",
      status: "completed",
      threadId: "thr-tsk-1",
      runId: "run-tsk-1",
      stageRunId: "sr-tsk-1",
      worktreePath: "/repo/.worktrees/card-m3",
      branch: "feat/card-m3",
      attempt: 1,
      startedAt: "2026-11-24T01:00:00Z",
      endedAt: "2026-11-24T01:20:00Z",
      lastError: null,
    },
  ],
  fileContractReports: [
    {
      taskId: "TSK-0001",
      threadId: "thr-tsk-1",
      runId: "run-tsk-1",
      status: "clean",
      changedFiles: ["src/a.ts"],
      allowedFiles: ["src/a.ts"],
      unexpectedFiles: [],
      forbiddenFiles: [],
      preservedInWorktree: true,
      blockingReason: null,
      updatedAt: "2026-11-24T01:20:00Z",
    },
  ],
  checkReceipts: [
    {
      checkId: "chk-1",
      criterionId: "AC-01",
      ownerTaskId: "TSK-0001",
      argv: ["cargo", "test"],
      description: "Run persistence tests",
      status: "passed",
      exitCode: 0,
      logRef: "logs/chk-1.log",
      productSnapshotDigest: "sha256:snap-1",
      executedAt: "2026-11-24T01:30:00Z",
      updatedAt: "2026-11-24T01:30:00Z",
    },
  ],
  reviewReport: {
    reviewId: "rev-run-1",
    stageRunId: "sr-rev-1",
    threadId: "thr-rev-1",
    status: "completed",
    verdict: "pass",
    summary: "Clean review",
    productSnapshotDigest: "sha256:snap-1",
    findings: [],
    createdAt: "2026-11-24T02:00:00Z",
    updatedAt: "2026-11-24T02:30:00Z",
    completedAt: "2026-11-24T02:30:00Z",
  },
  acObservations: [
    {
      criterionId: "AC-01",
      method: "manual",
      status: "not_applicable",
      checkIds: [],
      procedure: "Inspect delivery gate",
      observationNote: "Backend-only change",
      evidenceRef: null,
      evidenceDigest: null,
      productSnapshotDigest: "sha256:snap-1",
      observedBy: "client",
      observedAt: "2026-11-24T02:45:00Z",
      updatedAt: "2026-11-24T02:45:00Z",
    },
  ],
  deliveryReceipt: {
    id: "del-1",
    approvalId: "apr-del-1",
    cardRevision: 9,
    productSnapshotDigest: "sha256:snap-1",
    commitSha: null,
    specDigest: "sha256:spec-m3",
    planDigest: "sha256:plan-m3",
    tasksDigest: "sha256:tasks-m3",
    checksDigest: "sha256:checks-m3",
    reviewId: "rev-run-1",
    acVerdictsSummary: '{"not_applicable":1}',
    approvedBy: "client",
    approvedAt: "2026-11-24T03:00:00Z",
    status: "shipped",
  },
  shipReadiness: {
    status: "shipped",
    ready: true,
    productSnapshotDigest: "sha256:snap-1",
    blockers: [],
    deliveryReceipt: null,
  },
  recoveryState: {
    incompleteJournalCount: 0,
    pendingJournalEntries: [],
    externalEdits: [],
    requiresReconciliation: false,
  },
  amendments: [],
} as const;

describe("workflowBoard M3 contracts and permissions", () => {
  it("validates unified M3 enum literals and StageRunStage extension", () => {
    for (const s of ["spec", "plan", "execute", "review", "ship"]) {
      expect(Exit.isSuccess(decodeStageRunStage(s))).toBe(true);
    }
    expect(Exit.isFailure(decodeStageRunStage("unknown"))).toBe(true);

    for (const s of ["pending", "blocked", "ready", "shipped"]) {
      expect(Exit.isSuccess(decodeDeliveryStatus(s))).toBe(true);
    }
    for (const s of ["clean", "violation_pending", "resolved", "amended", "stale"]) {
      expect(Exit.isSuccess(decodeFileContractStatus(s))).toBe(true);
    }
    for (const s of ["amend_plan", "accept_scope", "manual_reverted", "dismiss"]) {
      expect(Exit.isSuccess(decodeFileContractResolution(s))).toBe(true);
    }
    for (const s of ["pending", "running", "passed", "failed", "stale", "historical"]) {
      expect(Exit.isSuccess(decodeCheckStatus(s))).toBe(true);
    }
    for (const s of ["critical", "major", "minor", "info"]) {
      expect(Exit.isSuccess(decodeReviewSeverity(s))).toBe(true);
    }
    for (const s of ["pending", "running", "completed", "failed", "stale", "historical"]) {
      expect(Exit.isSuccess(decodeReviewStatus(s))).toBe(true);
    }
    for (const s of ["pending", "pass", "findings", "failed", "stale"]) {
      expect(Exit.isSuccess(decodeReviewVerdict(s))).toBe(true);
    }
    for (const s of ["unresolved", "fix", "accept_risk", "dismiss", "defer"]) {
      expect(Exit.isSuccess(decodeFindingDisposition(s))).toBe(true);
    }
    for (const s of ["pending", "pass", "fail", "not_applicable", "stale", "historical"]) {
      expect(Exit.isSuccess(decodeAcStatus(s))).toBe(true);
    }
    for (const s of ["pass", "fail", "not-applicable"]) {
      expect(Exit.isSuccess(decodeManualVerdict(s))).toBe(true);
    }
    expect(Exit.isFailure(decodeManualVerdict("not_applicable"))).toBe(true);

    for (const b of [
      "task_incomplete",
      "contract_violation",
      "check_failed",
      "check_stale",
      "check_missing",
      "review_unresolved",
      "review_stale",
      "ac_unverified",
      "external_edit",
      "journal_incomplete",
      "plan_stale",
      "spec_stale",
    ]) {
      expect(Exit.isSuccess(decodeBlockerKind(b))).toBe(true);
    }
  });

  it("enforces symmetric validators on retryStep, resolveFinding, recordManualAcceptance, and proposeAmendment", () => {
    expect(
      Exit.isSuccess(
        decodeStartStage({
          cardId: "card-m3",
          expectedRevision: 5,
          stage: "review",
          taskId: "TSK-0001",
        }),
      ),
    ).toBe(true);

    expect(
      Exit.isSuccess(
        decodePauseCard({ cardId: "card-m3", expectedRevision: 5, reason: "Operator break" }),
      ),
    ).toBe(true);
    expect(
      Exit.isSuccess(
        decodeResumeCard({
          cardId: "card-m3",
          expectedRevision: 6,
          reconcileInterrupted: true,
        }),
      ),
    ).toBe(true);
    expect(
      Exit.isSuccess(
        decodeGetCardDiff({ cardId: "card-m3", taskId: "TSK-0001", includePatches: true }),
      ),
    ).toBe(true);

    // retryStep: only a task can be completed without changes
    for (const [stepKind, valid] of [
      ["task", true],
      ["check", false],
    ] as const) {
      expect(
        Exit.isSuccess(
          decodeRetryStep({
            cardId: "card-m3",
            expectedRevision: 6,
            stepKind,
            targetId: "TSK-0001",
            completeWithoutChanges: true,
          }),
        ),
      ).toBe(valid);
    }

    // retryStep: task/check require non-empty targetId; review/stage do not
    expect(
      Exit.isFailure(decodeRetryStep({ cardId: "card-m3", expectedRevision: 6, stepKind: "task" })),
    ).toBe(true);
    expect(
      Exit.isFailure(
        decodeRetryStep({
          cardId: "card-m3",
          expectedRevision: 6,
          stepKind: "check",
          targetId: "   ",
        }),
      ),
    ).toBe(true);
    expect(
      Exit.isSuccess(
        decodeRetryStep({
          cardId: "card-m3",
          expectedRevision: 6,
          stepKind: "task",
          targetId: "TSK-0001",
        }),
      ),
    ).toBe(true);
    expect(
      Exit.isSuccess(
        decodeRetryStep({ cardId: "card-m3", expectedRevision: 6, stepKind: "review" }),
      ),
    ).toBe(true);
    const defect = {
      cardId: "card-m3",
      expectedRevision: 6,
      stepKind: "task",
      targetId: "TSK-0001",
      changeDisposition: "defect",
    };
    expect(Exit.isFailure(decodeRetryStep(defect))).toBe(true);
    expect(
      Exit.isSuccess(decodeRetryStep({ ...defect, reason: "Observed incorrect output" })),
    ).toBe(true);
    expect(
      Exit.isFailure(
        decodeRetryStep({ ...defect, stepKind: "review", reason: "Observed incorrect output" }),
      ),
    ).toBe(true);

    // resolveFinding: dismiss and accept_risk require non-empty reason
    for (const disp of ["dismiss", "accept_risk"] as const) {
      expect(
        Exit.isFailure(
          decodeResolveFinding({
            cardId: "card-m3",
            expectedRevision: 7,
            findingId: "f-1",
            disposition: disp,
          }),
        ),
      ).toBe(true);
      expect(
        Exit.isFailure(
          decodeResolveFinding({
            cardId: "card-m3",
            expectedRevision: 7,
            findingId: "f-1",
            disposition: disp,
            reason: "   ",
          }),
        ),
      ).toBe(true);
      expect(
        Exit.isSuccess(
          decodeResolveFinding({
            cardId: "card-m3",
            expectedRevision: 7,
            findingId: "f-1",
            disposition: disp,
            reason: "Covered by integration suite",
          }),
        ),
      ).toBe(true);
    }
    expect(
      Exit.isSuccess(
        decodeResolveFinding({
          cardId: "card-m3",
          expectedRevision: 7,
          findingId: "f-1",
          disposition: "fix",
        }),
      ),
    ).toBe(true);

    // recordManualAcceptance: fail and not-applicable require non-empty note
    for (const verdict of ["fail", "not-applicable"] as const) {
      expect(
        Exit.isFailure(
          decodeManualAcceptance({
            cardId: "card-m3",
            expectedRevision: 8,
            criterionId: "AC-01",
            verdict,
          }),
        ),
      ).toBe(true);
      expect(
        Exit.isSuccess(
          decodeManualAcceptance({
            cardId: "card-m3",
            expectedRevision: 8,
            criterionId: "AC-01",
            verdict,
            note: "Verified manually",
          }),
        ),
      ).toBe(true);
    }
    expect(
      Exit.isSuccess(
        decodeManualAcceptance({
          cardId: "card-m3",
          expectedRevision: 8,
          criterionId: "AC-01",
          verdict: "pass",
        }),
      ),
    ).toBe(true);

    // proposeAmendment: rejects shell wrappers in plannedChecks and overlapping filesAllowed
    expect(
      Exit.isFailure(
        decodeProposeAmendment({
          cardId: "card-m3",
          expectedRevision: 7,
          reason: "Add check",
          plannedChecks: [{ id: "chk-bad", argv: ["bash", "-lc", "echo hi"] }],
        }),
      ),
    ).toBe(true);
    expect(
      Exit.isFailure(
        decodeProposeAmendment({
          cardId: "card-m3",
          expectedRevision: 7,
          reason: "Bad deliverables",
          deliverables: ["../../secret.txt"],
        }),
      ),
    ).toBe(true);
    expect(
      Exit.isSuccess(
        decodeProposeAmendment({
          cardId: "card-m3",
          expectedRevision: 7,
          targetStage: "plan",
          changeDisposition: "implementationRefinement",
          reason: "Expand file contract",
          tasks: [
            {
              taskId: "TSK-0001",
              title: "Update contracts",
              filesAllowed: ["packages/contracts/src/workflowBoardM3.ts"],
              testingMethod: "test-first",
            },
          ],
          plannedChecks: [{ id: "chk-1", argv: ["vp", "test", "run"] }],
          deliverables: ["plan.md"],
        }),
      ),
    ).toBe(true);
    expect(
      Exit.isFailure(
        decodeProposeAmendment({
          cardId: "card-m3",
          expectedRevision: 7,
          targetStage: "plan",
          changeDisposition: "intentChange",
          reason: "Change accepted behavior",
        }),
      ),
    ).toBe(true);
    expect(
      Exit.isSuccess(
        decodeApproveDelivery({
          cardId: "card-m3",
          expectedRevision: 8,
          expectedProductSnapshotDigest: "sha256:snap-1",
          note: "Ready to ship",
        }),
      ),
    ).toBe(true);
  });

  it("validates bounded acceptance procedure intent without converting narrative into automated evidence", () => {
    const value = {
      id: "procedure-1",
      procedure: "Open the app",
      expectedObservation: { kind: "observation", text: "Feature is visible" },
      phase: "preDelivery",
      boundary: "real",
      fixtures: [],
    };
    const valid = Schema.is(WorkflowBoardAcceptanceProcedure);
    expect(valid(value)).toBe(true);
    for (const invalid of [
      { ...value, expectedObservation: { kind: "exitCode", exitCode: 1 } },
      { ...value, expectedObservation: { kind: "observation", text: " " } },
      { ...value, procedure: "x".repeat(8193) },
      { ...value, fixtures: ["same", "same"] },
      { ...value, fixtures: Array.from({ length: 21 }, (_, index) => String(index)) },
      { ...value, phase: "ongoing" },
    ])
      expect(valid(invalid)).toBe(false);
    expect(valid({ ...value, phase: "ongoing", observationWindow: "24 hours" })).toBe(true);
    const validMapping = Schema.is(WorkflowBoardAcEvidenceMapping);
    expect(
      validMapping({ criterionId: "AC-1", method: "manual", acceptanceProcedure: value }),
    ).toBe(true);
    expect(
      validMapping({ criterionId: "AC-1", method: "automated", acceptanceProcedure: value }),
    ).toBe(false);
    expect(
      validMapping({
        criterionId: "AC-1",
        method: "manual",
        acceptanceProcedure: value,
        procedure: "Different steps",
      }),
    ).toBe(false);
  });

  it("preserves bounded requirement traceability in release snapshot transport without a candidate", () => {
    const wire = {
      projectId: "project-1",
      revision: 1,
      currentBaselineId: "baseline-1",
      currentCandidate: null,
      eligibleAcceptedChanges: [],
      targetCompletion: {
        status: "incomplete",
        baselineId: "baseline-1",
        baselineDigest: "digest-1",
        candidateId: null,
        acceptedCapabilityCount: 1,
        deliveredCapabilityIds: [],
        verifiedCapabilityIds: [],
        remainingCapabilityIds: ["cap-1"],
        previousBaselineId: null,
        addedCapabilityIds: [],
        removedCapabilityIds: [],
        finishConditions: [],
        requirementTraceability: {
          nextCursor: { baselineId: "baseline-1", afterRequirementId: "req-1" },
          truncated: true,
          designTruncated: true,
          rows: [
            {
              requirementId: "req-1",
              capabilityId: "cap-1",
              designArtifactIds: ["design-1"],
              work: [
                {
                  cardId: "card-1",
                  planApprovalId: null,
                  planCriterionRefs: [{ taskId: "task-1", criterionId: "AC-1" }],
                  truncated: true,
                },
              ],
              workTruncated: true,
              release: {
                status: "missingCandidate",
                candidateId: null,
                criteria: [{ criterionId: "criterion-1", observationId: null, status: "pending" }],
              },
            },
          ],
        },
      },
    };
    expect(
      Schema.encodeSync(releaseSnapshotCodec)(Schema.decodeSync(releaseSnapshotCodec)(wire)),
    ).toEqual(wire);
    const { requirementTraceability: _removed, ...legacy } = wire.targetCompletion;
    expect(isProductReleaseSnapshot({ ...wire, targetCompletion: legacy })).toBe(true);
  });

  it("validates access setup handoffs and preserves separately bound access observations", () => {
    const setup = {
      capability: "Validation tenant",
      environment: "Staging",
      owner: "Release operator",
      setupAction: "Provision tenant",
      validationProcedure: "Sign in",
      expectedObservation: "Dashboard visible",
    };
    expect(isAccessSetup(setup)).toBe(true);
    expect(isAccessSetup({ ...setup, owner: " " })).toBe(false);
    expect(isAccessSetup({ ...setup, validationProcedure: "x".repeat(8193) })).toBe(false);
    const wire = {
      projectId: "project-1",
      commandId: "command-1",
      expectedRevision: 3,
      expectedBaselineId: "baseline-1",
      action: {
        type: "recordObservation",
        candidateId: "candidate-1",
        candidateDigest: "digest-1",
        observation: {
          kind: "accessValidation",
          criterionId: "access-tenant",
          integratedReceiptIds: [],
          artifactIdentity: "build-1",
          sourceIdentity: "commit-1",
          destination: "Staging",
          result: "passed",
          boundary: "real",
          procedure: "Sign in",
          observationSummary: "Dashboard visible",
          limitations: "Human observation",
        },
      },
    };
    expect(
      Schema.encodeSync(releaseCommandCodec)(Schema.decodeSync(releaseCommandCodec)(wire)),
    ).toEqual(wire);
  });

  it("preserves exact effective assurance and legacy omission across card and launch transport", () => {
    const profile = {
      profileVersion: 1,
      route: "providerStage",
      assessment: "resolvedLaunch",
      stage: "execute",
      providerInstanceId: "provider-1",
      runtimeMode: "approval-required",
      interactionMode: "default",
      controls: [
        {
          control: "writeScope",
          assurance: "postRunDetection",
          scope: "Changed files checked after run",
          limitations: ["No preventive confinement"],
        },
      ],
      limitations: ["Mutable workspace"],
    };
    expect(isEffectiveAssurance(profile)).toBe(true);
    expect(isEffectiveAssurance({ ...profile, assessment: "activeSandbox" })).toBe(false);
    expect(
      isEffectiveAssurance({
        ...profile,
        controls: [{ ...profile.controls[0], assurance: "guaranteed" }],
      }),
    ).toBe(false);
    const wire = {
      ...m3DetailWire,
      assuranceProfiles: [profile, { ...profile, assessment: "currentRoute", stage: "review" }],
    };
    expect(Schema.encodeSync(cardDetailCodec)(Schema.decodeSync(cardDetailCodec)(wire))).toEqual(
      wire,
    );
    const launch = {
      cardId: "card-m3",
      revision: 8,
      stage: "execute",
      stageRunId: "stage-1",
      runId: null,
      threadId: "thread-1",
      resumed: false,
      effectiveAssurance: profile,
    };
    expect(
      Schema.encodeSync(startStageResultCodec)(Schema.decodeSync(startStageResultCodec)(launch)),
    ).toEqual(launch);
  });

  it("preserves exact delegated recommendation and safe session discovery state", () => {
    const action = {
      type: "grant",
      cardId: "card-m3",
      decisionId: "decision-1",
      expectedRevision: 7,
      expectedRecommendation: "  Preserve this exact recommendation.  ",
      stageRunId: "spec-run-1",
      granteeSessionId: "session-1",
    };
    expect(
      Schema.encodeSync(delegationActionCodec)(Schema.decodeSync(delegationActionCodec)(action)),
    ).toEqual(action);
    const grant = {
      grantId: "grant-1",
      grantVersion: 1,
      cardId: "card-m3",
      decisionId: "decision-1",
      cardRevision: 7,
      frozenAnswer: action.expectedRecommendation,
      grantedBy: "owner",
      grantorSessionId: "human-session",
      granteeSubject: "thread:spec-thread",
      granteeSessionId: "session-1",
      stageRunId: "spec-run-1",
      threadId: "spec-thread",
      grantedAt: "2026-11-28T00:00:00Z",
      expiresAt: null,
      revokedAt: null,
      consumedAt: null,
    };
    const wire = {
      cardId: "card-m3",
      stageRunId: "spec-run-1",
      threadId: "spec-thread",
      cardRevision: 7,
      eligibleSessions: [{ sessionId: "session-1", label: "Manually provisioned Spec agent" }],
      sessionsTruncated: false,
      grants: [{ grant, status: "pending" }],
      grantsTruncated: false,
    };
    expect(Schema.encodeSync(delegationsCodec)(Schema.decodeSync(delegationsCodec)(wire))).toEqual(
      wire,
    );
    const revoke = { type: "revoke", cardId: "card-m3", grantId: "grant-1", grantVersion: 1 };
    expect(
      Schema.encodeSync(delegationActionCodec)(Schema.decodeSync(delegationActionCodec)(revoke)),
    ).toEqual(revoke);
  });

  it("preserves unresolved follow-up and bounds investigation claims", () => {
    const followup = {
      kind: "investigation",
      owner: "Storage maintainer",
      revisitWhen: "After restart probe",
      affectedWork: ["Persistence"],
      investigation: {
        question: "Survives restart?",
        method: "Restart fixture",
        expectedObservation: "Records retained",
        decisionCriterion: "No loss",
        outcome: {
          observation: "Inconclusive",
          limitations: "One fixture",
          evidenceRefs: ["probe-log"],
        },
      },
    };
    const command = { cardId: "card-m3", decisionId: "question", expectedRevision: 7, followup };
    expect(
      Schema.encodeSync(followupCommandCodec)(Schema.decodeSync(followupCommandCodec)(command)),
    ).toEqual(command);
    expect(isFollowupCommand({ ...command, followup: null })).toBe(true);
    expect(
      isFollowupCommand({ cardId: "card-m3", decisionId: "question", expectedRevision: 7 }),
    ).toBe(false);
    expect(isFollowupContent({ ...followup, investigation: undefined })).toBe(false);
    expect(isFollowupContent({ ...followup, owner: " " })).toBe(false);
    expect(isFollowupContent({ ...followup, affectedWork: ["same", "same"] })).toBe(false);
    expect(isFollowupContent({ ...followup, revisitWhen: "x".repeat(8193) })).toBe(false);
  });

  it("binds an accepted decision replacement to the original answer and affected work", () => {
    const digest = `sha256:${"b".repeat(64)}`;
    const subject = {
      schemaVersion: 1,
      projectId: "project",
      cardId: "card-spec",
      decisionId: "DEC-1",
      expectedRevision: 8,
      acceptedBaselineId: "accepted-team-policy",
      acceptedBaselineDigest: digest,
      previousAnswer: "Team A",
      proposedAnswer: "Team B",
      reason: "Ownership transferred after the Product baseline was accepted.",
      sourceBindingDigest: digest,
      affectedWork: [
        { cardId: "card-work", revision: 9, planDigest: digest, approvalIds: ["plan"] },
      ],
      impactDigest: digest,
      proposalDigest: digest,
    };
    expect(isDecisionRevisionSubject(subject)).toBe(true);
    expect(isDecisionRevisionSubject({ ...subject, previousAnswer: subject.proposedAnswer })).toBe(
      false,
    );
    expect(isDecisionRevisionSubject({ ...subject, affectedWork: [] })).toBe(false);
    expect(
      isDecisionRevisionSubject({
        ...subject,
        affectedWork: [...subject.affectedWork, ...subject.affectedWork],
      }),
    ).toBe(false);
    const receipt = {
      proposalId: "proposal",
      subject,
      status: "pending",
      proposedBy: "operator",
      proposedAt: "2026-11-29T00:00:00Z",
      settledBy: null,
      settledAt: null,
      acceptedRevision: null,
    };
    expect(isDecisionRevisionReceipt(receipt)).toBe(true);
    expect(isDecisionRevisionReceipt({ ...receipt, status: "accepted" })).toBe(false);
    const settled = { ...receipt, settledBy: "reviewer", settledAt: "2026-11-29T00:01:00Z" };
    expect(isDecisionRevisionReceipt({ ...settled, status: "accepted", acceptedRevision: 9 })).toBe(
      true,
    );
    expect(
      isDecisionRevisionReceipt({ ...settled, status: "withdrawn", acceptedRevision: 9 }),
    ).toBe(false);
    expect(
      isDecisionRevisionHistory({
        receipts: [receipt],
        truncated: false,
        requiresImpactReview: true,
      }),
    ).toBe(true);
  });

  it("binds an investigation probe measurement and historical read to one decision", () => {
    const digest = `sha256:${"a".repeat(64)}`;
    const scope = { projectId: "project", cardId: "card", decisionId: "decision" };
    const receipt = {
      schemaVersion: 1,
      input: {
        ...scope,
        commandId: "measure",
        expectedRevision: 5,
        expectedInvestigationDigest: digest,
        kind: "intakeSourceFreshness",
      },
      investigation: {
        question: "Has the source changed?",
        method: "Compare captured file identities.",
        expectedObservation: "The readme identity still matches.",
        decisionCriterion: "Revisit the estimate if the readme changed.",
      },
      assessment: {
        projectId: scope.projectId,
        cardId: scope.cardId,
        revision: 5,
        specDigest: digest,
        observationBoundary: "currentRegisteredProjectRoot",
        sources: [
          {
            path: "README.md",
            capturedDigest: digest,
            currentDigest: null,
            status: "missing",
          },
        ],
        uncapturedProbePaths: [
          "Cargo.toml",
          "package.json",
          "pyproject.toml",
          "go.mod",
          "AGENTS.md",
        ],
      },
      revision: 6,
      measuredBy: "reviewer",
      measuredAt: "2026-11-29T00:00:00Z",
      receiptDigest: digest,
    };
    const isResult = Schema.is(WorkflowBoardDecisionInvestigationProbeResult);
    const result = { receipt, basisState: "sameSubject", staleReasons: [] };
    expect(isResult({ ...result, replayed: false, sourceFreshness: "measuredAtReceipt" })).toBe(
      true,
    );
    expect(isResult({ ...result, replayed: true, sourceFreshness: "measuredAtReceipt" })).toBe(
      false,
    );
    const view = { ...result, sourceFreshness: "notReassessed" };
    expect(isResult({ ...view, replayed: true })).toBe(true);
    const isState = Schema.is(WorkflowBoardDecisionInvestigationProbeState);
    const state = {
      ...scope,
      revision: 6,
      currentInvestigationDigest: digest,
      truncated: false,
      receipts: [view],
    };
    expect(isState(state)).toBe(true);
    expect(isState({ ...state, decisionId: "another-decision" })).toBe(false);
    expect(isState({ ...state, receipts: [view, view] })).toBe(false);
    expect(
      clientRpcRequiredScopes(WS_METHODS.workflowBoardRunDecisionInvestigationProbe, {}),
    ).toEqual([AuthOrchestrationOperateScope, AuthFilesystemReadScope]);
    expect(
      clientRpcRequiredScopes(WS_METHODS.workflowBoardGetDecisionInvestigationProbeState, {}),
    ).toEqual([AuthOrchestrationReadScope]);
    expect(WsRpcGroup.requests.has(WS_METHODS.workflowBoardRunDecisionInvestigationProbe)).toBe(
      true,
    );
    expect(
      WsRpcGroup.requests.has(WS_METHODS.workflowBoardGetDecisionInvestigationProbeState),
    ).toBe(true);
  });

  it("preserves candidate-bound exception authority and delivered exception references", () => {
    const action = {
      type: "authorizeException",
      candidateId: "candidate-1",
      candidateDigest: "candidate-digest",
      requirementId: "req-1",
      criterionId: "criterion-1",
      operation: "Deploy staging",
      reason: "Limited pilot",
      consequences: "Unverified journey",
      owner: "Release maintainer",
      revisitCondition: "Before general release",
      compensatingMeasures: null,
    };
    const command = {
      projectId: "project-1",
      commandId: "command-1",
      expectedRevision: 1,
      expectedBaselineId: "baseline-1",
      action,
    };
    expect(
      Schema.encodeSync(releaseCommandCodec)(Schema.decodeSync(releaseCommandCodec)(command)),
    ).toEqual(command);
    const revoke = {
      ...command,
      action: {
        type: "revokeException",
        exceptionId: "exception-1",
        exceptionDigest: "exception-digest",
      },
    };
    expect(
      Schema.encodeSync(releaseCommandCodec)(Schema.decodeSync(releaseCommandCodec)(revoke)),
    ).toEqual(revoke);
    const snapshot = {
      projectId: "project-1",
      revision: 2,
      currentBaselineId: "baseline-1",
      currentCandidate: null,
      eligibleAcceptedChanges: [],
      deliveryOperations: [
        {
          operationId: "operation-1",
          digest: "operation-digest",
          candidateId: "candidate-1",
          candidateDigest: "candidate-digest",
          artifactIdentity: "build",
          sourceIdentity: "source",
          destination: "staging",
          operation: "Deploy staging",
          procedure: "Deploy exact build",
          authorizedBy: "reviewer",
          authorizedAt: "2026-11-28T00:00:00Z",
          status: "delivered",
          startedBy: null,
          startedAt: null,
          outcomes: [],
          exceptionIds: ["exception-1"],
        },
      ],
    };
    expect(
      Schema.encodeSync(releaseSnapshotCodec)(Schema.decodeSync(releaseSnapshotCodec)(snapshot)),
    ).toEqual(snapshot);
  });

  it("round-trips M3 card detail, startStage review result, getCardDiff result, and approveDelivery result", () => {
    const decodedDetail = Schema.decodeSync(cardDetailCodec)(m3DetailWire);
    expect(Schema.encodeSync(cardDetailCodec)(decodedDetail)).toEqual(m3DetailWire);

    const startReviewRes = {
      cardId: "card-m3",
      revision: 8,
      stage: "review",
      taskId: null,
      stageRunId: "sr-rev-1",
      runId: "run-rev-1",
      threadId: "thr-rev-1",
      resumed: false,
    } as const;
    expect(
      Schema.encodeSync(startStageResultCodec)(
        Schema.decodeSync(startStageResultCodec)(startReviewRes),
      ),
    ).toEqual(startReviewRes);

    const diffRes = {
      cardId: "card-m3",
      worktreePath: "/repo/.worktrees/card-m3",
      baseRef: "main",
      productSnapshotDigest: "sha256:snap-1",
      diffDigest: "sha256:diff-1",
      files: [
        {
          path: "src/a.ts",
          previousPath: null,
          changeType: "change",
          additions: 12,
          deletions: 3,
          patch: "@@ -1,3 +1,12 @@",
          contractStatus: "allowed",
        },
      ],
      fileContractReport: null,
      truncated: false,
      generatedAt: "2026-11-24T02:00:00Z",
    } as const;
    expect(
      Schema.encodeSync(getCardDiffResultCodec)(Schema.decodeSync(getCardDiffResultCodec)(diffRes)),
    ).toEqual(diffRes);

    const approveRes = {
      cardId: "card-m3",
      revision: 9,
      status: "completed",
      deliveryStatus: "shipped",
      deliveryReceipt: m3DetailWire.deliveryReceipt,
      deliveryApproval: {
        id: "apr-del-1",
        gate: "delivery",
        status: "valid",
        revision: 9,
        artifactDigest: "sha256:snap-1",
        specDigest: "sha256:spec-m3",
        wireframesDigest: null,
        approvedAt: "2026-11-24T03:00:00Z",
        approvedBy: "client",
        planDigest: "sha256:plan-m3",
        tasksDigest: "sha256:tasks-m3",
        checksDigest: "sha256:checks-m3",
        productSnapshotDigest: "sha256:snap-1",
      },
      card: m3DetailWire,
    } as const;
    expect(
      Schema.encodeSync(approveDeliveryResultCodec)(
        Schema.decodeSync(approveDeliveryResultCodec)(approveRes),
      ),
    ).toEqual(approveRes);
  });

  it("maps M3 RPC scopes via clientRpcRequiredScopes and wires all 8 M3 RPCs into WsRpcGroup/CLIENT_GUARDED_RPC_SCOPES", () => {
    expect(clientRpcRequiredScopes(WS_METHODS.workflowBoardGetCardDiff, {})).toEqual([
      AuthOrchestrationReadScope,
    ]);
    expect(Object.hasOwn(CLIENT_GUARDED_RPC_SCOPES, WS_METHODS.workflowBoardGetCardDiff)).toBe(
      true,
    );
    expect(WsRpcGroup.requests.has(WS_METHODS.workflowBoardGetCardDiff)).toBe(true);

    for (const method of [
      WS_METHODS.workflowBoardPauseCard,
      WS_METHODS.workflowBoardResumeCard,
      WS_METHODS.workflowBoardRetryStep,
      WS_METHODS.workflowBoardProposeAmendment,
      WS_METHODS.workflowBoardResolveFinding,
      WS_METHODS.workflowBoardRecordManualAcceptance,
      WS_METHODS.workflowBoardApproveDelivery,
    ]) {
      expect(clientRpcRequiredScopes(method, {})).toEqual([AuthOrchestrationOperateScope]);
      expect(Object.hasOwn(CLIENT_GUARDED_RPC_SCOPES, method)).toBe(true);
      expect(WsRpcGroup.requests.has(method)).toBe(true);
    }
  });

  it("rejects empty argv, zero revision/line, and explicit null on non-nullable optional fields", () => {
    const decodeReceipt = Schema.decodeUnknownExit(WorkflowBoardPlannedCheckReceipt);
    const decodeRecovery = Schema.decodeUnknownExit(WorkflowBoardRecoveryEntry);
    const decodeFinding = Schema.decodeUnknownExit(WorkflowBoardReviewFinding);
    const decodeReport = Schema.decodeUnknownExit(WorkflowBoardReviewReport);
    const decodeContractReport = Schema.decodeUnknownExit(WorkflowBoardTaskFileContractReport);
    const decodeAmendment = Schema.decodeUnknownExit(WorkflowBoardPlanAmendmentRecord);
    const decodeSummary = Schema.decodeUnknownExit(WorkflowBoardCardSummary);

    expect(
      Exit.isFailure(
        decodeReceipt({
          checkId: "chk-1",
          argv: [],
          status: "pending",
          exitCode: null,
          logRef: null,
          productSnapshotDigest: null,
          executedAt: null,
          updatedAt: "2026-11-24T00:00:00Z",
        }),
      ),
    ).toBe(true);
    expect(
      Exit.isFailure(
        decodeRecovery({
          id: "j-1",
          targetPath: "spec.md",
          operation: "write",
          status: "pending",
          expectedDigest: null,
          previousDigest: null,
          revision: 0,
          lastError: null,
          createdAt: "2026-11-24T00:00:00Z",
          updatedAt: "2026-11-24T00:00:00Z",
          completedAt: null,
        }),
      ),
    ).toBe(true);
    expect(
      Exit.isFailure(
        decodeFinding({
          id: "f-1",
          severity: "major",
          criterionId: null,
          file: null,
          line: 0,
          message: "Check line 0",
          disposition: "unresolved",
          resolutionNote: null,
          resolvedBy: null,
          resolvedAt: null,
        }),
      ),
    ).toBe(true);

    // Explicit null on non-nullable optional fields is rejected across M3 RPC inputs and DTOs
    expect(
      Exit.isFailure(
        decodeStartStage({ cardId: "c", expectedRevision: 1, stage: "plan", taskId: null }),
      ),
    ).toBe(true);
    expect(Exit.isFailure(decodeGetCardDiff({ cardId: "c", taskId: null }))).toBe(true);
    expect(
      Exit.isFailure(decodePauseCard({ cardId: "c", expectedRevision: 1, reason: null })),
    ).toBe(true);
    expect(
      Exit.isFailure(
        decodeResumeCard({ cardId: "c", expectedRevision: 1, reconcileInterrupted: null }),
      ),
    ).toBe(true);
    expect(
      Exit.isFailure(
        decodeRetryStep({ cardId: "c", expectedRevision: 1, stepKind: "review", targetId: null }),
      ),
    ).toBe(true);
    expect(
      Exit.isFailure(
        decodeResolveFinding({
          cardId: "c",
          expectedRevision: 1,
          reviewId: null,
          findingId: "f-1",
          disposition: "fix",
        }),
      ),
    ).toBe(true);
    expect(
      Exit.isFailure(
        decodeManualAcceptance({
          cardId: "c",
          expectedRevision: 1,
          criterionId: "AC-01",
          verdict: "pass",
          note: null,
        }),
      ),
    ).toBe(true);
    expect(
      Exit.isFailure(
        decodeApproveDelivery({
          cardId: "c",
          expectedRevision: 1,
          expectedProductSnapshotDigest: null,
        }),
      ),
    ).toBe(true);
    expect(Exit.isFailure(decodeSummary({ ...m3DetailWire, incompleteJournalCount: null }))).toBe(
      true,
    );
    expect(Exit.isFailure(decodeSummary({ ...m3DetailWire, hasUnreconciledEdits: null }))).toBe(
      true,
    );
    expect(
      Exit.isFailure(
        decodeContractReport({
          id: null,
          taskId: "TSK-1",
          threadId: null,
          runId: null,
          status: "clean",
          changedFiles: [],
          allowedFiles: [],
          unexpectedFiles: [],
          forbiddenFiles: [],
          preservedInWorktree: true,
          blockingReason: null,
          updatedAt: "2026-11-24T00:00:00Z",
        }),
      ),
    ).toBe(true);
    expect(
      Exit.isFailure(
        decodeFinding({
          id: "f-1",
          severity: "minor",
          status: null,
          criterionId: null,
          file: null,
          line: null,
          message: "Status null",
          disposition: "unresolved",
          resolutionNote: null,
          resolvedBy: null,
          resolvedAt: null,
        }),
      ),
    ).toBe(true);
    expect(
      Exit.isFailure(
        decodeReport({
          reviewId: "rr-1",
          stageRunId: null,
          threadId: null,
          status: "completed",
          verdict: null,
          summary: null,
          productSnapshotDigest: null,
          findings: [],
          createdAt: "2026-11-24T00:00:00Z",
          updatedAt: "2026-11-24T00:00:00Z",
          completedAt: null,
        }),
      ),
    ).toBe(true);
    expect(
      Exit.isFailure(
        decodeAmendment({
          id: "am-1",
          cardRevision: 2,
          targetStage: null,
          reason: "Amend",
          summary: null,
          sourceTaskId: null,
          unexpectedFiles: [],
          createdAt: "2026-11-24T00:00:00Z",
        }),
      ),
    ).toBe(true);
  });

  it("rejects explicit null on nested amendment M2 fields, approvalReceipt, cardDetail, and M1/M2 RPC optional fields", () => {
    const decodeGetCard = Schema.decodeUnknownExit(WorkflowBoardGetCardInput);
    const decodeGetArtifact = Schema.decodeUnknownExit(WorkflowBoardGetArtifactInput);
    const decodeCreateCard = Schema.decodeUnknownExit(WorkflowBoardCreateCardInput);
    const decodeUpdateSpec = Schema.decodeUnknownExit(WorkflowBoardUpdateSpecInput);
    const decodeApproveSpec = Schema.decodeUnknownExit(WorkflowBoardApproveSpecInput);
    const decodeReceipt = Schema.decodeUnknownExit(WorkflowBoardApprovalReceipt);
    const decodeDetail = Schema.decodeUnknownExit(WorkflowCardDetail);

    for (const field of [
      "id",
      "dependsOn",
      "blockedBy",
      "blocks",
      "filesForbidden",
      "expectedArtifacts",
      "verificationCommands",
      "status",
    ] as const) {
      expect(
        Exit.isFailure(
          decodeProposeAmendment({
            cardId: "card-m3",
            expectedRevision: 1,
            reason: "Amend",
            tasks: [
              {
                taskId: "TSK-1",
                title: "Task",
                filesAllowed: ["src/a.ts"],
                testingMethod: "test-first",
                [field]: null,
              },
            ],
          }),
        ),
      ).toBe(true);
    }

    expect(
      Exit.isFailure(
        decodeProposeAmendment({
          cardId: "card-m3",
          expectedRevision: 1,
          reason: "Amend",
          plannedChecks: [{ id: "chk-1", criterionId: null, argv: ["cargo", "test"] }],
        }),
      ),
    ).toBe(true);

    for (const [method, field] of [
      ["automated", "checkIds"],
      ["automated", "command"],
      ["manual", "procedure"],
      ["external", "externalRef"],
      ["external", "externalSource"],
    ] as const) {
      expect(
        Exit.isFailure(
          decodeProposeAmendment({
            cardId: "card-m3",
            expectedRevision: 1,
            reason: "Amend",
            acMappings: [
              {
                criterionId: "AC-01",
                method,
                checkIds: ["chk-1"],
                procedure: "Manual step",
                externalRef: "ext-1",
                externalSource: "ci",
                [field]: null,
              },
            ],
          }),
        ),
      ).toBe(true);
    }

    expect(Exit.isFailure(decodeGetCard({ cardId: "card-1", projectId: null }))).toBe(true);
    expect(Exit.isFailure(decodeGetArtifact({ cardId: "card-1", key: null, kind: "spec" }))).toBe(
      true,
    );
    expect(
      Exit.isFailure(decodeGetArtifact({ cardId: "card-1", key: "spec.md", kind: null })),
    ).toBe(true);

    for (const field of [
      "brief",
      "briefPath",
      "inputPaths",
      "intakeGoal",
      "wireframesEnabled",
      "sourceType",
      "assistanceMode",
      "workspaceStrategy",
      "modelSelection",
      "runtimeMode",
      "interactionMode",
    ] as const) {
      expect(
        Exit.isFailure(decodeCreateCard({ projectId: "proj-1", title: "Card", [field]: null })),
      ).toBe(true);
    }

    for (const field of [
      "title",
      "brief",
      "intakeGoal",
      "inputPaths",
      "acceptanceCriteria",
      "constraints",
      "sourceRefs",
    ] as const) {
      expect(
        Exit.isFailure(decodeUpdateSpec({ cardId: "card-1", expectedRevision: 1, [field]: null })),
      ).toBe(true);
    }

    expect(
      Exit.isFailure(
        decodeApproveSpec({ cardId: "card-1", expectedRevision: 1, expectedDigest: null }),
      ),
    ).toBe(true);

    expect(
      Exit.isFailure(
        decodeReceipt({
          id: "apr-1",
          gate: "plan",
          status: "valid",
          revision: 1,
          artifactDigest: "sha256:plan",
          specDigest: "sha256:spec",
          wireframesDigest: null,
          approvedAt: "2026-11-24T00:00:00Z",
          approvedBy: "client",
          acceptanceCriteriaIds: null,
        }),
      ),
    ).toBe(true);

    for (const field of ["maxChallengeConcerns", "alternativesRevisionCount"] as const) {
      expect(Exit.isFailure(decodeDetail({ ...m3DetailWire, [field]: null }))).toBe(true);
    }
    for (const nullableField of [
      "wireframesIndex",
      "strategy",
      "strategyMetadata",
      "granularity",
    ] as const) {
      expect(Exit.isSuccess(decodeDetail({ ...m3DetailWire, [nullableField]: null }))).toBe(true);
    }
  });
});
