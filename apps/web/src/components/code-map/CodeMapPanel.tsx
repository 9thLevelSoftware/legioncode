import {
  Background,
  Controls,
  Handle,
  MarkerType,
  MiniMap,
  Position,
  ReactFlow,
  useViewportStore,
  type BuiltInEdge,
  type Node,
  type NodeProps,
  type ReactFlowInstance,
} from "@xyflow/react";
import "@xyflow/react/dist/style.css";
import type { ScopedThreadRef } from "@legioncode/contracts";
import { scopedThreadKey } from "@legioncode/client-runtime/environment";
import { serializeComposerFileLink } from "@legioncode/shared/composerTrigger";
import { T, useGT } from "gt-react";
import { ExternalLinkIcon, FolderIcon, MinusIcon, PlusIcon } from "lucide-react";
import { useEffect, useEffectEvent, useRef, type CSSProperties, type ReactNode } from "react";

import { useComposerHandleContext } from "~/composerHandleContext";
import { useTheme } from "~/hooks/useTheme";
import { observeResize } from "~/lib/observeResize";
import { cn } from "~/lib/utils";
import { useThreadCheckpointSummaries } from "~/state/entities";
import { PierreEntryIcon } from "../chat/PierreEntryIcon";
import { FileSurfaceAction, FileSurfaceNotice } from "../files/fileSurfaceChrome";
import { RefreshIcon } from "../ui/refresh-icon";
import { Spinner } from "../ui/spinner";
import { toastManager } from "../ui/toast";
import { Tooltip, TooltipPopup, TooltipTrigger } from "../ui/tooltip";
import {
  CELL_WIDTH,
  CODE_MAP_PAGE,
  CODE_MAP_ROOT_ID,
  codeMapChanges,
  codeMapKeyMove,
  pathToRoot,
  type CodeMapCell,
  type CodeMapChange,
} from "./codeMap.logic";
import { CodeMapLoading } from "./CodeMapLoading";
import { INITIAL_CODE_MAP_VIEW, useCodeMapViewStore } from "./codeMapViewStore";
import { useCodeMap, type CodeMapSource } from "./useCodeMap";

type CellNode = Node<
  {
    readonly cell: CodeMapCell;
    readonly change: CodeMapChange | undefined;
    readonly name: string;
    /** Second line of the root cell. */
    readonly detail: string | undefined;
    readonly fileCount: string | undefined;
    readonly loading: boolean;
    readonly onToggle: () => void;
    /** `clicks` is the click count, 0 from the keyboard. */
    readonly onSelect: (clicks: number) => void;
    readonly onOpen: (() => void) | undefined;
    readonly onKey: (key: string) => boolean;
    readonly onReveal: () => void;
    readonly register: (element: HTMLButtonElement | null) => void;
  },
  "cell" | "more"
>;

/** The longest pause between two clicks that systems count as a double-click by default. */
const DOUBLE_CLICK_MS = 500;
const TREE_IN = "tree-in";
const TREE_OUT = "tree-out";
const IMPORT_IN = "import-in";
const IMPORT_OUT = "import-out";
const PATH_COLOR = "var(--success)";
const GRID_COLOR = "color-mix(in srgb, var(--muted-foreground) 30%, transparent)";
// Opaque, so connectors that share a trunk line do not add up to a brighter one.
const TREE_COLOR = "color-mix(in srgb, var(--muted-foreground) 50%, var(--background))";

const handles = [
  { id: TREE_IN, type: "target", position: Position.Left, x: 0 },
  { id: TREE_OUT, type: "source", position: Position.Right, x: CELL_WIDTH },
  { id: IMPORT_IN, type: "target", position: Position.Right, x: CELL_WIDTH },
  { id: IMPORT_OUT, type: "source", position: Position.Right, x: CELL_WIDTH },
] as const;
// Given up front so an edge draws while the cell at its other end is off screen and unmounted.
const handlesAt = (height: number): NonNullable<CellNode["handles"]> =>
  handles.map((handle) => ({ ...handle, y: height / 2, width: 1, height: 1 }));

function ChangeBadge(props: { readonly change: CodeMapChange; readonly label: string }) {
  const { change, label } = props;
  return (
    <span
      role="img"
      aria-label={label}
      className={cn(
        "flex shrink-0 items-center justify-center font-semibold text-2xs",
        change === "contains" && "size-2 rounded-full bg-warning",
        change === "modified" && "size-4 rounded-sm bg-warning/20 text-warning-foreground",
        change === "added" && "size-4 rounded-sm bg-success/20 text-success-foreground",
      )}
    >
      {change === "added" ? "A" : change === "modified" ? "M" : null}
    </span>
  );
}

function Cell({ data, selected }: NodeProps<CellNode>) {
  const { cell, change, loading, name, detail, fileCount, register } = data;
  const { node, expanded } = cell;
  const gt = useGT();
  const { resolvedTheme } = useTheme();
  const folder = node.kind === "component" || node.kind === "project";
  const changeLabel =
    change === "added"
      ? gt("Added in this thread")
      : change === "modified"
        ? gt("Changed in this thread")
        : gt("Contains files changed in this thread");
  return (
    <div
      data-code-map-cell={node.id}
      data-change={change}
      className="group size-full rounded-lg bg-background text-foreground text-xs"
      onKeyDown={(event) => {
        if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
        if (!data.onKey(event.key)) return;
        event.preventDefault();
        event.stopPropagation();
      }}
    >
      {handles.map(({ id, type, position }) => (
        <Handle
          key={id}
          id={id}
          type={type}
          position={position}
          isConnectable={false}
          className={
            id === TREE_OUT && expanded
              ? "size-1.5! min-h-0! min-w-0! border-0! bg-muted-foreground!"
              : "invisible"
          }
        />
      ))}
      <div
        className={cn(
          "flex size-full items-center rounded-lg border",
          folder ? "border-warning/40 bg-warning/8" : "border-info/30 bg-info/5",
          node.kind === "symbol" && "border-border bg-transparent",
          change !== undefined && change !== "added" && "border-warning",
          selected && "border-success shadow-lg shadow-success/45 ring-1 ring-success ring-inset",
        )}
      >
        <Tooltip>
          <TooltipTrigger
            render={
              <button
                ref={register}
                type="button"
                className="flex h-full min-w-0 flex-1 cursor-pointer items-center gap-2 rounded-lg px-2.5 text-left outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset"
                aria-pressed={selected}
                onClick={(event) => data.onSelect(event.detail)}
                onDoubleClick={data.onOpen}
                onFocus={data.onReveal}
              />
            }
          >
            {folder ? (
              <FolderIcon className="size-3.5 shrink-0 text-warning" />
            ) : node.kind === "symbol" ? (
              <span className="shrink-0 text-2xs text-muted-foreground">{node.symbolKind}</span>
            ) : (
              <PierreEntryIcon
                pathValue={node.path ?? name}
                kind="file"
                theme={resolvedTheme}
                className="size-3.5 shrink-0"
              />
            )}
            <span className="min-w-0 flex-1">
              <span
                className={cn("block truncate", detail !== undefined && "font-semibold text-sm")}
              >
                {name}
              </span>
              {detail ? (
                <span className="block truncate text-2xs text-muted-foreground">{detail}</span>
              ) : null}
            </span>
            {fileCount ? (
              <span className="shrink-0 text-2xs text-muted-foreground tabular-nums">
                {fileCount}
              </span>
            ) : null}
            {change ? <ChangeBadge change={change} label={changeLabel} /> : null}
          </TooltipTrigger>
          <TooltipPopup side="bottom">
            {node.path ?? name}
            {change ? <span className="block">{changeLabel}</span> : null}
          </TooltipPopup>
        </Tooltip>
        {data.onOpen ? (
          <button
            type="button"
            className="flex h-full w-6 shrink-0 cursor-pointer items-center justify-center rounded-lg text-muted-foreground opacity-0 outline-none hover:text-foreground focus-visible:opacity-100 focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset group-hover:opacity-100 pointer-coarse:opacity-100"
            aria-label={gt("Open {name}", { name })}
            onClick={data.onOpen}
          >
            <ExternalLinkIcon className="size-3.5" />
          </button>
        ) : null}
        {node.expandable ? (
          <button
            type="button"
            className="mr-1.5 flex size-5 shrink-0 cursor-pointer items-center justify-center rounded-sm border border-border bg-background text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset"
            aria-expanded={expanded}
            aria-label={expanded ? gt("Collapse {name}", { name }) : gt("Expand {name}", { name })}
            onClick={data.onToggle}
          >
            {loading ? (
              <Spinner size="xs" />
            ) : expanded ? (
              <MinusIcon className="size-3" />
            ) : (
              <PlusIcon className="size-3" />
            )}
          </button>
        ) : null}
      </div>
    </div>
  );
}

function MoreCell({ data }: NodeProps<CellNode>) {
  const { cell, loading, register } = data;
  const gt = useGT();
  const count = Math.min(cell.more ?? 0, CODE_MAP_PAGE).toLocaleString();
  const left = (cell.more ?? 0).toLocaleString();
  return (
    <div
      data-code-map-cell={cell.node.id}
      className="size-full rounded-lg bg-background text-foreground text-xs"
      onKeyDown={(event) => {
        if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
        if (!data.onKey(event.key)) return;
        event.preventDefault();
        event.stopPropagation();
      }}
    >
      <Handle
        id={TREE_IN}
        type="target"
        position={Position.Left}
        isConnectable={false}
        className="invisible"
      />
      <button
        ref={register}
        type="button"
        className="flex size-full cursor-pointer items-center justify-center gap-2 rounded-lg border border-border border-dashed px-2.5 text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset"
        disabled={loading}
        onClick={(event) => data.onSelect(event.detail)}
        onFocus={data.onReveal}
      >
        {loading ? <Spinner size="xs" /> : null}
        {gt("Show {count} more ({left} left)", { count, left })}
      </button>
    </div>
  );
}

function ZoomLevel() {
  const percent = useViewportStore((state) => Math.round(state.transform[2] * 100));
  return (
    <span className="flex min-w-11 items-center justify-center bg-background px-1 text-muted-foreground text-xs tabular-nums">
      {percent}%
    </span>
  );
}

const nodeTypes = { cell: Cell, more: MoreCell };

const canvasTheme = {
  "--xy-background-color": "transparent",
  "--xy-controls-button-background-color": "var(--background)",
  "--xy-controls-button-background-color-hover": "var(--muted)",
  "--xy-controls-button-color": "var(--foreground)",
  "--xy-controls-button-border-color": "var(--border)",
  "--xy-minimap-background-color": "var(--background)",
} as CSSProperties;

export default function CodeMapPanel(props: {
  readonly source: CodeMapSource;
  readonly folderKey: string;
  readonly threadRef: ScopedThreadRef;
  readonly isServerThread: boolean;
  readonly projectTitle: string;
  readonly branch: string | null;
  readonly header: (children: ReactNode) => ReactNode;
  readonly onOpenFile: (relativePath: string, line?: number) => void;
}) {
  const { source, folderKey, threadRef, projectTitle, branch, onOpenFile } = props;
  const gt = useGT();
  const view = useCodeMapViewStore((state) => state.byFolder[folderKey]) ?? INITIAL_CODE_MAP_VIEW;
  const updateView = useCodeMapViewStore((state) => state.update);
  const turns = useThreadCheckpointSummaries(props.isServerThread ? threadRef : null);
  const lastTurn = turns.at(-1);
  const changes = codeMapChanges(turns);
  const map = useCodeMap(source, view, lastTurn?.completedAt ?? null);
  const fileCount = (id: string) => {
    const count = map.fileCounts.get(id);
    if (count === undefined) return undefined;
    return gt("{count, plural, one {{formattedCount} file} other {{formattedCount} files}}", {
      count,
      formattedCount: count.toLocaleString(),
    });
  };
  const selectedPath = pathToRoot(map.cells, view.selected);
  const rootDetail = [branch, fileCount(CODE_MAP_ROOT_ID)].filter(Boolean).join(" · ");
  const composerRef = useComposerHandleContext();
  const surface = useRef<HTMLDivElement>(null);
  const flow = useRef<ReactFlowInstance<CellNode, BuiltInEdge> | null>(null);
  const bodies = useRef(new Map<string, HTMLButtonElement>());
  const pendingFocus = useRef<string | null>(null);

  const mentionNow = (path: string) => {
    const composer = composerRef?.current;
    const link = serializeComposerFileLink(path);
    if (composer?.readSnapshot().value.includes(link)) return;
    if (composer?.insertTextAtEnd(`${link} `, { ensureLeadingBoundary: true })) return;
    toastManager.add({
      type: "error",
      title: gt("Unable to add to chat"),
      description: gt("The chat isn't ready to accept input right now."),
    });
  };
  const pendingMention = useRef<{ readonly timer: number; readonly run: () => void } | null>(null);
  const takePendingMention = () => {
    const pending = pendingMention.current;
    pendingMention.current = null;
    if (pending) window.clearTimeout(pending.timer);
    return pending;
  };
  // The first click of a double-click looks like a single one until the second has had time to land.
  const mentionUnlessOpened = (path: string) => {
    takePendingMention()?.run();
    const run = () => {
      pendingMention.current = null;
      mentionNow(path);
    };
    pendingMention.current = { timer: window.setTimeout(run, DOUBLE_CLICK_MS), run };
  };
  const threadKey = scopedThreadKey(threadRef);
  const dropPendingMention = useEffectEvent(() => void takePendingMention());
  // oxlint-disable-next-line legioncode/no-unreasoned-state-sync -- cancels the mention timer so it cannot write into another thread's composer
  useEffect(
    () => () => dropPendingMention(),
    [
      // oxlint-disable-next-line react/exhaustive-effect-dependencies -- the timer belongs to the thread that was open when it started
      threadKey,
    ],
  );
  const toggle = (id: string) =>
    updateView(folderKey, ({ expanded }) => ({
      expanded: expanded.includes(id) ? expanded.filter((open) => open !== id) : [...expanded, id],
    }));
  const showMore = (folderId: string) =>
    updateView(folderKey, ({ extraPages }) => ({
      extraPages: { ...extraPages, [folderId]: (extraPages[folderId] ?? 0) + 1 },
    }));
  const reveal = (cell: CodeMapCell) => {
    const instance = flow.current;
    const bounds = surface.current?.getBoundingClientRect();
    if (!instance || !bounds) return;
    const { x, y, zoom } = instance.getViewport();
    const left = cell.x * zoom + x;
    const top = cell.y * zoom + y;
    const visible =
      left >= 0 &&
      top >= 0 &&
      left + CELL_WIDTH * zoom <= bounds.width &&
      top + cell.height * zoom <= bounds.height;
    if (!visible)
      void instance.setCenter(cell.x + CELL_WIDTH / 2, cell.y + cell.height / 2, { zoom });
  };
  const followSelection = useEffectEvent((previousWidth: number, width: number) => {
    const instance = flow.current;
    const cell = map.cells.find((entry) => entry.node.id === view.selected);
    if (!instance || !cell) return;
    const { x, y, zoom } = instance.getViewport();
    const right = (cell.x + CELL_WIDTH) * zoom + x + 16;
    if (right > previousWidth || right <= width) return;
    void instance.setViewport({ x: x - (right - width), y, zoom });
  });
  // oxlint-disable-next-line legioncode/no-unreasoned-state-sync -- keeps the selected cell in view when a panel narrows the canvas
  useEffect(() => {
    const element = surface.current;
    if (!element) return;
    let previousWidth = element.clientWidth;
    return observeResize(element, () => {
      const width = element.clientWidth;
      if (width < previousWidth) followSelection(previousWidth, width);
      previousWidth = width;
    });
  }, []);
  const focusCell = (id: string) => {
    const body = bodies.current.get(id);
    if (body) {
      body.focus({ preventScroll: true });
      return;
    }
    // Off-screen cells are unmounted; moving the view mounts this one, which then takes focus.
    pendingFocus.current = id;
    const cell = map.cells.find((entry) => entry.node.id === id);
    if (cell) reveal(cell);
  };

  const nodes = map.cells.map((cell, index): CellNode => {
    const { id, kind, path, source: location } = cell.node;
    const opens = path !== null && path !== undefined && (kind === "file" || kind === "symbol");
    return {
      id,
      type: cell.more === undefined ? "cell" : "more",
      position: { x: cell.x, y: cell.y },
      width: CELL_WIDTH,
      height: cell.height,
      // Fit needs a size for cells that are off screen and unmounted.
      measured: { width: CELL_WIDTH, height: cell.height },
      handles: handlesAt(cell.height),
      // React Flow turns pointer events off for nodes it cannot drag or select.
      style: { pointerEvents: "all" },
      selected: view.selected === id,
      data: {
        cell,
        change: changes.get(id),
        // A worktree's folder name is a hash.
        name: kind === "project" ? projectTitle : cell.node.name,
        detail: kind === "project" ? rootDetail : undefined,
        fileCount: kind === "component" ? fileCount(id) : undefined,
        loading: map.loading.has(id),
        onToggle: () => toggle(id),
        onSelect: (clicks) => {
          if (cell.more !== undefined) {
            if (cell.parentId !== null) showMore(cell.parentId);
            // The new cells follow the last one shown, so the arrow keys carry on from there.
            const last = map.cells.findLast(
              (entry, at) => at < index && entry.parentId === cell.parentId,
            );
            if (clicks === 0 && last) focusCell(last.node.id);
            return;
          }
          updateView(folderKey, () => ({ selected: id }));
          if (!path || clicks > 1) return;
          // Only a pointer click on a cell that opens can turn into a double-click.
          if (clicks === 1 && opens) mentionUnlessOpened(path);
          else mentionNow(path);
        },
        onOpen: opens
          ? () => {
              takePendingMention();
              onOpenFile(path, kind === "symbol" ? location?.startLine : undefined);
            }
          : undefined,
        onKey: (key) => {
          const move = codeMapKeyMove(map.cells, id, key);
          if (!move) return false;
          if ("toggle" in move) toggle(move.toggle);
          else focusCell(move.focus);
          return true;
        },
        onReveal: () => {
          // A click must not move the canvas under the pointer.
          if (bodies.current.get(id)?.matches(":focus-visible")) reveal(cell);
        },
        register: (element) => {
          if (!element) {
            bodies.current.delete(id);
            return;
          }
          bodies.current.set(id, element);
          if (pendingFocus.current !== id) return;
          pendingFocus.current = null;
          element.focus({ preventScroll: true });
        },
      },
    };
  });
  const edges = [
    ...map.cells.flatMap((cell): BuiltInEdge[] => {
      if (cell.parentId === null) return [];
      const onPath = selectedPath.has(cell.node.id);
      const color = onPath ? PATH_COLOR : TREE_COLOR;
      return [
        {
          id: `tree:${cell.node.id}`,
          source: cell.parentId,
          target: cell.node.id,
          sourceHandle: TREE_OUT,
          targetHandle: TREE_IN,
          type: "smoothstep",
          pathOptions: { borderRadius: 16 },
          zIndex: onPath ? 1 : 0,
          markerEnd: { type: MarkerType.ArrowClosed, color, width: 14, height: 14 },
          style: {
            stroke: color,
            strokeWidth: onPath ? 2 : 1,
          },
        },
      ];
    }),
    ...map.imports.map((entry, index): BuiltInEdge => ({
      id: `import:${JSON.stringify([entry.source, entry.target])}`,
      source: entry.source,
      target: entry.target,
      sourceHandle: IMPORT_OUT,
      targetHandle: IMPORT_IN,
      type: "smoothstep",
      // Separate lanes: a curve between two cells in one column would run along their edges.
      pathOptions: { borderRadius: 8, offset: 18 + (index % 6) * 7 },
      zIndex: 2,
      markerEnd: { type: MarkerType.Arrow, color: "var(--info)", width: 18, height: 18 },
      style: { stroke: "var(--info)", strokeWidth: 1.8, strokeDasharray: "6 4" },
    })),
  ];

  return (
    <div className="flex min-h-0 flex-1 flex-col bg-background">
      {props.header(
        <>
          <span className="min-w-0 flex-1 truncate text-muted-foreground text-xs">
            {map.selected?.path ?? gt("Code map")}
          </span>
          {map.imports.length > 0 ? (
            <span className="flex shrink-0 items-center gap-1.5 text-muted-foreground text-xs">
              <span className="w-5 border-info border-t-2 border-dashed" />
              <T>Imports</T>
            </span>
          ) : null}
          <FileSurfaceAction
            label={gt("Refresh")}
            disabled={map.refreshing}
            onPress={() => void map.refresh()}
          >
            <RefreshIcon refreshing={map.refreshing} />
          </FileSurfaceAction>
        </>,
      )}
      {map.error || map.refreshFailed ? (
        <FileSurfaceNotice>
          {map.error ?? gt("The code map couldn't be refreshed.")}
        </FileSurfaceNotice>
      ) : null}
      {map.importsLimited ? (
        <FileSurfaceNotice>
          <T>This selection has too many imports to show them all.</T>
        </FileSurfaceNotice>
      ) : null}
      <div
        ref={surface}
        className="@container relative min-h-0 flex-1"
        data-code-map=""
        style={canvasTheme}
      >
        {map.cells.length === 0 && map.loading.size > 0 ? (
          <div className="absolute inset-0 z-10 flex">
            <CodeMapLoading />
          </div>
        ) : null}
        <ReactFlow<CellNode, BuiltInEdge>
          key={folderKey}
          nodes={nodes}
          edges={edges}
          nodeTypes={nodeTypes}
          defaultViewport={view.viewport}
          onInit={(instance) => {
            flow.current = instance;
          }}
          onMoveEnd={(_, viewport) => updateView(folderKey, () => ({ viewport }))}
          onPaneClick={() => updateView(folderKey, () => ({ selected: null }))}
          minZoom={0.05}
          maxZoom={2}
          zoomOnDoubleClick={false}
          nodesDraggable={false}
          nodesConnectable={false}
          nodesFocusable={false}
          edgesFocusable={false}
          elementsSelectable={false}
          deleteKeyCode={null}
          selectionKeyCode={null}
          panActivationKeyCode={null}
          onlyRenderVisibleElements={nodes.length > 150}
        >
          <Background gap={22} size={1.5} color={GRID_COLOR} />
          <Controls position="top-left" orientation="horizontal" showInteractive={false}>
            <ZoomLevel />
          </Controls>
          <MiniMap
            position="bottom-right"
            className="@max-md:hidden"
            pannable
            zoomable
            style={{ width: 140, height: 90, border: "1px solid var(--border)" }}
            maskStrokeColor="var(--foreground)"
            maskStrokeWidth={1}
            maskColor="color-mix(in srgb, var(--muted) 65%, transparent)"
            nodeColor={(node) => (node.selected ? PATH_COLOR : "var(--muted-foreground)")}
          />
        </ReactFlow>
      </div>
    </div>
  );
}
