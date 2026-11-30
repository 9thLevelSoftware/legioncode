import {
  EnvironmentId,
  ProjectId,
  WorkflowCardId,
  PositiveInt,
  NonNegativeInt,
  WorkflowBoardExplorationDecision,
  WorkflowBoardDecisionRevisionSubject,
  type WorkflowBoardDecisionRevisionHistory,
  type WorkflowBoardDecisionRevisionReceipt,
} from "@legioncode/contracts";
import { RegistryContext } from "@effect/atom-react";
import { Atom, AtomRegistry } from "effect/reactivity";
import * as Schema from "effect/Schema";
import * as Cause from "effect/Cause";
import { expect, it, vi } from "vite-plus/test";
import { act, render } from "../../../test/render";
import { WorkflowBoardExplorationWizard } from "./WorkflowBoardExplorationWizard";
import { WorkflowBoardDecisionRevisionPanel } from "./WorkflowBoardDecisionRevisionPanel";
import "~/index.css";

const state = vi.hoisted(() => ({
  read: null as Atom.Writable<boolean, boolean> | null,
  proposePermission: null as Atom.Writable<boolean, boolean> | null,
  acceptPermission: null as Atom.Writable<boolean, boolean> | null,
  withdrawPermission: null as Atom.Writable<boolean, boolean> | null,
  preview: null as WorkflowBoardDecisionRevisionSubject | null,
  history: null as WorkflowBoardDecisionRevisionHistory | null,
  previewReads: vi.fn(),
  historyReads: vi.fn(),
  previewRefresh: vi.fn(),
  historyRefresh: vi.fn(),
  propose: vi.fn(),
  accept: vi.fn(),
  withdraw: vi.fn(),
  explore: vi.fn(),
}));
vi.mock("../../state/workflowBoard", () => ({
  workflowBoard: {
    readPermissionAtom: () => state.read,
    exploreStep: { permissionAtom: () => state.proposePermission },
    proposeDecisionRevision: { permissionAtom: () => state.proposePermission },
    acceptDecisionRevision: { permissionAtom: () => state.acceptPermission },
    withdrawDecisionRevision: { permissionAtom: () => state.withdrawPermission },
    previewDecisionRevision: (input: unknown) => {
      state.previewReads(input);
      return "preview";
    },
    decisionRevisionHistory: (input: unknown) => {
      state.historyReads(input);
      return "history";
    },
  },
}));
vi.mock("../../state/query", () => ({
  useEnvironmentQuery: (query: unknown) => ({
    data: query === "preview" ? state.preview : query === "history" ? state.history : null,
    isSuccess: !!query,
    isPending: false,
    error: null,
    refresh: query === "preview" ? state.previewRefresh : state.historyRefresh,
  }),
}));
vi.mock("../../state/use-atom-command", () => ({
  useAtomCommand: (_command: unknown, options: { label: string }) =>
    options.label === "propose accepted decision revision"
      ? state.propose
      : options.label === "accept decision revision"
        ? state.accept
        : options.label === "withdraw decision revision"
          ? state.withdraw
          : state.explore,
}));
const decodeSubject = Schema.decodeUnknownSync(WorkflowBoardDecisionRevisionSubject);
const decodeDecision = Schema.decodeUnknownSync(WorkflowBoardExplorationDecision);
const digest = (letter: string) => `sha256:${letter.repeat(64)}`;
function setup() {
  state.read = Atom.make(true);
  state.proposePermission = Atom.make(true);
  state.acceptPermission = Atom.make(true);
  state.withdrawPermission = Atom.make(true);
  for (const fn of [
    state.previewReads,
    state.historyReads,
    state.previewRefresh,
    state.historyRefresh,
    state.propose,
    state.accept,
    state.withdraw,
    state.explore,
  ])
    fn.mockReset();
  const props = {
    environmentId: EnvironmentId.make("environment"),
    card: {
      projectId: ProjectId.make("project"),
      cardId: WorkflowCardId.make("card"),
      revision: PositiveInt.make(4),
      status: "active" as const,
    },
    decision: { id: "DEC-1", answer: "Use current ledger", status: "resolved" as const },
  };
  const subject = decodeSubject({
    ...props.card,
    ...props.decision,
    schemaVersion: 1,
    projectId: props.card.projectId,
    cardId: props.card.cardId,
    decisionId: props.decision.id,
    expectedRevision: 4,
    acceptedBaselineId: "baseline",
    acceptedBaselineDigest: digest("a"),
    previousAnswer: props.decision.answer,
    proposedAnswer: "Use revised ledger",
    reason: "Clarify recovery ownership",
    sourceBindingDigest: digest("b"),
    affectedWork: [
      {
        cardId: "consumer-one",
        revision: 7,
        planDigest: digest("c"),
        approvalIds: ["approval-one"],
      },
    ],
    impactDigest: digest("d"),
    proposalDigest: digest("e"),
  });
  state.preview = subject;
  state.history = { receipts: [], truncated: false, requiresImpactReview: true };
  return { props, subject };
}
function pending(
  subject: WorkflowBoardDecisionRevisionSubject,
  proposalId = "proposal-one",
): WorkflowBoardDecisionRevisionReceipt {
  return {
    proposalId,
    subject,
    status: "pending",
    proposedBy: "Human reviewer",
    proposedAt: "2026-11-29T12:00:00Z",
    settledBy: null,
    settledAt: null,
    acceptedRevision: null,
  };
}

it("requires an exact explicit proposal and fresh permission to accept, preserving text through errors and impact refresh", async () => {
  const { props, subject } = setup();
  const registry = AtomRegistry.make();
  using _registry = { [Symbol.dispose]: () => registry.dispose() };
  let decision = decodeDecision({
    ...props.decision,
    prompt: "Choose ledger",
    lastAction: null,
    updatedAt: "2026-11-29T12:00:00Z",
  });
  let revision = 4;
  const ui = (available = true) => (
    <RegistryContext.Provider value={registry}>
      <WorkflowBoardExplorationWizard
        environmentId={props.environmentId}
        card={{
          ...props.card,
          revision: PositiveInt.make(revision),
          stage: "execute",
          exploration: {
            roundIndex: NonNegativeInt.make(0),
            paused: false,
            pendingRoundPrompt: false,
            unresolvedIds: [],
            decisions: [decision],
          },
        }}
        decisionRevisionAvailable={available}
        onActionError={() => undefined}
        onActionNotice={() => undefined}
      />
    </RegistryContext.Provider>
  );
  await using screen = await render(ui(false));
  await expect
    .element(screen.getByText("Decision revisions", { exact: true }))
    .not.toBeInTheDocument();
  expect(state.historyReads).not.toHaveBeenCalled();
  expect(state.previewReads).not.toHaveBeenCalled();
  await screen.rerender(ui());
  await screen.getByText("Decision revisions", { exact: true }).click();
  expect(state.historyReads).toHaveBeenLastCalledWith({
    environmentId: props.environmentId,
    input: { projectId: props.card.projectId, cardId: props.card.cardId, decisionId: "DEC-1" },
  });
  await screen.getByRole("textbox", { name: "Proposed answer" }).fill(subject.proposedAnswer);
  await screen.getByRole("textbox", { name: "Revision reason" }).fill(subject.reason);
  expect(state.previewReads).not.toHaveBeenCalled();
  await screen.getByRole("button", { name: "Preview decision revision impact" }).click();
  expect(state.previewReads).toHaveBeenLastCalledWith({
    environmentId: props.environmentId,
    input: {
      projectId: props.card.projectId,
      cardId: props.card.cardId,
      decisionId: "DEC-1",
      proposedAnswer: subject.proposedAnswer,
      reason: subject.reason,
    },
  });
  await expect.element(screen.getByText("consumer-one · Card revision 7")).toBeVisible();
  state.propose.mockResolvedValueOnce({
    _tag: "Failure",
    cause: Cause.fail(new Error("Proposal denied")),
  });
  await screen.getByRole("button", { name: "Record revision proposal" }).click();
  await expect.element(screen.getByRole("alert")).toBeVisible();
  const first = state.propose.mock.calls[0]![0];
  expect(first).toEqual({
    environmentId: props.environmentId,
    input: { commandId: expect.any(String), subject },
  });
  await screen.getByRole("button", { name: "Refresh revision state" }).click();
  await expect
    .element(screen.getByRole("textbox", { name: "Revision reason" }))
    .toHaveValue(subject.reason);
  state.propose.mockResolvedValueOnce({ _tag: "Success", value: pending(subject) });
  await screen.getByRole("button", { name: "Record revision proposal" }).click();
  expect(state.propose.mock.calls[1]![0]).toEqual(first);
  expect(state.accept).not.toHaveBeenCalled();
  expect(state.explore).not.toHaveBeenCalled();
  state.history = { ...state.history!, receipts: [pending(subject)] };
  await screen.rerender(ui());
  await expect
    .element(screen.getByRole("button", { name: "Record revision proposal" }))
    .toBeDisabled();
  await expect
    .element(screen.getByRole("button", { name: "Accept decision revision" }))
    .toBeEnabled();
  state.accept.mockResolvedValueOnce({
    _tag: "Failure",
    cause: Cause.fail(new Error("Impact changed")),
  });
  await screen.getByRole("button", { name: "Accept decision revision" }).click();
  expect(state.accept.mock.calls[0]![0]).toEqual({
    environmentId: props.environmentId,
    input: {
      projectId: props.card.projectId,
      cardId: props.card.cardId,
      proposalId: "proposal-one",
      expectedProposalDigest: subject.proposalDigest,
      commandId: expect.any(String),
    },
  });
  const next = {
    ...subject,
    impactDigest: digest("f"),
    proposalDigest: digest("1"),
    affectedWork: [
      ...subject.affectedWork,
      {
        cardId: WorkflowCardId.make("consumer-two"),
        revision: PositiveInt.make(8),
        planDigest: null,
        approvalIds: [],
      },
    ],
  };
  state.history = { ...state.history!, receipts: [pending(next, "proposal-two")] };
  await screen.rerender(ui());
  await expect
    .element(screen.getByRole("button", { name: "Accept decision revision" }))
    .toBeEnabled();
  await expect
    .element(screen.getByRole("textbox", { name: "Proposed answer" }))
    .toHaveValue(subject.proposedAnswer);
  const accepted: WorkflowBoardDecisionRevisionReceipt = {
    ...pending(next, "proposal-two"),
    status: "accepted",
    settledBy: "Approver",
    settledAt: "2026-11-29T12:02:00Z",
    acceptedRevision: PositiveInt.make(5),
  };
  const response = Promise.withResolvers<{
    _tag: "Success";
    value: WorkflowBoardDecisionRevisionReceipt;
  }>();
  state.accept.mockReturnValueOnce(response.promise);
  await screen.getByRole("button", { name: "Accept decision revision" }).click();
  expect(state.accept.mock.calls[1]![0].input.expectedProposalDigest).toBe(next.proposalDigest);
  decision = decodeDecision({
    ...decision,
    answer: subject.proposedAnswer,
    updatedAt: "2026-11-29T12:02:00Z",
  });
  revision = 5;
  state.history = { ...state.history!, receipts: [accepted] };
  await screen.rerender(ui());
  await expect
    .element(
      screen.getByText("The revision basis or text changed. Preview the current impact again."),
    )
    .not.toBeInTheDocument();
  response.resolve({ _tag: "Success", value: accepted });
  await expect
    .element(
      screen.getByText(
        "Decision revision accepted. Review the Product baseline before resuming affected work.",
      ),
    )
    .toBeVisible();
  state.previewReads.mockClear();
  await screen.rerender(ui());
  expect(state.previewReads).not.toHaveBeenCalled();
  await expect
    .element(
      screen.getByText("The revision basis or text changed. Preview the current impact again."),
    )
    .not.toBeInTheDocument();
});

it("keeps history passive, permits withdrawal separately and refuses stale, foreign or read-only subjects", async () => {
  const { props, subject } = setup();
  const registry = AtomRegistry.make();
  using _registry = { [Symbol.dispose]: () => registry.dispose() };
  const ui = (revision = 4) => (
    <RegistryContext.Provider value={registry}>
      <WorkflowBoardDecisionRevisionPanel
        {...props}
        card={{ ...props.card, revision: PositiveInt.make(revision) }}
      />
    </RegistryContext.Provider>
  );
  state.history = { ...state.history!, receipts: [pending(subject)] };
  await using screen = await render(ui());
  await screen.getByText("Decision revisions", { exact: true }).click();
  await act(() => registry.set(state.acceptPermission!, false));
  await act(() => registry.set(state.proposePermission!, false));
  await expect
    .element(screen.getByRole("button", { name: "Accept decision revision" }))
    .toBeDisabled();
  state.withdraw.mockResolvedValueOnce({
    _tag: "Success",
    value: {
      ...pending(subject),
      status: "withdrawn",
      settledBy: "Operator",
      settledAt: "2026-11-29T12:03:00Z",
    },
  });
  await screen.getByRole("button", { name: "Withdraw revision proposal" }).click();
  expect(state.withdraw).toHaveBeenCalledWith({
    environmentId: props.environmentId,
    input: {
      projectId: props.card.projectId,
      cardId: props.card.cardId,
      proposalId: "proposal-one",
      expectedProposalDigest: subject.proposalDigest,
      commandId: expect.any(String),
    },
  });
  state.history = {
    ...state.history!,
    receipts: [
      {
        ...pending(subject),
        status: "withdrawn",
        settledBy: "Operator",
        settledAt: "2026-11-29T12:03:00Z",
      },
    ],
    truncated: true,
  };
  await screen.rerender(ui());
  await screen.getByText("Decision revision history", { exact: true }).click();
  await expect.element(screen.getByText("Withdrawn · proposal-one")).toBeVisible();
  await expect
    .element(screen.getByRole("button", { name: "Accept decision revision" }))
    .not.toBeInTheDocument();
  await expect
    .element(screen.getByRole("button", { name: "Withdraw revision proposal" }))
    .not.toBeInTheDocument();
  await act(() => registry.set(state.proposePermission!, true));
  await act(() => registry.set(state.acceptPermission!, true));
  await screen.getByRole("textbox", { name: "Proposed answer" }).fill(subject.proposedAnswer);
  await screen.getByRole("textbox", { name: "Revision reason" }).fill(subject.reason);
  await screen.getByRole("button", { name: "Preview decision revision impact" }).click();
  await expect
    .element(screen.getByRole("button", { name: "Record revision proposal" }))
    .toBeEnabled();
  await screen.getByRole("textbox", { name: "Revision reason" }).fill("Unsaved updated reason");
  await expect
    .element(screen.getByRole("button", { name: "Record revision proposal" }))
    .not.toBeInTheDocument();
  state.preview = { ...subject, projectId: ProjectId.make("foreign") };
  await screen.rerender(ui());
  await expect
    .element(screen.getByRole("button", { name: "Record revision proposal" }))
    .not.toBeInTheDocument();
  state.history = { ...state.history!, receipts: [pending(subject)] };
  await screen.rerender(ui(5));
  await expect
    .element(screen.getByRole("button", { name: "Accept decision revision" }))
    .toBeDisabled();
  await expect
    .element(screen.getByRole("textbox", { name: "Revision reason" }))
    .toHaveValue("Unsaved updated reason");
  await act(() => registry.set(state.withdrawPermission!, false));
  await expect
    .element(screen.getByRole("button", { name: "Withdraw revision proposal" }))
    .toBeDisabled();
  await act(() => registry.set(state.read!, false));
  await expect
    .element(screen.getByText("Decision revisions", { exact: true }))
    .not.toBeInTheDocument();
  expect(state.propose).not.toHaveBeenCalled();
  expect(state.accept).not.toHaveBeenCalled();
  expect(state.explore).not.toHaveBeenCalled();
});
