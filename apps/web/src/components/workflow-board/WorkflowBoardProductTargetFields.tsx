import type { EnvironmentId, ProductTargetContent, ProjectId } from "@legioncode/contracts";
import { T, useGT } from "gt-react";
import { memo, useId } from "react";

import { Button } from "../ui/button";
import { Checkbox } from "../ui/checkbox";
import { Input } from "../ui/input";
import { Textarea } from "../ui/textarea";
import { WorkflowBoardProductDecisionLinks } from "./WorkflowBoardProductDecisionLinks";

export type ProductTargetWithMilestones = ProductTargetContent & {
  readonly milestones: NonNullable<ProductTargetContent["milestones"]>;
};

export type EditProductTarget = (
  change: (target: ProductTargetWithMilestones) => ProductTargetContent,
) => void;

function textFromLines(lines: ReadonlyArray<string>): string {
  return lines.join("\n");
}

function linesFromText(value: string): string[] {
  return value
    .split("\n")
    .map((line) => line.trim())
    .filter((line) => line !== "");
}

export function createEditorRowKeys() {
  const keys = new WeakMap<object, string>();
  const key = (row: { readonly id: string }) => keys.get(row) ?? row.id;
  return {
    key,
    update<Row extends { readonly id: string }>(row: Row, patch: Partial<Row>): Row {
      const updated = { ...row, ...patch };
      keys.set(updated, key(row));
      return updated;
    },
  };
}

type RowProps = {
  readonly index: number;
  readonly rowKeys: ReturnType<typeof createEditorRowKeys>;
  readonly disabled: boolean;
  readonly onEdit: EditProductTarget;
};

export function TextListField(props: {
  readonly label: string;
  readonly value: ReadonlyArray<string>;
  readonly onChange: (value: string[]) => void;
  readonly help?: string;
}) {
  const id = useId();
  return (
    <div className="flex flex-col gap-1.5">
      <label htmlFor={id} className="text-xs font-medium text-foreground">
        {props.label}
      </label>
      {props.help !== undefined ? (
        <p className="text-xs text-muted-foreground">{props.help}</p>
      ) : null}
      <Textarea
        id={id}
        value={textFromLines(props.value)}
        onChange={(event) => props.onChange(linesFromText(event.currentTarget.value))}
        rows={Math.min(5, Math.max(2, props.value.length + 1))}
      />
    </div>
  );
}

export function Field(props: {
  readonly label: string;
  readonly value: string;
  readonly onChange: (value: string) => void;
  readonly multiline?: boolean;
}) {
  const id = useId();
  return (
    <div className="flex flex-col gap-1.5">
      <label htmlFor={id} className="text-xs font-medium text-foreground">
        {props.label}
      </label>
      {props.multiline ? (
        <Textarea
          id={id}
          value={props.value}
          onChange={(event) => props.onChange(event.currentTarget.value)}
          rows={3}
        />
      ) : (
        <Input
          id={id}
          value={props.value}
          onChange={(event) => props.onChange(event.currentTarget.value)}
        />
      )}
    </div>
  );
}

// The rows are memoized so that typing in one field renders that row, not the whole product.
export const CapabilityRow = memo(function CapabilityRow(
  props: RowProps & {
    readonly capability: ProductTargetContent["capabilities"][number];
  },
) {
  const gt = useGT();
  const { capability, index, rowKeys, onEdit } = props;
  const update = (patch: Partial<ProductTargetContent["capabilities"][number]>) =>
    onEdit((target) => ({
      ...target,
      capabilities: target.capabilities.map((item, itemIndex) =>
        itemIndex === index ? rowKeys.update(item, patch) : item,
      ),
    }));
  const remove = () =>
    onEdit((target) => {
      const capabilityId = target.capabilities[index]?.id;
      return {
        ...target,
        capabilities: target.capabilities.filter((_, itemIndex) => itemIndex !== index),
        milestones: target.milestones.map((milestone) =>
          rowKeys.update(milestone, {
            capabilityIds:
              capabilityId === undefined
                ? milestone.capabilityIds
                : milestone.capabilityIds.filter((id) => id !== capabilityId),
          }),
        ),
      };
    });
  return (
    <div className="grid gap-3 rounded-lg border p-3 md:grid-cols-[minmax(8rem,1fr)_2fr_2fr_auto]">
      <Field label={gt("Capability ID")} value={capability.id} onChange={(id) => update({ id })} />
      <Field
        label={gt("Capability")}
        value={capability.title}
        onChange={(title) => update({ title })}
      />
      <Field
        label={gt("Observable outcome")}
        value={capability.outcome}
        onChange={(outcome) => update({ outcome })}
        multiline
      />
      <Button
        type="button"
        size="xs"
        variant="ghost"
        className="self-end"
        disabled={props.disabled}
        onClick={remove}
      >
        <T>Remove</T>
      </Button>
    </div>
  );
});

export const MilestoneRow = memo(function MilestoneRow(
  props: RowProps & {
    readonly milestone: ProductTargetWithMilestones["milestones"][number];
    readonly capabilities: ProductTargetContent["capabilities"];
  },
) {
  const gt = useGT();
  const { milestone, index, rowKeys, onEdit } = props;
  const update = (patch: Partial<ProductTargetWithMilestones["milestones"][number]>) =>
    onEdit((target) => ({
      ...target,
      milestones: target.milestones.map((item, itemIndex) =>
        itemIndex === index ? rowKeys.update(item, patch) : item,
      ),
    }));
  const remove = () =>
    onEdit((target) => ({
      ...target,
      milestones: target.milestones.filter((_, itemIndex) => itemIndex !== index),
    }));
  return (
    <div className="flex flex-col gap-3 rounded-lg border p-3">
      <div className="grid gap-3 md:grid-cols-[1fr_2fr_auto]">
        <Field label={gt("Milestone ID")} value={milestone.id} onChange={(id) => update({ id })} />
        <Field
          label={gt("Milestone")}
          value={milestone.title}
          onChange={(title) => update({ title })}
        />
        <Button
          type="button"
          size="xs"
          variant="ghost"
          className="self-end"
          disabled={props.disabled}
          onClick={remove}
        >
          <T>Remove milestone</T>
        </Button>
      </div>
      <fieldset disabled={props.disabled} className="flex flex-wrap gap-x-4 gap-y-2">
        <legend className="text-xs font-medium">
          <T>Included capabilities</T>
        </legend>
        {props.capabilities.map((capability) => (
          <label key={capability.id} className="inline-flex items-center gap-2 text-xs">
            <input
              type="checkbox"
              checked={milestone.capabilityIds.includes(capability.id)}
              onChange={(event) =>
                update({
                  capabilityIds: event.currentTarget.checked
                    ? [...new Set([...milestone.capabilityIds, capability.id])]
                    : milestone.capabilityIds.filter((id) => id !== capability.id),
                })
              }
            />
            {capability.title || capability.id}
          </label>
        ))}
      </fieldset>
    </div>
  );
});

export const JourneyRow = memo(function JourneyRow(
  props: RowProps & {
    readonly journey: ProductTargetContent["journeys"][number];
  },
) {
  const gt = useGT();
  const { journey, index, rowKeys, onEdit } = props;
  const update = (patch: Partial<ProductTargetContent["journeys"][number]>) =>
    onEdit((target) => ({
      ...target,
      journeys: target.journeys.map((item, itemIndex) =>
        itemIndex === index ? rowKeys.update(item, patch) : item,
      ),
    }));
  const remove = () =>
    onEdit((target) => ({
      ...target,
      journeys: target.journeys.filter((_, itemIndex) => itemIndex !== index),
    }));
  return (
    <div className="grid gap-3 rounded-lg border p-3 md:grid-cols-2">
      <Field label={gt("Journey ID")} value={journey.id} onChange={(id) => update({ id })} />
      <Field label={gt("Journey")} value={journey.title} onChange={(title) => update({ title })} />
      <Field label={gt("Actor")} value={journey.actor} onChange={(actor) => update({ actor })} />
      <Field
        label={gt("Starting condition")}
        value={journey.trigger}
        onChange={(trigger) => update({ trigger })}
      />
      <TextListField
        label={gt("Steps")}
        value={journey.steps}
        onChange={(steps) => update({ steps })}
      />
      <Field
        label={gt("Successful outcome")}
        value={journey.successfulOutcome}
        onChange={(successfulOutcome) => update({ successfulOutcome })}
        multiline
      />
      <TextListField
        label={gt("Failure and recovery paths")}
        value={journey.failurePaths}
        onChange={(failurePaths) => update({ failurePaths })}
      />
      <TextListField
        label={gt("Capability IDs in this journey")}
        value={journey.capabilityIds}
        onChange={(capabilityIds) => update({ capabilityIds })}
        help={gt("Use one capability ID per line.")}
      />
      <Button
        type="button"
        size="xs"
        variant="ghost"
        className="justify-self-end"
        disabled={props.disabled}
        onClick={remove}
      >
        <T>Remove journey</T>
      </Button>
    </div>
  );
});

export const RequirementRow = memo(function RequirementRow(
  props: RowProps & {
    readonly requirement: ProductTargetContent["requirements"][number];
    readonly environmentId: EnvironmentId;
    readonly projectId: ProjectId;
    readonly releaseExceptionsAvailable: boolean;
    readonly canEditLinks: boolean;
  },
) {
  const gt = useGT();
  const { requirement, index, rowKeys, onEdit } = props;
  const update = (patch: Partial<ProductTargetContent["requirements"][number]>) =>
    onEdit((target) => ({
      ...target,
      requirements: target.requirements.map((item, itemIndex) =>
        itemIndex === index ? rowKeys.update(item, patch) : item,
      ),
    }));
  const remove = () =>
    onEdit((target) => ({
      ...target,
      requirements: target.requirements.filter((_, itemIndex) => itemIndex !== index),
    }));
  return (
    <div className="grid gap-3 rounded-lg border p-3 md:grid-cols-2">
      <Field
        label={gt("Requirement ID")}
        value={requirement.id}
        onChange={(id) => update({ id })}
      />
      <Field
        label={gt("Capability ID")}
        value={requirement.capabilityId}
        onChange={(capabilityId) => update({ capabilityId })}
      />
      <Field
        label={gt("Requirement")}
        value={requirement.statement}
        onChange={(statement) => update({ statement })}
        multiline
      />
      <Field
        label={gt("Expected observation")}
        value={requirement.expectedObservation}
        onChange={(expectedObservation) => update({ expectedObservation })}
        multiline
      />
      {props.releaseExceptionsAvailable ? (
        <label className="flex items-center gap-2 text-xs">
          <Checkbox
            checked={requirement.allowReleaseException === true}
            disabled={props.disabled}
            onCheckedChange={(allowReleaseException) => update({ allowReleaseException })}
          />
          <T>Allow an explicit delivery exception for this requirement</T>
        </label>
      ) : null}
      <WorkflowBoardProductDecisionLinks
        environmentId={props.environmentId}
        projectId={props.projectId}
        links={requirement.decisionLinks ?? []}
        canEdit={props.canEditLinks}
        onChange={(decisionLinks) => update({ decisionLinks })}
      />
      <Button
        type="button"
        size="xs"
        variant="ghost"
        className="justify-self-end"
        disabled={props.disabled}
        onClick={remove}
      >
        <T>Remove requirement</T>
      </Button>
    </div>
  );
});
