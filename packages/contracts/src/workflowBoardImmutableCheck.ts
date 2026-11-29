import * as Schema from "effect/Schema";
import { TrimmedNonEmptyString } from "./baseSchemas.ts";

const Sha256 = TrimmedNonEmptyString.check(
  Schema.makeFilter((digest) => /^sha256:[a-f0-9]{64}$/.test(digest), {
    message: "Expected a lowercase SHA-256 digest.",
  }),
);

export const WorkflowBoardImmutableCheckCandidate = Schema.Struct({
  checkId: TrimmedNonEmptyString,
  path: TrimmedNonEmptyString,
  digest: Sha256,
});
export type WorkflowBoardImmutableCheckCandidate = typeof WorkflowBoardImmutableCheckCandidate.Type;

export const WorkflowBoardImmutableCheckCandidates = Schema.Array(
  WorkflowBoardImmutableCheckCandidate,
).check(Schema.isMaxLength(20));

export const WorkflowBoardImmutableCheckInputReceipt = Schema.Struct({
  path: TrimmedNonEmptyString,
  digest: Sha256,
  sandboxDigest: Sha256,
});
