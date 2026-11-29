import { describe, expect, it } from "vite-plus/test";

import { changeDecisionFollowupKind } from "./workflowBoardDecisionFollowup.logic";

describe("decision follow-up disposition", () => {
  it("abandons incomplete probes while retaining completed investigation records", () => {
    const draft = {
      kind: "uncertain" as const,
      owner: "Maintainer",
      revisitWhen: "After review",
      affectedWork: [],
    };
    const started = changeDecisionFollowupKind(draft, "investigation", "Choose storage");
    expect(changeDecisionFollowupKind(started, "deferred", "Choose storage")).toEqual({
      ...draft,
      kind: "deferred",
    });
    const completed = {
      ...started,
      investigation: {
        question: "Choose storage",
        method: "Restart fixture",
        expectedObservation: "Records retained",
        decisionCriterion: "No loss",
        outcome: { observation: "Inconclusive", limitations: "One fixture", evidenceRefs: [] },
      },
    };
    expect(
      changeDecisionFollowupKind(completed, "uncertain", "Choose storage").investigation,
    ).toEqual(completed.investigation);
    const unfinishedOutcome = {
      ...completed,
      investigation: {
        ...completed.investigation,
        outcome: { observation: "", limitations: "", evidenceRefs: [] },
      },
    };
    expect(
      changeDecisionFollowupKind(unfinishedOutcome, "deferred", "Choose storage").investigation,
    ).toEqual({
      question: "Choose storage",
      method: "Restart fixture",
      expectedObservation: "Records retained",
      decisionCriterion: "No loss",
    });
  });
});
