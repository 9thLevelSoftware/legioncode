import {
  EnvironmentId,
  ProjectId,
  WorkflowCardId,
  PositiveInt,
  NonNegativeInt,
  WorkflowBoardDecisionInvestigationProbeState,
  WorkflowBoardExplorationDecision,
  type WorkflowBoardDecisionInvestigationProbeView,
} from "@legioncode/contracts";
import { Atom, AtomRegistry } from "effect/reactivity";
import { RegistryContext } from "@effect/atom-react";
import * as Schema from "effect/Schema";
import * as Cause from "effect/Cause";
import type { ComponentProps } from "react";
import { expect, it, vi } from "vite-plus/test";
import { render, act } from "../../../test/render";
import { WorkflowBoardExplorationWizard } from "./WorkflowBoardExplorationWizard";
import { WorkflowBoardDecisionFollowup } from "./WorkflowBoardDecisionFollowup";
import "~/index.css";

const state = vi.hoisted(() => ({
  read: null as Atom.Writable<boolean, boolean> | null,
  operate: null as Atom.Writable<boolean, boolean> | null,
  result: null as WorkflowBoardDecisionInvestigationProbeState | null,
  query: vi.fn(),
  refresh: vi.fn(),
  run: vi.fn(),
  save: vi.fn(),
  explore: vi.fn(),
}));
vi.mock("../../state/workflowBoard", () => ({
  workflowBoard: {
    readPermissionAtom: () => state.read,
    runDecisionInvestigationProbe: { permissionAtom: () => state.operate },
    recordDecisionFollowup: { permissionAtom: () => state.operate },
    exploreStep: { permissionAtom: () => state.operate },
    decisionInvestigationProbeState: (input: unknown) => {
      state.query(input);
      return "probe-state";
    },
  },
}));
vi.mock("../../state/query", () => ({
  useEnvironmentQuery: (query: unknown) => ({
    data: query ? state.result : null,
    isSuccess: !!query,
    isPending: false,
    error: null,
    refresh: state.refresh,
  }),
}));
vi.mock("../../state/use-atom-command", () => ({
  useAtomCommand: (_command: unknown, options: { label: string }) =>
    options.label === "record decision follow-up"
      ? state.save
      : options.label === "workflow board explore step"
        ? state.explore
        : state.run,
}));

const digest = `sha256:${"a".repeat(64)}`;
const decodeState = Schema.decodeUnknownSync(WorkflowBoardDecisionInvestigationProbeState);
const decodeDecision = Schema.decodeUnknownSync(WorkflowBoardExplorationDecision);
function setup() {
  state.read = Atom.make(true);
  state.operate = Atom.make(true);
  state.query.mockReset();
  state.refresh.mockReset();
  state.run.mockReset();
  state.save.mockReset();
  state.explore.mockReset();
  const props = {
    environmentId: EnvironmentId.make("environment"),
    card: {
      projectId: ProjectId.make("project"),
      cardId: WorkflowCardId.make("card"),
      revision: PositiveInt.make(4),
      stage: "spec",
      status: "active",
    },
    decision: {
      id: "DEC-1",
      status: "unresolved",
      prompt: "Inspect captured source",
      followup: {
        recordedBy: "reviewer",
        recordedBySession: "synthetic-session",
        recordedAt: "2026-11-29T12:00:00Z",
        cardRevision: NonNegativeInt.make(4),
        content: {
          kind: "investigation",
          owner: "Reviewer",
          revisitWhen: "After source inspection",
          affectedWork: ["SPEC"],
          investigation: {
            question: "Did captured intake sources change?",
            method: "Compare captured and current bytes",
            expectedObservation: "Files remain unchanged",
            decisionCriterion: "Review changed source before selecting",
          },
        },
      },
    },
    authoringAvailable: true,
    investigationProbeAvailable: true,
  } satisfies ComponentProps<typeof WorkflowBoardDecisionFollowup>;
  state.result = {
    projectId: props.card.projectId,
    cardId: props.card.cardId,
    decisionId: props.decision.id,
    revision: PositiveInt.make(4),
    currentInvestigationDigest: digest,
    receipts: [],
    truncated: false,
  };
  return props;
}
function receipt(
  props: ReturnType<typeof setup>,
  expectedRevision = 4,
  commandId = "prior-probe",
): WorkflowBoardDecisionInvestigationProbeView {
  return decodeState({
    projectId: props.card.projectId,
    cardId: props.card.cardId,
    decisionId: props.decision.id,
    revision: expectedRevision + 1,
    currentInvestigationDigest: digest,
    truncated: false,
    receipts: [
      {
        sourceFreshness: "notReassessed",
        basisState: "sameSubject",
        staleReasons: [],
        receipt: {
          schemaVersion: 1,
          input: {
            projectId: props.card.projectId,
            cardId: props.card.cardId,
            decisionId: props.decision.id,
            commandId,
            expectedRevision,
            expectedInvestigationDigest: digest,
            kind: "intakeSourceFreshness",
          },
          investigation: props.decision.followup.content.investigation,
          assessment: {
            projectId: props.card.projectId,
            cardId: props.card.cardId,
            revision: expectedRevision,
            specDigest: digest,
            observationBoundary: "currentRegisteredProjectRoot",
            sources: [
              {
                path: "package.json",
                capturedDigest: digest,
                currentDigest: `sha256:${"b".repeat(64)}`,
                status: "changed",
              },
              {
                path: "Cargo.toml",
                capturedDigest: digest,
                currentDigest: digest,
                status: "unchanged",
              },
              { path: "README.md", capturedDigest: digest, currentDigest: null, status: "missing" },
              {
                path: "AGENTS.md",
                capturedDigest: digest,
                currentDigest: null,
                status: "unavailable",
                unavailableReason: "permissionDenied",
              },
            ],
            uncapturedProbePaths: ["pyproject.toml", "go.mod"],
          },
          revision: expectedRevision + 1,
          measuredBy: "native-reviewer",
          measuredAt: expectedRevision === 4 ? "2026-11-29T12:05:00Z" : "2026-11-29T12:04:00Z",
          receiptDigest: commandId === "prior-probe" ? digest : `sha256:${"b".repeat(64)}`,
        },
      },
    ],
  }).receipts[0]!;
}

it("runs only the explicitly inspected saved subject, retries exact scope and preserves unsaved follow-up edits", async () => {
  const props = setup();
  const registry = AtomRegistry.make();
  using _registry = { [Symbol.dispose]: () => registry.dispose() };
  const ui = (revision = 4) => (
    <RegistryContext.Provider value={registry}>
      <WorkflowBoardExplorationWizard {...wizard(props, revision)} />
    </RegistryContext.Provider>
  );
  await using screen = await render(ui());
  await screen.getByText("Uncertainty and follow-up", { exact: true }).click();
  expect(state.query).not.toHaveBeenCalled();
  expect(state.run).not.toHaveBeenCalled();
  await screen
    .getByRole("textbox", { name: "Investigation question" })
    .fill("Keep this unsaved question");
  await screen.getByRole("button", { name: "Inspect probe state and receipts" }).click();
  expect(state.query).toHaveBeenLastCalledWith({
    environmentId: props.environmentId,
    input: { projectId: props.card.projectId, cardId: props.card.cardId, decisionId: "DEC-1" },
  });
  state.run.mockResolvedValueOnce({
    _tag: "Failure",
    cause: Cause.fail(new Error("Probe denied")),
  });
  await screen.getByRole("button", { name: "Run source freshness probe" }).click();
  await expect.element(screen.getByRole("alert")).toBeVisible();
  const first = state.run.mock.calls[0]![0];
  expect(first).toEqual({
    environmentId: props.environmentId,
    input: {
      projectId: props.card.projectId,
      cardId: props.card.cardId,
      decisionId: "DEC-1",
      commandId: expect.any(String),
      expectedRevision: 4,
      expectedInvestigationDigest: digest,
      kind: "intakeSourceFreshness",
    },
  });
  state.run.mockResolvedValueOnce({
    _tag: "Success",
    value: { ...receipt(props), replayed: false, sourceFreshness: "measuredAtReceipt" },
  });
  await screen.getByRole("button", { name: "Run source freshness probe" }).click();
  expect(state.run.mock.calls[1]![0]).toEqual(first);
  expect(state.refresh).toHaveBeenCalledOnce();
  expect(state.save).not.toHaveBeenCalled();
  state.result = { ...state.result!, revision: PositiveInt.make(5), receipts: [receipt(props)] };
  await screen.rerender(ui(5));
  await expect
    .element(screen.getByRole("textbox", { name: "Investigation question" }))
    .toHaveValue("Keep this unsaved question");
  await expect.element(screen.getByText("2026-11-29T12:05:00Z")).toBeVisible();
  await expect
    .element(screen.getByText("Observations reflect the recorded measurement time."))
    .toBeVisible();
  for (const text of [
    "package.json: Changed",
    "Cargo.toml: Unchanged",
    "README.md: Missing",
    "AGENTS.md: Unavailable",
    "File access was denied.",
  ])
    await expect.element(screen.getByText(text)).toBeVisible();
  await screen.rerender(ui(6));
  await expect
    .element(screen.getByRole("button", { name: "Run source freshness probe" }))
    .toBeDisabled();
  await expect.element(screen.getByText("Card revision changed.")).toBeVisible();
});

it("keeps older hosts inactive and historical receipts read-only under stale or unavailable authority", async () => {
  const props = setup();
  const registry = AtomRegistry.make();
  using _registry = { [Symbol.dispose]: () => registry.dispose() };
  const ui = (available: boolean, resolved = false) => (
    <RegistryContext.Provider value={registry}>
      <WorkflowBoardDecisionFollowup
        {...props}
        investigationProbeAvailable={available}
        decision={{ ...props.decision, status: resolved ? "resolved" : "unresolved" }}
      />
    </RegistryContext.Provider>
  );
  await using screen = await render(ui(false));
  await screen.getByText("Uncertainty and follow-up", { exact: true }).click();
  await expect
    .element(screen.getByRole("button", { name: "Inspect probe state and receipts" }))
    .not.toBeInTheDocument();
  expect(state.query).not.toHaveBeenCalled();
  await screen.rerender(ui(true));
  await act(() => registry.set(state.operate!, false));
  await screen.getByRole("button", { name: "Inspect probe state and receipts" }).click();
  await expect
    .element(screen.getByRole("button", { name: "Run source freshness probe" }))
    .toBeDisabled();
  const view = {
    ...receipt(props),
    basisState: "staleSubject" as const,
    staleReasons: ["investigationChanged", "projectRootChanged", "decisionResolved"] as const,
  };
  const older = {
    ...receipt(props, 3, "older-probe"),
    basisState: "staleSubject" as const,
    staleReasons: ["cardRevisionChanged", "decisionResolved"] as const,
  };
  state.result = {
    ...state.result!,
    currentInvestigationDigest: null,
    revision: PositiveInt.make(5),
    receipts: [view, older],
    truncated: true,
  };
  state.query.mockClear();
  const resolvedUI = () => (
    <RegistryContext.Provider value={registry}>
      <WorkflowBoardExplorationWizard {...wizard(props, 5, true)} />
    </RegistryContext.Provider>
  );
  await screen.rerender(resolvedUI());
  expect(state.query).not.toHaveBeenCalled();
  await screen.getByText("Uncertainty and follow-up", { exact: true }).click();
  await screen.getByRole("button", { name: "Inspect probe state and receipts" }).click();
  await expect.element(screen.getByText("Saved investigation changed.")).toBeVisible();
  await expect.element(screen.getByText("Project root changed.")).toBeVisible();
  await expect
    .element(screen.getByRole("button", { name: "Run source freshness probe" }))
    .not.toBeInTheDocument();
  await expect
    .element(screen.getByText("Older probe receipts are omitted from this view."))
    .toBeVisible();
  const reads = state.query.mock.calls.length;
  await screen.getByText("Earlier probe receipts", { exact: true }).click();
  await expect.element(screen.getByText("2026-11-29T12:04:00Z")).toBeVisible();
  expect(state.query.mock.calls.length).toBe(reads);
  const { followup: _savedFollowup, ...clearedDecision } = props.decision;
  state.result = {
    ...state.result!,
    revision: PositiveInt.make(6),
    receipts: [{ ...view, staleReasons: ["cardRevisionChanged", "investigationChanged"] }],
  };
  await screen.rerender(
    <RegistryContext.Provider value={registry}>
      <WorkflowBoardDecisionFollowup
        {...props}
        card={{ ...props.card, revision: PositiveInt.make(6) }}
        decision={clearedDecision}
      />
    </RegistryContext.Provider>,
  );
  await screen.getByText("Uncertainty and follow-up", { exact: true }).click();
  await screen.getByRole("button", { name: "Inspect probe state and receipts" }).click();
  await expect.element(screen.getByText("Last recorded probe")).toBeVisible();
  await expect
    .element(screen.getByRole("button", { name: "Run source freshness probe" }))
    .not.toBeInTheDocument();
  state.result = { ...state.result!, decisionId: "foreign-decision" };
  await screen.rerender(
    <RegistryContext.Provider value={registry}>
      <WorkflowBoardDecisionFollowup {...props} decision={clearedDecision} />
    </RegistryContext.Provider>,
  );
  await expect.element(screen.getByText("Last recorded probe")).not.toBeInTheDocument();
  await act(() => registry.set(state.read!, false));
  await expect
    .element(screen.getByRole("region", { name: "Native investigation probe" }))
    .not.toBeInTheDocument();
  expect(state.run).not.toHaveBeenCalled();
  expect(state.save).not.toHaveBeenCalled();
});

function wizard(
  props: ReturnType<typeof setup>,
  revision: number,
  resolved = false,
): ComponentProps<typeof WorkflowBoardExplorationWizard> {
  const decision = decodeDecision({
    ...props.decision,
    status: resolved ? "resolved" : "unresolved",
    lastAction: null,
    answer: resolved ? "Resolved independently" : null,
    updatedAt: revision === 4 ? "2026-11-29T12:00:00Z" : "2026-11-29T12:05:00Z",
  });
  return {
    environmentId: props.environmentId,
    card: {
      ...props.card,
      revision: PositiveInt.make(revision),
      exploration: {
        roundIndex: NonNegativeInt.make(0),
        pendingRoundPrompt: false,
        paused: false,
        unresolvedIds: resolved ? [] : [decision.id],
        decisions: [decision],
      },
    },
    followupAuthoringAvailable: true,
    decisionInvestigationProbeAvailable: true,
    onActionError: () => undefined,
    onActionNotice: () => undefined,
  };
}
