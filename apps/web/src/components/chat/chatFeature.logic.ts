import {
  canApproveWorkflowBoardPlan,
  canApproveWorkflowBoardSpec,
} from "@legioncode/client-runtime/workflow-board";
import {
  PositiveInt,
  WorkflowBoardRequestError,
  type ThreadId,
  type WorkflowBoardApprovePlanInput,
  type WorkflowBoardApproveSpecInput,
  type WorkflowBoardCardSummary,
  type WorkflowBoardPlannedCheck,
  type WorkflowBoardTaskContract,
  type WorkflowCardDetail,
} from "@legioncode/contracts";
import * as Schema from "effect/Schema";

/** The unfinished card this chat drafts. The server links it; nothing is read from messages. */
export function chatFeatureCard(
  cards: ReadonlyArray<WorkflowBoardCardSummary>,
  threadId: ThreadId,
): WorkflowBoardCardSummary | null {
  return (
    cards.find((card) => card.chatThreadId === threadId && card.status !== "completed") ?? null
  );
}

export interface ChatFeatureView {
  readonly phase: "spec" | "plan" | "board";
  /** The stage has content a person can review. */
  readonly drafted: boolean;
  /** `chat` saves drafts from this chat's messages, `board` runs in a thread of its own. */
  readonly draftingIn: "chat" | "board" | null;
  readonly canApprove: boolean;
  readonly questions: ReadonlyArray<string>;
  readonly tasks: ReadonlyArray<WorkflowBoardTaskContract>;
  readonly checks: ReadonlyArray<WorkflowBoardPlannedCheck>;
}

export function chatFeatureView(card: WorkflowCardDetail, threadId: ThreadId): ChatFeatureView {
  const tasks = card.plan?.tasks ?? card.tasks ?? [];
  const checks = card.plan?.checks ?? card.checks ?? [];
  if (card.stage !== "spec" && card.stage !== "plan") {
    return {
      phase: "board",
      drafted: true,
      draftingIn: null,
      canApprove: false,
      questions: [],
      tasks,
      checks,
    };
  }
  const running = card.stageRuns.filter(
    (run) => run.stage === card.stage && run.status === "running",
  );
  const draftingIn = running.some((run) => run.threadId === threadId)
    ? "chat"
    : running.length > 0
      ? "board"
      : null;
  const unresolved = new Set(card.exploration?.unresolvedIds);
  const questions = [
    ...(card.exploration?.decisions ?? [])
      .filter((decision) => unresolved.has(decision.id))
      .map((decision) => decision.prompt),
    ...(card.challengeReceipt?.concerns ?? [])
      .filter((concern) => concern.disposition === "unresolved")
      .map((concern) => concern.summary),
  ];
  const isSpec = card.stage === "spec";
  return {
    phase: card.stage,
    drafted: isSpec ? card.spec.acceptanceCriteria.length > 0 : tasks.length > 0,
    draftingIn,
    canApprove: isSpec
      ? canApproveWorkflowBoardSpec({ detail: card, canOperate: true })
      : canApproveWorkflowBoardPlan({ detail: card, canOperate: true }),
    questions: isSpec ? questions : [],
    tasks,
    checks,
  };
}

const isBoardError = Schema.is(WorkflowBoardRequestError);

/** The server refused because the card moved on from what was on screen. */
export function isOutdatedApproval(error: unknown): boolean {
  return (
    isBoardError(error) && (error.code === "revision_conflict" || error.code === "digest_mismatch")
  );
}

/** Names the revision and digest on screen, so the server refuses anything newer. */
export function specApprovalInput(card: WorkflowCardDetail): WorkflowBoardApproveSpecInput {
  return {
    cardId: card.cardId,
    expectedRevision: PositiveInt.make(card.revision),
    ...(card.spec.specDigest === null ? {} : { expectedDigest: card.spec.specDigest }),
  };
}

export function planApprovalInput(card: WorkflowCardDetail): WorkflowBoardApprovePlanInput {
  const planDigest = card.plan?.planDigest ?? null;
  return {
    cardId: card.cardId,
    expectedRevision: PositiveInt.make(card.revision),
    ...(card.spec.specDigest === null ? {} : { expectedSpecDigest: card.spec.specDigest }),
    ...(planDigest === null ? {} : { expectedPlanDigest: planDigest }),
  };
}
