import { useAtomValue } from "@effect/atom-react";
import type {
  EnvironmentId,
  ProductDesignSourceInput,
  ProjectId,
  WorkflowCardId,
} from "@legioncode/contracts";
import { T, useGT } from "gt-react";
import { useState } from "react";

import { useEnvironmentQuery } from "../../state/query";
import { workflowBoard } from "../../state/workflowBoard";
import { Button } from "../ui/button";
import { WorkflowBoardTextField } from "./WorkflowBoardFormFields";

export function WorkflowBoardDesignSourceList({
  sources,
}: {
  readonly sources: readonly ProductDesignSourceInput[];
}) {
  return sources.length ? (
    <ul className="grid gap-1">
      {sources.map(({ path, digest }) => (
        <li key={path} className="break-all font-mono text-xs">
          {path} · {digest}
        </li>
      ))}
    </ul>
  ) : null;
}

export function WorkflowBoardDesignSourceInputs(props: {
  readonly environmentId: EnvironmentId;
  readonly projectId: ProjectId;
  readonly cardId?: WorkflowCardId;
  readonly title?: string;
  readonly maxSources?: number;
  readonly sources: readonly ProductDesignSourceInput[];
  readonly busy: boolean;
  readonly onChange: (sources: readonly ProductDesignSourceInput[]) => void;
}) {
  const gt = useGT();
  const permitted = useAtomValue(workflowBoard.designSourceReadPermissionAtom(props.environmentId));
  const [text, setText] = useState(() => props.sources.map((source) => source.path).join("\n"));
  const [request, setRequest] = useState<readonly string[] | null>(null);
  const paths = text
    .split("\n")
    .map((line) => line.trim())
    .filter(Boolean);
  const query = useEnvironmentQuery(
    request && permitted
      ? workflowBoard.inspectDesignSources({
          environmentId: props.environmentId,
          input: {
            projectId: props.projectId,
            ...(props.cardId === undefined ? {} : { cardId: props.cardId }),
            paths: request,
          },
        })
      : null,
  );
  const available =
    query.data?.projectId === props.projectId && query.data.cardId === props.cardId
      ? query.data
      : null;
  const canInspect =
    permitted &&
    !props.busy &&
    !query.isPending &&
    paths.length > 0 &&
    paths.length <= (props.maxSources ?? 20);
  return (
    <section className="grid gap-2 rounded-md border p-2 text-xs">
      <h5 className="font-medium">{props.title ?? <T>Workspace review sources</T>}</h5>
      <WorkflowBoardDesignSourceList sources={props.sources} />
      <WorkflowBoardTextField
        label={
          props.maxSources === 1
            ? gt("Workspace source path")
            : gt("Workspace source paths (one per line)")
        }
        value={text}
        onChange={(value) => {
          setText(value);
          setRequest(null);
        }}
        {...(props.maxSources === 1 ? {} : { rows: 3 })}
      />
      {request && query.error ? (
        <p role="alert" className="text-destructive-foreground">
          {query.error}
        </p>
      ) : null}
      {request && query.isPending ? (
        <p role="status">
          <T>Inspecting sources…</T>
        </p>
      ) : null}
      {request && available ? (
        <>
          <WorkflowBoardDesignSourceList sources={available.sources} />
          {available.limitations.map((limitation) => (
            <p key={limitation} className="text-muted-foreground">
              {limitation}
            </p>
          ))}
        </>
      ) : null}
      <div className="flex flex-wrap gap-2">
        <Button
          type="button"
          variant="outline"
          size="xs"
          disabled={!canInspect}
          onClick={() => {
            if (request) query.refresh();
            else setRequest(paths);
          }}
        >
          <T>Inspect sources</T>
        </Button>
        {request && available ? (
          <Button
            type="button"
            size="xs"
            disabled={props.busy || !permitted || query.isPending}
            onClick={() => {
              props.onChange(available.sources);
              setRequest(null);
            }}
          >
            <T>Use inspected sources</T>
          </Button>
        ) : null}
        {props.sources.length ? (
          <Button
            type="button"
            variant="ghost"
            size="xs"
            disabled={props.busy}
            onClick={() => {
              props.onChange([]);
              setText("");
              setRequest(null);
            }}
          >
            <T>Clear workspace sources</T>
          </Button>
        ) : null}
      </div>
    </section>
  );
}
