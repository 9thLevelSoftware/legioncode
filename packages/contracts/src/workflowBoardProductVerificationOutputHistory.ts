import * as Exit from "effect/Exit";
import * as Schema from "effect/Schema";
import { IsoDateTime, PositiveInt, TrimmedNonEmptyString } from "./baseSchemas.ts";
import { WorkflowBoardVerificationOutputReceipt } from "./workflowBoardVerificationOutput.ts";

const Sha256 = Schema.String.check(Schema.isPattern(/^sha256:[a-f0-9]{64}$/));
export const ProductVerificationOutputHistory = Schema.Struct({
  receipt: WorkflowBoardVerificationOutputReceipt,
  endedClaim: Schema.Struct({
    schema_version: Schema.Literal("legioncode-planned-check-claim/v1"),
    claim_id: TrimmedNonEmptyString,
    subject: Schema.Struct({
      project_id: TrimmedNonEmptyString,
      card_id: TrimmedNonEmptyString,
      check_id: TrimmedNonEmptyString,
      receipt_id: TrimmedNonEmptyString,
      checkout_digest: Sha256,
      card_revision: PositiveInt,
      plan_approval_id: TrimmedNonEmptyString,
      plan_digest: Sha256,
      spec_digest: Sha256,
      argv_digest: Sha256,
      source_snapshot_digest: Sha256,
      source_inputs_digest: Sha256,
      runner_digest: Sha256,
    }),
    host_epoch: TrimmedNonEmptyString,
    claimed_at: IsoDateTime,
    settlement: Schema.Struct({
      state: Schema.Literal("ended"),
      note: TrimmedNonEmptyString,
      settled_at: IsoDateTime,
    }),
    record_digest: Sha256,
  }),
}).check(
  Schema.makeFilter(
    (payload) => {
      const { receipt, endedClaim: claim } = payload;
      const { input } = receipt;
      const { source } = input;
      const subject = claim.subject;
      return (
        receipt.claimRecordDigest === claim.record_digest &&
        input.claimId === claim.claim_id &&
        input.receiptId === subject.receipt_id &&
        source.cardId === subject.card_id &&
        source.projectId === subject.project_id &&
        source.checkId === subject.check_id &&
        source.cardRevision === subject.card_revision &&
        source.planApprovalId === subject.plan_approval_id &&
        source.planDigest === subject.plan_digest &&
        source.specDigest === subject.spec_digest &&
        source.argvDigest === subject.argv_digest &&
        input.checkoutDigest === subject.checkout_digest &&
        input.runnerDigest === subject.runner_digest &&
        input.beforeProductSnapshotDigest === subject.source_snapshot_digest &&
        input.beforeSourceInputsDigest === subject.source_inputs_digest &&
        Date.parse(claim.claimed_at) <= Date.parse(claim.settlement.settled_at) &&
        Date.parse(claim.settlement.settled_at) <= Date.parse(receipt.recordedAt) &&
        input.beforeInventoryDigest !== input.afterInventoryDigest &&
        (input.before === null ||
          input.before.sha256 !== input.after.sha256 ||
          input.before.mode !== input.after.mode ||
          input.before.bytes !== input.after.bytes)
      );
    },
    { message: "Historical verification output must match its exact ended native Check." },
  ),
);
export type ProductVerificationOutputHistory = typeof ProductVerificationOutputHistory.Type;
const decode = Schema.decodeUnknownExit(ProductVerificationOutputHistory, {
  onExcessProperty: "error",
});
export function parseProductVerificationOutputHistory(
  payload: string | undefined,
): ProductVerificationOutputHistory | null {
  if (payload === undefined || payload.length > 512 * 1024) return null;
  try {
    const result = decode(JSON.parse(payload));
    return Exit.isSuccess(result) ? result.value : null;
  } catch {
    return null;
  }
}
