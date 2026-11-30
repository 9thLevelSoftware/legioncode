import * as Schema from "effect/Schema";

import { NonNegativeInt } from "./baseSchemas.ts";

const encoder = new TextEncoder();
const FollowupText = Schema.String.check(
  Schema.makeFilter((text) => text.trim().length > 0 && encoder.encode(text).byteLength <= 8192, {
    message: "Follow-up fields require 1–8192 UTF-8 bytes.",
  }),
);
const FollowupRefs = Schema.Array(FollowupText).check(
  Schema.makeFilter((refs) => refs.length <= 20 && new Set(refs).size === refs.length, {
    message: "Follow-up references must be unique and limited to 20.",
  }),
);
export const WorkflowDecisionInvestigationOutcome = Schema.Struct({
  observation: FollowupText,
  limitations: FollowupText,
  evidenceRefs: FollowupRefs,
});
export type WorkflowDecisionInvestigationOutcome = typeof WorkflowDecisionInvestigationOutcome.Type;
export const WorkflowDecisionInvestigation = Schema.Struct({
  question: FollowupText,
  method: FollowupText,
  expectedObservation: FollowupText,
  decisionCriterion: FollowupText,
  outcome: Schema.optional(WorkflowDecisionInvestigationOutcome),
});
export type WorkflowDecisionInvestigation = typeof WorkflowDecisionInvestigation.Type;
export const WorkflowDecisionFollowupKind = Schema.Literals([
  "uncertain",
  "investigation",
  "deferred",
]);
export type WorkflowDecisionFollowupKind = typeof WorkflowDecisionFollowupKind.Type;
export const WorkflowDecisionFollowupContent = Schema.Struct({
  kind: WorkflowDecisionFollowupKind,
  owner: FollowupText,
  revisitWhen: FollowupText,
  affectedWork: FollowupRefs,
  investigation: Schema.optional(WorkflowDecisionInvestigation),
}).check(
  Schema.makeFilter(
    (value) =>
      (value.kind !== "investigation" || value.investigation !== undefined) &&
      encoder.encode(JSON.stringify(value)).byteLength <= 128 * 1024,
    { message: "Investigation requires a bounded probe; follow-up must fit within 128 KiB." },
  ),
);
export type WorkflowDecisionFollowupContent = typeof WorkflowDecisionFollowupContent.Type;
export const WorkflowDecisionFollowupRecord = Schema.Struct({
  content: WorkflowDecisionFollowupContent,
  recordedBy: Schema.String,
  recordedBySession: Schema.String,
  recordedAt: Schema.String,
  cardRevision: NonNegativeInt,
});
export type WorkflowDecisionFollowupRecord = typeof WorkflowDecisionFollowupRecord.Type;
