import { useAtomValue } from "@effect/atom-react";
import type { EnvironmentServerConfig } from "@legioncode/client-runtime/connection";
import {
  isProjectWorkflowBoardEnabled,
  workflowBoardErrorMessage,
  workflowBoardStageLabel,
} from "@legioncode/client-runtime/workflow-board";
import {
  PositiveInt,
  type EnvironmentId,
  type ProjectId,
  type ThreadId,
  type WorkflowCardDetail,
} from "@legioncode/contracts";
import { Link } from "@tanstack/react-router";
import * as Cause from "effect/Cause";
import { ChevronDownIcon } from "lucide-react";
import { T, useGT, useMessages, Var } from "gt-react";
import { useState } from "react";

import { requestConfirmDialog } from "../../confirmDialog";
import { useEnvironmentQuery } from "../../state/query";
import { useAtomCommand } from "../../state/use-atom-command";
import { workflowBoard } from "../../state/workflowBoard";
import { Badge } from "../ui/badge";
import { Button } from "../ui/button";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "../ui/collapsible";
import { formatArgvTokens } from "../workflow-board/workflowBoard.logic";
import {
  chatFeatureCard,
  chatFeatureView,
  endedWithoutDraft,
  isOutdatedApproval,
  planApprovalInput,
  specApprovalInput,
  type ChatFeatureFailure,
} from "./chatFeature.logic";

interface ChatFeatureProps {
  readonly environmentId: EnvironmentId;
  readonly projectId: ProjectId;
  readonly threadId: ThreadId;
  readonly planningChat: boolean;
  readonly working: boolean;
  readonly lastTurnEndedAt: string | null;
  readonly onAskForChanges: () => void;
}

/** The feature this chat is planning, read from the board rather than from the messages. */
export function ChatFeaturePanel({
  serverConfig,
  ...props
}: ChatFeatureProps & { readonly serverConfig: EnvironmentServerConfig | null }) {
  const { environmentId, projectId, threadId } = props;
  const canRead = useAtomValue(workflowBoard.readPermissionAtom(environmentId));
  const enabled =
    canRead &&
    isProjectWorkflowBoardEnabled({
      settings: serverConfig?.settings,
      capabilities: serverConfig?.environment.capabilities,
    });
  const board = useEnvironmentQuery(
    enabled ? workflowBoard.boardSnapshot({ environmentId, input: { projectId } }) : null,
  );
  const linked = board.data ? chatFeatureCard(board.data.cards, threadId) : null;
  const detail = useEnvironmentQuery(
    linked
      ? workflowBoard.cardDetail({ environmentId, input: { cardId: linked.cardId, projectId } })
      : null,
  );
  if (linked === null || detail.data?.cardId !== linked.cardId) return null;
  return <ChatFeature key={linked.cardId} card={detail.data} {...props} />;
}

function ChatFeature({
  card,
  environmentId,
  projectId,
  threadId,
  planningChat,
  working,
  lastTurnEndedAt,
  onAskForChanges,
}: ChatFeatureProps & { readonly card: WorkflowCardDetail }) {
  const gt = useGT();
  const messages = useMessages();
  const view = chatFeatureView(card, threadId);
  const [openPhase, setOpenPhase] = useState<{ phase: string; open: boolean } | null>(null);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const canApproveSpec = useAtomValue(workflowBoard.approveSpec.permissionAtom(environmentId));
  const canApprovePlan = useAtomValue(workflowBoard.approvePlan.permissionAtom(environmentId));
  const canStart = useAtomValue(workflowBoard.startStage.permissionAtom(environmentId));
  const canUnlink = useAtomValue(workflowBoard.unlinkChat.permissionAtom(environmentId));
  const approveSpec = useAtomCommand(workflowBoard.approveSpec, { reportFailure: false });
  const approvePlan = useAtomCommand(workflowBoard.approvePlan, { reportFailure: false });
  const startStage = useAtomCommand(workflowBoard.startStage, { reportFailure: false });
  const unlinkChat = useAtomCommand(workflowBoard.unlinkChat, { reportFailure: false });

  const open = openPhase?.phase === view.phase ? openPhase.open : view.phase !== "board";
  const isSpec = view.phase === "spec";
  const canOperate = isSpec ? canApproveSpec : canApprovePlan;

  async function run(
    action: () => Promise<
      | { readonly _tag: "Success" }
      | { readonly _tag: "Failure"; readonly cause: Cause.Cause<unknown> }
    >,
  ) {
    if (pending) return;
    setPending(true);
    setError(null);
    const result = await action();
    if (result._tag === "Failure") {
      const failure = Cause.squash(result.cause);
      setError(
        isOutdatedApproval(failure)
          ? gt("This feature changed. Check the new version, then try again.")
          : (workflowBoardErrorMessage(failure, messages) ?? gt("Could not update the feature.")),
      );
    }
    setPending(false);
  }

  const draft = () =>
    run(() =>
      startStage({
        environmentId,
        input: {
          cardId: card.cardId,
          expectedRevision: PositiveInt.make(card.revision),
          stage: isSpec ? "spec" : "plan",
        },
      }),
    );
  const approve = () =>
    run(() =>
      isSpec
        ? approveSpec({ environmentId, input: specApprovalInput(card) })
        : approvePlan({ environmentId, input: planApprovalInput(card) }),
    );
  const unlink = async () => {
    const confirmed = await requestConfirmDialog(
      gt(
        "Stop planning this feature in this chat? The card and its drafts stay on the board. You cannot link it back to this chat.",
      ),
    );
    if (!confirmed) return;
    await run(() =>
      unlinkChat({
        environmentId,
        input: { cardId: card.cardId, expectedRevision: PositiveInt.make(card.revision) },
      }),
    );
  };

  const stoppedWithoutDraft = endedWithoutDraft(view, lastTurnEndedAt, working);
  const canDraftHere =
    planningChat && canStart && (view.draftingIn === null || stoppedWithoutDraft);
  const tryAgain = view.failure !== null || stoppedWithoutDraft;
  return (
    <Collapsible
      open={open}
      onOpenChange={(next) => setOpenPhase({ phase: view.phase, open: next })}
      render={<section aria-label={gt("Feature: {title}", { title: card.title })} />}
      className="mb-2 rounded-lg border bg-background text-sm"
    >
      <div className="flex items-center gap-2 px-3 py-2">
        <CollapsibleTrigger className="flex min-w-0 flex-1 items-center gap-2 text-left">
          <ChevronDownIcon
            aria-hidden
            className={open ? "size-4 shrink-0" : "size-4 shrink-0 -rotate-90"}
          />
          <span className="truncate font-medium">{card.title}</span>
          <Badge variant="secondary">{workflowBoardStageLabel(card.stage, messages)}</Badge>
        </CollapsibleTrigger>
        <Button
          size="xs"
          variant="ghost"
          render={
            <Link
              to="/projects/$projectKey/board"
              params={{ projectKey: projectId }}
              search={{ env: environmentId, projectId, card: card.cardId }}
            />
          }
        >
          <T>Open on the board</T>
        </Button>
      </div>
      <CollapsiblePanel animate={false}>
        <div className="grid gap-3 border-t px-3 py-3">
          <div className="max-h-64 overflow-auto">
            {isSpec ? (
              <SpecSummary card={card} drafted={view.drafted} />
            ) : view.phase === "plan" && !view.drafted ? (
              <p className="text-muted-foreground">
                {view.draftingIn === null && view.failure === null ? (
                  <T>The spec is approved. Next, draft the plan.</T>
                ) : (
                  <T>The plan has no tasks yet.</T>
                )}
              </p>
            ) : (
              <PlanSummary tasks={view.tasks} checks={view.checks} />
            )}
          </div>
          {view.questions.length > 0 ? (
            <div>
              <p className="font-medium">
                <T>Unresolved questions</T>
              </p>
              <ul className="list-disc pl-5">
                {view.questions.map((question) => (
                  <li key={question}>{question}</li>
                ))}
              </ul>
            </div>
          ) : null}
          {error !== null ? (
            <p role="alert" className="text-destructive">
              {error}
            </p>
          ) : null}
          {view.phase === "board" ? (
            <p className="text-muted-foreground">
              <T>The plan is approved. Run, review, and ship the feature on the board.</T>
            </p>
          ) : (
            <>
              {view.failure !== null ? (
                <DraftFailure isSpec={isSpec} drafted={view.drafted} failure={view.failure} />
              ) : stoppedWithoutDraft ? (
                <p role="status" className="text-muted-foreground">
                  {isSpec ? (
                    <T>
                      The agent stopped without saving a spec. Answer its questions in the chat, or
                      try again.
                    </T>
                  ) : (
                    <T>
                      The agent stopped without saving a plan. Answer its questions in the chat, or
                      try again.
                    </T>
                  )}
                </p>
              ) : null}
              {view.draftingIn === "board" ? (
                <p className="text-muted-foreground">
                  <T>This stage is being drafted in its own thread. Open the board to follow it.</T>
                </p>
              ) : !planningChat && view.draftingIn === null ? (
                <p className="text-muted-foreground">
                  <T>Only a Codex or Claude chat can draft here. Continue on the board.</T>
                </p>
              ) : view.drafted && !view.canApprove ? (
                <p className="text-muted-foreground">
                  <T>This draft is not complete enough to approve yet.</T>
                </p>
              ) : null}
              <div className="flex flex-wrap items-center gap-2">
                {view.drafted && canOperate ? (
                  <Button
                    size="sm"
                    disabled={!view.canApprove || working || pending}
                    onClick={() => void approve()}
                  >
                    {isSpec ? <T>Approve spec</T> : <T>Approve plan</T>}
                  </Button>
                ) : null}
                {canDraftHere ? (
                  <Button
                    size="sm"
                    variant={view.drafted ? "outline" : "default"}
                    disabled={working || pending}
                    onClick={() => void draft()}
                  >
                    {tryAgain ? (
                      <T>Try again</T>
                    ) : isSpec ? (
                      <T>Draft the spec</T>
                    ) : (
                      <T>Draft the plan</T>
                    )}
                  </Button>
                ) : null}
                {view.drafted && view.draftingIn === "chat" && canOperate ? (
                  <Button size="sm" variant="outline" onClick={onAskForChanges}>
                    <T>Ask for changes</T>
                  </Button>
                ) : null}
                {canUnlink ? (
                  <Button
                    size="sm"
                    variant="ghost-muted"
                    disabled={working || pending}
                    onClick={() => void unlink()}
                  >
                    <T>Unlink from this chat</T>
                  </Button>
                ) : null}
              </div>
              {view.drafted ? (
                <p className="text-xs text-muted-foreground">
                  <T>Design notes and other details are on the board.</T>
                </p>
              ) : null}
              {working && view.drafted ? (
                <p className="text-xs text-muted-foreground">
                  <T>You can approve when the agent finishes its reply.</T>
                </p>
              ) : null}
            </>
          )}
        </div>
      </CollapsiblePanel>
    </Collapsible>
  );
}

function DraftFailure({
  isSpec,
  drafted,
  failure,
}: {
  readonly isSpec: boolean;
  readonly drafted: boolean;
  readonly failure: ChatFeatureFailure;
}) {
  return (
    <div role="status" className="grid gap-1">
      <p className="text-destructive">
        {drafted ? (
          failure.usageLimit ? (
            <T>
              The last reply stopped because you reached your usage limit. The draft above is still
              saved.
            </T>
          ) : (
            <T>The last reply stopped because of an error. The draft above is still saved.</T>
          )
        ) : failure.usageLimit ? (
          isSpec ? (
            <T>The spec was not drafted because you reached your usage limit.</T>
          ) : (
            <T>The plan was not drafted because you reached your usage limit.</T>
          )
        ) : isSpec ? (
          <T>The spec draft stopped because of an error.</T>
        ) : (
          <T>The plan draft stopped because of an error.</T>
        )}
      </p>
      {failure.retryAt !== null ? (
        <p>
          <T>
            The provider says to try again at <Var>{failure.retryAt}</Var>.
          </T>
        </p>
      ) : failure.message !== null ? (
        <p className="break-words text-muted-foreground">{failure.message}</p>
      ) : null}
    </div>
  );
}

function SpecSummary({
  card,
  drafted,
}: {
  readonly card: WorkflowCardDetail;
  readonly drafted: boolean;
}) {
  return (
    <div className="grid gap-2">
      <p className="whitespace-pre-wrap break-words">{card.spec.brief}</p>
      <p className="font-medium">
        <T>Acceptance criteria</T>
      </p>
      {drafted ? (
        <ul className="list-disc pl-5">
          {card.spec.acceptanceCriteria.map((criterion) => (
            <li key={criterion.id}>
              {criterion.text}
              {criterion.notApplicableWhen ? (
                <span className="block break-words text-xs text-muted-foreground">
                  <T>Not applicable when</T>: {criterion.notApplicableWhen}
                </span>
              ) : null}
            </li>
          ))}
        </ul>
      ) : (
        <p className="text-muted-foreground">
          <T>None yet.</T>
        </p>
      )}
      {card.spec.constraints.length > 0 ? (
        <>
          <p className="font-medium">
            <T>Constraints</T>
          </p>
          <ul className="list-disc pl-5">
            {card.spec.constraints.map((constraint) => (
              <li key={constraint} className="break-words">
                {constraint}
              </li>
            ))}
          </ul>
        </>
      ) : null}
      {card.spec.sourceRefs.length > 0 ? (
        <>
          <p className="font-medium">
            <T>Source references</T>
          </p>
          <ul className="list-disc pl-5">
            {card.spec.sourceRefs.map((source) => (
              <li key={source} className="break-words font-mono text-xs">
                {source}
              </li>
            ))}
          </ul>
        </>
      ) : null}
    </div>
  );
}

function PlanSummary({
  tasks,
  checks,
}: Pick<ReturnType<typeof chatFeatureView>, "tasks" | "checks">) {
  return (
    <div className="grid gap-2">
      <p className="font-medium">
        <T>Tasks</T>
      </p>
      <ol className="list-decimal pl-5">
        {tasks.map((task) => (
          <li key={task.taskId}>
            {task.title}
            <span className="block break-words font-mono text-xs text-muted-foreground">
              {task.filesAllowed.join(", ")}
            </span>
            {task.filesForbidden?.length ? (
              <span className="block break-words font-mono text-xs text-muted-foreground">
                <T>
                  Forbidden files: <Var>{task.filesForbidden.join(", ")}</Var>
                </T>
              </span>
            ) : null}
            {task.verificationCommands?.map((argv) => (
              <code
                key={formatArgvTokens(argv)}
                className="block break-words text-xs text-muted-foreground"
              >
                $ {formatArgvTokens(argv)}
              </code>
            ))}
          </li>
        ))}
      </ol>
      {checks.length > 0 ? (
        <>
          <p className="font-medium">
            <T>Checks</T>
          </p>
          <ul className="list-disc pl-5">
            {checks.map((check) => (
              <li key={check.id} className="break-words font-mono text-xs">
                {formatArgvTokens(check.argv)}
              </li>
            ))}
          </ul>
        </>
      ) : null}
    </div>
  );
}
