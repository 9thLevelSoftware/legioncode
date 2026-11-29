import * as Schema from "effect/Schema";

import { NonNegativeInt, PositiveInt, ProjectId, TrimmedNonEmptyString } from "./baseSchemas.ts";
import { WorkflowCardId } from "./workflowBoard.ts";
import { AcceptanceMethodCatalog } from "./workflowBoardPlanning.ts";
import {
  WorkflowBoardComponentAssuranceCardState,
  WorkflowBoardComponentAssuranceReceiptView,
  WorkflowBoardComponentAssuranceSelection,
  WorkflowBoardComponentAssuranceSourceSubject,
} from "./workflowBoardComponentAssurance.ts";

export const WorkflowBoardPreviewComponentAssuranceInput = Schema.Struct({
  projectId: ProjectId,
  cardId: WorkflowCardId,
  source: WorkflowBoardComponentAssuranceSelection,
});
export type WorkflowBoardPreviewComponentAssuranceInput =
  typeof WorkflowBoardPreviewComponentAssuranceInput.Type;
export const WorkflowBoardBindComponentAssuranceInput = Schema.Struct({
  ...WorkflowBoardPreviewComponentAssuranceInput.fields,
  commandId: TrimmedNonEmptyString,
  expectedRevision: PositiveInt,
  expectedBindingDigest: Schema.NullOr(TrimmedNonEmptyString),
  subject: WorkflowBoardComponentAssuranceSourceSubject,
});
export type WorkflowBoardBindComponentAssuranceInput =
  typeof WorkflowBoardBindComponentAssuranceInput.Type;
export const WorkflowBoardRunComponentAssuranceInput = Schema.Struct({
  ...WorkflowBoardPreviewComponentAssuranceInput.fields,
  commandId: TrimmedNonEmptyString,
  expectedRevision: PositiveInt,
  expectedBindingDigest: TrimmedNonEmptyString,
});
export type WorkflowBoardRunComponentAssuranceInput =
  typeof WorkflowBoardRunComponentAssuranceInput.Type;
export const WorkflowBoardComponentAssurancePreview = Schema.Struct({
  cardRevision: PositiveInt,
  subject: WorkflowBoardComponentAssuranceSourceSubject,
  bindingDigest: Schema.NullOr(TrimmedNonEmptyString),
  historicalApprovalCount: NonNegativeInt,
  acceptanceMethodCatalog: Schema.NullOr(AcceptanceMethodCatalog),
  latestReceipt: Schema.optionalKey(Schema.NullOr(WorkflowBoardComponentAssuranceReceiptView)),
});
export type WorkflowBoardComponentAssurancePreview =
  typeof WorkflowBoardComponentAssurancePreview.Type;

const ComponentAssuranceSetScope = { projectId: ProjectId, cardId: WorkflowCardId };
const AssuranceSetLimit = Schema.isMaxLength(16);
const SetBindingDigest = Schema.NullOr(TrimmedNonEmptyString);

export const WorkflowBoardGetComponentAssuranceSetInput = Schema.Struct(ComponentAssuranceSetScope);
export const WorkflowBoardPreviewComponentAssuranceSetInput = Schema.Struct({
  ...ComponentAssuranceSetScope,
  source: Schema.Array(WorkflowBoardComponentAssuranceSelection).check(
    Schema.isMinLength(2),
    AssuranceSetLimit,
  ),
});
export type WorkflowBoardPreviewComponentAssuranceSetInput =
  typeof WorkflowBoardPreviewComponentAssuranceSetInput.Type;
export const WorkflowBoardBindComponentAssuranceSetInput = Schema.Struct({
  ...WorkflowBoardPreviewComponentAssuranceSetInput.fields,
  commandId: TrimmedNonEmptyString,
  expectedRevision: PositiveInt,
  expectedSetDigest: SetBindingDigest,
  expectedBindingDigest: SetBindingDigest,
  subjects: Schema.Array(WorkflowBoardComponentAssuranceSourceSubject).check(
    Schema.isMinLength(2),
    AssuranceSetLimit,
  ),
});
export type WorkflowBoardBindComponentAssuranceSetInput =
  typeof WorkflowBoardBindComponentAssuranceSetInput.Type;

export const WorkflowBoardComponentAssuranceSetPreview = Schema.Struct({
  cardRevision: PositiveInt,
  setDigest: SetBindingDigest,
  bindingDigest: SetBindingDigest,
  members: Schema.Array(WorkflowBoardComponentAssurancePreview).check(AssuranceSetLimit),
  acceptanceMethodCatalog: AcceptanceMethodCatalog,
});
export type WorkflowBoardComponentAssuranceSetPreview =
  typeof WorkflowBoardComponentAssuranceSetPreview.Type;
export const WorkflowBoardComponentAssuranceSetState = Schema.Struct({
  setDigest: SetBindingDigest,
  members: Schema.Array(WorkflowBoardComponentAssuranceCardState).check(AssuranceSetLimit),
  acceptanceMethodCatalog: AcceptanceMethodCatalog,
});
export type WorkflowBoardComponentAssuranceSetState =
  typeof WorkflowBoardComponentAssuranceSetState.Type;
