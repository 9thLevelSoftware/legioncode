import * as Schema from "effect/Schema";

import { IsoDateTime, PositiveInt, ProjectId, TrimmedNonEmptyString } from "./baseSchemas.ts";
import { WorkflowCardId } from "./workflowBoard.ts";
import {
  WorkflowBoardCliDesignComparison,
  WorkflowBoardCliDiscussDecision,
} from "./workflowBoardCliPlanning.ts";

export const WorkflowDecisionGraphNode = Schema.Struct({
  decisionId: TrimmedNonEmptyString,
  kind: Schema.Literals(["preference", "fact", "scope", "design"]),
  blocking: Schema.Boolean,
  prerequisiteIds: Schema.Array(TrimmedNonEmptyString),
});
export type WorkflowDecisionGraphNode = typeof WorkflowDecisionGraphNode.Type;

export const WorkflowDecisionGraph = Schema.Struct({
  schemaVersion: Schema.Literal("legioncode-decisions/v1"),
  nodes: Schema.Array(WorkflowDecisionGraphNode),
});
export type WorkflowDecisionGraph = typeof WorkflowDecisionGraph.Type;

export const WorkflowBoardSetDecisionGraphInput = Schema.Struct({
  cardId: WorkflowCardId,
  expectedRevision: PositiveInt,
  graph: WorkflowDecisionGraph,
});
export type WorkflowBoardSetDecisionGraphInput = typeof WorkflowBoardSetDecisionGraphInput.Type;

export const WorkflowDecisionGraphRecord = Schema.Struct({
  graph: WorkflowDecisionGraph,
  digest: TrimmedNonEmptyString,
  recordedBy: TrimmedNonEmptyString,
  recordedBySession: TrimmedNonEmptyString,
  recordedAt: TrimmedNonEmptyString,
  cardRevision: PositiveInt,
});
export type WorkflowDecisionGraphRecord = typeof WorkflowDecisionGraphRecord.Type;

export const WorkflowBoardPreviewCliDecisionAdoptionInput = Schema.Struct({
  projectId: ProjectId,
  cardId: WorkflowCardId,
});
export const WorkflowBoardCliDecisionAdoptionPreview = Schema.Struct({
  ...WorkflowBoardPreviewCliDecisionAdoptionInput.fields,
  schemaVersion: Schema.Literal("legioncode-cli-decision-adoption/v1"),
  cardRevision: PositiveInt,
  sourceDigest: TrimmedNonEmptyString,
  specManifestDigest: TrimmedNonEmptyString,
  existingGraphDigest: Schema.NullOr(TrimmedNonEmptyString),
  mappedGraphDigest: Schema.NullOr(TrimmedNonEmptyString),
  comparisons: Schema.optionalKey(Schema.Array(WorkflowBoardCliDesignComparison)),
  comparisonMappingDigest: Schema.optionalKey(Schema.NullOr(TrimmedNonEmptyString)),
  comparisonSelections: Schema.optionalKey(
    Schema.Array(
      Schema.Struct({
        comparisonId: TrimmedNonEmptyString,
        optionId: TrimmedNonEmptyString,
        rationale: TrimmedNonEmptyString,
        resolutionRevision: PositiveInt,
        recordedBy: TrimmedNonEmptyString,
        recordedAt: IsoDateTime,
      }),
    ),
  ),
  authority: Schema.Literal("unverifiedSource"),
  requiresNativeResolution: Schema.Boolean,
  proposal: Schema.NullOr(
    Schema.Struct({
      graph: WorkflowDecisionGraph,
      decisions: Schema.Array(WorkflowBoardCliDiscussDecision),
    }),
  ),
  graphDigest: Schema.NullOr(TrimmedNonEmptyString),
  verdict: Schema.Literals(["adoptable", "blocked"]),
  blockers: Schema.Array(
    Schema.Struct({
      field: TrimmedNonEmptyString,
      code: TrimmedNonEmptyString,
      message: TrimmedNonEmptyString,
    }),
  ),
  adoptionDigest: TrimmedNonEmptyString,
});
export type WorkflowBoardCliDecisionAdoptionPreview =
  typeof WorkflowBoardCliDecisionAdoptionPreview.Type;
export const WorkflowBoardAdoptCliDecisionGraphInput = Schema.Struct({
  ...WorkflowBoardPreviewCliDecisionAdoptionInput.fields,
  expectedRevision: PositiveInt,
  expectedSpecManifestDigest: TrimmedNonEmptyString,
  expectedAdoptionDigest: TrimmedNonEmptyString,
});
export const WorkflowBoardAdoptCliDecisionGraphResult = Schema.Struct({
  ...WorkflowBoardPreviewCliDecisionAdoptionInput.fields,
  revision: PositiveInt,
  graphDigest: TrimmedNonEmptyString,
  manifestDigest: TrimmedNonEmptyString,
  recordedBy: TrimmedNonEmptyString,
  recordedAt: IsoDateTime,
});

export const WorkflowBoardSelectCliComparisonOptionInput = Schema.Struct({
  ...WorkflowBoardPreviewCliDecisionAdoptionInput.fields,
  comparisonId: TrimmedNonEmptyString,
  optionId: TrimmedNonEmptyString,
  rationale: TrimmedNonEmptyString,
  expectedRevision: PositiveInt,
  expectedMappingDigest: TrimmedNonEmptyString,
});
