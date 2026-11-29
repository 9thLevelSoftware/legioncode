import { useId } from "react";

import { Input } from "../ui/input";
import { Select, SelectItem, SelectPopup, SelectTrigger, SelectValue } from "../ui/select";
import { Textarea } from "../ui/textarea";

export function WorkflowBoardTextField(props: {
  readonly label: string;
  readonly value: string;
  readonly onChange: (value: string) => void;
  readonly rows?: number;
}) {
  const id = useId();
  return (
    <div className="flex min-w-0 flex-col gap-1.5">
      <label htmlFor={id} className="text-xs font-medium">
        {props.label}
      </label>
      {props.rows === undefined ? (
        <Input
          id={id}
          value={props.value}
          onChange={(event) => props.onChange(event.currentTarget.value)}
        />
      ) : (
        <Textarea
          id={id}
          value={props.value}
          rows={props.rows}
          onChange={(event) => props.onChange(event.currentTarget.value)}
        />
      )}
    </div>
  );
}

export function WorkflowBoardSelectField<T extends string>(props: {
  readonly label: string;
  readonly value: T;
  readonly options: ReadonlyArray<T>;
  readonly labelFor: (value: T) => string;
  readonly onChange: (value: T) => void;
}) {
  const id = useId();
  return (
    <div className="flex flex-col gap-1.5">
      <label htmlFor={id} className="text-xs font-medium">
        {props.label}
      </label>
      <Select
        value={props.value}
        items={props.options.map((value) => ({ value, label: props.labelFor(value) }))}
        onValueChange={(value) => {
          if (value !== null) props.onChange(value);
        }}
      >
        <SelectTrigger id={id}>
          <SelectValue />
        </SelectTrigger>
        <SelectPopup>
          {props.options.map((value) => (
            <SelectItem key={value} value={value}>
              {props.labelFor(value)}
            </SelectItem>
          ))}
        </SelectPopup>
      </Select>
    </div>
  );
}
