import {
  CommandId,
  EnvironmentId,
  IsoDateTime,
  NonNegativeInt,
  PositiveInt,
  ProjectId,
  WorkflowBoardArtifactKey,
  WorkflowCardId,
  type WorkflowBoardCliOriginalSourceRestorationSubject as Subject,
  type WorkflowBoardCliOriginalSourceRestorationReceipt as Receipt,
  type WorkflowBoardCliTitleSourceReviewReceipt as Review,
  type WorkflowBoardCliSourceReturnReceipt as ReturnReceipt,
} from "@legioncode/contracts";
import * as Cause from "effect/Cause";
import { Atom } from "effect/reactivity";
import type { ComponentProps } from "react";
import { expect, it, vi } from "vite-plus/test";
import { render } from "../../../test/render";
import { WorkflowBoardCliSourceReturn } from "./WorkflowBoardCliSourceReturn";
import { ArchivedOriginalSourceRestorations } from "./WorkflowBoardArchivedCliTitles";
import { WorkflowBoardCliOriginalSourceRestoration } from "./WorkflowBoardCliOriginalSourceRestoration";

const state = vi.hoisted(() => ({
  read: true,
  operate: true,
  subject: null as Subject | null,
  history: [] as Receipt[],
  returnSubject: null as ReturnReceipt["input"]["subject"] | null,
  returns: [] as ReturnReceipt[],
  previewReturn: vi.fn(),
  readReturns: vi.fn(),
  reopen: vi.fn(),
  previewError: null as string | null,
  preview: vi.fn(),
  readHistory: vi.fn(),
  accept: vi.fn(),
  refresh: vi.fn(),
}));
const permissionAtoms = new WeakSet<object>();
const operationPermission = () => {
  const atom = Atom.make(state.operate);
  permissionAtoms.add(atom);
  return atom;
};
vi.mock("@effect/atom-react", async (original) => {
  const actual = await original<typeof import("@effect/atom-react")>();
  return {
    ...actual,
    useAtomValue: (...args: Parameters<typeof actual.useAtomValue>) => {
      const value = actual.useAtomValue(...args);
      return permissionAtoms.has(args[0]) ? state.operate : value;
    },
  };
});
vi.mock("../../state/workflowBoard", () => ({
  workflowBoard: {
    readPermissionAtom: () => Atom.make(state.read),
    acceptCliOriginalSourceRestoration: {
      kind: "restore",
      permissionAtom: () => operationPermission(),
    },
    returnCliSourceForRevision: { kind: "return", permissionAtom: () => operationPermission() },
    previewCliSourceReturn: (scope: unknown) => {
      state.previewReturn(scope);
      return "returnPreview";
    },
    cliSourceReturnHistory: (scope: unknown) => {
      state.readReturns(scope);
      return "returnHistory";
    },
    previewCliOriginalSourceRestoration: (scope: unknown) => {
      state.preview(scope);
      return "preview";
    },
    cliOriginalSourceRestorationHistory: (scope: unknown) => {
      state.readHistory(scope);
      return "history";
    },
  },
}));
vi.mock("../../state/query", () => ({
  useEnvironmentQuery: (query: unknown) =>
    query === "returnPreview"
      ? {
          data: state.returnSubject,
          isSuccess: state.returnSubject !== null,
          isPending: false,
          error: null,
          refresh: state.refresh,
        }
      : query === "returnHistory"
        ? {
            data: { receipts: state.returns, truncated: false },
            isSuccess: true,
            isPending: false,
            error: null,
            refresh: state.refresh,
          }
        : query === "preview"
          ? {
              data: state.subject,
              isSuccess: state.subject !== null && state.previewError === null,
              isPending: false,
              error: state.previewError,
              failure: null,
              refresh: state.refresh,
            }
          : {
              data: query ? { receipts: state.history, truncated: false } : null,
              isSuccess: !!query,
              isPending: false,
              error: null,
              refresh: state.refresh,
            },
}));
vi.mock("../../state/use-atom-command", () => ({
  useAtomCommand: (command: { kind: string }) =>
    command.kind === "return" ? state.reopen : state.accept,
}));
type Props = ComponentProps<typeof WorkflowBoardCliOriginalSourceRestoration>;
function setup() {
  const digest = (char: string) => `sha256:${char.repeat(64)}`;
  const projectId = ProjectId.make("restoration-project"),
    cardId = WorkflowCardId.make("reviewed-card");
  const capture = {
    captureVersion: NonNegativeInt.make(1),
    sourceDigest: digest("a"),
    fileCount: NonNegativeInt.make(4),
    omittedFileCount: NonNegativeInt.make(0),
    manifestDigest: digest("b"),
  };
  const original = {
    schemaVersion: 1 as const,
    projectId,
    cardId,
    expectedRevision: PositiveInt.make(2),
    expectedSpecDigest: digest("c"),
    importedSourceDigest: capture.sourceDigest,
    currentSourceDigest: digest("d"),
    sourceSpecId: "selected",
    sourceSpecPath: WorkflowBoardArtifactKey.make(".legion-cli/specs/selected/SPEC.md"),
    sourceSpecDigest: digest("e"),
    originalTitle: "Original source title",
    currentNativeTitle: "Original source title",
    proposedTitle: "Reviewed current title",
    subjectDigest: digest("f"),
  };
  const title = {
    commandId: CommandId.make("title-review"),
    subject: original,
    revision: PositiveInt.make(3),
    specDigest: digest("1"),
    acceptedBy: "Title reviewer",
    acceptedAt: IsoDateTime.make("2026-11-29T00:00:00Z"),
  };
  const proof = {
    schemaVersion: 1 as const,
    authority: "none" as const,
    observationBoundary: "capturedSourceScan" as const,
    receipt: title,
    cardRevision: title.revision,
    specDigest: title.specDigest,
    originalCapture: capture,
    currentCapture: { ...capture, sourceDigest: original.currentSourceDigest },
    originalSpecDigest: digest("2"),
    reconstructedSpecDigest: digest("2"),
    reconstructedSourceDigest: capture.sourceDigest,
    capturedPartCount: NonNegativeInt.make(4),
    capturedSyntheticPartCount: NonNegativeInt.make(1),
    status: "proven" as const,
    blockers: [],
    proofDigest: digest("3"),
  };
  const epoch = {
    epochId: "reviewed-source-epoch",
    subjectDigest: digest("4"),
    sourceDigest: original.currentSourceDigest,
  };
  const review: Review = {
    input: {
      commandId: CommandId.make("genesis-review"),
      proposal: {
        schemaVersion: "selectedSpecTitle/v1",
        proposalId: CommandId.make("proposal"),
        proof,
        expectedSourceEpoch: null,
        proposalDigest: digest("5"),
      },
      decision: "accept",
      reason: "Exact reviewed change",
    },
    reviewedBy: "Source reviewer",
    reviewedAt: title.acceptedAt,
    sourceRevision: epoch,
    mappingReceiptId: "review-mapping",
    receiptDigest: digest("6"),
  };
  const props: Props = {
    environmentId: EnvironmentId.make("isolated-environment"),
    card: {
      projectId,
      cardId,
      title: original.proposedTitle,
      revision: PositiveInt.make(8),
      stage: "execute",
      status: "active",
      spec: { specDigest: title.specDigest },
    },
    historyOnly: false,
    acceptedReview: review,
  };
  const subject: Subject = {
    schemaVersion: 1,
    projectId,
    cardId,
    expectedRevision: props.card.revision,
    expectedSpecDigest: title.specDigest,
    expectedSourceEpoch: epoch,
    genesisReviewCommandId: review.input.commandId,
    originalNativeSpecDigest: original.expectedSpecDigest,
    originalCapture: capture,
    originalSourceSpec: { path: original.sourceSpecPath, digest: proof.originalSpecDigest },
    originalTitle: original.originalTitle,
    currentNativeTitle: props.card.title,
    subjectDigest: digest("7"),
  };
  state.read = true;
  state.operate = false;
  state.subject = subject;
  state.history = [];
  state.previewError = null;
  state.returnSubject = null;
  state.returns = [];
  state.previewReturn.mockReset();
  state.readReturns.mockReset();
  state.reopen.mockReset();
  state.preview.mockReset();
  state.readHistory.mockReset();
  state.accept.mockReset();
  state.refresh.mockReset();
  return { props, subject, digest, time: title.acceptedAt };
}

it("pins original-source restoration to the current reviewed scope and keeps receipts passive", async () => {
  const { props, subject, digest, time } = setup();
  await using screen = await render(<WorkflowBoardCliOriginalSourceRestoration {...props} />);
  expect(state.preview).not.toHaveBeenCalled();
  expect(state.readHistory).not.toHaveBeenCalled();
  await screen.getByText("Original CLI source restorations", { exact: true }).click();
  expect(state.readHistory).toHaveBeenCalledWith({
    environmentId: props.environmentId,
    input: { projectId: props.card.projectId, cardId: props.card.cardId },
  });
  expect(state.preview).not.toHaveBeenCalled();
  await screen.getByRole("button", { name: "Compare original CLI source", exact: true }).click();
  await expect.element(screen.getByText(subject.originalTitle, { exact: true })).toBeVisible();
  await expect
    .element(screen.getByRole("button", { name: "Accept original source restoration" }))
    .not.toBeInTheDocument();
  state.operate = true;
  await screen.rerender(<WorkflowBoardCliOriginalSourceRestoration {...props} />);
  const accept = screen.getByRole("button", { name: "Accept original source restoration" });
  await expect.element(accept).toBeDisabled();
  await screen
    .getByLabelText("Reason for restoring the original CLI source")
    .fill("Preserve the original approved intent");
  await expect.element(accept).toBeDisabled();
  await screen.getByRole("checkbox").click();
  await expect.element(accept).toBeEnabled();
  state.subject = {
    ...subject,
    expectedSourceEpoch: {
      ...subject.expectedSourceEpoch,
      epochId: "later-reviewed-epoch",
      subjectDigest: digest("8"),
    },
    subjectDigest: digest("9"),
  };
  await screen.rerender(<WorkflowBoardCliOriginalSourceRestoration {...props} />);
  await expect.element(screen.getByRole("checkbox")).not.toBeChecked();
  await expect.element(accept).toBeDisabled();
  await screen.getByRole("checkbox").click();
  await expect.element(accept).toBeEnabled();
  state.subject = subject;
  await screen.rerender(<WorkflowBoardCliOriginalSourceRestoration {...props} />);
  await expect.element(screen.getByRole("checkbox")).not.toBeChecked();
  await expect.element(accept).toBeDisabled();
  await screen.getByRole("checkbox").click();
  for (const patch of [
    { projectId: ProjectId.make("foreign") },
    { cardId: WorkflowCardId.make("foreign") },
    { expectedRevision: PositiveInt.make(99) },
    { expectedSpecDigest: digest("8") },
    { genesisReviewCommandId: CommandId.make("foreign") },
    { originalNativeSpecDigest: digest("8") },
    { originalCapture: { ...subject.originalCapture, manifestDigest: digest("8") } },
    { originalSourceSpec: { ...subject.originalSourceSpec, digest: digest("8") } },
    { currentNativeTitle: "Other title" },
    { originalTitle: "Other original title" },
  ]) {
    state.subject = { ...subject, ...patch };
    await screen.rerender(<WorkflowBoardCliOriginalSourceRestoration {...props} />);
    await expect.element(accept).not.toBeInTheDocument();
  }
  state.subject = subject;
  await screen.rerender(
    <WorkflowBoardCliOriginalSourceRestoration
      {...props}
      card={{
        ...props.card,
        recoveryState: {
          incompleteJournalCount: NonNegativeInt.make(0),
          pendingJournalEntries: [],
          externalEdits: [],
          requiresReconciliation: true,
          workspaceGap: "Missing owned checkout",
        },
      }}
    />,
  );
  await expect
    .element(screen.getByRole("button", { name: "Compare original CLI source" }))
    .not.toBeInTheDocument();
  await expect.element(accept).not.toBeInTheDocument();
  state.operate = false;
  await screen.rerender(<WorkflowBoardCliOriginalSourceRestoration {...props} />);
  await expect.element(accept).not.toBeInTheDocument();
  expect(state.accept).not.toHaveBeenCalled();
  state.operate = true;
  await screen.rerender(<WorkflowBoardCliOriginalSourceRestoration {...props} />);
  state.accept.mockResolvedValue({ _tag: "Failure", cause: Cause.interrupt() });
  await accept.click();
  await expect.element(screen.getByRole("alert")).toBeVisible();
  const request = state.accept.mock.calls[0]![0];
  expect(request).toEqual({
    environmentId: props.environmentId,
    input: {
      commandId: expect.any(String),
      subject,
      reason: "Preserve the original approved intent",
    },
  });
  const receipt: Receipt = {
    input: request.input,
    revision: PositiveInt.make(9),
    specDigest: subject.originalNativeSpecDigest,
    sourceRevision: {
      epochId: "restored-original",
      subjectDigest: digest("9"),
      sourceDigest: subject.originalCapture.sourceDigest,
    },
    restoredBy: "Restoration operator",
    restoredAt: time,
    receiptDigest: digest("0"),
  };
  state.accept.mockResolvedValue({ _tag: "Success", value: receipt });
  await accept.click();
  await expect
    .element(screen.getByRole("status"))
    .toHaveTextContent(
      "Original CLI source restoration recorded. Fresh mappings and approvals are required.",
    );
  expect(state.accept.mock.calls[1]![0]).toEqual(request);
  state.history = [receipt];
  await screen.rerender(
    <WorkflowBoardCliOriginalSourceRestoration
      {...props}
      card={{ ...props.card, revision: PositiveInt.make(9), stage: "spec", status: "completed" }}
      historyOnly
    />,
  );
  await screen.getByText("Original CLI source restorations", { exact: true }).click();
  await expect
    .element(screen.getByText("Preserve the original approved intent", { exact: true }))
    .toBeVisible();
  await expect
    .element(screen.getByText("Restoration history is read-only.", { exact: true }))
    .toBeVisible();
  await expect
    .element(screen.getByRole("button", { name: "Compare original CLI source" }))
    .not.toBeInTheDocument();
  expect(state.accept).toHaveBeenCalledTimes(2);
  state.read = false;
  await screen.rerender(<WorkflowBoardCliOriginalSourceRestoration {...props} />);
  await expect
    .element(screen.getByText("Original CLI source restorations", { exact: true }))
    .not.toBeInTheDocument();
});

it("returns the exact restored-original head without changing legacy return or archived authority", async () => {
  const { props, subject, digest, time } = setup();
  state.operate = true;
  const review = props.acceptedReview;
  const proof = review.input.proposal.proof;
  const legacy: ReturnReceipt["input"]["subject"] = {
    schemaVersion: 1,
    projectId: subject.projectId,
    cardId: subject.cardId,
    expectedRevision: props.card.revision,
    expectedSpecDigest: subject.expectedSpecDigest,
    expectedSourceEpoch: subject.expectedSourceEpoch,
    genesisReviewCommandId: subject.genesisReviewCommandId,
    sourceCapture: proof.currentCapture,
    nativeTitle: props.card.title,
    subjectDigest: digest("b"),
  };
  state.returnSubject = legacy;
  await using screen = await render(<WorkflowBoardCliSourceReturn {...props} />);
  await screen.getByText("Reviewed CLI source returns", { exact: true }).click();
  await screen.getByRole("button", { name: "Compare current CLI source", exact: true }).click();
  await expect.element(screen.getByLabelText("Reason for reopening the CLI source")).toBeVisible();
  expect(state.readHistory).not.toHaveBeenCalled();
  const restoration: Receipt = {
    input: {
      commandId: CommandId.make("original-restoration"),
      subject,
      reason: "Restore original intent",
    },
    revision: PositiveInt.make(9),
    specDigest: digest("8"),
    sourceRevision: {
      epochId: "original-restoration",
      subjectDigest: digest("9"),
      sourceDigest: subject.originalCapture.sourceDigest,
    },
    restoredBy: "Original restorer",
    restoredAt: time,
    receiptDigest: digest("0"),
  };
  const card = {
    ...props.card,
    title: subject.originalTitle,
    revision: PositiveInt.make(11),
    stage: "plan" as const,
    spec: { specDigest: restoration.specDigest },
  };
  const original: ReturnReceipt["input"]["subject"] = {
    ...legacy,
    expectedRevision: card.revision,
    expectedSpecDigest: card.spec.specDigest,
    expectedSourceEpoch: restoration.sourceRevision,
    sourceCapture: subject.originalCapture,
    nativeTitle: card.title,
    subjectDigest: digest("a"),
  };
  state.returnSubject = original;
  state.history = [restoration];
  await screen.rerender(<WorkflowBoardCliSourceReturn {...props} card={card} />);
  await expect
    .element(screen.getByRole("button", { name: "Reopen reviewed CLI source", exact: true }))
    .not.toBeInTheDocument();
  expect(state.readHistory).not.toHaveBeenCalled();
  const view = () => (
    <WorkflowBoardCliSourceReturn {...props} card={card} originalSourceRestorationAvailable />
  );
  await screen.rerender(view());
  await expect
    .element(screen.getByText("This return uses the restored original source.", { exact: true }))
    .toBeVisible();
  for (const changed of [
    { ...restoration, specDigest: digest("e") },
    { ...restoration, revision: PositiveInt.make(99) },
    {
      ...restoration,
      input: {
        ...restoration.input,
        subject: { ...subject, genesisReviewCommandId: CommandId.make("foreign") },
      },
    },
    {
      ...restoration,
      input: {
        ...restoration.input,
        subject: {
          ...subject,
          originalCapture: { ...subject.originalCapture, manifestDigest: digest("e") },
        },
      },
    },
    {
      ...restoration,
      input: {
        ...restoration.input,
        subject: { ...subject, cardId: WorkflowCardId.make("foreign") },
      },
    },
  ]) {
    state.history = [changed];
    await screen.rerender(view());
    await expect
      .element(screen.getByRole("button", { name: "Reopen reviewed CLI source", exact: true }))
      .not.toBeInTheDocument();
  }
  state.history = [restoration];
  const head: ReturnReceipt = {
    input: {
      commandId: CommandId.make("later-original-return"),
      subject: original,
      reason: "Earlier exact return",
    },
    revision: PositiveInt.make(12),
    specDigest: restoration.specDigest,
    sourceRevision: {
      epochId: "later-original-return",
      subjectDigest: digest("c"),
      sourceDigest: subject.originalCapture.sourceDigest,
    },
    returnedBy: "Earlier operator",
    returnedAt: time,
    receiptDigest: digest("d"),
  };
  card.revision = PositiveInt.make(14);
  state.returnSubject = {
    ...original,
    expectedRevision: card.revision,
    expectedSourceEpoch: head.sourceRevision,
  };
  await screen.rerender(view());
  await expect
    .element(screen.getByRole("button", { name: "Reopen reviewed CLI source", exact: true }))
    .not.toBeInTheDocument();
  state.returns = [head];
  await screen.rerender(view());
  const reopen = screen.getByRole("button", { name: "Reopen reviewed CLI source", exact: true });
  await expect.element(reopen).toBeDisabled();
  await screen
    .getByLabelText("Reason for reopening the CLI source")
    .fill("Revisit the restored original");
  await expect.element(reopen).toBeEnabled();
  state.operate = false;
  await screen.rerender(view());
  await expect.element(reopen).not.toBeInTheDocument();
  state.operate = true;
  await screen.rerender(view());
  state.reopen.mockImplementation(async (request) => ({
    _tag: "Success",
    value: { ...head, input: request.input, revision: PositiveInt.make(15) },
  }));
  await reopen.click();
  await expect
    .element(screen.getByRole("status"))
    .toHaveTextContent("Reviewed CLI source returned to Spec.");
  expect(state.reopen).toHaveBeenCalledExactlyOnceWith({
    environmentId: props.environmentId,
    input: {
      commandId: expect.any(String),
      subject: state.returnSubject,
      reason: "Revisit the restored original",
    },
  });
  await screen.rerender(
    <ArchivedOriginalSourceRestorations
      inspection={{ receipts: [restoration], unavailableCount: 2, omittedCount: 3 }}
    />,
  );
  await expect.element(screen.getByText("Historical record only", { exact: true })).toBeVisible();
  await expect.element(screen.getByText("Restore original intent", { exact: true })).toBeVisible();
  await expect
    .element(screen.getByText("Unavailable original source restorations 2", { exact: true }))
    .toBeVisible();
  await expect
    .element(screen.getByText("Omitted archive records 3", { exact: true }))
    .toBeVisible();
  expect(screen.container.querySelectorAll("button,input,textarea")).toHaveLength(0);
});
