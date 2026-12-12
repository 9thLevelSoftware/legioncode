import { runWithCleanup } from "../../lib/runWithCleanup";
import { useAtomValue } from "@effect/atom-react";
import {
  currentAcceptanceMethodSelection,
  workflowBoardComponentAssuranceSources,
  workflowBoardErrorMessage,
} from "@legioncode/client-runtime/workflow-board";
import type {
  EnvironmentId,
  WorkflowCardDetail,
  WorkflowBoardComponentAssuranceCardState,
  WorkflowBoardComponentAssuranceSetState,
} from "@legioncode/contracts";
import * as Cause from "effect/Cause";
import { T, useGT, useMessages, Var } from "gt-react-native";
import { useRef, useState } from "react";
import { View } from "react-native";
import { AppText as Text } from "../../components/ui/AppText";
import { Button } from "../../components/ui/Button";
import { ListSection } from "../../components/ui/ListSection";
import { Notice } from "../../components/ui/Notice";
import { uuidv4 } from "../../lib/uuid";
import { useEnvironmentQuery } from "../../state/query";
import { useAtomCommand } from "../../state/use-atom-command";
import { workflowBoard } from "../../state/workflowBoard";
import { AssuranceReceipt } from "./WorkflowCardComponentAssurance";

type Member = WorkflowBoardComponentAssuranceCardState;
function sourceKey(source: Omit<Member["source"], "assetEntryId">) {
  return JSON.stringify([
    source.planKey,
    source.methodKey,
    source.criterionId,
    source.methodId,
    source.validatorId,
  ]);
}
function isOperativeMember(
  card: WorkflowCardDetail,
  set: WorkflowBoardComponentAssuranceSetState,
  member: Member,
) {
  const bound = set.acceptanceMethodCatalog
    .find((row) => row.criterionId === member.source.criterionId)
    ?.methods.find((method) => method.id === member.source.methodId);
  const planned = card.plan?.acceptanceMethodCatalog
    ?.find((row) => row.criterionId === member.source.criterionId)
    ?.methods.find((method) => method.id === member.source.methodId);
  if (bound?.kind !== "assurance" || planned?.kind !== "assurance") return false;
  const a = bound.assurance;
  const b = planned.assurance;
  return (
    a.predicate.bindingDigest === member.bindingDigest &&
    a.predicate.validatorId === member.source.validatorId &&
    a.predicate.assetEntryId === member.source.assetEntryId &&
    a.expectedObservation === b.expectedObservation &&
    a.phase === b.phase &&
    a.boundary === b.boundary &&
    a.predicate.bindingDigest === b.predicate.bindingDigest &&
    a.predicate.validatorId === b.predicate.validatorId &&
    a.predicate.assetEntryId === b.predicate.assetEntryId &&
    a.predicate.assetEntryDigest === b.predicate.assetEntryDigest &&
    JSON.stringify(bound.taskIds) === JSON.stringify(planned.taskIds)
  );
}
export function WorkflowCardComponentAssuranceSet(props: {
  readonly environmentId: EnvironmentId;
  readonly card: WorkflowCardDetail;
}) {
  const canRead = useAtomValue(
    workflowBoard.cliComponentAssuranceSetReadPermissionAtom(props.environmentId),
  );
  const canRun = useAtomValue(
    workflowBoard.runCliComponentAssurance.permissionAtom(props.environmentId),
  );
  const sources = workflowBoardComponentAssuranceSources(props.card);
  if (!sources || sources.length < 2) return null;
  const card = props.card;
  const version = JSON.stringify([
    canRead,
    canRun,
    props.environmentId,
    card.projectId,
    card.cardId,
    card.revision,
    card.cliAdoptionReview?.sourceDigest,
    card.spec.specDigest,
    card.plan?.planDigest,
    card.planApproval?.id,
    card.acceptanceMethodCatalogIdentity,
    card.acceptanceMethodSelections,
    sources,
  ]);
  return (
    <AssuranceSetInspection
      key={version}
      {...props}
      sources={sources}
      canRead={canRead}
      canRun={canRun}
    />
  );
}
function AssuranceSetInspection({
  card,
  environmentId,
  sources,
  canRead,
  canRun,
}: {
  readonly card: WorkflowCardDetail;
  readonly environmentId: EnvironmentId;
  readonly sources: NonNullable<ReturnType<typeof workflowBoardComponentAssuranceSources>>;
  readonly canRead: boolean;
  readonly canRun: boolean;
}) {
  const gt = useGT();
  const messages = useMessages();
  const [opened, setOpened] = useState(false);
  const [pending, setPending] = useState(false);
  const [runningBinding, setRunningBinding] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const busy = useRef(false);
  const attempt = useRef<{ key: string; id: string } | null>(null);
  const query = useEnvironmentQuery(
    opened && canRead
      ? workflowBoard.cliComponentAssuranceSet({
          environmentId,
          input: { projectId: card.projectId, cardId: card.cardId },
        })
      : null,
  );
  const [refreshFrom, setRefreshFrom] = useState<typeof query.successResult>(null);
  const set = canRead && query.failure === null ? query.data : null;
  const fresh =
    opened &&
    query.successResult !== null &&
    query.successResult !== refreshFrom &&
    !query.isPending;
  const exact =
    set?.setDigest &&
    set.members.length === sources.length &&
    sources.every(
      (source) =>
        set.members.filter((member) => sourceKey(member.source) === sourceKey(source)).length === 1,
    );
  const claimed = set?.members.some((member) => member.latestReceipt?.phase === "claimed") === true;
  const run = useAtomCommand(workflowBoard.runCliComponentAssurance, {
    label: "workflow board run component assurance",
    reportFailure: false,
  });
  const runAllowed = (member: Member) => {
    const selection = currentAcceptanceMethodSelection(card, member.source.criterionId);
    return (
      canRead &&
      canRun &&
      fresh &&
      exact &&
      !claimed &&
      !pending &&
      card.status === "active" &&
      (card.stage === "execute" || card.stage === "ship") &&
      card.deliveryStatus !== "shipped" &&
      card.specApprovalStatus === "valid" &&
      card.planApprovalStatus === "valid" &&
      selection?.methodId === member.source.methodId &&
      set !== null &&
      isOperativeMember(card, set, member)
    );
  };
  async function collect(member: Member) {
    if (!runAllowed(member) || busy.current || !set?.setDigest) return;
    const selection = currentAcceptanceMethodSelection(card, member.source.criterionId);
    if (!selection) return;
    busy.current = true;
    setPending(true);
    setRunningBinding(member.bindingDigest);
    setError(null);
    const key = JSON.stringify([
      set.setDigest,
      member.source,
      member.bindingDigest,
      card.revision,
      selection.selectionId,
      selection.planApprovalId,
    ]);
    const commandId = attempt.current?.key === key ? attempt.current.id : uuidv4();
    attempt.current = { key, id: commandId };
    return runWithCleanup(
      async () => {
        const result = await run({
          environmentId,
          input: {
            projectId: card.projectId,
            cardId: card.cardId,
            source: member.source,
            commandId,
            expectedRevision: card.revision,
            expectedBindingDigest: member.bindingDigest,
          },
        });
        if (result._tag === "Failure")
          setError(
            workflowBoardErrorMessage(Cause.squash(result.cause), messages) ??
              gt("Could not run the trusted validator."),
          );
        else attempt.current = null;
        setRefreshFrom(query.successResult);
        query.refresh();
      },
      () => {
        busy.current = false;
        setPending(false);
        setRunningBinding(null);
      },
    );
  }
  if (!canRead) return null;
  return (
    <ListSection title={gt("Source component assurance set")}>
      <View className="gap-2 p-4">
        <Text textRole="footnote">
          <T>
            Inspect every bound validator. Bind the complete set on web or desktop before running
            individual members here.
          </T>
        </Text>
        <Button
          label={opened ? gt("Refresh assurance set") : gt("Inspect assurance set")}
          size="compact"
          tone="secondary"
          disabled={pending || query.isPending}
          onPress={() => {
            setError(null);
            setRefreshFrom(query.successResult);
            if (opened) query.refresh();
            else setOpened(true);
          }}
        />
        {set?.setDigest ? (
          <Text textRole="caption" selectable>
            {set.setDigest}
          </Text>
        ) : opened && fresh ? (
          <Text textRole="footnote">
            <T>No assurance set is bound. Bind the complete set on web or desktop.</T>
          </Text>
        ) : null}
        {set?.setDigest && !exact ? (
          <Notice
            tone="default"
            message={gt(
              "The bound set does not match every original source member. Review the complete binding on web or desktop.",
            )}
          />
        ) : null}
        {claimed ? (
          <Text textRole="footnote">
            <T>
              A native validator has not settled. Inspect its receipt before running another member.
            </T>
          </Text>
        ) : null}
        {set?.members.map((member) => {
          const selection = currentAcceptanceMethodSelection(card, member.source.criterionId);
          return (
            <View
              key={JSON.stringify([member.source, member.bindingDigest])}
              className="gap-1 rounded-xl bg-subtle p-3"
            >
              <Text textRole="label" selectable>
                {member.source.criterionId} · {member.source.methodId}
              </Text>
              <Text textRole="caption" selectable>
                {member.source.planKey} · {member.source.methodKey}
              </Text>
              <Text textRole="footnote">
                <T>
                  Bound validator <Var>{member.source.validatorId}</Var> ·{" "}
                  <Var>{member.source.assetEntryId}</Var>
                </T>
              </Text>
              <Text textRole="caption" selectable>
                {member.bindingDigest}
              </Text>
              {member.latestReceipt &&
              (member.latestReceipt.subject.bindingDigest !== member.bindingDigest ||
                member.latestReceipt.subject.planApprovalId !== card.planApproval?.id ||
                member.latestReceipt.subject.nativePlanDigest !== card.plan?.planDigest) ? (
                <Text textRole="footnote">
                  <T>Result from an earlier binding or Plan approval</T>
                </Text>
              ) : null}
              {member.latestReceipt ? (
                <AssuranceReceipt
                  receipt={member.latestReceipt}
                  currentEpoch={selection?.selectionId}
                />
              ) : null}
              <Button
                label={gt("Run trusted validator {methodId}", { methodId: member.source.methodId })}
                size="compact"
                tone="secondary"
                disabled={!runAllowed(member)}
                loading={pending && runningBinding === member.bindingDigest}
                onPress={() => void collect(member)}
              />
            </View>
          );
        })}
        {query.error || error ? <Notice tone="danger" message={query.error ?? error!} /> : null}
      </View>
    </ListSection>
  );
}
