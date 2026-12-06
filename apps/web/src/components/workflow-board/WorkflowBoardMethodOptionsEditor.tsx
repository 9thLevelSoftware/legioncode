import {
  type AcceptanceMethodCatalogEntry,
  type AcceptanceMethodOption,
  type WorkflowBoardAcEvidenceMapping,
  type WorkflowBoardAcceptanceCriterion,
  type WorkflowBoardTaskContract,
  type WorkflowBoardPlannedCheck,
} from "@legioncode/contracts";
import {
  isAcceptanceMethodCatalogValidForPlan,
  normalizeAcEvidenceMappings,
} from "@legioncode/client-runtime/workflow-board";
import { T, useGT } from "gt-react";
import { useState, type ReactNode } from "react";

import { randomUUID } from "../../lib/utils";
import { Button } from "../ui/button";
import { Checkbox } from "../ui/checkbox";
import { Input } from "../ui/input";
import { Select, SelectTrigger, SelectValue, SelectPopup, SelectItem } from "../ui/select";

export type DraftMethodOption = AcceptanceMethodOption & { readonly _rowKey?: string };
export type DraftMethodCatalogEntry = Omit<AcceptanceMethodCatalogEntry, "methods"> & {
  readonly methods: ReadonlyArray<DraftMethodOption>;
};

export function createDraftMethodOption(
  criterion: WorkflowBoardAcceptanceCriterion,
  mapping?: WorkflowBoardAcEvidenceMapping,
): DraftMethodOption {
  const method = mapping?.method ?? "manual";
  const procedure = mapping?.acceptanceProcedure ?? {
    id: `procedure-${randomUUID()}`,
    procedure: mapping?.procedure ?? "",
    expectedObservation:
      method === "automated"
        ? { kind: "exitCode" as const, exitCode: 0 as const }
        : { kind: "observation" as const, text: "" },
    phase: "preDelivery" as const,
    boundary: "real" as const,
    fixtures: [],
    ...(criterion.notApplicableWhen ? { applicabilityCondition: criterion.notApplicableWhen } : {}),
  };
  const catalogMapping = {
    ...mapping,
    criterionId: criterion.id,
    method,
    acceptanceProcedure: procedure,
  };
  delete catalogMapping.command;
  return {
    _rowKey: randomUUID(),
    id: `method-${randomUUID()}`,
    kind: method === "automated" ? "integrationCheck" : method,
    taskIds: [],
    mapping: catalogMapping,
  };
}

export function normalizeMethodCatalog(
  entries: ReadonlyArray<DraftMethodCatalogEntry>,
): ReadonlyArray<AcceptanceMethodCatalogEntry> {
  return entries.map((entry) => ({
    criterionId: entry.criterionId,
    methods: entry.methods.map(({ _rowKey, ...method }) =>
      method.kind === "assurance"
        ? method
        : {
            ...method,
            id: method.id.trim(),
            taskIds: method.taskIds.map((id) => id.trim()),
            mapping: normalizeAcEvidenceMappings([method.mapping])[0]!,
          },
    ),
  }));
}

export function isMethodCatalogDraftValid(
  entries: ReadonlyArray<AcceptanceMethodCatalogEntry>,
  criteria: ReadonlyArray<WorkflowBoardAcceptanceCriterion>,
  tasks: ReadonlyArray<WorkflowBoardTaskContract>,
  checks: ReadonlyArray<WorkflowBoardPlannedCheck>,
): boolean {
  return isAcceptanceMethodCatalogValidForPlan({ catalog: entries, criteria, tasks, checks });
}

export function WorkflowBoardMethodOptionsEditor(props: {
  readonly entry: DraftMethodCatalogEntry;
  readonly criterion: WorkflowBoardAcceptanceCriterion;
  readonly tasks: ReadonlyArray<WorkflowBoardTaskContract>;
  readonly disabled: boolean;
  readonly onChange: (entry: DraftMethodCatalogEntry | null) => void;
  readonly renderMapping: (
    mapping: WorkflowBoardAcEvidenceMapping,
    onChange: (mapping: WorkflowBoardAcEvidenceMapping) => void,
  ) => ReactNode;
}) {
  const gt = useGT();
  const update = (index: number, next: DraftMethodOption) =>
    props.onChange({
      ...props.entry,
      methods: props.entry.methods.map((method, at) =>
        at === index ? { ...next, _rowKey: method._rowKey ?? method.id } : method,
      ),
    });
  return (
    <section className="grid gap-3 rounded-md border p-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h4 className="text-sm font-medium">
          {props.criterion.id}: {props.criterion.text}
        </h4>
        <Button
          type="button"
          size="xs"
          variant="outline"
          disabled={props.disabled}
          onClick={() => props.onChange(null)}
        >
          <T>Use single mapping</T>
        </Button>
      </div>
      <p className="text-xs text-muted-foreground">
        <T>Approve alternatives in Plan. Choose the method separately before recording evidence.</T>
      </p>
      {props.entry.methods.map((method, index) => (
        <MethodOptionRow
          key={method._rowKey ?? method.id}
          method={method}
          tasks={props.tasks}
          disabled={props.disabled}
          renderMapping={props.renderMapping}
          onChange={(next) => update(index, next)}
          onRemove={
            props.entry.methods.length <= 1
              ? undefined
              : () =>
                  props.onChange({
                    ...props.entry,
                    methods: props.entry.methods.filter((_, at) => at !== index),
                  })
          }
        />
      ))}
      <div>
        <Button
          type="button"
          size="xs"
          variant="outline"
          disabled={props.disabled || props.entry.methods.length >= 8}
          onClick={() =>
            props.onChange({
              ...props.entry,
              methods: [...props.entry.methods, createDraftMethodOption(props.criterion)],
            })
          }
        >
          <T>Add method</T>
        </Button>
      </div>
      {props.entry.methods.length === 0 ? (
        <p role="alert" className="text-xs">
          {gt("Add at least one method or use a single mapping.")}
        </p>
      ) : null}
    </section>
  );
}

function MethodOptionRow(props: {
  readonly method: DraftMethodOption;
  readonly tasks: ReadonlyArray<WorkflowBoardTaskContract>;
  readonly disabled: boolean;
  readonly onChange: (method: DraftMethodOption) => void;
  readonly onRemove: (() => void) | undefined;
  readonly renderMapping: (
    mapping: WorkflowBoardAcEvidenceMapping,
    onChange: (mapping: WorkflowBoardAcEvidenceMapping) => void,
  ) => ReactNode;
}) {
  const gt = useGT();
  const [open, setOpen] = useState(props.method._rowKey !== undefined);
  const method = props.method;
  if (method.kind === "assurance") {
    return (
      <div className="grid gap-1 rounded border p-3 text-xs">
        <p className="font-medium">
          <T>Component assurance</T> · {method.id}
        </p>
        <p>
          {method.assurance.predicate.validatorId} · {method.assurance.expectedObservation}
        </p>
      </div>
    );
  }
  const label = (kind: AcceptanceMethodOption["kind"]) =>
    kind === "taskCheck"
      ? gt("Task check")
      : kind === "integrationCheck"
        ? gt("Integration check")
        : kind === "manual"
          ? gt("Manual")
          : gt("External");
  return (
    <details
      open={open}
      onToggle={(event) => setOpen(event.currentTarget.open)}
      className="rounded border p-3"
    >
      <summary className="cursor-pointer text-xs font-medium">
        {method.id} · {label(method.kind)}
      </summary>
      {open ? (
        <div className="mt-3 grid gap-3">
          <label className="grid gap-1 text-xs">
            <T>Method ID</T>
            <Input
              size="sm"
              value={method.id}
              disabled={props.disabled}
              onValueChange={(id) => props.onChange({ ...method, id })}
            />
          </label>
          <label className="grid gap-1 text-xs">
            <T>Method kind</T>
            <Select
              value={method.kind}
              disabled={props.disabled}
              onValueChange={(kind) => {
                const procedure = method.mapping.acceptanceProcedure;
                if (
                  kind === "manual" ||
                  kind === "external" ||
                  kind === "taskCheck" ||
                  kind === "integrationCheck"
                )
                  props.onChange({
                    ...method,
                    kind,
                    mapping: {
                      ...method.mapping,
                      method: kind === "manual" || kind === "external" ? kind : "automated",
                      ...((kind === "manual" || kind === "external") &&
                      (procedure?.expectedObservation.kind === "stdoutEquals" ||
                        procedure?.expectedObservation.kind === "checkObservation")
                        ? {
                            acceptanceProcedure: {
                              ...procedure,
                              expectedObservation: { kind: "observation" as const, text: "" },
                            },
                          }
                        : {}),
                    },
                  });
              }}
            >
              <SelectTrigger size="sm" aria-label={gt("Method kind")}>
                <SelectValue>{label(method.kind)}</SelectValue>
              </SelectTrigger>
              <SelectPopup>
                {(["taskCheck", "integrationCheck", "manual", "external"] as const).map((kind) => (
                  <SelectItem key={kind} value={kind}>
                    {label(kind)}
                  </SelectItem>
                ))}
              </SelectPopup>
            </Select>
          </label>
          <fieldset className="grid gap-1">
            <legend className="mb-1 text-xs">
              <T>Responsible tasks</T>
            </legend>
            {props.tasks.map((task) => (
              <label key={task.taskId} className="flex items-center gap-2 text-xs">
                <Checkbox
                  disabled={props.disabled}
                  checked={method.taskIds.includes(task.taskId)}
                  onCheckedChange={(checked) =>
                    props.onChange({
                      ...method,
                      taskIds: checked
                        ? [...method.taskIds, task.taskId]
                        : method.taskIds.filter((id) => id !== task.taskId),
                    })
                  }
                />
                {task.taskId}: {task.title}
              </label>
            ))}
          </fieldset>
          {props.renderMapping(method.mapping, (mapping) => props.onChange({ ...method, mapping }))}
          {props.onRemove ? (
            <div>
              <Button
                type="button"
                size="xs"
                variant="outline"
                disabled={props.disabled}
                onClick={props.onRemove}
              >
                <T>Remove method</T>
              </Button>
            </div>
          ) : null}
        </div>
      ) : null}
    </details>
  );
}
