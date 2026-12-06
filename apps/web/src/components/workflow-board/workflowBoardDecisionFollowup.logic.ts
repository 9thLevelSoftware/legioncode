import {
  WorkflowDecisionInvestigation,
  type WorkflowDecisionFollowupContent,
  type WorkflowDecisionFollowupKind,
} from "@legioncode/contracts";
import * as Schema from "effect/Schema";

const isInvestigation: (value: unknown) => boolean = Schema.is(WorkflowDecisionInvestigation);

export function changeDecisionFollowupKind(
  draft: WorkflowDecisionFollowupContent,
  kind: WorkflowDecisionFollowupKind,
  prompt: string,
): WorkflowDecisionFollowupContent {
  const { investigation, ...base } = draft;
  if (kind === "investigation")
    return {
      ...base,
      kind,
      investigation: investigation ?? {
        question: prompt,
        method: "",
        expectedObservation: "",
        decisionCriterion: "",
      },
    };
  if (investigation) {
    if (isInvestigation(investigation)) return { ...base, kind, investigation };
    const { outcome: _abandoned, ...probe } = investigation;
    if (isInvestigation(probe)) return { ...base, kind, investigation: probe };
  }
  return { ...base, kind };
}
