export interface WorkflowBoardReplyUsage {
  readonly observedTokens: number | null;
  readonly complete: boolean;
}

export function reportedTokenCount(value: number | undefined): number | null {
  return value !== undefined && Number.isSafeInteger(value) && value >= 0 ? value : null;
}

export function summarizeWorkflowBoardUsage(replies: readonly WorkflowBoardReplyUsage[]) {
  const observed = replies.filter((reply) => reply.observedTokens !== null);
  const completed = observed.filter((reply) => reply.complete);
  return {
    status:
      observed.length === 0
        ? "unknown"
        : completed.length === replies.length
          ? "complete"
          : "partial",
    totalReplies: replies.length,
    repliesWithCompleteUsage: completed.length,
    observedTokens:
      observed.length === 0
        ? null
        : observed.reduce((sum, reply) => sum + (reply.observedTokens ?? 0), 0),
  } as const;
}
