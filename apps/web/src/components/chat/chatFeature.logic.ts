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

/** Providers whose turns can be given the planning tools; the server decides again on each turn. */
export function isPlanningDriver(driver: string | undefined): boolean {
  return driver === "codex" || driver === "claudeAgent";
}

/** The unfinished card this chat drafts. The server links it; nothing is read from messages. */
export function chatFeatureCard(
  cards: ReadonlyArray<WorkflowBoardCardSummary>,
  threadId: ThreadId,
): WorkflowBoardCardSummary | null {
  return (
    cards.find((card) => card.chatThreadId === threadId && card.status !== "completed") ?? null
  );
}

export interface ChatFeatureFailure {
  readonly message: string | null;
  readonly usageLimit: boolean;
  /** The provider's own wording. It names no time zone, so it is not parsed further. */
  readonly retryAt: string | null;
}

function chatFeatureFailure(message: string | null): ChatFeatureFailure {
  const usageLimit = /usage limit/i.test(message ?? "");
  const retryAt = usageLimit ? /try again at (.+?)\.?$/i.exec(message ?? "")?.[1] : undefined;
  return { message, usageLimit, retryAt: retryAt ?? null };
}

export interface ChatFeatureView {
  readonly phase: "spec" | "plan" | "board";
  /** The stage has content a person can review. */
  readonly drafted: boolean;
  /** `chat` saves drafts from this chat's messages, `board` runs in a thread of its own. */
  readonly draftingIn: "chat" | "board" | null;
  /** When the stage was last started, by the server's clock. */
  readonly startedAt: string | null;
  /** Why the stage's last draft ended in an error, until someone starts it again. */
  readonly failure: ChatFeatureFailure | null;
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
      startedAt: null,
      failure: null,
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
  const latest = card.stageRuns.findLast((run) => run.stage === card.stage);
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
    startedAt: latest?.updatedAt ?? null,
    failure:
      draftingIn === null && latest?.status === "failed"
        ? chatFeatureFailure(latest.lastError)
        : null,
    canApprove: isSpec
      ? canApproveWorkflowBoardSpec({ detail: card, canOperate: true })
      : canApproveWorkflowBoardPlan({ detail: card, canOperate: true }),
    questions: isSpec ? questions : [],
    tasks,
    checks,
  };
}

/** The chat's turn is over and left nothing to review. A stage's own turn ends after its start. */
export function endedWithoutDraft(
  view: ChatFeatureView,
  lastTurnEndedAt: string | null,
  working: boolean,
): boolean {
  return (
    view.draftingIn === "chat" &&
    !view.drafted &&
    !working &&
    view.startedAt !== null &&
    lastTurnEndedAt !== null &&
    Date.parse(lastTurnEndedAt) >= Date.parse(view.startedAt)
  );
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
