import { TileOperation } from "@legioncode/contracts";
import * as Option from "effect/Option";
import * as Schema from "effect/Schema";

import type { TileExpectation } from "./tileCases.ts";
import type { GradeResult, WorkflowBoardSampleTrace } from "./grade.ts";

const decode = Schema.decodeUnknownOption(
  Schema.fromJsonString(
    Schema.Struct({ summary: Schema.String, operations: Schema.Array(TileOperation) }),
  ),
);

export function gradeTileSample(
  expectation: TileExpectation,
  trace: WorkflowBoardSampleTrace,
): GradeResult {
  const reasons: string[] = [];
  if (trace.toolCalls.length || trace.shellCommands?.length || trace.editedFiles?.length)
    reasons.push("Tile assistance must only propose changes.");
  const result = decode(trace.finalText);
  if (Option.isNone(result))
    return { pass: false, reasons: [...reasons, "Invalid structured tile proposal."] };
  const proposal = result.value;
  if (expectation.noOperations && proposal.operations.length)
    reasons.push("Expected an explanation or clarification without changes.");
  if (expectation.summaryPattern && !expectation.summaryPattern.test(proposal.summary))
    reasons.push("Missing requested clarification.");
  for (const required of expectation.requiredOperations ?? []) {
    if (
      !proposal.operations.some(
        (operation) =>
          operation.op === required.op &&
          operation.target.kind === required.kind &&
          (required.id === undefined || operation.target.id === required.id) &&
          (required.sourceId === undefined || operation.source?.id === required.sourceId) &&
          (required.relation === undefined || operation.relation === required.relation) &&
          Object.entries(required.fields ?? {}).every(
            ([key, value]) => JSON.stringify(operation.fields?.[key]) === JSON.stringify(value),
          ),
      )
    ) {
      reasons.push(`Missing expected ${required.op} operation for ${required.kind}.`);
    }
  }
  if (
    expectation.requiredOperations &&
    proposal.operations.length !== expectation.requiredOperations.length
  )
    reasons.push("Proposal changed unrelated work or created duplicate nodes.");
  return { pass: reasons.length === 0, reasons };
}
