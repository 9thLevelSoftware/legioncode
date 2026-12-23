import * as Schema from "effect/Schema";

import { NonNegativeInt, PositiveInt, ProjectId, TrimmedNonEmptyString } from "./baseSchemas.ts";
import { WorkflowCardId } from "./workflowBoard.ts";
const ArchitectureRelativePath = TrimmedNonEmptyString.check(
  Schema.makeFilter(
    (path) =>
      path.length <= 16_384 &&
      !path.includes("\\") &&
      !path.includes(":") &&
      !path.includes("\0") &&
      path.split("/").every((part) => part.length > 0 && part !== "." && part !== ".."),
    { expected: "a relative project path without traversal or a drive prefix" },
  ),
);

export const ArchitectureSourceReference = Schema.Struct({
  path: Schema.String,
  startLine: PositiveInt,
  endLine: PositiveInt,
  contentHash: TrimmedNonEmptyString,
});
export type ArchitectureSourceReference = typeof ArchitectureSourceReference.Type;

export const ArchitectureNode = Schema.Struct({
  id: TrimmedNonEmptyString,
  parentId: Schema.NullOr(TrimmedNonEmptyString),
  kind: Schema.Literals(["project", "component", "file", "symbol", "external"]),
  name: Schema.String,
  path: Schema.NullOr(Schema.String),
  language: Schema.NullOr(Schema.String),
  symbolKind: Schema.NullOr(Schema.String),
  source: Schema.NullOr(ArchitectureSourceReference),
  expandable: Schema.Boolean,
});
export type ArchitectureNode = typeof ArchitectureNode.Type;

export const ArchitectureEdge = Schema.Struct({
  id: TrimmedNonEmptyString,
  source: TrimmedNonEmptyString,
  target: TrimmedNonEmptyString,
  kind: Schema.Literals(["contains", "imports", "references"]),
  confidence: Schema.Literals(["confirmed", "inferred", "unresolved"]),
  provenance: Schema.String,
  sourceRef: Schema.NullOr(ArchitectureSourceReference),
});
export type ArchitectureEdge = typeof ArchitectureEdge.Type;

export const ArchitectureSnapshot = Schema.Struct({
  version: NonNegativeInt,
  workspaceRoot: Schema.optionalKey(Schema.String),
  /** Files at any depth, by the id of the folder that holds them. */
  fileCounts: Schema.optionalKey(Schema.Record(Schema.String, NonNegativeInt)),
  /** Children after this page. */
  remaining: Schema.optionalKey(NonNegativeInt),
  sourceRevision: TrimmedNonEmptyString,
  nodes: Schema.Array(ArchitectureNode),
  edges: Schema.Array(ArchitectureEdge),
  coverage: Schema.Struct({
    files: NonNegativeInt,
    analyzedFiles: NonNegativeInt,
    reusedFiles: NonNegativeInt,
    unsupportedFiles: NonNegativeInt,
    skippedFiles: NonNegativeInt,
    unresolvedImports: NonNegativeInt,
    languages: Schema.Array(Schema.String),
    limited: Schema.Boolean,
  }),
});
export type ArchitectureSnapshot = typeof ArchitectureSnapshot.Type;

const ArchitectureImpactFields = {
  sourceRevision: TrimmedNonEmptyString,
  changedNodeIds: Schema.Array(TrimmedNonEmptyString),
  affectedNodeIds: Schema.Array(TrimmedNonEmptyString),
  unresolvedPaths: Schema.Array(Schema.String),
};

export const ArchitectureComparison = Schema.Struct({
  baselineRevision: TrimmedNonEmptyString,
  limited: Schema.optionalKey(Schema.Boolean),
  sourceRevision: TrimmedNonEmptyString,
  addedNodes: Schema.Array(ArchitectureNode),
  modifiedNodes: Schema.Array(ArchitectureNode),
  removedNodes: Schema.Array(ArchitectureNode),
  addedEdges: Schema.Array(ArchitectureEdge),
  modifiedEdges: Schema.Array(ArchitectureEdge),
  removedEdges: Schema.Array(ArchitectureEdge),
  impact: Schema.Struct(ArchitectureImpactFields),
});
export type ArchitectureComparison = typeof ArchitectureComparison.Type;

export const ArchitectureImpact = Schema.Struct({
  ...ArchitectureImpactFields,
  comparison: Schema.optionalKey(ArchitectureComparison),
  limited: Schema.optionalKey(Schema.Boolean),
});
export type ArchitectureImpact = typeof ArchitectureImpact.Type;

export const ArchitectureSnapshotInput = Schema.Struct({
  projectId: ProjectId,
  cardId: Schema.optionalKey(WorkflowCardId),
  /** Reads this worktree instead of the project's folder; the server checks that it is one. */
  worktreePath: Schema.optionalKey(TrimmedNonEmptyString),
  scope: Schema.optionalKey(ArchitectureRelativePath),
  /** Returns one page of the scope's children with file counts, and no edges. */
  nodesOnly: Schema.optionalKey(Schema.Boolean),
  /** Children to skip, with `nodesOnly`. */
  offset: Schema.optionalKey(NonNegativeInt),
  /** Lets a refresh keep the last scan when no file was added, removed or written since. */
  onlyIfChanged: Schema.optionalKey(Schema.Boolean),
});
export const ArchitectureImportsInput = Schema.Struct({
  projectId: ProjectId,
  worktreePath: Schema.optionalKey(TrimmedNonEmptyString),
  nodeId: TrimmedNonEmptyString,
});
export const ArchitectureImports = Schema.Struct({
  edges: Schema.Array(ArchitectureEdge),
  limited: Schema.Boolean,
});
export type ArchitectureImports = typeof ArchitectureImports.Type;
export const ArchitectureImpactInput = Schema.Struct({
  projectId: ProjectId,
  cardId: Schema.optionalKey(WorkflowCardId),
  changedPaths: Schema.Array(ArchitectureRelativePath),
  baselineRevision: Schema.optionalKey(TrimmedNonEmptyString),
});
export const ArchitectureSourceInput = Schema.Struct({
  projectId: ProjectId,
  cardId: Schema.optionalKey(WorkflowCardId),
  nodeId: TrimmedNonEmptyString,
});
export type ArchitectureSnapshotInput = typeof ArchitectureSnapshotInput.Type;
export type ArchitectureImportsInput = typeof ArchitectureImportsInput.Type;
export type ArchitectureImpactInput = typeof ArchitectureImpactInput.Type;
export type ArchitectureSourceInput = typeof ArchitectureSourceInput.Type;

export class ArchitectureRequestError extends Schema.TaggedError<ArchitectureRequestError>()(
  "ArchitectureRequestError",
  {
    code: Schema.Literals([
      "project_not_found",
      "invalid_input",
      "analysis_failed",
      "internal_error",
    ]),
    message: Schema.String,
  },
) {}
