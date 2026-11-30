import * as Schema from "effect/Schema";
import { PositiveInt, ProjectId, TrimmedNonEmptyString } from "./baseSchemas.ts";
import { WorkflowCardId } from "./workflowBoard.ts";

const encoder = new TextEncoder();
const DecisionRevisionDigest = Schema.String.check(Schema.isPattern(/^sha256:[0-9a-f]{64}$/));
const DecisionRevisionId = TrimmedNonEmptyString.check(
  Schema.makeFilter((value) => encoder.encode(value).byteLength <= 128),
);
const DecisionRevisionAnswer = TrimmedNonEmptyString.check(
  Schema.makeFilter((value) => encoder.encode(value).byteLength <= 64 * 1024),
);
const DecisionRevisionReason = TrimmedNonEmptyString.check(
  Schema.makeFilter((value) => encoder.encode(value).byteLength <= 4 * 1024),
);

const Scope = { projectId: ProjectId, cardId: WorkflowCardId, decisionId: DecisionRevisionId };

export const WorkflowBoardPreviewDecisionRevisionInput = Schema.Struct({
  ...Scope,
  proposedAnswer: DecisionRevisionAnswer,
  reason: DecisionRevisionReason,
});
export type WorkflowBoardPreviewDecisionRevisionInput =
  typeof WorkflowBoardPreviewDecisionRevisionInput.Type;

export const WorkflowBoardDecisionRevisionSubject = Schema.Struct({
  ...WorkflowBoardPreviewDecisionRevisionInput.fields,
  schemaVersion: Schema.Literal(1),
  expectedRevision: PositiveInt,
  acceptedBaselineId: TrimmedNonEmptyString,
  acceptedBaselineDigest: DecisionRevisionDigest,
  previousAnswer: TrimmedNonEmptyString,
  sourceBindingDigest: DecisionRevisionDigest,
  affectedWork: Schema.Array(
    Schema.Struct({
      cardId: WorkflowCardId,
      revision: PositiveInt,
      planDigest: Schema.NullOr(TrimmedNonEmptyString),
      approvalIds: Schema.Array(TrimmedNonEmptyString),
    }),
  ).check(Schema.isMinLength(1), Schema.isMaxLength(128)),
  impactDigest: DecisionRevisionDigest,
  proposalDigest: DecisionRevisionDigest,
}).check(
  Schema.makeFilter(
    (subject) =>
      subject.previousAnswer !== subject.proposedAnswer &&
      new Set(subject.affectedWork.map(({ cardId }) => cardId)).size ===
        subject.affectedWork.length &&
      encoder.encode(JSON.stringify(subject)).byteLength <= 256 * 1024,
  ),
);
export type WorkflowBoardDecisionRevisionSubject = typeof WorkflowBoardDecisionRevisionSubject.Type;

export const WorkflowBoardProposeDecisionRevisionInput = Schema.Struct({
  commandId: DecisionRevisionId,
  subject: WorkflowBoardDecisionRevisionSubject,
});
export type WorkflowBoardProposeDecisionRevisionInput =
  typeof WorkflowBoardProposeDecisionRevisionInput.Type;

export const WorkflowBoardSettleDecisionRevisionInput = Schema.Struct({
  projectId: ProjectId,
  cardId: WorkflowCardId,
  proposalId: DecisionRevisionId,
  expectedProposalDigest: DecisionRevisionDigest,
  commandId: DecisionRevisionId,
});
export type WorkflowBoardSettleDecisionRevisionInput =
  typeof WorkflowBoardSettleDecisionRevisionInput.Type;

export const WorkflowBoardDecisionRevisionReceipt = Schema.Struct({
  proposalId: DecisionRevisionId,
  subject: WorkflowBoardDecisionRevisionSubject,
  status: Schema.Literals(["pending", "accepted", "withdrawn"]),
  proposedBy: TrimmedNonEmptyString,
  proposedAt: TrimmedNonEmptyString,
  settledBy: Schema.NullOr(TrimmedNonEmptyString),
  settledAt: Schema.NullOr(TrimmedNonEmptyString),
  acceptedRevision: Schema.NullOr(PositiveInt),
}).check(
  Schema.makeFilter(({ status, settledBy, settledAt, acceptedRevision }) =>
    status === "pending"
      ? settledBy === null && settledAt === null && acceptedRevision === null
      : settledBy !== null &&
        settledAt !== null &&
        (status === "accepted") === (acceptedRevision !== null),
  ),
);
export type WorkflowBoardDecisionRevisionReceipt = typeof WorkflowBoardDecisionRevisionReceipt.Type;

export const WorkflowBoardDecisionRevisionHistoryInput = Schema.Struct(Scope);
export type WorkflowBoardDecisionRevisionHistoryInput =
  typeof WorkflowBoardDecisionRevisionHistoryInput.Type;

export const WorkflowBoardDecisionRevisionHistory = Schema.Struct({
  receipts: Schema.Array(WorkflowBoardDecisionRevisionReceipt).check(Schema.isMaxLength(20)),
  truncated: Schema.Boolean,
  requiresImpactReview: Schema.Boolean,
});
export type WorkflowBoardDecisionRevisionHistory = typeof WorkflowBoardDecisionRevisionHistory.Type;
