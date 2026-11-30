import * as Schema from "effect/Schema";

import { ProjectId, TrimmedNonEmptyString } from "./baseSchemas.ts";
import { ProductReleaseSnapshot } from "./workflowBoardRelease.ts";

const Digest = Schema.String.check(Schema.isPattern(/^sha256:[a-f0-9]{64}$/));

export const WorkflowBoardLocalDeliveryInput = Schema.Struct({
  projectId: ProjectId,
  operationId: TrimmedNonEmptyString,
  operationDigest: Digest,
});
export type WorkflowBoardLocalDeliveryInput = typeof WorkflowBoardLocalDeliveryInput.Type;

export const WorkflowBoardLocalDeliveryTargetDescriptor = Schema.Struct({
  operation: Schema.String.check(
    Schema.isPattern(/^local-immutable-artifact\/v1:sha256:[a-f0-9]{64}$/),
  ),
  procedure: TrimmedNonEmptyString,
});
export type WorkflowBoardLocalDeliveryTargetDescriptor =
  typeof WorkflowBoardLocalDeliveryTargetDescriptor.Type;

export const WorkflowBoardLocalDeliveryResult = Schema.Struct({
  observation: Schema.Union([
    Schema.Struct({
      kind: Schema.Literal("delivered"),
      targetReceiptDigest: Digest,
      artifactIdentity: Digest,
    }),
    Schema.Struct({ kind: Schema.Literal("unknown"), note: TrimmedNonEmptyString }),
  ]),
  release: ProductReleaseSnapshot,
});
export type WorkflowBoardLocalDeliveryResult = typeof WorkflowBoardLocalDeliveryResult.Type;
