import type { ProductIntentBundle } from "@legioncode/contracts";
import { expect, it } from "vite-plus/test";

import {
  inspectArchivedCliExecutionEvidence,
  inspectArchivedValidatorSets,
  inspectArchivedVerificationOutputs,
} from "./workflowBoardArchive.ts";

it("retains bounded passive CLI execution details in their original card scope", () => {
  const sourcePath = ".legion-cli/workflow/evidence.yaml";
  const evidence = {
    source: { path: sourcePath, digest: "sha256:source" },
    schemaVersion: "legion-cli-workflow-evidence/v1",
    specId: "spec-a",
    approvalId: null,
    planFingerprint: "sha256:plan",
    productFingerprint: null,
    environmentFingerprint: null,
    documentStatus: "complete",
    updatedAt: "2026-11-29T00:00:00Z",
    executedAt: null,
    completedTaskIds: null,
    commands: [],
    omittedCommandCount: 0,
    omittedCommandsDigest: null,
    diagnostics: [],
  };
  const row = (id: string, receipt: Record<string, unknown> = {}) => {
    const payloadJson = JSON.stringify({
      historicalReceipts: [
        {
          id: "execution",
          kind: "execution",
          status: "historical",
          sourcePath,
          recordedAt: null,
          recordedBy: null,
          summary: "An imported evidence report",
          requiresNativeRevalidation: true,
          executionEvidence: evidence,
          ...receipt,
        },
      ],
    });
    return {
      sourceProjectId: "original-project",
      cardId: id,
      kind: "sourceProvenance",
      recordId: id,
      payloadJson,
      payloadByteLength: payloadJson.length,
      payloadDigest: "payload",
      identityDigest: "identity",
    };
  };
  const bundle: ProductIntentBundle = {
    schemaVersion: 6,
    checksum: "bundle",
    intent: {
      sourceProjectId: "restored-project",
      cliAdoptionHistory: {
        schemaVersion: "legioncode-cli-adoption-history/v1",
        historicalOnly: true,
        observationBoundary: "exportSnapshot",
        restoredAuthority: "none",
        unavailableRecordCount: 0,
        omittedRecordCount: 0,
        omitted: [],
        records: [
          ...Array.from({ length: 9 }, (_, index) => row(`card-${index}`)),
          row("foreign-source", { sourcePath: ".legion-cli/unrelated.yaml" }),
          row("invented-authority", { requiresNativeRevalidation: false }),
        ],
        digest: "archive",
      },
    },
  };
  const view = inspectArchivedCliExecutionEvidence(bundle, "restored-project");
  expect(view?.executions).toHaveLength(8);
  expect(view?.executions[0]).toEqual({
    sourceProjectId: "original-project",
    cardId: "card-0",
    receiptId: "execution",
    evidence,
  });
  expect(view?.unavailableRecordCount).toBe(2);
  expect(view?.omittedExecutionCount).toBe(1);
  expect(inspectArchivedCliExecutionEvidence(bundle, "original-project")).toBeNull();
});

function fixture(): ProductIntentBundle {
  const subject = (id: string) => ({
    sourceDigest: "source",
    assuranceManifestDigest: "manifest",
    specManifestDigest: "spec",
    sourcePlanPath: ".legion-cli/assurance.yaml",
    sourcePlanSha256: "plan",
    sourceMethodKey: `method-${id}`,
    sourceMethodSha256: "method",
    criterionId: `AC-${id}`,
    methodId: `method-${id}`,
    validatorId: `validator-${id}`,
    assetEntryId: "local-json",
    assetEntryDigest: "asset",
  });
  const row = (kind: string, recordId: string, payload: unknown, cardId = "card") => {
    const payloadJson = JSON.stringify(payload);
    return {
      sourceProjectId: "source",
      cardId,
      kind,
      recordId,
      payloadJson,
      payloadByteLength: payloadJson.length,
      payloadDigest: "payload",
      identityDigest: "identity",
    };
  };
  const receipt = (claimId: string, id: string, result: "passed" | "failed", cardId = "card") =>
    row(
      "componentAssuranceReceipt",
      claimId,
      {
        claimId,
        commandId: claimId,
        bindingDigest: `binding-${id}`,
        subject: {
          bindingDigest: `binding-${id}`,
          planApprovalId: "approval",
          nativePlanDigest: "plan",
          cardRevision: 3,
          methodEpoch: `selection-${id}`,
          checkoutDigest: "checkout",
          packetDigest: "packet",
          sourceSnapshotDigest: "snapshot",
        },
        phase: "settled",
        result,
        evidenceDigest: "evidence",
        recordedBy: "human",
        knowledgeInputs: [
          {
            unitId: "product-bytes",
            path: "data/product.json",
            mode: "native:666",
            observedFileDigest: "a".repeat(64),
            syntaxDigest: "b".repeat(64),
            projectionFormat: "legion-knowledge-bytes/v1",
            parserVersion: null,
          },
        ],
        claimedAt: "then",
        settledAt: "now",
      },
      cardId,
    );
  return {
    schemaVersion: 9,
    checksum: "bundle",
    intent: {
      sourceProjectId: "destination",
      cliAdoptionHistory: {
        schemaVersion: "legioncode-cli-adoption-history/v4",
        historicalOnly: true,
        observationBoundary: "exportSnapshot",
        restoredAuthority: "none",
        unavailableRecordCount: 0,
        omittedRecordCount: 0,
        omitted: [],
        digest: "archive",
        records: [
          row("componentAssuranceSet", "set", {
            setDigest: "set",
            commandId: "bind",
            cardRevision: 3,
            subjects: [subject("1"), subject("2")],
            members: [0, 1].map((ordinal) => ({
              ordinal,
              bindingDigest: `binding-${ordinal + 1}`,
              criterionId: `AC-${ordinal + 1}`,
              validatorId: `validator-${ordinal + 1}`,
            })),
            recordedBy: "human",
            recordedAt: "now",
          }),
          receipt("pass-first", "1", "passed"),
          receipt("fail-second", "2", "failed"),
          receipt("foreign-pass", "2", "passed", "foreign"),
        ],
      },
    },
  };
}

it("keeps archived outcomes bound to exact historical card and member identities", () => {
  const bundle = fixture();
  const view = inspectArchivedValidatorSets(bundle, "destination");
  expect(view?.sets[0]?.members.map((member) => member.criterionId)).toEqual(["AC-1", "AC-2"]);
  expect(
    view?.sets[0]?.members.map((member) => member.outcomes.map((outcome) => outcome.claimId)),
  ).toEqual([["pass-first"], ["fail-second"]]);
  expect(inspectArchivedValidatorSets(bundle, "foreign-project")).toBeNull();
});

it("reports unavailable historical payloads without inventing member outcomes", () => {
  const bundle = fixture();
  const intent = bundle.intent as {
    cliAdoptionHistory: { unavailableRecordCount: number; records: Array<Record<string, unknown>> };
  };
  const unavailable: Record<string, unknown> = {
    ...intent.cliAdoptionHistory.records[2],
    unavailableReason: "recordPayloadTooLarge",
    payloadByteLength: 600_000,
  };
  delete unavailable.payloadJson;
  delete unavailable.payloadDigest;
  intent.cliAdoptionHistory.records[2] = unavailable;
  intent.cliAdoptionHistory.unavailableRecordCount = 1;
  const view = inspectArchivedValidatorSets(bundle, "destination");
  expect(view?.sets[0]?.members[1]?.outcomes).toEqual([]);
  expect(view?.unavailableRecordCount).toBe(1);
});

function outputPayload() {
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

it("projects only bounded passive output metadata and refuses mismatched archive routing", () => {
  const record = (index: number) => {
    const value = outputPayload();
    value.receipt.input.receiptId = `receipt-${index}`;
    value.endedClaim.subject.receipt_id = `receipt-${index}`;
    const payloadJson = JSON.stringify(value);
    return {
      sourceProjectId: "source",
      cardId: "card",
      kind: "verificationOutputReceipt",
      recordId: `receipt-${index}`,
      payloadByteLength: payloadJson.length,
      payloadDigest: "payload",
      payloadJson,
      identityDigest: "identity",
    };
  };
  const unavailable = {
    sourceProjectId: "source",
    cardId: "card",
    kind: "verificationOutputReceipt",
    recordId: "unavailable",
    payloadByteLength: 600000,
    unavailableReason: "recordPayloadTooLarge",
    identityDigest: "identity",
  };
  const history = {
    schemaVersion: "legioncode-cli-adoption-history/v5",
    historicalOnly: true,
    observationBoundary: "exportSnapshot",
    restoredAuthority: "none",
    unavailableRecordCount: 1,
    omittedRecordCount: 2,
    omitted: ["archive-limit"],
    digest: "archive",
    records: [...Array.from({ length: 9 }, (_, index) => record(index)), unavailable],
  };
  const bundle: ProductIntentBundle = {
    schemaVersion: 10,
    checksum: "bundle",
    intent: { sourceProjectId: "destination", cliAdoptionHistory: history },
  };
  const view = inspectArchivedVerificationOutputs(bundle, "destination");
  expect(view?.observations).toHaveLength(8);
  expect(view?.observations[0]).toEqual({
    sourceProjectId: "source",
    cardId: "card",
    checkId: "check",
    taskId: "task",
    outputPath: "data/result.json",
    recordedAt: "2026-11-29T00:00:00Z",
    receiptDigest: `sha256:${"a".repeat(64)}`,
    before: null,
    after: { sha256: `sha256:${"a".repeat(64)}`, mode: "100644", bytes: 15 },
  });
  expect(view?.unavailableObservationCount).toBe(1);
  expect(view?.omittedObservationCount).toBe(1);
  expect(view?.omittedHistoryCount).toBe(2);
  expect(
    inspectArchivedVerificationOutputs(
      {
        ...bundle,
        schemaVersion: 15,
        intent: {
          sourceProjectId: "destination",
          cliAdoptionHistory: history,
          decisionProvenance: {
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
          },
        },
      },
      "destination",
    ),
  ).toEqual(view);
  expect(inspectArchivedVerificationOutputs(bundle, "foreign-project")).toBeNull();
  expect(
    inspectArchivedVerificationOutputs({ ...bundle, schemaVersion: 9 }, "destination"),
  ).toBeNull();
  const wrong = record(0);
  wrong.cardId = "foreign-card";
  expect(
    inspectArchivedVerificationOutputs(
      {
        ...bundle,
        intent: {
          sourceProjectId: "destination",
          cliAdoptionHistory: { ...history, records: [wrong] },
        },
      },
      "destination",
    ),
  ).toBeNull();
  const privatePayload = record(0);
  privatePayload.payloadJson = JSON.stringify({ ...outputPayload(), ownerToken: "private" });
  expect(
    inspectArchivedVerificationOutputs(
      {
        ...bundle,
        intent: {
          sourceProjectId: "destination",
          cliAdoptionHistory: { ...history, records: [privatePayload] },
        },
      },
      "destination",
    ),
  ).toBeNull();
  expect(inspectArchivedVerificationOutputs(fixture(), "destination")?.observations).toEqual([]);
});
