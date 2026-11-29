import * as Exit from "effect/Exit";
import * as Schema from "effect/Schema";

import { NonNegativeInt, PositiveInt, TrimmedNonEmptyString } from "./baseSchemas.ts";
import { WorkflowBoardComponentAssuranceSourceSubject } from "./workflowBoardComponentAssurance.ts";

export const ProductComponentAssuranceSetHistory = Schema.Struct({
  setDigest: TrimmedNonEmptyString,
  commandId: TrimmedNonEmptyString,
  cardRevision: PositiveInt,
  subjects: Schema.Array(WorkflowBoardComponentAssuranceSourceSubject).check(
    Schema.isMinLength(2),
    Schema.isMaxLength(16),
  ),
  members: Schema.Array(
    Schema.Struct({
      ordinal: NonNegativeInt,
      bindingDigest: TrimmedNonEmptyString,
      criterionId: TrimmedNonEmptyString,
      validatorId: TrimmedNonEmptyString,
    }),
  ).check(Schema.isMinLength(2), Schema.isMaxLength(16)),
  recordedBy: TrimmedNonEmptyString,
  recordedAt: TrimmedNonEmptyString,
}).check(
  Schema.makeFilter(
    (set) => {
      const first = set.subjects[0];
      return (
        first !== undefined &&
        set.subjects.length === set.members.length &&
        new Set(set.members.map((member) => member.criterionId)).size === set.members.length &&
        new Set(set.members.map((member) => member.validatorId)).size === set.members.length &&
        new Set(set.members.map((member) => member.bindingDigest)).size === set.members.length &&
        set.members.every((member, ordinal) => {
          const subject = set.subjects[ordinal];
          return (
            subject !== undefined &&
            member.ordinal === ordinal &&
            member.criterionId === subject.criterionId &&
            member.validatorId === subject.validatorId &&
            subject.sourceDigest === first.sourceDigest &&
            subject.assuranceManifestDigest === first.assuranceManifestDigest &&
            subject.sourcePlanSha256 === first.sourcePlanSha256
          );
        })
      );
    },
    { message: "Historical assurance set order or member scope differs." },
  ),
);
export type ProductComponentAssuranceSetHistory = typeof ProductComponentAssuranceSetHistory.Type;

const decode = Schema.decodeUnknownExit(ProductComponentAssuranceSetHistory, {
  onExcessProperty: "error",
});

export function parseProductComponentAssuranceSetHistory(
  payload: string | undefined,
): ProductComponentAssuranceSetHistory | null {
  if (payload === undefined || payload.length > 512 * 1_024) return null;
  try {
    const result = decode(JSON.parse(payload));
    return Exit.isSuccess(result) ? result.value : null;
  } catch {
    return null;
  }
}
