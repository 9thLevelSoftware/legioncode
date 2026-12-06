import { EnvironmentId, ProjectId, ThreadId } from "@legioncode/contracts";
import { expect, it, vi } from "vite-plus/test";

const fixture = vi.hoisted(() => ({
  getProjects: vi.fn(),
  getActiveThreads: vi.fn(),
}));

vi.mock("~/state/entities", () => ({ useProjects: fixture.getProjects }));
vi.mock("./useHandleNewThread", () => ({ useHandleNewThread: fixture.getActiveThreads }));

import { useActiveProjectTarget } from "./useActiveProjectTarget";

it("keeps the same workspace path and project ID scoped to the active environment", () => {
  const local = EnvironmentId.make("local-environment");
  const remote = EnvironmentId.make("remote-environment");
  const id = ProjectId.make("shared-project-id");
  const workspaceRoot = "/workspace/mirror";
  const threadId = ThreadId.make("same-thread-id");
  const localProject = { environmentId: local, id, workspaceRoot, title: "Local mirror" };
  const remoteProject = { environmentId: remote, id, workspaceRoot, title: "Remote mirror" };
  fixture.getProjects.mockReturnValue([localProject, remoteProject]);
  fixture.getActiveThreads.mockReturnValue({
    activeThread: { environmentId: remote, projectId: id, id: threadId },
  });
  expect(useActiveProjectTarget()).toEqual({
    environmentId: remote,
    cwd: workspaceRoot,
    projectName: "Remote mirror",
    threadRef: { environmentId: remote, threadId },
  });

  fixture.getProjects.mockReturnValue([localProject]);
  expect(useActiveProjectTarget()).toBeNull();

  fixture.getActiveThreads.mockReturnValue({
    activeDraftThread: { environmentId: local, projectId: id, threadId },
  });
  expect(useActiveProjectTarget()).toEqual({
    environmentId: local,
    cwd: workspaceRoot,
    projectName: "Local mirror",
    threadRef: { environmentId: local, threadId },
  });
});
