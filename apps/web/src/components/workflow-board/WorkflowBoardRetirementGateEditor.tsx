import type {
  EnvironmentId,
  ProjectId,
  WorkflowBoardPlannedCheck,
  WorkflowBoardStrategyMetadata,
  WorkflowBoardTaskContract,
  WorkflowCardId,
} from "@legioncode/contracts";
import { T, useGT } from "gt-react";

import { Button } from "../ui/button";
import { WorkflowBoardDesignSourceInputs } from "./WorkflowBoardDesignSourceInputs";
import { WorkflowBoardSelectField } from "./WorkflowBoardFormFields";

const roles = ["unassigned", "compatibility", "transition", "retirement"] as const;
type Role = (typeof roles)[number];

function roleLabel(role: Role, gt: ReturnType<typeof useGT>) {
  switch (role) {
    case "unassigned":
      return gt("Unassigned");
    case "compatibility":
      return gt("Compatibility");
    case "transition":
      return gt("Transition");
    case "retirement":
      return gt("Retirement");
  }
}

export function WorkflowBoardRetirementGateEditor(props: {
  readonly environmentId: EnvironmentId;
  readonly projectId: ProjectId;
  readonly cardId: WorkflowCardId;
  readonly metadata: WorkflowBoardStrategyMetadata;
  readonly checks: readonly WorkflowBoardPlannedCheck[];
  readonly tasks: readonly WorkflowBoardTaskContract[];
  readonly disabled: boolean;
  readonly onChange: (metadata: WorkflowBoardStrategyMetadata) => void;
}) {
  const gt = useGT();
  const { metadata } = props;
  const gate = metadata.retirementGate;
  if (!gate) {
    return (
      <div>
        <Button
          type="button"
          size="sm"
          variant="outline"
          disabled={props.disabled}
          onClick={() =>
            props.onChange({
              ...metadata,
              retirementGate: { taskChecks: [], prerequisiteInputs: [] },
            })
          }
        >
          <T>Require retirement evidence</T>
        </Button>
      </div>
    );
  }
  const values = {
    compatibility: metadata.compatibilityTaskIds ?? [],
    transition: metadata.transitionTaskIds ?? [],
    retirement: metadata.retirementTaskIds ?? [],
  };
  const assignRole = (taskId: string, role: Role) => {
    const update = (existing: readonly string[], target: Role) =>
      role === target
        ? [...existing.filter((id) => id !== taskId), taskId]
        : existing.filter((id) => id !== taskId);
    props.onChange({
      ...metadata,
      compatibilityTaskIds: update(values.compatibility, "compatibility"),
      transitionTaskIds: update(values.transition, "transition"),
      retirementTaskIds: update(values.retirement, "retirement"),
      retirementGate: {
        ...gate,
        taskChecks:
          role === "compatibility" || role === "transition"
            ? gate.taskChecks
            : gate.taskChecks.filter((entry) => entry.taskId !== taskId),
      },
    });
  };
  return (
    <fieldset
      className="grid min-w-0 gap-3 rounded-md border p-3 text-xs"
      disabled={props.disabled}
    >
      <legend className="px-1 font-medium">
        <T>Retirement evidence</T>
      </legend>
      <p className="text-muted-foreground">
        <T>
          Retirement waits for completed compatibility and transition tasks, their current passing
          checks, and the exact prerequisite files.
        </T>
      </p>
      {props.tasks.map((task) => {
        const id = task.taskId;
        const role = values.compatibility.includes(id)
          ? "compatibility"
          : values.transition.includes(id)
            ? "transition"
            : values.retirement.includes(id)
              ? "retirement"
              : "unassigned";
        const check = gate.taskChecks.find((row) => row.taskId === id);
        const assignedElsewhere = new Set(
          gate.taskChecks.filter((row) => row.taskId !== id).map((row) => row.checkId),
        );
        const matches = props.checks.filter(
          (row) =>
            row.id.trim() &&
            !assignedElsewhere.has(row.id.trim()) &&
            task.verificationCommands?.some(
              (command) =>
                command.length === row.argv.length &&
                command.every((arg, index) => arg === row.argv[index]),
            ),
        );
        return (
          <div key={id} className="grid gap-2 border-t pt-2 sm:grid-cols-2">
            <WorkflowBoardSelectField
              label={gt("Migration role for {task}", { task: id })}
              value={role}
              options={roles}
              labelFor={(value) => roleLabel(value, gt)}
              onChange={(value) => assignRole(id, value)}
            />
            {role === "compatibility" || role === "transition" ? (
              matches.length ? (
                <WorkflowBoardSelectField
                  label={gt("Evidence check for {task}", { task: id })}
                  value={check?.checkId ?? ""}
                  options={matches.map((row) => row.id.trim())}
                  labelFor={(item) => item}
                  onChange={(checkId) =>
                    props.onChange({
                      ...metadata,
                      retirementGate: {
                        ...gate,
                        taskChecks: [
                          ...gate.taskChecks.filter((row) => row.taskId !== id),
                          { taskId: id, checkId, expectedExitCode: 0 },
                        ],
                      },
                    })
                  }
                />
              ) : (
                <p className="self-center text-muted-foreground">
                  <T>Give this task its own planned check with the same command.</T>
                </p>
              )
            ) : null}
          </div>
        );
      })}
      <WorkflowBoardDesignSourceInputs
        environmentId={props.environmentId}
        projectId={props.projectId}
        cardId={props.cardId}
        title={gt("Retirement prerequisite files")}
        sources={gate.prerequisiteInputs}
        busy={props.disabled}
        onChange={(prerequisiteInputs) =>
          props.onChange({
            ...metadata,
            prerequisiteEvidencePaths: prerequisiteInputs.map((input) => input.path),
            retirementGate: { ...gate, prerequisiteInputs },
          })
        }
      />
      <div>
        <Button
          type="button"
          variant="outline"
          size="sm"
          onClick={() => props.onChange({ ...metadata, retirementGate: null })}
        >
          <T>Remove retirement evidence requirement</T>
        </Button>
      </div>
    </fieldset>
  );
}
