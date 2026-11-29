import type {
  EnvironmentId,
  ProductDesignContent,
  ProductTargetContent,
  ProjectId,
} from "@legioncode/contracts";
import { T, useGT } from "gt-react";
import { useId, useState, type Dispatch, type SetStateAction } from "react";

import { WorkflowBoardDesignDependencies } from "./WorkflowBoardDesignDependencies";
import { WorkflowBoardDesignProfileGuidance } from "./WorkflowBoardDesignProfileGuidance";
import { randomUUID } from "../../lib/utils";
import { Button } from "../ui/button";
import { Checkbox } from "../ui/checkbox";
import { Textarea } from "../ui/textarea";
import {
  WorkflowBoardDesignSourceInputs,
  WorkflowBoardDesignSourceList,
} from "./WorkflowBoardDesignSourceInputs";
import {
  WorkflowBoardSelectField as DesignChoice,
  WorkflowBoardTextField as DesignTextField,
} from "./WorkflowBoardFormFields";

type DesignArea = ProductDesignContent["areas"][number];
type DesignArtifact = ProductDesignContent["artifacts"][number];
type SourceInspection = { readonly environmentId: EnvironmentId; readonly projectId: ProjectId };

const AREA_IDS = [
  "product",
  "ux",
  "domain",
  "architecture",
  "interfaces",
  "quality",
  "operations",
] as const;
const DISPOSITIONS = ["required", "not_applicable", "conditional", "unassessed"] as const;
const ARTIFACT_KINDS = ["document", "interaction", "schema", "prototype"] as const;

export const EMPTY_DESIGN: ProductDesignContent = {
  title: "",
  areas: AREA_IDS.map((area) => ({
    area,
    disposition: "unassessed",
    rationale: "",
    sourceRefs: [],
    artifactIds: [],
  })),
  artifacts: [],
};

export function designAreaLabel(area: DesignArea["area"], gt: ReturnType<typeof useGT>): string {
  switch (area) {
    case "product":
      return gt("Product and behavior");
    case "ux":
      return gt("UX and interaction");
    case "domain":
      return gt("Domain and data");
    case "architecture":
      return gt("Architecture");
    case "interfaces":
      return gt("Interfaces");
    case "quality":
      return gt("Quality");
    case "operations":
      return gt("Operations and delivery");
  }
}

export function dispositionLabel(
  value: DesignArea["disposition"],
  gt: ReturnType<typeof useGT>,
): string {
  switch (value) {
    case "required":
      return gt("Required");
    case "not_applicable":
      return gt("Not applicable");
    case "conditional":
      return gt("Conditional");
    case "unassessed":
      return gt("Unassessed");
  }
}

export function artifactKindLabel(
  value: DesignArtifact["kind"],
  gt: ReturnType<typeof useGT>,
): string {
  switch (value) {
    case "document":
      return gt("Document");
    case "interaction":
      return gt("Interaction flow");
    case "schema":
      return gt("Schema");
    case "prototype":
      return gt("Prototype");
  }
}

function SourceRefsField(props: {
  readonly value: ReadonlyArray<string>;
  readonly onChange: (value: string[]) => void;
}) {
  const gt = useGT();
  const id = useId();
  return (
    <div className="flex flex-col gap-1.5">
      <label htmlFor={id} className="text-xs font-medium">
        {gt("Source references")}
      </label>
      <Textarea
        id={id}
        rows={2}
        defaultValue={props.value.join("\n")}
        placeholder={gt("One reference per line")}
        onChange={(event) =>
          props.onChange(
            event.currentTarget.value
              .split("\n")
              .map((line) => line.trim())
              .filter(Boolean),
          )
        }
      />
    </div>
  );
}

function toggle(ids: ReadonlyArray<string>, id: string, checked: boolean): string[] {
  return checked ? [...new Set([...ids, id])] : ids.filter((value) => value !== id);
}

function LinkedChoices(props: {
  readonly label: string;
  readonly choices: ReadonlyArray<{ readonly id: string; readonly label: string }>;
  readonly selected: ReadonlyArray<string>;
  readonly onChange: (ids: string[]) => void;
}) {
  return (
    <fieldset className="flex flex-col gap-2">
      <legend className="mb-1 text-xs font-medium">{props.label}</legend>
      {props.choices.map((choice) => (
        <label key={choice.id} className="flex items-start gap-2 text-xs">
          <Checkbox
            checked={props.selected.includes(choice.id)}
            onCheckedChange={(checked) =>
              props.onChange(toggle(props.selected, choice.id, checked))
            }
          />
          {choice.label}
        </label>
      ))}
    </fieldset>
  );
}

function DesignAreaEditor(props: {
  readonly area: DesignArea;
  readonly artifacts: ProductDesignContent["artifacts"];
  readonly onChange: (area: DesignArea) => void;
}) {
  const gt = useGT();
  const { area } = props;
  return (
    <details className="rounded-md border p-3">
      <summary className="cursor-pointer text-sm font-medium">
        {designAreaLabel(area.area, gt)} · {dispositionLabel(area.disposition, gt)}
      </summary>
      <div className="mt-3 grid gap-3">
        <DesignChoice
          label={gt("Applicability")}
          value={area.disposition}
          options={DISPOSITIONS}
          labelFor={(value) => dispositionLabel(value, gt)}
          onChange={(disposition) => {
            const { condition: _condition, ...fields } = area;
            props.onChange({
              ...fields,
              disposition,
              ...(disposition === "conditional" ? { condition: area.condition ?? "" } : {}),
            });
          }}
        />
        <DesignTextField
          label={gt("Rationale")}
          rows={3}
          value={area.rationale}
          onChange={(rationale) => props.onChange({ ...area, rationale })}
        />
        {area.disposition === "conditional" ? (
          <DesignTextField
            label={gt("Applicability condition")}
            value={area.condition ?? ""}
            onChange={(condition) => props.onChange({ ...area, condition })}
          />
        ) : null}
        <SourceRefsField
          value={area.sourceRefs}
          onChange={(sourceRefs) => props.onChange({ ...area, sourceRefs })}
        />
        {props.artifacts.length > 0 ? (
          <LinkedChoices
            label={gt("Linked artifacts")}
            choices={props.artifacts.map((artifact) => ({
              id: artifact.id,
              label: artifact.title || gt("Untitled artifact"),
            }))}
            selected={area.artifactIds}
            onChange={(artifactIds) => props.onChange({ ...area, artifactIds })}
          />
        ) : null}
      </div>
    </details>
  );
}

function DesignArtifactEditor(props: {
  readonly artifact: DesignArtifact;
  readonly artifacts: ProductDesignContent["artifacts"];
  readonly artifactDependenciesAvailable?: boolean | undefined;
  readonly requirements: ProductTargetContent["requirements"];
  readonly initiallyOpen: boolean;
  readonly busy: boolean;
  readonly sourceInspection?: SourceInspection | undefined;
  readonly onChange: (artifact: DesignArtifact) => void;
  readonly onRemove: () => void;
}) {
  const gt = useGT();
  const { artifact } = props;
  const requirementChoices = props.requirements.map(({ id, statement }) => ({
    id,
    label: statement,
  }));
  const previousLinks = artifact.requirementIds.filter(
    (id) => !requirementChoices.some((choice) => choice.id === id),
  );
  return (
    <details open={props.initiallyOpen || undefined} className="rounded-md border p-3">
      <summary className="cursor-pointer break-words text-sm font-medium">
        {artifact.title || gt("Untitled artifact")}
      </summary>
      <div className="mt-3 grid gap-3">
        <DesignTextField
          label={gt("Artifact title")}
          value={artifact.title}
          onChange={(title) => props.onChange({ ...artifact, title })}
        />
        <DesignChoice
          label={gt("Artifact kind")}
          value={artifact.kind}
          options={ARTIFACT_KINDS}
          labelFor={(value) => artifactKindLabel(value, gt)}
          onChange={(kind) => props.onChange({ ...artifact, kind })}
        />
        <DesignTextField
          label={gt("Artifact content")}
          rows={7}
          value={artifact.content}
          onChange={(content) => props.onChange({ ...artifact, content })}
        />
        <SourceRefsField
          value={artifact.sourceRefs}
          onChange={(sourceRefs) => props.onChange({ ...artifact, sourceRefs })}
        />
        {props.sourceInspection ? (
          <WorkflowBoardDesignSourceInputs
            {...props.sourceInspection}
            sources={artifact.sourceInputs ?? []}
            busy={props.busy}
            onChange={(sourceInputs) => props.onChange({ ...artifact, sourceInputs })}
          />
        ) : (
          <WorkflowBoardDesignSourceList sources={artifact.sourceInputs ?? []} />
        )}
        {requirementChoices.length > 0 || previousLinks.length > 0 ? (
          <LinkedChoices
            label={gt("Linked requirements")}
            choices={[...requirementChoices, ...previousLinks.map((id) => ({ id, label: id }))]}
            selected={artifact.requirementIds}
            onChange={(requirementIds) => props.onChange({ ...artifact, requirementIds })}
          />
        ) : null}
        <WorkflowBoardDesignDependencies
          artifact={artifact}
          artifacts={props.artifacts}
          busy={props.busy}
          onChange={
            props.artifactDependenciesAvailable
              ? (ids) => {
                  const { dependsOnArtifactIds: _previous, ...content } = artifact;
                  props.onChange({
                    ...content,
                    ...(ids.length > 0 ? { dependsOnArtifactIds: ids } : {}),
                  });
                }
              : undefined
          }
        />
        <div>
          <Button type="button" size="sm" variant="outline" onClick={props.onRemove}>
            <T>Remove artifact</T>
          </Button>
        </div>
      </div>
    </details>
  );
}

export function WorkflowBoardDesignEditor(props: {
  readonly content: ProductDesignContent;
  readonly artifactDependenciesAvailable?: boolean | undefined;
  readonly onChange: Dispatch<SetStateAction<ProductDesignContent>>;
  readonly requirements: ProductTargetContent["requirements"];
  readonly busy: boolean;
  readonly sourceInspection?: SourceInspection | undefined;
  readonly onCancel: () => void;
  readonly onSave: (design: ProductDesignContent) => void;
}) {
  const gt = useGT();
  const content = props.content;
  const setContent = props.onChange;
  const [addedArtifact, setAddedArtifact] = useState<string>();

  const addArtifact = () => {
    const id = randomUUID();
    setAddedArtifact(id);
    setContent((previous) => ({
      ...previous,
      artifacts: [
        ...previous.artifacts,
        { id, title: "", kind: "document", content: "", requirementIds: [], sourceRefs: [] },
      ],
    }));
  };

  return (
    <form
      className="grid gap-4"
      onSubmit={(event) => {
        event.preventDefault();
        props.onSave(content);
      }}
    >
      <DesignTextField
        label={gt("Design title")}
        value={content.title}
        onChange={(title) => setContent({ ...content, title })}
      />
      <WorkflowBoardDesignProfileGuidance />
      <section className="grid gap-2">
        <div className="flex items-center justify-between gap-2">
          <h4 className="text-sm font-semibold">
            <T>Design artifacts</T>
          </h4>
          <Button
            type="button"
            size="sm"
            variant="outline"
            onClick={addArtifact}
            disabled={props.busy}
          >
            <T>Add artifact</T>
          </Button>
        </div>
        {content.artifacts.map((artifact) => (
          <DesignArtifactEditor
            key={artifact.id}
            artifact={artifact}
            artifacts={content.artifacts}
            artifactDependenciesAvailable={props.artifactDependenciesAvailable}
            initiallyOpen={artifact.id === addedArtifact}
            sourceInspection={props.sourceInspection}
            busy={props.busy}
            requirements={props.requirements}
            onChange={(next) =>
              setContent((previous) => ({
                ...previous,
                artifacts: previous.artifacts.map((row) => (row.id === next.id ? next : row)),
              }))
            }
            onRemove={() =>
              setContent((previous) => ({
                ...previous,
                artifacts: previous.artifacts.filter((row) => row.id !== artifact.id),
                areas: previous.areas.map((row) => ({
                  ...row,
                  artifactIds: row.artifactIds.filter((id) => id !== artifact.id),
                })),
              }))
            }
          />
        ))}
      </section>
      <section className="grid gap-2">
        <h4 className="text-sm font-semibold">
          <T>Design coverage</T>
        </h4>
        {content.areas.map((area) => (
          <DesignAreaEditor
            key={area.area}
            area={area}
            artifacts={content.artifacts}
            onChange={(next) =>
              setContent((previous) => ({
                ...previous,
                areas: previous.areas.map((row) => (row.area === next.area ? next : row)),
              }))
            }
          />
        ))}
      </section>
      <div className="flex flex-wrap justify-end gap-2">
        <Button
          type="button"
          size="sm"
          variant="outline"
          disabled={props.busy}
          onClick={props.onCancel}
        >
          <T>Cancel</T>
        </Button>
        <Button type="submit" size="sm" disabled={props.busy || content.title.trim() === ""}>
          <T>Save design draft</T>
        </Button>
      </div>
    </form>
  );
}
