import * as Exit from "effect/Exit";
import * as Schema from "effect/Schema";

import {
  CommandId,
  IsoDateTime,
  NonNegativeInt,
  PositiveInt,
  TrimmedNonEmptyString,
} from "./baseSchemas.ts";
import {
  parseArchivedCliTitleReconciliation,
  WorkflowBoardCliTitleReconciliationReceipt,
  WorkflowBoardGetCliTitleReconciliationInput,
} from "./workflowBoardCliTitleReconciliation.ts";

const Digest = Schema.String.check(Schema.isPattern(/^sha256:[a-f0-9]{64}$/));
const SourceCapture = Schema.Struct({
  captureVersion: NonNegativeInt,
  sourceDigest: Digest,
  fileCount: NonNegativeInt,
  omittedFileCount: NonNegativeInt,
  manifestDigest: Digest,
});
const SourceRevisionRef = Schema.Struct({
  epochId: TrimmedNonEmptyString,
  subjectDigest: Digest,
  sourceDigest: Digest,
});

export const WorkflowBoardCliTitleTransitionPreflightInput = Schema.Struct({
  ...WorkflowBoardGetCliTitleReconciliationInput.fields,
  reconciliationCommandId: CommandId,
});

export const WorkflowBoardProposeCliTitleSourceRevisionInput = Schema.Struct({
  proposalId: CommandId,
  subject: WorkflowBoardCliTitleTransitionPreflightInput,
});

export const WorkflowBoardCliTitleTransitionPreflight = Schema.Struct({
  schemaVersion: Schema.Literal(1),
  authority: Schema.Literal("none"),
  observationBoundary: Schema.Literal("capturedSourceScan"),
  receipt: WorkflowBoardCliTitleReconciliationReceipt,
  cardRevision: PositiveInt,
  specDigest: Digest,
  originalCapture: SourceCapture,
  currentCapture: SourceCapture,
  originalSpecDigest: Digest,
  reconstructedSpecDigest: Schema.NullOr(Digest),
  reconstructedSourceDigest: Schema.NullOr(Digest),
  capturedPartCount: NonNegativeInt,
  capturedSyntheticPartCount: NonNegativeInt,
  status: Schema.Literals(["proven", "blocked"]),
  blockers: Schema.Array(
    Schema.Struct({
      field: TrimmedNonEmptyString,
      code: TrimmedNonEmptyString,
      message: TrimmedNonEmptyString,
    }),
  ),
  proofDigest: Digest,
});

export const WorkflowBoardCliTitleSourceRevisionProposal = Schema.Struct({
  schemaVersion: Schema.Literal("selectedSpecTitle/v1"),
  proposalId: CommandId,
  proof: WorkflowBoardCliTitleTransitionPreflight,
  expectedSourceEpoch: Schema.NullOr(TrimmedNonEmptyString),
  proposalDigest: Digest,
});
export type WorkflowBoardCliTitleSourceRevisionProposal =
  typeof WorkflowBoardCliTitleSourceRevisionProposal.Type;

export const WorkflowBoardReviewCliTitleSourceRevisionInput = Schema.Struct({
  commandId: CommandId,
  proposal: WorkflowBoardCliTitleSourceRevisionProposal,
  decision: Schema.Literals(["accept", "reject"]),
  reason: TrimmedNonEmptyString,
});

export const WorkflowBoardCliTitleSourceReviewReceipt = Schema.Struct({
  input: WorkflowBoardReviewCliTitleSourceRevisionInput,
  reviewedBy: TrimmedNonEmptyString,
  reviewedAt: IsoDateTime,
  sourceRevision: Schema.NullOr(SourceRevisionRef),
  mappingReceiptId: Schema.NullOr(TrimmedNonEmptyString),
  receiptDigest: Digest,
});
export type WorkflowBoardCliTitleSourceReviewReceipt =
  typeof WorkflowBoardCliTitleSourceReviewReceipt.Type;

export const WorkflowBoardCliTitleSourceReviewHistory = Schema.Struct({
  receipts: Schema.Array(WorkflowBoardCliTitleSourceReviewReceipt).check(Schema.isMaxLength(20)),
  truncated: Schema.Boolean,
});

export const WorkflowBoardCliSourceReturnSubject = Schema.Struct({
  ...WorkflowBoardGetCliTitleReconciliationInput.fields,
  schemaVersion: Schema.Literal(1),
  expectedRevision: PositiveInt,
  expectedSpecDigest: Digest,
  expectedSourceEpoch: SourceRevisionRef,
  genesisReviewCommandId: CommandId,
  sourceCapture: SourceCapture,
  nativeTitle: TrimmedNonEmptyString,
  subjectDigest: Digest,
});

export const WorkflowBoardReturnCliSourceForRevisionInput = Schema.Struct({
  commandId: CommandId,
  subject: WorkflowBoardCliSourceReturnSubject,
  reason: TrimmedNonEmptyString,
});

export const WorkflowBoardCliSourceReturnReceipt = Schema.Struct({
  input: WorkflowBoardReturnCliSourceForRevisionInput,
  revision: PositiveInt,
  specDigest: Digest,
  sourceRevision: SourceRevisionRef,
  returnedBy: TrimmedNonEmptyString,
  returnedAt: IsoDateTime,
  receiptDigest: Digest,
});
export type WorkflowBoardCliSourceReturnReceipt = typeof WorkflowBoardCliSourceReturnReceipt.Type;

export const WorkflowBoardCliSourceReturnHistory = Schema.Struct({
  receipts: Schema.Array(WorkflowBoardCliSourceReturnReceipt).check(Schema.isMaxLength(20)),
  truncated: Schema.Boolean,
});

export const WorkflowBoardCliOriginalSourceRestorationSubject = Schema.Struct({
  ...WorkflowBoardGetCliTitleReconciliationInput.fields,
  schemaVersion: Schema.Literal(1),
  expectedRevision: PositiveInt,
  expectedSpecDigest: Digest,
  expectedSourceEpoch: SourceRevisionRef,
  genesisReviewCommandId: CommandId,
  originalNativeSpecDigest: Digest,
  originalCapture: SourceCapture,
  originalSourceSpec: Schema.Struct({ path: TrimmedNonEmptyString, digest: Digest }),
  originalTitle: TrimmedNonEmptyString,
  currentNativeTitle: TrimmedNonEmptyString,
  subjectDigest: Digest,
});
export type WorkflowBoardCliOriginalSourceRestorationSubject =
  typeof WorkflowBoardCliOriginalSourceRestorationSubject.Type;

export const WorkflowBoardAcceptCliOriginalSourceRestorationInput = Schema.Struct({
  commandId: CommandId,
  subject: WorkflowBoardCliOriginalSourceRestorationSubject,
  reason: TrimmedNonEmptyString,
});
export type WorkflowBoardAcceptCliOriginalSourceRestorationInput =
  typeof WorkflowBoardAcceptCliOriginalSourceRestorationInput.Type;

export const WorkflowBoardCliOriginalSourceRestorationReceipt = Schema.Struct({
  input: WorkflowBoardAcceptCliOriginalSourceRestorationInput,
  revision: PositiveInt,
  specDigest: Digest,
  sourceRevision: SourceRevisionRef,
  restoredBy: TrimmedNonEmptyString,
  restoredAt: IsoDateTime,
  receiptDigest: Digest,
});
export type WorkflowBoardCliOriginalSourceRestorationReceipt =
  typeof WorkflowBoardCliOriginalSourceRestorationReceipt.Type;

export const WorkflowBoardCliOriginalSourceRestorationHistory = Schema.Struct({
  receipts: Schema.Array(WorkflowBoardCliOriginalSourceRestorationReceipt).check(
    Schema.isMaxLength(20),
  ),
  truncated: Schema.Boolean,
});
export type WorkflowBoardCliOriginalSourceRestorationHistory =
  typeof WorkflowBoardCliOriginalSourceRestorationHistory.Type;

const utf8 = new TextEncoder();
const ArchivedReview = WorkflowBoardCliTitleSourceReviewReceipt.check(
  Schema.makeFilter(
    (receipt) => {
      const { input, sourceRevision, mappingReceiptId } = receipt;
      const { commandId, proposal } = input;
      const { proof, expectedSourceEpoch } = proposal;
      const { originalCapture, currentCapture } = proof;
      const title = proof.receipt.subject;
      return (
        utf8.encode(JSON.stringify(proposal)).byteLength <= 32 * 1024 &&
        utf8.encode(input.reason).byteLength <= 2048 &&
        utf8.encode(receipt.reviewedBy).byteLength <= 512 &&
        utf8.encode(proposal.proposalId).byteLength <= 128 &&
        utf8.encode(commandId).byteLength <= 128 &&
        (expectedSourceEpoch === null ||
          (expectedSourceEpoch !== commandId &&
            utf8.encode(expectedSourceEpoch).byteLength <= 128)) &&
        proof.status === "proven" &&
        proof.blockers.length === 0 &&
        parseArchivedCliTitleReconciliation(JSON.stringify(proof.receipt)) !== null &&
        proof.cardRevision === proof.receipt.revision &&
        proof.specDigest === proof.receipt.specDigest &&
        originalCapture.captureVersion === 1 &&
        currentCapture.captureVersion === 1 &&
        originalCapture.omittedFileCount === 0 &&
        currentCapture.omittedFileCount === 0 &&
        originalCapture.fileCount > 0 &&
        originalCapture.fileCount === currentCapture.fileCount &&
        originalCapture.fileCount <= proof.capturedPartCount &&
        proof.capturedPartCount <= 4096 &&
        proof.capturedSyntheticPartCount <= proof.capturedPartCount &&
        originalCapture.sourceDigest === title.importedSourceDigest &&
        currentCapture.sourceDigest === title.currentSourceDigest &&
        proof.reconstructedSourceDigest === title.importedSourceDigest &&
        proof.reconstructedSpecDigest === proof.originalSpecDigest &&
        proof.originalSpecDigest !== title.sourceSpecDigest &&
        (input.decision === "reject"
          ? sourceRevision === null && mappingReceiptId === null
          : sourceRevision?.epochId === commandId &&
            sourceRevision.sourceDigest === currentCapture.sourceDigest &&
            mappingReceiptId === `source-review:${commandId}`)
      );
    },
    { expected: "a complete passive CLI source review" },
  ),
);
const decodeArchivedReview = Schema.decodeUnknownExit(ArchivedReview, {
  onExcessProperty: "error",
});

function sameCapture(left: typeof SourceCapture.Type, right: typeof SourceCapture.Type) {
  return (
    left.captureVersion === right.captureVersion &&
    left.fileCount === right.fileCount &&
    left.omittedFileCount === right.omittedFileCount &&
    left.sourceDigest === right.sourceDigest &&
    left.manifestDigest === right.manifestDigest
  );
}

function archivedRestorationMatchesReview(
  row: WorkflowBoardCliOriginalSourceRestorationReceipt,
  review: WorkflowBoardCliTitleSourceReviewReceipt,
) {
  const { input, sourceRevision } = row;
  const { subject } = input;
  const { proof } = review.input.proposal;
  const title = proof.receipt.subject;
  const genesis = review.sourceRevision;
  const before = subject.expectedSourceEpoch;
  const within = (value: string, bytes: number) => utf8.encode(value).byteLength <= bytes;
  return (
    genesis !== null &&
    review.input.decision === "accept" &&
    within(input.commandId, 128) &&
    within(input.reason, 2048) &&
    within(row.restoredBy, 512) &&
    within(subject.originalTitle, 512) &&
    within(subject.currentNativeTitle, 512) &&
    within(before.epochId, 128) &&
    within(JSON.stringify(subject), 16 * 1024) &&
    subject.originalTitle !== subject.currentNativeTitle &&
    subject.expectedRevision >= proof.cardRevision &&
    row.revision === subject.expectedRevision + 1 &&
    row.specDigest !== proof.specDigest &&
    subject.expectedSpecDigest === proof.specDigest &&
    subject.originalNativeSpecDigest === title.expectedSpecDigest &&
    subject.originalTitle === title.originalTitle &&
    subject.currentNativeTitle === title.proposedTitle &&
    subject.projectId === title.projectId &&
    subject.cardId === title.cardId &&
    subject.genesisReviewCommandId === review.input.commandId &&
    subject.originalSourceSpec.path === title.sourceSpecPath &&
    subject.originalSourceSpec.digest === proof.originalSpecDigest &&
    sameCapture(subject.originalCapture, proof.originalCapture) &&
    before.sourceDigest === genesis.sourceDigest &&
    (before.epochId !== genesis.epochId || before.subjectDigest === genesis.subjectDigest) &&
    sourceRevision.epochId === input.commandId &&
    sourceRevision.epochId !== genesis.epochId &&
    sourceRevision.epochId !== before.epochId &&
    sourceRevision.sourceDigest === proof.originalCapture.sourceDigest &&
    Date.parse(row.restoredAt) >= Date.parse(review.reviewedAt)
  );
}

const ArchivedOriginalRestorationEnvelope = Schema.Struct({
  receipt: WorkflowBoardCliOriginalSourceRestorationReceipt,
  sourceReview: ArchivedReview,
}).check(
  Schema.makeFilter(
    ({ receipt, sourceReview }) => archivedRestorationMatchesReview(receipt, sourceReview),
    { expected: "a passive original CLI source restoration with the exact accepted review" },
  ),
);
const decodeArchivedOriginalRestoration = Schema.decodeUnknownExit(
  ArchivedOriginalRestorationEnvelope,
  { onExcessProperty: "error" },
);

const ArchivedReturnEnvelope = Schema.Struct({
  receipt: WorkflowBoardCliSourceReturnReceipt,
  sourceReview: ArchivedReview,
  originalSourceRestoration: Schema.optionalKey(WorkflowBoardCliOriginalSourceRestorationReceipt),
}).check(
  Schema.makeFilter(
    ({ receipt, sourceReview, originalSourceRestoration }) => {
      const { input } = receipt;
      const { subject } = input;
      const { proof } = sourceReview.input.proposal;
      const genesis = sourceReview.sourceRevision;
      const before = subject.expectedSourceEpoch;
      const after = receipt.sourceRevision;
      const within = (value: string, bytes: number) => utf8.encode(value).byteLength <= bytes;
      const basis = originalSourceRestoration?.sourceRevision ?? genesis;
      const capture =
        originalSourceRestoration?.input.subject.originalCapture ?? proof.currentCapture;
      return (
        genesis !== null &&
        basis !== null &&
        sourceReview.input.decision === "accept" &&
        (originalSourceRestoration === undefined ||
          archivedRestorationMatchesReview(originalSourceRestoration, sourceReview)) &&
        within(input.commandId, 128) &&
        within(input.reason, 2048) &&
        within(receipt.returnedBy, 512) &&
        within(subject.nativeTitle, 512) &&
        within(before.epochId, 128) &&
        receipt.revision === subject.expectedRevision + 1 &&
        subject.expectedRevision >= (originalSourceRestoration?.revision ?? proof.cardRevision) &&
        receipt.specDigest === subject.expectedSpecDigest &&
        receipt.specDigest === (originalSourceRestoration?.specDigest ?? proof.specDigest) &&
        subject.nativeTitle ===
          (originalSourceRestoration?.input.subject.originalTitle ??
            proof.receipt.subject.proposedTitle) &&
        subject.projectId === proof.receipt.subject.projectId &&
        subject.cardId === proof.receipt.subject.cardId &&
        subject.genesisReviewCommandId === sourceReview.input.commandId &&
        sameCapture(subject.sourceCapture, capture) &&
        before.sourceDigest === basis.sourceDigest &&
        after.sourceDigest === basis.sourceDigest &&
        after.epochId === input.commandId &&
        after.epochId !== genesis.epochId &&
        after.epochId !== basis.epochId &&
        after.epochId !== before.epochId &&
        (before.epochId !== basis.epochId || before.subjectDigest === basis.subjectDigest) &&
        (originalSourceRestoration === undefined || before.epochId !== genesis.epochId) &&
        Date.parse(receipt.returnedAt) >=
          Date.parse(originalSourceRestoration?.restoredAt ?? sourceReview.reviewedAt)
      );
    },
    { expected: "a passive CLI source return with the original accepted review" },
  ),
);
export type ArchivedCliSourceReturn = typeof ArchivedReturnEnvelope.Type;
export type ArchivedCliOriginalSourceRestoration = typeof ArchivedOriginalRestorationEnvelope.Type;
const decodeArchivedReturn = Schema.decodeUnknownExit(ArchivedReturnEnvelope, {
  onExcessProperty: "error",
});

export function parseArchivedCliTitleSourceReview(
  payload: string | undefined,
): WorkflowBoardCliTitleSourceReviewReceipt | null {
  if (
    payload === undefined ||
    payload.length > 512 * 1024 ||
    utf8.encode(payload).byteLength > 512 * 1024
  ) {
    return null;
  }
  try {
    const decoded = decodeArchivedReview(JSON.parse(payload));
    return Exit.isSuccess(decoded) ? decoded.value : null;
  } catch {
    return null;
  }
}

export function parseArchivedCliSourceReturn(
  payload: string | undefined,
): ArchivedCliSourceReturn | null {
  if (
    payload === undefined ||
    payload.length > 512 * 1024 ||
    utf8.encode(payload).byteLength > 512 * 1024
  )
    return null;
  try {
    const decoded = decodeArchivedReturn(JSON.parse(payload));
    return Exit.isSuccess(decoded) ? decoded.value : null;
  } catch {
    return null;
  }
}

export function parseArchivedCliOriginalSourceRestoration(
  payload: string | undefined,
): ArchivedCliOriginalSourceRestoration | null {
  if (
    payload === undefined ||
    payload.length > 512 * 1024 ||
    utf8.encode(payload).byteLength > 512 * 1024
  )
    return null;
  try {
    const decoded = decodeArchivedOriginalRestoration(JSON.parse(payload));
    return Exit.isSuccess(decoded) ? decoded.value : null;
  } catch {
    return null;
  }
}
