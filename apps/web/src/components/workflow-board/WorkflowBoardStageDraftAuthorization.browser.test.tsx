import {
  EnvironmentId,
  PositiveInt,
  ProjectId,
  ThreadId,
  WorkflowBoardApprovalId,
  WorkflowCardId,
  type WorkflowBoardStageDraftAuthorization as Grant,
} from "@legioncode/contracts";
import { Atom } from "effect/reactivity";
import { expect, it, vi } from "vite-plus/test";

import { render } from "../../../test/render";
import { WorkflowBoardStageDraftAuthorization } from "./WorkflowBoardStageDraftAuthorization";

const state = vi.hoisted(() => ({
  operator: true,
  grant: null as Grant | null,
  activeRunId: "run" as string | null,
  refresh: vi.fn(),
  read: vi.fn(),
  authorize: vi.fn(),
  revoke: vi.fn(),
}));

const permissionAtoms = new WeakSet<object>();
const operationPermission = () => {
  const atom = Atom.make(state.operator);
  permissionAtoms.add(atom);
  return atom;
};
vi.mock("@effect/atom-react", async (original) => {
  const actual = await original<typeof import("@effect/atom-react")>();
  return {
    ...actual,
    useAtomValue: (...args: Parameters<typeof actual.useAtomValue>) => {
      const value = actual.useAtomValue(...args);
      return permissionAtoms.has(args[0]) ? state.operator : value;
    },
  };
});
vi.mock("../../state/workflowBoard", () => ({
  workflowBoard: {
    stageDraftAuthorization: state.read,
    stageDraftAuthorizationPermissionAtom: () => operationPermission(),
    authorizeStageDraft: { permissionAtom: () => operationPermission(), name: "authorize" },
    revokeStageDraftAuthorization: {
      permissionAtom: () => operationPermission(),
      name: "revoke",
    },
  },
}));
vi.mock("../../state/query", () => ({
  useEnvironmentQuery: (query: unknown) => ({
    data: query ? state.grant : null,
    isSuccess: query != null,
    isPending: false,
    error: null,
    refresh: state.refresh,
  }),
}));
vi.mock("../../state/entities", () => ({
  useThreadShell: () => ({
    latestRun: { runId: "run" },
    runtime: { activeRunId: state.activeRunId },
  }),
}));
vi.mock("../../state/use-atom-command", () => ({
  useAtomCommand: (command: { name: "authorize" | "revoke" }) => state[command.name],
}));

function setup(stage: "spec" | "plan" = "spec") {
  const environmentId = EnvironmentId.make("native-host");
  const specApprovalId = WorkflowBoardApprovalId.make("accepted-spec-v2");
  const expectedSpecDigest = "sha256:accepted-spec";
  const run = {
    projectId: ProjectId.make("project"),
    cardId: WorkflowCardId.make("card"),
    stageRunId: `native-${stage}`,
    threadId: ThreadId.make(`linked-${stage}`),
  };
  const request = { ...run, expectedRevision: PositiveInt.make(4) };
  const input = stage === "plan" ? { ...request, stage, expectedSpecDigest } : request;
  const scope = {
    ...run,
    ...(stage === "plan"
      ? { stage: "plan" as const, specApprovalId, specDigest: expectedSpecDigest }
      : {}),
    allowedProposalKinds: stage === "plan" ? (["plan"] as const) : (["spec", "challenge"] as const),
    requiresFreshTurn: true,
  } as const;
  state.operator = true;
  state.activeRunId = "run";
  state.refresh.mockReset();
  state.grant = {
    ...scope,
    status: "unavailable",
    authorizationId: null,
    expiresAt: null,
  };
  state.read.mockReset().mockReturnValue("scope");
  state.authorize.mockReset().mockImplementation(() => {
    state.grant = {
      ...scope,
      status: "authorized",
      authorizationId: "draft-auth",
      expiresAt: "2026-11-29T05:05:00Z",
    };
    return { _tag: "Success", value: state.grant };
  });
  state.revoke.mockReset().mockImplementation(() => {
    state.grant = {
      ...scope,
      status: "revoked",
      authorizationId: "draft-auth",
      expiresAt: null,
    };
    return { _tag: "Success", value: state.grant };
  });
  return { environmentId, input, ...(stage === "plan" ? { specApprovalId } : {}) };
}

it("authorizes and revokes draft proposals only for the inspected Spec stage", async () => {
  const props = setup();
  await using screen = await render(<WorkflowBoardStageDraftAuthorization {...props} />);
  await expect
    .element(screen.getByRole("status"))
    .toHaveTextContent(
      "Drafts are not authorized right now. Authorizing starts a turn in the linked thread.",
    );
  expect(state.read).toHaveBeenCalledWith(props);
  await screen.getByRole("button", { name: "Authorize draft proposals" }).click();
  expect(state.authorize).toHaveBeenCalledExactlyOnceWith(props);
  await expect
    .element(screen.getByText("The linked Spec thread can save drafts until its turn ends."))
    .toBeVisible();

  state.refresh.mockClear();
  state.activeRunId = null;
  await screen.rerender(<WorkflowBoardStageDraftAuthorization {...props} />);
  await vi.waitFor(() => expect(state.refresh).toHaveBeenCalledOnce());

  const authorized = state.grant;
  if (authorized == null) throw new Error("expected authorized scope");
  state.grant = { ...authorized, threadId: ThreadId.make("other-spec") };
  await screen.rerender(<WorkflowBoardStageDraftAuthorization {...props} />);
  await expect
    .element(screen.getByRole("button", { name: "Authorize draft proposals" }))
    .toBeDisabled();

  state.grant = authorized;
  await screen.rerender(<WorkflowBoardStageDraftAuthorization {...props} />);
  await screen.getByRole("button", { name: "Revoke draft authorization" }).click();
  expect(state.revoke).toHaveBeenCalledExactlyOnceWith(props);
  await expect
    .element(screen.getByRole("status"))
    .toHaveTextContent("Draft authorization revoked.");

  state.operator = false;
  await screen.rerender(<WorkflowBoardStageDraftAuthorization {...props} />);
  await expect
    .element(screen.getByRole("button", { name: "Authorize draft proposals" }))
    .toBeDisabled();
});

it("requires the exact accepted Spec epoch before authorizing Plan draft proposals", async () => {
  const props = setup("plan");
  const exact = state.grant;
  if (exact == null) throw new Error("expected Plan draft scope");
  state.grant = { ...exact, specApprovalId: WorkflowBoardApprovalId.make("accepted-spec-v1") };
  await using screen = await render(<WorkflowBoardStageDraftAuthorization {...props} />);

  const authorize = screen.getByRole("button", { name: "Authorize draft proposals" });
  await expect.element(authorize).toBeDisabled();
  state.grant = { ...exact, specDigest: "sha256:changed-spec" };
  await screen.rerender(<WorkflowBoardStageDraftAuthorization {...props} />);
  await expect.element(authorize).toBeDisabled();
  expect(state.authorize).not.toHaveBeenCalled();

  state.grant = exact;
  await screen.rerender(<WorkflowBoardStageDraftAuthorization {...props} />);
  await authorize.click();
  expect(state.authorize).toHaveBeenCalledExactlyOnceWith({
    environmentId: props.environmentId,
    input: props.input,
  });
  await expect
    .element(screen.getByText("The linked Plan thread can save drafts until its turn ends."))
    .toBeVisible();
});
