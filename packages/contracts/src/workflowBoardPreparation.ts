import * as Schema from "effect/Schema";
import { PositiveInt } from "./baseSchemas.ts";

export const WorkflowBoardPreparationStage = Schema.Literals([
  "context",
  "requirements",
  "user-experience",
  "functional-design",
  "architecture",
  "nfr-design",
  "infrastructure-design",
  "delivery-handoff",
]);
export const WorkflowBoardPreparationArtifactRef = Schema.Struct({
  artifactId: Schema.String,
  version: PositiveInt,
});
export const WorkflowBoardPreparationInput = Schema.Struct({
  path: Schema.String,
  digest: Schema.String,
  producer: Schema.optional(WorkflowBoardPreparationArtifactRef),
});
export const WorkflowBoardPreparationArtifact = Schema.Struct({
  id: Schema.String,
  version: PositiveInt,
  stage: WorkflowBoardPreparationStage,
  path: Schema.String,
  digest: Schema.String,
  inputs: Schema.Array(WorkflowBoardPreparationInput),
  fields: Schema.Record(Schema.String, Schema.String),
});
export type WorkflowBoardPreparationArtifact = typeof WorkflowBoardPreparationArtifact.Type;
export const WorkflowBoardPreparationArtifacts = Schema.Array(WorkflowBoardPreparationArtifact);
const WorkflowBoardPreparationKnowledgeSource = Schema.Struct({
  path: Schema.String.check(Schema.isNonEmpty(), Schema.isTrimmed()),
  digest: Schema.String.check(Schema.isPattern(/^sha256:[0-9a-f]{64}$/)),
});
export const WorkflowBoardPreparationObligations = Schema.Struct({
  schemaVersion: Schema.Literal("legioncode-preparation/v1"),
  stageDecisions: Schema.Array(
    Schema.Struct({
      stage: WorkflowBoardPreparationStage,
      decision: Schema.Literals(["required", "notApplicable"]),
      rationale: Schema.String,
      evidenceRefs: Schema.Array(Schema.String),
    }),
  ),
  specArtifacts: Schema.Array(WorkflowBoardPreparationArtifact),
  knowledgeSources: Schema.optionalKey(
    Schema.Array(WorkflowBoardPreparationKnowledgeSource).check(Schema.isMaxLength(128)),
  ),
  unresolvedDecisionIds: Schema.Array(Schema.String),
});
export type WorkflowBoardPreparationObligations = typeof WorkflowBoardPreparationObligations.Type;
export const WorkflowBoardPreparationReadiness = Schema.Struct({
  gate: Schema.Literals(["spec", "plan"]),
  ready: Schema.Boolean,
  stages: Schema.Array(
    Schema.Struct({
      stage: WorkflowBoardPreparationStage,
      state: Schema.Literals([
        "unassessed",
        "notApplicable",
        "notDue",
        "missing",
        "current",
        "stale",
        "contradictory",
      ]),
    }),
  ),
  diagnostics: Schema.Array(
    Schema.Struct({
      stage: WorkflowBoardPreparationStage,
      code: Schema.String,
      path: Schema.NullOr(Schema.String),
      message: Schema.String,
    }),
  ),
});
export type WorkflowBoardPreparationReadiness = typeof WorkflowBoardPreparationReadiness.Type;
