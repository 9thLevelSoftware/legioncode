import * as Schema from "effect/Schema";

import { TrimmedNonEmptyString } from "./baseSchemas.ts";
import { WorkflowBoardSafeInputPath } from "./workflowBoardPlanning.ts";

const encoder = new TextEncoder();
const BrownfieldText = TrimmedNonEmptyString.check(
  Schema.makeFilter((value) => encoder.encode(value).byteLength <= 8192, {
    message: "Brownfield text must fit within 8192 UTF-8 bytes.",
  }),
);

const fields = {
  observations: Schema.Array(
    Schema.Struct({
      id: BrownfieldText,
      statement: BrownfieldText,
      sourcePaths: Schema.Array(WorkflowBoardSafeInputPath),
      limitations: BrownfieldText,
    }),
  ),
  preservation: Schema.Array(
    Schema.Struct({
      id: BrownfieldText,
      statement: BrownfieldText,
      observationIds: Schema.Array(BrownfieldText),
    }),
  ),
  intendedChanges: Schema.Array(Schema.Struct({ id: BrownfieldText, statement: BrownfieldText })),
  uncertainties: Schema.Array(
    Schema.Struct({
      id: BrownfieldText,
      question: BrownfieldText,
      investigation: BrownfieldText,
      owner: BrownfieldText,
      revisitWhen: BrownfieldText,
    }),
  ),
};

export const WorkflowBoardBrownfieldContextInput = Schema.Struct(fields).check(
  Schema.makeFilter(
    (value) => {
      const entries = [
        ...value.observations,
        ...value.preservation,
        ...value.intendedChanges,
        ...value.uncertainties,
      ];
      const observationIds = new Set(value.observations.map((entry) => entry.id));
      const paths = new Set(value.observations.flatMap((entry) => entry.sourcePaths));
      return (
        entries.length <= 100 &&
        new Set(entries.map((entry) => entry.id)).size === entries.length &&
        paths.size <= 20 &&
        encoder.encode(JSON.stringify(value)).byteLength <= 128 * 1024 &&
        value.observations.every(
          (entry) =>
            entry.sourcePaths.length >= 1 &&
            entry.sourcePaths.length <= 20 &&
            new Set(entry.sourcePaths).size === entry.sourcePaths.length,
        ) &&
        value.preservation.every(
          (entry) =>
            entry.observationIds.length >= 1 &&
            entry.observationIds.length <= 100 &&
            new Set(entry.observationIds).size === entry.observationIds.length &&
            entry.observationIds.every((id) => observationIds.has(id)),
        )
      );
    },
    {
      message:
        "Brownfield entries require unique identities, valid observation links, and bounded source context.",
    },
  ),
);
export type WorkflowBoardBrownfieldContextInput = typeof WorkflowBoardBrownfieldContextInput.Type;

export const WorkflowBoardBrownfieldContext = Schema.Struct({
  ...fields,
  sources: Schema.Array(
    Schema.Struct({ path: WorkflowBoardSafeInputPath, digest: TrimmedNonEmptyString }),
  ),
});
export type WorkflowBoardBrownfieldContext = typeof WorkflowBoardBrownfieldContext.Type;
