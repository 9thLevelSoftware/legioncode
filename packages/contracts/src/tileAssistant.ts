import * as Schema from "effect/Schema";

import { NonNegativeInt, ProjectId, TrimmedNonEmptyString } from "./baseSchemas.ts";
import { ModelSelection } from "./modelSelection.ts";
import { WorkflowBoardStage, WorkflowCardDetail } from "./workflowBoard.ts";
import { ProductTargetSnapshot } from "./workflowBoardProduct.ts";
import { ProductDesignSnapshot } from "./workflowBoardDesign.ts";

export const TileRef = Schema.Struct({
  kind: TrimmedNonEmptyString,
  id: TrimmedNonEmptyString,
  cardId: Schema.optionalKey(TrimmedNonEmptyString),
});
export type TileRef = typeof TileRef.Type;

export const TileOperation = Schema.Struct({
  op: Schema.Literals(["create", "edit", "connect", "disconnect"]),
  target: TileRef,
  source: Schema.optionalKey(TileRef),
  relation: Schema.optionalKey(TrimmedNonEmptyString),
  fields: Schema.optionalKey(Schema.Record(Schema.String, Schema.Unknown)),
  reason: Schema.String,
});
export type TileOperation = typeof TileOperation.Type;

export const TileProposal = Schema.Struct({
  summary: Schema.String,
  operations: Schema.Array(TileOperation),
  revision: TrimmedNonEmptyString,
  limitations: Schema.Array(Schema.String),
  nodeCount: NonNegativeInt,
  edgeCount: NonNegativeInt,
  isolatedCount: NonNegativeInt,
});
export type TileProposal = typeof TileProposal.Type;

const TileRequestFields = {
  projectId: ProjectId,
  requestId: TrimmedNonEmptyString,
  stage: WorkflowBoardStage,
  tile: TileRef,
  label: Schema.String,
  drafts: Schema.Record(Schema.String, Schema.Unknown),
};

export const TileProposeInput = Schema.Struct({
  ...TileRequestFields,
  modelSelection: ModelSelection,
  messages: Schema.Array(Schema.String),
  previous: Schema.optionalKey(TileProposal),
});
export type TileProposeInput = typeof TileProposeInput.Type;

export const TileValidateInput = Schema.Struct({
  ...TileRequestFields,
  proposal: TileProposal,
});
export type TileValidateInput = typeof TileValidateInput.Type;

export const TileValidation = Schema.Struct({
  cards: Schema.Array(WorkflowCardDetail),
  product: Schema.optionalKey(ProductTargetSnapshot),
  design: Schema.optionalKey(ProductDesignSnapshot),
});
export type TileValidation = typeof TileValidation.Type;

export const TileCancelInput = Schema.Struct({
  projectId: ProjectId,
  requestId: TrimmedNonEmptyString,
});
export type TileCancelInput = typeof TileCancelInput.Type;
export const TileCancelResult = Schema.Struct({ cancelled: Schema.Boolean });

export class TileAssistantError extends Schema.TaggedError<TileAssistantError>()(
  "TileAssistantError",
  {
    code: Schema.Literals([
      "invalid_input",
      "provider_failed",
      "stale_context",
      "cancelled",
      "internal_error",
    ]),
    message: Schema.String,
  },
) {}
