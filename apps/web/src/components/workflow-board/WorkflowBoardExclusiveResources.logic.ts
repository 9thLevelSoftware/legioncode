import {
  WorkflowBoardExclusiveResource,
  WorkflowBoardExclusiveResources,
  type WorkflowBoardTaskContract,
} from "@legioncode/contracts";
import * as Schema from "effect/Schema";

const isResource = Schema.is(WorkflowBoardExclusiveResource);
const isResources = Schema.is(WorkflowBoardExclusiveResources);

export function workflowBoardResourceIssue(
  resources: readonly WorkflowBoardExclusiveResource[],
  tasks: readonly WorkflowBoardTaskContract[],
  index: number,
): "task" | "key" | "duplicate" | null {
  const row = resources[index];
  if (!row || !tasks.some((task) => task.taskId === row.taskId)) return "task";
  if (!isResource(row)) return "key";
  if (
    resources
      .slice(0, index)
      .some(
        (other) => other.taskId === row.taskId && other.kind === row.kind && other.key === row.key,
      )
  )
    return "duplicate";
  return null;
}

export function isWorkflowBoardResourcePlanValid(
  resources: readonly WorkflowBoardExclusiveResource[],
  tasks: readonly WorkflowBoardTaskContract[],
): boolean {
  return (
    isResources(resources) &&
    resources.every((_, index) => workflowBoardResourceIssue(resources, tasks, index) === null)
  );
}
