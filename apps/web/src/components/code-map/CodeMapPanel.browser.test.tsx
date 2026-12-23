import type { ArchitectureNode, EnvironmentId, ProjectId, ThreadId } from "@legioncode/contracts";
import { describe, expect, it, vi } from "vite-plus/test";
import { page, userEvent } from "vite-plus/test/browser";

import "../../index.css";

import { fakeTimers, render } from "../../../test/render";
import { ComposerHandleContext } from "../../composerHandleContext";
import type { ChatComposerHandle } from "../chat/ChatComposer";
import { CODE_MAP_ROOT_ID, layoutCodeMap } from "./codeMap.logic";
import CodeMapPanel from "./CodeMapPanel";

vi.mock(import("./useCodeMap"), () => ({
  useCodeMap: () => ({
    cells: layoutCodeMap(
      node(CODE_MAP_ROOT_ID, "project"),
      new Map([[CODE_MAP_ROOT_ID, [node("file:main.ts", "file"), node("file:other.ts", "file")]]]),
      new Set([CODE_MAP_ROOT_ID]),
    ),
    loading: new Set<string>(),
    fileCounts: new Map<string, number>(),
    error: null,
    selected: null,
    imports: [],
    importsLimited: false,
    refresh: async () => {},
    refreshFailed: false,
    refreshing: false,
  }),
}));
vi.mock(import("~/state/entities"), async (original) => ({
  ...(await original()),
  useThreadCheckpointSummaries: () => [],
}));

function node(id: string, kind: ArchitectureNode["kind"]): ArchitectureNode {
  const name = id.slice(id.indexOf(":") + 1);
  return {
    id,
    kind,
    path: kind === "file" ? name : null,
    parentId: kind === "file" ? CODE_MAP_ROOT_ID : null,
    name,
    expandable: false,
  } as unknown as ArchitectureNode;
}

describe("CodeMapPanel", () => {
  it("mentions a file on a single click and only opens it on a double-click", async () => {
    await page.viewport(1000, 700);
    const environmentId = "env" as EnvironmentId;
    const insertTextAtEnd = vi.fn((_text: string) => true);
    const onOpenFile = vi.fn();
    const composer = {
      insertTextAtEnd,
      readSnapshot: () => ({ value: "", cursor: 0, expandedCursor: 0, contextIds: [] }),
    } as unknown as ChatComposerHandle;
    const container = document.createElement("div");
    container.style.cssText = "display:flex;width:900px;height:600px";
    await using screen = await render(
      <ComposerHandleContext value={{ current: composer }}>
        <CodeMapPanel
          source={{ environmentId, projectId: "project" as ProjectId }}
          folderKey="folder"
          threadRef={{ environmentId, threadId: "thread" as ThreadId }}
          isServerThread={false}
          projectTitle="Demo"
          branch={null}
          header={(children) => children}
          onOpenFile={onOpenFile}
        />
      </ComposerHandleContext>,
      { container },
    );
    const cell = (name: string) => screen.getByRole("button", { name, exact: true });
    await expect.element(cell("main.ts")).toBeVisible();
    using _timers = fakeTimers();

    await userEvent.dblClick(cell("main.ts"));
    vi.advanceTimersByTime(500);
    expect(onOpenFile).toHaveBeenCalledExactlyOnceWith("main.ts", undefined);
    expect(insertTextAtEnd).not.toHaveBeenCalled();

    await userEvent.click(cell("other.ts"));
    vi.advanceTimersByTime(500);
    expect(insertTextAtEnd).toHaveBeenCalledOnce();
    expect(insertTextAtEnd.mock.calls[0]?.[0]).toContain("other.ts");
    expect(onOpenFile).toHaveBeenCalledOnce();
  });
});
