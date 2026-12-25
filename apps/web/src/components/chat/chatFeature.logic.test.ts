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
import { chatFeatureCard, chatFeatureView } from "./chatFeature.logic";

const chat = ThreadId.make("chat");
const run = (
  stage: "spec" | "plan",
  threadId: string,
  status: "running" | "completed" = "running",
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
  lastError: null,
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
