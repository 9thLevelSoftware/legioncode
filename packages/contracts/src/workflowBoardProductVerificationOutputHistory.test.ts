import * as Exit from "effect/Exit";
import * as Schema from "effect/Schema";
import { expect, it } from "vite-plus/test";
import {
  ProductCliAdoptionHistory,
  ProductIntentBundle,
  parseProductVerificationOutputHistory,
} from "./workflowBoardProduct.ts";

function payload() {
  const hash = `sha256:${"a".repeat(64)}`;
  const other = `sha256:${"b".repeat(64)}`;
  const time = "2026-11-29T00:00:00Z";
  const source = {
    projectId: "source",
    cardId: "card",
    cardRevision: 1,
    planApprovalId: "plan",
    planDigest: hash,
    specDigest: hash,
    planMappingDigest: hash,
    sourceDigest: hash,
    planManifestDigest: hash,
    sourceSpecId: "spec",
    sourceTaskKey: "task",
    sourceTaskDigest: hash,
    sourceRefs: [{ path: "source/task.md", digest: hash }],
    taskId: "task",
    checkId: "check",
    commandIndex: 0,
    argvDigest: hash,
    commandFingerprint: "a".repeat(64),
    taskContractDigest: hash,
    outputPath: "data/result.json",
  };
  return {
    receipt: {
      schemaVersion: "legioncode-verification-output-receipt/v1",
      input: {
        source,
        commandId: "command",
        requestDigest: hash,
        claimId: "claim",
        receiptId: "receipt",
        checkoutDigest: hash,
        runnerDigest: hash,
        beforeProductSnapshotDigest: hash,
        afterProductSnapshotDigest: hash,
        beforeSourceInputsDigest: hash,
        afterSourceInputsDigest: hash,
        beforeInventoryDigest: hash,
        afterInventoryDigest: other,
        exitCode: 0,
        stdoutDigest: hash,
        before: null,
        after: { sha256: hash, mode: "100644", bytes: 15 },
        integrity: "untrusted",
        confidentiality: "sealed",
        observedBoundary: "native-check-product-inputs-plus-exact-output/v1",
      },
      claimRecordDigest: hash,
      recordedAt: time,
      receiptDigest: hash,
    },
    endedClaim: {
      schema_version: "legioncode-planned-check-claim/v1",
      claim_id: "claim",
      subject: {
        project_id: "source",
        card_id: "card",
        check_id: "check",
        receipt_id: "receipt",
        checkout_digest: hash,
        card_revision: 1,
        plan_approval_id: "plan",
        plan_digest: hash,
        spec_digest: hash,
        argv_digest: hash,
        source_snapshot_digest: hash,
        source_inputs_digest: hash,
        runner_digest: hash,
      },
      host_epoch: "original-host-instance",
      claimed_at: time,
      settlement: { state: "ended", note: "Observed exact owned completion", settled_at: time },
      record_digest: hash,
    },
  };
}

it("requires exact passive output ancestry and its v5 class while preserving older archives", () => {
  const original = payload();
  const raw = JSON.stringify(original);
  expect(parseProductVerificationOutputHistory(raw)).not.toBeNull();
  const record = {
    sourceProjectId: "source",
    cardId: "card",
    kind: "verificationOutputReceipt",
    recordId: "receipt",
    payloadByteLength: raw.length,
    payloadDigest: "digest",
    payloadJson: raw,
    identityDigest: "identity",
  };
  const archive = {
    schemaVersion: "legioncode-cli-adoption-history/v5",
    historicalOnly: true,
    observationBoundary: "exportSnapshot",
    restoredAuthority: "none",
    unavailableRecordCount: 0,
    omittedRecordCount: 0,
    omitted: [],
    records: [record],
    digest: "manifest",
  };
  const decode = Schema.decodeUnknownExit(ProductCliAdoptionHistory);
  expect(Exit.isSuccess(decode(archive))).toBe(true);
  const decodeBundle = Schema.decodeUnknownExit(ProductIntentBundle);
  const bundle = {
    schemaVersion: 10,
    checksum: "checksum",
    intent: { cliAdoptionHistory: archive },
  };
  expect(Exit.isSuccess(decodeBundle(bundle))).toBe(true);
  const first = original.receipt.input.source.specDigest;
  const second = original.receipt.input.afterInventoryDigest;
  const receipt = {
    commandId: "accept-title",
    subject: {
      schemaVersion: 1,
      projectId: "source",
      cardId: "card",
      expectedRevision: 2,
      expectedSpecDigest: first,
      importedSourceDigest: first,
      currentSourceDigest: second,
      sourceSpecId: "source-spec",
      sourceSpecPath: ".legion-cli/specs/source-spec/SPEC.md",
      sourceSpecDigest: second,
      originalTitle: "Original",
      currentNativeTitle: "Original",
      proposedTitle: "Changed title",
      subjectDigest: second,
    },
    revision: 3,
    specDigest: second,
    acceptedBy: "human",
    acceptedAt: original.receipt.recordedAt,
  };
  const titleRow = {
    ...record,
    kind: "sourceTitleReconciliation",
    recordId: receipt.commandId,
    payloadJson: JSON.stringify(receipt),
    payloadByteLength: JSON.stringify(receipt).length,
  };
  const mixed = {
    ...archive,
    schemaVersion: "legioncode-cli-adoption-history/v6",
    records: [record, titleRow],
  };
  const newer = { ...bundle, schemaVersion: 11, intent: { cliAdoptionHistory: mixed } };
  expect(Exit.isSuccess(decodeBundle(newer))).toBe(true);
  expect(Exit.isFailure(decodeBundle({ ...newer, schemaVersion: 10 }))).toBe(true);
  expect(Exit.isFailure(decode({ ...mixed, records: [record] }))).toBe(true);
  expect(
    Exit.isFailure(decode({ ...mixed, records: [{ ...titleRow, sourceProjectId: "foreign" }] })),
  ).toBe(true);
  expect(
    Exit.isFailure(
      decode({
        ...mixed,
        records: [
          {
            ...titleRow,
            payloadJson: JSON.stringify({ ...receipt, acceptedBySession: "private" }),
          },
        ],
      }),
    ),
  ).toBe(true);
  expect(Exit.isFailure(decodeBundle({ ...bundle, schemaVersion: 9 }))).toBe(true);
  expect(Exit.isFailure(decodeBundle({ ...bundle, intent: {} }))).toBe(true);
  expect(
    Exit.isFailure(
      decodeBundle({
        ...bundle,
        intent: {
          cliAdoptionHistory: { ...archive, schemaVersion: "legioncode-cli-adoption-history/v4" },
        },
      }),
    ),
  ).toBe(true);
  expect(Exit.isSuccess(decodeBundle({ schemaVersion: 9, checksum: "legacy", intent: {} }))).toBe(
    true,
  );

  for (const schemaVersion of [
    "legioncode-cli-adoption-history/v1",
    "legioncode-cli-adoption-history/v2",
    "legioncode-cli-adoption-history/v3",
    "legioncode-cli-adoption-history/v4",
  ]) {
    expect(Exit.isFailure(decode({ ...archive, schemaVersion }))).toBe(true);
  }
  expect(Exit.isFailure(decode({ ...archive, records: [] }))).toBe(true);
  expect(Exit.isFailure(decode({ ...archive, records: [{ ...record, cardId: "foreign" }] }))).toBe(
    true,
  );
  for (const change of [
    { ...original, endedClaim: { ...original.endedClaim, claim_id: "foreign" } },
    {
      ...original,
      endedClaim: {
        ...original.endedClaim,
        settlement: { ...original.endedClaim.settlement, state: "neverStarted" },
      },
    },
    { ...original, endedClaim: { ...original.endedClaim, owner_token: "forbidden" } },
    {
      ...original,
      receipt: { ...original.receipt, input: { ...original.receipt.input, argv: ["untrusted"] } },
    },
    {
      ...original,
      receipt: {
        ...original.receipt,
        input: {
          ...original.receipt.input,
          afterInventoryDigest: original.receipt.input.beforeInventoryDigest,
        },
      },
    },
  ])
    expect(parseProductVerificationOutputHistory(JSON.stringify(change))).toBeNull();
  expect(
    Exit.isSuccess(
      decode({ ...archive, schemaVersion: "legioncode-cli-adoption-history/v1", records: [] }),
    ),
  ).toBe(true);
});
