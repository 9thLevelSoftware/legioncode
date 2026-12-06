import type {
  WorkflowBoardPlanOutcome,
  WorkflowBoardTaskContract,
  WorkflowCardDetail,
} from "@legioncode/contracts";
import { T, useGT } from "gt-react";
import { useId } from "react";
import { Button } from "../ui/button";
import { Checkbox } from "../ui/checkbox";
import { Input } from "../ui/input";
import { Textarea } from "../ui/textarea";

export function WorkflowBoardPlanOutcomes(props: {
  readonly outcomes: ReadonlyArray<WorkflowBoardPlanOutcome> | undefined;
  readonly criteria: WorkflowCardDetail["spec"]["acceptanceCriteria"];
  readonly tasks: ReadonlyArray<WorkflowBoardTaskContract>;
  readonly available: boolean;
  readonly disabled: boolean;
  readonly onChange: (outcomes: ReadonlyArray<WorkflowBoardPlanOutcome> | undefined) => void;
}) {
  const gt = useGT();
  const baseId = useId();
  const disabled = props.disabled || !props.available;
  const outcomes = props.outcomes;
  const add = () => {
    let index = 1;
    while (outcomes?.some((outcome) => outcome.id === `OUTCOME-${index}`)) index += 1;
    props.onChange([
      ...(outcomes ?? []),
      { id: `OUTCOME-${index}`, statement: "", criterionIds: [], taskIds: [] },
    ]);
  };
  const update = (index: number, patch: Partial<WorkflowBoardPlanOutcome>) =>
    props.onChange(
      outcomes?.map((outcome, position) =>
        position === index ? { ...outcome, ...patch } : outcome,
      ),
    );
  return (
    <section aria-label={gt("Planned outcomes")} className="grid gap-3 rounded-md border p-3">
      <h4 className="text-sm font-medium">
        <T>Planned outcomes</T>
      </h4>
      {!props.available && outcomes !== undefined ? (
        <p className="text-xs text-muted-foreground">
          <T>This host cannot edit outcome declarations.</T>
        </p>
      ) : null}
      {outcomes === undefined ? (
        props.available ? (
          <Button size="sm" variant="outline" disabled={disabled} onClick={add}>
            <T>Declare planned outcomes</T>
          </Button>
        ) : null
      ) : (
        <>
          <p className="text-xs text-muted-foreground">
            <T>
              Declarations must cover every current acceptance criterion and task before Plan
              approval.
            </T>
          </p>
          {outcomes.map((outcome, index) => (
            <fieldset
              // oxlint-disable-next-line react/no-array-index-key -- Editable outcome IDs cannot serve as stable keys; rows are not reordered.
              key={index}
              disabled={disabled}
              className="grid gap-3 rounded-md border p-3"
            >
              <label className="grid gap-1 text-xs" htmlFor={`${baseId}-${index}-id`}>
                <T>Outcome ID</T>
                <Input
                  id={`${baseId}-${index}-id`}
                  value={outcome.id}
                  onChange={(event) => update(index, { id: event.target.value })}
                />
              </label>
              <label className="grid gap-1 text-xs" htmlFor={`${baseId}-${index}-statement`}>
                <T>Outcome statement</T>
                <Textarea
                  id={`${baseId}-${index}-statement`}
                  value={outcome.statement}
                  onChange={(event) => update(index, { statement: event.target.value })}
                />
              </label>
              <fieldset className="grid gap-1">
                <legend className="text-xs font-medium">
                  <T>Acceptance criterion references</T>
                </legend>
                {[
                  ...new Set([
                    ...props.criteria.map((criterion) => criterion.id),
                    ...outcome.criterionIds,
                  ]),
                ].map((id) => (
                  <label key={id} className="flex items-center gap-2 text-xs">
                    <Checkbox
                      checked={outcome.criterionIds.includes(id)}
                      disabled={disabled}
                      onCheckedChange={(checked) =>
                        update(index, {
                          criterionIds:
                            checked && props.criteria.some((criterion) => criterion.id === id)
                              ? [...outcome.criterionIds, id]
                              : outcome.criterionIds.filter((value) => value !== id),
                        })
                      }
                    />
                    {id}
                  </label>
                ))}
              </fieldset>
              <fieldset className="grid gap-1">
                <legend className="text-xs font-medium">
                  <T>Task references</T>
                </legend>
                {[...new Set([...props.tasks.map((task) => task.taskId), ...outcome.taskIds])].map(
                  (id) => (
                    <label key={id} className="flex items-center gap-2 text-xs">
                      <Checkbox
                        checked={outcome.taskIds.includes(id)}
                        disabled={disabled}
                        onCheckedChange={(checked) =>
                          update(index, {
                            taskIds:
                              checked && props.tasks.some((task) => task.taskId === id)
                                ? [...outcome.taskIds, id]
                                : outcome.taskIds.filter((value) => value !== id),
                          })
                        }
                      />
                      {id}
                    </label>
                  ),
                )}
              </fieldset>
              <Button
                size="sm"
                variant="outline"
                disabled={disabled}
                onClick={() => props.onChange(outcomes.filter((_, position) => position !== index))}
              >
                <T>Remove outcome</T>
              </Button>
            </fieldset>
          ))}
          <div className="flex flex-wrap gap-2">
            <Button
              size="sm"
              variant="outline"
              disabled={disabled || outcomes.length >= 128}
              onClick={add}
            >
              <T>Add outcome</T>
            </Button>
            <Button
              size="sm"
              variant="outline"
              disabled={disabled}
              onClick={() => props.onChange(undefined)}
            >
              <T>Remove outcome declarations</T>
            </Button>
          </div>
        </>
      )}
    </section>
  );
}
