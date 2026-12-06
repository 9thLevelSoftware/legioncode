import * as Schema from "effect/Schema";

import { NonNegativeInt } from "./baseSchemas.ts";
import { ProviderInteractionMode, RuntimeMode } from "./providerPolicy.ts";

export const WorkflowBoardAssuranceLevel = Schema.Literals([
  "hostPreventive",
  "providerPreventive",
  "postRunDetection",
  "advisory",
  "unknown",
  "unsupported",
]);
export type WorkflowBoardAssuranceLevel = typeof WorkflowBoardAssuranceLevel.Type;
export const WorkflowBoardAssuranceControlKind = Schema.Literals([
  "filesystemConfinement",
  "hardenedSandbox",
  "networkAccess",
  "toolMediation",
  "approvalInterception",
  "readOnlyReview",
  "writeScope",
  "sourceStability",
  "cancellation",
  "reconnect",
  "structuredOutput",
  "outputLimits",
  "usageAccounting",
  "commandShape",
  "runtimeLimit",
]);
export type WorkflowBoardAssuranceControlKind = typeof WorkflowBoardAssuranceControlKind.Type;
export const WorkflowBoardAssuranceControl = Schema.Struct({
  control: WorkflowBoardAssuranceControlKind,
  assurance: WorkflowBoardAssuranceLevel,
  scope: Schema.String,
  limitations: Schema.Array(Schema.String),
});
export type WorkflowBoardAssuranceControl = typeof WorkflowBoardAssuranceControl.Type;
export const WorkflowBoardAssuranceRoute = Schema.Literals(["providerStage", "nativeCheck"]);
export type WorkflowBoardAssuranceRoute = typeof WorkflowBoardAssuranceRoute.Type;
export const WorkflowBoardAssuranceAssessment = Schema.Literals(["resolvedLaunch", "currentRoute"]);
export type WorkflowBoardAssuranceAssessment = typeof WorkflowBoardAssuranceAssessment.Type;
export const WorkflowBoardAssuranceStage = Schema.Literals(["execute", "review", "check"]);
export type WorkflowBoardAssuranceStage = typeof WorkflowBoardAssuranceStage.Type;
export const WorkflowBoardEffectiveAssurance = Schema.Struct({
  profileVersion: NonNegativeInt,
  route: WorkflowBoardAssuranceRoute,
  assessment: WorkflowBoardAssuranceAssessment,
  stage: WorkflowBoardAssuranceStage,
  providerInstanceId: Schema.optional(Schema.String),
  runtimeMode: Schema.optional(RuntimeMode),
  interactionMode: Schema.optional(ProviderInteractionMode),
  providerVersion: Schema.optional(Schema.String),
  controls: Schema.Array(WorkflowBoardAssuranceControl),
  limitations: Schema.Array(Schema.String),
});
export type WorkflowBoardEffectiveAssurance = typeof WorkflowBoardEffectiveAssurance.Type;
