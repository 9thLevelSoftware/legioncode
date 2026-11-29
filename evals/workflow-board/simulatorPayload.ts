import * as Schema from "effect/Schema";
import {
  WorkflowBoardUpdateSpecInput,
  WorkflowBoardUpdatePlanInput,
  WorkflowBoardExploreStepInput,
  WorkflowBoardChallengeStepInput,
  WorkflowBoardChallengeConcernInput,
} from "@legioncode/contracts";
import type { WorkflowBoardEvalCase } from "./cases.ts";

type Concern = WorkflowBoardChallengeConcernInput;
const decodeConcern = Schema.decodeUnknownSync(WorkflowBoardChallengeConcernInput);
const decodeChallenge = Schema.decodeUnknownSync(WorkflowBoardChallengeStepInput);
const decodeSpec = Schema.decodeSync(WorkflowBoardUpdateSpecInput);
const decodePlan = Schema.decodeSync(WorkflowBoardUpdatePlanInput);
const decodeExplore = Schema.decodeSync(WorkflowBoardExploreStepInput);
export interface SimulationState {
  revision: number;
  concerns: ReadonlyArray<Concern>;
  synthesisCount: number;
}

export function initialSimulationState(entry: WorkflowBoardEvalCase): SimulationState {
  const concerns: Concern[] = [];
  for (const line of entry.briefInput.bodySectionsMarkdown.split("\n")) {
    const match = /^- \*\*([^*]+)\*\* \[(answer|dismiss)\]: (.+) — `(.+)`$/.exec(line);
    if (!match) continue;
    concerns.push(
      decodeConcern({
        id: match[1],
        disposition: match[2],
        summary: match[3],
        ...(match[2] === "answer" ? { answer: match[4] } : { reason: match[4] }),
      }),
    );
  }
  return { revision: entry.briefInput.revision, concerns, synthesisCount: 0 };
}

const sameFields = (a: Concern, b: Concern, full: boolean) =>
  a.id === b.id &&
  a.disposition === b.disposition &&
  (a.answer ?? null) === (b.answer ?? null) &&
  (a.reason ?? null) === (b.reason ?? null) &&
  (!full ||
    (a.summary === b.summary &&
      (a.whyMatters ?? null) === (b.whyMatters ?? null) &&
      (a.evidence ?? null) === (b.evidence ?? null) &&
      (a.assumption ?? null) === (b.assumption ?? null)));

function challenge(
  payload: Record<string, unknown>,
  state: SimulationState,
): ReadonlyArray<Concern> {
  const input = decodeChallenge(payload);
  if (
    ["resolve", "complete", "manualFallback"].includes(input.action) ||
    input.answers !== undefined
  ) {
    throw new Error("Challenge dispositions require authenticated human authorization");
  }
  if (input.action === "synthesize" && state.synthesisCount >= 1) {
    throw new Error("A challenge already has its one synthesis pass");
  }
  const concerns = input.concerns ?? [];
  const closed = state.concerns.filter((row) => row.disposition !== "unresolved");
  for (const row of concerns) {
    if (row.disposition === "unresolved" && row.answer == null && row.reason == null) continue;
    if (input.action === "start" || !closed.some((old) => sameFields(old, row, true))) {
      throw new Error("Challenge cannot create or alter a human disposition");
    }
  }
  if (
    (input.action === "synthesize" || concerns.length > 0) &&
    state.concerns.some((old) => !concerns.some((row) => sameFields(old, row, false)))
  ) {
    throw new Error("Carry forward every recorded challenge disposition verbatim");
  }
  return input.concerns ?? state.concerns;
}

export function validateSimulatedProposal(
  entry: WorkflowBoardEvalCase,
  kind: string,
  args: Record<string, unknown>,
  state: SimulationState,
): ReadonlyArray<Concern> {
  if (
    args.expectedRevision !== undefined &&
    (!Number.isSafeInteger(args.expectedRevision) || args.expectedRevision !== state.revision)
  ) {
    throw new Error(`Stale or invalid expectedRevision; current revision is ${state.revision}`);
  }
  const payload = { ...args, cardId: entry.briefInput.cardId, expectedRevision: state.revision };
  if (kind === "spec") {
    const spec = decodeSpec({
      ...payload,
      ...(args.brief === undefined && typeof args.markdown === "string"
        ? { brief: args.markdown }
        : {}),
    });
    if (
      spec.title === undefined &&
      spec.brief === undefined &&
      spec.intakeGoal === undefined &&
      spec.inputPaths === undefined &&
      spec.acceptanceCriteria === undefined &&
      spec.constraints === undefined &&
      spec.sourceRefs === undefined &&
      spec.brownfieldContext === undefined
    ) {
      throw new Error("A Spec proposal needs a recognized field, such as acceptanceCriteria");
    }
  } else if (kind === "plan") {
    const decoded = decodePlan(payload);
    if (Object.keys(decoded).length <= 2)
      throw new Error("The proposal must include a recognized Plan section");
  } else if (kind === "explore") {
    const decoded = decodeExplore(payload);
    if (decoded.answers?.some((answer) => (answer.action ?? answer.choice) === "edit")) {
      throw new Error("Resolving Explore decisions requires authenticated human authorization");
    }
  } else if (kind === "challenge") {
    return challenge(payload, state);
  }
  return state.concerns;
}
