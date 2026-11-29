import * as Schema from "effect/Schema";

import { NonNegativeInt, ProjectId, TrimmedNonEmptyString } from "./baseSchemas.ts";
import { WorkflowCardId } from "./workflowBoard.ts";
import { ProductTargetRequestError } from "./workflowBoardProduct.ts";

export const ProductDesignArea = Schema.Literals([
  "product",
  "ux",
  "domain",
  "architecture",
  "interfaces",
  "quality",
  "operations",
]);
export const ProductDesignSourceInput = Schema.Struct({
  path: TrimmedNonEmptyString,
  digest: TrimmedNonEmptyString,
});
export type ProductDesignSourceInput = typeof ProductDesignSourceInput.Type;

export const ProductDesignInspectSourcesInput = Schema.Struct({
  projectId: ProjectId,
  cardId: Schema.optional(WorkflowCardId),
  paths: Schema.Array(TrimmedNonEmptyString),
});
export type ProductDesignInspectSourcesInput = typeof ProductDesignInspectSourcesInput.Type;
export const ProductDesignInspectSourcesResult = Schema.Struct({
  projectId: ProjectId,
  cardId: Schema.optional(WorkflowCardId),
  sources: Schema.Array(ProductDesignSourceInput),
  limitations: Schema.Array(Schema.String),
});
export type ProductDesignInspectSourcesResult = typeof ProductDesignInspectSourcesResult.Type;
export const ProductDesignContent = Schema.Struct({
  title: Schema.String,
  areas: Schema.Array(
    Schema.Struct({
      area: ProductDesignArea,
      disposition: Schema.Literals(["required", "not_applicable", "conditional", "unassessed"]),
      rationale: Schema.String,
      sourceRefs: Schema.Array(Schema.String),
      artifactIds: Schema.Array(TrimmedNonEmptyString),
      condition: Schema.optionalKey(Schema.String),
    }),
  ),
  artifacts: Schema.Array(
    Schema.Struct({
      id: TrimmedNonEmptyString,
      title: Schema.String,
      kind: Schema.Literals(["document", "interaction", "schema", "prototype"]),
      content: Schema.String,
      requirementIds: Schema.Array(TrimmedNonEmptyString),
      sourceRefs: Schema.Array(Schema.String),
      sourceInputs: Schema.optionalKey(Schema.Array(ProductDesignSourceInput)),
      dependsOnArtifactIds: Schema.optionalKey(Schema.Array(TrimmedNonEmptyString)),
    }),
  ),
});
export type ProductDesignContent = typeof ProductDesignContent.Type;

export const ProductDesignReviewInput = Schema.Struct({
  scope: Schema.String,
  procedure: Schema.String,
  findings: Schema.Array(
    Schema.Struct({
      id: TrimmedNonEmptyString,
      summary: Schema.String,
      blocking: Schema.Boolean,
    }),
  ),
  limitations: Schema.String,
});
export type ProductDesignReviewInput = typeof ProductDesignReviewInput.Type;

const ProductDesignImpactDigest = Schema.String.check(Schema.isPattern(/^sha256:[a-f0-9]{64}$/));

const ProductDesignReview = Schema.Struct({
  ...ProductDesignReviewInput.fields,
  reviewedBy: TrimmedNonEmptyString,
  reviewedAt: TrimmedNonEmptyString,
  downstreamImpactDigest: Schema.optionalKey(ProductDesignImpactDigest),
});

export const ProductDesignRevision = Schema.Struct({
  designId: TrimmedNonEmptyString,
  digest: TrimmedNonEmptyString,
  baselineId: TrimmedNonEmptyString,
  baselineDigest: TrimmedNonEmptyString,
  baselineCurrent: Schema.Boolean,
  status: Schema.Literals(["draft", "inReview", "accepted"]),
  content: ProductDesignContent,
  structuralIssues: Schema.Array(Schema.String),
  review: Schema.NullOr(ProductDesignReview),
  createdBy: TrimmedNonEmptyString,
  createdAt: TrimmedNonEmptyString,
  acceptedBy: Schema.NullOr(TrimmedNonEmptyString),
  acceptedAt: Schema.NullOr(TrimmedNonEmptyString),
});
export type ProductDesignRevision = typeof ProductDesignRevision.Type;

export const ProductDesignArtifactImpact = Schema.Struct({
  changes: Schema.Array(
    Schema.Struct({
      artifactId: TrimmedNonEmptyString,
      change: Schema.Literals(["added", "modified", "removed"]),
    }),
  ).check(Schema.isMaxLength(200)),
  affectedArtifactIds: Schema.Array(TrimmedNonEmptyString).check(Schema.isMaxLength(100)),
  affectedRequirementIds: Schema.Array(TrimmedNonEmptyString).check(Schema.isMaxLength(200)),
  nonArtifactContentChanged: Schema.Boolean,
  complete: Schema.Boolean,
  diagnostic: Schema.NullOr(TrimmedNonEmptyString),
}).check(
  Schema.makeFilter((impact) => {
    const artifactIds = [
      ...impact.changes.map(({ artifactId }) => artifactId),
      ...impact.affectedArtifactIds,
    ];
    if (!impact.complete) {
      return (
        impact.diagnostic !== null &&
        artifactIds.length === 0 &&
        impact.affectedRequirementIds.length === 0
      );
    }
    return (
      impact.diagnostic === null &&
      new Set(artifactIds).size === artifactIds.length &&
      new Set(impact.affectedRequirementIds).size === impact.affectedRequirementIds.length
    );
  }),
);
export type ProductDesignArtifactImpact = typeof ProductDesignArtifactImpact.Type;

export const ProductDesignDownstreamImpact = Schema.Struct({
  digest: Schema.NullOr(ProductDesignImpactDigest),
  complete: Schema.Boolean,
  replacesAcceptedDesign: Schema.Boolean,
  affectedWork: Schema.Array(
    Schema.Struct({
      cardId: WorkflowCardId,
      systemDesignRequired: Schema.Boolean,
      capabilityIds: Schema.Array(TrimmedNonEmptyString).check(Schema.isMaxLength(100)),
      planDigest: Schema.NullOr(TrimmedNonEmptyString),
      approvalIds: Schema.Array(TrimmedNonEmptyString).check(Schema.isMaxLength(32)),
      subjectDigest: ProductDesignImpactDigest,
    }),
  ).check(Schema.isMaxLength(100)),
  diagnostic: Schema.NullOr(TrimmedNonEmptyString),
  artifactImpact: Schema.optionalKey(ProductDesignArtifactImpact),
}).check(
  Schema.makeFilter(
    (impact) =>
      (impact.replacesAcceptedDesign || impact.artifactImpact === undefined) &&
      (impact.complete
        ? impact.digest !== null && impact.diagnostic === null
        : impact.digest === null && impact.diagnostic !== null),
  ),
);
export type ProductDesignDownstreamImpact = typeof ProductDesignDownstreamImpact.Type;

export const ProductDesignSnapshot = Schema.Struct({
  projectId: ProjectId,
  revision: NonNegativeInt,
  currentBaselineId: Schema.NullOr(TrimmedNonEmptyString),
  accepted: Schema.NullOr(ProductDesignRevision),
  draft: Schema.NullOr(ProductDesignRevision),
  downstreamImpact: Schema.optionalKey(ProductDesignDownstreamImpact),
});
export type ProductDesignSnapshot = typeof ProductDesignSnapshot.Type;

export const ProductDesignCommandInput = Schema.Struct({
  commandId: TrimmedNonEmptyString,
  projectId: ProjectId,
  expectedRevision: NonNegativeInt,
  expectedBaselineId: Schema.NullOr(TrimmedNonEmptyString),
  action: Schema.Union([
    Schema.Struct({ type: Schema.Literal("saveDraft"), content: ProductDesignContent }),
    Schema.Struct({ type: Schema.Literal("submitDraft"), designId: TrimmedNonEmptyString }),
    Schema.Struct({
      type: Schema.Literal("recordReview"),
      designId: TrimmedNonEmptyString,
      digest: TrimmedNonEmptyString,
      expectedDownstreamImpactDigest: Schema.optionalKey(ProductDesignImpactDigest),
      review: ProductDesignReviewInput,
    }),
    Schema.Struct({
      type: Schema.Literal("acceptDesign"),
      designId: TrimmedNonEmptyString,
      digest: TrimmedNonEmptyString,
    }),
  ]),
});
export type ProductDesignCommandInput = typeof ProductDesignCommandInput.Type;

export { ProductTargetRequestError as ProductDesignRequestError };
