import * as Schema from "effect/Schema";

import { IsoDateTime, NonNegativeInt, ProjectId, TrimmedNonEmptyString } from "./baseSchemas.ts";
import { ProductRequirementDecisionLink } from "./workflowBoardProduct.ts";
import { WorkflowBoardArgvCommand } from "./workflowBoardPlanning.ts";

const Id = TrimmedNonEmptyString;
const IdList = Schema.Array(Id);
const GitCommitId = Schema.String.check(Schema.isPattern(/^(?:[0-9a-f]{40}|[0-9a-f]{64})$/));

const SetupText = Id.check(
  Schema.makeFilter((value) => new TextEncoder().encode(value).byteLength <= 8192, {
    message: "Access setup fields require 1–8192 UTF-8 bytes.",
  }),
);
export const ProductReleaseAccessSetup = Schema.Struct({
  capability: SetupText,
  environment: SetupText,
  owner: SetupText,
  setupAction: SetupText,
  validationProcedure: SetupText,
  expectedObservation: SetupText,
});
export type ProductReleaseAccessSetup = typeof ProductReleaseAccessSetup.Type;
export const ProductReleaseAccessDependency = Schema.Struct({
  criterionId: Id,
  status: Schema.Literals(["pending", "failed", "simulated", "validated"]),
  observationId: Schema.NullOr(Id),
});
export type ProductReleaseAccessDependency = typeof ProductReleaseAccessDependency.Type;

export const ProductReleaseNativeCheck = Schema.Struct({
  argv: WorkflowBoardArgvCommand.check(
    Schema.isMaxLength(128),
    Schema.makeFilter(
      (argv) => argv.every((argument) => new TextEncoder().encode(argument).byteLength <= 8_192),
      {
        message: "Release Check arguments must fit the 8192-byte bound.",
      },
    ),
  ),
  expectedExitCode: Schema.Int.check(Schema.isBetween({ minimum: 0, maximum: 255 })),
  expectedStdout: Schema.optionalKey(
    Schema.String.check(
      Schema.makeFilter((output) => new TextEncoder().encode(output).byteLength <= 65_536, {
        message: "Expected release Check output must fit the 65536-byte bound.",
      }),
    ),
  ),
});
export type ProductReleaseNativeCheck = typeof ProductReleaseNativeCheck.Type;

export const RunReleaseNativeCheckInput = Schema.Struct({
  projectId: ProjectId,
  commandId: Id,
  expectedRevision: NonNegativeInt,
  expectedBaselineId: Schema.NullOr(Id),
  candidateId: Id,
  candidateDigest: Id,
  criterionId: Id,
});
export type RunReleaseNativeCheckInput = typeof RunReleaseNativeCheckInput.Type;

export const ProductReleaseNativeCheckReceipt = Schema.Struct({
  receiptId: Id,
  commandId: Id,
  projectId: ProjectId,
  candidateId: Id,
  candidateDigest: Id,
  baselineId: Id,
  criterionId: Id,
  checkDigest: Id,
  sourceIdentity: Id,
  checkoutDigest: Id,
  sourceDigest: Id,
  runnerDigest: Id,
  authorizedBy: Id,
  claimedAt: IsoDateTime,
  phase: Schema.Literals(["claimed", "settled", "completed"]),
  result: Schema.NullOr(Schema.Literals(["passed", "failed", "error", "inconclusive"])),
  exitCode: Schema.NullOr(Schema.Int),
  stdoutDigest: Schema.NullOr(Id),
  stdoutExcerpt: Schema.NullOr(Schema.String),
  stderrExcerpt: Schema.NullOr(Schema.String),
  sourceDigestAfter: Schema.NullOr(Id),
  runnerDigestAfter: Schema.NullOr(Id),
  completedAt: Schema.NullOr(IsoDateTime),
  limitations: Schema.String,
});
export type ProductReleaseNativeCheckReceipt = typeof ProductReleaseNativeCheckReceipt.Type;

const ProductReleaseCriterion = Schema.Struct({
  id: Id,
  subjectKind: Schema.Literals(["journey", "requirement", "finishCondition"]),
  subjectId: Id,
  phase: Schema.Literals(["preDelivery", "postDelivery", "ongoing"]),
  observationWindowSeconds: Schema.optionalKey(
    Schema.Int.check(Schema.isBetween({ minimum: 1, maximum: 31_536_000 })),
  ),
  procedure: Schema.String,
  expectedObservation: Schema.String,
  accessReady: Schema.Boolean,
  accessSetup: Schema.optional(ProductReleaseAccessSetup),
  nativeCheck: Schema.optionalKey(ProductReleaseNativeCheck),
}).check(
  Schema.makeFilter(
    (criterion) =>
      (criterion.phase === "ongoing") === (criterion.observationWindowSeconds !== undefined),
    { message: "An ongoing release criterion requires a bounded observation window." },
  ),
  Schema.makeFilter(
    (criterion) => criterion.nativeCheck === undefined || criterion.phase === "preDelivery",
    { message: "A native release Check is only valid before delivery." },
  ),
);
export type ProductReleaseCriterion = typeof ProductReleaseCriterion.Type;

const ProductReleaseContent = Schema.Struct({
  title: Schema.String,
  acceptedChangeReceiptIds: IdList,
  capabilityIds: IdList,
  artifactIdentity: Schema.String,
  sourceIdentity: Schema.String,
  destination: Schema.String,
  criteria: Schema.Array(ProductReleaseCriterion),
});
export type ProductReleaseContent = typeof ProductReleaseContent.Type;

const ProductReleaseObservationWindow = Schema.Struct({
  operationId: Id,
  operationDigest: Id,
  deliveredOutcomeSequence: NonNegativeInt,
  startedAt: IsoDateTime,
  endedAt: IsoDateTime,
});
export type ProductReleaseObservationWindow = typeof ProductReleaseObservationWindow.Type;

const ProductReleaseObservationInput = Schema.Struct({
  kind: Schema.Literals(["verification", "integration", "delivery", "accessValidation"]),
  criterionId: Schema.NullOr(Id),
  integratedReceiptIds: IdList,
  artifactIdentity: Schema.String,
  sourceIdentity: Schema.String,
  destination: Schema.String,
  result: Schema.Literals(["passed", "failed", "pending", "error", "inconclusive"]),
  boundary: Schema.Literals(["real", "simulated"]),
  procedure: Schema.String,
  observationSummary: Schema.String,
  limitations: Schema.String,
  observationWindow: Schema.optionalKey(ProductReleaseObservationWindow),
  gitIntegrationAnchor: Schema.optionalKey(GitCommitId),
  nativeCheckReceiptId: Schema.optionalKey(Id),
}).check(
  Schema.makeFilter(
    (observation) =>
      observation.kind === "verification" ||
      (observation.result !== "error" && observation.result !== "inconclusive"),
    { message: "Procedure error and inconclusive are verification-only results." },
  ),
  Schema.makeFilter(
    (observation) =>
      observation.observationWindow === undefined || observation.kind === "verification",
    { message: "An observation window is only valid for release verification." },
  ),
  Schema.makeFilter(
    (observation) =>
      observation.gitIntegrationAnchor === undefined ||
      (observation.kind === "integration" &&
        observation.result === "passed" &&
        observation.boundary === "real" &&
        observation.sourceIdentity === `commit:${observation.gitIntegrationAnchor}`),
    {
      message: "Git inclusion requires a passing real integration observation of the exact commit.",
    },
  ),
);
export type ProductReleaseObservationInput = typeof ProductReleaseObservationInput.Type;

const ProductReleaseObservation = Schema.Struct({
  observationId: Id,
  input: ProductReleaseObservationInput,
  observedBy: Id,
  observedAt: Id,
  gitIntegrationProof: Schema.optionalKey(
    Schema.Struct({
      anchorCommit: GitCommitId,
      acceptedChanges: Schema.Array(
        Schema.Struct({
          receiptId: Id,
          commitSha: GitCommitId,
          sourceDigest: Id,
          verificationVersion: Schema.optionalKey(Schema.Literal(1)),
          acceptedSourceDigest: Schema.optionalKey(Id),
        }),
      ),
    }),
  ),
});

const ProductReleaseDeliveryOutcome = Schema.Literals([
  "delivered",
  "failed",
  "notPerformed",
  "unknown",
]);
export type ProductReleaseDeliveryOutcome = typeof ProductReleaseDeliveryOutcome.Type;

const ProductReleaseDeliveryOperation = Schema.Struct({
  exceptionIds: Schema.optionalKey(IdList),
  operationId: Id,
  digest: Id,
  candidateId: Id,
  candidateDigest: Id,
  artifactIdentity: Schema.String,
  sourceIdentity: Schema.String,
  destination: Schema.String,
  operation: Schema.String,
  procedure: Schema.String,
  authorizedBy: Id,
  authorizedAt: Id,
  status: Schema.Literals([
    "authorized",
    "started",
    "unknown",
    "delivered",
    "failed",
    "notPerformed",
    "revoked",
    "superseded",
  ]),
  startedBy: Schema.NullOr(Id),
  startedAt: Schema.NullOr(Id),
  outcomes: Schema.Array(
    Schema.Struct({
      sequence: NonNegativeInt,
      outcome: ProductReleaseDeliveryOutcome,
      observationSummary: Schema.String,
      limitations: Schema.String,
      remoteIdentity: Schema.NullOr(Schema.String),
      observedBy: Id,
      observedAt: Id,
    }),
  ),
});
export type ProductReleaseDeliveryOperation = typeof ProductReleaseDeliveryOperation.Type;

export const ProductReleaseException = Schema.Struct({
  exceptionId: Id,
  digest: Id,
  candidateId: Id,
  candidateDigest: Id,
  baselineId: Id,
  baselineDigest: Id,
  requirementId: Id,
  criterionId: Id,
  operation: Schema.String,
  reason: Schema.String,
  consequences: Schema.String,
  owner: Schema.String,
  revisitCondition: Schema.String,
  compensatingMeasures: Schema.optional(Schema.String),
  authorizedBy: Id,
  authorizedSession: Id,
  authorizedAt: Id,
  revokedBy: Schema.optional(Id),
  revokedSession: Schema.optional(Id),
  revokedAt: Schema.optional(Id),
});
export type ProductReleaseException = typeof ProductReleaseException.Type;

const ProductReleaseCandidate = Schema.Struct({
  nativeCheckReceipts: Schema.optionalKey(
    Schema.Array(ProductReleaseNativeCheckReceipt).check(Schema.isMaxLength(100)),
  ),
  deliveryConstraintsReady: Schema.optionalKey(Schema.Boolean),
  requiredExceptionCriterionIds: Schema.optionalKey(IdList),
  releaseExceptions: Schema.optionalKey(Schema.Array(ProductReleaseException)),
  accessDependencies: Schema.optionalKey(Schema.Array(ProductReleaseAccessDependency)),
  candidateId: Id,
  digest: Id,
  baselineId: Id,
  baselineDigest: Id,
  baselineCurrent: Schema.Boolean,
  content: ProductReleaseContent,
  approvedBy: Id,
  approvedAt: Id,
  observations: Schema.Array(ProductReleaseObservation),
  preDeliveryReady: Schema.Boolean,
  integrationVerified: Schema.Boolean,
  deliveryObserved: Schema.Boolean,
  scopeVerified: Schema.Boolean,
  remainingCapabilityIds: IdList,
  blockers: Schema.Array(Schema.String),
});
export type ProductReleaseCandidate = typeof ProductReleaseCandidate.Type;

const ProductReleaseCandidateHistoryEntry = Schema.Struct({
  candidateId: Id,
  digest: Id,
  baselineId: Id,
  baselineDigest: Id,
  title: Schema.String,
  artifactIdentity: Schema.String,
  sourceIdentity: Schema.String,
  destination: Schema.String,
  approvedBy: Id,
  approvedAt: Id,
  historicalOnly: Schema.Literal(true),
});
export type ProductReleaseCandidateHistoryEntry = typeof ProductReleaseCandidateHistoryEntry.Type;

const ProductReleaseCandidateHistory = Schema.Struct({
  candidates: Schema.Array(ProductReleaseCandidateHistoryEntry),
  truncated: Schema.Boolean,
});
export type ProductReleaseCandidateHistory = typeof ProductReleaseCandidateHistory.Type;

export const RequirementTraceStatus = Schema.Literals([
  "missingCandidate",
  "outsideCandidate",
  "missingCriterion",
  "pending",
  "unverified",
  "stale",
  "verified",
]);
export type RequirementTraceStatus = typeof RequirementTraceStatus.Type;
export const ProductRequirementPlanTraceGapKind = Schema.Literals([
  "missingCurrentPlanApproval",
  "stalePlanApproval",
  "staleProductGovernance",
  "unavailableAuthoredPlan",
  "authoredPlanIdentityMismatch",
  "invalidOutcomeCoverage",
  "missingOperativeTask",
  "missingOperativeCriterion",
]);
export type ProductRequirementPlanTraceGapKind = typeof ProductRequirementPlanTraceGapKind.Type;

export const RequirementTraceRow = Schema.Struct({
  decisionLinks: Schema.optionalKey(
    Schema.Array(
      Schema.Struct({
        ...ProductRequirementDecisionLink.fields,
        status: Schema.Literals(["accepted", "open", "unavailable"]),
      }),
    ),
  ),
  requirementId: Id,
  capabilityId: Id,
  designArtifactIds: IdList,
  designDependencyArtifactIds: Schema.optionalKey(IdList.check(Schema.isMaxLength(100))),
  designDependenciesOmitted: Schema.optionalKey(Schema.Boolean),
  work: Schema.Array(
    Schema.Struct({
      cardId: Id,
      planApprovalId: Schema.NullOr(Id),
      planOutcomeRefs: Schema.optionalKey(
        Schema.Array(
          Schema.Struct({
            outcomeId: Id,
            criterionIds: IdList.check(Schema.isMaxLength(128)),
            taskIds: IdList.check(Schema.isMaxLength(128)),
          }),
        ).check(Schema.isMaxLength(8)),
      ),
      planTraceGaps: Schema.optionalKey(
        Schema.Array(
          Schema.Struct({
            kind: ProductRequirementPlanTraceGapKind,
            targetId: Schema.optionalKey(Id),
          }),
        ).check(Schema.isMaxLength(16)),
      ),
      planCriterionRefs: Schema.Array(
        Schema.Struct({
          taskId: Id,
          criterionId: Id,
          checkIds: Schema.optionalKey(IdList.check(Schema.isMaxLength(8))),
        }),
      ),
      truncated: Schema.Boolean,
    }),
  ),
  workTruncated: Schema.Boolean,
  release: Schema.Struct({
    status: RequirementTraceStatus,
    candidateId: Schema.NullOr(Id),
    criteria: Schema.Array(
      Schema.Struct({
        criterionId: Id,
        observationId: Schema.NullOr(Id),
        status: RequirementTraceStatus,
      }),
    ),
  }),
});
export type RequirementTraceRow = typeof RequirementTraceRow.Type;
export const RequirementTraceCursor = Schema.Struct({ baselineId: Id, afterRequirementId: Id });
export type RequirementTraceCursor = typeof RequirementTraceCursor.Type;
export const WorkflowBoardGetRequirementTracePageInput = Schema.Struct({
  projectId: ProjectId,
  expectedBaselineId: Id,
  afterRequirementId: Id,
});
export type WorkflowBoardGetRequirementTracePageInput =
  typeof WorkflowBoardGetRequirementTracePageInput.Type;
export const RequirementTraceability = Schema.Struct({
  nextCursor: Schema.optionalKey(RequirementTraceCursor),
  rows: Schema.Array(RequirementTraceRow),
  truncated: Schema.Boolean,
  designTruncated: Schema.Boolean,
});
export type RequirementTraceability = typeof RequirementTraceability.Type;

const ProductTargetCompletion = Schema.Struct({
  requirementTraceability: Schema.optionalKey(RequirementTraceability),
  evidenceCandidateIds: Schema.optionalKey(IdList),
  evidenceTruncated: Schema.optionalKey(Schema.Boolean),
  status: Schema.Literals(["incomplete", "complete"]),
  baselineId: Id,
  baselineDigest: Id,
  candidateId: Schema.NullOr(Id),
  acceptedCapabilityCount: NonNegativeInt,
  deliveredCapabilityIds: IdList,
  verifiedCapabilityIds: IdList,
  remainingCapabilityIds: IdList,
  previousBaselineId: Schema.NullOr(Id),
  addedCapabilityIds: IdList,
  removedCapabilityIds: IdList,
  finishConditions: Schema.Array(
    Schema.Struct({
      id: Id,
      statement: Schema.String,
      status: Schema.Literals(["missingCriterion", "pending", "unverified", "verified"]),
      observationId: Schema.NullOr(Id),
    }),
  ),
});
export type ProductTargetCompletion = typeof ProductTargetCompletion.Type;

export const ProductReleaseSnapshot = Schema.Struct({
  projectId: ProjectId,
  revision: NonNegativeInt,
  currentBaselineId: Schema.NullOr(Id),
  currentCandidate: Schema.NullOr(ProductReleaseCandidate),
  candidateHistory: Schema.optionalKey(ProductReleaseCandidateHistory),
  targetCompletion: Schema.optionalKey(ProductTargetCompletion),
  deliveryOperations: Schema.optionalKey(Schema.Array(ProductReleaseDeliveryOperation)),
  unresolvedNativeCheckClaims: Schema.optionalKey(
    Schema.Array(
      Schema.Struct({
        receiptId: Id,
        candidateId: Id,
        criterionId: Id,
        sourceIdentity: Id,
        claimedAt: IsoDateTime,
      }),
    ).check(Schema.isMaxLength(20)),
  ),
  unresolvedNativeCheckClaimsTruncated: Schema.optionalKey(Schema.Boolean),
  eligibleAcceptedChanges: Schema.Array(
    Schema.Struct({ id: Id, cardId: Id, title: Schema.String, sourceDigest: Id }),
  ),
});
export type ProductReleaseSnapshot = typeof ProductReleaseSnapshot.Type;

export const ProductReleaseCommandInput = Schema.Struct({
  projectId: ProjectId,
  commandId: Id,
  expectedRevision: NonNegativeInt,
  expectedBaselineId: Schema.NullOr(Id),
  action: Schema.Union([
    Schema.Struct({
      type: Schema.Literal("authorizeException"),
      candidateId: Id,
      candidateDigest: Id,
      requirementId: Id,
      criterionId: Id,
      operation: Schema.String,
      reason: Schema.String,
      consequences: Schema.String,
      owner: Schema.String,
      revisitCondition: Schema.String,
      compensatingMeasures: Schema.optional(Schema.NullOr(Schema.String)),
    }),
    Schema.Struct({
      type: Schema.Literal("revokeException"),
      exceptionId: Id,
      exceptionDigest: Id,
    }),
    Schema.Struct({ type: Schema.Literal("createCandidate"), content: ProductReleaseContent }),
    Schema.Struct({
      type: Schema.Literal("recordObservation"),
      candidateId: Id,
      candidateDigest: Id,
      observation: ProductReleaseObservationInput,
    }),
    Schema.Struct({
      type: Schema.Literal("authorizeDelivery"),
      candidateId: Id,
      candidateDigest: Id,
      operation: Schema.String,
      procedure: Schema.String,
    }),
    Schema.Struct({ type: Schema.Literal("startDelivery"), operationId: Id, operationDigest: Id }),
    Schema.Struct({ type: Schema.Literal("revokeDelivery"), operationId: Id, operationDigest: Id }),
    Schema.Struct({
      type: Schema.Literal("recordDeliveryOutcome"),
      operationId: Id,
      operationDigest: Id,
      outcome: ProductReleaseDeliveryOutcome,
      artifactIdentity: Schema.String,
      sourceIdentity: Schema.String,
      destination: Schema.String,
      procedure: Schema.String,
      observationSummary: Schema.String,
      limitations: Schema.String,
      remoteIdentity: Schema.NullOr(Schema.String),
    }),
  ]),
});
export type ProductReleaseCommandInput = typeof ProductReleaseCommandInput.Type;
