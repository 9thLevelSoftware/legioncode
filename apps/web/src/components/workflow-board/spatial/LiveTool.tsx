import { useAtomValue } from "@effect/atom-react";
import { scopeProjectRef, scopeThreadRef } from "@legioncode/client-runtime/environment";
import {
  AuthFilesystemWriteScope,
  AuthTerminalReadScope,
  type EnvironmentId,
  type ProjectId,
  type ThreadId,
  type WorkflowCardId,
} from "@legioncode/contracts";
import { T, useGT } from "gt-react";
import { lazy, Suspense, useEffect, useRef, useState } from "react";

import { useComposerDraftStore } from "../../../composerDraftStore";
import { useProject, useQuietThreadShell } from "../../../state/entities";
import { useEnvironmentQuery } from "../../../state/query";
import { primaryServerKeybindingsAtom, serverEnvironment } from "../../../state/server";
import { useEnvironmentScope } from "../../../state/session";
import { useKnownTerminalSessions } from "../../../state/terminalSessions";
import { workflowBoard } from "../../../state/workflowBoard";
import { useStableCallback } from "../../../hooks/useStableCallback";
import type { RightPanelSurface } from "../../../rightPanelStore";
import { useThreadTerminalActions } from "../../terminal/useThreadTerminalActions";
import { Button } from "../../ui/button";
import { setProjectFileQueryData, useProjectFileQuery } from "../../files/projectFilesQueryState";
import { changeFileSaveSession, useFileSaveSession } from "../../files/fileSaveSessions";
import { spatialSourceRange, spatialTerminalIds } from "./liveTool.logic";

const WorkflowThreadPane = lazy(() => import("../../workflows/WorkflowThreadPane"));
const FilePreviewPanel = lazy(() => import("../../files/FilePreviewPanel"));
const PersistentThreadTerminalPanel = lazy(() =>
  import("../../PersistentThreadTerminals").then((module) => ({
    default: module.PersistentThreadTerminalPanel,
  })),
);
const PreviewView = lazy(() =>
  import("../../preview/PreviewView").then((module) => ({ default: module.PreviewView })),
);
const WorkflowBoardCardDiffViewer = lazy(() =>
  import("../WorkflowBoardCardDiffViewer").then((module) => ({
    default: module.WorkflowBoardCardDiffViewer,
  })),
);

export interface SpatialLiveToolDescriptor {
  readonly kind: "agent" | "terminal" | "diff" | "source" | "preview";
  readonly threadId?: ThreadId | undefined;
  readonly cardId?: WorkflowCardId | undefined;
  readonly terminalId?: string | undefined;
  readonly source?: { readonly path: string; readonly line?: number; readonly cwd?: string };
  readonly command?: string;
}

export interface SpatialLiveToolProps extends SpatialLiveToolDescriptor {
  readonly environmentId: EnvironmentId;
  readonly projectId: ProjectId;
  readonly visible?: boolean;
  readonly onOpenTool?: (tool: SpatialLiveToolDescriptor) => void;
}

function MissingThread() {
  return (
    <p className="p-4 text-sm text-muted-foreground">
      <T>Select a feature with a linked agent to open this tool.</T>
    </p>
  );
}

function TerminalTool(props: SpatialLiveToolProps & { readonly threadId: ThreadId }) {
  const threadRef = scopeThreadRef(props.environmentId, props.threadId);
  const canRead = useEnvironmentScope(props.environmentId, AuthTerminalReadScope);
  const keybindings = useAtomValue(primaryServerKeybindingsAtom);
  const actions = useThreadTerminalActions(threadRef);
  const sessions = useKnownTerminalSessions({
    environmentId: props.environmentId,
    threadId: props.threadId,
  });
  const [ownedIds, setOwnedIds] = useState<string[]>([]);
  const [closedIds, setClosedIds] = useState<string[]>([]);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [vertical, setVertical] = useState(false);
  const [commandSent, setCommandSent] = useState<string | null>(null);
  const ids = spatialTerminalIds(
    (sessions ?? []).map((session) => session.target.terminalId),
    props.terminalId === undefined ? ownedIds : [...ownedIds, props.terminalId],
    closedIds,
  );
  const activeId = selectedId !== null && ids.includes(selectedId) ? selectedId : ids[0];
  const launch = (splitVertical = false, command?: string) => {
    const launched = actions.launchTerminal({
      place: (terminalId) => {
        setOwnedIds((current) => [...new Set([...ids, ...current, terminalId])]);
        setClosedIds((current) => current.filter((id) => id !== terminalId));
        setSelectedId(terminalId);
        setVertical(splitVertical);
      },
    });
    if (launched && command !== undefined) {
      void launched.result.then((result) => {
        if (result._tag === "Success") {
          void actions.writeToTerminal(launched.terminalId, `${command}\n`);
          setCommandSent(command);
        }
      });
    }
  };
  if (!canRead)
    return (
      <p className="p-4 text-sm text-muted-foreground">
        <T>This connection cannot read terminals.</T>
      </p>
    );
  const surface: Extract<RightPanelSurface, { kind: "terminal" }> | null =
    activeId === undefined
      ? null
      : {
          id: `terminal:spatial-${props.threadId}`,
          kind: "terminal",
          resourceId: activeId,
          terminalIds: ids,
          activeTerminalId: activeId,
          splitDirection: vertical ? "vertical" : "horizontal",
        };
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      {props.command !== undefined && commandSent !== props.command ? (
        <div className="flex items-center gap-2 border-b p-2">
          <code className="min-w-0 flex-1 truncate text-xs">{props.command}</code>
          <Button
            size="xs"
            variant="outline"
            disabled={!actions.canWrite()}
            onClick={() => launch(false, props.command)}
          >
            <T>Run command</T>
          </Button>
        </div>
      ) : null}
      {surface === null ? (
        <div className="flex flex-1 items-center justify-center">
          <Button disabled={!actions.canWrite()} onClick={() => launch()}>
            <T>New terminal</T>
          </Button>
        </div>
      ) : (
        <PersistentThreadTerminalPanel
          visible={props.visible ?? true}
          threadRef={threadRef}
          surface={surface}
          launchContext={null}
          keybindings={keybindings}
          onAddTerminalContext={(selection) => {
            const store = useComposerDraftStore.getState();
            const previous = store.getComposerDraft(threadRef)?.prompt ?? "";
            store.setPrompt(threadRef, `${previous}${previous ? "\n\n" : ""}${selection.text}`);
            props.onOpenTool?.({ kind: "agent", threadId: props.threadId });
          }}
          onSplitTerminal={() => launch()}
          onSplitTerminalVertical={() => launch(true)}
          onNewTerminal={() => launch()}
          onActiveTerminalChange={setSelectedId}
          onCloseTerminal={(terminalId) => {
            actions.closeTerminalSession(terminalId);
            setClosedIds((current) => [...current, terminalId]);
            setOwnedIds((current) => current.filter((id) => id !== terminalId));
          }}
        />
      )}
    </div>
  );
}

function DiffTool(props: SpatialLiveToolProps & { readonly cardId: WorkflowCardId }) {
  const query = useEnvironmentQuery(
    workflowBoard.cardDiff({
      environmentId: props.environmentId,
      input: { cardId: props.cardId, includePatches: true },
    }),
  );
  return (
    <div className="min-h-0 flex-1 overflow-auto p-2">
      <WorkflowBoardCardDiffViewer
        diff={query.data}
        loading={query.isPending}
        error={query.error}
        onRefresh={query.refresh}
      />
    </div>
  );
}

function ProjectSourceEditor(
  props: SpatialLiveToolProps & { readonly cwd: string; readonly path: string },
) {
  const gt = useGT();
  const file = useProjectFileQuery(props.environmentId, props.cwd, props.path);
  const canWrite = useEnvironmentScope(props.environmentId, AuthFilesystemWriteScope);
  const [pending, setPending] = useState(false);
  const editor = useRef<HTMLTextAreaElement>(null);
  const loaded = file.data !== null;
  // oxlint-disable-next-line legioncode/no-unreasoned-state-sync -- reveals the selected architecture source line in the text editor after the file loads
  useEffect(() => {
    const element = editor.current;
    if (element === null || !loaded) return;
    const range = spatialSourceRange(element.value, props.source?.line);
    element.setSelectionRange(range.start, range.end);
    element.scrollTop =
      Math.max(0, (props.source?.line ?? 1) - 3) * parseFloat(getComputedStyle(element).lineHeight);
  }, [loaded, props.source?.line]);
  const onPendingChange = useStableCallback((_path: string, value: boolean) => setPending(value));
  const target = { environmentId: props.environmentId, cwd: props.cwd, relativePath: props.path };
  useFileSaveSession(target, onPendingChange);
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex items-center gap-2 border-b px-3 py-2 text-xs">
        <span className="min-w-0 flex-1 truncate font-mono">{props.path}</span>
        {pending ? (
          <span role="status">
            <T>Saving…</T>
          </span>
        ) : null}
        <Button size="xs" variant="ghost" onClick={file.refresh}>
          <T>Refresh</T>
        </Button>
      </div>
      {file.error !== null ? (
        <p role="alert" className="p-3 text-sm text-destructive">
          {file.error}
        </p>
      ) : null}
      {file.data !== null ? (
        <textarea
          ref={editor}
          className="min-h-0 flex-1 resize-none bg-background p-3 font-mono text-sm leading-relaxed text-foreground outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring"
          aria-label={gt("Source file")}
          value={file.data.contents}
          readOnly={!canWrite || file.data.truncated}
          spellCheck={false}
          onChange={(event) => {
            if (!canWrite || file.data?.truncated) return;
            setProjectFileQueryData(props.environmentId, props.cwd, props.path, event.target.value);
            changeFileSaveSession(target, event.target.value);
          }}
        />
      ) : file.isPending ? (
        <p className="p-3 text-sm" role="status">
          <T>Loading file…</T>
        </p>
      ) : null}
      {file.data?.truncated ? (
        <p className="p-2 text-xs text-muted-foreground">
          <T>This file is too large to edit here.</T>
        </p>
      ) : null}
    </div>
  );
}

function SourceTool(
  props: SpatialLiveToolProps & {
    readonly source: NonNullable<SpatialLiveToolDescriptor["source"]>;
  },
) {
  const threadRef =
    props.threadId === undefined ? null : scopeThreadRef(props.environmentId, props.threadId);
  const shell = useQuietThreadShell(threadRef);
  const project = useProject(scopeProjectRef(props.environmentId, props.projectId));
  const keybindings = useAtomValue(primaryServerKeybindingsAtom);
  const availableEditors =
    useAtomValue(serverEnvironment.configValueAtom(props.environmentId))?.availableEditors ?? [];
  const [pendingPath, setPendingPath] = useState<string | null>(null);
  const cwd = props.source.cwd ?? shell?.worktreePath ?? project?.workspaceRoot;
  if (cwd === undefined)
    return (
      <p className="p-4 text-sm">
        <T>The project workspace is unavailable.</T>
      </p>
    );
  const openPath = (path: string) =>
    props.onOpenTool?.({
      kind: "source",
      source: { ...props.source, path, cwd },
      ...(props.threadId === undefined ? {} : { threadId: props.threadId }),
    });
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      {threadRef !== null && props.onOpenTool !== undefined ? (
        <div className="flex justify-end border-b p-2">
          <Button
            size="xs"
            variant="outline"
            onClick={() => {
              const store = useComposerDraftStore.getState();
              const previous = store.getComposerDraft(threadRef)?.prompt ?? "";
              const request = `Explain ${props.source.path}${props.source.line === undefined ? "" : ` at line ${props.source.line}`} in ${cwd}. Describe its responsibilities and dependencies using the current source.`;
              store.setPrompt(threadRef, `${previous}${previous ? "\n\n" : ""}${request}`);
              props.onOpenTool?.({ kind: "agent", threadId: props.threadId, cardId: props.cardId });
            }}
          >
            <T>Ask agent to explain</T>
          </Button>
        </div>
      ) : null}
      {threadRef !== null ? (
        <FilePreviewPanel
          environmentId={props.environmentId}
          cwd={cwd}
          projectName={project?.title ?? ""}
          projectId={props.projectId}
          relativePath={props.source.path}
          threadRef={threadRef}
          composerDraftTarget={threadRef}
          keybindings={keybindings}
          availableEditors={availableEditors}
          openInShortcutEnabled={false}
          revealLine={props.source.line ?? null}
          revealRequestId={props.source.line ?? 0}
          onOpenFile={openPath}
          onNavigateFolder={(path) => openPath(path)}
          folderTrail={undefined}
          onPendingChange={(path, pending) => setPendingPath(pending ? path : null)}
          selectedFilePending={pendingPath === props.source.path}
          workspaceMutationId={shell?.updatedAt ?? null}
        />
      ) : (
        <ProjectSourceEditor {...props} cwd={cwd} path={props.source.path} />
      )}
    </div>
  );
}

function AgentTool(props: SpatialLiveToolProps & { readonly threadId: ThreadId }) {
  const threadRef = scopeThreadRef(props.environmentId, props.threadId);
  const actions = useThreadTerminalActions(threadRef);
  return (
    <WorkflowThreadPane
      threadRef={threadRef}
      onOpenToolDiff={
        props.onOpenTool === undefined
          ? undefined
          : () =>
              props.onOpenTool?.({ kind: "diff", cardId: props.cardId, threadId: props.threadId })
      }
      onRunShellCommand={
        props.onOpenTool === undefined
          ? undefined
          : (command) => {
              const launched = actions.launchTerminal({
                place: (terminalId) =>
                  props.onOpenTool?.({
                    kind: "terminal",
                    threadId: props.threadId,
                    cardId: props.cardId,
                    terminalId,
                  }),
              });
              if (launched !== null)
                void launched.result.then((result) => {
                  if (result._tag === "Success")
                    void actions.writeToTerminal(launched.terminalId, `${command}\n`);
                });
            }
      }
    />
  );
}

export function SpatialLiveTool(props: SpatialLiveToolProps) {
  const threadRef =
    props.threadId === undefined ? null : scopeThreadRef(props.environmentId, props.threadId);
  const body =
    props.kind === "source" ? (
      props.source === undefined ? (
        <p className="p-4 text-sm">
          <T>Select a source file from the architecture map.</T>
        </p>
      ) : (
        <SourceTool {...props} source={props.source} />
      )
    ) : props.kind === "diff" ? (
      props.cardId === undefined ? (
        <p className="p-4 text-sm">
          <T>Select a feature to inspect its worktree diff.</T>
        </p>
      ) : (
        <DiffTool {...props} cardId={props.cardId} />
      )
    ) : threadRef === null || props.threadId === undefined ? (
      <MissingThread />
    ) : props.kind === "terminal" ? (
      <TerminalTool {...props} threadId={props.threadId} />
    ) : props.kind === "preview" ? (
      <PreviewView threadRef={threadRef} visible={props.visible ?? true} />
    ) : (
      <AgentTool {...props} threadId={props.threadId} />
    );
  return (
    <Suspense
      fallback={
        <p role="status" className="p-3 text-sm">
          <T>Loading tool…</T>
        </p>
      }
    >
      <div
        data-spatial-live-tool
        data-side-chat-pane
        className="nodrag nowheel nopan flex min-h-0 flex-1 flex-col overflow-hidden"
        onKeyDown={(event) => event.stopPropagation()}
      >
        {body}
      </div>
    </Suspense>
  );
}
