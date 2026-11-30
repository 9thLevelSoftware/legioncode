import { useAtomValue } from "@effect/atom-react";
import { workflowBoardPlanApprovalState } from "@legioncode/client-runtime/workflow-board";
import {
  PositiveInt,
  type EnvironmentId,
  type ExecutionObjectiveCommandInput,
  type ExecutionObjectiveProjection,
  type ProjectId,
  type WorkflowBoardCardSummary,
  type WorkflowCardId,
} from "@legioncode/contracts";
import * as Cause from "effect/Cause";
import { T, useGT } from "gt-react";
import { useState } from "react";

import { randomUUID } from "../../lib/utils";
import { useEnvironmentQuery } from "../../state/query";
import { useAtomCommand } from "../../state/use-atom-command";
import { workflowBoard } from "../../state/workflowBoard";
import { Alert, AlertDescription } from "../ui/alert";
import { Badge } from "../ui/badge";
import { Button } from "../ui/button";
import { Checkbox } from "../ui/checkbox";
import { WorkflowBoardSelectField, WorkflowBoardTextField } from "./WorkflowBoardFormFields";
import {
  WorkflowBoardObjectiveReviewOrder,
  WorkflowBoardObjectiveReviewSequence,
} from "./WorkflowBoardObjectiveReviewQueue";
import { WorkflowBoardObjectiveReleaseIntegration } from "./WorkflowBoardObjectiveReleaseIntegration";
import { WorkflowBoardObjectiveReleaseChecks } from "./WorkflowBoardObjectiveReleaseChecks";

type ObjectiveAction = ExecutionObjectiveCommandInput["action"];

function objectiveStatus(
  status: ExecutionObjectiveProjection["status"],
  gt: ReturnType<typeof useGT>,
) {
  switch (status) {
    case "running":
      return gt("Running");
    case "paused":
      return gt("Paused");
    case "blocked":
      return gt("Blocked");
    case "cancelled":
      return gt("Cancelled");
    case "executionComplete":
      return gt("Execution complete");
  }
}

export function WorkflowBoardExecutionObjective(props: {
  readonly environmentId: EnvironmentId;
  readonly projectId: ProjectId;
  readonly cards: ReadonlyArray<WorkflowBoardCardSummary>;
  readonly verificationAvailable?: boolean;
  readonly automaticVerificationAvailable?: boolean;
  readonly reviewAvailable?: boolean;
  readonly orderedReviewAvailable?: boolean;
  readonly shipAcceptanceAvailable?: boolean;
  readonly releaseIntegrationAvailable?: boolean;
  readonly releaseChecksAvailable?: boolean;
  readonly onOpenExecutionCard?: (cardId: WorkflowCardId) => void;
}) {
  const gt = useGT();
  const [open, setOpen] = useState(false);
  const [editing, setEditing] = useState(false);
  const [selected, setSelected] = useState<readonly WorkflowCardId[]>([]);
  const [limit, setLimit] = useState("10");
  const [verificationRequired, setVerificationRequired] = useState(false);
  const [automaticVerification, setAutomaticVerification] = useState(false);
  const [verificationChoice, setVerificationChoice] = useState<{
    readonly cardId: WorkflowCardId | null;
    readonly checkId: string;
  }>({ cardId: null, checkId: "" });
  const [reviewRequired, setReviewRequired] = useState(false);
  const [reviewChoice, setReviewChoice] = useState("");
  const [reviewOrder, setReviewOrder] = useState<readonly WorkflowCardId[]>([]);
  const [waitForChangeAcceptance, setWaitForChangeAcceptance] = useState(false);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const command = useAtomCommand(workflowBoard.applyExecutionObjectiveCommand, {
    label: "workflow board execution objective command",
    reportFailure: false,
  });
  const permitted = useAtomValue(
    workflowBoard.applyExecutionObjectiveCommand.permissionAtom(props.environmentId),
  );
  const query = useEnvironmentQuery(
    open
      ? workflowBoard.executionObjective({
          environmentId: props.environmentId,
          input: { projectId: props.projectId },
        })
      : null,
  );
  const objective = query.data;
  const review = objective?.review;
  const eligible = props.cards.filter(
    (card) =>
      card.stage === "execute" &&
      card.status === "active" &&
      workflowBoardPlanApprovalState(card) === "approved",
  );
  const eligibleIds = new Set(eligible.map((card) => card.cardId));
  const cardIds = selected.filter((cardId) => eligibleIds.has(cardId));
  const verificationEnabled = props.verificationAvailable === true && verificationRequired;
  const reviewEnabled = props.reviewAvailable === true && reviewRequired;
  const shipAcceptanceEnabled = props.shipAcceptanceAvailable === true && waitForChangeAcceptance;
  const orderedReview = reviewEnabled && props.orderedReviewAvailable === true;
  const reviewCards = reviewOrder.filter((id) => cardIds.includes(id));
  const [firstReview, ...laterReviews] = reviewCards;
  const reviewCardId = cardIds.find((id) => id === reviewChoice);
  const cardTitle = (id: WorkflowCardId) =>
    props.cards.find((card) => card.cardId === id)?.title ?? id;
  const verificationCardId = cardIds.find((id) => id === verificationChoice.cardId) ?? null;
  const verificationCardQuery = useEnvironmentQuery(
    editing && verificationEnabled && verificationCardId
      ? workflowBoard.cardDetail({
          environmentId: props.environmentId,
          input: { cardId: verificationCardId, projectId: props.projectId },
        })
      : null,
  );
  const verificationCard = verificationCardQuery.data;
  const verificationPlanCurrent =
    verificationCard !== null &&
    verificationCard.cardId === verificationCardId &&
    verificationCard.projectId === props.projectId &&
    verificationCard.planApproval?.status === "valid" &&
    workflowBoardPlanApprovalState(verificationCard) === "approved";
  const verificationChecks = verificationPlanCurrent
    ? (verificationCard.plan?.checks ?? verificationCard.checks ?? [])
    : [];
  const verificationCheck = verificationChecks.find(
    (check) => check.id === verificationChoice.checkId,
  );
  const maxDispatches = Number(limit.trim());
  const valid =
    cardIds.length > 0 &&
    cardIds.length <= (shipAcceptanceEnabled ? 20 : 100) &&
    Number.isInteger(maxDispatches) &&
    maxDispatches >= 1 &&
    maxDispatches <= 100 &&
    (!reviewRequired ||
      (reviewEnabled &&
        (orderedReview ? firstReview !== undefined : reviewCardId !== undefined))) &&
    (!verificationRequired ||
      (props.verificationAvailable === true &&
        verificationCardId !== null &&
        verificationCheck !== undefined &&
        (!automaticVerification || props.automaticVerificationAvailable === true)));
  const canOperate = permitted && !pending && query.isSuccess;
  const terminal =
    objective === null ||
    objective.status === "executionComplete" ||
    objective.status === "cancelled";
  const objectiveContextMatches =
    objective?.projectId === props.projectId && objective.environmentId === props.environmentId;

  const apply = async (action: ObjectiveAction) => {
    setPending(true);
    setError(null);
    const result = await command({
      environmentId: props.environmentId,
      input: { projectId: props.projectId, action },
    });
    setPending(false);
    if (result._tag === "Failure") {
      const cause = Cause.squash(result.cause);
      setError(
        cause instanceof Error ? cause.message : gt("Could not update the execution objective."),
      );
      return;
    }
    setEditing(false);
    query.refresh();
  };

  return (
    <details
      className="mb-4 rounded-md border p-3"
      onToggle={(event) => setOpen(event.currentTarget.open)}
    >
      <summary className="cursor-pointer text-sm font-semibold">
        <T>Execution objective</T>
      </summary>
      {open ? (
        <div className="mt-3 grid gap-3">
          {query.error !== null || error !== null ? (
            <Alert variant="error">
              <AlertDescription>{error ?? query.error}</AlertDescription>
            </Alert>
          ) : null}
          {query.isPending && !query.isSuccess ? (
            <p className="text-sm text-muted-foreground" role="status">
              <T>Loading execution objective…</T>
            </p>
          ) : null}
          {objective === null ? null : (
            <>
              <div className="flex flex-wrap items-center gap-2">
                <Badge variant={objective.status === "blocked" ? "warning" : "outline"}>
                  {objectiveStatus(objective.status, gt)}
                </Badge>
                <span className="text-xs text-muted-foreground">
                  {gt("Authorized by {actor}", { actor: objective.actor })}
                </span>
              </div>
              {objective.blocker === null ? null : (
                <p className="whitespace-pre-wrap break-words text-sm">{objective.blocker}</p>
              )}
              {objective.waitForChangeAcceptance ? (
                <section className="grid gap-1 rounded border p-3 text-xs">
                  <h4 className="font-medium">
                    <T>Change acceptance</T>
                  </h4>
                  {objective.acceptedChanges?.length ? (
                    <ul className="grid gap-1">
                      {objective.acceptedChanges.map((change) => (
                        <li className="break-words" key={change.cardId}>
                          {cardTitle(change.cardId)} · {change.receiptId} · {change.snapshotDigest}
                        </li>
                      ))}
                    </ul>
                  ) : (
                    <p>
                      <T>Accept each selected change in Ship, then resume continuation.</T>
                    </p>
                  )}
                </section>
              ) : null}
              <WorkflowBoardObjectiveReleaseIntegration
                available={props.releaseIntegrationAvailable === true}
                canOperate={canOperate}
                environmentId={props.environmentId}
                projectId={props.projectId}
                objective={objective}
                onBind={(action) => void apply(action)}
              />
              <WorkflowBoardObjectiveReleaseChecks
                available={props.releaseChecksAvailable === true}
                canOperate={canOperate}
                environmentId={props.environmentId}
                projectId={props.projectId}
                objective={objective}
                onBind={(action) => void apply(action)}
              />
              {objective.verification ? (
                <section className="grid gap-1 rounded border p-3 text-xs">
                  <h4 className="font-medium">
                    <T>Objective verification</T>
                  </h4>
                  <p>
                    {props.cards.find((card) => card.cardId === objective.verification?.cardId)
                      ?.title ?? objective.verification.cardId}{" "}
                    · {objective.verification.cardId} · {objective.verification.checkId}
                  </p>
                  <p>
                    {objective.verification.automatic === true ? (
                      <T>Automatic verification</T>
                    ) : (
                      <T>Manual verification</T>
                    )}
                  </p>
                  <p className="break-all">
                    <T>Plan approval</T>: {objective.verification.approvalId}
                  </p>
                  <p className="break-all">
                    <T>Verification receipt</T>:{" "}
                    {objective.verification.receiptId ?? gt("No completion receipt recorded")}
                  </p>
                  {objective.verification.receiptId === undefined &&
                  objective.status !== "cancelled" &&
                  objective.status !== "executionComplete" ? (
                    <p className="text-muted-foreground">
                      {objective.verification.automatic === true ? (
                        <T>
                          Resume reconciles the automatic check's exact receipt without rerunning
                          it. If that receipt is unavailable, cancel this objective, inspect the
                          check's effects, and authorize remaining work again.
                        </T>
                      ) : (
                        <T>
                          After execution settles, run the selected native check in Execute, then
                          resume this objective. Completion requires a new current passing receipt.
                        </T>
                      )}
                    </p>
                  ) : null}
                  {props.onOpenExecutionCard ? (
                    <div>
                      <Button
                        type="button"
                        variant="outline"
                        size="xs"
                        onClick={() => props.onOpenExecutionCard?.(objective.verification!.cardId)}
                      >
                        <T>Open verification card</T>
                      </Button>
                    </div>
                  ) : null}
                </section>
              ) : null}
              {review ? (
                <section className="grid gap-1 rounded border p-3 text-xs">
                  <h4 className="font-medium">
                    <T>Objective review</T>
                  </h4>
                  <p className="wrap-anywhere">
                    {props.cards.find((card) => card.cardId === review.cardId)?.title ??
                      review.cardId}
                  </p>
                  <p className="break-all">
                    <T>Plan approval</T>: {review.approvalId}
                  </p>
                  <p className="break-all">
                    <T>Review receipt</T>: {review.reviewId ?? gt("No completion receipt recorded")}
                  </p>
                  {props.onOpenExecutionCard ? (
                    <div>
                      <Button
                        type="button"
                        variant="outline"
                        size="xs"
                        onClick={() => props.onOpenExecutionCard?.(review.cardId)}
                      >
                        <T>Open review card</T>
                      </Button>
                    </div>
                  ) : null}
                </section>
              ) : null}
              {(objective.completedReviews?.length ?? 0) + (objective.pendingReviews?.length ?? 0) >
              0 ? (
                <WorkflowBoardObjectiveReviewSequence
                  completed={objective.completedReviews ?? []}
                  upcoming={objective.pendingReviews ?? []}
                  cardTitle={cardTitle}
                />
              ) : null}
              <details className="min-w-0 text-xs">
                <summary className="cursor-pointer">
                  <T>Authorized tasks</T>
                </summary>
                <p className="mt-2 text-muted-foreground">
                  <T>These are the frozen task identities authorized for this continuation.</T>
                </p>
                <dl className="mt-2 grid gap-x-2 gap-y-1 break-all sm:grid-cols-[auto_1fr]">
                  <dt>
                    <T>Project</T>
                  </dt>
                  <dd>{objective.projectId}</dd>
                  <dt>
                    <T>Environment</T>
                  </dt>
                  <dd>{objective.environmentId}</dd>
                </dl>
                <ul className="mt-2 grid gap-2">
                  {objective.tasks.map((task) => {
                    const owner = objectiveContextMatches
                      ? props.cards.find(
                          (card) =>
                            card.cardId === task.cardId && card.projectId === objective.projectId,
                        )
                      : undefined;
                    return (
                      <li
                        key={`${task.cardId}:${task.taskId}`}
                        className="grid gap-2 rounded border p-2 break-words"
                      >
                        <div className="flex flex-wrap items-center justify-between gap-2">
                          <span>
                            {owner?.title ?? task.cardId} · {task.taskId}
                          </span>
                          {owner && props.onOpenExecutionCard ? (
                            <Button
                              type="button"
                              variant="outline"
                              size="xs"
                              aria-label={gt("Open task {taskId} in {cardTitle}", {
                                taskId: task.taskId,
                                cardTitle: owner.title,
                              })}
                              onClick={() => props.onOpenExecutionCard?.(task.cardId)}
                            >
                              <T>Open task card</T>
                            </Button>
                          ) : !owner ? (
                            <span className="text-muted-foreground">
                              <T>The owning card is unavailable in the selected board.</T>
                            </span>
                          ) : null}
                        </div>
                        <dl className="grid gap-x-2 gap-y-1 break-all sm:grid-cols-[auto_1fr]">
                          <dt>
                            <T>Card identity</T>
                          </dt>
                          <dd>{task.cardId}</dd>
                          <dt>
                            <T>Plan approval</T>
                          </dt>
                          <dd>{task.approvalId}</dd>
                          <dt>
                            <T>Task contract</T>
                          </dt>
                          <dd>{task.contractDigest}</dd>
                        </dl>
                      </li>
                    );
                  })}
                </ul>
              </details>
              {terminal ? null : (
                <div className="flex flex-wrap gap-2">
                  {objective.status === "running" ? (
                    <Button
                      type="button"
                      size="sm"
                      variant="outline"
                      disabled={!canOperate}
                      onClick={() =>
                        void apply({
                          type: "setStatus",
                          objectiveId: objective.objectiveId,
                          expectedRevision: objective.revision,
                          status: "paused",
                        })
                      }
                    >
                      <T>Pause continuation</T>
                    </Button>
                  ) : (
                    <Button
                      type="button"
                      size="sm"
                      variant="outline"
                      disabled={!canOperate}
                      onClick={() =>
                        void apply({
                          type: "setStatus",
                          objectiveId: objective.objectiveId,
                          expectedRevision: objective.revision,
                          status: "running",
                        })
                      }
                    >
                      <T>Resume continuation</T>
                    </Button>
                  )}
                  <Button
                    type="button"
                    size="sm"
                    variant="outline"
                    disabled={!canOperate}
                    onClick={() =>
                      void apply({
                        type: "setStatus",
                        objectiveId: objective.objectiveId,
                        expectedRevision: objective.revision,
                        status: "cancelled",
                      })
                    }
                  >
                    <T>Cancel continuation</T>
                  </Button>
                </div>
              )}
            </>
          )}
          {terminal && query.isSuccess ? (
            editing ? (
              <form
                className="grid gap-3"
                onSubmit={(event) => {
                  event.preventDefault();
                  if (valid && canOperate)
                    void apply({
                      type: "authorize",
                      objectiveId: randomUUID(),
                      cardIds,
                      maxDispatches: PositiveInt.make(maxDispatches),
                      ...(shipAcceptanceEnabled ? { waitForChangeAcceptance: true } : {}),
                      ...(verificationEnabled && verificationCardId && verificationCheck
                        ? {
                            verification: {
                              cardId: verificationCardId,
                              checkId: verificationCheck.id,
                              ...(automaticVerification ? { automatic: true } : {}),
                            },
                          }
                        : {}),
                      ...(orderedReview && firstReview
                        ? {
                            reviews: [
                              { cardId: firstReview },
                              ...laterReviews.map((cardId) => ({ cardId })),
                            ] as const,
                          }
                        : reviewEnabled && reviewCardId
                          ? { review: { cardId: reviewCardId } }
                          : {}),
                    });
                }}
              >
                <p className="text-xs text-muted-foreground">
                  <T>
                    Choose approved Execute cards with prepared checkouts and saved launch settings.
                  </T>
                </p>
                <fieldset className="grid gap-2">
                  <legend className="mb-2 text-sm font-medium">
                    <T>Cards to execute</T>
                  </legend>
                  {eligible.map((card) => (
                    <label
                      key={card.cardId}
                      className="flex items-center gap-2 break-words text-sm"
                    >
                      <Checkbox
                        checked={selected.includes(card.cardId)}
                        onCheckedChange={(checked) =>
                          setSelected((previous) =>
                            checked
                              ? [...previous, card.cardId]
                              : previous.filter((id) => id !== card.cardId),
                          )
                        }
                      />
                      {card.title}
                    </label>
                  ))}
                </fieldset>
                {props.shipAcceptanceAvailable ? (
                  <div className="grid gap-1 text-sm">
                    <label className="flex items-center gap-2">
                      <Checkbox
                        checked={shipAcceptanceEnabled}
                        onCheckedChange={setWaitForChangeAcceptance}
                      />
                      <T>Wait for change acceptance in Ship</T>
                    </label>
                    {shipAcceptanceEnabled && cardIds.length > 20 ? (
                      <p role="status" className="text-xs text-muted-foreground">
                        <T>Select up to 20 cards when waiting for Ship acceptance.</T>
                      </p>
                    ) : null}
                  </div>
                ) : null}
                {props.verificationAvailable ? (
                  <section className="grid gap-3 rounded border p-3">
                    <label className="flex items-center gap-2 text-sm">
                      <Checkbox
                        checked={verificationRequired}
                        disabled={!canOperate}
                        onCheckedChange={setVerificationRequired}
                      />
                      <T>Require a native verification check before completion</T>
                    </label>
                    {verificationEnabled ? (
                      <div className="grid gap-3">
                        {props.automaticVerificationAvailable ? (
                          <label className="flex items-center gap-2 text-sm">
                            <Checkbox
                              checked={automaticVerification}
                              disabled={!canOperate}
                              onCheckedChange={setAutomaticVerification}
                            />
                            <T>Run the selected check automatically after execution settles</T>
                          </label>
                        ) : null}
                        <p className="text-xs text-muted-foreground">
                          {automaticVerification ? (
                            <T>
                              The host runs this approved check once after execution settles.
                              Completion requires its exact current receipt. Interrupted checks
                              require inspection and are never automatically retried.
                            </T>
                          ) : (
                            <T>
                              After execution settles, run the selected native check in Execute,
                              then resume this objective. Completion requires a new current passing
                              receipt.
                            </T>
                          )}
                        </p>
                        <WorkflowBoardSelectField
                          label={gt("Verification card")}
                          value={verificationCardId ?? ""}
                          options={cardIds}
                          labelFor={(id) =>
                            props.cards.find((card) => card.cardId === id)?.title ?? id
                          }
                          onChange={(id) =>
                            setVerificationChoice({
                              cardId: cardIds.find((selected) => selected === id) ?? null,
                              checkId: "",
                            })
                          }
                        />
                        {verificationCardQuery.error ? (
                          <p role="alert" className="text-xs">
                            {verificationCardQuery.error}
                          </p>
                        ) : null}
                        {verificationCardQuery.isPending ? (
                          <p role="status" className="text-xs">
                            <T>Loading approved checks…</T>
                          </p>
                        ) : null}
                        {verificationCardId &&
                        !verificationCardQuery.isPending &&
                        verificationChecks.length === 0 ? (
                          <p className="text-xs text-muted-foreground">
                            <T>No current approved native checks are available for this card.</T>
                          </p>
                        ) : null}
                        {verificationChecks.length ? (
                          <WorkflowBoardSelectField
                            label={gt("Verification check")}
                            value={verificationCheck?.id ?? ""}
                            options={verificationChecks.map((check) => check.id)}
                            labelFor={(id) => id}
                            onChange={(checkId) =>
                              setVerificationChoice({ cardId: verificationCardId, checkId })
                            }
                          />
                        ) : null}
                        {verificationCheck ? (
                          <p className="break-words font-mono text-xs">
                            {JSON.stringify(verificationCheck.argv)}
                          </p>
                        ) : null}
                        {verificationPlanCurrent ? (
                          <p className="break-all text-xs">
                            <T>Plan approval</T>: {verificationCard.planApproval?.id}
                          </p>
                        ) : null}
                      </div>
                    ) : null}
                  </section>
                ) : null}
                {props.reviewAvailable ? (
                  <section className="grid gap-3 rounded border p-3">
                    <label className="flex items-center gap-2 text-sm">
                      <Checkbox
                        checked={reviewRequired}
                        disabled={!canOperate}
                        onCheckedChange={setReviewRequired}
                      />
                      {props.orderedReviewAvailable ? (
                        <T>Run independent reviews before completion</T>
                      ) : (
                        <T>Run an independent review before completion</T>
                      )}
                    </label>
                    {orderedReview ? (
                      <WorkflowBoardObjectiveReviewOrder
                        cards={cardIds}
                        selected={reviewCards}
                        cardTitle={cardTitle}
                        disabled={!canOperate}
                        onChange={setReviewOrder}
                      />
                    ) : reviewEnabled ? (
                      <>
                        <p className="text-xs text-muted-foreground">
                          <T>
                            After execution and any selected check settle, the host starts a fresh
                            review thread with the card’s saved launch settings. Review uses one
                            start from this objective’s limit.
                          </T>
                        </p>
                        <WorkflowBoardSelectField
                          label={gt("Review card")}
                          value={reviewCardId ?? ""}
                          options={cardIds}
                          labelFor={(id) =>
                            props.cards.find((card) => card.cardId === id)?.title ?? id
                          }
                          onChange={setReviewChoice}
                        />
                      </>
                    ) : null}
                  </section>
                ) : null}
                <div className="max-w-xs">
                  <WorkflowBoardTextField
                    label={
                      reviewEnabled
                        ? gt("Maximum task and review starts (1–100)")
                        : gt("Maximum task starts (1–100)")
                    }
                    value={limit}
                    onChange={setLimit}
                  />
                </div>
                <div className="flex flex-wrap gap-2">
                  <Button type="submit" size="sm" disabled={!canOperate || !valid}>
                    <T>Authorize continuation</T>
                  </Button>
                  <Button
                    type="button"
                    size="sm"
                    variant="outline"
                    disabled={pending}
                    onClick={() => setEditing(false)}
                  >
                    <T>Cancel</T>
                  </Button>
                </div>
              </form>
            ) : (
              <div>
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  disabled={!canOperate || eligible.length === 0}
                  onClick={() => {
                    setSelected([]);
                    setVerificationRequired(false);
                    setAutomaticVerification(false);
                    setVerificationChoice({ cardId: null, checkId: "" });
                    setReviewRequired(false);
                    setReviewChoice("");
                    setReviewOrder([]);
                    setWaitForChangeAcceptance(false);
                    setEditing(true);
                  }}
                >
                  <T>Set execution objective</T>
                </Button>
              </div>
            )
          ) : null}
          {terminal && query.isSuccess && eligible.length === 0 ? (
            <p className="text-xs text-muted-foreground">
              <T>Approve plans for active Execute cards to set an objective.</T>
            </p>
          ) : null}
          <div>
            <Button type="button" size="sm" variant="ghost" onClick={query.refresh}>
              <T>Refresh</T>
            </Button>
          </div>
        </div>
      ) : null}
    </details>
  );
}
