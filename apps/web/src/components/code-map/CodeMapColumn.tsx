import type { ScopedThreadRef } from "@legioncode/contracts";
import { useGT } from "gt-react";
import { lazy, Suspense, useLayoutEffect, useRef, type ReactNode } from "react";

import { isElectron } from "~/env";
import { RESIZABLE_WIDTH_PROPERTY, useResizableWidth } from "~/hooks/useResizableWidth";
import { workspaceAreaProps } from "~/lib/workspaceFocus";
import { cn } from "~/lib/utils";
import { COLLAPSED_SIDEBAR_TITLEBAR_INSET_CLASS } from "~/workspaceTitlebar";
import { RightPanelResizeHandle } from "../preview/RightPanelResizeHandle";
import { CodeMapToggle } from "./CodeMapToggle";
import { DOCKED_CHAT_MIN_WIDTH } from "./codeMapLayout";
import { CodeMapLoading } from "./CodeMapLoading";
import type { CodeMapSource } from "./useCodeMap";

const CodeMapPanel = lazy(() => import("./CodeMapPanel"));

const DOCKED_CHAT_DEFAULT_WIDTH = 480;
const DOCKED_CHAT_MAX_WIDTH = 960;

/** The code map as the main view, with its header in line with the chat's. */
export function CodeMapColumn(props: {
  readonly source: CodeMapSource;
  readonly folderKey: string;
  readonly threadRef: ScopedThreadRef;
  readonly isServerThread: boolean;
  readonly projectTitle: string;
  readonly branch: string | null;
  /** Shown in the chat's place, so this header also holds the way back to it. */
  readonly over: boolean;
  /** Covered by a maximized right panel. */
  readonly covered: boolean;
  readonly onOpenFile: (relativePath: string, line?: number) => void;
}) {
  const { covered, over, ...panel } = props;
  const gt = useGT();
  const header = (children: ReactNode) => (
    <div
      className={cn(
        "flex h-[var(--workspace-topbar-height)] min-h-[var(--workspace-topbar-height)] shrink-0 items-center gap-2 pl-(--workspace-gutter-start) pr-3",
        isElectron && "drag-region",
        over && "pr-28",
        COLLAPSED_SIDEBAR_TITLEBAR_INSET_CLASS,
      )}
    >
      {over ? <CodeMapToggle shown /> : null}
      {children}
      {over ? <span className="shrink-0 wco:w-(--workspace-native-controls-inset)" /> : null}
    </div>
  );
  return (
    <div
      {...workspaceAreaProps("code-map", 0.5, gt("Code map"))}
      className={cn(
        "flex min-h-0 flex-col overflow-hidden border-border/60 bg-background outline-none",
        covered ? "w-0 flex-none" : "min-w-70 shrink grow basis-100",
        !covered && !over && "border-r",
      )}
      data-code-map-column
      inert={covered}
    >
      <Suspense
        fallback={
          <>
            {header(null)}
            <CodeMapLoading />
          </>
        }
      >
        <CodeMapPanel {...panel} key={props.folderKey} header={header} />
      </Suspense>
    </div>
  );
}

/** Resizes the chat column it is rendered in. */
export function DockedChatResizeHandle() {
  const gt = useGT();
  const anchor = useRef<HTMLSpanElement>(null);
  const { width, handlers } = useResizableWidth({
    storageKey: "legioncode:code-map-chat-width",
    defaultWidth: DOCKED_CHAT_DEFAULT_WIDTH,
    minWidth: DOCKED_CHAT_MIN_WIDTH,
    maxWidth: DOCKED_CHAT_MAX_WIDTH,
    edge: "left",
  });
  // oxlint-disable-next-line legioncode/no-unreasoned-state-sync -- sizes the parent chat column before paint, so a drag does not rerender the chat view
  useLayoutEffect(() => {
    anchor.current?.parentElement?.style.setProperty(RESIZABLE_WIDTH_PROPERTY, `${width}px`);
  }, [width]);
  return (
    <>
      <span ref={anchor} hidden />
      <RightPanelResizeHandle handlers={handlers} label={gt("Resize chat")} />
    </>
  );
}
