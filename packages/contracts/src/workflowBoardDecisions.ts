import * as Schema from "effect/Schema";

import { IsoDateTime, NonNegativeInt, ProjectId, TrimmedNonEmptyString } from "./baseSchemas.ts";
import { WorkflowBoardStage, WorkflowCardId } from "./workflowBoard.ts";
import {
  WorkflowBoardExplorationDecision,
  WorkflowBoardExplorationDecisionStatus,
} from "./workflowBoardPlanning.ts";

export const WorkflowBoardListDecisionsCursor = Schema.Struct({
  updatedAt: IsoDateTime,
  cardId: WorkflowCardId,
  decisionId: TrimmedNonEmptyString,
});
export type WorkflowBoardListDecisionsCursor = typeof WorkflowBoardListDecisionsCursor.Type;

export const WorkflowBoardListDecisionsInput = Schema.Struct({
  projectId: ProjectId,
  status: WorkflowBoardExplorationDecisionStatus,
  cursor: Schema.optionalKey(WorkflowBoardListDecisionsCursor),
});
export type WorkflowBoardListDecisionsInput = typeof WorkflowBoardListDecisionsInput.Type;

export const WorkflowBoardProjectDecision = Schema.Struct({
  cardId: WorkflowCardId,
  cardTitle: Schema.String,
  stage: WorkflowBoardStage,
  decision: WorkflowBoardExplorationDecision,
});
export type WorkflowBoardProjectDecision = typeof WorkflowBoardProjectDecision.Type;

export const WorkflowBoardListDecisionsResult = Schema.Struct({
  decisions: Schema.Array(WorkflowBoardProjectDecision),
  nextCursor: Schema.optionalKey(WorkflowBoardListDecisionsCursor),
});
export type WorkflowBoardListDecisionsResult = typeof WorkflowBoardListDecisionsResult.Type;

export const WorkflowDecisionDelegationAction = Schema.Union([
  Schema.Struct({
    type: Schema.Literal("grant"),
    cardId: WorkflowCardId,
    decisionId: TrimmedNonEmptyString,
    expectedRevision: NonNegativeInt,
    expectedRecommendation: Schema.String.check(
      Schema.makeFilter((value) => value.trim().length > 0, {
        message: "A recorded recommendation is required.",
      }),
    ),
    stageRunId: TrimmedNonEmptyString,
    granteeSessionId: TrimmedNonEmptyString,
    expiresAt: Schema.optional(Schema.NullOr(Schema.String)),
  }),
  Schema.Struct({
    type: Schema.Literal("revoke"),
    cardId: WorkflowCardId,
    grantId: TrimmedNonEmptyString,
    grantVersion: NonNegativeInt,
  }),
]);
export type WorkflowDecisionDelegationAction = typeof WorkflowDecisionDelegationAction.Type;
export const WorkflowDecisionDelegation = Schema.Struct({
  grantId: Schema.String,
  grantVersion: NonNegativeInt,
  cardId: WorkflowCardId,
  decisionId: Schema.String,
  cardRevision: NonNegativeInt,
  frozenAnswer: Schema.String,
  grantedBy: Schema.String,
  grantorSessionId: Schema.String,
  granteeSubject: Schema.String,
  granteeSessionId: Schema.String,
  stageRunId: Schema.String,
  threadId: Schema.String,
  grantedAt: Schema.String,
  expiresAt: Schema.NullOr(Schema.String),
  revokedAt: Schema.NullOr(Schema.String),
  consumedAt: Schema.NullOr(Schema.String),
});
export type WorkflowDecisionDelegation = typeof WorkflowDecisionDelegation.Type;
export const WorkflowDecisionDelegationsInput = Schema.Struct({
  cardId: WorkflowCardId,
  stageRunId: TrimmedNonEmptyString,
});
export type WorkflowDecisionDelegationsInput = typeof WorkflowDecisionDelegationsInput.Type;
export const WorkflowDecisionEligibleSession = Schema.Struct({
  sessionId: Schema.String,
  label: Schema.NullOr(Schema.String),
});
export type WorkflowDecisionEligibleSession = typeof WorkflowDecisionEligibleSession.Type;
export const WorkflowDecisionDelegationStatus = Schema.Literals([
  "pending",
  "revoked",
  "used",
  "inactive",
]);
export type WorkflowDecisionDelegationStatus = typeof WorkflowDecisionDelegationStatus.Type;
export const WorkflowDecisionDelegationEntry = Schema.Struct({
  grant: WorkflowDecisionDelegation,
  status: WorkflowDecisionDelegationStatus,
});
export type WorkflowDecisionDelegationEntry = typeof WorkflowDecisionDelegationEntry.Type;
export const WorkflowDecisionDelegations = Schema.Struct({
  cardId: WorkflowCardId,
  stageRunId: Schema.String,
  threadId: Schema.NullOr(Schema.String),
  cardRevision: NonNegativeInt,
  eligibleSessions: Schema.Array(WorkflowDecisionEligibleSession),
  sessionsTruncated: Schema.Boolean,
  grants: Schema.Array(WorkflowDecisionDelegationEntry),
  grantsTruncated: Schema.Boolean,
});
export type WorkflowDecisionDelegations = typeof WorkflowDecisionDelegations.Type;
