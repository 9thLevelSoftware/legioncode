import type {
  EnvironmentId,
  ProjectId,
  WorkflowBoardImmutableCheckCandidate,
  WorkflowCardId,
} from "@legioncode/contracts";
import { T, useGT } from "gt-react";
import { useState } from "react";

import { Button } from "../ui/button";
import { WorkflowBoardDesignSourceInputs } from "./WorkflowBoardDesignSourceInputs";
import { WorkflowBoardSelectField } from "./WorkflowBoardFormFields";
import type { DraftPlannedCheck } from "./WorkflowBoardChecksAndAcMapper";

function candidateFileName(argv: readonly string[]) {
  if (argv[0] !== "/usr/bin/python3" || argv[1] !== "-I" || argv.length !== 3) return null;
  const name = argv[2]?.match(/^\/candidate\/([A-Za-z0-9._-]{1,128})$/)?.[1];
  return name && name !== "." && name !== ".." ? name : null;
}

export function WorkflowBoardImmutableCheckEditor(props: {
  readonly environmentId: EnvironmentId;
  readonly projectId: ProjectId;
  readonly cardId: WorkflowCardId;
  readonly checks: readonly DraftPlannedCheck[];
  readonly candidates: readonly WorkflowBoardImmutableCheckCandidate[];
  readonly available: boolean;
  readonly disabled: boolean;
  readonly onChange: (rows: readonly WorkflowBoardImmutableCheckCandidate[]) => void;
}) {
  const gt = useGT();
  const [selected, setSelected] = useState("");
  const [mismatch, setMismatch] = useState(false);
  const eligible = props.checks.filter(
    (check) =>
      candidateFileName(check.argv) && !props.candidates.some((row) => row.checkId === check.id),
  );
  const check = eligible.find((entry) => entry.id === selected);
  const editing = props.available && !props.disabled;
  if (!props.available && props.candidates.length === 0) return null;

  return (
    <fieldset className="grid gap-2 rounded-lg border p-3 text-sm">
      <legend className="px-1 font-medium">
        <T>Read-only Check inputs</T>
      </legend>
      {props.candidates.map((row) => (
        <div key={row.checkId} className="flex flex-wrap items-center gap-2 text-xs">
          <span className="break-all">
            {row.checkId} · {row.path} · {row.digest}
          </span>
          {editing ? (
            <Button
              type="button"
              size="xs"
              variant="ghost"
              onClick={() =>
                props.onChange(props.candidates.filter((entry) => entry.checkId !== row.checkId))
              }
            >
              {gt("Remove read-only input for {check}", { check: row.checkId })}
            </Button>
          ) : null}
        </div>
      ))}
      {editing && props.candidates.length < 20 ? (
        <>
          <p className="text-xs text-muted-foreground">
            <T>
              Run one copied Python file on a Linux host with Bubblewrap. Add a Check with the
              arguments <code>/usr/bin/python3 -I /candidate/example.py</code>, then inspect its
              matching file.
            </T>
          </p>
          {eligible.length ? (
            <WorkflowBoardSelectField
              label={gt("Check with a read-only input")}
              value={check?.id ?? ""}
              options={["", ...eligible.map((entry) => entry.id)]}
              labelFor={(id) => id || gt("Choose a check")}
              onChange={(id) => {
                setSelected(id);
                setMismatch(false);
              }}
            />
          ) : null}
          {check ? (
            <WorkflowBoardDesignSourceInputs
              key={check.id}
              environmentId={props.environmentId}
              projectId={props.projectId}
              cardId={props.cardId}
              maxSources={1}
              sources={[]}
              busy={props.disabled}
              onChange={(sources) => {
                const [source] = sources;
                if (
                  source === undefined ||
                  source.path.split("/").at(-1) !== candidateFileName(check.argv)
                ) {
                  setMismatch(true);
                  return;
                }
                props.onChange([...props.candidates, { checkId: check.id, ...source }]);
                setMismatch(false);
                setSelected("");
              }}
            />
          ) : null}
          {mismatch ? (
            <p role="alert">
              <T>The inspected filename must match the Check argument.</T>
            </p>
          ) : null}
        </>
      ) : null}
    </fieldset>
  );
}
