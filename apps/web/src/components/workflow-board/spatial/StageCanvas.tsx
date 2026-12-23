import {
  Background,
  Controls,
  Handle,
  MarkerType,
  MiniMap,
  NodeResizer,
  Position,
  ReactFlow,
  useViewportStore,
  type Node,
  type NodeProps,
  type ReactFlowInstance,
} from "@xyflow/react";
import "@xyflow/react/dist/style.css";
import { useGT } from "gt-react";
import { Tooltip, TooltipTrigger, TooltipPopup } from "../../ui/tooltip";
import { readLocalApi } from "../../../localApi";
import {
  BotIcon,
  ChevronDownIcon,
  ChevronRightIcon,
  ExpandIcon,
  PinIcon,
  XIcon,
} from "lucide-react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import type { StageEdge } from "@legioncode/client-runtime/stage-graph";
import type { Box, CanvasLayout } from "./stageCanvas.logic";
import "./stageCanvas.css";

export interface VisualNode {
  id: string;
  label: string;
  category: string;
  icon: ReactNode;
  detail?: string | undefined;
  state?: string | undefined;
  tone?: string | undefined;
  content?: ReactNode;
  accent?: boolean | undefined;
  editable?: boolean | undefined;
  connect?: boolean | undefined;
  canFold?: boolean | undefined;
  ask?: (() => void) | undefined;
  proposal?: "create" | "edit" | undefined;
  activate: () => void;
}
export type CanvasNode = Node<
  {
    entry: VisualNode;
    folded: boolean;
    pinned: boolean;
    onPin: () => void;
    onFold: () => void;
    onClose: () => void;
    onFocus: () => void;
  },
  "entry"
>;
function Entry({ data, selected }: NodeProps<CanvasNode>) {
  const { entry, folded, pinned, onPin, onFold, onClose, onFocus } = data;
  const gt = useGT();
  const small = useViewportStore((s) => s.transform[2] < 0.56);
  const tool = entry.content !== undefined;
  return (
    <div
      data-stage-entry=""
      data-tone={entry.tone}
      data-proposal={entry.proposal}
      data-focus={selected || entry.accent}
      data-tool={tool}
      data-small={small && !tool}
    >
      <Handle type="target" position={Position.Left} isConnectable={!!entry.connect} />
      {tool && !folded ? (
        <NodeResizer isVisible={selected && !pinned} minWidth={340} minHeight={240} />
      ) : null}
      <div
        data-stage-grip=""
        onContextMenu={(event) => {
          const ask = entry.ask;
          const api = readLocalApi();
          if (!ask || !api) return;
          event.preventDefault();
          event.stopPropagation();
          void api.contextMenu
            .show([{ id: "ask", label: gt("Ask AI") }], { x: event.clientX, y: event.clientY })
            .then((id) => {
              if (id === "ask") ask();
            });
        }}
      >
        {entry.icon}
        <span className="min-w-0 flex-1 truncate">{tool ? entry.label : entry.category}</span>
        {entry.state ? <span className="max-w-28 truncate">{entry.state}</span> : null}
        {entry.ask ? (
          <span className="nodrag flex">
            <Tooltip>
              <TooltipTrigger
                type="button"
                aria-label={gt("Ask AI") + " · " + entry.label}
                data-ask-tile={selected ? "selected" : "available"}
                onClick={entry.ask}
              >
                <BotIcon />
              </TooltipTrigger>
              <TooltipPopup>{gt("Ask AI")}</TooltipPopup>
            </Tooltip>
          </span>
        ) : null}
        {entry.canFold || tool ? (
          <button
            type="button"
            className="nodrag"
            onClick={onFold}
            aria-label={folded ? gt("Expand") : gt("Collapse")}
          >
            {folded ? <ChevronRightIcon /> : <ChevronDownIcon />}
          </button>
        ) : null}
        <button
          type="button"
          className="nodrag"
          data-stage-pin=""
          aria-label={pinned ? gt("Unpin") : gt("Pin")}
          aria-pressed={pinned}
          onClick={onPin}
        >
          <PinIcon />
        </button>
        {tool ? (
          <>
            <button type="button" className="nodrag" aria-label={gt("Focus")} onClick={onFocus}>
              <ExpandIcon />
            </button>
            <button type="button" className="nodrag" aria-label={gt("Close")} onClick={onClose}>
              <XIcon />
            </button>
          </>
        ) : null}
      </div>
      {tool ? (
        <div
          hidden={folded}
          className="nodrag nopan nowheel min-h-0 flex-1 flex-col overflow-auto bg-background text-foreground select-text"
          data-stage-tool-body=""
          onKeyDown={(event) => event.stopPropagation()}
        >
          {entry.content}
        </div>
      ) : (
        <button
          type="button"
          className="nodrag"
          data-stage-body=""
          aria-label={[entry.label, entry.detail].filter(Boolean).join("\n")}
          onClick={entry.activate}
        >
          <span className="line-clamp-2">{entry.label}</span>
          {!small && entry.detail ? (
            <span className="truncate text-xs text-muted-foreground">{entry.detail}</span>
          ) : null}
        </button>
      )}
      <Handle type="source" position={Position.Right} isConnectable={!!entry.connect} />
    </div>
  );
}
const types = { entry: Entry };
const width = 254;
const height = 116;

/** The two handles `Entry` draws, at the sizes `stageCanvas.css` gives them. */
function handlesAt(w: number, h: number, connectable: boolean): NonNullable<CanvasNode["handles"]> {
  const size = connectable ? 14 : 8;
  const box = { y: (h - size) / 2, width: size, height: size };
  return [
    { ...box, type: "target", position: Position.Left, x: -size / 2 },
    { ...box, type: "source", position: Position.Right, x: w - size / 2 },
  ];
}

function loadLayoutWorker() {
  return Promise.all([import("elkjs/lib/elk-api.js"), import("elkjs/lib/elk-worker.min.js?url")]);
}

function initialPositions(topology: string): Record<string, Box> {
  const graph = JSON.parse(topology) as {
    children: { id: string }[];
    edges: { sources: [string]; targets: [string] }[];
  };
  const parents = new Map(graph.children.map(({ id }) => [id, 0]));
  const children = new Map<string, string[]>();
  for (const {
    sources: [source],
    targets: [target],
  } of graph.edges) {
    const list = children.get(source) ?? [];
    list.push(target);
    children.set(source, list);
    parents.set(target, (parents.get(target) ?? 0) + 1);
  }
  const queue = graph.children.filter((n) => !parents.get(n.id)).map((n) => n.id);
  const column = new Map<string, number>();
  for (let i = 0; i < queue.length; i++) {
    const source = queue[i]!;
    for (const target of children.get(source) ?? []) {
      column.set(target, Math.max(column.get(target) ?? 0, (column.get(source) ?? 0) + 1));
      const count = (parents.get(target) ?? 1) - 1;
      parents.set(target, count);
      if (count === 0) queue.push(target);
    }
  }
  const offsets = new Map<number, number>();
  return Object.fromEntries(
    graph.children.map(({ id }) => {
      const index = column.get(id) ?? 0;
      const row = offsets.get(index) ?? 0;
      offsets.set(index, row + 1);
      return [id, { x: index * (width + 70), y: row * (height + 32) }];
    }),
  );
}

export function StageCanvas(props: {
  entries: VisualNode[];
  proposed: ReadonlySet<string>;
  edgePreview: ReadonlyMap<string, boolean>;
  focusTarget: { id: string } | null;
  edges: readonly StageEdge[];
  layout: CanvasLayout;
  onChange: (patch: Partial<CanvasLayout>) => void;
  onClose: (id: string) => void;
  onConnect: (source: string, target: string, remove: boolean) => void;
  onSelect: (id: string | null) => void;
  selected: string | null;
  flowRef: React.RefObject<ReactFlowInstance<CanvasNode> | null>;
  arrange: number;
  onActivate: (id: string) => void;
}) {
  const { layout, entries, edges, onChange, flowRef } = props;
  const [positions, setPositions] = useState<Record<string, Box>>({});
  const [interaction, setInteraction] = useState<Record<string, Box>>({});
  const fittedArrange = useRef<number | null>(layout.viewport && props.arrange === 0 ? 0 : null);
  const topology = JSON.stringify({
    id: "layout",
    layoutOptions: {
      "elk.algorithm": "layered",
      "elk.direction": "RIGHT",
      "elk.spacing.nodeNode": "32",
      "elk.layered.spacing.nodeNodeBetweenLayers": "70",
      "elk.separateConnectedComponents": "true",
    },
    children: entries
      .filter((n) => n.content === undefined)
      .map((n) => ({ id: n.id, width, height })),
    edges: edges
      .filter((e) => e.kind !== "tool")
      .map((e, i) => ({ id: String(i), sources: [e.source], targets: [e.target] })),
  });
  const [laidOut, setLaidOut] = useState<string | null>(null);
  const ready = laidOut === topology;
  const initial = initialPositions(topology);
  // oxlint-disable-next-line legioncode/no-unreasoned-state-sync -- dispatches topology changes to the layout worker and discards late results
  useEffect(() => {
    let cancelled = false;

    let terminate: (() => void) | undefined;
    async function run() {
      const [{ default: ELK }, { default: workerUrl }] = await loadLayoutWorker();
      if (cancelled) return;
      const elk = new ELK({ workerUrl });
      terminate = () => elk.terminateWorker();
      const result = await elk.layout(
        JSON.parse(topology) as import("elkjs/lib/elk-api.js").ElkNode,
      );
      if (cancelled) return;
      setPositions(
        Object.fromEntries(
          (result.children ?? []).map((n) => [n.id, { x: n.x ?? 0, y: n.y ?? 0 }]),
        ),
      );
    }
    void run()
      .catch(() => {
        if (!cancelled) setPositions({});
      })
      .finally(() => {
        terminate?.();
        if (!cancelled) setLaidOut(topology);
      });
    return () => {
      cancelled = true;
      terminate?.();
    };
  }, [topology]);
  const [flow, setFlow] = useState<ReactFlowInstance<CanvasNode> | null>(null);
  // oxlint-disable-next-line legioncode/no-unreasoned-state-sync -- fit once after the automatic layout is measured, or on an explicit arrange request
  useEffect(() => {
    if (!ready || !flow || fittedArrange.current === props.arrange) return;
    fittedArrange.current = props.arrange;
    void flow.fitView({ padding: 0.18, maxZoom: 1, minZoom: 0.18 });
  }, [flow, ready, props.arrange]);
  const focusTarget = props.focusTarget;
  // oxlint-disable-next-line legioncode/no-unreasoned-state-sync -- fit the requested preview tile after the layout worker positions it
  useEffect(() => {
    if (ready && flow && focusTarget)
      void flow.fitView({ nodes: [{ id: focusTarget.id }], maxZoom: 1, padding: 0.25 });
  }, [ready, flow, focusTarget]);
  const toggle = (key: "pinned" | "collapsed", id: string) =>
    onChange({
      [key]: layout[key].includes(id) ? layout[key].filter((x) => x !== id) : [...layout[key], id],
    });
  const nodes: CanvasNode[] = entries.map((entry, index) => {
    const id = entry.id;
    const tool = entry.content !== undefined;
    const box = interaction[id] ??
      layout.boxes[id] ??
      (ready ? positions[id] : undefined) ??
      initial[id] ?? { x: width + 70, y: index * 34 };
    const pinned = layout.pinned.includes(id);
    const folded = layout.collapsed.includes(id);
    const w = tool ? (box.width ?? 680) : width;
    const h = tool ? (folded ? 42 : (box.height ?? 530)) : height;
    return {
      id,
      type: "entry",
      position: { x: box.x, y: box.y },
      width: w,
      height: h,
      // Without these React Flow drops every edge on each render until it measures the nodes again,
      // and a render that lands just after a measurement leaves the edges missing.
      measured: { width: w, height: h },
      handles: handlesAt(w, h, !!entry.connect),
      draggable: !pinned,
      dragHandle: "[data-stage-grip]",
      selected: props.selected === id,
      ariaLabel: entry.label,
      zIndex: tool ? (props.selected === id ? 10 : 5) : 0,
      data: {
        entry,
        pinned,
        folded,
        onPin: () => {
          if (!pinned)
            onChange({ pinned: [...layout.pinned, id], boxes: { ...layout.boxes, [id]: box } });
          else toggle("pinned", id);
        },
        onFold: () => toggle("collapsed", id),
        onClose: () => props.onClose(id),
        onFocus: () => void flow?.fitView({ nodes: [{ id }], maxZoom: 1.2, padding: 0.05 }),
      },
    };
  });
  return (
    <ReactFlow<CanvasNode>
      data-stage-arrangement={
        ready ? (Object.keys(positions).length ? "layered" : "fallback") : "pending"
      }
      nodes={nodes}
      nodeTypes={types}
      defaultViewport={layout.viewport ?? { x: 60, y: 100, zoom: 0.9 }}
      edges={edges.map((e) => {
        const preview = props.edgePreview.get(JSON.stringify([e.source, e.target, e.kind]));
        const highlighted = e.source === props.selected || e.target === props.selected;
        return {
          id:
            "id" in e && typeof e.id === "string"
              ? e.id
              : JSON.stringify([e.source, e.target, e.kind]),
          source: e.source,
          target: e.target,
          data: { kind: e.kind },
          markerEnd: { type: MarkerType.ArrowClosed },
          style: {
            stroke:
              preview !== undefined
                ? preview
                  ? "var(--map-red)"
                  : "var(--map-green)"
                : highlighted
                  ? "var(--primary)"
                  : "var(--muted-foreground)",
            strokeWidth: preview !== undefined || highlighted ? 2.2 : 1.3,
            opacity: preview !== undefined || highlighted ? 1 : 0.55,
            strokeDasharray:
              preview !== undefined || props.proposed.has(JSON.stringify([e.source, e.target]))
                ? "6 4"
                : undefined,
          },
        };
      })}
      onInit={(instance) => {
        flowRef.current = instance;
        setFlow(instance);
      }}
      onNodesChange={(changes) => {
        const next = { ...interaction };
        let changed = false,
          finished = false;
        for (const c of changes.toArray()) {
          if (c.type === "select" && c.selected) props.onSelect(c.id);
          if (
            (c.type === "position" && c.position) ||
            (c.type === "dimensions" && c.resizing !== undefined)
          ) {
            const n = nodes.find((item) => item.id === c.id);
            if (!n) continue;
            const prev = next[c.id] ?? layout.boxes[c.id] ?? n.position;
            next[c.id] =
              c.type === "position" ? { ...prev, ...c.position } : { ...prev, ...c.dimensions };
            changed = true;
            if (c.type === "position" ? !c.dragging : !c.resizing) finished = true;
          }
        }
        if (!changed) return;
        if (finished) {
          onChange({ boxes: { ...layout.boxes, ...next } });
          setInteraction({});
        } else setInteraction(next);
      }}
      onMoveEnd={(_, viewport) => onChange({ viewport })}
      onNodeDoubleClick={(_, n) => {
        if (n.data.entry.content === undefined) props.onActivate(n.id);
      }}
      onPaneClick={() => props.onSelect(null)}
      onConnect={(c) => props.onConnect(c.source, c.target, false)}
      onEdgeDoubleClick={(_, e) => {
        if (
          e.data?.kind === "depends" &&
          !props.edgePreview.has(JSON.stringify([e.source, e.target, e.data.kind]))
        )
          props.onConnect(e.source, e.target, true);
      }}
      minZoom={0.08}
      maxZoom={2}
      zoomOnDoubleClick={false}
      deleteKeyCode={null}
      nodesConnectable
      elementsSelectable
      onlyRenderVisibleElements={entries.length > 100 && !layout.tools.length}
    >
      <Background gap={22} size={1.1} color="var(--border)" />
      <Controls orientation="horizontal" showInteractive={false} />
      <MiniMap
        pannable
        zoomable
        nodeColor={(n) => (n.selected ? "var(--primary)" : "var(--muted-foreground)")}
        maskColor="color-mix(in srgb, var(--background) 65%, transparent)"
      />
    </ReactFlow>
  );
}
