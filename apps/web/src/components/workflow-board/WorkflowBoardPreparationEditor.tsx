import {
  PositiveInt,
  WorkflowBoardPreparationStage,
  type EnvironmentId,
  type ProjectId,
  type WorkflowBoardPreparationArtifact,
  type WorkflowBoardPreparationObligations,
  type WorkflowCardId,
} from "@legioncode/contracts";
import { T, Var, useGT } from "gt-react";
import { useState } from "react";

import { randomUUID } from "../../lib/utils";
import { Button } from "../ui/button";
import { WorkflowBoardDesignSourceInputs } from "./WorkflowBoardDesignSourceInputs";
import { WorkflowBoardPreparationKnowledgeSources } from "./WorkflowBoardPreparationKnowledgeSources";
import { WorkflowBoardSelectField, WorkflowBoardTextField } from "./WorkflowBoardFormFields";

type Stage = typeof WorkflowBoardPreparationStage.Type;
type Artifact = WorkflowBoardPreparationArtifact;
type Decision = WorkflowBoardPreparationObligations["stageDecisions"][number];
type Translation = ReturnType<typeof useGT>;
const dispositions = ["unassessed", "required", "notApplicable"] as const;
type Disposition = (typeof dispositions)[number];

const EMPTY_OBLIGATIONS: WorkflowBoardPreparationObligations = {
  schemaVersion: "legioncode-preparation/v1",
  stageDecisions: [],
  specArtifacts: [],
  unresolvedDecisionIds: [],
};

function stageLabel(stage: Stage, gt: Translation): string {
  switch (stage) {
    case "context":
      return gt("Context");
    case "requirements":
      return gt("Requirements");
    case "user-experience":
      return gt("User experience");
    case "functional-design":
      return gt("Functional design");
    case "architecture":
      return gt("Architecture");
    case "nfr-design":
      return gt("Quality attributes");
    case "infrastructure-design":
      return gt("Infrastructure design");
    case "delivery-handoff":
      return gt("Delivery handoff");
  }
}

function dispositionLabel(value: Disposition, gt: Translation): string {
  switch (value) {
    case "unassessed":
      return gt("Unassessed");
    case "required":
      return gt("Required");
    case "notApplicable":
      return gt("Not applicable");
  }
}

function fieldsForStage(stage: Stage, gt: Translation) {
  switch (stage) {
    case "context":
      return [
        ["goal", gt("Goal")],
        ["affectedPaths", gt("Affected paths")],
        ["constraints", gt("Constraints")],
        ["assumptions", gt("Assumptions")],
      ] as const;
    case "requirements":
      return [
        ["outcomes", gt("Outcomes")],
        ["invariants", gt("Invariants")],
        ["acceptanceIds", gt("Covered acceptance criterion IDs")],
        ["qualityAttributes", gt("Quality attributes")],
      ] as const;
    case "delivery-handoff":
      return [
        ["installation", gt("Installation")],
        ["recovery", gt("Recovery")],
        ["externalChecks", gt("External checks")],
        ["operator", gt("Operator")],
      ] as const;
    default:
      return [
        ["decision", gt("Decision")],
        ["interfaces", gt("Interfaces")],
        ["failureCompatibility", gt("Failure and compatibility")],
        ["verification", gt("Verification")],
      ] as const;
  }
}

function lines(text: string): readonly string[] {
  return text.split(/\r?\n/);
}

export function normalizedPreparation(
  value: WorkflowBoardPreparationObligations,
): WorkflowBoardPreparationObligations {
  const references = (entries: readonly string[]) =>
    entries.map((entry) => entry.trim()).filter(Boolean);
  return {
    ...value,
    stageDecisions: value.stageDecisions.map((entry) => ({
      ...entry,
      evidenceRefs: references(entry.evidenceRefs),
    })),
    unresolvedDecisionIds: references(value.unresolvedDecisionIds),
  };
}

export function hasUncapturedPreparationArtifacts(artifacts: readonly Artifact[]): boolean {
  return artifacts.some((entry) => !entry.path || !entry.digest);
}

function specStage(stage: Stage): boolean {
  return stage === "context" || stage === "requirements";
}

type Workspace = {
  readonly environmentId: EnvironmentId;
  readonly projectId: ProjectId;
  readonly cardId: WorkflowCardId;
};

export function WorkflowBoardSpecPreparationEditor(
  props: Workspace & {
    readonly value: WorkflowBoardPreparationObligations | undefined;
    readonly committed: readonly Artifact[];
    readonly disabled: boolean;
    readonly onChange: (value: WorkflowBoardPreparationObligations) => void;
  },
) {
  const gt = useGT();
  const { value } = props;
  if (!value) {
    return (
      <Button
        type="button"
        variant="outline"
        size="sm"
        disabled={props.disabled}
        onClick={() => props.onChange(EMPTY_OBLIGATIONS)}
      >
        <T>Set preparation requirements</T>
      </Button>
    );
  }
  const updateDecision = (stage: Stage, decision?: Decision) => {
    props.onChange({
      ...value,
      stageDecisions: WorkflowBoardPreparationStage.literals.flatMap((item) => {
        const entry =
          item === stage ? decision : value.stageDecisions.find((row) => row.stage === item);
        return entry ? [entry] : [];
      }),
    });
  };

  return (
    <fieldset className="grid min-w-0 gap-3 rounded-lg border p-3" disabled={props.disabled}>
      <legend className="px-1 text-sm font-medium">
        <T>Preparation requirements</T>
      </legend>
      <WorkflowBoardPreparationKnowledgeSources sources={value.knowledgeSources} />
      <div className="grid gap-2">
        {WorkflowBoardPreparationStage.literals.map((stage) => {
          const decision = value.stageDecisions.find((entry) => entry.stage === stage);
          return (
            <details key={stage} className="min-w-0 rounded-md border p-2">
              <summary className="cursor-pointer text-xs font-medium">
                {stageLabel(stage, gt)} · {dispositionLabel(decision?.decision ?? "unassessed", gt)}
              </summary>
              <div className="mt-2 grid gap-2">
                <WorkflowBoardSelectField
                  label={gt("Preparation applicability")}
                  value={decision?.decision ?? "unassessed"}
                  options={specStage(stage) ? ["unassessed", "required"] : dispositions}
                  labelFor={(item) => dispositionLabel(item, gt)}
                  onChange={(item) =>
                    updateDecision(
                      stage,
                      item === "unassessed"
                        ? undefined
                        : {
                            stage,
                            decision: item,
                            rationale: decision?.rationale ?? "",
                            evidenceRefs: decision?.evidenceRefs ?? [],
                          },
                    )
                  }
                />
                {decision ? (
                  <>
                    <WorkflowBoardTextField
                      label={gt("Applicability rationale")}
                      value={decision.rationale}
                      rows={2}
                      onChange={(rationale) => updateDecision(stage, { ...decision, rationale })}
                    />
                    <WorkflowBoardTextField
                      label={gt("Supporting references (one per line)")}
                      rows={2}
                      value={decision.evidenceRefs.join("\n")}
                      onChange={(text) =>
                        updateDecision(stage, { ...decision, evidenceRefs: lines(text) })
                      }
                    />
                  </>
                ) : null}
              </div>
            </details>
          );
        })}
      </div>
      <WorkflowBoardTextField
        label={gt("Unresolved decision IDs (one per line)")}
        rows={2}
        value={value.unresolvedDecisionIds.join("\n")}
        onChange={(text) => props.onChange({ ...value, unresolvedDecisionIds: lines(text) })}
      />
      <WorkflowBoardPreparationArtifactsEditor
        {...props}
        scope="spec"
        artifacts={value.specArtifacts}
        governingSpec={[]}
        onChange={(specArtifacts) => props.onChange({ ...value, specArtifacts })}
      />
    </fieldset>
  );
}

export function WorkflowBoardPreparationArtifactsEditor(
  props: Workspace & {
    readonly scope: "spec" | "plan";
    readonly artifacts: readonly Artifact[];
    readonly committed: readonly Artifact[];
    readonly governingSpec: readonly Artifact[];
    readonly disabled: boolean;
    readonly onChange: (value: readonly Artifact[]) => void;
  },
) {
  const stages = WorkflowBoardPreparationStage.literals.filter(
    (stage) => specStage(stage) === (props.scope === "spec"),
  );
  const known = [...props.governingSpec, ...props.artifacts];
  function revise(id: string, patch: Partial<Artifact>) {
    props.onChange(
      props.artifacts.map((entry) => {
        if (entry.id !== id) return entry;
        const saved = props.committed.find((item) => item.id === id);
        return {
          ...entry,
          ...patch,
          version:
            saved?.version === entry.version ? PositiveInt.make(entry.version + 1) : entry.version,
        };
      }),
    );
  }
  function addArtifact() {
    const stage = stages[0];
    if (!stage) return;
    props.onChange([
      ...props.artifacts,
      {
        id: `preparation-${randomUUID()}`,
        version: PositiveInt.make(1),
        stage,
        path: "",
        digest: "",
        inputs: [],
        fields: {},
      },
    ]);
  }

  return (
    <fieldset className="grid min-w-0 gap-2 rounded-lg border p-3" disabled={props.disabled}>
      <legend className="px-1 text-sm font-medium">
        {props.scope === "spec" ? (
          <T>Spec preparation artifacts</T>
        ) : (
          <T>Plan preparation artifacts</T>
        )}
      </legend>
      {props.artifacts.map((artifact) => (
        <PreparationArtifactRow
          key={artifact.id}
          {...props}
          artifact={artifact}
          stages={stages}
          known={known}
          onChange={(patch) => revise(artifact.id, patch)}
          onRemove={() => props.onChange(props.artifacts.filter((row) => row.id !== artifact.id))}
        />
      ))}
      <div>
        <Button
          type="button"
          size="sm"
          variant="outline"
          onClick={addArtifact}
          disabled={props.artifacts.length >= 64}
        >
          <T>Add preparation artifact</T>
        </Button>
      </div>
    </fieldset>
  );
}

type ArtifactFields = Workspace & {
  readonly artifact: Artifact;
  readonly stages: readonly Stage[];
  readonly known: readonly Artifact[];
  readonly disabled: boolean;
  readonly onChange: (patch: Partial<Artifact>) => void;
};

function PreparationArtifactRow(props: ArtifactFields & { readonly onRemove: () => void }) {
  const gt = useGT();
  const [open, setOpen] = useState(false);
  return (
    <details
      className="min-w-0 rounded-md border p-2"
      onToggle={(event) => setOpen(event.currentTarget.open)}
    >
      <summary className="cursor-pointer break-all text-xs font-medium">
        {stageLabel(props.artifact.stage, gt)}
        {props.artifact.path ? ` · ${props.artifact.path}` : ""}
      </summary>
      {open ? (
        <>
          <PreparationArtifactFields {...props} />
          <Button type="button" variant="ghost" size="sm" onClick={props.onRemove}>
            <T>Remove preparation artifact</T>
          </Button>
        </>
      ) : null}
    </details>
  );
}

function PreparationArtifactFields(props: ArtifactFields) {
  const gt = useGT();
  const { artifact } = props;
  const inputsWithProducer = artifact.inputs.filter((input) => input.producer);
  const availableProducers = props.known.filter(
    (row) =>
      row.id !== artifact.id &&
      row.digest &&
      !artifact.inputs.some((input) => input.path === row.path),
  );
  return (
    <div className="mt-2 grid gap-3">
      <p className="break-all text-xs text-muted-foreground">
        <T>
          <Var>{artifact.id}</Var> · version <Var>{artifact.version}</Var>
        </T>
      </p>
      <WorkflowBoardSelectField
        label={gt("Preparation area")}
        value={artifact.stage}
        options={props.stages}
        labelFor={(stage) => stageLabel(stage, gt)}
        onChange={(stage) => props.onChange({ stage })}
      />
      <WorkflowBoardDesignSourceInputs
        {...props}
        title={gt("Preparation artifact file")}
        maxSources={1}
        sources={artifact.path ? [{ path: artifact.path, digest: artifact.digest }] : []}
        busy={props.disabled}
        onChange={(sources) =>
          props.onChange({ path: sources[0]?.path ?? "", digest: sources[0]?.digest ?? "" })
        }
      />
      <div className="grid gap-2 sm:grid-cols-2">
        {fieldsForStage(artifact.stage, gt).map(([key, label]) => (
          <WorkflowBoardTextField
            key={key}
            label={label}
            value={artifact.fields[key] ?? ""}
            rows={2}
            onChange={(value) => props.onChange({ fields: { ...artifact.fields, [key]: value } })}
          />
        ))}
      </div>
      <WorkflowBoardDesignSourceInputs
        {...props}
        title={gt("Additional preparation input files")}
        sources={artifact.inputs.filter((input) => !input.producer)}
        busy={props.disabled}
        onChange={(sources) => props.onChange({ inputs: [...inputsWithProducer, ...sources] })}
      />
      {availableProducers.length ? (
        <WorkflowBoardSelectField
          label={gt("Bind an exact prerequisite artifact")}
          value=""
          options={availableProducers.map((row) => row.id)}
          labelFor={(id) => availableProducers.find((row) => row.id === id)?.path ?? id}
          onChange={(id) => {
            const row = availableProducers.find((entry) => entry.id === id);
            if (!row) return;
            props.onChange({
              inputs: [
                ...artifact.inputs,
                {
                  path: row.path,
                  digest: row.digest,
                  producer: { artifactId: row.id, version: row.version },
                },
              ],
            });
          }}
        />
      ) : null}
      {inputsWithProducer.length ? (
        <ul className="grid gap-1 text-xs">
          {inputsWithProducer.map((input) => (
            <li key={input.path} className="grid gap-1 rounded-md border p-2">
              <p className="break-all font-mono">
                {input.path} · {input.digest}
              </p>
              <p className="break-all">
                {input.producer?.artifactId} · {input.producer?.version}
              </p>
              <div>
                <Button
                  type="button"
                  variant="ghost"
                  size="xs"
                  onClick={() =>
                    props.onChange({ inputs: artifact.inputs.filter((entry) => entry !== input) })
                  }
                >
                  <T>Remove prerequisite</T>
                </Button>
              </div>
            </li>
          ))}
        </ul>
      ) : null}
    </div>
  );
}
