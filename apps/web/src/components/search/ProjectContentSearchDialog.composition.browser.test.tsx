import { EnvironmentId, ThreadId } from "@legioncode/contracts";
import { expect, it, vi } from "vite-plus/test";
import { page, userEvent } from "vite-plus/test/browser";

import { act, render } from "../../../test/render";
import { useRightPanelStore } from "../../rightPanelStore";
import { ProjectContentSearchDialog } from "./ProjectContentSearchDialog";

const threadRef = {
  environmentId: EnvironmentId.make("local"),
  threadId: ThreadId.make("thread"),
};

const { search } = vi.hoisted(() => ({
  search: {
    canReadFiles: true,
    isCheckingAccess: false,
    hasQuery: true,
    isPending: false,
    error: null as string | null,
    invalidRegex: false,
    truncated: false,
    matches: [
      { path: "a.ts", lineNumber: 1, lineContent: "計画", matchRanges: [] },
      { path: "b.ts", lineNumber: 2, lineContent: "計画", matchRanges: [] },
      { path: "c.ts", lineNumber: 3, lineContent: "計画", matchRanges: [] },
    ],
  },
}));

vi.mock("~/hooks/useActiveProjectTarget", () => ({
  useActiveProjectTarget: () => ({
    environmentId: threadRef.environmentId,
    cwd: "/workspace",
    projectName: "workspace",
    threadRef,
  }),
}));
vi.mock("~/hooks/useTheme", () => ({
  useRenderedAppearance: () => "light",
  useTheme: () => ({ theme: "legion-chat", resolvedTheme: "light", appearanceMode: "light" }),
}));
vi.mock("~/state/session", async (original) => ({
  ...(await original<typeof import("~/state/session")>()),
  readEnvironmentScope: () => true,
}));
vi.mock("~/state/queries", async (original) => ({
  ...(await original<typeof import("~/state/queries")>()),
  useProjectContentSearch: () => search,
}));

it("ignores composing keys in the search", async () => {
  using openFile = vi.spyOn(useRightPanelStore.getState(), "openFile").mockImplementation(() => {});
  const onOpenChange = vi.fn();
  await using _screen = await render(<ProjectContentSearchDialog onOpenChange={onOpenChange} />);
  const input = page.getByRole("combobox");
  await input.fill("計画");

  for (const composition of [
    { key: "ArrowDown", isComposing: true, keyCode: 40 },
    { key: "ArrowDown", isComposing: false, keyCode: 229 },
    { key: "Enter", isComposing: true, keyCode: 13 },
    { key: "Enter", isComposing: false, keyCode: 229 },
  ]) {
    const event = new KeyboardEvent("keydown", { ...composition, bubbles: true, cancelable: true });
    await act(() => input.element().dispatchEvent(event));
  }
  expect(onOpenChange).not.toHaveBeenCalled();
  expect(openFile).not.toHaveBeenCalled();

  await userEvent.keyboard("{Enter}");
  expect(onOpenChange).toHaveBeenCalledExactlyOnceWith(false);
  expect(openFile).toHaveBeenCalledExactlyOnceWith(threadRef, "a.ts", 1);
});

it("distinguishes incomplete coverage from complete zero matches and keeps partial matches usable", async () => {
  const original = { ...search };
  using _restore = { [Symbol.dispose]: () => Object.assign(search, original) };
  search.matches = [];
  search.truncated = true;
  const onOpenChange = vi.fn();
  await using screen = await render(<ProjectContentSearchDialog onOpenChange={onOpenChange} />);
  using openFile = vi.spyOn(useRightPanelStore.getState(), "openFile").mockImplementation(() => {});
  await page.getByRole("combobox").fill("needle");
  await expect
    .element(page.getByText("No matches in searched files. Search is incomplete.", { exact: true }))
    .toBeVisible();
  await expect
    .element(page.getByText("No results found.", { exact: true }))
    .not.toBeInTheDocument();
  search.truncated = false;
  await screen.rerender(<ProjectContentSearchDialog onOpenChange={onOpenChange} />);
  await expect.element(page.getByText("No results found.", { exact: true })).toBeVisible();
  search.error = "Project directory is unavailable.";
  search.truncated = true;
  await screen.rerender(<ProjectContentSearchDialog onOpenChange={onOpenChange} />);
  await expect
    .element(page.getByText("Project directory is unavailable.", { exact: true }))
    .toBeVisible();
  await expect
    .element(page.getByText("No results found.", { exact: true }))
    .not.toBeInTheDocument();
  search.error = null;
  search.matches = original.matches.slice(0, 1);
  await screen.rerender(<ProjectContentSearchDialog onOpenChange={onOpenChange} />);
  await expect
    .element(page.getByText("1 results in 1 files · search incomplete", { exact: true }))
    .toBeVisible();
  await userEvent.keyboard("{Enter}");
  expect(openFile).toHaveBeenCalledExactlyOnceWith(threadRef, "a.ts", 1);
  expect(onOpenChange).toHaveBeenCalledExactlyOnceWith(false);
});
