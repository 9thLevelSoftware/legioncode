import { createWorkflowBoardEnvironmentAtoms } from "@legioncode/client-runtime/state/workflow-board";

import { connectionAtomRuntime } from "../connection/runtime";
import { workbench } from "./workbench";

export const workflowBoard = {
  ...createWorkflowBoardEnvironmentAtoms(connectionAtomRuntime),
  harnessHealth: workbench.harnessHealth,
  contextPack: workbench.contextPack,
};
