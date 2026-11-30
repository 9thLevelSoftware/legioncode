import * as Schema from "effect/Schema";

import { PositiveInt, ProjectId, TrimmedNonEmptyString } from "./baseSchemas.ts";
import { WorkflowCardId } from "./workflowBoard.ts";

const RemediationScope = { projectId: ProjectId, cardId: WorkflowCardId };
const Disposition = Schema.Literals(["fixed", "dismiss", "acceptRisk", "defer"]);
const OptionalText = Schema.NullOr(TrimmedNonEmptyString);

export const WorkflowBoardGetReviewRemediationInput = Schema.Struct(RemediationScope);

export const WorkflowBoardQualifyReviewFindingInput = Schema.Struct({
  ...RemediationScope,
  expectedRevision: PositiveInt,
  commandId: TrimmedNonEmptyString,
  expectedSubjectDigest: TrimmedNonEmptyString,
  findingId: TrimmedNonEmptyString,
  disposition: Disposition,
  reason: TrimmedNonEmptyString,
  scope: TrimmedNonEmptyString,
  owner: Schema.optional(OptionalText),
  verificationReviewId: Schema.optional(OptionalText),
  checkReceiptIds: Schema.Array(TrimmedNonEmptyString),
});
export type WorkflowBoardQualifyReviewFindingInput =
  typeof WorkflowBoardQualifyReviewFindingInput.Type;

const ReviewQualification = Schema.Struct({
  qualificationId: TrimmedNonEmptyString,
  qualificationDigest: TrimmedNonEmptyString,
  findingId: TrimmedNonEmptyString,
  disposition: Disposition,
  reason: TrimmedNonEmptyString,
  scope: TrimmedNonEmptyString,
  owner: OptionalText,
  sourceDigest: TrimmedNonEmptyString,
  snapshotDigest: TrimmedNonEmptyString,
  specDigest: OptionalText,
  planDigest: OptionalText,
  tasksDigest: OptionalText,
  verificationReviewId: OptionalText,
  checkReceiptIds: Schema.Array(TrimmedNonEmptyString),
  qualifiedBy: TrimmedNonEmptyString,
  qualifiedAt: TrimmedNonEmptyString,
});

export const WorkflowBoardReviewRemediationObligation = Schema.Struct({
  findingId: TrimmedNonEmptyString,
  originReviewId: TrimmedNonEmptyString,
  originFindingDigest: TrimmedNonEmptyString,
  summary: OptionalText,
  severity: OptionalText,
  status: Schema.Literals(["pending", "recoveryPending", "qualified"]),
  reason: OptionalText,
  qualification: Schema.NullOr(ReviewQualification),
});
export type WorkflowBoardReviewRemediationObligation =
  typeof WorkflowBoardReviewRemediationObligation.Type;

export const WorkflowBoardReviewRemediationSnapshot = Schema.Struct({
  cardRevision: PositiveInt,
  subjectDigest: TrimmedNonEmptyString,
  obligations: Schema.Array(WorkflowBoardReviewRemediationObligation),
});
export type WorkflowBoardReviewRemediationSnapshot =
  typeof WorkflowBoardReviewRemediationSnapshot.Type;

export const WorkflowBoardQualifyReviewFindingResult = Schema.Struct({
  qualificationId: TrimmedNonEmptyString,
  qualificationDigest: TrimmedNonEmptyString,
  snapshot: WorkflowBoardReviewRemediationSnapshot,
});
