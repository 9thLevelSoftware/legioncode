import * as Schema from "effect/Schema";
import { NonNegativeInt } from "./baseSchemas.ts";
import {
  WorkflowBoardPreparationArtifact,
  WorkflowBoardPreparationObligations,
  WorkflowBoardPreparationReadiness,
} from "./workflowBoardPreparation.ts";

export const WorkflowBoardCliNativePreparationProposal = Schema.Struct({
  source: Schema.Struct({
    path: Schema.String,
    digest: Schema.String,
    schemaVersion: Schema.String,
    assessmentSchemaVersion: Schema.String,
    policyVersion: NonNegativeInt,
    specId: Schema.String,
    inputFingerprint: Schema.String,
    predecessorSpecId: Schema.NullOr(Schema.String),
  }),
  artifactIdentityRule: Schema.String,
  specPreparationObligations: Schema.NullOr(WorkflowBoardPreparationObligations),
  planPreparationArtifacts: Schema.Array(WorkflowBoardPreparationArtifact),
  specReadiness: Schema.NullOr(WorkflowBoardPreparationReadiness),
  planReadiness: Schema.NullOr(WorkflowBoardPreparationReadiness),
  knowledgeSources: Schema.Array(Schema.Struct({ path: Schema.String, digest: Schema.String })),
  diagnostics: Schema.Array(
    Schema.Struct({ field: Schema.String, code: Schema.String, message: Schema.String }),
  ),
  requiresNativeApproval: Schema.Literal(true),
});
export type WorkflowBoardCliNativePreparationProposal =
  typeof WorkflowBoardCliNativePreparationProposal.Type;
