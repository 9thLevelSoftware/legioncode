import * as Schema from "effect/Schema";

import {
  EnvironmentId,
  NonNegativeInt,
  PositiveInt,
  ProjectId,
  TrimmedNonEmptyString,
} from "./baseSchemas.ts";
import { WorkflowCardId } from "./workflowBoard.ts";

const Id = TrimmedNonEmptyString;
const ExecutionObjectiveControlStatus = Schema.Literals(["running", "paused", "cancelled"]);
const ObjectiveReviewTarget = Schema.Struct({ cardId: WorkflowCardId });
const ObjectiveReviewProjection = Schema.Struct({
  cardId: WorkflowCardId,
  approvalId: Id,
  reviewId: Schema.optional(Id),
});
export type ObjectiveReviewProjection = typeof ObjectiveReviewProjection.Type;
const ReleaseCheckCriterionIds = Schema.NonEmptyArray(Id).check(
  Schema.isMaxLength(8),
  Schema.makeFilter((ids) => new Set(ids).size === ids.length, {
    message: "Release Check criteria must be distinct.",
  }),
);

export const ExecutionObjectiveProjection = Schema.Struct({
  objectiveId: Id,
  projectId: ProjectId,
  environmentId: EnvironmentId,
  baselineId: Schema.NullOr(Id),
  actor: Id,
  tasks: Schema.Array(
    Schema.Struct({ cardId: WorkflowCardId, taskId: Id, contractDigest: Id, approvalId: Id }),
  ),
  maxDispatches: PositiveInt,
  revision: NonNegativeInt,
  status: Schema.Literals(["running", "paused", "blocked", "executionComplete", "cancelled"]),
  blocker: Schema.NullOr(Schema.String),
  verification: Schema.optional(
    Schema.Struct({
      cardId: WorkflowCardId,
      checkId: Id,
      approvalId: Id,
      automatic: Schema.optional(Schema.Boolean),
      receiptId: Schema.optional(Id),
    }),
  ),
  review: Schema.optional(ObjectiveReviewProjection),
  pendingReviews: Schema.optional(Schema.Array(ObjectiveReviewProjection)),
  completedReviews: Schema.optional(Schema.Array(ObjectiveReviewProjection)),
  waitForChangeAcceptance: Schema.optional(Schema.Boolean),
  acceptedChanges: Schema.optional(
    Schema.Array(
      Schema.Struct({
        cardId: WorkflowCardId,
        approvalId: Id,
        receiptId: Id,
        snapshotDigest: Id,
      }),
    ).check(Schema.isMaxLength(20)),
  ),
  releaseIntegration: Schema.optional(
    Schema.Struct({
      candidateId: Id,
      candidateDigest: Id,
      sourceIdentity: Id,
      receiptIds: Schema.Array(Id).check(Schema.isMaxLength(20)),
      phase: Schema.Literals(["pending", "recorded"]),
      observationId: Schema.optional(Schema.NullOr(Id)),
    }),
  ),
  releaseChecks: Schema.optionalKey(
    Schema.Struct({
      candidateId: Id,
      candidateDigest: Id,
      sourceIdentity: Id,
      integrationObservationId: Id,
      criterionIds: ReleaseCheckCriterionIds,
      cursor: NonNegativeInt,
      canReauthorize: Schema.optionalKey(Schema.Boolean),
      targets: Schema.Array(
        Schema.Struct({
          criterionId: Id,
          phase: Schema.Literals(["pending", "recorded"]),
          receiptId: Schema.NullOr(Id),
          observationId: Schema.NullOr(Id),
        }),
      ).check(Schema.isMaxLength(8)),
    }),
  ),
});
export type ExecutionObjectiveProjection = typeof ExecutionObjectiveProjection.Type;

export const ExecutionObjectiveCommandInput = Schema.Struct({
  projectId: ProjectId,
  action: Schema.Union([
    Schema.Struct({
      type: Schema.Literal("authorize"),
      objectiveId: Id,
      cardIds: Schema.Array(WorkflowCardId),
      maxDispatches: PositiveInt,
      verification: Schema.optional(
        Schema.Struct({
          cardId: WorkflowCardId,
          checkId: Id,
          automatic: Schema.optional(Schema.Boolean),
        }),
      ),
      review: Schema.optional(ObjectiveReviewTarget),
      reviews: Schema.optional(
        Schema.NonEmptyArray(ObjectiveReviewTarget).check(Schema.isMaxLength(20)),
      ),
      waitForChangeAcceptance: Schema.optional(Schema.Boolean),
    }).check(
      Schema.makeFilter(
        (action) => {
          const reviews = action.reviews;
          if (reviews === undefined) return true;
          const cardIds = new Set(action.cardIds);
          return (
            action.review === undefined &&
            new Set(reviews.map((row) => row.cardId)).size === reviews.length &&
            reviews.every((row) => cardIds.has(row.cardId))
          );
        },
        { message: "Review targets must be distinct cards selected for this objective." },
      ),
    ),
    Schema.Struct({
      type: Schema.Literal("setStatus"),
      objectiveId: Id,
      expectedRevision: NonNegativeInt,
      status: ExecutionObjectiveControlStatus,
    }),
    Schema.Struct({
      type: Schema.Literal("bindReleaseIntegration"),
      objectiveId: Id,
      expectedRevision: NonNegativeInt,
      expectedReleaseRevision: NonNegativeInt,
      candidateId: Id,
      candidateDigest: Id,
    }),
    Schema.Struct({
      type: Schema.Literal("bindReleaseChecks"),
      objectiveId: Id,
      expectedRevision: NonNegativeInt,
      expectedReleaseRevision: NonNegativeInt,
      candidateId: Id,
      candidateDigest: Id,
      criterionIds: ReleaseCheckCriterionIds,
    }),
  ]),
});
export type ExecutionObjectiveCommandInput = typeof ExecutionObjectiveCommandInput.Type;
