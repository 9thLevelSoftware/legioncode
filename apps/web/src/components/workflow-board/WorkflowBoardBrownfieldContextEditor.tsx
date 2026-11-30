import type {
  WorkflowBoardBrownfieldContext,
  WorkflowBoardBrownfieldContextInput,
} from "@legioncode/contracts";
import { T, useGT } from "gt-react";
import { useId, type ReactNode } from "react";

import { randomUUID } from "../../lib/utils";

import { Button } from "../ui/button";
import { Checkbox } from "../ui/checkbox";
import { Input } from "../ui/input";
import { Textarea } from "../ui/textarea";

type ObservationDraft = {
  readonly id: string;
  readonly statement: string;
  readonly sourcePathsText: string;
  readonly limitations: string;
};

export type BrownfieldDraft = {
  readonly observations: ReadonlyArray<ObservationDraft>;
  readonly preservation: WorkflowBoardBrownfieldContextInput["preservation"];
  readonly intendedChanges: WorkflowBoardBrownfieldContextInput["intendedChanges"];
  readonly uncertainties: WorkflowBoardBrownfieldContextInput["uncertainties"];
};

export function buildBrownfieldDraft(context?: WorkflowBoardBrownfieldContext): BrownfieldDraft {
  return {
    observations: (context?.observations ?? []).map(({ sourcePaths, ...entry }) => ({
      ...entry,
      sourcePathsText: sourcePaths.join("\n"),
    })),
    preservation: context?.preservation ?? [],
    intendedChanges: context?.intendedChanges ?? [],
    uncertainties: context?.uncertainties ?? [],
  };
}

export function brownfieldDraftValue(draft: BrownfieldDraft) {
  return {
    observations: draft.observations.map(({ sourcePathsText, ...entry }) => ({
      id: entry.id,
      statement: entry.statement.trim(),
      sourcePaths: sourcePathsText
        .split(/\r?\n/)
        .map((line) => line.trim())
        .filter(Boolean),
      limitations: entry.limitations.trim(),
    })),
    preservation: draft.preservation.map((entry) => ({
      ...entry,
      statement: entry.statement.trim(),
    })),
    intendedChanges: draft.intendedChanges.map((entry) => ({
      ...entry,
      statement: entry.statement.trim(),
    })),
    uncertainties: draft.uncertainties.map((entry) => ({
      ...entry,
      question: entry.question.trim(),
      investigation: entry.investigation.trim(),
      owner: entry.owner.trim(),
      revisitWhen: entry.revisitWhen.trim(),
    })),
  };
}

function ContextField(props: {
  readonly label: string;
  readonly value: string;
  readonly disabled: boolean;
  readonly multiline?: boolean;
  readonly onChange: (value: string) => void;
}) {
  const id = useId();
  return (
    <div className="flex flex-col gap-1.5">
      <label htmlFor={id} className="text-xs font-medium text-muted-foreground">
        {props.label}
      </label>
      {props.multiline ? (
        <Textarea
          id={id}
          rows={2}
          value={props.value}
          disabled={props.disabled}
          onChange={(event) => props.onChange(event.target.value)}
        />
      ) : (
        <Input
          id={id}
          size="sm"
          value={props.value}
          disabled={props.disabled}
          onValueChange={props.onChange}
        />
      )}
    </div>
  );
}

function ContextRow(props: {
  readonly title: string;
  readonly disabled: boolean;
  readonly removeLabel: string;
  readonly onRemove: () => void;
  readonly children: ReactNode;
}) {
  return (
    <fieldset className="flex min-w-0 flex-col gap-3 rounded-lg border p-3">
      <legend className="px-1 text-xs font-medium">{props.title}</legend>
      {props.children}
      {!props.disabled ? (
        <div className="flex justify-end">
          <Button type="button" size="xs" variant="ghost" onClick={props.onRemove}>
            {props.removeLabel}
          </Button>
        </div>
      ) : null}
    </fieldset>
  );
}

export function WorkflowBoardBrownfieldContextEditor(props: {
  readonly value: BrownfieldDraft;
  readonly sources: WorkflowBoardBrownfieldContext["sources"];
  readonly disabled: boolean;
  readonly error: string | null;
  readonly refreshRequested: boolean;
  readonly canRefresh: boolean;
  readonly onRefresh: () => void;
  readonly onChange: (value: BrownfieldDraft) => void;
}) {
  const gt = useGT();
  const { value, disabled } = props;
  const entryCount =
    value.observations.length +
    value.preservation.length +
    value.intendedChanges.length +
    value.uncertainties.length;
  const canAdd = !disabled && entryCount < 100;
  return (
    <section
      aria-label={gt("Brownfield context")}
      className="flex flex-col gap-4 rounded-lg border p-4"
    >
      <h3 className="text-sm font-semibold">
        <T>Brownfield context</T>
      </h3>
      {props.error ? (
        <p role="alert" className="text-xs text-destructive-foreground">
          {props.error}
        </p>
      ) : null}
      <section aria-label={gt("Observed behavior")} className="flex flex-col gap-3">
        <h4 className="text-xs font-medium">
          <T>Observed behavior</T>
        </h4>
        {value.observations.map((entry) => (
          <ContextRow
            key={entry.id}
            title={gt("Observation")}
            disabled={disabled}
            removeLabel={gt("Remove observation")}
            onRemove={() =>
              props.onChange({
                ...value,
                observations: value.observations.filter((item) => item.id !== entry.id),
              })
            }
          >
            <ContextField
              label={gt("Observed behavior statement")}
              value={entry.statement}
              disabled={disabled}
              multiline
              onChange={(statement) =>
                props.onChange({
                  ...value,
                  observations: value.observations.map((item) =>
                    item.id === entry.id ? { ...item, statement } : item,
                  ),
                })
              }
            />
            <ContextField
              label={gt("Observation source files (one per line)")}
              value={entry.sourcePathsText}
              disabled={disabled}
              multiline
              onChange={(sourcePathsText) =>
                props.onChange({
                  ...value,
                  observations: value.observations.map((item) =>
                    item.id === entry.id ? { ...item, sourcePathsText } : item,
                  ),
                })
              }
            />
            <ContextField
              label={gt("Observation limitations")}
              value={entry.limitations}
              disabled={disabled}
              multiline
              onChange={(limitations) =>
                props.onChange({
                  ...value,
                  observations: value.observations.map((item) =>
                    item.id === entry.id ? { ...item, limitations } : item,
                  ),
                })
              }
            />
          </ContextRow>
        ))}
        {!disabled ? (
          <div>
            <Button
              type="button"
              size="xs"
              variant="outline"
              disabled={!canAdd}
              onClick={() =>
                props.onChange({
                  ...value,
                  observations: [
                    ...value.observations,
                    {
                      id: `observation-${randomUUID()}`,
                      statement: "",
                      sourcePathsText: "",
                      limitations: "",
                    },
                  ],
                })
              }
            >
              <T>Add observation</T>
            </Button>
          </div>
        ) : null}
      </section>
      <section aria-label={gt("Preservation obligations")} className="flex flex-col gap-3">
        <h4 className="text-xs font-medium">
          <T>Preservation obligations</T>
        </h4>
        {value.preservation.map((entry) => (
          <ContextRow
            key={entry.id}
            title={gt("Preservation obligation")}
            disabled={disabled}
            removeLabel={gt("Remove preservation obligation")}
            onRemove={() =>
              props.onChange({
                ...value,
                preservation: value.preservation.filter((item) => item.id !== entry.id),
              })
            }
          >
            <ContextField
              label={gt("Behavior to preserve")}
              value={entry.statement}
              disabled={disabled}
              multiline
              onChange={(statement) =>
                props.onChange({
                  ...value,
                  preservation: value.preservation.map((item) =>
                    item.id === entry.id ? { ...item, statement } : item,
                  ),
                })
              }
            />
            <fieldset className="flex flex-col gap-2">
              <legend className="mb-2 text-xs font-medium text-muted-foreground">
                <T>Supporting observations</T>
              </legend>
              {value.observations.length === 0 ? (
                <p className="text-xs text-muted-foreground">
                  <T>Add an observation before linking a preservation obligation.</T>
                </p>
              ) : null}
              {[
                ...value.observations.map((observation) => ({
                  id: observation.id,
                  description: observation.statement || gt("Untitled observation"),
                  paths: observation.sourcePathsText,
                })),
                ...entry.observationIds
                  .filter((id) => !value.observations.some((item) => item.id === id))
                  .map((id) => ({
                    id,
                    description: gt("Missing observation {id}", { id }),
                    paths: "",
                  })),
              ].map((observation) => (
                <label key={observation.id} className="flex items-start gap-2 text-xs">
                  <Checkbox
                    checked={entry.observationIds.includes(observation.id)}
                    disabled={disabled}
                    onCheckedChange={(checked) =>
                      props.onChange({
                        ...value,
                        preservation: value.preservation.map((item) =>
                          item.id === entry.id
                            ? {
                                ...item,
                                observationIds: checked
                                  ? [...item.observationIds, observation.id]
                                  : item.observationIds.filter((id) => id !== observation.id),
                              }
                            : item,
                        ),
                      })
                    }
                  />
                  <span className="flex min-w-0 flex-col gap-1">
                    <span>{observation.description}</span>
                    {observation.paths ? (
                      <span className="whitespace-pre-line break-all text-muted-foreground">
                        {observation.paths}
                      </span>
                    ) : null}
                  </span>
                </label>
              ))}
            </fieldset>
          </ContextRow>
        ))}
        {!disabled ? (
          <div>
            <Button
              type="button"
              size="xs"
              variant="outline"
              disabled={!canAdd}
              onClick={() =>
                props.onChange({
                  ...value,
                  preservation: [
                    ...value.preservation,
                    {
                      id: `preservation-${randomUUID()}`,
                      statement: "",
                      observationIds: [],
                    },
                  ],
                })
              }
            >
              <T>Add preservation obligation</T>
            </Button>
          </div>
        ) : null}
      </section>
      <section aria-label={gt("Intended changes")} className="flex flex-col gap-3">
        <h4 className="text-xs font-medium">
          <T>Intended changes</T>
        </h4>
        {value.intendedChanges.map((entry) => (
          <ContextRow
            key={entry.id}
            title={gt("Intended change")}
            disabled={disabled}
            removeLabel={gt("Remove intended change")}
            onRemove={() =>
              props.onChange({
                ...value,
                intendedChanges: value.intendedChanges.filter((item) => item.id !== entry.id),
              })
            }
          >
            <ContextField
              label={gt("Intended change statement")}
              value={entry.statement}
              disabled={disabled}
              multiline
              onChange={(statement) =>
                props.onChange({
                  ...value,
                  intendedChanges: value.intendedChanges.map((item) =>
                    item.id === entry.id ? { ...item, statement } : item,
                  ),
                })
              }
            />
          </ContextRow>
        ))}
        {!disabled ? (
          <div>
            <Button
              type="button"
              size="xs"
              variant="outline"
              disabled={!canAdd}
              onClick={() =>
                props.onChange({
                  ...value,
                  intendedChanges: [
                    ...value.intendedChanges,
                    { id: `change-${randomUUID()}`, statement: "" },
                  ],
                })
              }
            >
              <T>Add intended change</T>
            </Button>
          </div>
        ) : null}
      </section>
      <section aria-label={gt("Uncertainties")} className="flex flex-col gap-3">
        <h4 className="text-xs font-medium">
          <T>Uncertainties</T>
        </h4>
        {value.uncertainties.map((entry) => (
          <ContextRow
            key={entry.id}
            title={gt("Uncertainty")}
            disabled={disabled}
            removeLabel={gt("Remove uncertainty")}
            onRemove={() =>
              props.onChange({
                ...value,
                uncertainties: value.uncertainties.filter((item) => item.id !== entry.id),
              })
            }
          >
            <ContextField
              label={gt("Open question")}
              value={entry.question}
              disabled={disabled}
              multiline
              onChange={(question) =>
                props.onChange({
                  ...value,
                  uncertainties: value.uncertainties.map((item) =>
                    item.id === entry.id ? { ...item, question } : item,
                  ),
                })
              }
            />
            <ContextField
              label={gt("Planned investigation")}
              value={entry.investigation}
              disabled={disabled}
              multiline
              onChange={(investigation) =>
                props.onChange({
                  ...value,
                  uncertainties: value.uncertainties.map((item) =>
                    item.id === entry.id ? { ...item, investigation } : item,
                  ),
                })
              }
            />
            <ContextField
              label={gt("Investigation owner")}
              value={entry.owner}
              disabled={disabled}
              onChange={(owner) =>
                props.onChange({
                  ...value,
                  uncertainties: value.uncertainties.map((item) =>
                    item.id === entry.id ? { ...item, owner } : item,
                  ),
                })
              }
            />
            <ContextField
              label={gt("Revisit trigger")}
              value={entry.revisitWhen}
              disabled={disabled}
              onChange={(revisitWhen) =>
                props.onChange({
                  ...value,
                  uncertainties: value.uncertainties.map((item) =>
                    item.id === entry.id ? { ...item, revisitWhen } : item,
                  ),
                })
              }
            />
          </ContextRow>
        ))}
        {!disabled ? (
          <div>
            <Button
              type="button"
              size="xs"
              variant="outline"
              disabled={!canAdd}
              onClick={() =>
                props.onChange({
                  ...value,
                  uncertainties: [
                    ...value.uncertainties,
                    {
                      id: `uncertainty-${randomUUID()}`,
                      question: "",
                      investigation: "",
                      owner: "",
                      revisitWhen: "",
                    },
                  ],
                })
              }
            >
              <T>Add uncertainty</T>
            </Button>
          </div>
        ) : null}
      </section>
      {props.sources.length > 0 ? (
        <details className="text-xs text-muted-foreground">
          <summary className="cursor-pointer">
            <T>Source provenance</T>
          </summary>
          <ul className="mt-2 space-y-2">
            {props.sources.map((source) => (
              <li key={source.path}>
                <p>{source.path}</p>
                <code className="break-all">{source.digest}</code>
              </li>
            ))}
          </ul>
        </details>
      ) : null}
      {!disabled ? (
        <div className="flex flex-wrap items-center gap-2">
          {props.sources.length > 0 ? (
            <Button
              type="button"
              size="xs"
              variant="outline"
              aria-pressed={props.refreshRequested}
              disabled={!props.canRefresh}
              onClick={props.onRefresh}
            >
              <T>Refresh source provenance</T>
            </Button>
          ) : null}
          {entryCount > 0 ? (
            <Button
              type="button"
              size="xs"
              variant="ghost"
              onClick={() => props.onChange(buildBrownfieldDraft())}
            >
              <T>Clear brownfield context</T>
            </Button>
          ) : null}
          {props.refreshRequested ? (
            <p className="text-xs text-muted-foreground">
              <T>Save the spec to capture current source digests.</T>
            </p>
          ) : null}
        </div>
      ) : null}
    </section>
  );
}
