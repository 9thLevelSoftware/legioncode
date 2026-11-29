import {
  ProductCliAdoptionHistory,
  WorkflowBoardComponentAssuranceRunSubject,
  WorkflowBoardKnowledgeObservation,
  WorkflowBoardComponentAssuranceVerdict,
  WorkflowBoardCliImportHistoricalReceipt,
  parseProductComponentAssuranceSetHistory,
  parseProductVerificationOutputHistory,
  parseArchivedCliTitleReconciliation,
  parseArchivedCliTitleSourceReview,
  parseArchivedCliSourceReturn,
  parseArchivedCliOriginalSourceRestoration,
  type WorkflowBoardCliOriginalSourceRestorationReceipt,
  type WorkflowBoardCliTitleReconciliationReceipt,
  type WorkflowBoardCliSourceReturnReceipt,
  type WorkflowBoardCliHistoricalExecutionEvidence,
  type WorkflowBoardCliTitleSourceReviewReceipt,
  type WorkflowBoardVerificationOutputReceipt,
  type ProductIntentBundle,
} from "@legioncode/contracts";
import * as Exit from "effect/Exit";
import * as Schema from "effect/Schema";

const decodeIntent = Schema.decodeUnknownExit(
  Schema.Struct({
    sourceProjectId: Schema.String,
    cliAdoptionHistory: ProductCliAdoptionHistory,
  }),
);

const typedCliBundleVersions = new Map<string, number>([
  ["legioncode-cli-adoption-history/v5", 10],
  ["legioncode-cli-adoption-history/v6", 11],
  ["legioncode-cli-adoption-history/v7", 12],
  ["legioncode-cli-adoption-history/v8", 13],
  ["legioncode-cli-adoption-history/v9", 14],
]);

function hasTypedCliBundleVersion(
  bundle: ProductIntentBundle,
  history: typeof ProductCliAdoptionHistory.Type,
  minimumBundleVersion: number,
) {
  const cliBundleVersion = typedCliBundleVersions.get(history.schemaVersion);
  return (
    cliBundleVersion !== undefined &&
    cliBundleVersion >= minimumBundleVersion &&
    (bundle.schemaVersion === cliBundleVersion || bundle.schemaVersion === 15)
  );
}

const decodeArchivedProvenance = Schema.decodeUnknownExit(
  Schema.Struct({
    historicalReceipts: Schema.optionalKey(Schema.Array(WorkflowBoardCliImportHistoricalReceipt)),
  }),
);
const decodeReceipt = Schema.decodeUnknownExit(
  Schema.Struct({
    knowledgeInputs: Schema.optionalKey(
      Schema.Array(WorkflowBoardKnowledgeObservation).check(Schema.isMaxLength(1)),
    ),
    claimId: Schema.String,
    commandId: Schema.String,
    bindingDigest: Schema.String,
    subject: WorkflowBoardComponentAssuranceRunSubject,
    phase: Schema.Literal("settled"),
    result: WorkflowBoardComponentAssuranceVerdict,
    evidenceDigest: Schema.NullOr(Schema.String),
    recordedBy: Schema.String,
    claimedAt: Schema.String,
    settledAt: Schema.String,
  }),
  { onExcessProperty: "error" },
);

export type ArchivedValidatorOutcome = {
  readonly claimId: string;
  readonly result: "passed" | "failed" | "unavailable";
  readonly settledAt: string;
};
export type ArchivedValidatorMember = {
  readonly ordinal: number;
  readonly criterionId: string;
  readonly validatorId: string;
  readonly bindingDigest: string;
  readonly outcomes: ReadonlyArray<ArchivedValidatorOutcome>;
  readonly omittedOutcomeCount: number;
};
export type ArchivedValidatorSet = {
  readonly cardId: string;
  readonly sourceProjectId: string;
  readonly setDigest: string;
  readonly members: ReadonlyArray<ArchivedValidatorMember>;
};
export type ArchivedValidatorInspection = {
  readonly sets: ReadonlyArray<ArchivedValidatorSet>;
  readonly omittedSetCount: number;
  readonly unavailableRecordCount: number;
};

function receipt(payload: string | undefined) {
  if (payload === undefined || payload.length > 512 * 1_024) return null;
  try {
    const result = decodeReceipt(JSON.parse(payload));
    return Exit.isSuccess(result) ? result.value : null;
  } catch {
    return null;
  }
}

export function inspectArchivedValidatorSets(
  bundle: ProductIntentBundle,
  expectedProjectId: string,
): ArchivedValidatorInspection | null {
  const decoded = decodeIntent(bundle.intent);
  if (Exit.isFailure(decoded) || decoded.value.sourceProjectId !== expectedProjectId) return null;
  const history = decoded.value.cliAdoptionHistory;
  const rows = history.records.filter((row) => row.kind === "componentAssuranceSet");
  let unavailable = history.unavailableRecordCount;
  const outcomesByBinding = new Map<string, ArchivedValidatorOutcome[]>();
  for (const record of history.records) {
    if (record.kind !== "componentAssuranceReceipt") continue;
    const observed = receipt(record.payloadJson);
    if (
      observed === null ||
      observed.subject.bindingDigest !== observed.bindingDigest ||
      observed.claimId !== record.recordId
    ) {
      unavailable += record.payloadJson === undefined ? 0 : 1;
      continue;
    }
    const key = JSON.stringify([record.sourceProjectId, record.cardId, observed.bindingDigest]);
    const outcomes = outcomesByBinding.get(key) ?? [];
    outcomes.push({
      claimId: observed.claimId,
      result: observed.result,
      settledAt: observed.settledAt,
    });
    outcomesByBinding.set(key, outcomes);
  }
  const sets: ArchivedValidatorSet[] = [];
  for (const row of rows.slice(0, 8)) {
    const set = parseProductComponentAssuranceSetHistory(row.payloadJson);
    if (set === null) continue;
    if (set.setDigest !== row.recordId) return null;
    const members = set.members.map((member): ArchivedValidatorMember => {
      const outcomes =
        outcomesByBinding.get(
          JSON.stringify([row.sourceProjectId, row.cardId, member.bindingDigest]),
        ) ?? [];
      return {
        ...member,
        outcomes: outcomes.slice(0, 4),
        omittedOutcomeCount: Math.max(0, outcomes.length - 4),
      };
    });
    sets.push({
      cardId: row.cardId,
      sourceProjectId: row.sourceProjectId,
      setDigest: set.setDigest,
      members,
    });
  }
  return {
    sets,
    omittedSetCount: Math.max(0, rows.length - 8),
    unavailableRecordCount: unavailable,
  };
}

export type ArchivedVerificationOutput = {
  readonly sourceProjectId: string;
  readonly cardId: string;
  readonly checkId: string;
  readonly taskId: string;
  readonly outputPath: string;
  readonly recordedAt: string;
  readonly receiptDigest: string;
  readonly before: WorkflowBoardVerificationOutputReceipt["input"]["before"];
  readonly after: WorkflowBoardVerificationOutputReceipt["input"]["after"];
};
export type ArchivedVerificationOutputInspection = {
  readonly observations: ReadonlyArray<ArchivedVerificationOutput>;
  readonly unavailableObservationCount: number;
  readonly omittedObservationCount: number;
  readonly omittedHistoryCount: number;
};

export function inspectArchivedVerificationOutputs(
  bundle: ProductIntentBundle,
  expectedProjectId: string,
): ArchivedVerificationOutputInspection | null {
  const decoded = decodeIntent(bundle.intent);
  if (Exit.isFailure(decoded) || decoded.value.sourceProjectId !== expectedProjectId) return null;
  const history = decoded.value.cliAdoptionHistory;
  const rows = history.records.filter((row) => row.kind === "verificationOutputReceipt");
  if (rows.length > 0 && !hasTypedCliBundleVersion(bundle, history, 10)) return null;
  const available = rows.filter((row) => row.payloadJson !== undefined);
  const observations: ArchivedVerificationOutput[] = [];
  for (const row of available.slice(0, 8)) {
    const payload = parseProductVerificationOutputHistory(row.payloadJson);
    if (payload === null) return null;
    const { receipt } = payload;
    observations.push({
      sourceProjectId: row.sourceProjectId,
      cardId: row.cardId,
      checkId: receipt.input.source.checkId,
      taskId: receipt.input.source.taskId,
      outputPath: receipt.input.source.outputPath,
      recordedAt: receipt.recordedAt,
      receiptDigest: receipt.receiptDigest,
      before: receipt.input.before,
      after: receipt.input.after,
    });
  }
  return {
    observations,
    unavailableObservationCount: rows.length - available.length,
    omittedObservationCount: Math.max(0, available.length - 8),
    omittedHistoryCount: history.omittedRecordCount,
  };
}

export type ArchivedCliTitleInspection = {
  readonly receipts: readonly WorkflowBoardCliTitleReconciliationReceipt[];
  readonly unavailableCount: number;
  readonly omittedCount: number;
};

export function inspectArchivedCliTitleReconciliations(
  bundle: ProductIntentBundle,
  expectedProjectId: string,
): ArchivedCliTitleInspection | null {
  const decoded = decodeIntent(bundle.intent);
  if (Exit.isFailure(decoded) || decoded.value.sourceProjectId !== expectedProjectId) return null;
  const history = decoded.value.cliAdoptionHistory;
  const rows = history.records.filter((row) => row.kind === "sourceTitleReconciliation");
  if (rows.length > 0 && !hasTypedCliBundleVersion(bundle, history, 11)) return null;
  const available = rows.filter((row) => row.payloadJson !== undefined);
  const receipts: WorkflowBoardCliTitleReconciliationReceipt[] = [];
  for (const row of available.slice(0, 8)) {
    const receipt = parseArchivedCliTitleReconciliation(row.payloadJson);
    if (receipt === null) return null;
    receipts.push(receipt);
  }
  return {
    receipts,
    unavailableCount: rows.length - available.length,
    omittedCount: history.omittedRecordCount + Math.max(0, available.length - 8),
  };
}

export type ArchivedCliSourceReviewInspection = {
  readonly receipts: readonly WorkflowBoardCliTitleSourceReviewReceipt[];
  readonly unavailableCount: number;
  readonly omittedCount: number;
};

export function inspectArchivedCliSourceReviews(
  bundle: ProductIntentBundle,
  expectedProjectId: string,
): ArchivedCliSourceReviewInspection | null {
  const decoded = decodeIntent(bundle.intent);
  if (Exit.isFailure(decoded) || decoded.value.sourceProjectId !== expectedProjectId) return null;
  const history = decoded.value.cliAdoptionHistory;
  const rows = history.records.filter((row) => row.kind === "sourceRevisionReview");
  if (rows.length > 0 && !hasTypedCliBundleVersion(bundle, history, 12)) return null;
  const available = rows.filter((row) => row.payloadJson !== undefined);
  const receipts: WorkflowBoardCliTitleSourceReviewReceipt[] = [];
  for (const row of available.slice(0, 8)) {
    const receipt = parseArchivedCliTitleSourceReview(row.payloadJson);
    if (receipt === null) return null;
    receipts.push(receipt);
  }
  return {
    receipts,
    unavailableCount: rows.length - available.length,
    omittedCount: history.omittedRecordCount + Math.max(0, available.length - 8),
  };
}

export type ArchivedCliSourceReturnInspection = {
  readonly receipts: readonly WorkflowBoardCliSourceReturnReceipt[];
  readonly unavailableCount: number;
  readonly omittedCount: number;
};

export function inspectArchivedCliSourceReturns(
  bundle: ProductIntentBundle,
  expectedProjectId: string,
): ArchivedCliSourceReturnInspection | null {
  const decoded = decodeIntent(bundle.intent);
  if (Exit.isFailure(decoded) || decoded.value.sourceProjectId !== expectedProjectId) return null;
  const history = decoded.value.cliAdoptionHistory;
  const rows = history.records.filter((row) => row.kind === "sourceRevisionReturn");
  if (rows.length > 0 && !hasTypedCliBundleVersion(bundle, history, 13)) return null;
  const available = rows.filter((row) => row.payloadJson !== undefined);
  const receipts: WorkflowBoardCliSourceReturnReceipt[] = [];
  for (const row of available.slice(0, 8)) {
    const record = parseArchivedCliSourceReturn(row.payloadJson);
    if (record === null) return null;
    receipts.push(record.receipt);
  }
  return {
    receipts,
    unavailableCount: rows.length - available.length,
    omittedCount: history.omittedRecordCount + Math.max(0, available.length - 8),
  };
}

export type ArchivedCliOriginalSourceRestorationInspection = {
  readonly receipts: readonly WorkflowBoardCliOriginalSourceRestorationReceipt[];
  readonly unavailableCount: number;
  readonly omittedCount: number;
};

export function inspectArchivedCliOriginalSourceRestorations(
  bundle: ProductIntentBundle,
  expectedProjectId: string,
): ArchivedCliOriginalSourceRestorationInspection | null {
  const decoded = decodeIntent(bundle.intent);
  if (Exit.isFailure(decoded) || decoded.value.sourceProjectId !== expectedProjectId) return null;
  const history = decoded.value.cliAdoptionHistory;
  if (!hasTypedCliBundleVersion(bundle, history, 14)) {
    return bundle.schemaVersion === 14 ||
      history.schemaVersion === "legioncode-cli-adoption-history/v9"
      ? null
      : { receipts: [], unavailableCount: 0, omittedCount: 0 };
  }

  const receipts = new Map<string, WorkflowBoardCliOriginalSourceRestorationReceipt>();
  const unavailable = new Set<string>();
  for (const row of history.records) {
    const key = JSON.stringify([row.sourceProjectId, row.cardId, row.recordId]);
    if (row.kind === "originalSourceRestoration") {
      if (row.payloadJson === undefined) {
        unavailable.add(key);
        continue;
      }
      const record = parseArchivedCliOriginalSourceRestoration(row.payloadJson);
      if (record === null) return null;
      const alias = receipts.get(key);
      if (alias && alias.receiptDigest !== record.receipt.receiptDigest) return null;
      receipts.set(key, record.receipt);
    } else if (row.kind === "sourceRevisionReturn" && row.payloadJson !== undefined) {
      const record = parseArchivedCliSourceReturn(row.payloadJson);
      if (record === null) return null;
      const restoration = record.originalSourceRestoration;
      if (restoration === undefined) continue;
      const originalKey = JSON.stringify([
        row.sourceProjectId,
        row.cardId,
        restoration.input.commandId,
      ]);
      const alias = receipts.get(originalKey);
      if (alias && alias.receiptDigest !== restoration.receiptDigest) return null;
      receipts.set(originalKey, restoration);
    }
  }

  for (const key of receipts.keys()) unavailable.delete(key);
  return {
    receipts: [...receipts.values()].slice(0, 8),
    unavailableCount: unavailable.size,
    omittedCount: history.omittedRecordCount + Math.max(0, receipts.size - 8),
  };
}

export type ArchivedCliExecutionEvidence = {
  readonly sourceProjectId: string;
  readonly cardId: string;
  readonly receiptId: string;
  readonly evidence: WorkflowBoardCliHistoricalExecutionEvidence;
};

export type ArchivedCliExecutionEvidenceInspection = {
  readonly executions: readonly ArchivedCliExecutionEvidence[];
  readonly unavailableRecordCount: number;
  readonly omittedExecutionCount: number;
};

export function inspectArchivedCliExecutionEvidence(
  bundle: ProductIntentBundle,
  expectedProjectId: string,
): ArchivedCliExecutionEvidenceInspection | null {
  const decoded = decodeIntent(bundle.intent);
  if (Exit.isFailure(decoded) || decoded.value.sourceProjectId !== expectedProjectId) return null;
  const executions: ArchivedCliExecutionEvidence[] = [];
  let unavailableRecordCount = 0;
  let omittedExecutionCount = 0;
  for (const row of decoded.value.cliAdoptionHistory.records) {
    if (row.kind !== "sourceProvenance") continue;
    try {
      if (row.payloadJson === undefined || row.payloadJson.length > 512 * 1024) {
        unavailableRecordCount++;
        continue;
      }
      const provenance = decodeArchivedProvenance(JSON.parse(row.payloadJson));
      if (Exit.isFailure(provenance)) {
        unavailableRecordCount++;
        continue;
      }
      for (const receipt of provenance.value.historicalReceipts ?? []) {
        if (receipt.executionEvidence === undefined) continue;
        if (executions.length >= 8) {
          omittedExecutionCount++;
          continue;
        }
        executions.push({
          sourceProjectId: row.sourceProjectId,
          cardId: row.cardId,
          receiptId: receipt.id,
          evidence: receipt.executionEvidence,
        });
      }
    } catch {
      unavailableRecordCount++;
    }
  }
  return { executions, unavailableRecordCount, omittedExecutionCount };
}
