import * as Schema from "effect/Schema";

import { IsoDateTime, PositiveInt } from "./baseSchemas.ts";

const Identity = Schema.NonEmptyString.check(Schema.isMaxLength(1_024));

export const WorkflowBoardComponentAssuranceSelection = Schema.Struct({
  planKey: Identity,
  methodKey: Identity,
  criterionId: Identity,
  methodId: Identity,
  validatorId: Identity,
  assetEntryId: Identity,
});
export type WorkflowBoardComponentAssuranceSelection =
  typeof WorkflowBoardComponentAssuranceSelection.Type;

export const WorkflowBoardComponentAssuranceSourceSubject = Schema.Struct({
  sourceDigest: Identity,
  assuranceManifestDigest: Identity,
  specManifestDigest: Identity,
  sourcePlanPath: Identity,
  sourcePlanSha256: Identity,
  sourceMethodKey: Identity,
  sourceMethodSha256: Identity,
  criterionId: Identity,
  methodId: Identity,
  validatorId: Identity,
  assetEntryId: Identity,
  assetEntryDigest: Identity,
});
export type WorkflowBoardComponentAssuranceSourceSubject =
  typeof WorkflowBoardComponentAssuranceSourceSubject.Type;

export const WorkflowBoardComponentAssuranceRunSubject = Schema.Struct({
  bindingDigest: Identity,
  planApprovalId: Identity,
  nativePlanDigest: Identity,
  cardRevision: PositiveInt,
  methodEpoch: Identity,
  checkoutDigest: Identity,
  packetDigest: Identity,
  sourceSnapshotDigest: Identity,
});
export type WorkflowBoardComponentAssuranceRunSubject =
  typeof WorkflowBoardComponentAssuranceRunSubject.Type;
export const WorkflowBoardComponentAssurancePhase = Schema.Literals(["claimed", "settled"]);
export type WorkflowBoardComponentAssurancePhase = typeof WorkflowBoardComponentAssurancePhase.Type;
export const WorkflowBoardComponentAssuranceVerdict = Schema.Literals([
  "passed",
  "failed",
  "unavailable",
]);
export type WorkflowBoardComponentAssuranceVerdict =
  typeof WorkflowBoardComponentAssuranceVerdict.Type;
export const WorkflowBoardKnowledgeObservation = Schema.Struct({
  unitId: Identity,
  path: Identity,
  mode: Identity,
  observedFileDigest: Schema.String.check(Schema.isPattern(/^[a-f0-9]{64}$/)),
  syntaxDigest: Schema.String.check(Schema.isPattern(/^[a-f0-9]{64}$/)),
  projectionFormat: Schema.Literal("legion-knowledge-bytes/v1"),
  parserVersion: Schema.Null,
});
export const WorkflowBoardComponentAssuranceOutcome = Schema.Struct({
  knowledgeInputs: Schema.optionalKey(
    Schema.Array(WorkflowBoardKnowledgeObservation).check(Schema.isMaxLength(1)),
  ),
  result: WorkflowBoardComponentAssuranceVerdict,
  evidenceDigest: Schema.NullOr(Identity),
  note: Schema.String.check(Schema.isMaxLength(4_096)),
});
export type WorkflowBoardComponentAssuranceOutcome =
  typeof WorkflowBoardComponentAssuranceOutcome.Type;
export const WorkflowBoardComponentAssuranceReceiptView = Schema.Struct({
  claimId: Identity,
  receiptDigest: Identity,
  subject: WorkflowBoardComponentAssuranceRunSubject,
  phase: WorkflowBoardComponentAssurancePhase,
  outcome: Schema.NullOr(WorkflowBoardComponentAssuranceOutcome),
  claimedAt: IsoDateTime,
  settledAt: Schema.NullOr(IsoDateTime),
});
export type WorkflowBoardComponentAssuranceReceiptView =
  typeof WorkflowBoardComponentAssuranceReceiptView.Type;
export const WorkflowBoardComponentAssuranceCardState = Schema.Struct({
  source: WorkflowBoardComponentAssuranceSelection,
  bindingDigest: Identity,
  latestReceipt: Schema.NullOr(WorkflowBoardComponentAssuranceReceiptView),
});
export type WorkflowBoardComponentAssuranceCardState =
  typeof WorkflowBoardComponentAssuranceCardState.Type;
