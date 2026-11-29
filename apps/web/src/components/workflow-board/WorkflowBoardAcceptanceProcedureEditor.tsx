import type { WorkflowBoardAcceptanceProcedure } from "@legioncode/contracts";
import { T, useGT } from "gt-react";

import { Input } from "../ui/input";
import { Select, SelectItem, SelectPopup, SelectTrigger, SelectValue } from "../ui/select";
import { Textarea } from "../ui/textarea";

export function WorkflowBoardAcceptanceProcedureEditor(props: {
  readonly stdoutEqualsSupported?: boolean;
  readonly checkObservationSupported?: boolean;
  readonly value: WorkflowBoardAcceptanceProcedure;
  readonly disabled: boolean;
  readonly onChange: (value: WorkflowBoardAcceptanceProcedure) => void;
}) {
  const gt = useGT();
  const value = props.value;
  const expected = value.expectedObservation;
  const linkedCheck = expected.kind === "stdoutEquals" || expected.kind === "checkObservation";
  const field = (label: string, text: string, update: (text: string) => void) => (
    <label className="flex flex-col gap-1 text-xs">
      {label}
      <Input size="sm" value={text} disabled={props.disabled} onValueChange={update} />
    </label>
  );
  return (
    <div className="flex flex-col gap-2 rounded-md border p-3">
      <p className="text-xs font-semibold">
        <T>Acceptance procedure intent</T>
      </p>
      {field(gt("Procedure ID"), value.id, (id) => props.onChange({ ...value, id }))}
      <label className="flex flex-col gap-1 text-xs">
        <T>Acceptance procedure steps</T>
        <Textarea
          rows={3}
          value={value.procedure}
          disabled={props.disabled}
          onChange={(event) => props.onChange({ ...value, procedure: event.target.value })}
        />
      </label>
      <Select
        value={expected.kind}
        disabled={props.disabled}
        onValueChange={(kind) => {
          if (
            kind === "exitCode" ||
            kind === "observation" ||
            (kind === "stdoutEquals" && props.stdoutEqualsSupported) ||
            (kind === "checkObservation" && props.checkObservationSupported)
          )
            props.onChange({
              ...value,
              ...(kind === "stdoutEquals" || kind === "checkObservation"
                ? { phase: "preDelivery" as const, boundary: "real" as const, fixtures: [] }
                : {}),
              expectedObservation: kind === "exitCode" ? { kind, exitCode: 0 } : { kind, text: "" },
            });
        }}
      >
        <SelectTrigger size="sm" aria-label={gt("Expected observation type")}>
          <SelectValue>
            {expected.kind === "exitCode"
              ? gt("Exit code zero")
              : expected.kind === "stdoutEquals"
                ? gt("Exact stdout")
                : expected.kind === "checkObservation"
                  ? gt("Check and human observation")
                  : gt("Human observation")}
          </SelectValue>
        </SelectTrigger>
        <SelectPopup>
          <SelectItem value="exitCode">
            <T>Exit code zero</T>
          </SelectItem>
          {props.stdoutEqualsSupported ? (
            <SelectItem value="stdoutEquals">
              <T>Exact stdout</T>
            </SelectItem>
          ) : null}
          {props.checkObservationSupported ? (
            <SelectItem value="checkObservation">
              <T>Check and human observation</T>
            </SelectItem>
          ) : null}
          <SelectItem value="observation">
            <T>Human observation</T>
          </SelectItem>
        </SelectPopup>
      </Select>
      {expected.kind === "observation" || expected.kind === "checkObservation"
        ? field(gt("Expected observation"), expected.text, (text) =>
            props.onChange({ ...value, expectedObservation: { kind: expected.kind, text } }),
          )
        : null}
      {expected.kind === "checkObservation" ? (
        <p className="text-xs text-muted-foreground">
          <T>Run all linked checks, then record what you observed against this procedure.</T>
        </p>
      ) : null}
      {value.expectedObservation.kind === "stdoutEquals" ? (
        <label className="flex flex-col gap-1 text-xs">
          <T>Exact stdout</T>
          <Textarea
            rows={4}
            value={value.expectedObservation.text}
            disabled={props.disabled || !props.stdoutEqualsSupported}
            onChange={(event) =>
              props.onChange({
                ...value,
                expectedObservation: { kind: "stdoutEquals", text: event.target.value },
              })
            }
          />
          <span className="text-muted-foreground">
            <T>
              Complete stdout must match exactly after exit code zero. Editing uses LF line endings;
              spaces and the final newline are significant. Existing text is preserved until edited.
            </T>
          </span>
          <span className="font-mono text-muted-foreground">
            {JSON.stringify(value.expectedObservation.text)}
          </span>
        </label>
      ) : null}
      <Select
        value={value.phase}
        disabled={props.disabled || linkedCheck}
        onValueChange={(phase) => {
          if (phase === "preDelivery" || phase === "postDelivery" || phase === "ongoing")
            props.onChange({ ...value, phase });
        }}
      >
        <SelectTrigger size="sm" aria-label={gt("Observation phase")}>
          <SelectValue>
            {value.phase === "preDelivery"
              ? gt("Before delivery")
              : value.phase === "postDelivery"
                ? gt("After delivery")
                : gt("Ongoing")}
          </SelectValue>
        </SelectTrigger>
        <SelectPopup>
          <SelectItem value="preDelivery">
            <T>Before delivery</T>
          </SelectItem>
          <SelectItem value="postDelivery">
            <T>After delivery</T>
          </SelectItem>
          <SelectItem value="ongoing">
            <T>Ongoing</T>
          </SelectItem>
        </SelectPopup>
      </Select>
      <Select
        value={value.boundary}
        disabled={props.disabled || linkedCheck}
        onValueChange={(boundary) => {
          if (boundary === "real" || boundary === "simulated")
            props.onChange({ ...value, boundary });
        }}
      >
        <SelectTrigger size="sm" aria-label={gt("Planned observation boundary")}>
          <SelectValue>{value.boundary === "real" ? gt("Real") : gt("Simulated")}</SelectValue>
        </SelectTrigger>
        <SelectPopup>
          <SelectItem value="real">
            <T>Real</T>
          </SelectItem>
          <SelectItem value="simulated">
            <T>Simulated</T>
          </SelectItem>
        </SelectPopup>
      </Select>
      <label className="flex flex-col gap-1 text-xs">
        <T>Fixture references (one per line)</T>
        <Textarea
          rows={2}
          disabled={props.disabled || linkedCheck}
          value={value.fixtures.join("\n")}
          onChange={(event) =>
            props.onChange({ ...value, fixtures: event.target.value.split("\n") })
          }
        />
      </label>
      {field(gt("Applicability condition"), value.applicabilityCondition ?? "", (text) => {
        const { applicabilityCondition: _removed, ...rest } = value;
        props.onChange(text.trim() ? { ...rest, applicabilityCondition: text } : rest);
      })}
      {field(gt("Observation window"), value.observationWindow ?? "", (text) => {
        const { observationWindow: _removed, ...rest } = value;
        props.onChange(text.trim() ? { ...rest, observationWindow: text } : rest);
      })}
      <p className="text-xs text-muted-foreground">
        <T>
          Intent alone is not evidence. Simulated, later, ongoing, or unsupported observations
          remain pending.
        </T>
      </p>
    </div>
  );
}
