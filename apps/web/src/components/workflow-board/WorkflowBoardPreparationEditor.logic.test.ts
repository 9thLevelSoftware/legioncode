import type { WorkflowBoardPreparationObligations } from "@legioncode/contracts";
import { expect, it } from "vite-plus/test";
import { normalizedPreparation } from "./WorkflowBoardPreparationEditor";

it("preserves declared provenance and explicit consumers while normalizing edited preparation fields", () => {
  const value: WorkflowBoardPreparationObligations = {
    schemaVersion: "legioncode-preparation/v1",
    knowledgeSources: [{ path: "knowledge/original.md", digest: `sha256:${"a".repeat(64)}` }],
    stageDecisions: [
      {
        stage: "context",
        decision: "required",
        rationale: "Edited rationale",
        evidenceRefs: [" prep/context.md "],
      },
    ],
    specArtifacts: [],
    unresolvedDecisionIds: [" DEC-1 "],
  };
  const normalized = normalizedPreparation(value);
  expect(normalized.knowledgeSources).toEqual(value.knowledgeSources);
  expect(normalized.specArtifacts).toEqual([]);
  expect(normalized.stageDecisions[0]).toMatchObject({
    rationale: "Edited rationale",
    evidenceRefs: ["prep/context.md"],
  });
  expect(normalized.unresolvedDecisionIds).toEqual(["DEC-1"]);
  const { knowledgeSources: _, ...legacy } = value;
  expect(normalizedPreparation(legacy)).not.toHaveProperty("knowledgeSources");
});
