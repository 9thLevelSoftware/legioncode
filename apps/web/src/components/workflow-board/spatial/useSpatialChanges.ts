import type { EnvironmentId, ProjectId, WorkflowCardId } from "@legioncode/contracts";

import { useEnvironmentQuery } from "../../../state/query";
import { workflowBoard } from "../../../state/workflowBoard";

export function useSpatialChanges(input: {
  readonly environmentId: EnvironmentId;
  readonly projectId: ProjectId;
  readonly cardId: WorkflowCardId | null;
  readonly enabled: boolean;
}): {
  readonly paths: readonly string[];
  readonly error: string | null;
  readonly truncated: boolean;
  readonly baseRef: string | null;
  readonly worktreePath: string | null;
  readonly refresh: () => void;
} {
  const query = useEnvironmentQuery(
    input.enabled && input.cardId !== null
      ? workflowBoard.cardDiff({
          environmentId: input.environmentId,
          input: { cardId: input.cardId, includePatches: false },
        })
      : null,
  );
  return {
    paths:
      query.data?.files.flatMap((file) =>
        file.previousPath ? [file.path, file.previousPath] : [file.path],
      ) ?? [],
    baseRef: query.data?.baseRef ?? null,
    worktreePath: query.data?.worktreePath ?? null,
    refresh: query.refresh,
    error: query.error,
    truncated: query.data?.truncated ?? false,
  };
}
