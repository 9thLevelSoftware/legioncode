import type {
  WorkflowBoardExclusiveResource,
  WorkflowBoardResourceKind,
  WorkflowBoardTaskContract,
} from "@legioncode/contracts";
import { T, useGT, Var } from "gt-react";
import { useId } from "react";

import { Badge } from "../ui/badge";
import { Button } from "../ui/button";
import { Input } from "../ui/input";
import { WorkflowBoardSelectField } from "./WorkflowBoardFormFields";
import { workflowBoardResourceIssue } from "./WorkflowBoardExclusiveResources.logic";

const kinds = ["sharedSchema", "port", "database", "generatedOutput", "deploymentTarget"] as const;
function kindLabel(kind: WorkflowBoardResourceKind, gt: ReturnType<typeof useGT>) {
  switch (kind) {
    case "sharedSchema":
      return gt("Shared schema");
    case "port":
      return gt("Port");
    case "database":
      return gt("Database");
    case "generatedOutput":
      return gt("Generated output");
    case "deploymentTarget":
      return gt("Deployment target");
  }
}

export function WorkflowBoardExclusiveResourcesEditor(props: {
  readonly resources: readonly WorkflowBoardExclusiveResource[];
  readonly tasks: readonly WorkflowBoardTaskContract[];
  readonly available: boolean;
  readonly changed: boolean;
  readonly disabled: boolean;
  readonly onChange: (resources: readonly WorkflowBoardExclusiveResource[]) => void;
}) {
  const gt = useGT();
  const id = useId();
  const editing = props.available && !props.disabled;
  const update = (index: number, patch: Partial<WorkflowBoardExclusiveResource>) => {
    if (editing)
      props.onChange(
        props.resources.map((row, item) => (item === index ? { ...row, ...patch } : row)),
      );
  };
  if (!props.available && props.resources.length === 0) return null;
  return (
    <fieldset className="grid gap-3 rounded-lg border p-3 text-sm" disabled={!editing}>
      <legend className="px-1 font-medium">
        <T>Exclusive resources</T>
      </legend>
      <div className="flex flex-wrap gap-2">
        <Badge variant="outline" size="sm">
          <T>
            Declarations: <Var>{props.resources.length}</Var>
          </T>
        </Badge>
        {props.changed ? (
          <Badge variant="warning" size="sm">
            <T>Unsaved resource changes</T>
          </Badge>
        ) : null}
      </div>
      <p className="text-xs text-muted-foreground">
        <T>
          Use the same kind and key for tasks that share a resource. Save and approve the Plan to
          apply these declarations.
        </T>
      </p>
      {!props.available ? (
        <p role="note">
          <T>This host cannot edit exclusive resources.</T>
        </p>
      ) : null}
      {props.resources.map((row, index) => {
        const issue = workflowBoardResourceIssue(props.resources, props.tasks, index);
        const taskIds = [...new Set([...props.tasks.map((task) => task.taskId), row.taskId])];
        const label = gt("Resource key {number}", { number: index + 1 });
        const errorId = `${id}-issue-${index}`;
        return (
          // oxlint-disable-next-line react/no-array-index-key -- Controlled rows have no immutable ID; editable fields must not remount on each keystroke.
          <div key={index} className="grid min-w-0 gap-2 border-t pt-3">
            <div className="grid gap-2 sm:grid-cols-3">
              <WorkflowBoardSelectField
                label={gt("Resource task {number}", { number: index + 1 })}
                value={row.taskId}
                options={taskIds}
                labelFor={(taskId) => taskId}
                onChange={(taskId) => update(index, { taskId })}
              />
              <WorkflowBoardSelectField
                label={gt("Resource kind {number}", { number: index + 1 })}
                value={row.kind}
                options={kinds}
                labelFor={(kind) => kindLabel(kind, gt)}
                onChange={(kind) => update(index, { kind })}
              />
              <label className="grid gap-1.5 text-xs font-medium">
                {label}
                <Input
                  size="sm"
                  value={row.key}
                  maxLength={96}
                  aria-label={label}
                  aria-invalid={issue !== null}
                  aria-describedby={issue ? errorId : undefined}
                  onValueChange={(key) => update(index, { key })}
                />
              </label>
            </div>
            <p className="text-xs text-muted-foreground">
              {row.kind === "port" ? (
                <T>
                  Use tcp:1 through tcp:65535 or udp:1 through udp:65535, without leading zeros.
                </T>
              ) : (
                <T>
                  Use lowercase ASCII keys up to 96 characters. Start and end with a letter or
                  digit; internal . - _ : are allowed.
                </T>
              )}
            </p>
            {issue ? (
              <p id={errorId} role="alert" className="text-xs text-destructive">
                {issue === "task" ? (
                  <T>Choose a task that exists in this Plan.</T>
                ) : issue === "duplicate" ? (
                  <T>This task already declares that resource.</T>
                ) : row.kind === "port" ? (
                  <T>Enter a canonical TCP or UDP port key.</T>
                ) : (
                  <T>Enter a canonical lowercase resource key.</T>
                )}
              </p>
            ) : null}
            {props.available ? (
              <div>
                <Button
                  type="button"
                  variant="ghost"
                  size="xs"
                  disabled={!editing}
                  onClick={() => {
                    if (editing)
                      props.onChange(props.resources.filter((_, item) => item !== index));
                  }}
                >
                  {gt("Remove resource {number}", { number: index + 1 })}
                </Button>
              </div>
            ) : null}
          </div>
        );
      })}
      {props.available ? (
        <div>
          <Button
            type="button"
            variant="outline"
            size="sm"
            disabled={!editing || props.tasks.length === 0 || props.resources.length >= 64}
            onClick={() => {
              const task = props.tasks[0];
              if (editing && task && props.resources.length < 64)
                props.onChange([
                  ...props.resources,
                  { taskId: task.taskId, kind: "sharedSchema", key: "" },
                ]);
            }}
          >
            <T>Add resource</T>
          </Button>
        </div>
      ) : null}
      {props.available && props.tasks.length === 0 ? (
        <p className="text-xs text-muted-foreground">
          <T>Add a task before declaring a resource.</T>
        </p>
      ) : null}
    </fieldset>
  );
}
