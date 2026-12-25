import {
  PositiveInt,
  ThreadId,
  WS_METHODS,
  WorkflowBoardStageRunId,
  type WorkflowBoardStageRunLink,
} from "@legioncode/contracts";
import { DEFAULT_CLIENT_SETTINGS } from "@legioncode/contracts/settings";
import { createMemoryHistory } from "@tanstack/react-router";
import type * as Context from "effect/Context";
import { expect, it, vi } from "vite-plus/test";

import { AppRoot } from "~/AppRoot";
import "~/components/ChatView";
import {
  BOARD_AT,
  boardRequestError,
  installWorkflowBoardFixtures,
  makeBoardCardDetail,
} from "~/components/workflows/board/workflowBoardE2eFixtures";
import { __setClientSettingsForTests } from "~/hooks/useSettings";
import "~/index.css";
import { getRouter } from "~/router";
import { appAtomRegistry } from "~/rpc/atomRegistry";
import {
  ENVIRONMENT_ID,
  PROJECT_ID,
  installFakeEnvironment,
  threadWithHistory,
  type FakeDriver,
} from "../../../test/fakeEnvironment";
import { render } from "../../../test/render";

const boardEnvState = vi.hoisted(() => ({ enabled: true, supported: true }));

vi.mock(
  "../../../../../packages/client-runtime/src/connection/driver.ts",
  async (importOriginal) => {
    const [actual, { fakeDriver }, Layer, EffectMod, StreamMod] = await Promise.all([
      importOriginal<{ readonly ConnectionDriver: Context.Key<unknown, FakeDriver> }>(),
      import("../../../test/fakeEnvironment"),
      import("effect/Layer"),
      import("effect/Effect"),
      import("effect/Stream"),
    ]);

    const buildAugmentedConfig = (base: Record<string, unknown>) => {
      const env = (base.environment ?? {}) as Record<string, unknown>;
      const caps = (env.capabilities ?? {}) as Record<string, unknown>;
      const settings = (base.settings ?? {}) as Record<string, unknown>;
      return {
        ...base,
        environment: {
          ...env,
          capabilities: {
            ...caps,
            projectWorkflowBoard: boardEnvState.supported,
          },
        },
        settings: {
          ...settings,
          workflowsEnabled: boardEnvState.enabled,
        },
      };
    };

    const wrappedDriver: FakeDriver = {
      ...fakeDriver,
      connect: (entry) =>
        EffectMod.map(fakeDriver.connect(entry), (lease) => ({
          ...lease,
          session: {
            ...lease.session,
            initialConfig: EffectMod.map(lease.session.initialConfig, (cfg) =>
              buildAugmentedConfig(cfg as unknown as Record<string, unknown>),
            ) as never,
            subscribeServerConfig: () =>
              StreamMod.map(lease.session.subscribeServerConfig(), (evt) => {
                if (evt.type === "snapshot") {
                  return {
                    ...evt,
                    config: buildAugmentedConfig(
                      evt.config as unknown as Record<string, unknown>,
                    ) as never,
                  };
                }
                return evt;
              }),
          },
        })),
    };

    return { ...actual, layer: Layer.succeed(actual.ConnectionDriver, wrappedDriver) };
  },
);

vi.mock(import("~/rpc/requestLatencyState"), async (original) => ({
  ...(await original()),
  trackRpcRequestSent: () => {},
}));

const CHAT = "feature-chat";

function draftingRun(stage: "spec" | "plan"): WorkflowBoardStageRunLink {
  return {
    id: WorkflowBoardStageRunId.make(`run-${stage}`),
    stage,
    stableLaunchKey: `chat-${stage}`,
    status: "running",
    cardRevision: PositiveInt.make(1),
    runId: null,
    threadId: ThreadId.make(CHAT),
    projectId: PROJECT_ID,
    workspaceStrategy: { type: "root" },
    worktreePath: null,
    branch: null,
    modelSelection: makeBoardCardDetail({ cardId: "x", title: "x" }).modelSelection!,
    runtimeMode: "full-access",
    interactionMode: "default",
    lastError: null,
    createdAt: BOARD_AT,
    updatedAt: BOARD_AT,
    endedAt: null,
  };
}

const exportCard = () =>
  makeBoardCardDetail({
    cardId: "export",
    title: "Export rows",
    chatThreadId: ThreadId.make(CHAT),
    revision: PositiveInt.make(3),
    stageRuns: [draftingRun("spec")],
  });

async function openChat(workflowsEnabled = true) {
  await using stack = new AsyncDisposableStack();
  boardEnvState.enabled = workflowsEnabled;
  __setClientSettingsForTests({
    ...DEFAULT_CLIENT_SETTINGS,
    onboardingCompletedAt: "2026-01-01T00:00:00.000Z",
  });
  stack.use(installFakeEnvironment([threadWithHistory(CHAT, 1)]));
  const board = stack.use(
    installWorkflowBoardFixtures([
      exportCard(),
      makeBoardCardDetail({ cardId: "other", title: "Someone else's card" }),
    ]),
  );
  appAtomRegistry.reset();
  const router = getRouter(createMemoryHistory({ initialEntries: [`/${ENVIRONMENT_ID}/${CHAT}`] }));
  await router.load();
  const screen = stack.use(
    // AppRoot owns its router instance.
    await render(<AppRoot router={router} />, { router: false }),
  );
  const owned = stack.move();
  return { ...screen, board, [Symbol.asyncDispose]: () => owned.disposeAsync() };
}

it("approves exactly the spec on screen and refuses one that changed", async () => {
  await using screen = await openChat();
  const panel = screen.getByRole("region", { name: "Feature: Export rows" });
  const approve = panel.getByRole("button", { name: "Approve spec" });
  await expect.element(panel.getByText("Board detail loads cleanly.")).toBeVisible();
  await expect.element(screen.getByText("Someone else's card")).not.toBeInTheDocument();

  screen.board.on(WS_METHODS.workflowBoardApproveSpec, (_input, board) => {
    board.advance("export", {
      spec: {
        ...board.get("export").spec,
        acceptanceCriteria: [{ id: "AC-01", text: "A newer criterion." }],
        specDigest: "sha256:newer",
      },
    });
    throw boardRequestError("revision_conflict", "stale");
  });
  await approve.click();
  await expect
    .element(panel.getByRole("alert"))
    .toHaveTextContent("This feature changed. Check the new version, then try again.");
  await expect.element(panel.getByText("A newer criterion.")).toBeVisible();

  screen.board.on(WS_METHODS.workflowBoardApproveSpec, (_input, board) => {
    const card = board.advance("export", { stage: "plan", specApprovalStatus: "valid" });
    return {
      cardId: card.cardId,
      revision: card.revision,
      specApproval: {
        id: "approval",
        cardId: card.cardId,
        gate: "spec",
        status: "valid",
        artifactDigest: "sha256:newer",
        revision: card.revision,
        actor: "client",
        approvedAt: BOARD_AT,
      },
      card,
    };
  });
  await approve.click();
  await expect.element(panel.getByRole("button", { name: "Draft the plan" })).toBeVisible();
  expect(screen.board.callsTo(WS_METHODS.workflowBoardApproveSpec)).toEqual([
    { cardId: "export", expectedRevision: 3, expectedDigest: "sha256:spec-export" },
    { cardId: "export", expectedRevision: 4, expectedDigest: "sha256:newer" },
  ]);
});

it("shows the limits and commands a person is about to approve", async () => {
  await using screen = await openChat();
  const panel = screen.getByRole("region", { name: "Feature: Export rows" });
  const { spec } = screen.board.get("export");
  screen.board.advance("export", {
    spec: { ...spec, constraints: ["Never touch billing."], sourceRefs: ["docs/export.md"] },
  });
  await expect.element(panel.getByText("Never touch billing.")).toBeVisible();
  await expect.element(panel.getByText("docs/export.md")).toBeVisible();
  screen.board.advance("export", {
    stage: "plan",
    plan: null,
    tasks: [
      {
        taskId: "T1",
        title: "Write the file",
        filesAllowed: ["src/export.ts"],
        filesForbidden: ["src/billing.ts"],
        verificationCommands: [["node", "-e", "do something"]],
        testingMethod: "existing-checks",
      },
    ],
  });
  await expect.element(panel.getByText("Forbidden files: src/billing.ts")).toBeVisible();
  await expect.element(panel.getByText('$ node -e "do something"')).toBeVisible();
});

it("says why a plan failed and lets a person try again", async () => {
  await using screen = await openChat();
  const panel = screen.getByRole("region", { name: "Feature: Export rows" });
  screen.board.on(WS_METHODS.workflowBoardStartStage, (_input, board) => {
    const card = board.advance("export", { stageRuns: [draftingRun("plan")] });
    return {
      cardId: card.cardId,
      revision: card.revision,
      stage: "plan",
      stageRunId: "run-plan",
      runId: null,
      threadId: CHAT,
      resumed: false,
    };
  });
  screen.board.advance("export", {
    stage: "plan",
    plan: null,
    tasks: [],
    stageRuns: [
      {
        ...draftingRun("plan"),
        status: "failed",
        lastError: "You’ve hit your usage limit. Try again at Dec 28th, 2026 4:31 PM.",
        endedAt: BOARD_AT,
      },
    ],
  });
  await expect
    .element(panel.getByText("The plan was not drafted because you reached your usage limit."))
    .toBeVisible();
  await expect
    .element(panel.getByText("The provider says to try again at Dec 28th, 2026 4:31 PM."))
    .toBeVisible();
  await panel.getByRole("button", { name: "Try again" }).click();
  const stopped = panel.getByText(/^The agent stopped without saving a plan\./);
  await expect.element(panel.getByText(/^The plan was not drafted/)).not.toBeInTheDocument();
  await expect.element(stopped).not.toBeInTheDocument();
  screen.board.advance("export", {
    stageRuns: [{ ...draftingRun("plan"), updatedAt: "2000-01-01T00:00:00.000Z" }],
  });
  await expect.element(stopped).toBeVisible();
  await expect.element(panel.getByRole("button", { name: "Try again" })).toBeVisible();
  expect(screen.board.callsTo(WS_METHODS.workflowBoardStartStage)).toMatchObject([
    { cardId: "export", stage: "plan" },
  ]);
});

it("moves the cursor to the composer to ask for changes, and follows the board", async () => {
  await using screen = await openChat();
  const panel = screen.getByRole("region", { name: "Feature: Export rows" });
  await panel.getByRole("button", { name: "Ask for changes" }).click();
  await vi.waitFor(() =>
    expect(document.activeElement?.closest("[data-chat-composer-stack]")).not.toBeNull(),
  );
  screen.board.advance("export", { stage: "execute" });
  await expect.element(panel.getByRole("button", { name: "Approve spec" })).not.toBeInTheDocument();
  await expect
    .element(panel.getByRole("link", { name: "Open on the board" }))
    .toHaveAttribute("href", expect.stringContaining("card=export"));
  const { chatThreadId: _unlinked, ...card } = screen.board.get("export");
  screen.board.put(card);
  await expect.element(panel).not.toBeInTheDocument();
});

it("shows no feature while Workflows is off", async () => {
  await using screen = await openChat(false);
  await expect.element(screen.getByText("feature-chat: question 0")).toBeVisible();
  await expect
    .element(screen.getByRole("region", { name: "Feature: Export rows" }))
    .not.toBeInTheDocument();
  expect(screen.board.callsTo(WS_METHODS.workflowBoardSubscribe)).toEqual([]);
});
