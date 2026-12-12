import { useAtomValue } from "@effect/atom-react";
import { createTileAssistantEnvironmentAtoms } from "@legioncode/client-runtime/state/tileAssistant";
import {
  WORKFLOW_BOARD_STAGES,
  workflowBoardStageLabel,
} from "@legioncode/client-runtime/workflow-board";
import type {
  ModelSelection,
  TileRef,
  TileProposal,
  WorkflowBoardStage,
} from "@legioncode/contracts";
import { resolveProjectSettings } from "@legioncode/shared/projectSettings";
import { T, useGT, useMessages, Var } from "gt-react";
import { BotIcon, Maximize2Icon, Minimize2Icon, XIcon, ArrowRightIcon } from "lucide-react";
import { useRef, useState, useEffect, useEffectEvent } from "react";
import { connectionAtomRuntime } from "../../../connection/runtime";
import { randomUUID } from "../../../lib/utils";
import { formatEnvironmentQueryError } from "../../../state/query";
import { useAtomCommand } from "../../../state/use-atom-command";
import { useTextGenerationTargets } from "../../../textGenerators";
import { Button } from "../../ui/button";
import { Textarea } from "../../ui/textarea";
import type { StageWorkspaceProps } from "./StageWorkspace";
import { boardToolInventory } from "./stageCanvas.logic";
import { tileDestination } from "./tilePreview.logic";
import { useTileDrafts } from "./tileDrafts";

const rpc = createTileAssistantEnvironmentAtoms(connectionAtomRuntime);
interface Question {
  tile: TileRef;
  label: string;
  stage: WorkflowBoardStage;
  messages: readonly { id: string; text: string; reply: string }[];
  answer?: TileProposal;
  selection?: ModelSelection;
  fingerprint?: string;
  openTools?: ReturnType<typeof boardToolInventory>;
  text: string;
  error?: string | undefined;
}
export function useTileAssistant(props: StageWorkspaceProps) {
  const { environmentId, projectId } = props;
  const drafts = useTileDrafts(environmentId, projectId);
  const allowed = useAtomValue(rpc.propose.permissionAtom(environmentId));
  const enabled = props.assistantEnabled && allowed;
  const propose = useAtomCommand(rpc.propose, { reportFailure: false });
  const validate = useAtomCommand(rpc.validate, { reportFailure: false });
  const cancel = useAtomCommand(rpc.cancel, { reportFailure: false });
  const [question, setQuestion] = useState<Question | null>(null);
  const [review, setReview] = useState(false);
  const [busy, setBusy] = useState<"generate" | "apply" | null>(null);
  const [destination, visit] = useState<ReturnType<typeof tileDestination> | null>(null);
  const [backlog, setBacklog] = useState<Record<string, Question>>({});
  const active = useRef<string | null>(null);
  const gt = useGT();
  const messages = useMessages();
  const keyOf = (q: Pick<Question, "tile" | "stage">) => JSON.stringify([q.stage, q.tile]);
  function stop() {
    const requestId = active.current;
    if (requestId) void cancel({ environmentId, input: { projectId, requestId } });
    active.current = null;
    setBusy(null);
  }
  const cancelActive = useEffectEvent(() => {
    if (active.current)
      void cancel({ environmentId, input: { projectId, requestId: active.current } });
    active.current = null;
  });
  // oxlint-disable-next-line legioncode/no-unreasoned-state-sync -- cancel the native subprocess when leaving this project
  useEffect(() => () => cancelActive(), []);
  function ask(tile: TileRef, label: string) {
    const next = { tile, label, stage: props.stage, text: "", messages: [] };
    if (question && keyOf(next) === keyOf(question)) {
      document.getElementById("tile-question")?.focus();
      return;
    }
    stop();
    visit(null);
    if (question) setBacklog({ ...backlog, [keyOf(question)]: question });
    setQuestion(backlog[keyOf(next)] ?? next);
  }
  function dismiss() {
    stop();
    if (question) {
      const next = { ...backlog };
      delete next[keyOf(question)];
      setBacklog(next);
    }
    setQuestion(null);
    visit(null);
  }
  function update(patch: Partial<Question>) {
    setQuestion((q) => (q ? { ...q, ...patch } : null));
  }
  async function submit(selection: ModelSelection) {
    if (!enabled || !question || active.current || !question.text.trim()) return;
    const requestId = randomUUID();
    active.current = requestId;
    setBusy("generate");
    const { stage, tile, label, answer } = question;
    const history = [...question.messages.map((m) => m.text), question.text.trim()];
    update({ selection, error: undefined });
    const fingerprint = JSON.stringify(drafts.drafts);
    const openTools = boardToolInventory(
      environmentId,
      projectId,
      WORKFLOW_BOARD_STAGES,
      props.cards,
    );
    const result = await propose({
      environmentId,
      input: {
        projectId,
        requestId,
        stage,
        tile,
        label,
        modelSelection: selection,
        messages: history,
        drafts: { ...drafts.drafts, openTools },
        ...(answer ? { previous: answer } : {}),
      },
    });
    if (active.current !== requestId) return;
    active.current = null;
    setBusy(null);
    if (result._tag === "Failure") {
      update({ error: formatEnvironmentQueryError(result.cause, messages) });
      return;
    }
    update({
      messages: [
        ...question.messages,
        { id: requestId, text: question.text.trim(), reply: result.value.summary },
      ],
      answer: result.value,
      fingerprint,
      openTools,
      text: "",
    });
  }
  async function apply() {
    if (!enabled || !question?.answer || active.current) return;
    const { stage, tile, label, answer, fingerprint } = question;
    if (fingerprint !== JSON.stringify(drafts.drafts)) {
      update({ error: gt("Drafts changed. Refine the proposal before applying it.") });
      return;
    }
    const requestId = randomUUID();
    active.current = requestId;
    setBusy("apply");
    const result = await validate({
      environmentId,
      input: {
        projectId,
        requestId,
        stage,
        tile,
        label,
        proposal: answer,
        drafts: { ...drafts.drafts, openTools: question.openTools },
      },
    });
    if (active.current !== requestId) return;
    active.current = null;
    setBusy(null);
    if (result._tag === "Failure") {
      update({ error: formatEnvironmentQueryError(result.cause, messages) });
      return;
    }
    const error = drafts.apply(answer, result.value, fingerprint);
    if (error) {
      update({
        error:
          error === "stale_draft"
            ? gt("Drafts changed. Refine the proposal before applying it.")
            : gt("These changes conflict with the current draft or workflow. Refine the proposal."),
      });
      return;
    }
    dismiss();
    if (answer.operations.some((op) => op.op === "create" && op.target.kind === "feature"))
      setReview(true);
  }
  function navigate(dest: ReturnType<typeof tileDestination>) {
    visit({ ...dest });
    props.onFocus(dest.stage, props.cards.find((c) => c.cardId === dest.cardId)?.cardId ?? null);
  }
  return {
    enabled,
    question: enabled ? question : null,
    ask,
    stop,
    dismiss,
    update,
    busy,
    submit,
    apply,
    review,
    setReview,
    drafts,
    destination,
    navigate,
  };
}
export type Assistant = ReturnType<typeof useTileAssistant>;

export function useTileCategories() {
  const gt = useGT();
  return {
    release: gt("Verification & Release"),
    feature: gt("Feature"),
    capability: gt("Capability"),
    journey: gt("Journey"),
    requirement: gt("Requirement"),
    decision: gt("Decision"),
    criterion: gt("Acceptance criterion"),
    artifact: gt("Design"),
    agent: gt("Agent"),
    file: gt("File"),
    task: gt("Task"),
    check: gt("Check"),
    finding: gt("Finding"),
    code: gt("Architecture"),
  };
}

export function TileAssistantPanel({
  workspace,
  assistant,
  question: q,
}: {
  workspace: StageWorkspaceProps;
  assistant: Assistant;
  question: Question;
}) {
  const gt = useGT();
  const messages = useMessages();
  const [wide, expand] = useState(false);
  const { environmentId, projectId, providers, settings } = workspace;
  const selection =
    q.selection ??
    resolveProjectSettings(settings, projectId).settings.textGenerationModelSelection;
  const { entries } = useTextGenerationTargets({
    environmentId,
    projectId,
    settings,
    providers: providers.filter((p) => p.supportsTextGeneration !== false),
    selections: [selection],
  });
  const available = entries.filter((e) => e.enabled && e.isAvailable);
  const current = available.find((e) => e.instanceId === selection.instanceId);
  const models = current?.models.filter((m) => m.supportsTextGeneration !== false) ?? [];
  const supported =
    current &&
    current.models.every((m) => m.slug !== selection.model || m.supportsTextGeneration !== false);
  const categories: Record<string, string> = useTileCategories();
  const fields: Record<string, React.ReactNode> = {
    title: <T>Title</T>,
    brief: gt("Description"),
    text: gt("Acceptance criterion"),
    statement: gt("Statement"),
    outcome: gt("Observable outcome"),
    actor: gt("Actor"),
    trigger: gt("Starting condition"),
    steps: gt("Steps"),
    successfulOutcome: gt("Successful outcome"),
    failurePaths: gt("Failure and recovery paths"),
    capabilityIds: <T>Capabilities</T>,
    capabilityId: gt("Capability"),
    expectedObservation: gt("Expected observation"),
    kind: gt("Artifact kind"),
    content: gt("Artifact content"),
    requirementIds: gt("Requirements"),
    sourceRefs: gt("Source references"),
    filesAllowed: gt("Scope"),
    testingMethod: gt("Testing approach"),
    testingIntent: gt("What this check verifies"),
  };
  function formatValue(value: unknown): string {
    if (typeof value === "string") return value;
    if (Array.isArray(value)) return value.map(formatValue).join("\n") || gt("None");
    if (value && typeof value === "object") return Object.values(value).map(formatValue).join("\n");
    return String(value);
  }
  const answer = q.answer;
  const busy = !!assistant.busy;
  const verb = {
    create: gt("Create"),
    edit: gt("Edit"),
    connect: gt("Connect"),
    disconnect: gt("Disconnect"),
  };
  return (
    <aside
      data-tile-assistant=""
      data-expanded={wide}
      aria-label={gt("Ask AI")}
      className="flex min-h-0 shrink-0 flex-col border-l bg-background text-sm"
    >
      <div className="flex items-center gap-2 border-b p-3">
        <BotIcon className="size-4 shrink-0 text-primary" />
        <div className="min-w-0 flex-1">
          <h3 className="font-semibold">
            <T>Ask AI</T>
          </h3>
          <div className="truncate text-xs text-muted-foreground">
            {workflowBoardStageLabel(q.stage, messages)} · {q.label}
          </div>
        </div>
        <Button
          variant="ghost"
          size="icon-xs"
          aria-label={wide ? gt("Collapse") : gt("Expand")}
          onClick={() => expand(!wide)}
        >
          {wide ? <Minimize2Icon /> : <Maximize2Icon />}
        </Button>
        <Button
          variant="ghost"
          size="icon-xs"
          aria-label={gt("Discard")}
          onClick={assistant.dismiss}
        >
          <XIcon />
        </Button>
      </div>
      <div className="min-h-0 flex-1 space-y-3 overflow-y-auto p-3 break-words">
        {q.messages.length > 0 ? (
          <details>
            <summary className="cursor-pointer text-xs text-muted-foreground">
              <T>Previous requests</T>
            </summary>
            {q.messages.map(({ text, id, reply }) => (
              <p key={id} className="my-2 rounded-md bg-muted p-2 whitespace-pre-wrap">
                {text}
                <span className="mt-1 block text-xs text-muted-foreground">{reply}</span>
              </p>
            ))}
          </details>
        ) : null}
        {answer ? (
          <div className="space-y-3">
            <p className="text-xs text-muted-foreground">
              <T>
                <Var>{answer.nodeCount}</Var> nodes · <Var>{answer.edgeCount}</Var> links ·{" "}
                <Var>{answer.isolatedCount}</Var> unconnected
              </T>
            </p>
            <p className="whitespace-pre-wrap">{answer.summary}</p>
            {answer.limitations.map((note) => (
              <p key={note} className="text-xs text-muted-foreground">
                {note}
              </p>
            ))}
            {answer.operations.map((op) => {
              const dest = tileDestination(op);
              return (
                <div key={JSON.stringify(op)} className="space-y-1 rounded-lg border p-2">
                  <button
                    type="button"
                    className="flex w-full cursor-pointer items-center justify-between gap-2 text-left font-medium hover:underline"
                    onClick={() => assistant.navigate(dest)}
                  >
                    <span>
                      {verb[op.op]} · {categories[op.target.kind] ?? op.target.kind}
                    </span>
                    <span className="rounded bg-muted px-1.5 py-0.5 text-xs">
                      {workflowBoardStageLabel(dest.stage, messages)}
                    </span>
                  </button>
                  <div className="flex flex-wrap items-center gap-1 text-xs text-muted-foreground">
                    {dest.cardId ? (
                      <span>
                        {workspace.cards.find((card) => card.cardId === dest.cardId)?.title ??
                          dest.cardId}{" "}
                        ·{" "}
                      </span>
                    ) : null}
                    {op.source ? (
                      <>
                        {op.source.id} <ArrowRightIcon className="size-3" />
                      </>
                    ) : null}
                    {op.target.id}
                    {op.relation ? " · " + op.relation : ""}
                  </div>
                  {op.fields
                    ? Object.entries(op.fields).map(([key, value]) => (
                        <div key={key} className="whitespace-pre-wrap">
                          <span className="text-xs font-medium text-muted-foreground">
                            {fields[key] ?? key}{" "}
                          </span>
                          {formatValue(value)}
                        </div>
                      ))
                    : null}
                  <p className="text-xs text-muted-foreground">{op.reason}</p>
                </div>
              );
            })}
            {answer.operations.length ? (
              <p className="text-xs text-muted-foreground">
                <T>
                  Applying only updates drafts. Save Spec before Plan, then review stale drafts.
                  Saving scope changes can invalidate approvals and evidence.
                </T>
              </p>
            ) : null}
          </div>
        ) : (
          <p className="text-muted-foreground">
            <T>
              Describe this tile and what it should connect to. The selected provider can see all
              stages, project drafts and relevant source excerpts.
            </T>
          </p>
        )}
      </div>
      <form
        className="max-h-[65%] space-y-2 overflow-y-auto border-t p-3"
        onSubmit={(event) => {
          event.preventDefault();
          if (supported) void assistant.submit(selection);
        }}
      >
        <div className="flex gap-2">
          <select
            aria-label={gt("Provider")}
            disabled={busy}
            value={current?.instanceId ?? ""}
            onChange={(e) => {
              const entry = available.find((item) => item.instanceId === e.target.value);
              const model = entry?.models.find((m) => m.supportsTextGeneration !== false);
              if (entry)
                assistant.update({
                  selection: { instanceId: entry.instanceId, model: model?.slug ?? "" },
                });
            }}
          >
            {!current ? (
              <option value="" disabled>
                {gt("Select provider")}
              </option>
            ) : null}
            {available.map((e) => (
              <option key={e.instanceId} value={e.instanceId}>
                {e.displayName}
              </option>
            ))}
          </select>
          <select
            aria-label={gt("Model")}
            value={selection.model}
            disabled={!current || busy}
            onChange={(e) =>
              assistant.update({
                selection: { instanceId: selection.instanceId, model: e.target.value },
              })
            }
          >
            {!models.some((m) => m.slug === selection.model) ? (
              <option value={selection.model}>{selection.model || gt("Select model")}</option>
            ) : null}
            {models.map((m) => (
              <option key={m.slug} value={m.slug}>
                {m.name}
              </option>
            ))}
          </select>
        </div>
        {!supported ? (
          <p className="text-xs text-muted-foreground">
            <T>Choose an available text generation model in Settings → Providers.</T>
          </p>
        ) : null}
        <Textarea
          id="tile-question"
          autoFocus
          rows={3}
          disabled={busy}
          maxLength={8000}
          value={q.text}
          onChange={(e) => assistant.update({ text: e.target.value })}
          placeholder={answer ? gt("Refine this proposal…") : gt("Describe this tile…")}
          aria-label={gt("Ask AI")}
          onKeyDown={(e) => {
            if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) {
              e.preventDefault();
              e.currentTarget.form?.requestSubmit();
            }
          }}
        />
        {q.error ? (
          <p role="alert" className="text-xs text-destructive">
            {q.error}
          </p>
        ) : null}
        <div className="flex flex-wrap items-center justify-end gap-2">
          {busy ? (
            <>
              <span role="status" className="mr-auto text-xs">
                <T>Working…</T>
              </span>
              <Button type="button" size="sm" variant="outline" onClick={assistant.stop}>
                {gt("Cancel")}
              </Button>
            </>
          ) : (
            <>
              <Button
                size="sm"
                type="submit"
                variant={answer?.operations.length ? "outline" : "default"}
                disabled={!supported || !selection.model || !q.text.trim()}
              >
                {q.error && q.text ? gt("Retry") : answer ? gt("Refine") : gt("Generate proposal")}
              </Button>
              {answer?.operations.length ? (
                <Button size="sm" type="button" onClick={() => void assistant.apply()}>
                  {gt("Apply to draft")}
                </Button>
              ) : null}
            </>
          )}
        </div>
      </form>
    </aside>
  );
}
