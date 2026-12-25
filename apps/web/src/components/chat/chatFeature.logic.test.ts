import {
  PositiveInt,
  ThreadId,
  WorkflowBoardStageRunId,
  WorkflowBoardTaskContract,
  type WorkflowCardDetail,
} from "@legioncode/contracts";
import * as Schema from "effect/Schema";
import { describe, expect, it } from "vite-plus/test";

import { BOARD_AT, makeBoardCardDetail } from "../workflows/board/workflowBoardE2eFixtures";
import { chatFeatureCard, chatFeatureView, endedWithoutDraft } from "./chatFeature.logic";

const chat = ThreadId.make("chat");
const run = (
  stage: "spec" | "plan",
  threadId: string,
  status: "running" | "completed" | "failed" = "running",
  lastError: string | null = null,
): WorkflowCardDetail["stageRuns"][number] => ({
  id: WorkflowBoardStageRunId.make(`${stage}-${threadId}`),
  stage,
  stableLaunchKey: "key",
  status,
  cardRevision: PositiveInt.make(1),
  runId: null,
  threadId: ThreadId.make(threadId),
  projectId: makeBoardCardDetail({ cardId: "c", title: "t" }).projectId,
  workspaceStrategy: { type: "root" },
  worktreePath: null,
  branch: null,
  modelSelection: makeBoardCardDetail({ cardId: "c", title: "t" }).modelSelection!,
  runtimeMode: "full-access",
  interactionMode: "default",
  lastError,
  createdAt: BOARD_AT,
  updatedAt: BOARD_AT,
  endedAt: null,
});
const task = Schema.decodeSync(WorkflowBoardTaskContract)({
  taskId: "T1",
  title: "Write the file",
  filesAllowed: ["src/export.ts"],
  testingMethod: "existing-checks",
});
const card = (patch: Partial<WorkflowCardDetail>) =>
  makeBoardCardDetail({ cardId: "card", title: "Export", ...patch });

describe("chatFeatureCard", () => {
  it("finds only the unfinished card linked to this chat", () => {
    const linked = card({ chatThreadId: chat });
    expect(chatFeatureCard([card({}), linked], chat)).toBe(linked);
    expect(chatFeatureCard([linked], ThreadId.make("other"))).toBeNull();
    expect(chatFeatureCard([card({ chatThreadId: chat, status: "completed" })], chat)).toBeNull();
  });
});

describe("chatFeatureView", () => {
  it.each([
    ["drafts here", [run("spec", "chat")], "chat"],
    ["drafts in a board thread", [run("spec", "board")], "board"],
    ["is not drafting", [run("spec", "chat", "completed")], null],
    [
      "ignores the spec run once the card is in plan",
      [run("plan", "board"), run("spec", "chat")],
      "chat",
    ],
  ] as const)("%s", (_name, stageRuns, draftingIn) => {
    expect(chatFeatureView(card({ stageRuns: [...stageRuns] }), chat).draftingIn).toBe(draftingIn);
  });

  it.each([
    [
      "names a usage limit and its reset time",
      "You’ve hit your usage limit. Visit https://chatgpt.com/settings/usage to purchase more credits or try again at Dec 28th, 2026 4:31 PM.",
      { usageLimit: true, retryAt: "Dec 28th, 2026 4:31 PM" },
    ],
    [
      "names a usage limit without a reset time",
      "You've hit your usage limit.",
      { usageLimit: true, retryAt: null },
    ],
    ["passes on any other reason", "stream closed", { usageLimit: false, retryAt: null }],
    ["has no reason to give", null, { usageLimit: false, retryAt: null }],
  ] as const)("a failed draft %s", (_name, lastError, failure) => {
    const failed = card({ stage: "plan", stageRuns: [run("plan", "chat", "failed", lastError)] });
    const view = chatFeatureView(failed, chat);
    expect(view.failure).toEqual({ ...failure, message: lastError });
    expect(view.draftingIn).toBeNull();
    const retried = [...failed.stageRuns, run("plan", "chat")];
    expect(chatFeatureView({ ...failed, stageRuns: retried }, chat).failure).toBeNull();
  });

  it.each([
    ["the turn that drafts it ended", {}, "2026-12-31T00:00:00.000Z", false, true],
    ["its turn is still running", {}, "2026-12-31T00:00:00.000Z", true, false],
    ["only the turn before it ended", {}, "2020-01-01T00:00:00.000Z", false, false],
    ["no turn has ended", {}, null, false, false],
    ["there is a draft", { tasks: [task] }, "2026-12-31T00:00:00.000Z", false, false],
  ] as const)("asks for a next step when %s: %#", (_name, patch, endedAt, working, expected) => {
    const planning = card({ stage: "plan", stageRuns: [run("plan", "chat")], ...patch });
    expect(endedWithoutDraft(chatFeatureView(planning, chat), endedAt, working)).toBe(expected);
  });

  it("holds approval until every raised question is settled", () => {
    const view = chatFeatureView(
      card({
        exploration: {
          roundIndex: 1,
          pendingRoundPrompt: false,
          paused: false,
          unresolvedIds: ["D1"],
          decisions: [
            {
              id: "D1",
              prompt: "Which columns?",
              status: "unresolved",
              lastAction: null,
              answer: null,
              updatedAt: BOARD_AT,
            },
          ],
        },
      }),
      chat,
    );
    expect(view).toMatchObject({ canApprove: false, questions: ["Which columns?"] });
  });

  it("offers the plan for review only once it has tasks", () => {
    const empty = chatFeatureView(card({ stage: "plan" }), chat);
    const planned = chatFeatureView(card({ stage: "plan", tasks: [task] }), chat);
    expect([empty.drafted, planned.drafted]).toEqual([false, true]);
    expect(chatFeatureView(card({ stage: "execute", tasks: [task] }), chat).phase).toBe("board");
  });
});
