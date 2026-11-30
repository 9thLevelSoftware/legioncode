import * as Schema from "effect/Schema";

import { IsoDateTime, PositiveInt, ProjectId, TrimmedNonEmptyString } from "./baseSchemas.ts";
import { WorkflowBoardIntakeSourceAssessment, WorkflowCardId } from "./workflowBoard.ts";
import { WorkflowDecisionInvestigation } from "./workflowBoardDecisionFollowup.ts";

const Digest = Schema.String.check(Schema.isPattern(/^sha256:[a-f0-9]{64}$/));
const Scope = {
  projectId: ProjectId,
  cardId: WorkflowCardId,
  decisionId: TrimmedNonEmptyString,
};

export const WorkflowBoardGetDecisionInvestigationProbeStateInput = Schema.Struct(Scope);
export type WorkflowBoardGetDecisionInvestigationProbeStateInput =
  typeof WorkflowBoardGetDecisionInvestigationProbeStateInput.Type;

export const WorkflowBoardRunDecisionInvestigationProbeInput = Schema.Struct({
  ...Scope,
  commandId: TrimmedNonEmptyString,
  expectedRevision: PositiveInt,
  expectedInvestigationDigest: Digest,
  kind: Schema.Literal("intakeSourceFreshness"),
});
export type WorkflowBoardRunDecisionInvestigationProbeInput =
  typeof WorkflowBoardRunDecisionInvestigationProbeInput.Type;

const { question, method, expectedObservation, decisionCriterion } =
  WorkflowDecisionInvestigation.fields;

export const WorkflowBoardDecisionInvestigationProbeReceipt = Schema.Struct({
  schemaVersion: Schema.Literal(1),
  input: WorkflowBoardRunDecisionInvestigationProbeInput,
  investigation: Schema.Struct({ question, method, expectedObservation, decisionCriterion }),
  assessment: WorkflowBoardIntakeSourceAssessment,
  revision: PositiveInt,
  measuredBy: TrimmedNonEmptyString,
  measuredAt: IsoDateTime,
  receiptDigest: Digest,
}).check(
  Schema.makeFilter(
    ({ input, assessment, revision }) =>
      assessment.projectId === input.projectId &&
      assessment.cardId === input.cardId &&
      assessment.revision === input.expectedRevision &&
      revision === input.expectedRevision + 1,
  ),
);
export type WorkflowBoardDecisionInvestigationProbeReceipt =
  typeof WorkflowBoardDecisionInvestigationProbeReceipt.Type;

const StaleReason = Schema.Literals([
  "cardRevisionChanged",
  "investigationChanged",
  "specChanged",
  "projectRootChanged",
  "decisionResolved",
]);
const View = {
  receipt: WorkflowBoardDecisionInvestigationProbeReceipt,
  basisState: Schema.Literals(["sameSubject", "staleSubject", "unavailableSubject"]),
  staleReasons: Schema.Array(StaleReason).check(
    Schema.makeFilter((reasons) => reasons.length === new Set(reasons).size),
  ),
};

export const WorkflowBoardDecisionInvestigationProbeView = Schema.Struct({
  ...View,
  sourceFreshness: Schema.Literal("notReassessed"),
}).check(
  Schema.makeFilter(
    ({ basisState, staleReasons }) => basisState !== "sameSubject" || staleReasons.length === 0,
  ),
);
export type WorkflowBoardDecisionInvestigationProbeView =
  typeof WorkflowBoardDecisionInvestigationProbeView.Type;

export const WorkflowBoardDecisionInvestigationProbeResult = Schema.Struct({
  ...View,
  replayed: Schema.Boolean,
  sourceFreshness: Schema.Literals(["measuredAtReceipt", "notReassessed"]),
}).check(
  Schema.makeFilter(
    ({ replayed, sourceFreshness, basisState, staleReasons }) =>
      sourceFreshness === (replayed ? "notReassessed" : "measuredAtReceipt") &&
      (basisState !== "sameSubject" || staleReasons.length === 0),
  ),
);
export type WorkflowBoardDecisionInvestigationProbeResult =
  typeof WorkflowBoardDecisionInvestigationProbeResult.Type;

export const WorkflowBoardDecisionInvestigationProbeState = Schema.Struct({
  ...Scope,
  revision: PositiveInt,
  currentInvestigationDigest: Schema.NullOr(Digest),
  receipts: Schema.Array(WorkflowBoardDecisionInvestigationProbeView).check(Schema.isMaxLength(20)),
  truncated: Schema.Boolean,
}).check(
  Schema.makeFilter(
    ({ projectId, cardId, decisionId, revision, receipts }) =>
      new Set(receipts.map(({ receipt }) => receipt.input.commandId)).size === receipts.length &&
      receipts.every(
        ({ receipt }) =>
          receipt.input.projectId === projectId &&
          receipt.input.cardId === cardId &&
          receipt.input.decisionId === decisionId &&
          receipt.revision <= revision,
      ),
  ),
);
export type WorkflowBoardDecisionInvestigationProbeState =
  typeof WorkflowBoardDecisionInvestigationProbeState.Type;
