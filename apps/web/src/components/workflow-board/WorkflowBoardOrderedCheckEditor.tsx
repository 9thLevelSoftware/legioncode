import type {
  WorkflowBoardPlannedCheck,
  WorkflowBoardTaskContract,
  WorkflowBoardTaskTestingOrderEvidence,
} from "@legioncode/contracts";
import { T, useGT } from "gt-react";

import { Button } from "../ui/button";
import { Select, SelectItem, SelectPopup, SelectTrigger, SelectValue } from "../ui/select";
import { Textarea } from "../ui/textarea";

function pathLines(text: string): [string, ...string[]] {
  const [first, ...rest] = text.split(/\r?\n/).map((path) => path.trim());
  return [first ?? "", ...rest];
}

export function WorkflowBoardOrderedCheckEditor({
  task,
  checks,
  disabled,
  onChange,
}: {
  readonly task: WorkflowBoardTaskContract;
  readonly checks: readonly WorkflowBoardPlannedCheck[];
  readonly disabled: boolean;
  readonly onChange: (evidence: WorkflowBoardTaskTestingOrderEvidence | null) => void;
}) {
  const gt = useGT();
  const evidence = task.testingIntent?.orderEvidence;
  if (!evidence && task.testingMethod === "existing-checks") return null;
  const matchingChecks = checks.filter((check) =>
    task.verificationCommands?.some(
      (command) =>
        command.length === check.argv.length && command.every((arg, i) => arg === check.argv[i]),
    ),
  );
  if (!evidence) {
    return matchingChecks.length > 0 ? (
      <div>
        <Button
          type="button"
          variant="outline"
          size="sm"
          disabled={disabled}
          onClick={() =>
            onChange({
              checkId: matchingChecks.length === 1 ? matchingChecks[0]!.id : "",
              testPaths: [""],
              implementationPaths: [""],
            })
          }
        >
          <T>Require ordered native check evidence</T>
        </Button>
      </div>
    ) : null;
  }

  return (
    <fieldset className="grid min-w-0 gap-2 rounded-md border p-3 text-xs" disabled={disabled}>
      <legend className="px-1 font-medium">
        <T>Ordered native check evidence</T>
      </legend>
      <p className="text-muted-foreground">
        <T>
          Run the same check before and after changing the implementation. The test files must stay
          the same between runs.
        </T>
      </p>
      <div className="grid gap-1">
        <span>
          <T>Planned check to run twice</T>
        </span>
        <Select
          value={evidence.checkId}
          onValueChange={(checkId) => {
            if (checkId !== null) onChange({ ...evidence, checkId });
          }}
        >
          <SelectTrigger size="sm" aria-label={gt("Planned check to run twice")}>
            <SelectValue>{evidence.checkId || gt("Select a planned check")}</SelectValue>
          </SelectTrigger>
          <SelectPopup>
            {matchingChecks.map((check) => (
              <SelectItem key={check.id} value={check.id}>
                {check.id}
              </SelectItem>
            ))}
          </SelectPopup>
        </Select>
      </div>
      <label className="grid gap-1">
        <T>Test files (one per line)</T>
        <Textarea
          rows={2}
          value={evidence.testPaths.join("\n")}
          onChange={(event) => onChange({ ...evidence, testPaths: pathLines(event.target.value) })}
        />
      </label>
      <label className="grid gap-1">
        <T>Implementation files (one per line)</T>
        <Textarea
          rows={2}
          value={evidence.implementationPaths.join("\n")}
          onChange={(event) =>
            onChange({ ...evidence, implementationPaths: pathLines(event.target.value) })
          }
        />
      </label>
      <div>
        <Button type="button" variant="outline" size="sm" onClick={() => onChange(null)}>
          <T>Remove ordered check requirement</T>
        </Button>
      </div>
    </fieldset>
  );
}
