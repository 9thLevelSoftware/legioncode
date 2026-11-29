import type { ProductReleaseNativeCheck } from "@legioncode/contracts";
import { T, useGT } from "gt-react";

import { Button } from "../ui/button";
import { Checkbox } from "../ui/checkbox";
import { WorkflowBoardTextField } from "./WorkflowBoardFormFields";
import { formatArgvTokens, parseArgvTokens } from "./workflowBoard.logic";

export function WorkflowBoardReleaseNativeCheckEditor(props: {
  readonly check: ProductReleaseNativeCheck | undefined;
  readonly preDelivery: boolean;
  readonly disabled: boolean;
  readonly onChange: (check: ProductReleaseNativeCheck | null) => void;
}) {
  const gt = useGT();
  const check = props.check;
  if (check === undefined) {
    return props.preDelivery ? (
      <Button
        type="button"
        size="sm"
        variant="outline"
        disabled={props.disabled}
        onClick={() => props.onChange({ argv: [""], expectedExitCode: 0 })}
      >
        <T>Add native release check</T>
      </Button>
    ) : null;
  }
  return (
    <fieldset className="grid gap-2 rounded-md border p-3" disabled={props.disabled}>
      <legend className="px-1 font-medium">
        <T>Native release check</T>
      </legend>
      <p className="text-xs text-muted-foreground">
        <T>Run the approved command from the exact committed release source before delivery.</T>
      </p>
      <WorkflowBoardTextField
        label={gt("Release check command")}
        value={formatArgvTokens(check.argv)}
        onChange={(text) => {
          const [program, ...args] = parseArgvTokens(text);
          props.onChange({ ...check, argv: [program ?? "", ...args] });
        }}
      />
      <WorkflowBoardTextField
        label={gt("Expected exit code")}
        value={Number.isNaN(check.expectedExitCode) ? "" : String(check.expectedExitCode)}
        onChange={(value) =>
          props.onChange({
            ...check,
            expectedExitCode: value.trim() === "" ? Number.NaN : Number(value),
          })
        }
      />
      <label className="flex items-center gap-2 text-sm">
        <Checkbox
          checked={check.expectedStdout !== undefined}
          onCheckedChange={(match) => {
            const { expectedStdout, ...rest } = check;
            props.onChange(match ? { ...rest, expectedStdout: expectedStdout ?? "" } : rest);
          }}
        />
        <T>Match complete standard output</T>
      </label>
      {check.expectedStdout === undefined ? null : (
        <WorkflowBoardTextField
          label={gt("Expected standard output")}
          rows={3}
          value={check.expectedStdout}
          onChange={(expectedStdout) => props.onChange({ ...check, expectedStdout })}
        />
      )}
      {props.preDelivery ? null : (
        <p role="alert">
          <T>Run native release checks before delivery.</T>
        </p>
      )}
      <div>
        <Button type="button" size="sm" variant="ghost" onClick={() => props.onChange(null)}>
          <T>Remove native release check</T>
        </Button>
      </div>
    </fieldset>
  );
}
