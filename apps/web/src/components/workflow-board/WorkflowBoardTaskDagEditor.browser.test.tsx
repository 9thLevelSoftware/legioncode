import {
  WorkflowBoardNonGitArtifactKey,
  type WorkflowBoardTaskContract,
} from "@legioncode/contracts";
import { useState } from "react";
import { expect, it, vi } from "vite-plus/test";
import "~/index.css";

import { render } from "../../../test/render";
import { WorkflowBoardTaskDagEditor } from "./WorkflowBoardTaskDagEditor";

it("edits and clears hierarchy independently of scheduling and preserves saved parents on older hosts", async () => {
  const changed = vi.fn();
  const tasks: WorkflowBoardTaskContract[] = ["parent", "child", "unrelated"].map((taskId) => ({
    id: taskId,
    taskId,
    title: taskId,
    blockedBy: [],
    blocks: [],
    filesAllowed: [WorkflowBoardNonGitArtifactKey.make(`${taskId}.txt`)],
    filesForbidden: [],
    verificationCommands: [],
    testingMethod: "existing-checks",
    ...(taskId === "child" ? { parentId: "parent" } : {}),
  }));
  function Harness({ available }: { readonly available: boolean }) {
    const [value, setValue] = useState<readonly WorkflowBoardTaskContract[]>(tasks);
    return (
      <WorkflowBoardTaskDagEditor
        tasks={value}
        disabled={false}
        taskHierarchyAvailable={available}
        onChange={(next) => {
          changed(next);
          setValue(next);
        }}
      />
    );
  }
  await using screen = await render(<Harness available={true} />);
  const parent = screen.getByRole("textbox", { name: "Task 2 parent task" });
  await expect.element(parent).toHaveValue("parent");
  await parent.fill("unrelated");
  expect(changed).toHaveBeenLastCalledWith([
    tasks[0],
    { ...tasks[1], parentId: "unrelated" },
    tasks[2],
  ]);
  await screen.rerender(<Harness available={false} />);
  await expect
    .element(screen.getByRole("textbox", { name: "Task 2 parent task" }))
    .toHaveValue("unrelated");
  await expect.element(screen.getByRole("textbox", { name: "Task 2 parent task" })).toBeDisabled();
  await expect
    .element(screen.getByRole("textbox", { name: "Task 1 parent task" }))
    .not.toBeInTheDocument();
  await screen.rerender(<Harness available={true} />);
  await screen.getByRole("textbox", { name: "Task 2 parent task" }).fill("");
  expect(changed).toHaveBeenLastCalledWith([tasks[0], { ...tasks[1], parentId: null }, tasks[2]]);
});
