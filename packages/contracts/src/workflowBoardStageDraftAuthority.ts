import * as Schema from "effect/Schema";

import { PositiveInt, ProjectId, ThreadId, TrimmedNonEmptyString } from "./baseSchemas.ts";
import { WorkflowBoardApprovalId, WorkflowCardId } from "./workflowBoard.ts";

const StageRun = {
  projectId: ProjectId,
  cardId: WorkflowCardId,
  stageRunId: TrimmedNonEmptyString,
  threadId: ThreadId,
};

export const WorkflowBoardStageDraftAuthorizationInput = Schema.Union([
  Schema.Struct({
    ...StageRun,
    expectedRevision: PositiveInt,
    stage: Schema.optional(Schema.Literal("spec")),
  }),
  Schema.Struct({
    ...StageRun,
    expectedRevision: PositiveInt,
    stage: Schema.Literal("plan"),
    expectedSpecDigest: TrimmedNonEmptyString,
  }),
]);
export type WorkflowBoardStageDraftAuthorizationInput =
  typeof WorkflowBoardStageDraftAuthorizationInput.Type;

export const WorkflowBoardStageDraftAuthorization = Schema.Struct({
  ...StageRun,
  stage: Schema.optional(Schema.Literals(["spec", "plan"])),
  specApprovalId: Schema.optional(Schema.NullOr(WorkflowBoardApprovalId)),
  specDigest: Schema.optional(Schema.NullOr(TrimmedNonEmptyString)),
  authorizationId: Schema.NullOr(TrimmedNonEmptyString),
  status: Schema.Literals(["authorized", "revoked", "unavailable"]),
  allowedProposalKinds: Schema.Array(Schema.Literals(["spec", "challenge", "plan"])),
  expiresAt: Schema.NullOr(TrimmedNonEmptyString),
  requiresFreshTurn: Schema.Boolean,
});
export type WorkflowBoardStageDraftAuthorization = typeof WorkflowBoardStageDraftAuthorization.Type;
