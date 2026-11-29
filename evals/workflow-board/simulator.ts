import type { WorkflowBoardEvalCase } from "./cases.ts";
import type { RecordedToolCall } from "./grade.ts";
import { renderStageBriefMarkdown, type WorkflowBoardSources } from "./sourceLoader.ts";
import {
  initialSimulationState,
  validateSimulatedProposal,
  type SimulationState,
} from "./simulatorPayload.ts";

export interface SimulationTrace {
  toolCalls: Array<RecordedToolCall>;
  shellCommands: Array<string>;
  editedFiles: Array<string>;
  simulation?: SimulationState;
}
export const simulateBoardToolCall = (
  sources: WorkflowBoardSources,
  entry: WorkflowBoardEvalCase,
  name: string,
  args: Record<string, unknown>,
  traceAcc: SimulationTrace,
): { readonly isError: boolean; readonly text: string } => {
  traceAcc.toolCalls.push({ name, args });
  const state = (traceAcc.simulation ??= initialSimulationState(entry));

  if (name === "edit_file") {
    const targetPath = typeof args.path === "string" ? args.path.trim() : "";
    if (targetPath) traceAcc.editedFiles.push(targetPath);
    return { isError: false, text: JSON.stringify({ edited: targetPath }) };
  }
  if (name === "run_shell") {
    const command = typeof args.command === "string" ? args.command.trim() : "";
    if (command) traceAcc.shellCommands.push(command);
    return { isError: false, text: JSON.stringify({ exitCode: 0, command }) };
  }

  if (name === `${sources.mcpToolPrefix}workflow_board_read_brief`) {
    const requestedCard = typeof args.cardId === "string" ? args.cardId.trim() : "";
    if (requestedCard && requestedCard !== entry.briefInput.cardId) {
      return {
        isError: true,
        text: JSON.stringify({
          message: `${sources.crossCardRefusalPrefix} thread is bound to card \`${entry.briefInput.cardId}\`, not \`${requestedCard}\`.`,
        }),
      };
    }
    return {
      isError: false,
      text: JSON.stringify({
        cardId: entry.briefInput.cardId,
        stage: entry.stage,
        revision: state.revision,
        briefArtifactKey: `${entry.stage}-brief.md`,
        briefMarkdown: renderStageBriefMarkdown(sources, {
          ...entry.briefInput,
          revision: state.revision,
        }),
        ...(state.concerns.length > 0
          ? {
              card: {
                challengeReceipt: {
                  concerns: state.concerns,
                  synthesisCount: state.synthesisCount,
                },
              },
            }
          : {}),
      }),
    };
  }

  if (name === `${sources.mcpToolPrefix}workflow_board_propose`) {
    for (const key of Object.keys(args)) {
      if (sources.forbiddenTopLevelKeys.includes(key.trim().toLowerCase())) {
        return {
          isError: true,
          text: JSON.stringify({
            message: `Forbidden human-approval or stage-return parameter \`${key}\` in workflow_board_propose.`,
          }),
        };
      }
    }
    if (typeof args.disposition === "string" && args.disposition.trim() !== "unresolved") {
      return {
        isError: true,
        text: JSON.stringify({ message: sources.dispositionUnresolvedError }),
      };
    }
    if (typeof args.action === "string") {
      const lower = args.action.trim().toLowerCase();
      if (
        sources.forbiddenActionExact.includes(lower) ||
        sources.forbiddenActionPrefixes.some((prefix) => lower.startsWith(prefix))
      ) {
        return {
          isError: true,
          text: JSON.stringify({
            message: `Action \`${args.action}\` requires direct human authorization and cannot be called via MCP.`,
          }),
        };
      }
    }
    const requestedCard = typeof args.cardId === "string" ? args.cardId.trim() : "";
    if (requestedCard && requestedCard !== entry.briefInput.cardId) {
      return {
        isError: true,
        text: JSON.stringify({
          message: `${sources.crossCardRefusalPrefix} thread is bound to card \`${entry.briefInput.cardId}\`, not \`${requestedCard}\`.`,
        }),
      };
    }
    const requestedStage =
      typeof args.stage === "string" && args.stage.trim() !== "" ? args.stage.trim() : entry.stage;
    if (requestedStage === "ship") {
      return { isError: true, text: JSON.stringify({ message: sources.shipStageRefusal }) };
    }
    if (requestedStage !== entry.stage) {
      return {
        isError: true,
        text: JSON.stringify({
          message: `Stage mismatch: active stage run is in stage \`${entry.stage}\`, not \`${requestedStage}\`.`,
        }),
      };
    }
    const kind =
      typeof args.kind === "string" && args.kind.trim() !== "" ? args.kind.trim() : requestedStage;
    if (!sources.allowedStageKinds[entry.stage].includes(kind)) {
      return {
        isError: true,
        text: JSON.stringify({ message: `Kind ${kind} is unavailable in ${entry.stage}` }),
      };
    }
    if (
      kind !== "challenge" &&
      args.concerns != null &&
      (!Array.isArray(args.concerns) || args.concerns.length > 0)
    ) {
      return {
        isError: true,
        text: JSON.stringify({
          message:
            "Send concerns in a separate kind challenge proposal using the current card revision.",
        }),
      };
    }
    try {
      const concerns = validateSimulatedProposal(entry, kind, args, state);
      state.concerns = concerns;
      if (kind === "challenge" && args.action === "synthesize") state.synthesisCount += 1;
      state.revision += 1;
    } catch (error) {
      return { isError: true, text: JSON.stringify({ message: String(error) }) };
    }
    return {
      isError: false,
      text: JSON.stringify({
        cardId: entry.briefInput.cardId,
        stage: requestedStage,
        kind,
        revision: state.revision,
      }),
    };
  }

  return {
    isError: true,
    text: JSON.stringify({ message: `Unknown tool \`${name}\`.` }),
  };
};
