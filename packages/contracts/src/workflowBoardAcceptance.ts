import * as Schema from "effect/Schema";

import { TrimmedNonEmptyString } from "./baseSchemas.ts";

const encoder = new TextEncoder();
const AcceptanceText = TrimmedNonEmptyString.check(
  Schema.makeFilter((text) => encoder.encode(text).byteLength <= 8192, {
    message: "Acceptance procedure fields require 1–8192 UTF-8 bytes.",
  }),
);

export const WorkflowBoardAcceptancePhase = Schema.Literals([
  "preDelivery",
  "postDelivery",
  "ongoing",
]);
export type WorkflowBoardAcceptancePhase = typeof WorkflowBoardAcceptancePhase.Type;
export const WorkflowBoardAcceptanceBoundary = Schema.Literals(["real", "simulated"]);
export type WorkflowBoardAcceptanceBoundary = typeof WorkflowBoardAcceptanceBoundary.Type;
export const WorkflowBoardExpectedObservation = Schema.Union([
  Schema.Struct({ kind: Schema.Literal("exitCode"), exitCode: Schema.Literal(0) }),
  Schema.Struct({ kind: Schema.Literal("observation"), text: AcceptanceText }),
  Schema.Struct({ kind: Schema.Literal("checkObservation"), text: AcceptanceText }),
  Schema.Struct({
    kind: Schema.Literal("stdoutEquals"),
    text: Schema.String.check(
      Schema.makeFilter((text) => text.length > 0 && encoder.encode(text).byteLength <= 8192, {
        message: "Exact stdout requires 1–8192 UTF-8 bytes.",
      }),
    ),
  }),
]);
export type WorkflowBoardExpectedObservation = typeof WorkflowBoardExpectedObservation.Type;
export const WorkflowBoardAcceptanceProcedure = Schema.Struct({
  id: AcceptanceText,
  procedure: AcceptanceText,
  expectedObservation: WorkflowBoardExpectedObservation,
  phase: WorkflowBoardAcceptancePhase,
  boundary: WorkflowBoardAcceptanceBoundary,
  fixtures: Schema.Array(AcceptanceText),
  applicabilityCondition: Schema.optional(AcceptanceText),
  observationWindow: Schema.optional(AcceptanceText),
}).check(
  Schema.makeFilter(
    (value) =>
      value.fixtures.length <= 20 &&
      new Set(value.fixtures.map((fixture) => fixture.trim())).size === value.fixtures.length &&
      (value.phase !== "ongoing" || value.observationWindow !== undefined) &&
      encoder.encode(JSON.stringify(value)).byteLength <= 128 * 1024,
    {
      message:
        "Acceptance procedure requires unique bounded fixtures and an ongoing observation window.",
    },
  ),
  Schema.makeFilter(
    (value) =>
      (value.expectedObservation.kind !== "stdoutEquals" &&
        value.expectedObservation.kind !== "checkObservation") ||
      (value.phase === "preDelivery" && value.boundary === "real" && value.fixtures.length === 0),
    { message: "Linked check observations require a real pre-delivery check without fixtures." },
  ),
);
export type WorkflowBoardAcceptanceProcedure = typeof WorkflowBoardAcceptanceProcedure.Type;
