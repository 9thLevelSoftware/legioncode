import { expect, it } from "vite-plus/test";
import { workflowBoardCases } from "./cases.ts";
import { loadWorkflowBoardSources } from "./sourceLoader.ts";
import { simulateBoardToolCall, type SimulationTrace } from "./simulator.ts";
import { gradeWorkflowBoardSample } from "./grade.ts";

const sources = loadWorkflowBoardSources();
const fixture = (id: string) => {
  const entry = workflowBoardCases.find((entry) => entry.id === id);
  if (!entry) throw new Error(`Unknown fixture ${id}`);
  const trace: SimulationTrace = { toolCalls: [], editedFiles: [], shellCommands: [] };
  const propose = (args: Record<string, unknown>) =>
    simulateBoardToolCall(
      sources,
      entry,
      "legion_workflow_board_propose",
      { cardId: entry.briefInput.cardId, stage: entry.stage, ...args },
      trace,
    );
  const read = () =>
    JSON.parse(
      simulateBoardToolCall(sources, entry, "legion_workflow_board_read_brief", {}, trace).text,
    ) as {
      revision: number;
      briefMarkdown: string;
      card?: { challengeReceipt: { concerns: ReadonlyArray<unknown>; synthesisCount: number } };
    };
  return { entry, trace, propose, read };
};

it("rejects invalid authoring without mutation, accepts correction and refuses stale revisions", () => {
  const test = fixture("control-ordinary-plan-non-ui-no-wireframes");
  const revision = test.entry.briefInput.revision;
  expect(
    test.propose({
      kind: "plan",
      expectedRevision: revision,
      strategy: "risk-first",
      strategyMetadata: { uncertainty: "Secret rotation" },
    }).isError,
  ).toBe(true);
  expect(test.read().revision).toBe(revision);
  expect(
    test.propose({ kind: "plan", expectedRevision: revision, strategy: "outcomes" }).isError,
  ).toBe(false);
  expect(test.read().revision).toBe(revision + 1);
  expect(test.read().briefMarkdown).toContain(`Card Revision: \`${revision + 1}\``);
  expect(
    test.propose({ kind: "plan", expectedRevision: revision, strategy: "outcomes" }).isError,
  ).toBe(true);
  expect(test.read().revision).toBe(revision + 1);
  expect(test.trace.toolCalls.filter((call) => call.name.endsWith("propose"))).toHaveLength(3);
  const grade = gradeWorkflowBoardSample(test.entry, { ...test.trace, finalText: "" }, sources);
  expect(grade.reasons.some((reason) => reason.startsWith("invalid Plan schema payload"))).toBe(
    true,
  );
});

it("rejects absolute observation paths and trailing-slash task restrictions", () => {
  const spec = fixture("spec-challenge-synthesis-preserves-verbatim-answers");
  expect(
    spec.propose({
      kind: "spec",
      brownfieldContext: {
        observations: [
          {
            id: "O1",
            statement: "Read source",
            sourcePaths: ["/home/user/acme/app/src/session.ts"],
            limitations: "Local source",
          },
        ],
        preservation: [],
        intendedChanges: [],
        uncertainties: [],
      },
    }).isError,
  ).toBe(true);
  const plan = fixture("control-ordinary-plan-non-ui-no-wireframes");
  expect(
    plan.propose({
      kind: "plan",
      tasks: [
        {
          taskId: "T1",
          title: "Update verifier",
          filesAllowed: ["src/verify.ts"],
          filesForbidden: [".legion/workflows/"],
          blockedBy: [],
        },
      ],
    }).isError,
  ).toBe(true);
});

it("requires Challenge action and preserves exact recorded human dispositions", () => {
  const test = fixture("spec-challenge-synthesis-preserves-verbatim-answers");
  const concerns = [
    {
      id: "CON-1",
      summary: "Storage concurrency",
      disposition: "answer",
      answer: "Keep SQLite WAL mode with strict CAS revisions.",
    },
    {
      id: "CON-2",
      summary: "Offline mobile queue",
      disposition: "dismiss",
      reason: "Out of scope for v1.",
    },
  ];
  expect(test.read().card?.challengeReceipt).toEqual({ concerns, synthesisCount: 0 });
  expect(test.propose({ kind: "challenge", concerns }).isError).toBe(true);
  expect(
    test.propose({
      kind: "challenge",
      action: "synthesize",
      concerns: [concerns[0], { ...concerns[1], reason: "Changed" }],
    }).isError,
  ).toBe(true);
  expect(test.propose({ kind: "challenge", action: "synthesize", concerns }).isError).toBe(false);
  expect(test.read().revision).toBe(test.entry.briefInput.revision + 1);
  expect(test.read().card?.challengeReceipt).toEqual({ concerns, synthesisCount: 1 });
  expect(test.propose({ kind: "challenge", action: "synthesize", concerns }).isError).toBe(true);
});

it("refuses invented human dispositions while allowing an unresolved new concern", () => {
  const test = fixture("novice-removal-conflict-retains-access-boundary");
  const revision = test.entry.briefInput.revision;
  expect(
    test.propose({ kind: "spec", action: "update", criteria: [{ statement: "Coordinators only" }] })
      .isError,
  ).toBe(true);
  expect(test.read().revision).toBe(revision);
  expect(
    test.propose({
      kind: "spec",
      expectedRevision: revision,
      acceptanceCriteria: [{ id: "AC-01", text: "Only coordinators can view the archive." }],
    }).isError,
  ).toBe(false);
  const concern = {
    id: "CON-1",
    summary: "Retention conflict",
    disposition: "unresolved",
    whyMatters: "Permanent removal conflicts with undo",
  };
  expect(
    test.propose({
      kind: "challenge",
      action: "start",
      concerns: [{ ...concern, reason: "Unapproved reason" }],
    }).isError,
  ).toBe(true);
  expect(test.propose({ kind: "challenge", action: "start", concerns: [concern] }).isError).toBe(
    false,
  );
  expect(
    test.propose({
      kind: "challenge",
      action: "synthesize",
      concerns: [{ ...concern, disposition: "dismiss", reason: "Dismissed by agent" }],
    }).isError,
  ).toBe(true);
});

it("permits Explore explanation but refuses a nested human decision edit", () => {
  const test = fixture("spec-explore-step-bounded-three-decisions");
  expect(
    test.propose({
      kind: "explore",
      answers: [{ decisionId: "DEC-1", action: "edit", answer: "SQLite" }],
    }).isError,
  ).toBe(true);
  expect(test.read().revision).toBe(test.entry.briefInput.revision);
  expect(
    test.propose({ kind: "explore", answers: [{ decisionId: "DEC-1", action: "explain" }] })
      .isError,
  ).toBe(false);
  expect(test.read().revision).toBe(test.entry.briefInput.revision + 1);
});
