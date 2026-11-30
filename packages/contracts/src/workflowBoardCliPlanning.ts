import * as Schema from "effect/Schema";

const WorkflowBoardCliDesignAlternative = Schema.Struct({
  id: Schema.String,
  name: Schema.String,
  behavior: Schema.String,
  usageExample: Schema.optional(Schema.String),
  constraints: Schema.Array(Schema.String),
  failureImplications: Schema.Array(Schema.String),
  testingApproach: Schema.String,
  tradeoffs: Schema.Array(Schema.String),
});

export const WorkflowBoardCliDesignComparison = Schema.Struct({
  id: Schema.String,
  decisionId: Schema.String,
  stageId: Schema.String,
  alternatives: Schema.Tuple([
    WorkflowBoardCliDesignAlternative,
    WorkflowBoardCliDesignAlternative,
  ]),
  recommendation: Schema.optional(Schema.String),
  selectedOptionId: Schema.optional(Schema.String),
  rationale: Schema.optional(Schema.String),
  revisionCount: Schema.optional(Schema.Number),
});
export type WorkflowBoardCliDesignComparison = typeof WorkflowBoardCliDesignComparison.Type;

const Evidence = Schema.Struct({
  path: Schema.optional(Schema.String),
  digest: Schema.optional(Schema.String),
  kind: Schema.Literals(["observation", "assumption", "user_report", "verified_execution"]),
  statement: Schema.String,
});
const Option = Schema.Struct({
  id: Schema.String,
  label: Schema.String,
  consequence: Schema.String,
});
const Resolution = Schema.Struct({
  disposition: Schema.Literals(["answered", "deferred", "out_of_scope"]),
  response: Schema.String,
  selectedOptionId: Schema.optional(Schema.String),
  resolvedAt: Schema.String,
});
export const WorkflowBoardCliPlanningDecision = Schema.Struct({
  id: Schema.String,
  name: Schema.String,
  question: Schema.String,
  kind: Schema.Literals(["preference", "fact", "scope", "design"]),
  blocking: Schema.Boolean,
  prerequisiteIds: Schema.Array(Schema.String),
  evidence: Schema.Array(Evidence),
  options: Schema.Array(Option),
  recommendedOptionId: Schema.optional(Schema.String),
  resolution: Schema.optional(Resolution),
});
export type WorkflowBoardCliPlanningDecision = typeof WorkflowBoardCliPlanningDecision.Type;
export const WorkflowBoardCliDiscussDecision = Schema.Struct({
  id: Schema.String,
  statement: Schema.String,
  status: Schema.Literals(["proposed", "accepted", "rejected"]),
  planning: Schema.optional(WorkflowBoardCliPlanningDecision),
});
export type WorkflowBoardCliDiscussDecision = typeof WorkflowBoardCliDiscussDecision.Type;
export const WorkflowBoardCliPlanningDecisionPreview = Schema.Struct({
  authority: Schema.Literal("unverifiedSource"),
  structurallyValid: Schema.Boolean,
  sources: Schema.Array(
    Schema.Struct({
      path: Schema.String,
      digest: Schema.String,
      role: Schema.Literals(["selectedSpec", "canonicalDiscuss"]),
      unparsedDecisions: Schema.Array(Schema.Unknown),
    }),
  ),
  selectedDecisions: Schema.Array(WorkflowBoardCliDiscussDecision),
  canonicalDecisions: Schema.Array(WorkflowBoardCliDiscussDecision),
  unresolvedBlockingIds: Schema.Array(Schema.String),
  diagnostics: Schema.Array(
    Schema.Struct({
      code: Schema.String,
      decisionIds: Schema.Array(Schema.String),
      message: Schema.String,
    }),
  ),
});
export type WorkflowBoardCliPlanningDecisionPreview =
  typeof WorkflowBoardCliPlanningDecisionPreview.Type;
