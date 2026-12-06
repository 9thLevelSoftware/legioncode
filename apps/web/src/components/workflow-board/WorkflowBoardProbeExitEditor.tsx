import type {
  WorkflowBoardPlannedCheck,
  WorkflowBoardStrategyMetadata,
  WorkflowBoardTaskContract,
} from "@legioncode/contracts";
import { T, useGT } from "gt-react";

import { Button } from "../ui/button";
import { Checkbox } from "../ui/checkbox";
import { WorkflowBoardSelectField } from "./WorkflowBoardFormFields";

export function WorkflowBoardProbeExitEditor(props: {
  readonly metadata: WorkflowBoardStrategyMetadata;
  readonly checks: readonly WorkflowBoardPlannedCheck[];
  readonly tasks: readonly WorkflowBoardTaskContract[];
  readonly disabled: boolean;
  readonly onChange: (metadata: WorkflowBoardStrategyMetadata) => void;
}) {
  const gt = useGT();
  const { metadata } = props;
  const probe = props.tasks.find((task) => task.taskId === metadata.probeTaskId?.trim());
  const options = props.checks.filter(
    (check) =>
      check.id.trim() &&
      probe?.verificationCommands?.some(
        (command) =>
          command.length === check.argv.length &&
          command.every((arg, index) => arg === check.argv[index]),
      ),
  );
  const dependents = metadata.dependentTaskIds ?? [];
  const exit = metadata.probeExitCriterion;
  return (
    <fieldset className="grid gap-2 rounded-md border p-3 text-xs" disabled={props.disabled}>
      <legend className="px-1 font-medium">
        <T>Probe exit criterion</T>
      </legend>
      {options.length ? (
        <WorkflowBoardSelectField
          label={gt("Probe exit check")}
          value={exit?.checkId ?? ""}
          options={options.map((check) => check.id.trim())}
          labelFor={(id) => id}
          onChange={(checkId) =>
            props.onChange({ ...metadata, probeExitCriterion: { checkId, expectedExitCode: 0 } })
          }
        />
      ) : (
        <p className="text-muted-foreground">
          <T>Give the probe task and a planned check the same command to use it here.</T>
        </p>
      )}
      {exit ? (
        <>
          <p className="text-muted-foreground">
            <T>
              Dependent tasks wait for a current passing run of this check from the probe attempt.
            </T>
          </p>
          <fieldset className="grid gap-1">
            <legend className="mb-1 font-medium">
              <T>Tasks that depend on the probe</T>
            </legend>
            {props.tasks
              .filter((task) => task.taskId !== metadata.probeTaskId?.trim())
              .map((task) => (
                <label key={task.taskId} className="flex items-center gap-2">
                  <Checkbox
                    checked={dependents.includes(task.taskId)}
                    onCheckedChange={(checked) =>
                      props.onChange({
                        ...metadata,
                        dependentTaskIds: checked
                          ? [...dependents, task.taskId]
                          : dependents.filter((id) => id !== task.taskId),
                      })
                    }
                  />
                  {task.taskId} · {task.title}
                </label>
              ))}
          </fieldset>
          <div>
            <Button
              type="button"
              variant="outline"
              size="sm"
              onClick={() => props.onChange({ ...metadata, probeExitCriterion: null })}
            >
              <T>Remove probe exit check</T>
            </Button>
          </div>
        </>
      ) : null}
    </fieldset>
  );
}
