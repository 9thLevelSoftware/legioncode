import type { ProductDesignContent } from "@legioncode/contracts";
import { T } from "gt-react";
import { Badge } from "../ui/badge";
import { Checkbox } from "../ui/checkbox";

type Artifact = ProductDesignContent["artifacts"][number];

export function WorkflowBoardDesignDependencies(props: {
  readonly artifact: Artifact;
  readonly artifacts: ProductDesignContent["artifacts"];
  readonly busy?: boolean;
  readonly onChange?: ((ids: string[]) => void) | undefined;
}) {
  const selected = props.artifact.dependsOnArtifactIds ?? [];
  if (!props.onChange && selected.length === 0) return null;
  const available = props.artifacts.filter((artifact) => artifact.id !== props.artifact.id);
  const retained = selected.filter((id) => !available.some((artifact) => artifact.id === id));
  const choices = props.onChange
    ? [...available.map((artifact) => artifact.id), ...retained]
    : selected;
  return (
    <fieldset className="grid gap-2">
      <legend className="mb-1 text-xs font-medium">
        <T>Artifact dependencies</T>
      </legend>
      {props.onChange ? (
        <p className="text-xs text-muted-foreground">
          <T>Use artifacts from this design revision.</T>
        </p>
      ) : null}
      {[...new Set(choices)].map((id) => {
        const candidate = available.find((artifact) => artifact.id === id);
        return (
          <label key={id} className="flex items-start gap-2 break-words text-xs">
            {props.onChange ? (
              <Checkbox
                checked={selected.includes(id)}
                disabled={props.busy || (!selected.includes(id) && selected.length >= 32)}
                onCheckedChange={(checked) =>
                  props.onChange?.(
                    checked
                      ? [...new Set([...selected, id])]
                      : selected.filter((value) => value !== id),
                  )
                }
              />
            ) : null}
            <span>{candidate?.title ? `${candidate.title} · ${id}` : id}</span>
            {!candidate ? (
              <Badge variant="warning">
                <T>Unavailable dependency</T>
              </Badge>
            ) : null}
          </label>
        );
      })}
    </fieldset>
  );
}
