import {
  ProductReleaseNativeCheck,
  type ProductReleaseContent,
  type ProductReleaseCriterion,
  type ProductReleaseSnapshot,
  type ProductTargetContent,
} from "@legioncode/contracts";
import * as Schema from "effect/Schema";
import { T, useGT } from "gt-react";
import { useState } from "react";

import { Button } from "../ui/button";
import { Checkbox } from "../ui/checkbox";
import { WorkflowBoardSelectField, WorkflowBoardTextField } from "./WorkflowBoardFormFields";
import { WorkflowBoardReleaseNativeCheckEditor } from "./WorkflowBoardReleaseNativeCheckEditor";

const PHASES = ["preDelivery", "postDelivery"] as const;
const isNativeCheck = Schema.is(ProductReleaseNativeCheck);

export function releasePhaseLabel(
  phase: ProductReleaseCriterion["phase"],
  gt: ReturnType<typeof useGT>,
) {
  return phase === "preDelivery"
    ? gt("Before delivery")
    : phase === "ongoing"
      ? gt("Ongoing observation window")
      : gt("After delivery");
}

function toggleSelection(selected: readonly string[], id: string, checked: boolean): string[] {
  return checked ? [...selected, id] : selected.filter((entry) => entry !== id);
}

export function WorkflowBoardReleaseCandidateEditor(props: {
  readonly ongoingObservationsAvailable?: boolean;
  readonly target: ProductTargetContent;
  readonly changes: ProductReleaseSnapshot["eligibleAcceptedChanges"];
  readonly targetCompletionSupported: boolean;
  readonly accessSetupSupported?: boolean;
  readonly nativeCheckAvailable?: boolean;
  readonly busy: boolean;
  readonly onCancel: () => void;
  readonly onSave: (content: ProductReleaseContent) => void;
}) {
  const gt = useGT();
  const [content, setContent] = useState<Omit<ProductReleaseContent, "criteria">>({
    title: "",
    acceptedChangeReceiptIds: [],
    capabilityIds: [],
    artifactIdentity: "",
    sourceIdentity: "",
    destination: "",
  });
  const [criteria, setCriteria] = useState<Record<string, ProductReleaseCriterion>>({});
  const selected = new Set(content.capabilityIds);
  const fullTarget =
    props.targetCompletionSupported &&
    props.target.capabilities.length > 0 &&
    props.target.capabilities.every((capability) => selected.has(capability.id));
  const subjects = [
    ...props.target.journeys
      .filter((journey) =>
        journey.capabilityIds.length === 0
          ? fullTarget
          : journey.capabilityIds.some((id) => selected.has(id)),
      )
      .map((journey) => ({
        kind: "journey" as const,
        id: journey.id,
        name: journey.title,
        expected: journey.successfulOutcome,
      })),
    ...props.target.requirements
      .filter((requirement) => selected.has(requirement.capabilityId))
      .map((requirement) => ({
        kind: "requirement" as const,
        id: requirement.id,
        name: requirement.statement,
        expected: requirement.expectedObservation,
      })),
    ...(fullTarget
      ? props.target.finishConditions.map((condition, index) => ({
          kind: "finishCondition" as const,
          id: String(index + 1),
          name: condition,
          expected: condition,
        }))
      : []),
  ];
  const scopedCriteria = subjects.map((subject): ProductReleaseCriterion => {
    const id = `${subject.kind}:${subject.id}`;
    return (
      criteria[id] ?? {
        id,
        subjectKind: subject.kind,
        subjectId: subject.id,
        phase: "preDelivery",
        procedure: "",
        expectedObservation: subject.expected,
        accessReady: false,
      }
    );
  });
  const canSave =
    content.title.trim() !== "" &&
    content.sourceIdentity.trim() !== "" &&
    content.artifactIdentity.trim() !== "" &&
    content.destination.trim() !== "" &&
    content.acceptedChangeReceiptIds.length > 0 &&
    scopedCriteria.length > 0 &&
    (props.accessSetupSupported === true ||
      !scopedCriteria.some((criterion) => criterion.accessSetup)) &&
    scopedCriteria.every(
      (criterion) =>
        (criterion.nativeCheck === undefined ||
          (props.nativeCheckAvailable === true &&
            criterion.phase === "preDelivery" &&
            (criterion.accessReady || criterion.accessSetup !== undefined) &&
            /^commit:(?:[a-f0-9]{40}|[a-f0-9]{64})$/.test(content.sourceIdentity) &&
            isNativeCheck(criterion.nativeCheck))) &&
        (criterion.phase !== "ongoing" ||
          (props.ongoingObservationsAvailable === true &&
            Number.isInteger(criterion.observationWindowSeconds) &&
            (criterion.observationWindowSeconds ?? 0) >= 1 &&
            (criterion.observationWindowSeconds ?? 0) <= 31536000)) &&
        criterion.procedure.trim() !== "" &&
        criterion.expectedObservation.trim() !== "" &&
        (!criterion.accessSetup ||
          Object.values(criterion.accessSetup).every(
            (text) => text.trim() !== "" && new TextEncoder().encode(text).byteLength <= 8192,
          )),
    );
  const updateCriterion = (criterion: ProductReleaseCriterion) =>
    setCriteria((prior) => ({ ...prior, [criterion.id]: criterion }));

  return (
    <form
      className="grid gap-4"
      onSubmit={(event) => {
        event.preventDefault();
        if (canSave && !props.busy) props.onSave({ ...content, criteria: scopedCriteria });
      }}
    >
      <div className="grid gap-3 sm:grid-cols-2">
        <WorkflowBoardTextField
          label={gt("Candidate name")}
          value={content.title}
          onChange={(title) => setContent({ ...content, title })}
        />
        <WorkflowBoardTextField
          label={gt("Delivery destination")}
          value={content.destination}
          onChange={(destination) => setContent({ ...content, destination })}
        />
        <WorkflowBoardTextField
          label={gt("Integrated source identity")}
          value={content.sourceIdentity}
          onChange={(sourceIdentity) => setContent({ ...content, sourceIdentity })}
        />
        <WorkflowBoardTextField
          label={gt("Artifact identity")}
          value={content.artifactIdentity}
          onChange={(artifactIdentity) => setContent({ ...content, artifactIdentity })}
        />
      </div>
      <div className="grid gap-4 sm:grid-cols-2">
        <fieldset className="grid content-start gap-2">
          <legend className="mb-2 text-sm font-medium">
            <T>Candidate capabilities</T>
          </legend>
          {props.target.capabilities.map((capability) => (
            <label key={capability.id} className="flex items-start gap-2 text-sm">
              <Checkbox
                checked={selected.has(capability.id)}
                onCheckedChange={(checked) =>
                  setContent((prior) => ({
                    ...prior,
                    capabilityIds: toggleSelection(prior.capabilityIds, capability.id, checked),
                  }))
                }
              />
              {capability.title}
            </label>
          ))}
        </fieldset>
        <fieldset className="grid content-start gap-2">
          <legend className="mb-2 text-sm font-medium">
            <T>Accepted changes</T>
          </legend>
          {props.changes.map((change) => (
            <label key={change.id} className="flex items-start gap-2 text-sm">
              <Checkbox
                checked={content.acceptedChangeReceiptIds.includes(change.id)}
                onCheckedChange={(checked) =>
                  setContent((prior) => ({
                    ...prior,
                    acceptedChangeReceiptIds: toggleSelection(
                      prior.acceptedChangeReceiptIds,
                      change.id,
                      checked,
                    ),
                  }))
                }
              />
              <span className="min-w-0 break-words">
                {change.title}
                <span className="block font-mono text-xs text-muted-foreground">
                  {change.sourceDigest}
                </span>
              </span>
            </label>
          ))}
        </fieldset>
      </div>
      {scopedCriteria.length > 0 ? (
        <section className="grid gap-2">
          <h3 className="text-sm font-semibold">
            <T>Verification procedures</T>
          </h3>
          {subjects.map((subject, index) => {
            const criterion = scopedCriteria[index]!;
            return (
              <details key={criterion.id} className="rounded-md border p-3">
                <summary className="cursor-pointer break-words text-sm font-medium">
                  {subject.name}
                </summary>
                <div className="mt-3 grid gap-3">
                  <WorkflowBoardSelectField
                    label={gt("Observation timing")}
                    value={criterion.phase}
                    options={props.ongoingObservationsAvailable ? [...PHASES, "ongoing"] : PHASES}
                    labelFor={(phase) => releasePhaseLabel(phase, gt)}
                    onChange={(phase) => {
                      const { observationWindowSeconds: _removed, ...rest } = criterion;
                      updateCriterion(
                        phase === "ongoing"
                          ? { ...rest, phase, observationWindowSeconds: 1 }
                          : { ...rest, phase },
                      );
                    }}
                  />
                  {criterion.phase === "ongoing" ? (
                    <>
                      <WorkflowBoardTextField
                        label={gt("Observation window (seconds)")}
                        value={String(criterion.observationWindowSeconds ?? "")}
                        onChange={(text) =>
                          updateCriterion({ ...criterion, observationWindowSeconds: Number(text) })
                        }
                      />
                      <p className="text-xs text-muted-foreground">
                        <T>
                          Use 1 to 31536000 seconds. The window starts when managed delivery is
                          observed. Record actual verification after the window ends.
                        </T>
                      </p>
                    </>
                  ) : null}
                  <WorkflowBoardTextField
                    label={gt("Verification procedure")}
                    value={criterion.procedure}
                    rows={3}
                    onChange={(procedure) => updateCriterion({ ...criterion, procedure })}
                  />
                  <WorkflowBoardTextField
                    label={gt("Expected observation")}
                    value={criterion.expectedObservation}
                    rows={2}
                    onChange={(expectedObservation) =>
                      updateCriterion({ ...criterion, expectedObservation })
                    }
                  />
                  {props.nativeCheckAvailable ? (
                    <WorkflowBoardReleaseNativeCheckEditor
                      check={criterion.nativeCheck}
                      preDelivery={criterion.phase === "preDelivery"}
                      disabled={props.busy}
                      onChange={(nativeCheck) => {
                        const { nativeCheck: _previous, ...rest } = criterion;
                        updateCriterion(nativeCheck === null ? rest : { ...rest, nativeCheck });
                      }}
                    />
                  ) : null}
                  {criterion.accessSetup ? (
                    <fieldset
                      disabled={!props.accessSetupSupported}
                      className="grid gap-3 rounded-md border p-3"
                    >
                      <h4 className="text-sm font-medium">
                        <T>Access setup handoff</T>
                      </h4>
                      <WorkflowBoardTextField
                        label={gt("Needed capability")}
                        value={criterion.accessSetup.capability}
                        onChange={(capability) =>
                          updateCriterion({
                            ...criterion,
                            accessSetup: { ...criterion.accessSetup!, capability },
                          })
                        }
                      />
                      <WorkflowBoardTextField
                        label={gt("Affected environment")}
                        value={criterion.accessSetup.environment}
                        onChange={(environment) =>
                          updateCriterion({
                            ...criterion,
                            accessSetup: { ...criterion.accessSetup!, environment },
                          })
                        }
                      />
                      <WorkflowBoardTextField
                        label={gt("Accountable owner")}
                        value={criterion.accessSetup.owner}
                        onChange={(owner) =>
                          updateCriterion({
                            ...criterion,
                            accessSetup: { ...criterion.accessSetup!, owner },
                          })
                        }
                      />
                      <WorkflowBoardTextField
                        label={gt("Smallest setup action")}
                        value={criterion.accessSetup.setupAction}
                        rows={2}
                        onChange={(setupAction) =>
                          updateCriterion({
                            ...criterion,
                            accessSetup: { ...criterion.accessSetup!, setupAction },
                          })
                        }
                      />
                      <WorkflowBoardTextField
                        label={gt("Access validation procedure")}
                        value={criterion.accessSetup.validationProcedure}
                        rows={2}
                        onChange={(validationProcedure) =>
                          updateCriterion({
                            ...criterion,
                            accessSetup: { ...criterion.accessSetup!, validationProcedure },
                          })
                        }
                      />
                      <WorkflowBoardTextField
                        label={gt("Expected access observation")}
                        value={criterion.accessSetup.expectedObservation}
                        rows={2}
                        onChange={(expectedObservation) =>
                          updateCriterion({
                            ...criterion,
                            accessSetup: { ...criterion.accessSetup!, expectedObservation },
                          })
                        }
                      />
                      <p className="text-xs text-muted-foreground">
                        <T>
                          Use references, not secret values. Access remains pending until a real
                          validation observation is recorded.
                        </T>
                      </p>
                      <Button
                        type="button"
                        variant="outline"
                        size="sm"
                        onClick={() => {
                          const { accessSetup: _removed, ...legacy } = criterion;
                          updateCriterion(legacy);
                        }}
                      >
                        <T>Remove setup handoff</T>
                      </Button>
                    </fieldset>
                  ) : props.accessSetupSupported ? (
                    <Button
                      type="button"
                      variant="outline"
                      size="sm"
                      onClick={() =>
                        updateCriterion({
                          ...criterion,
                          accessReady: false,
                          accessSetup: {
                            capability: "",
                            environment: content.destination,
                            owner: "",
                            setupAction: "",
                            validationProcedure: "",
                            expectedObservation: "",
                          },
                        })
                      }
                    >
                      <T>Add setup handoff</T>
                    </Button>
                  ) : null}
                  {criterion.accessSetup ? null : (
                    <label className="flex items-center gap-2 text-sm">
                      <Checkbox
                        checked={criterion.accessReady}
                        onCheckedChange={(accessReady) =>
                          updateCriterion({ ...criterion, accessReady })
                        }
                      />
                      <T>Access available (legacy declaration)</T>
                    </label>
                  )}
                </div>
              </details>
            );
          })}
        </section>
      ) : selected.size > 0 ? (
        <p className="text-sm text-muted-foreground">
          <T>Add a journey or requirement for the selected capabilities in Product.</T>
        </p>
      ) : null}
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
        <Button type="submit" size="sm" disabled={props.busy || !canSave}>
          <T>Create release candidate</T>
        </Button>
      </div>
    </form>
  );
}
