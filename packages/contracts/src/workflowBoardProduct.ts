import * as DateTime from "effect/DateTime";
import * as Schema from "effect/Schema";
import * as Exit from "effect/Exit";
import * as Option from "effect/Option";

import { NonNegativeInt, PositiveInt, ProjectId, TrimmedNonEmptyString } from "./baseSchemas.ts";
import {
  parseArchivedCliOriginalSourceRestoration,
  parseArchivedCliSourceReturn,
  parseArchivedCliTitleSourceReview,
} from "./workflowBoardCliSourceRevision.ts";
import { parseArchivedCliTitleReconciliation } from "./workflowBoardCliTitleReconciliation.ts";
import { parseProductComponentAssuranceSetHistory } from "./workflowBoardProductAssuranceHistory.ts";
export {
  ProductComponentAssuranceSetHistory,
  parseProductComponentAssuranceSetHistory,
} from "./workflowBoardProductAssuranceHistory.ts";

import { parseProductVerificationOutputHistory } from "./workflowBoardProductVerificationOutputHistory.ts";
export {
  ProductVerificationOutputHistory,
  parseProductVerificationOutputHistory,
} from "./workflowBoardProductVerificationOutputHistory.ts";

const TextList = Schema.Array(Schema.String);
const IdList = Schema.Array(TrimmedNonEmptyString);

const ProductCapability = Schema.Struct({
  id: TrimmedNonEmptyString,
  title: Schema.String,
  outcome: Schema.String,
});

const ProductJourney = Schema.Struct({
  id: TrimmedNonEmptyString,
  title: Schema.String,
  actor: Schema.String,
  trigger: Schema.String,
  steps: TextList,
  successfulOutcome: Schema.String,
  failurePaths: TextList,
  capabilityIds: IdList,
});

export const ProductRequirementDecisionLink = Schema.Struct({
  cardId: TrimmedNonEmptyString,
  decisionId: TrimmedNonEmptyString,
});
export type ProductRequirementDecisionLink = typeof ProductRequirementDecisionLink.Type;

const ProductRequirement = Schema.Struct({
  decisionLinks: Schema.optionalKey(Schema.Array(ProductRequirementDecisionLink)),
  allowReleaseException: Schema.optional(Schema.Boolean),
  id: TrimmedNonEmptyString,
  capabilityId: TrimmedNonEmptyString,
  statement: Schema.String,
  expectedObservation: Schema.String,
});

const ProductMilestone = Schema.Struct({
  id: TrimmedNonEmptyString,
  title: Schema.String,
  capabilityIds: IdList,
});

export const ProductTargetContent = Schema.Struct({
  title: Schema.String,
  purpose: Schema.String,
  users: TextList,
  outcomes: TextList,
  constraints: TextList,
  exclusions: TextList,
  finishConditions: TextList,
  capabilities: Schema.Array(ProductCapability),
  milestones: Schema.optionalKey(Schema.Array(ProductMilestone)),
  journeys: Schema.Array(ProductJourney),
  requirements: Schema.Array(ProductRequirement),
});
export type ProductTargetContent = typeof ProductTargetContent.Type;

export const ProductDecisionProvenanceRecord = Schema.Struct({
  sourceProjectId: TrimmedNonEmptyString,
  baselineId: TrimmedNonEmptyString,
  baselineDigest: TrimmedNonEmptyString,
  requirementId: TrimmedNonEmptyString,
  cardId: TrimmedNonEmptyString,
  decisionId: TrimmedNonEmptyString,
  status: Schema.Literals(["accepted", "open", "unavailable"]),
  cardRevision: Schema.optional(PositiveInt),
  decisionUpdatedAt: Schema.optional(TrimmedNonEmptyString),
  roundIndex: Schema.optional(PositiveInt),
  lastAction: Schema.optional(
    Schema.Literals(["explain", "recommend", "edit", "unsure", "pause", "resume"]),
  ),
  promptDigest: Schema.optional(TrimmedNonEmptyString),
  answerDigest: Schema.optional(TrimmedNonEmptyString),
  rationaleDigest: Schema.optional(TrimmedNonEmptyString),
  selectionDigest: Schema.optional(TrimmedNonEmptyString),
});
export type ProductDecisionProvenanceRecord = typeof ProductDecisionProvenanceRecord.Type;

const decisionArchiveEncoder = new TextEncoder();
const DecisionArchiveDigest = Schema.String.check(Schema.isPattern(/^sha256:[0-9a-f]{64}$/));
const DecisionArchiveText = Schema.String.check(
  Schema.isNonEmpty(),
  Schema.isTrimmed(),
  Schema.makeFilter((value) => !/\p{Cc}/u.test(value)),
);
const DecisionArchiveId = DecisionArchiveText.check(
  Schema.makeFilter((value) => decisionArchiveEncoder.encode(value).byteLength <= 128),
);
const DecisionArchiveLabel = DecisionArchiveText.check(
  Schema.makeFilter((value) => decisionArchiveEncoder.encode(value).byteLength <= 256),
);
const DecisionArchiveTimestamp = DecisionArchiveId.check(
  Schema.makeFilter((value) => {
    const parts = /^(\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2})(?:\.(\d{1,3}))?Z$/.exec(value);
    if (parts === null) return false;
    const timestamp = DateTime.make(value);
    return (
      Option.isSome(timestamp) &&
      DateTime.formatIso(timestamp.value) === `${parts[1]}.${(parts[2] ?? "").padEnd(3, "0")}Z`
    );
  }),
);
const DecisionArchiveRevision = PositiveInt.check(Schema.makeFilter(Number.isSafeInteger));
const DecisionArchiveCount = NonNegativeInt.check(Schema.makeFilter(Number.isSafeInteger));

export const ProductSettledDecisionRevisionSummary = Schema.Struct({
  sourceProjectId: DecisionArchiveId,
  baselineId: DecisionArchiveLabel,
  baselineDigest: DecisionArchiveDigest,
  cardId: DecisionArchiveId,
  decisionId: DecisionArchiveId,
  proposalId: DecisionArchiveId,
  sourceRevision: DecisionArchiveRevision,
  status: Schema.Literals(["accepted", "withdrawn"]),
  previousAnswerDigest: DecisionArchiveDigest,
  proposedAnswerDigest: DecisionArchiveDigest,
  reasonDigest: DecisionArchiveDigest,
  sourceBindingDigest: DecisionArchiveDigest,
  impactDigest: DecisionArchiveDigest,
  proposalDigest: DecisionArchiveDigest,
  proposedBy: DecisionArchiveLabel,
  proposedAt: DecisionArchiveTimestamp,
  settledBy: DecisionArchiveLabel,
  settledAt: DecisionArchiveTimestamp,
  acceptedRevision: Schema.NullOr(DecisionArchiveRevision),
  identityDigest: DecisionArchiveDigest,
}).check(
  Schema.makeFilter((row) => {
    const proposedAt = DateTime.make(row.proposedAt);
    const settledAt = DateTime.make(row.settledAt);
    return (
      (row.status === "accepted"
        ? row.acceptedRevision === row.sourceRevision + 1
        : row.acceptedRevision === null) &&
      row.previousAnswerDigest !== row.proposedAnswerDigest &&
      Option.isSome(proposedAt) &&
      Option.isSome(settledAt) &&
      DateTime.toEpochMillis(settledAt.value) >= DateTime.toEpochMillis(proposedAt.value) &&
      decisionArchiveEncoder.encode(JSON.stringify(row)).byteLength <= 8 * 1024
    );
  }),
);
export type ProductSettledDecisionRevisionSummary =
  typeof ProductSettledDecisionRevisionSummary.Type;

export const ProductSettledDecisionRevisionHistory = Schema.Struct({
  schemaVersion: Schema.Literal(1),
  recordCount: DecisionArchiveCount.check(Schema.isLessThanOrEqualTo(128)),
  recordsTruncated: Schema.Boolean,
  omittedRecordCount: DecisionArchiveCount,
  records: Schema.Array(ProductSettledDecisionRevisionSummary).check(Schema.isMaxLength(128)),
}).check(
  Schema.makeFilter(
    (history) =>
      (history.recordsTruncated
        ? history.records.length < history.recordCount
        : history.records.length === history.recordCount) &&
      history.recordCount + history.omittedRecordCount > 0 &&
      new Set(
        history.records.map(({ sourceProjectId, proposalId }) =>
          JSON.stringify([sourceProjectId, proposalId]),
        ),
      ).size === history.records.length &&
      decisionArchiveEncoder.encode(JSON.stringify(history)).byteLength <= 128 * 1024,
  ),
);
export type ProductSettledDecisionRevisionHistory =
  typeof ProductSettledDecisionRevisionHistory.Type;

export const ProductDecisionProvenance = Schema.Struct({
  historicalOnly: Schema.Literal(true),
  observationBoundary: Schema.Literal("exportSnapshot"),
  truncated: Schema.Boolean,
  omittedLinkCount: NonNegativeInt,
  omitted: Schema.Array(TrimmedNonEmptyString),
  recordCount: NonNegativeInt,
  recordsTruncated: Schema.Boolean,
  records: Schema.Array(ProductDecisionProvenanceRecord),
  settledRevisions: Schema.optionalKey(ProductSettledDecisionRevisionHistory),
});
export type ProductDecisionProvenance = typeof ProductDecisionProvenance.Type;

export const ProductAcceptanceHistoryRecord = Schema.Struct({
  sourceProjectId: TrimmedNonEmptyString,
  baselineId: TrimmedNonEmptyString,
  baselineDigest: TrimmedNonEmptyString,
  linkSetDigest: TrimmedNonEmptyString,
  cardId: TrimmedNonEmptyString,
  planApprovalId: TrimmedNonEmptyString,
  planDigest: TrimmedNonEmptyString,
  specDigest: TrimmedNonEmptyString,
  criterionId: TrimmedNonEmptyString,
  eventId: TrimmedNonEmptyString,
  recordDigest: TrimmedNonEmptyString,
  identityDigest: TrimmedNonEmptyString,
  event: Schema.Union([
    Schema.Struct({
      kind: Schema.Literal("procedureObservation"),
      procedureDigest: TrimmedNonEmptyString,
    }),
    Schema.Struct({
      kind: Schema.Literal("methodSelection"),
      methodId: TrimmedNonEmptyString,
      catalogDigest: TrimmedNonEmptyString,
      methodDigest: TrimmedNonEmptyString,
    }),
  ]),
});
export const ProductAcceptanceHistory = Schema.Struct({
  historicalOnly: Schema.Literal(true),
  observationBoundary: Schema.Literal("exportSnapshot"),
  omitted: Schema.Array(TrimmedNonEmptyString),
  omittedRecordCount: NonNegativeInt,
  recordCount: NonNegativeInt,
  recordsTruncated: Schema.Boolean,
  records: Schema.Array(ProductAcceptanceHistoryRecord),
});
export type ProductAcceptanceHistory = typeof ProductAcceptanceHistory.Type;

const CliAdoptionArchiveBoundary = {
  historicalOnly: Schema.Literal(true),
  observationBoundary: Schema.Literal("exportSnapshot"),
  restoredAuthority: Schema.Literal("none"),
  unavailableRecordCount: NonNegativeInt,
  omittedRecordCount: NonNegativeInt,
  digest: TrimmedNonEmptyString,
};
export const ProductCliAdoptionHistorySummary = Schema.Struct({
  ...CliAdoptionArchiveBoundary,
  recordCount: NonNegativeInt,
  cardCount: NonNegativeInt,
  sourceProjectCount: NonNegativeInt,
});
export type ProductCliAdoptionHistorySummary = typeof ProductCliAdoptionHistorySummary.Type;
export const ProductCliAdoptionHistory = Schema.Struct({
  ...CliAdoptionArchiveBoundary,
  schemaVersion: Schema.Literals([
    "legioncode-cli-adoption-history/v1",
    "legioncode-cli-adoption-history/v2",
    "legioncode-cli-adoption-history/v3",
    "legioncode-cli-adoption-history/v4",
    "legioncode-cli-adoption-history/v5",
    "legioncode-cli-adoption-history/v6",
    "legioncode-cli-adoption-history/v7",
    "legioncode-cli-adoption-history/v8",
    "legioncode-cli-adoption-history/v9",
  ]),
  omitted: Schema.Array(TrimmedNonEmptyString),
  omittedDigest: Schema.optionalKey(TrimmedNonEmptyString),
  records: Schema.Array(
    Schema.Struct({
      sourceProjectId: TrimmedNonEmptyString,
      cardId: TrimmedNonEmptyString,
      kind: Schema.Literals([
        "sourceProvenance",
        "nativeSubject",
        "mappingReceipt",
        "specConfirmation",
        "planConfirmation",
        "decisionSubject",
        "methodCompletion",
        "approvalBinding",
        "deliveryReceipt",
        "exactCommitProof",
        "sourceMappingHead",
        "sourceMethodCompletionHead",
        "nativeMethodSelection",
        "nativeProcedureObservation",
        "comparisonSubject",
        "comparisonSelection",
        "componentAssuranceBinding",
        "componentAssuranceReceipt",
        "componentAssuranceSet",
        "verificationOutputReceipt",
        "sourceTitleReconciliation",
        "sourceRevisionReview",
        "sourceRevisionReturn",
        "originalSourceRestoration",
      ]),
      recordId: TrimmedNonEmptyString,
      payloadByteLength: NonNegativeInt,
      payloadDigest: Schema.optionalKey(TrimmedNonEmptyString),
      payloadJson: Schema.optionalKey(Schema.String),
      unavailableReason: Schema.optionalKey(
        Schema.Literals(["recordPayloadTooLarge", "archiveByteBudget"]),
      ),
      identityDigest: TrimmedNonEmptyString,
    }),
  ).check(Schema.isMaxLength(512)),
}).check(
  Schema.makeFilter(
    (history) =>
      history.schemaVersion !== "legioncode-cli-adoption-history/v1" ||
      !history.records.some(
        (row) => row.kind === "comparisonSubject" || row.kind === "comparisonSelection",
      ),
    { message: "Comparison history requires a version 2 archive." },
  ),
  Schema.makeFilter(
    (history) =>
      history.schemaVersion === "legioncode-cli-adoption-history/v3" ||
      history.schemaVersion === "legioncode-cli-adoption-history/v4" ||
      history.schemaVersion === "legioncode-cli-adoption-history/v5" ||
      history.schemaVersion === "legioncode-cli-adoption-history/v6" ||
      history.schemaVersion === "legioncode-cli-adoption-history/v7" ||
      history.schemaVersion === "legioncode-cli-adoption-history/v8" ||
      history.schemaVersion === "legioncode-cli-adoption-history/v9" ||
      !history.records.some(
        (row) =>
          row.kind === "componentAssuranceBinding" || row.kind === "componentAssuranceReceipt",
      ),
    { message: "Component assurance history requires a version 3 archive." },
  ),
  Schema.makeFilter(
    (history) =>
      history.schemaVersion === "legioncode-cli-adoption-history/v4"
        ? history.records.some((row) => row.kind === "componentAssuranceSet")
        : history.schemaVersion === "legioncode-cli-adoption-history/v5" ||
          history.schemaVersion === "legioncode-cli-adoption-history/v6" ||
          history.schemaVersion === "legioncode-cli-adoption-history/v7" ||
          history.schemaVersion === "legioncode-cli-adoption-history/v8" ||
          history.schemaVersion === "legioncode-cli-adoption-history/v9" ||
          !history.records.some((row) => row.kind === "componentAssuranceSet"),
    { message: "Ordered assurance set history requires a compatible typed archive." },
  ),
  Schema.makeFilter(
    (history) =>
      history.schemaVersion === "legioncode-cli-adoption-history/v6" ||
      history.schemaVersion === "legioncode-cli-adoption-history/v7" ||
      history.schemaVersion === "legioncode-cli-adoption-history/v8" ||
      history.schemaVersion === "legioncode-cli-adoption-history/v9" ||
      (history.schemaVersion === "legioncode-cli-adoption-history/v5") ===
        history.records.some((row) => row.kind === "verificationOutputReceipt"),
    { message: "Verification output history requires its exact version 5 archive." },
  ),
  Schema.makeFilter(
    (history) =>
      history.schemaVersion === "legioncode-cli-adoption-history/v7" ||
      history.schemaVersion === "legioncode-cli-adoption-history/v8" ||
      history.schemaVersion === "legioncode-cli-adoption-history/v9" ||
      (history.schemaVersion === "legioncode-cli-adoption-history/v6") ===
        history.records.some((row) => row.kind === "sourceTitleReconciliation"),
    { message: "CLI title reconciliation history requires its exact version 6 archive." },
  ),
  Schema.makeFilter(
    (history) =>
      history.schemaVersion === "legioncode-cli-adoption-history/v8" ||
      history.schemaVersion === "legioncode-cli-adoption-history/v9" ||
      (history.schemaVersion === "legioncode-cli-adoption-history/v7") ===
        history.records.some((row) => row.kind === "sourceRevisionReview"),
    { message: "CLI source review history requires its exact version 7 archive." },
  ),
  Schema.makeFilter(
    (history) =>
      history.schemaVersion === "legioncode-cli-adoption-history/v9" ||
      (history.schemaVersion === "legioncode-cli-adoption-history/v8") ===
        history.records.some((row) => row.kind === "sourceRevisionReturn"),
    { message: "CLI source return history requires its exact version 8 archive." },
  ),
  Schema.makeFilter(
    (history) => {
      let hasRestoration = false;
      for (const row of history.records) {
        if (row.kind === "originalSourceRestoration") hasRestoration = true;
        if (
          row.payloadJson === undefined ||
          (row.kind !== "sourceRevisionReturn" && row.kind !== "originalSourceRestoration")
        )
          continue;
        const record =
          row.kind === "sourceRevisionReturn"
            ? parseArchivedCliSourceReturn(row.payloadJson)
            : parseArchivedCliOriginalSourceRestoration(row.payloadJson);
        if (
          record === null ||
          record.receipt.input.commandId !== row.recordId ||
          record.receipt.input.subject.projectId !== row.sourceProjectId ||
          record.receipt.input.subject.cardId !== row.cardId
        )
          return false;
        if ("originalSourceRestoration" in record && record.originalSourceRestoration !== undefined)
          hasRestoration = true;
      }
      return (history.schemaVersion === "legioncode-cli-adoption-history/v9") === hasRestoration;
    },
    {
      message:
        "Historical CLI source custody differs from the captured receipt or archive version.",
    },
  ),
  Schema.makeFilter(
    (history) =>
      history.records.every((row) => {
        if (row.kind !== "sourceRevisionReview" || row.payloadJson === undefined) return true;
        const receipt = parseArchivedCliTitleSourceReview(row.payloadJson);
        if (receipt === null) return false;
        const subject = receipt.input.proposal.proof.receipt.subject;
        return (
          receipt.input.commandId === row.recordId &&
          subject.projectId === row.sourceProjectId &&
          subject.cardId === row.cardId
        );
      }),
    { message: "Historical CLI source review scope differs from the captured decision." },
  ),
  Schema.makeFilter(
    (history) =>
      history.records.every((row) => {
        if (row.kind !== "sourceTitleReconciliation" || row.payloadJson === undefined) return true;
        const receipt = parseArchivedCliTitleReconciliation(row.payloadJson);
        return (
          receipt !== null &&
          receipt.commandId === row.recordId &&
          receipt.subject.projectId === row.sourceProjectId &&
          receipt.subject.cardId === row.cardId
        );
      }),
    { message: "Historical CLI title reconciliation scope differs from the accepted subject." },
  ),
  Schema.makeFilter(
    (history) =>
      history.records.every((row) => {
        if (row.kind !== "verificationOutputReceipt" || row.payloadJson === undefined) return true;
        const payload = parseProductVerificationOutputHistory(row.payloadJson);
        return (
          payload !== null &&
          payload.receipt.input.receiptId === row.recordId &&
          payload.receipt.input.source.cardId === row.cardId &&
          payload.receipt.input.source.projectId === row.sourceProjectId
        );
      }),
    { message: "Historical verification output scope or ended ancestry differs." },
  ),
  Schema.makeFilter(
    (history) =>
      history.records.every(
        (row) =>
          row.kind !== "componentAssuranceSet" ||
          row.payloadJson === undefined ||
          parseProductComponentAssuranceSetHistory(row.payloadJson) !== null,
      ),
    { message: "Historical assurance set payload must retain exact sanitized ordered membership." },
  ),
);

const decodeTypedCliArchive = Schema.decodeUnknownExit(ProductCliAdoptionHistory);
const decodeCompleteDecisionProvenance = Schema.decodeUnknownExit(ProductDecisionProvenance, {
  onExcessProperty: "error",
});

function settledDecisionBundleVersion(bundle: {
  readonly schemaVersion: number;
  readonly intent: unknown;
}): boolean {
  const intent = bundle.intent;
  const provenance =
    typeof intent === "object" && intent !== null && "decisionProvenance" in intent
      ? intent.decisionProvenance
      : null;
  if (
    typeof provenance !== "object" ||
    provenance === null ||
    !("settledRevisions" in provenance)
  ) {
    return bundle.schemaVersion !== 15;
  }
  if (bundle.schemaVersion !== 15) return false;
  const result = decodeCompleteDecisionProvenance(provenance);
  return (
    Exit.isSuccess(result) &&
    !result.value.recordsTruncated &&
    result.value.recordCount === result.value.records.length &&
    result.value.settledRevisions?.recordsTruncated === false
  );
}

function typedCliBundleVersion(bundle: {
  readonly schemaVersion: number;
  readonly intent: unknown;
}): boolean {
  const intent = bundle.intent;
  const requiresTypedHistory = [10, 11, 12, 13, 14].includes(bundle.schemaVersion);
  if (typeof intent !== "object" || intent === null || !("cliAdoptionHistory" in intent))
    return !requiresTypedHistory;
  const history = intent.cliAdoptionHistory;
  if (bundle.schemaVersion === 15) return Exit.isSuccess(decodeTypedCliArchive(history));
  if (typeof history !== "object" || history === null) return !requiresTypedHistory;
  const version = "schemaVersion" in history ? history.schemaVersion : undefined;
  const records = "records" in history ? history.records : undefined;
  const contains = (kind: string) =>
    Array.isArray(records) &&
    records.some(
      (row: unknown) =>
        typeof row === "object" && row !== null && "kind" in row && row.kind === kind,
    );
  if (
    bundle.schemaVersion === 14 ||
    version === "legioncode-cli-adoption-history/v9" ||
    contains("originalSourceRestoration")
  ) {
    return (
      bundle.schemaVersion === 14 &&
      version === "legioncode-cli-adoption-history/v9" &&
      Exit.isSuccess(decodeTypedCliArchive(history))
    );
  }
  if (
    bundle.schemaVersion === 13 ||
    version === "legioncode-cli-adoption-history/v8" ||
    contains("sourceRevisionReturn")
  ) {
    return (
      bundle.schemaVersion === 13 &&
      version === "legioncode-cli-adoption-history/v8" &&
      Exit.isSuccess(decodeTypedCliArchive(history))
    );
  }
  if (
    bundle.schemaVersion === 12 ||
    version === "legioncode-cli-adoption-history/v7" ||
    contains("sourceRevisionReview")
  ) {
    return (
      bundle.schemaVersion === 12 &&
      version === "legioncode-cli-adoption-history/v7" &&
      Exit.isSuccess(decodeTypedCliArchive(history))
    );
  }
  if (
    bundle.schemaVersion === 11 ||
    version === "legioncode-cli-adoption-history/v6" ||
    contains("sourceTitleReconciliation")
  ) {
    return (
      bundle.schemaVersion === 11 &&
      version === "legioncode-cli-adoption-history/v6" &&
      Exit.isSuccess(decodeTypedCliArchive(history))
    );
  }
  if (
    bundle.schemaVersion === 10 ||
    version === "legioncode-cli-adoption-history/v5" ||
    contains("verificationOutputReceipt")
  ) {
    return (
      bundle.schemaVersion === 10 &&
      version === "legioncode-cli-adoption-history/v5" &&
      Exit.isSuccess(decodeTypedCliArchive(history))
    );
  }
  return true;
}

export const ProductIntentBundle = Schema.Struct({
  schemaVersion: Schema.Number,
  checksum: Schema.String,
  intent: Schema.Unknown,
}).check(
  Schema.makeFilter(typedCliBundleVersion, {
    message: "Typed CLI history requires its matching portable bundle version.",
  }),
  Schema.makeFilter(settledDecisionBundleVersion, {
    message: "Settled decision revision history requires its matching portable bundle version.",
  }),
);
export type ProductIntentBundle = typeof ProductIntentBundle.Type;

const ProductTargetAction = Schema.Union([
  Schema.Struct({ type: Schema.Literal("saveDraft"), target: ProductTargetContent }),
  Schema.Struct({
    type: Schema.Literal("submitDraft"),
    baselineId: TrimmedNonEmptyString,
  }),
  Schema.Struct({
    type: Schema.Literal("acceptBaseline"),
    baselineId: TrimmedNonEmptyString,
    digest: TrimmedNonEmptyString,
  }),
  Schema.Struct({
    type: Schema.Literal("linkCard"),
    cardId: TrimmedNonEmptyString,
    capabilityIds: IdList,
  }),
  Schema.Struct({ type: Schema.Literal("restoreIntent"), bundle: ProductIntentBundle }),
]);
export type ProductTargetAction = typeof ProductTargetAction.Type;

export const ProductTargetCommandInput = Schema.Struct({
  commandId: TrimmedNonEmptyString,
  projectId: ProjectId,
  expectedRevision: NonNegativeInt,
  expectedBaselineId: Schema.NullOr(TrimmedNonEmptyString),
  action: ProductTargetAction,
});
export type ProductTargetCommandInput = typeof ProductTargetCommandInput.Type;

const ProductTargetRevision = Schema.Struct({
  baselineId: TrimmedNonEmptyString,
  parentBaselineId: Schema.NullOr(TrimmedNonEmptyString),
  digest: TrimmedNonEmptyString,
  status: Schema.Literals(["draft", "inReview", "accepted"]),
  target: ProductTargetContent,
  acceptedBy: Schema.NullOr(TrimmedNonEmptyString),
  acceptedAt: Schema.NullOr(TrimmedNonEmptyString),
});

export const ProductTargetSnapshot = Schema.Struct({
  cliAdoptionHistorySummary: Schema.optionalKey(ProductCliAdoptionHistorySummary),
  acceptanceHistory: Schema.optional(ProductAcceptanceHistory),
  decisionProvenance: Schema.optional(ProductDecisionProvenance),
  projectId: ProjectId,
  revision: NonNegativeInt,
  accepted: Schema.NullOr(ProductTargetRevision),
  draft: Schema.NullOr(ProductTargetRevision),
  coverage: Schema.Array(Schema.Struct({ capabilityId: TrimmedNonEmptyString, cardIds: IdList })),
  legacyCardIds: IdList,
});
export type ProductTargetSnapshot = typeof ProductTargetSnapshot.Type;

export class ProductTargetRequestError extends Schema.TaggedError<ProductTargetRequestError>()(
  "ProductTargetRequestError",
  {
    code: Schema.Literals([
      "project_not_found",
      "revision_conflict",
      "baseline_conflict",
      "command_conflict",
      "invalid_input",
      "invalid_transition",
      "card_not_found",
      "internal_error",
    ]),
    message: Schema.String,
    currentRevision: Schema.optional(NonNegativeInt),
    currentBaselineId: Schema.optional(Schema.NullOr(TrimmedNonEmptyString)),
  },
) {}
