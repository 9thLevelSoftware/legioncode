import { runWithCleanup } from "../../lib/runWithCleanup";
import { useAtomValue } from "@effect/atom-react";
import {
  workflowBoardErrorMessage,
  workflowBoardLatestStageRun,
} from "@legioncode/client-runtime/workflow-board";
import type {
  EnvironmentId,
  ProjectId,
  ServerProvider,
  ThreadId,
  WorkflowCardDetail,
  WorkflowBoardStageDraftAuthorizationInput,
} from "@legioncode/contracts";
import * as Cause from "effect/Cause";
import { T, useGT, useMessages, Var } from "gt-react-native";
import { useEffect, useRef, useState } from "react";
import { View } from "react-native";
import { AppText as Text } from "../../components/ui/AppText";
import { Button } from "../../components/ui/Button";
import { Notice } from "../../components/ui/Notice";
import { useThreadShell } from "../../state/entities";
import { useEnvironmentQuery } from "../../state/query";
import { useAtomCommand } from "../../state/use-atom-command";
import { workflowBoard } from "../../state/workflowBoard";

export function WorkflowCardStageDraftAuthorization(props: {
  readonly environmentId: EnvironmentId;
  readonly projectId: ProjectId;
  readonly card: WorkflowCardDetail;
  readonly stage?: "spec" | "plan";
  readonly providers: readonly ServerProvider[];
  readonly canOpenThread: boolean;
  readonly onOpenThread: (threadId: ThreadId) => void;
}) {
  const canRead = useAtomValue(
    workflowBoard.stageDraftAuthorizationPermissionAtom(props.environmentId),
  );
  const canAuthorize = useAtomValue(
    workflowBoard.authorizeStageDraft.permissionAtom(props.environmentId),
  );
  const canRevoke = useAtomValue(
    workflowBoard.revokeStageDraftAuthorization.permissionAtom(props.environmentId),
  );
  const isPlan = props.stage === "plan";
  const run = workflowBoardLatestStageRun(props.card, props.stage ?? "spec");
  const provider = props.providers.find(
    (provider) => provider.instanceId === run?.modelSelection.instanceId,
  );
  if (
    props.card.projectId !== props.projectId ||
    run?.projectId !== props.projectId ||
    run.status !== "running" ||
    !run.threadId ||
    provider?.driver !== "codex" ||
    (isPlan &&
      (props.card.stage !== "plan" ||
        props.card.specApprovalStatus !== "valid" ||
        !props.card.specApproval ||
        !props.card.spec.specDigest))
  )
    return null;
  const baseInput = {
    projectId: props.projectId,
    cardId: props.card.cardId,
    stageRunId: run.id,
    threadId: run.threadId,
    expectedRevision: props.card.revision,
  };
  const input: WorkflowBoardStageDraftAuthorizationInput = isPlan
    ? { ...baseInput, stage: "plan", expectedSpecDigest: props.card.spec.specDigest! }
    : baseInput;
  return (
    <DraftControls
      key={JSON.stringify([
        props.environmentId,
        input,
        props.card.specApproval?.id,
        canRead,
        canAuthorize,
        canRevoke,
      ])}
      environmentId={props.environmentId}
      input={input}
      specApprovalId={isPlan ? props.card.specApproval?.id : undefined}
      canRead={canRead}
      canAuthorize={canAuthorize}
      canRevoke={canRevoke}
      canOpenThread={props.canOpenThread}
      onOpenThread={props.onOpenThread}
    />
  );
}
function DraftControls(props: {
  readonly environmentId: EnvironmentId;
  readonly input: WorkflowBoardStageDraftAuthorizationInput;
  readonly specApprovalId?: string;
  readonly canRead: boolean;
  readonly canAuthorize: boolean;
  readonly canRevoke: boolean;
  readonly canOpenThread: boolean;
  readonly onOpenThread: (threadId: ThreadId) => void;
}) {
  const isPlan = props.input.stage === "plan";
  const gt = useGT();
  const messages = useMessages();
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const inFlight = useRef(false);
  const query = useEnvironmentQuery(
    props.canRead
      ? workflowBoard.stageDraftAuthorization({
          environmentId: props.environmentId,
          input: props.input,
        })
      : null,
  );
  const threadShell = useThreadShell({
    environmentId: props.environmentId,
    threadId: props.input.threadId,
  });
  const turnState = `${threadShell?.latestRun?.runId ?? ""}:${threadShell?.runtime?.activeRunId ?? ""}`;
  const { refresh } = query;
  const shownTurnState = useRef(turnState);
  // oxlint-disable-next-line legioncode/no-unreasoned-state-sync -- An authorization ends with the thread's turn, which the server does not announce as a card change.
  useEffect(() => {
    if (shownTurnState.current === turnState) return;
    shownTurnState.current = turnState;
    refresh();
  }, [refresh, turnState]);
  const authorize = useAtomCommand(workflowBoard.authorizeStageDraft, {
    label: "workflow board authorize stage draft",
    reportFailure: false,
  });
  const revoke = useAtomCommand(workflowBoard.revokeStageDraftAuthorization, {
    label: "workflow board revoke stage draft authorization",
    reportFailure: false,
  });
  const result = query.data;
  const current =
    props.canRead &&
    query.isSuccess &&
    !query.isPending &&
    query.failure === null &&
    result?.projectId === props.input.projectId &&
    result.cardId === props.input.cardId &&
    result.stageRunId === props.input.stageRunId &&
    result.threadId === props.input.threadId &&
    (result.stage ?? "spec") === (props.input.stage ?? "spec") &&
    (!isPlan ||
      (result.specApprovalId === props.specApprovalId &&
        result.specDigest ===
          (props.input.stage === "plan" ? props.input.expectedSpecDigest : undefined)))
      ? result
      : null;
  const ready = current !== null && !pending;
  async function change(revoking: boolean) {
    if (
      !ready ||
      inFlight.current ||
      (revoking
        ? !props.canRevoke || current?.status !== "authorized"
        : !props.canAuthorize || current?.status === "authorized")
    )
      return;
    inFlight.current = true;
    setPending(true);
    setError(null);
    return runWithCleanup(
      async () => {
        const response = await (revoking ? revoke : authorize)({
          environmentId: props.environmentId,
          input: props.input,
        });
        if (response._tag === "Failure")
          setError(
            workflowBoardErrorMessage(Cause.squash(response.cause), messages) ??
              (isPlan
                ? gt("Could not change the linked Plan draft authorization.")
                : gt("Could not change the linked Spec draft authorization.")),
          );
        query.refresh();
      },
      () => {
        inFlight.current = false;
        setPending(false);
      },
    );
  }
  return (
    <View className="gap-3 rounded-2xl border border-border bg-card p-4">
      <Text textRole="headline">
        {isPlan ? <T>Plan draft authorization</T> : <T>Spec draft authorization</T>}
      </Text>
      <Text textRole="footnote">
        {isPlan ? (
          <T>
            Starting Plan lets the linked Codex thread save Plan drafts during its first turn.
            Authorize another turn here when you need one. You review and approve every change.
          </T>
        ) : (
          <T>
            Starting Spec lets the linked Codex thread save Spec drafts and challenge concerns
            during its first turn. Authorize another turn here when you need one. You review and
            approve every change.
          </T>
        )}
      </Text>
      {current?.status === "authorized" ? (
        <Button
          label={gt("Revoke draft authorization")}
          tone="secondary"
          size="compact"
          disabled={!ready || !props.canRevoke}
          loading={pending}
          onPress={() => void change(true)}
        />
      ) : (
        <Button
          label={gt("Authorize draft proposals")}
          tone="secondary"
          size="compact"
          disabled={!ready || !props.canAuthorize}
          loading={pending}
          onPress={() => void change(false)}
        />
      )}
      {current?.status === "authorized" ? (
        <View className="gap-1">
          <Text textRole="footnote">
            {isPlan ? (
              <T>The linked Plan thread can save drafts until its turn ends.</T>
            ) : (
              <T>The linked Spec thread can save drafts until its turn ends.</T>
            )}
          </Text>
          {current.expiresAt ? (
            <Text textRole="caption">
              <T>
                Expires at <Var>{current.expiresAt}</Var>
              </T>
            </Text>
          ) : null}
        </View>
      ) : current?.status === "revoked" ? (
        <Text textRole="footnote">
          <T>Draft authorization revoked.</T>
        </Text>
      ) : current ? (
        <Text textRole="footnote">
          <T>
            Drafts are not authorized right now. Authorizing starts a turn in the linked thread.
          </T>
        </Text>
      ) : null}
      {props.canOpenThread ? (
        <Button
          label={isPlan ? gt("Open Plan thread") : gt("Open Spec thread")}
          tone="secondary"
          size="compact"
          onPress={() => props.onOpenThread(props.input.threadId)}
        />
      ) : null}
      {query.error || error ? <Notice tone="danger" message={query.error ?? error!} /> : null}
    </View>
  );
}
