import type { ObjectiveReviewProjection, WorkflowCardId } from "@legioncode/contracts";
import { T, useGT } from "gt-react";

import { Button } from "../ui/button";
import { Checkbox } from "../ui/checkbox";

export function WorkflowBoardObjectiveReviewOrder(props: {
  readonly cards: readonly WorkflowCardId[];
  readonly selected: readonly WorkflowCardId[];
  readonly cardTitle: (cardId: WorkflowCardId) => string;
  readonly disabled: boolean;
  readonly onChange: (ids: readonly WorkflowCardId[]) => void;
}) {
  const gt = useGT();
  const move = (from: number, to: number) => {
    const ids = [...props.selected];
    const [card] = ids.splice(from, 1);
    if (card === undefined) return;
    ids.splice(to, 0, card);
    props.onChange(ids);
  };
  return (
    <fieldset className="grid gap-2" disabled={props.disabled}>
      <legend className="mb-2 text-xs font-medium">
        <T>Cards to review</T>
      </legend>
      <p className="text-xs text-muted-foreground">
        <T>
          After execution and any selected check settle, the host reviews these cards in order. Each
          review uses one start from this objective’s limit.
        </T>
      </p>
      {props.cards.map((id) => {
        const checked = props.selected.includes(id);
        return (
          <label key={id} className="flex items-center gap-2 text-sm">
            <Checkbox
              checked={checked}
              disabled={!checked && props.selected.length >= 20}
              onCheckedChange={(included) =>
                props.onChange(
                  included ? [...props.selected, id] : props.selected.filter((item) => item !== id),
                )
              }
            />
            {gt("Review {card}", { card: props.cardTitle(id) })}
          </label>
        );
      })}
      {props.selected.length > 1 ? (
        <ol className="grid gap-1 text-xs" aria-label={gt("Review order")}>
          {props.selected.map((id, index) => {
            const card = props.cardTitle(id);
            return (
              <li key={id} className="flex flex-wrap items-center gap-2 border-t pt-1">
                <span className="min-w-0 flex-1 wrap-anywhere">
                  {index + 1}. {card}
                </span>
                <Button
                  type="button"
                  size="xs"
                  variant="ghost"
                  disabled={index === 0}
                  aria-label={gt("Move {card} earlier", { card })}
                  onClick={() => move(index, index - 1)}
                >
                  <T>Earlier</T>
                </Button>
                <Button
                  type="button"
                  size="xs"
                  variant="ghost"
                  disabled={index === props.selected.length - 1}
                  aria-label={gt("Move {card} later", { card })}
                  onClick={() => move(index, index + 1)}
                >
                  <T>Later</T>
                </Button>
              </li>
            );
          })}
        </ol>
      ) : null}
    </fieldset>
  );
}

export function WorkflowBoardObjectiveReviewSequence(props: {
  readonly completed: readonly ObjectiveReviewProjection[];
  readonly upcoming: readonly ObjectiveReviewProjection[];
  readonly cardTitle: (cardId: WorkflowCardId) => string;
}) {
  return (
    <details className="rounded border p-3 text-xs">
      <summary className="cursor-pointer font-medium">
        <T>Other objective reviews</T>
      </summary>
      <ol className="mt-2 grid gap-2">
        {[...props.completed, ...props.upcoming].map((review) => (
          <li key={review.cardId} className="grid gap-1 wrap-anywhere">
            <p>
              {props.cardTitle(review.cardId)} ·{" "}
              {review.reviewId ? <T>Recorded review</T> : <T>Upcoming review</T>}
            </p>
            <p>
              <T>Plan approval</T>: {review.approvalId}
            </p>
            {review.reviewId ? (
              <p>
                <T>Review receipt</T>: {review.reviewId}
              </p>
            ) : null}
          </li>
        ))}
      </ol>
    </details>
  );
}
