import * as Exit from "effect/Exit";
import * as Schema from "effect/Schema";

import {
  CommandId,
  IsoDateTime,
  PositiveInt,
  ProjectId,
  TrimmedNonEmptyString,
} from "./baseSchemas.ts";
import { WorkflowCardId } from "./workflowBoard.ts";
import { WorkflowBoardArtifactKey } from "./workflowBoardPlanning.ts";

const Digest = Schema.String.check(Schema.isPattern(/^sha256:[a-f0-9]{64}$/));
const Title = TrimmedNonEmptyString.check(Schema.isMaxLength(512));

export const WorkflowBoardGetCliTitleReconciliationInput = Schema.Struct({
  projectId: ProjectId,
  cardId: WorkflowCardId,
});

export const WorkflowBoardCliTitleReconciliation = Schema.Struct({
  ...WorkflowBoardGetCliTitleReconciliationInput.fields,
  schemaVersion: Schema.Literal(1),
  expectedRevision: PositiveInt,
  expectedSpecDigest: Digest,
  importedSourceDigest: Digest,
  currentSourceDigest: Digest,
  sourceSpecId: TrimmedNonEmptyString,
  sourceSpecPath: WorkflowBoardArtifactKey,
  sourceSpecDigest: Digest,
  originalTitle: Title,
  currentNativeTitle: Title,
  proposedTitle: Title,
  subjectDigest: Digest,
});
export type WorkflowBoardCliTitleReconciliation = typeof WorkflowBoardCliTitleReconciliation.Type;

export const WorkflowBoardAcceptCliTitleReconciliationInput = Schema.Struct({
  commandId: CommandId,
  subject: WorkflowBoardCliTitleReconciliation,
});
export type WorkflowBoardAcceptCliTitleReconciliationInput =
  typeof WorkflowBoardAcceptCliTitleReconciliationInput.Type;

export const WorkflowBoardCliTitleReconciliationReceipt = Schema.Struct({
  commandId: CommandId,
  subject: WorkflowBoardCliTitleReconciliation,
  revision: PositiveInt,
  specDigest: Digest,
  acceptedBy: TrimmedNonEmptyString,
  acceptedAt: IsoDateTime,
});
export type WorkflowBoardCliTitleReconciliationReceipt =
  typeof WorkflowBoardCliTitleReconciliationReceipt.Type;

export const WorkflowBoardCliTitleReconciliationHistory = Schema.Struct({
  receipts: Schema.Array(WorkflowBoardCliTitleReconciliationReceipt).check(Schema.isMaxLength(20)),
  truncated: Schema.Boolean,
});

const decodeArchivedTitleReconciliation = Schema.decodeUnknownExit(
  WorkflowBoardCliTitleReconciliationReceipt.check(
    Schema.makeFilter(
      (receipt) => {
        const { subject } = receipt;
        return (
          receipt.revision === subject.expectedRevision + 1 &&
          receipt.specDigest !== subject.expectedSpecDigest &&
          subject.originalTitle === subject.currentNativeTitle &&
          subject.originalTitle !== subject.proposedTitle &&
          subject.importedSourceDigest !== subject.currentSourceDigest
        );
      },
      { expected: "an exact accepted title reconciliation" },
    ),
  ),
  { onExcessProperty: "error" },
);

export function parseArchivedCliTitleReconciliation(
  payload: string | undefined,
): WorkflowBoardCliTitleReconciliationReceipt | null {
  if (payload === undefined || payload.length > 512 * 1024) return null;
  try {
    const decoded = decodeArchivedTitleReconciliation(JSON.parse(payload));
    return Exit.isSuccess(decoded) ? decoded.value : null;
  } catch {
    return null;
  }
}
