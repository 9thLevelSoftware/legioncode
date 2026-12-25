import type { ProductTargetContent, WorkflowBoardCardSummary } from "@legioncode/contracts";
import { T, Var } from "gt-react";

import { Badge } from "../ui/badge";
import { Button } from "../ui/button";

export function WorkflowBoardProductCardLinks(props: {
  readonly card: WorkflowBoardCardSummary;
  readonly capabilities: ProductTargetContent["capabilities"];
  readonly selected: ReadonlyArray<string>;
  readonly saved: boolean;
  readonly changed: boolean;
  readonly disabled: boolean;
  readonly onSelect: (capabilityIds: string[]) => void;
  readonly onSave: () => void;
}) {
  const { card, selected } = props;
  return (
    <div className="flex flex-col gap-2 rounded-lg border p-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <span className="text-sm font-medium">{card.title}</span>
        {props.saved ? (
          <Badge variant="secondary" size="sm">
            <T>Linked</T>
          </Badge>
        ) : (
          <Badge variant="outline" size="sm">
            <T>Legacy card</T>
          </Badge>
        )}
      </div>
      <fieldset disabled={props.disabled} className="flex flex-wrap gap-x-4 gap-y-2">
        <legend className="sr-only">
          <T>
            Capabilities for <Var>{card.title}</Var>
          </T>
        </legend>
        {props.capabilities.map((capability) => (
          <label key={capability.id} className="inline-flex items-center gap-2 text-xs">
            <input
              type="checkbox"
              checked={selected.includes(capability.id)}
              onChange={(event) => {
                const checked = event.currentTarget.checked;
                props.onSelect(
                  checked
                    ? [...new Set([...selected, capability.id])]
                    : selected.filter((id) => id !== capability.id),
                );
              }}
            />
            {capability.title || capability.id}
          </label>
        ))}
      </fieldset>
      <Button
        type="button"
        size="xs"
        variant="outline"
        className="self-end"
        disabled={props.disabled || !props.changed}
        onClick={props.onSave}
      >
        <T>Save links</T>
      </Button>
    </div>
  );
}
