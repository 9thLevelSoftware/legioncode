import * as Schema from "effect/Schema";

import { NonNegativeInt, ProjectId, TrimmedNonEmptyString } from "./baseSchemas.ts";

export const ProductIntegrationRefPreviewInput = Schema.Struct({
  projectId: ProjectId,
  candidateId: TrimmedNonEmptyString,
});
export type ProductIntegrationRefPreviewInput = typeof ProductIntegrationRefPreviewInput.Type;

const ProductIntegrationRefAuthority = Schema.Struct({
  releaseRevision: NonNegativeInt,
  candidateId: TrimmedNonEmptyString,
  candidateDigest: TrimmedNonEmptyString,
  baselineId: TrimmedNonEmptyString,
  baselineDigest: TrimmedNonEmptyString,
  evidenceDigest: TrimmedNonEmptyString,
});

export const ProductIntegrationRefSubject = Schema.Struct({
  authority: ProductIntegrationRefAuthority,
  repositoryDigest: TrimmedNonEmptyString,
  checkoutDigest: TrimmedNonEmptyString,
  sourceDigest: TrimmedNonEmptyString,
  gitRunnerDigest: TrimmedNonEmptyString,
  targetRef: TrimmedNonEmptyString,
  expectedOldCommit: Schema.NullOr(TrimmedNonEmptyString),
  desiredCommit: TrimmedNonEmptyString,
});
export type ProductIntegrationRefSubject = typeof ProductIntegrationRefSubject.Type;

export const ProductAdvanceIntegrationRefInput = Schema.Struct({
  projectId: ProjectId,
  commandId: TrimmedNonEmptyString,
  subject: ProductIntegrationRefSubject,
});
export type ProductAdvanceIntegrationRefInput = typeof ProductAdvanceIntegrationRefInput.Type;

const ProductIntegrationRefPhase = Schema.Literals([
  "claimed",
  "advanced",
  "refChanged",
  "unavailable",
  "inDoubt",
  "reconciled",
]);

export const ProductIntegrationRefReceipt = Schema.Struct({
  claimId: TrimmedNonEmptyString,
  receiptDigest: TrimmedNonEmptyString,
  subject: ProductIntegrationRefSubject,
  phase: ProductIntegrationRefPhase,
  observedCommit: Schema.NullOr(TrimmedNonEmptyString),
  note: Schema.NullOr(TrimmedNonEmptyString),
  claimedAt: TrimmedNonEmptyString,
  settledAt: Schema.NullOr(TrimmedNonEmptyString),
});
export type ProductIntegrationRefReceipt = typeof ProductIntegrationRefReceipt.Type;

export const ProductIntegrationRefPreview = Schema.Struct({
  subject: ProductIntegrationRefSubject,
  canAdvance: Schema.Boolean,
  targetState: Schema.optional(Schema.Literals(["canAdvance", "current", "diverged", "unknown"])),
  currentClaim: Schema.NullOr(ProductIntegrationRefReceipt),
  latestReceipt: Schema.NullOr(ProductIntegrationRefReceipt),
});
export type ProductIntegrationRefPreview = typeof ProductIntegrationRefPreview.Type;

export const ProductIntegrationRefRecoveryInput = Schema.Struct({
  projectId: ProjectId,
});
export type ProductIntegrationRefRecoveryInput = typeof ProductIntegrationRefRecoveryInput.Type;

export const ProductIntegrationRefHistory = Schema.Struct({
  schemaVersion: TrimmedNonEmptyString,
  historicalOnly: Schema.Literal(true),
  observationBoundary: TrimmedNonEmptyString,
  restoredAuthority: Schema.Literal("none"),
  omitted: Schema.Array(TrimmedNonEmptyString),
  receipts: Schema.Array(
    Schema.Struct({
      sourceProjectId: TrimmedNonEmptyString,
      claimId: TrimmedNonEmptyString,
      receiptDigest: TrimmedNonEmptyString,
      subject: ProductIntegrationRefSubject,
      phase: ProductIntegrationRefPhase,
      observedCommit: Schema.NullOr(TrimmedNonEmptyString),
      claimedAt: TrimmedNonEmptyString,
      settledAt: Schema.NullOr(TrimmedNonEmptyString),
      noteDigest: Schema.NullOr(TrimmedNonEmptyString),
    }),
  ),
  reconciliations: Schema.Array(
    Schema.Struct({
      sourceProjectId: TrimmedNonEmptyString,
      claimId: TrimmedNonEmptyString,
      reconciliationDigest: TrimmedNonEmptyString,
      priorReceiptDigest: TrimmedNonEmptyString,
      receiptDigest: TrimmedNonEmptyString,
      priorPhase: ProductIntegrationRefPhase,
      observedCommit: TrimmedNonEmptyString,
      observedBy: TrimmedNonEmptyString,
      observedAt: TrimmedNonEmptyString,
      noteDigest: TrimmedNonEmptyString,
    }),
  ),
  digest: TrimmedNonEmptyString,
});
export type ProductIntegrationRefHistory = typeof ProductIntegrationRefHistory.Type;

export const ProductIntegrationRefRecovery = Schema.Struct({
  unresolved: Schema.Array(ProductIntegrationRefReceipt),
  truncated: Schema.Boolean,
  recentlyReconciled: Schema.optional(Schema.Array(ProductIntegrationRefReceipt)),
  integrationRefHistory: Schema.optional(ProductIntegrationRefHistory),
});
export type ProductIntegrationRefRecovery = typeof ProductIntegrationRefRecovery.Type;

export const ProductIntegrationRefReconcileInput = Schema.Struct({
  projectId: ProjectId,
  claimId: TrimmedNonEmptyString,
  expectedReceiptDigest: TrimmedNonEmptyString,
});
export type ProductIntegrationRefReconcileInput = typeof ProductIntegrationRefReconcileInput.Type;

export const ProductIntegrationRefSettlement = Schema.Struct({
  receipt: ProductIntegrationRefReceipt,
  observation: Schema.Literals(["desired", "different", "missing", "unavailable"]),
  observedCommit: Schema.NullOr(TrimmedNonEmptyString),
});
export type ProductIntegrationRefSettlement = typeof ProductIntegrationRefSettlement.Type;
