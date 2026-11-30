import * as Exit from "effect/Exit";
import * as Schema from "effect/Schema";
import { expect, it } from "vite-plus/test";

import { ProductCliAdoptionHistory, ProductIntentBundle } from "./workflowBoardProduct.ts";

const decisionProvenance = {
  historicalOnly: true,
  observationBoundary: "exportSnapshot",
  truncated: false,
  omittedLinkCount: 0,
  omitted: ["decisionText", "liveAuthority"],
  recordCount: 0,
  recordsTruncated: false,
  records: [],
  settledRevisions: {
    schemaVersion: 1,
    recordCount: 0,
    recordsTruncated: false,
    omittedRecordCount: 1,
    records: [],
  },
};

it("adds only complete passive settlements in Bundle 15 alongside valid older CLI history", () => {
  const decode = Schema.decodeUnknownExit(ProductIntentBundle);
  const hash = `sha256:${"a".repeat(64)}`;
  const row = {
    sourceProjectId: "source",
    baselineId: "baseline",
    baselineDigest: hash,
    cardId: "card",
    decisionId: "DEC-1",
    proposalId: "accepted-proposal",
    sourceRevision: 3,
    status: "accepted",
    previousAnswerDigest: hash,
    proposedAnswerDigest: `sha256:${"b".repeat(64)}`,
    reasonDigest: hash,
    sourceBindingDigest: hash,
    impactDigest: hash,
    proposalDigest: hash,
    proposedBy: "operator",
    proposedAt: "2026-11-29T00:00:00.001Z",
    settledBy: "reviewer",
    settledAt: "2026-11-29T00:00:00.002Z",
    acceptedRevision: 4,
    identityDigest: hash,
  };
  const history = {
    schemaVersion: 1,
    recordCount: 2,
    recordsTruncated: false,
    omittedRecordCount: 0,
    records: [
      row,
      { ...row, proposalId: "withdrawn-proposal", status: "withdrawn", acceptedRevision: null },
    ],
  };
  const cliAdoptionHistory = {
    schemaVersion: "legioncode-cli-adoption-history/v1",
    historicalOnly: true,
    observationBoundary: "exportSnapshot",
    restoredAuthority: "none",
    unavailableRecordCount: 0,
    omittedRecordCount: 0,
    omitted: [],
    records: [],
    digest: "manifest",
  };
  const bundle = (settledRevisions: unknown, schemaVersion = 15) => ({
    schemaVersion,
    checksum: hash,
    intent: { decisionProvenance: { ...decisionProvenance, settledRevisions }, cliAdoptionHistory },
  });
  expect(Exit.isSuccess(decode(bundle(history)))).toBe(true);
  expect(
    Exit.isSuccess(
      decode(bundle({ ...history, recordCount: 0, records: [], omittedRecordCount: 1 })),
    ),
  ).toBe(true);
  for (const invalid of [
    bundle(history, 14),
    bundle(undefined),
    bundle({ ...history, recordCount: 0, records: [] }),
    bundle({ ...history, recordsTruncated: true, records: [row] }),
    bundle({ ...history, records: [row, row] }),
    ...[
      { status: "pending" },
      { status: "withdrawn" },
      { acceptedRevision: 5 },
      { proposedAnswerDigest: hash },
      { reasonDigest: "unhashed" },
      { proposedBy: " operator" },
      { settledBy: "review\u0085er" },
      { settledAt: "2026-11-28T00:00:00.001Z" },
      { settledAt: "2026-11-29T00:00:00.002+00:00" },
      { settledAt: "2026-11-31T00:00:00Z" },
      { previousAnswer: "private text" },
      { actorSession: "private session" },
    ].map((overrides) =>
      bundle({ ...history, recordCount: 1, records: [{ ...row, ...overrides }] }),
    ),
    {
      ...bundle(history),
      intent: {
        ...bundle(history).intent,
        cliAdoptionHistory: {
          ...cliAdoptionHistory,
          schemaVersion: "legioncode-cli-adoption-history/v9",
        },
      },
    },
    {
      ...bundle(history),
      intent: {
        ...bundle(history).intent,
        decisionProvenance: { ...decisionProvenance, privateInput: "private text" },
      },
    },
  ]) {
    expect(Exit.isFailure(decode(invalid))).toBe(true);
  }
});

it("keeps component assurance history passive and refuses older schema kinds", () => {
  const decode = Schema.decodeUnknownExit(ProductCliAdoptionHistory);
  const record = {
    sourceProjectId: "source",
    cardId: "card",
    kind: "componentAssuranceReceipt",
    recordId: "receipt",
    payloadByteLength: 2,
    payloadDigest: "digest",
    payloadJson: "{}",
    identityDigest: "identity",
  };
  const archive = {
    schemaVersion: "legioncode-cli-adoption-history/v3",
    historicalOnly: true,
    observationBoundary: "exportSnapshot",
    restoredAuthority: "none",
    unavailableRecordCount: 0,
    omittedRecordCount: 0,
    omitted: [],
    records: [record],
    digest: "manifest",
  };
  expect(Exit.isSuccess(decode(archive))).toBe(true);
  for (const schemaVersion of [
    "legioncode-cli-adoption-history/v1",
    "legioncode-cli-adoption-history/v2",
  ]) {
    expect(Exit.isFailure(decode({ ...archive, schemaVersion }))).toBe(true);
  }
  expect(Exit.isFailure(decode({ ...archive, restoredAuthority: "live" }))).toBe(true);
  expect(
    Exit.isFailure(
      decode({ ...archive, records: [{ ...record, kind: "componentAssuranceHead" }] }),
    ),
  ).toBe(true);
  expect(
    Exit.isSuccess(
      decode({ ...archive, schemaVersion: "legioncode-cli-adoption-history/v1", records: [] }),
    ),
  ).toBe(true);
});

it("preserves ordered passive assurance sets only in their exact archive version", () => {
  const decode = Schema.decodeUnknownExit(ProductCliAdoptionHistory);
  const subject = (id: string) => ({
    sourceDigest: "source",
    assuranceManifestDigest: "manifest",
    specManifestDigest: "spec",
    sourcePlanPath: ".legion-cli/workflow/assurance.yaml",
    sourcePlanSha256: "plan",
    sourceMethodKey: `method-${id}`,
    sourceMethodSha256: "method",
    criterionId: `AC-${id}`,
    methodId: `method-${id}`,
    validatorId: `validator-${id}`,
    assetEntryId: "local-json",
    assetEntryDigest: "asset",
  });
  const payload = {
    setDigest: `sha256:${"a".repeat(64)}`,
    commandId: "bind-set",
    cardRevision: 3,
    subjects: [subject("1"), subject("2")],
    members: [0, 1].map((ordinal) => ({
      ordinal,
      bindingDigest: `sha256:${String(ordinal + 1).repeat(64)}`,
      criterionId: `AC-${ordinal + 1}`,
      validatorId: `validator-${ordinal + 1}`,
    })),
    recordedBy: "human",
    recordedAt: "2026-11-29T00:00:00Z",
  };
  const payloadJson = JSON.stringify(payload);
  const record = {
    sourceProjectId: "source",
    cardId: "card",
    kind: "componentAssuranceSet",
    recordId: payload.setDigest,
    payloadByteLength: payloadJson.length,
    payloadDigest: "payload",
    payloadJson,
    identityDigest: "identity",
  };
  const archive = {
    schemaVersion: "legioncode-cli-adoption-history/v4",
    historicalOnly: true,
    observationBoundary: "exportSnapshot",
    restoredAuthority: "none",
    unavailableRecordCount: 0,
    omittedRecordCount: 0,
    omitted: [],
    records: [record],
    digest: "manifest",
  };
  expect(Exit.isSuccess(decode(archive))).toBe(true);
  for (const schemaVersion of [
    "legioncode-cli-adoption-history/v1",
    "legioncode-cli-adoption-history/v2",
    "legioncode-cli-adoption-history/v3",
  ]) {
    expect(Exit.isFailure(decode({ ...archive, schemaVersion }))).toBe(true);
  }
  expect(Exit.isFailure(decode({ ...archive, records: [] }))).toBe(true);
  for (const changed of [
    { ...payload, recordedBySession: "private-session" },
    { ...payload, members: [payload.members[1], payload.members[0]] },
    { ...payload, subjects: [payload.subjects[0], payload.subjects[0]] },
  ]) {
    expect(
      Exit.isFailure(
        decode({ ...archive, records: [{ ...record, payloadJson: JSON.stringify(changed) }] }),
      ),
    ).toBe(true);
  }
});

it("requires an exact passive source review in bundle v12 and CLI history v7", () => {
  const digest = (letter: string) => `sha256:${letter.repeat(64)}`;
  const subject = {
    schemaVersion: 1,
    projectId: "source",
    cardId: "card",
    expectedRevision: 2,
    expectedSpecDigest: digest("a"),
    importedSourceDigest: digest("a"),
    currentSourceDigest: digest("b"),
    sourceSpecId: "selected-spec",
    sourceSpecPath: ".legion-cli/specs/selected.md",
    sourceSpecDigest: digest("b"),
    originalTitle: "Original",
    currentNativeTitle: "Original",
    proposedTitle: "Revised",
    subjectDigest: digest("c"),
  };
  const title = {
    commandId: "title",
    subject,
    revision: 3,
    specDigest: digest("b"),
    acceptedBy: "operator",
    acceptedAt: "2026-11-29T00:00:00Z",
  };
  const capture = (sourceDigest: string) => ({
    captureVersion: 1,
    sourceDigest,
    fileCount: 1,
    omittedFileCount: 0,
    manifestDigest: digest("c"),
  });
  const proof = {
    schemaVersion: 1,
    authority: "none",
    observationBoundary: "capturedSourceScan",
    receipt: title,
    cardRevision: 3,
    specDigest: title.specDigest,
    originalCapture: capture(digest("a")),
    currentCapture: capture(digest("b")),
    originalSpecDigest: digest("a"),
    reconstructedSpecDigest: digest("a"),
    reconstructedSourceDigest: digest("a"),
    capturedPartCount: 2,
    capturedSyntheticPartCount: 1,
    status: "proven",
    blockers: [],
    proofDigest: digest("c"),
  };
  const input = {
    commandId: "review",
    proposal: {
      schemaVersion: "selectedSpecTitle/v1",
      proposalId: "prepared",
      proof,
      expectedSourceEpoch: null,
      proposalDigest: digest("c"),
    },
    decision: "accept",
    reason: "Reviewed the exact raw source change.",
  };
  const accepted = {
    input,
    reviewedBy: "operator",
    reviewedAt: "2026-11-29T00:00:01Z",
    sourceRevision: { epochId: "review", subjectDigest: digest("c"), sourceDigest: digest("b") },
    mappingReceiptId: "source-review:review",
    receiptDigest: digest("c"),
  };
  const row = (kind: string, recordId: string, payload: unknown) => ({
    sourceProjectId: "source",
    cardId: "card",
    kind,
    recordId,
    payloadByteLength: JSON.stringify(payload).length,
    payloadDigest: digest("c"),
    payloadJson: JSON.stringify(payload),
    identityDigest: digest("c"),
  });
  const oldRow = row("sourceTitleReconciliation", "title", title);
  const bundle = (records: readonly unknown[], version = 12, historyVersion = 7) => ({
    schemaVersion: version,
    checksum: digest("c"),
    intent: {
      cliAdoptionHistory: {
        schemaVersion: `legioncode-cli-adoption-history/v${historyVersion}`,
        historicalOnly: true,
        observationBoundary: "exportSnapshot",
        restoredAuthority: "none",
        unavailableRecordCount: 0,
        omittedRecordCount: 0,
        omitted: [],
        records,
        digest: digest("c"),
      },
    },
  });
  const decode = Schema.decodeUnknownExit(ProductIntentBundle);
  const review = row("sourceRevisionReview", "review", accepted);
  expect(Exit.isSuccess(decode(bundle([oldRow, review])))).toBe(true);
  expect(Exit.isSuccess(decode(bundle([oldRow], 11, 6)))).toBe(true);
  const rejected = {
    ...accepted,
    input: { ...input, decision: "reject" },
    sourceRevision: null,
    mappingReceiptId: null,
  };
  expect(Exit.isSuccess(decode(bundle([row("sourceRevisionReview", "review", rejected)])))).toBe(
    true,
  );
  const returned = {
    input: {
      commandId: "return",
      subject: {
        schemaVersion: 1,
        projectId: "source",
        cardId: "card",
        expectedRevision: 6,
        expectedSpecDigest: proof.specDigest,
        expectedSourceEpoch: accepted.sourceRevision,
        genesisReviewCommandId: input.commandId,
        sourceCapture: proof.currentCapture,
        nativeTitle: title.subject.proposedTitle,
        subjectDigest: digest("d"),
      },
      reason: "Return the current source to an independently reviewed Spec.",
    },
    revision: 7,
    specDigest: proof.specDigest,
    sourceRevision: { epochId: "return", subjectDigest: digest("e"), sourceDigest: digest("b") },
    returnedBy: "operator",
    returnedAt: "2026-11-29T00:01:00Z",
    receiptDigest: digest("f"),
  };
  const returnRow = (receipt: unknown, sourceReview: unknown = accepted) =>
    row("sourceRevisionReturn", "return", { receipt, sourceReview });
  expect(Exit.isSuccess(decode(bundle([oldRow, review, returnRow(returned)], 13, 8)))).toBe(true);
  expect(Exit.isSuccess(decode(bundle([returnRow(returned)], 13, 8)))).toBe(true);
  const restored = {
    input: {
      commandId: "restore",
      reason: "The exact original source was restored.",
      subject: {
        schemaVersion: 1,
        projectId: "source",
        cardId: "card",
        expectedRevision: returned.revision,
        expectedSpecDigest: proof.specDigest,
        expectedSourceEpoch: returned.sourceRevision,
        genesisReviewCommandId: input.commandId,
        originalNativeSpecDigest: title.subject.expectedSpecDigest,
        originalCapture: proof.originalCapture,
        originalSourceSpec: {
          path: title.subject.sourceSpecPath,
          digest: proof.originalSpecDigest,
        },
        originalTitle: title.subject.originalTitle,
        currentNativeTitle: title.subject.proposedTitle,
        subjectDigest: digest("e"),
      },
    },
    revision: returned.revision + 1,
    specDigest: digest("d"),
    sourceRevision: { epochId: "restore", subjectDigest: digest("d"), sourceDigest: digest("a") },
    restoredBy: "operator",
    restoredAt: "2026-11-29T00:02:00Z",
    receiptDigest: digest("d"),
  };
  const restorationRow = (receipt: unknown) =>
    row("originalSourceRestoration", "restore", { receipt, sourceReview: accepted });
  const later = {
    ...returned,
    input: {
      ...returned.input,
      commandId: "later-return",
      subject: {
        ...returned.input.subject,
        expectedRevision: restored.revision + 2,
        expectedSpecDigest: restored.specDigest,
        expectedSourceEpoch: restored.sourceRevision,
        sourceCapture: proof.originalCapture,
        nativeTitle: title.subject.originalTitle,
      },
    },
    revision: restored.revision + 3,
    specDigest: restored.specDigest,
    sourceRevision: { ...restored.sourceRevision, epochId: "later-return" },
    returnedAt: "2026-11-29T00:03:00Z",
  };
  const laterRow = (originalSourceRestoration: unknown) =>
    row("sourceRevisionReturn", "later-return", {
      receipt: later,
      sourceReview: accepted,
      originalSourceRestoration,
    });
  for (const records of [
    [oldRow, review, returnRow(returned), restorationRow(restored), laterRow(restored)],
    [restorationRow(restored)],
    [laterRow(restored)],
  ]) {
    const legacy = bundle(records, 14, 9);
    expect(Exit.isSuccess(decode(legacy))).toBe(true);
    expect(
      Exit.isSuccess(
        decode({
          ...legacy,
          schemaVersion: 15,
          intent: { ...legacy.intent, decisionProvenance },
        }),
      ),
    ).toBe(true);
  }
  for (const value of [
    bundle([oldRow, review], 11, 7),
    bundle([oldRow, review], 12, 6),
    bundle([oldRow]),
    bundle([review, returnRow(returned)], 12, 8),
    bundle([review, returnRow(returned)], 13, 7),
    bundle([review], 13, 8),
    bundle([{ ...returnRow(returned), cardId: "foreign" }], 13, 8),
    bundle([returnRow(returned, rejected)], 13, 8),
    bundle([returnRow({ ...returned, actorSession: "private" })], 13, 8),
    bundle([returnRow({ ...returned, sourceRevision: accepted.sourceRevision })], 13, 8),
    bundle([restorationRow(restored)], 13, 9),
    bundle([restorationRow(restored)], 14, 8),
    bundle([returnRow(returned)], 14, 9),
    bundle([laterRow(restored)], 13, 8),
    bundle([laterRow({ ...restored, actorSession: "private" })], 14, 9),
    bundle([{ ...restorationRow(restored), sourceProjectId: "foreign" }], 14, 9),
    bundle([restorationRow({ ...restored, sourceRevision: returned.sourceRevision })], 14, 9),
    bundle([laterRow({ ...restored, restoredAt: "2026-11-29T00:04:00Z" })], 14, 9),
    bundle([{ ...review, cardId: "foreign" }]),
    bundle([
      row("sourceRevisionReview", "review", {
        ...rejected,
        mappingReceiptId: "source-review:review",
      }),
    ]),
    bundle([
      row("sourceRevisionReview", "review", {
        ...accepted,
        input: { ...input, actorSession: "private" },
      }),
    ]),
    bundle([
      row("sourceRevisionReview", "review", {
        ...accepted,
        input: {
          ...input,
          proposal: { ...input.proposal, proof: { ...proof, status: "blocked" } },
        },
      }),
    ]),
  ]) {
    expect(Exit.isFailure(decode(value))).toBe(true);
  }
});
