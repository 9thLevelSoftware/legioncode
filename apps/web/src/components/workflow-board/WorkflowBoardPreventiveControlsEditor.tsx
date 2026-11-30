import type { WorkflowBoardRequiredPreventiveControl } from "@legioncode/contracts";
import { T, useGT, Var } from "gt-react";
import { useId, useState } from "react";

import { Button } from "../ui/button";
import { Select, SelectItem, SelectPopup, SelectTrigger, SelectValue } from "../ui/select";

export function WorkflowBoardPreventiveControlsEditor({
  controls,
  checks,
  disabled,
  onChange,
}: {
  readonly controls: readonly WorkflowBoardRequiredPreventiveControl[];
  readonly checks: readonly { readonly id: string }[];
  readonly disabled: boolean;
  readonly onChange: (controls: readonly WorkflowBoardRequiredPreventiveControl[]) => void;
}) {
  const gt = useGT();
  const titleId = useId();
  const checkId = useId();
  const [selected, setSelected] = useState<string | null>(null);
  const candidates = [...new Set(checks.map((check) => check.id.trim()).filter(Boolean))].filter(
    (id) => !controls.some((control) => control.stage === "check" && control.checkId === id),
  );
  const missing = controls.some(
    (control) =>
      control.stage === "check" && !checks.some((check) => check.id.trim() === control.checkId),
  );
  const canAdd = !disabled && controls.length < 16;

  return (
    <section aria-labelledby={titleId} className="grid gap-2 rounded-lg border p-3">
      <h3 id={titleId} className="text-sm font-medium">
        <T>Required network denial</T>
      </h3>
      <p className="text-xs text-muted-foreground">
        <T>
          Provider Execute and Review cannot meet this requirement. Checks require the isolated
          Linux route.
        </T>
      </p>
      {controls.length ? (
        <ul className="grid gap-1 text-xs">
          {controls.map((control, index) => {
            const label =
              control.stage === "check"
                ? control.checkId
                : control.stage === "execute"
                  ? gt("Execute")
                  : gt("Review");
            return (
              <li
                className="flex items-center justify-between gap-2"
                key={control.stage === "check" ? `check:${control.checkId}` : control.stage}
              >
                <span className="wrap-anywhere">
                  {control.stage === "check" ? (
                    <T>
                      Check <Var>{label}</Var>
                    </T>
                  ) : (
                    label
                  )}
                </span>
                <Button
                  type="button"
                  size="xs"
                  variant="outline"
                  disabled={disabled}
                  aria-label={gt("Remove network denial for {target}", { target: label })}
                  onClick={() => onChange(controls.filter((_, other) => index !== other))}
                >
                  <T>Remove</T>
                </Button>
              </li>
            );
          })}
        </ul>
      ) : null}
      {missing ? (
        <p role="status" className="text-xs text-destructive">
          <T>A required network denial Check is missing from this Plan.</T>
        </p>
      ) : null}
      <div className="flex flex-wrap items-center gap-2">
        <Button
          type="button"
          size="xs"
          variant="outline"
          disabled={!canAdd || controls.some((control) => control.stage === "execute")}
          onClick={() => onChange([...controls, { control: "networkDenied", stage: "execute" }])}
        >
          <T>Require for Execute</T>
        </Button>
        <Button
          type="button"
          size="xs"
          variant="outline"
          disabled={!canAdd || controls.some((control) => control.stage === "review")}
          onClick={() => onChange([...controls, { control: "networkDenied", stage: "review" }])}
        >
          <T>Require for Review</T>
        </Button>
      </div>
      {candidates.length ? (
        <div className="flex flex-wrap items-end gap-2">
          <div className="grid gap-1">
            <label htmlFor={checkId} className="text-xs">
              <T>Check requiring network denial</T>
            </label>
            <Select value={selected} onValueChange={setSelected}>
              <SelectTrigger id={checkId} disabled={!canAdd}>
                <SelectValue placeholder={gt("Select a Check")} />
              </SelectTrigger>
              <SelectPopup>
                {candidates.map((id) => (
                  <SelectItem key={id} value={id}>
                    {id}
                  </SelectItem>
                ))}
              </SelectPopup>
            </Select>
          </div>
          <Button
            type="button"
            size="xs"
            variant="outline"
            disabled={!canAdd || selected === null || !candidates.includes(selected)}
            onClick={() => {
              if (!selected || !candidates.includes(selected)) return;
              onChange([
                ...controls,
                { control: "networkDenied", stage: "check", checkId: selected },
              ]);
              setSelected(null);
            }}
          >
            <T>Require for Check</T>
          </Button>
        </div>
      ) : null}
    </section>
  );
}
