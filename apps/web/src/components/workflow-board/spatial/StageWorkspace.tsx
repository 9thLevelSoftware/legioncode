import { useStableCallback } from "../../../hooks/useStableCallback";
import {
  WORKFLOW_BOARD_STAGES,
  workflowBoardStageLabel,
  workflowBoardCardNextAction,
  workflowBoardCardStatusLabel,
} from "@legioncode/client-runtime/workflow-board";
import { workbenchLayerLabel, type WorkbenchLayer } from "@legioncode/client-runtime/workbench";
import type { StageNode } from "@legioncode/client-runtime/stage-graph";
import type {
  ServerSettings,
  ServerProvider,
  ThreadId,
  EnvironmentId,
  ProjectId,
  WorkflowBoardStage,
  WorkflowBoardCardSummary,
  WorkflowCardDetail,
  WorkflowCardId,
  ProductReleaseSnapshot,
  ProductTargetSnapshot,
  ProductDesignSnapshot,
} from "@legioncode/contracts";
import type { ReactFlowInstance } from "@xyflow/react";
import { T, useGT, useMessages } from "gt-react";
import {
  ArrowLeftIcon,
  BoxesIcon,
  CheckCheckIcon,
  ChevronRightIcon,
  CircleDotIcon,
  ClipboardCheckIcon,
  CodeXmlIcon,
  FileIcon,
  FileTextIcon,
  FolderIcon,
  GitBranchIcon,
  PackageCheckIcon,
  GlobeIcon,
  LayersIcon,
  LayoutGridIcon,
  ListIcon,
  MessageSquareIcon,
  NetworkIcon,
  PencilIcon,
  PlusIcon,
  RefreshCwIcon,
  SearchIcon,
  TerminalIcon,
  TriangleAlertIcon,
  Undo2Icon,
  XIcon,
} from "lucide-react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { Button } from "../../ui/button";
import { isSafeWorkflowBoardNonGitPath } from "../workflowBoard.logic";
import { StageCanvas, type CanvasNode, type VisualNode } from "./StageCanvas";
import { SpatialLiveTool, type SpatialLiveToolDescriptor } from "./LiveTool";
import {
  canConnect,
  draftImpact,
  readLayout,
  stageLayoutKey,
  saveLayout,
  toolKey,
  visibleGraph,
  type CanvasLayout,
  type Item,
  type Tool,
  type ProjectTool,
} from "./stageCanvas.logic";
import {
  TileAssistantPanel,
  useTileCategories,
  useTileAssistant,
  type Assistant,
} from "./TileAssistant";
import { TileFeatureReview } from "./tileDraftFeatureReview";
import { tilePreview, tileReference } from "./tilePreview.logic";
import { useStageDraft } from "./useStageDraft";
import { useArchitecture } from "./useArchitecture";

export interface StageWorkspaceProps {
  environmentId: EnvironmentId;
  projectId: ProjectId;
  workspaceRoot: string;
  title: string;
  stage: WorkflowBoardStage;
  cards: readonly WorkflowBoardCardSummary[];
  cardId: WorkflowCardId | null;
  card: WorkflowCardDetail | null;
  error: string | null;
  loading: boolean;
  product: ProductTargetSnapshot | null;
  design: ProductDesignSnapshot | null;
  release: ProductReleaseSnapshot | null;
  architectureEnabled: boolean;
  assistantEnabled: boolean;
  settings: ServerSettings;
  providers: readonly ServerProvider[];
  maintenanceAvailable: boolean;
  existingWorktreePaths: readonly string[];
  canCreate: boolean;
  onCreate: () => void;
  onFocus: (stage: WorkflowBoardStage, card: WorkflowCardId | null) => void;
  feature: (openAgent: (thread: ThreadId) => void) => ReactNode;
  initialTool: ProjectTool | "feature" | undefined;
  toolRequest: string;
  projectTools: Partial<Record<ProjectTool, ReactNode>>;
  workbench: ((layer: WorkbenchLayer) => void) | undefined;
  artifactDependencies: boolean;
}
const nodeIcons = {
  release: PackageCheckIcon,
  feature: BoxesIcon,
  capability: LayersIcon,
  journey: GitBranchIcon,
  requirement: FileTextIcon,
  decision: MessageSquareIcon,
  criterion: ClipboardCheckIcon,
  artifact: FileTextIcon,
  agent: MessageSquareIcon,
  file: FileIcon,
  task: CircleDotIcon,
  check: CheckCheckIcon,
  finding: TriangleAlertIcon,
  code: CodeXmlIcon,
};
const toolsByStage = {
  spec: ["product", "decisions"],
  plan: ["design"],
  execute: ["objective"],
  ship: ["release"],
} as const;
const liveIcons = {
  agent: MessageSquareIcon,
  preview: GlobeIcon,
  terminal: TerminalIcon,
  diff: PackageCheckIcon,
  source: CodeXmlIcon,
};
const stageIcons = {
  spec: FileTextIcon,
  plan: NetworkIcon,
  execute: TerminalIcon,
  ship: PackageCheckIcon,
};
function tone(status?: string) {
  if (!status) return;
  if (/failed|blocked|error|rejected/.test(status)) return "red";
  if (/pending|waiting|stale|affected|unresolved|historical/.test(status)) return "amber";
  if (/approved|succeeded|completed|passed|accepted|shipped/.test(status)) return "green";
  if (/running|active|changed|progress/.test(status)) return "blue";
  return;
}

export default function StageWorkspace(props: StageWorkspaceProps) {
  const gt = useGT();
  const messages = useMessages();
  const { stage, cardId, onFocus } = props;
  const assistant = useTileAssistant(props);
  const selected = props.cards.find((c) => c.cardId === cardId);
  const stageName = workflowBoardStageLabel(stage, messages);
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex shrink-0 items-center justify-between gap-4 overflow-x-auto border-b px-4">
        <div
          role="tablist"
          aria-label={gt("Workflow board stages")}
          className="flex shrink-0 gap-2"
          onKeyDown={(event) => {
            const index = WORKFLOW_BOARD_STAGES.indexOf(stage);
            const next =
              event.key === "ArrowRight"
                ? (index + 1) % 4
                : event.key === "ArrowLeft"
                  ? (index + 3) % 4
                  : event.key === "Home"
                    ? 0
                    : event.key === "End"
                      ? 3
                      : -1;
            const value = WORKFLOW_BOARD_STAGES[next];
            if (!value) return;
            event.preventDefault();
            onFocus(value, cardId);
            document.getElementById("stage-tab-" + value)?.focus();
          }}
        >
          {WORKFLOW_BOARD_STAGES.map((s) => {
            const Icon = stageIcons[s];
            const count = props.cards.filter(
              (c) => c.stage === s && c.status !== "completed",
            ).length;
            return (
              <button
                id={"stage-tab-" + s}
                key={s}
                role="tab"
                aria-selected={stage === s}
                aria-controls="stage-surface"
                tabIndex={stage === s ? 0 : -1}
                type="button"
                className="flex cursor-pointer items-center gap-2 border-b-2 border-transparent px-3 py-3 text-sm font-medium text-muted-foreground hover:text-foreground aria-selected:border-foreground aria-selected:text-foreground"
                onClick={() => onFocus(s, cardId)}
              >
                <Icon className="size-4" />
                {workflowBoardStageLabel(s, messages)}
                {count > 0 ? (
                  <span className="rounded-md bg-muted px-1.5 text-xs tabular-nums">{count}</span>
                ) : null}
              </button>
            );
          })}
        </div>
        <div className="flex shrink-0 items-center gap-1">
          {assistant.enabled && assistant.drafts.undo ? (
            <Button size="xs" variant="outline" onClick={assistant.drafts.undo}>
              <Undo2Icon />
              {gt("Undo AI changes")}
            </Button>
          ) : null}
          {assistant.enabled && assistant.drafts.newFeatures.length ? (
            <Button size="xs" variant="outline" onClick={() => assistant.setReview(true)}>
              {gt("Review new feature")}
            </Button>
          ) : null}
          {props.workbench
            ? (["loops", "harness", "codify"] as const)
                .filter(
                  (l) =>
                    l === "harness" ||
                    (l === "loops" && stage === "execute") ||
                    (l === "codify" && stage === "ship"),
                )
                .map((layer) => (
                  <Button
                    key={layer}
                    size="xs"
                    variant="ghost"
                    onClick={() => props.workbench?.(layer)}
                  >
                    {workbenchLayerLabel(layer, messages)}
                  </Button>
                ))
            : null}
        </div>
      </div>
      {assistant.enabled && assistant.review ? (
        <TileFeatureReview
          {...props}
          drafts={assistant.drafts}
          onClose={() => assistant.setReview(false)}
          onCreated={(id) => onFocus("spec", id)}
        />
      ) : null}
      <div className="relative flex min-h-0 flex-1">
        <div
          role="tabpanel"
          id="stage-surface"
          aria-labelledby={"stage-tab-" + stage}
          className="flex min-h-0 min-w-0 flex-1 flex-col"
        >
          {props.error ? (
            <p role="alert" className="p-3 text-sm">
              {props.error}
            </p>
          ) : null}
          {props.loading || (cardId && !props.card && !props.error) ? (
            <p role="status" className="p-4">
              <T>Loading workspace…</T>
            </p>
          ) : (
            <WorkspaceMap
              key={JSON.stringify([stage, cardId])}
              {...props}
              assistant={assistant}
              stageName={stageName}
              featureTitle={selected?.title ?? props.card?.title ?? ""}
            />
          )}
        </div>
        {assistant.question ? (
          <TileAssistantPanel
            workspace={props}
            assistant={assistant}
            question={assistant.question}
          />
        ) : null}
      </div>
    </div>
  );
}

function WorkspaceMap(
  props: StageWorkspaceProps & { assistant: Assistant; stageName: string; featureTitle: string },
) {
  const gt = useGT();
  const { stage, card, cardId, environmentId, projectId, featureTitle } = props;
  const stageDraft = useStageDraft(props);
  const messages = useMessages();
  const [scope, setScope] = useState<string | null>(null);
  const arch = useArchitecture(props, scope);
  const codeMode = scope !== null && arch.permitted;
  const { nodes, edges } = codeMode ? arch.graph : stageDraft.graph;
  const [query, setQuery] = useState("");
  const [outline, setOutline] = useState(false);
  const [limit, setLimit] = useState(100);
  const [selected, select] = useState<string | null>(null);
  const [arrange, setArrange] = useState(0);
  const [editing, setEditing] = useState<{
    kind: Item["kind"];
    label: string;
    ref?: string | undefined;
    path: string;
  } | null>(null);
  const [proposal, setProposal] = useState<{ a: StageNode; b: StageNode; remove: boolean } | null>(
    null,
  );
  const [warning, setWarning] = useState<string | null>(null);
  const flow = useRef<ReactFlowInstance<CanvasNode> | null>(null);
  const key = stageLayoutKey(environmentId, projectId, stage, cardId);
  const [layout, update] = useState(() => {
    const initial = readLayout(key);
    if (props.initialTool && !initial.tools.some((t) => t.kind === props.initialTool))
      initial.tools.push({ kind: props.initialTool });
    return initial;
  });
  const currentLayout = useRef(layout);
  function change(patch: Partial<CanvasLayout>) {
    const next = { ...currentLayout.current, ...patch };
    currentLayout.current = next;
    update(next);
    saveLayout(key, next);
  }
  const categories = useTileCategories();
  const labels = {
    feature: props.stageName + " · " + featureTitle,
    product: gt("Product"),
    decisions: gt("Decisions"),
    design: gt("Design"),
    objective: gt("Execution objective"),
    release: gt("Verification & Release"),
    agent: gt("Agent"),
    terminal: gt("Terminal"),
    preview: gt("Preview"),
    diff: gt("Worktree diff"),
    source: gt("Source"),
  };
  const runs = card?.stageRuns ?? [];
  const latest = runs.findLast(
    (r) => r.threadId && r.stage === (stage === "ship" ? "review" : stage),
  );
  const threadId =
    latest?.threadId ??
    card?.activeThreadId ??
    card?.taskExecutions?.find((t) => t.threadId)?.threadId ??
    runs.findLast((r) => r.threadId)?.threadId ??
    undefined;
  const cwd =
    arch.workspaceRoot ??
    latest?.worktreePath ??
    runs.findLast((r) => r.worktreePath)?.worktreePath ??
    props.workspaceRoot;
  const selectedNode = nodes.find((n) => n.id === selected);
  const open = useStableCallback((t: Tool) => {
    const id = toolKey(t);
    const box = layout.boxes[id];
    const center = flow.current?.getViewport();
    const container = document.getElementById("stage-surface")?.getBoundingClientRect();
    const point =
      container && center
        ? flow.current?.screenToFlowPosition({
            x: container.left + container.width / 2,
            y: container.top + container.height / 2,
          })
        : null;
    const position = box ?? {
      x: layout.tools.length
        ? Math.max(...layout.tools.map((t) => layout.boxes[toolKey(t)]?.x ?? 0)) + 760
        : (point?.x ?? 500) + 100,
      y: (point?.y ?? 310) - 240,
    };
    change({
      tools: [...layout.tools.filter((tool) => toolKey(tool) !== id), t],
      boxes: { ...layout.boxes, [id]: position },
      collapsed: layout.collapsed.filter((v) => v !== id),
    });
    select(id);
    if (container)
      void flow.current?.setCenter(
        position.x + ("width" in position ? (position.width ?? 680) : 680) / 2,
        position.y + ("height" in position ? (position.height ?? 530) : 530) / 2,
        { zoom: Math.min(1, container.width / 740, (container.height - 65) / 570) },
      );
  });
  const openAgent = useStableCallback((id: ThreadId) => open({ kind: "agent", threadId: id }));
  // oxlint-disable-next-line legioncode/no-unreasoned-state-sync -- route and inspection requests reveal tools in an already mounted canvas
  useEffect(() => {
    if (props.initialTool && props.toolRequest) open({ kind: props.initialTool });
  }, [props.initialTool, props.toolRequest, open]);
  function moveScope(next: string | null) {
    setScope(next);
    setQuery("");
    select(null);
    setLimit(100);
    setProposal(null);
    setWarning(null);
    setEditing(null);
    setArrange((n) => n + 1);
  }
  function back() {
    if (editing || proposal) {
      setEditing(null);
      setProposal(null);
    } else if (selected) select(null);
    else if (query) setQuery("");
    else if (scope !== null) moveScope(scope ? scope.split("/").slice(0, -1).join("/") : null);
    else if (cardId) props.onFocus(stage, null);
  }
  function activate(n: Item) {
    select(n.id);
    if (n.kind === "code") {
      const path = n.code.path;
      if (path && n.code.expandable && path !== scope) {
        moveScope(path);
        return;
      }
      if (path && n.code.source)
        open({ kind: "source", threadId, source: { path, line: n.code.source.startLine, cwd } });
    } else if (n.kind === "feature" && n.cardId !== cardId && n.cardId)
      props.onFocus(stage, n.cardId);
    else if (n.kind === "agent") open({ kind: "agent", threadId: n.threadId });
    else if (n.kind === "file" && n.ref)
      open({ kind: "source", threadId, source: { path: n.ref, cwd } });
    else if (n.kind === "release" || n.id.startsWith("release-check:")) open({ kind: "release" });
    else if (n.kind === "artifact") open({ kind: "design" });
    else if (n.kind === "capability" || n.kind === "journey" || n.kind === "requirement")
      open({ kind: "product" });
    else if (cardId) open({ kind: "feature" });
  }
  function dependency(source: string, target: string, remove: boolean) {
    const a = nodes.find((n) => n.id === source),
      b = nodes.find((n) => n.id === target);
    if (
      !a ||
      !b ||
      a.kind === "code" ||
      b.kind === "code" ||
      !stageDraft.allowed(a.kind) ||
      (a.kind === "artifact" && !props.artifactDependencies)
    )
      return;
    if (!remove && !canConnect(a, b, edges)) {
      setWarning(gt("Choose two different items without an existing or circular dependency."));
      return;
    }
    setWarning(null);
    setProposal({ a, b, remove });
    setEditing(null);
  }
  const dest = props.assistant.destination;
  const previewCardId =
    cardId ??
    (dest?.cardId &&
    props.assistant.question?.answer?.operations.some(
      (op) => op.op === "create" && op.target.kind === "feature" && op.target.id === dest.cardId,
    )
      ? dest.cardId
      : null);
  const target = dest?.stage === stage && dest.cardId === previewCardId ? dest : null;
  const [priorTarget, setPriorTarget] = useState<typeof target>(null);
  if (priorTarget !== target) {
    setPriorTarget(target);
    if (target) {
      setScope(null);
      setQuery("");
      select(target.id);
    }
  }
  const page = visibleGraph(nodes, edges, layout.collapsed, query, limit);
  const hiddenTarget =
    target && !query && !codeMode && !page.items.some((n) => n.id === target.id)
      ? nodes.find((n) => n.id === target.id)
      : undefined;
  if (hiddenTarget) page.items.push(hiddenTarget);
  const impact =
    !codeMode && (proposal || stageDraft.dirty)
      ? draftImpact(stageDraft.persisted, stageDraft.graph, proposal?.b.id)
      : [];
  const affected = new Set(impact.map((n) => n.id));
  const visuals: VisualNode[] = page.items.map((n) => {
    const summary = n.kind === "feature" ? props.cards.find((c) => c.cardId === n.cardId) : null;
    const Icon = n.kind === "code" && n.code.kind === "component" ? FolderIcon : nodeIcons[n.kind];
    return {
      id: n.id,
      icon: <Icon />,
      accent: affected.has(n.id),
      label: n.label,
      category: summary ? workflowBoardStageLabel(summary.stage, messages) : categories[n.kind],
      detail: summary
        ? (summary.blockerSummary ??
          summary.currentTask ??
          workflowBoardCardNextAction(summary, messages))
        : n.detail,
      state: summary ? workflowBoardCardStatusLabel(summary.status, messages) : n.state,
      tone: tone(n.state) ?? (n.kind === "feature" ? "blue" : undefined),
      canFold: page.parents.has(n.id),
      connect:
        stageDraft.allowed(n.kind) &&
        (n.kind === "task" || (n.kind === "artifact" && props.artifactDependencies)),
      activate: () => activate(n),
    };
  });
  const stageTools = toolsByStage[stage].filter((k) => props.projectTools[k]);
  const connections = [...page.edges];
  const persisted = stageDraft.persisted;
  const connectionKeys = new Set(
    persisted.edges
      .filter((e) => e.kind === "depends")
      .map((e) => JSON.stringify([e.source, e.target])),
  );
  const added = new Set(
    connections
      .filter(
        (e) => e.kind === "depends" && !connectionKeys.has(JSON.stringify([e.source, e.target])),
      )
      .map((e) => JSON.stringify([e.source, e.target])),
  );
  if (!codeMode && !query && !cardId) {
    const root = "project-root";
    const linked = new Set(connections.map((e) => e.target));
    for (const n of page.items)
      if (!linked.has(n.id)) connections.push({ source: root, target: n.id, kind: "contains" });
    const preferred = stageTools[0];
    visuals.unshift({
      id: root,
      category: props.stageName,
      label: props.title,
      icon: <LayersIcon />,
      tone: "blue",
      detail: preferred ? labels[preferred] : gt("New feature"),
      activate: () => (preferred ? open({ kind: preferred }) : props.canCreate && props.onCreate()),
    });
  }
  for (const tool of layout.tools) {
    const id = toolKey(tool);
    const kind = tool.kind;
    let body: ReactNode;
    let label = labels[kind];
    if (kind === "feature") {
      if (!cardId) continue;
      body = props.feature(openAgent);
    } else if (
      kind === "product" ||
      kind === "design" ||
      kind === "decisions" ||
      kind === "release" ||
      kind === "objective"
    ) {
      body = props.projectTools[kind];
      if (!body) continue;
    } else {
      const live = tool as SpatialLiveToolDescriptor;
      const owner = live.threadId
        ? props.cards.find((item) => item.activeThreadId === live.threadId)
        : undefined;
      if (
        live.threadId &&
        !runs.some((r) => r.threadId === live.threadId) &&
        !card?.taskExecutions?.some((t) => t.threadId === live.threadId) &&
        live.threadId !== card?.activeThreadId &&
        (cardId || !owner)
      )
        continue;
      if (live.source) label = live.source.path;
      else if (live.threadId)
        label +=
          " · " +
          (runs.find((r) => r.threadId === live.threadId)?.branch ?? owner?.title ?? featureTitle);
      body = (
        <SpatialLiveTool
          {...live}
          environmentId={environmentId}
          projectId={projectId}
          cardId={cardId ?? owner?.cardId}
          visible={!layout.collapsed.includes(id)}
          {...(live.source ? { source: { ...live.source, cwd: live.source.cwd ?? cwd } } : {})}
          onOpenTool={open}
        />
      );
    }
    const Icon = kind in liveIcons ? liveIcons[kind as keyof typeof liveIcons] : LayersIcon;
    const anchor =
      "source" in tool && tool.source
        ? "file:" + tool.source.path
        : "threadId" in tool && tool.threadId
          ? "agent:" + tool.threadId
          : kind === "release"
            ? page.items.find((n) => n.kind === "release")?.id
            : undefined;
    const source =
      anchor && page.items.some((n) => n.id === anchor)
        ? anchor
        : codeMode
          ? arch.graph.nodes[0]?.id
          : cardId
            ? "feature:" + cardId
            : "project-root";
    if (source && visuals.some((n) => n.id === source))
      connections.push({ source, target: id, kind: "tool" });
    visuals.push({
      id,
      category: kind,
      label,
      content: body,
      icon: <Icon />,
      activate: () => select(id),
    });
  }
  const { assistant } = props;
  const preview = tilePreview(
    codeMode ? undefined : assistant.question?.answer,
    stage,
    previewCardId,
    stageDraft.graph.edges,
  );
  const edgePreview = new Map<string, boolean>();
  const index = new Map(visuals.map((v, i) => [v.id, i]));
  if (assistant.enabled) {
    const items = new Map(nodes.map((item) => [item.id, item]));
    for (const [i, v] of visuals.entries()) {
      const item = items.get(v.id);
      const tool = layout.tools.find((t) => toolKey(t) === v.id);
      const ref = item
        ? tileReference(item, cardId)
        : {
            kind: tool ? "tool" : "project",
            id: tool ? v.id : projectId,
            ...(cardId ? { cardId } : {}),
          };
      const change = preview.nodes.get(v.id);
      visuals[i] = {
        ...v,
        ask: () => {
          select(v.id);
          assistant.ask(ref, v.label);
        },
        ...(change && !change.added ? { proposal: "edit", label: change.label ?? v.label } : {}),
      };
    }
    for (const [id, change] of preview.nodes) {
      if (index.has(id) || !change.added) continue;
      index.set(id, visuals.length);
      visuals.push({
        id,
        label: change.label ?? id,
        category: gt("New"),
        icon: <PlusIcon />,
        proposal: "create",
        activate: () => select(id),
      });
    }
    for (const e of preview.edges) {
      if (!index.has(e.source) || !index.has(e.target)) continue;
      const key = JSON.stringify([e.source, e.target, e.kind]);
      if (
        !edgePreview.has(key) &&
        !connections.some(
          (c) => c.source === e.source && c.target === e.target && c.kind === e.kind,
        )
      )
        connections.push(e);
      edgePreview.set(key, e.removing);
    }
  }
  const work = stageDraft.dirty;
  const detail = selectedNode?.kind === "code" ? selectedNode.code : null;
  const newItem = (kind: Item["kind"], path = "") => {
    setEditing({ kind, label: "", path });
    setProposal(null);
  };
  const viewKey = JSON.stringify([scope, query.length > 0, limit]);
  const toolsVisible = layout.tools.some((t) => toolKey(t) === selected);
  const selectedCodeEdges = codeMode
    ? arch.graph.edges.filter(
        (e) => e.kind !== "contains" && (e.source === selected || e.target === selected),
      )
    : [];
  return (
    <div
      className="flex min-h-0 flex-1 flex-col"
      onKeyDown={(event) => {
        if (event.key === "Escape" && !event.defaultPrevented) back();
      }}
    >
      <div className="flex shrink-0 flex-wrap items-center gap-1.5 border-b px-3 py-2">
        {scope !== null || cardId ? (
          <Button
            size="icon-xs"
            variant="ghost"
            aria-label={gt("Back")}
            onClick={() => {
              if (scope !== null) moveScope(scope ? scope.split("/").slice(0, -1).join("/") : null);
              else props.onFocus(stage, null);
            }}
          >
            <ArrowLeftIcon />
          </Button>
        ) : null}
        <button
          type="button"
          className="max-w-44 cursor-pointer truncate text-sm font-medium hover:underline"
          onClick={() => props.onFocus(stage, null)}
        >
          {props.title}
        </button>
        {cardId ? (
          <>
            <ChevronRightIcon className="size-3.5 text-muted-foreground" />
            <span className="max-w-56 truncate text-sm">{featureTitle}</span>
          </>
        ) : null}
        <div className="flex flex-1 items-center gap-1 overflow-x-auto">
          {cardId ? (
            <Button variant="outline" size="xs" onClick={() => open({ kind: "feature" })}>
              {props.stageName}
            </Button>
          ) : null}
          {stageTools.map((kind) => (
            <Button key={kind} size="xs" variant="ghost" onClick={() => open({ kind })}>
              {labels[kind]}
            </Button>
          ))}
          {props.architectureEnabled && arch.permitted ? (
            <Button
              size="xs"
              variant={codeMode ? "secondary" : "ghost"}
              aria-pressed={codeMode}
              onClick={() => moveScope(codeMode ? null : "")}
            >
              <NetworkIcon />
              {codeMode ? gt("Map view") : gt("Architecture")}
            </Button>
          ) : null}
          {cardId && threadId
            ? (["agent", "terminal", "preview"] as const).map((kind) => {
                const Icon = liveIcons[kind];
                return (
                  <Button
                    variant="ghost"
                    size="xs"
                    key={kind}
                    onClick={() => open({ kind, threadId })}
                  >
                    <Icon />
                    {labels[kind]}
                  </Button>
                );
              })
            : null}
          {cardId && (stage === "execute" || stage === "ship") ? (
            <Button size="xs" variant="ghost" onClick={() => open({ kind: "diff" })}>
              {labels.diff}
            </Button>
          ) : null}
        </div>
        <label className="flex items-center gap-1 rounded-md border px-2 py-1 text-muted-foreground">
          <SearchIcon className="size-3.5" />
          <input
            type="search"
            className="w-32 bg-transparent text-xs outline-none"
            placeholder={gt("Search")}
            aria-label={gt("Search")}
            value={query}
            onChange={(event) => setQuery(event.target.value)}
          />
        </label>
        <Button
          size="icon-xs"
          variant="ghost"
          aria-label={gt("Outline")}
          aria-pressed={outline}
          onClick={() => setOutline(!outline)}
        >
          <ListIcon />
        </Button>
        <Button
          size="icon-xs"
          variant="ghost"

          aria-label={gt("Arrange")}
          onClick={() => {
            const boxes = Object.fromEntries(
              Object.entries(layout.boxes).filter(
                ([id]) => layout.pinned.includes(id) || layout.tools.some((t) => toolKey(t) === id),
              ),
            );
            change({ boxes });
            setArrange((n) => n + 1);
          }}
        >
          <LayoutGridIcon />
        </Button>
      </div>
      {codeMode ? (
        <div className="flex flex-wrap items-center gap-3 border-b px-4 py-2 text-xs">
          <button
            type="button"
            className="cursor-pointer font-medium hover:underline"
            onClick={() => moveScope("")}
          >
            {gt("Architecture")}
          </button>
          <span className="font-mono">{scope}</span>
          {arch.coverage ? (
            <span>
              {gt("{files} files · {count} unresolved imports", {
                files: arch.coverage.files,
                count: arch.coverage.unresolvedImports,
              })}
            </span>
          ) : null}
          {arch.comparison ? (
            <details className="relative">
              <summary className="cursor-pointer font-mono">
                {arch.comparison.baselineRevision.slice(0, 8)} · +
                {arch.comparison.addedNodes.length} ~{arch.comparison.modifiedNodes.length} −
                {arch.comparison.removedNodes.length}
              </summary>
              <div className="absolute start-0 top-6 z-30 max-h-80 w-96 overflow-y-auto rounded-lg border bg-background p-2 shadow-lg">
                {(
                  [
                    ["+", arch.comparison.addedNodes],
                    ["~", arch.comparison.modifiedNodes],
                    ["−", arch.comparison.removedNodes],
                  ] as const
                ).map(([sign, list]) =>
                  list.map((n) => (
                    <button
                      className="block w-full truncate px-2 py-1 text-start font-mono hover:bg-muted"
                      type="button"
                      key={sign + n.id}
                      onClick={() =>
                        sign === "−" || !n.source
                          ? open({ kind: "diff" })
                          : open({
                              kind: "source",
                              source: { path: n.source.path, line: n.source.startLine, cwd },
                              threadId,
                            })
                      }
                    >
                      {sign} {n.path} {n.kind === "symbol" ? n.name : ""}
                    </button>
                  )),
                )}
                {(
                  [
                    ["+", arch.comparison.addedEdges],
                    ["~", arch.comparison.modifiedEdges],
                    ["−", arch.comparison.removedEdges],
                  ] as const
                ).map(([sign, list]) =>
                  list
                    .filter((e) => e.kind !== "contains")
                    .map((e) => (
                      <p key={sign + e.id} className="px-2 py-1 font-mono break-all">
                        {sign} {e.source} → {e.target}
                      </p>
                    )),
                )}
              </div>
            </details>
          ) : null}
          {arch.busy ? <T>Analyzing project architecture…</T> : null}
          {arch.error || arch.failed ? (
            <span role="alert">{arch.error ?? gt("Refresh failed")}</span>
          ) : null}
          {arch.coverage?.limited || arch.truncated ? <T>Partial results</T> : null}
          {detail?.source ? (
            <Button
              size="xs"
              variant="outline"
              onClick={() =>
                open({
                  kind: "source",
                  threadId,
                  source: { path: detail.source!.path, line: detail.source!.startLine, cwd },
                })
              }
            >
              {gt("Open file")}
            </Button>
          ) : null}
          {detail?.path && stageDraft.allowed("artifact") && detail.kind === "file" ? (
            <Button
              size="xs"
              variant="outline"
              onClick={() => newItem("artifact", detail.path ?? "")}
            >
              {gt("Design")}
            </Button>
          ) : null}
          {detail?.path && stageDraft.allowed("task") && detail.kind === "file" ? (
            <Button size="xs" variant="outline" onClick={() => newItem("task", detail.path ?? "")}>
              {gt("Add task")}
            </Button>
          ) : null}
          <Button
            size="xs"
            variant="ghost"
            disabled={arch.busy || !arch.canRefresh}
            onClick={() => void arch.refresh()}
          >
            <RefreshCwIcon />
            {gt("Refresh")}
          </Button>
        </div>
      ) : null}
      <div data-stage-space="" className="relative flex min-h-0 flex-1">
        {outline ? (
          <div className="z-10 flex w-64 shrink-0 flex-col gap-1 overflow-y-auto border-r bg-background p-2">
            {visuals.map((v) => (
              <button
                key={v.id}
                type="button"
                className="cursor-pointer rounded-md px-2 py-1.5 text-left text-sm hover:bg-muted"
                onClick={() => {
                  select(v.id);
                  void flow.current?.fitView({ nodes: [{ id: v.id }], maxZoom: 1, padding: 0.2 });
                }}
              >
                {v.label}
              </button>
            ))}
          </div>
        ) : null}
        <div className="relative min-w-0 flex-1">
          <StageCanvas
            key={viewKey}
            entries={visuals}
            edges={connections}
            proposed={added}
            edgePreview={edgePreview}
            focusTarget={target}
            layout={layout}
            onChange={change}
            selected={selected}
            onSelect={select}
            flowRef={flow}
            arrange={arrange}
            onConnect={dependency}
            onActivate={(id) => {
              const n = nodes.find((x) => x.id === id);
              if (n) activate(n);
            }}
            onClose={(id) => {
              change({ tools: layout.tools.filter((t) => toolKey(t) !== id) });
              select(null);
            }}
          />
          {selectedCodeEdges.length > 0 ? (
            <div className="absolute start-3 top-3 z-10 max-h-56 max-w-80 overflow-auto rounded-lg border bg-background p-2 text-xs shadow-md">
              {selectedCodeEdges.map((e) => (
                <button
                  type="button"
                  key={e.id}
                  className="block w-full cursor-pointer rounded-md px-2 py-1 text-left hover:bg-muted"
                  aria-description={e.provenance}
                  onClick={() => {
                    if (e.sourceRef)
                      open({
                        kind: "source",
                        threadId,
                        source: { path: e.sourceRef.path, line: e.sourceRef.startLine, cwd },
                      });
                    else select(e.source === selected ? e.target : e.source);
                  }}
                >
                  {arch.graph.nodes.find((n) => n.id === e.source)?.label ?? e.source} →{" "}
                  {arch.graph.nodes.find((n) => n.id === e.target)?.label ?? e.target}
                  <span className="block text-muted-foreground">
                    {e.kind} · {e.confidence}
                  </span>
                </button>
              ))}
            </div>
          ) : null}
          {warning ? (
            <button
              type="button"
              className="absolute inset-x-5 top-3 z-10 rounded-lg border bg-background p-3 text-sm"
              onClick={() => setWarning(null)}
            >
              {warning}
            </button>
          ) : null}
          {query && !page.items.length ? (
            <div className="pointer-events-none absolute inset-x-0 top-8 text-center text-sm">
              <T>No results</T>
            </div>
          ) : null}
          <div className="absolute bottom-6 left-1/2 z-10 flex max-w-[80%] -translate-x-1/2 flex-wrap items-center justify-center gap-1 rounded-xl border bg-background p-1.5 shadow-md">
            {impact.length && !editing ? (
              <details className="relative text-xs">
                <summary className="cursor-pointer px-2">
                  {gt("Affected work")} · {impact.length}
                </summary>
                <div className="absolute bottom-8 start-0 z-20 max-h-56 w-64 overflow-auto rounded-lg border bg-background p-2 shadow-md">
                  {impact.map((n) => (
                    <button
                      type="button"
                      key={n.id}
                      className="block w-full truncate rounded px-2 py-1 text-left hover:bg-muted"
                      onClick={() => {
                        select(n.id);
                        if (visuals.some((v) => v.id === n.id))
                          void flow.current?.fitView({
                            nodes: [{ id: n.id }],
                            padding: 0.2,
                            maxZoom: 1,
                          });
                      }}
                    >
                      {categories[n.kind]} · {n.label}
                    </button>
                  ))}
                </div>
              </details>
            ) : null}
            {proposal ? (
              <>
                <span className="px-2 text-xs">
                  {proposal.a.label} → {proposal.b.label}
                </span>
                <Button
                  size="xs"
                  onClick={() => {
                    stageDraft.connect(proposal.a, proposal.b, proposal.remove);
                    setProposal(null);
                  }}
                >
                  {proposal.remove ? gt("Remove dependency") : gt("Add dependency")}
                </Button>
                <Button size="xs" variant="ghost" onClick={() => setProposal(null)}>
                  {gt("Cancel")}
                </Button>
              </>
            ) : editing ? (
              <form
                className="flex flex-wrap items-center gap-2 p-1"
                onSubmit={(event) => {
                  event.preventDefault();
                  stageDraft.edit(editing.kind, editing.label, editing.ref, editing.path.trim());
                  setEditing(null);
                  if (codeMode) moveScope(null);
                }}
              >
                <input
                  aria-label={categories[editing.kind]}
                  placeholder={categories[editing.kind]}
                  value={editing.label}
                  onChange={(e) => setEditing({ ...editing, label: e.target.value })}
                  className="rounded-md border bg-background p-1.5 text-sm"
                  required
                />
                {editing.kind === "task" && !editing.ref ? (
                  <input
                    aria-label={gt("File path")}
                    placeholder={gt("File path")}
                    className="rounded-md border bg-background p-1.5 text-sm"
                    value={editing.path}
                    onChange={(e) => setEditing({ ...editing, path: e.target.value })}
                    required
                  />
                ) : null}
                <Button
                  size="xs"
                  type="submit"
                  disabled={
                    !editing.label.trim() ||
                    (editing.kind === "task" &&
                      !editing.ref &&
                      !isSafeWorkflowBoardNonGitPath(editing.path))
                  }
                >
                  {gt("Apply")}
                </Button>
                <Button
                  size="icon-xs"
                  variant="ghost"
                  type="button"
                  aria-label={gt("Cancel")}
                  onClick={() => setEditing(null)}
                >
                  <XIcon />
                </Button>
              </form>
            ) : (
              <>
                {!codeMode &&
                  (["criterion", "task", "artifact"] as const)
                    .filter(stageDraft.allowed)
                    .map((kind) => (
                      <Button key={kind} size="xs" variant="ghost" onClick={() => newItem(kind)}>
                        <PlusIcon />
                        {categories[kind]}
                      </Button>
                    ))}
                {selectedNode &&
                selectedNode.kind !== "code" &&
                stageDraft.allowed(selectedNode.kind) ? (
                  <Button
                    size="xs"
                    variant="ghost"
                    onClick={() =>
                      setEditing({
                        kind: selectedNode.kind,
                        label: selectedNode.label,
                        ref: selectedNode.ref,
                        path: "",
                      })
                    }
                  >
                    <PencilIcon />
                    {gt("Edit")}
                  </Button>
                ) : null}
                {work ? (
                  <Button
                    size="xs"
                    variant="outline"
                    onClick={() =>
                      open({
                        kind:
                          stage === "plan"
                            ? stageDraft.plan
                              ? "feature"
                              : "design"
                            : stageDraft.spec
                              ? "feature"
                              : "product",
                      })
                    }
                  >
                    {gt("Review draft")}
                  </Button>
                ) : null}
                {stageDraft.undo ? (
                  <Button
                    size="icon-xs"
                    variant="ghost"
                    aria-label={gt("Undo")}
                    onClick={stageDraft.undo}
                  >
                    <Undo2Icon />
                  </Button>
                ) : null}
                {page.more ? (
                  <Button size="xs" variant="outline" onClick={() => setLimit(limit + 100)}>
                    {gt("Show more")}
                  </Button>
                ) : null}
                <Button
                  size="xs"
                  variant="ghost"
                  onClick={() => {
                    if (toolsVisible) select(null);
                    void flow.current?.fitView({ padding: 0.18, maxZoom: 1 });
                  }}
                >
                  {gt("Fit view")}
                </Button>
              </>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
