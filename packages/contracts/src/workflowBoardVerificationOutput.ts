import * as Schema from "effect/Schema";

import {
  CommandId,
  IsoDateTime,
  NonNegativeInt,
  PositiveInt,
  ProjectId,
  TrimmedNonEmptyString,
} from "./baseSchemas.ts";
import { WorkflowBoardApprovalId, WorkflowCardId } from "./workflowBoard.ts";
import {
  WorkflowBoardArtifactKey,
  WorkflowBoardNonGitArtifactKey,
} from "./workflowBoardPlanning.ts";

const Sha256 = Schema.String.check(Schema.isPattern(/^sha256:[a-f0-9]{64}$/));

export const WorkflowBoardGetCliVerificationOutputHistoryInput = Schema.Struct({
  projectId: ProjectId,
  cardId: WorkflowCardId,
});

export const WorkflowBoardGetCliVerificationOutputInput = Schema.Struct({
  ...WorkflowBoardGetCliVerificationOutputHistoryInput.fields,
  checkId: TrimmedNonEmptyString,
});
export type WorkflowBoardGetCliVerificationOutputInput =
  typeof WorkflowBoardGetCliVerificationOutputInput.Type;

export const WorkflowBoardRunCliVerificationOutputInput = Schema.Struct({
  ...WorkflowBoardGetCliVerificationOutputInput.fields,
  commandId: CommandId,
  expectedRevision: PositiveInt,
  expectedSourceSubjectDigest: Sha256,
});
export type WorkflowBoardRunCliVerificationOutputInput =
  typeof WorkflowBoardRunCliVerificationOutputInput.Type;

const VerificationOutputSourceSubject = Schema.Struct({
  ...WorkflowBoardGetCliVerificationOutputInput.fields,
  cardRevision: PositiveInt,
  planApprovalId: WorkflowBoardApprovalId,
  planDigest: Sha256,
  specDigest: Sha256,
  planMappingDigest: Sha256,
  sourceDigest: Sha256,
  planManifestDigest: Sha256,
  sourceSpecId: TrimmedNonEmptyString,
  sourceTaskKey: TrimmedNonEmptyString,
  sourceTaskDigest: Sha256,
  sourceRefs: Schema.Array(Schema.Struct({ path: WorkflowBoardArtifactKey, digest: Sha256 })).check(
    Schema.isMinLength(1),
    Schema.isMaxLength(16),
  ),
  taskId: TrimmedNonEmptyString,
  commandIndex: NonNegativeInt.check(Schema.isLessThanOrEqualTo(255)),
  argvDigest: Sha256,
  commandFingerprint: Schema.String.check(Schema.isPattern(/^[a-f0-9]{64}$/)),
  taskContractDigest: Sha256,
  outputPath: WorkflowBoardNonGitArtifactKey,
});

export const WorkflowBoardCliVerificationOutputPreview = Schema.Struct({
  source: VerificationOutputSourceSubject,
  sourceSubjectDigest: Sha256,
});
export type WorkflowBoardCliVerificationOutputPreview =
  typeof WorkflowBoardCliVerificationOutputPreview.Type;

const VerificationOutputFile = Schema.Struct({
  sha256: Sha256,
  mode: Schema.String.check(Schema.isPattern(/^(?:100644|100755|native:[0-7]{3,6})$/)),
  bytes: NonNegativeInt.check(Schema.isLessThanOrEqualTo(256 * 1024)),
});

export const WorkflowBoardVerificationOutputReceipt = Schema.Struct({
  schemaVersion: Schema.Literal("legioncode-verification-output-receipt/v1"),
  input: Schema.Struct({
    source: VerificationOutputSourceSubject,
    commandId: CommandId,
    requestDigest: Sha256,
    claimId: TrimmedNonEmptyString,
    receiptId: TrimmedNonEmptyString,
    checkoutDigest: Sha256,
    runnerDigest: Sha256,
    beforeProductSnapshotDigest: Sha256,
    afterProductSnapshotDigest: Sha256,
    beforeSourceInputsDigest: Sha256,
    afterSourceInputsDigest: Sha256,
    beforeInventoryDigest: Sha256,
    afterInventoryDigest: Sha256,
    exitCode: Schema.Literal(0),
    stdoutDigest: Sha256,
    before: Schema.NullOr(VerificationOutputFile),
    after: VerificationOutputFile,
    integrity: Schema.Literal("untrusted"),
    confidentiality: Schema.Literal("sealed"),
    observedBoundary: Schema.Literal("native-check-product-inputs-plus-exact-output/v1"),
  }),
  claimRecordDigest: Sha256,
  recordedAt: IsoDateTime,
  receiptDigest: Sha256,
});
export type WorkflowBoardVerificationOutputReceipt =
  typeof WorkflowBoardVerificationOutputReceipt.Type;

export const WorkflowBoardCliVerificationOutputHistory = Schema.Struct({
  receipts: Schema.Array(WorkflowBoardVerificationOutputReceipt).check(Schema.isMaxLength(8)),
  truncated: Schema.Boolean,
});
export type WorkflowBoardCliVerificationOutputHistory =
  typeof WorkflowBoardCliVerificationOutputHistory.Type;
