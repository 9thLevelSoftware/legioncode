import { runWithCleanup } from "~/lib/runWithCleanup";
import { useWorkflowBoardAuthoringDrafts } from "./WorkflowBoardAuthoringDrafts";
import { WorkflowBoardLocalDraftNotice } from "./WorkflowBoardLocalDraftNotice";
import { WorkflowBoardAcceptanceHistory } from "./WorkflowBoardAcceptanceHistory";
import { WorkflowBoardArchivedValidatorEvidence } from "./WorkflowBoardArchivedValidatorEvidence";
import { WorkflowBoardArchivedCliTitles } from "./WorkflowBoardArchivedCliTitles";
import { compareProductScope } from "@legioncode/client-runtime/workflow-board";
import {
  ProductIntentBundle,
  type ProductTargetContent,
  type ProductTargetSnapshot,
  type WorkflowBoardCardSummary,
  type EnvironmentId,
  type ProjectId,
} from "@legioncode/contracts";
import * as Cause from "effect/Cause";
import * as Schema from "effect/Schema";
import { T, useGT, Var } from "gt-react";
import { DownloadIcon, FileUpIcon, PlusIcon, SaveIcon } from "lucide-react";
import { useState, type ChangeEvent, type FormEvent } from "react";

import { useAtomValue } from "@effect/atom-react";
import { useAtomCommand } from "../../state/use-atom-command";
import { workflowBoard } from "../../state/workflowBoard";
import { randomUUID } from "../../lib/utils";
import { Alert, AlertDescription } from "../ui/alert";
import { Badge } from "../ui/badge";
import { Button } from "../ui/button";
import {
  CapabilityRow,
  createEditorRowKeys,
  Field,
  JourneyRow,
  MilestoneRow,
  RequirementRow,
  TextListField,
  type EditProductTarget,
  type ProductTargetWithMilestones,
} from "./WorkflowBoardProductTargetFields";
import { WorkflowBoardProductCardLinks } from "./WorkflowBoardProductCardLinks";
import { WorkflowBoardProductScopeChanges } from "./WorkflowBoardProductScopeChanges";
import { WorkflowBoardDecisionProvenance } from "./WorkflowBoardDecisionProvenance";

export const EMPTY_TARGET: ProductTargetContent = {
  title: "",
  purpose: "",
  users: [],
  outcomes: [],
  constraints: [],
  exclusions: [],
  finishConditions: [],
  capabilities: [],
  milestones: [],
  journeys: [],
  requirements: [],
};
const decodeProductIntentBundle = Schema.decodeUnknownSync(ProductIntentBundle);
function withMilestones(target: ProductTargetContent): ProductTargetWithMilestones {
  return { ...target, milestones: target.milestones ?? [] };
}

function commandId(): string {
  return randomUUID();
}

function failureMessage(cause: Cause.Cause<unknown>): string {
  const error = Cause.squash(cause);
  return error instanceof Error ? error.message : String(error);
}

export function WorkflowBoardProductWorkspace(props: {
  readonly environmentId: EnvironmentId;
  readonly projectId: ProjectId;
  readonly snapshot: ProductTargetSnapshot;
  readonly cards: ReadonlyArray<WorkflowBoardCardSummary>;
  readonly releaseExceptionsAvailable?: boolean;
  readonly archivedCliTitlesAvailable?: boolean;
  readonly decisionLinksAvailable?: boolean;
  readonly onOpenCard: (card: WorkflowBoardCardSummary) => void;
  readonly onRefresh: () => void;
}) {
  const gt = useGT();
  const canMutate = useAtomValue(
    workflowBoard.applyProductCommand.permissionAtom(props.environmentId),
  );
  const canExport = useAtomValue(
    workflowBoard.exportProductIntent.permissionAtom(props.environmentId),
  );
  const applyCommand = useAtomCommand(workflowBoard.applyProductCommand, {
    label: "workflow board product target command",
    reportFailure: false,
  });
  const exportIntent = useAtomCommand(workflowBoard.exportProductIntent, {
    label: "workflow board product intent export",
    reportFailure: false,
  });
  const {
    product: localDraft,
    setProduct,
    readProduct,
  } = useWorkflowBoardAuthoringDrafts(props.environmentId, props.projectId);
  const [editorRowKeys] = useState(createEditorRowKeys);
  const [linkSelections, setLinkSelections] = useState<Record<string, string[]>>({});
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [importedBundle, setImportedBundle] = useState<ProductIntentBundle | null>(null);
  const [coverageMilestoneId, setCoverageMilestoneId] = useState<string | null>(null);
  const [exportingIntent, setExportingIntent] = useState(false);
  const [exportError, setExportError] = useState<string | null>(null);

  const snapshotVersion = {
    revision: props.snapshot.revision,
    baselineId: props.snapshot.accepted?.baselineId ?? null,
  };
  const retainedSaved =
    localDraft !== null &&
    !localDraft.dirty &&
    localDraft.version.revision > props.snapshot.revision;
  const currentVersion = retainedSaved ? localDraft.version : snapshotVersion;
  const dirty = localDraft?.dirty === true;
  const stale =
    dirty &&
    (localDraft.version.revision !== props.snapshot.revision ||
      localDraft.version.baselineId !== snapshotVersion.baselineId);
  const savedRevision = props.snapshot.revision;
  const savedTarget =
    props.snapshot.draft?.target ?? props.snapshot.accepted?.target ?? EMPTY_TARGET;
  const currentTarget = withMilestones(dirty || retainedSaved ? localDraft.target : savedTarget);
  // Reads the draft from the update, not this render, so typing does not change its identity.
  const editTarget: EditProductTarget = (change) =>
    setProduct((previous) => {
      const local =
        previous !== null && (previous.dirty || previous.version.revision > savedRevision)
          ? previous
          : null;
      return {
        target: change(withMilestones(local?.target ?? savedTarget)),
        version: local?.version ?? snapshotVersion,
        dirty: true,
      };
    });
  const accepted = props.snapshot.accepted;
  const draft = props.snapshot.draft;
  const proposalChanges =
    accepted !== null && draft !== null ? compareProductScope(accepted.target, draft.target) : null;
  const capabilityChanges = proposalChanges?.capabilities ?? null;
  const acceptedMilestones = accepted?.target.milestones ?? [];
  const selectedMilestone =
    acceptedMilestones.find((milestone) => milestone.id === coverageMilestoneId) ?? null;
  const scopedCapabilities = (accepted?.target.capabilities ?? []).filter(
    (capability) =>
      selectedMilestone === null || selectedMilestone.capabilityIds.includes(capability.id),
  );
  const unlinkedCapabilities = scopedCapabilities.filter(
    (capability) =>
      !props.snapshot.coverage.find((item) => item.capabilityId === capability.id)?.cardIds.length,
  );
  const boardCardsById = new Map<string, WorkflowBoardCardSummary>(
    props.cards.map((card) => [card.cardId, card] as const),
  );

  // Reads the draft when it runs, so typing does not render the sections that hold this action.
  const submitAction = async (
    action:
      | { readonly type: "saveDraft"; readonly target: ProductTargetContent }
      | { readonly type: "submitDraft"; readonly baselineId: string }
      | { readonly type: "acceptBaseline"; readonly baselineId: string; readonly digest: string }
      | { readonly type: "linkCard"; readonly cardId: string; readonly capabilityIds: string[] }
      | { readonly type: "restoreIntent"; readonly bundle: ProductIntentBundle },
  ) => {
    if (
      !canMutate ||
      pending ||
      (dirty && (action.type === "submitDraft" || action.type === "acceptBaseline"))
    )
      return false;
    const submittedDraft = readProduct();
    const version =
      action.type === "saveDraft" && submittedDraft?.dirty
        ? submittedDraft.version
        : currentVersion;
    setPending(true);
    setError(null);
    const result = await applyCommand({
      environmentId: props.environmentId,
      input: {
        commandId: commandId(),
        projectId: props.projectId,
        expectedRevision: version.revision,
        expectedBaselineId: version.baselineId,
        action,
      },
    });
    setPending(false);
    if (result._tag === "Failure") {
      setError(failureMessage(result.cause));
      props.onRefresh();
      return false;
    }
    if (action.type === "saveDraft" || action.type === "restoreIntent") {
      const saved = result.value;
      setProduct((current) =>
        current === submittedDraft
          ? {
              target: saved.draft?.target ?? saved.accepted?.target ?? EMPTY_TARGET,
              version: { revision: saved.revision, baselineId: saved.accepted?.baselineId ?? null },
              dirty: false,
            }
          : current,
      );
    }
    setLinkSelections({});
    return true;
  };

  const saveDraft = async (event: FormEvent) => {
    event.preventDefault();
    await submitAction({ type: "saveDraft", target: currentTarget });
  };

  const updateTarget = <K extends keyof ProductTargetContent>(
    key: K,
    value: ProductTargetContent[K],
  ) => editTarget((target) => ({ ...target, [key]: value }));

  const handleIntentFile = async (event: ChangeEvent<HTMLInputElement>) => {
    const input = event.currentTarget;
    const file = input.files?.[0];
    if (file === undefined) return;
    return runWithCleanup(
      async () => {
        try {
          const parsed: unknown = JSON.parse(await file.text());
          setImportedBundle(decodeProductIntentBundle(parsed));
          setError(null);
        } catch (cause) {
          setError(cause instanceof Error ? cause.message : String(cause));
        }
      },
      () => {
        input.value = "";
      },
    );
  };

  const downloadIntent = async () => {
    setExportingIntent(true);
    setExportError(null);
    const result = await exportIntent({
      environmentId: props.environmentId,
      input: { projectId: props.projectId },
    });
    setExportingIntent(false);
    if (result._tag === "Failure") {
      setExportError(failureMessage(result.cause));
      return;
    }
    const bundle = result.value;
    if (bundle === null) {
      setExportError(gt("No accepted intent bundle is available."));
      return;
    }
    const url = URL.createObjectURL(
      new Blob([JSON.stringify(bundle, null, 2)], { type: "application/json" }),
    );
    const anchor = document.createElement("a");
    anchor.href = url;
    anchor.download = `product-intent-${props.projectId.replace(/[^a-zA-Z0-9._-]/g, "_")}.json`;
    anchor.click();
    URL.revokeObjectURL(url);
  };

  const fieldsDisabled = !canMutate || pending || (!dirty && draft?.status === "inReview");
  const isEmptyTarget = accepted === null && draft === null;

  const cardCapabilityIds = (cardId: string) => {
    if (Object.hasOwn(linkSelections, cardId)) return linkSelections[cardId] ?? [];
    return props.snapshot.coverage
      .filter((item) => item.cardIds.includes(cardId))
      .map((item) => item.capabilityId);
  };

  return (
    <div className="flex min-h-0 flex-1 flex-col overflow-y-auto">
      <div className="sticky top-0 z-10 flex flex-wrap items-center justify-between gap-3 border-b bg-background px-5 py-3">
        <div>
          <h2 className="text-base font-semibold">
            <T>Product target</T>
          </h2>
          <p className="text-xs text-muted-foreground">
            <T>Accepted scope stays visible while cards implement and verify it.</T>
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          {accepted !== null ? (
            <Badge variant="success" size="sm">
              <T>Accepted baseline</T>
            </Badge>
          ) : (
            <Badge variant="outline" size="sm">
              <T>No accepted baseline</T>
            </Badge>
          )}
          {draft !== null ? (
            <Badge variant={draft.status === "inReview" ? "warning" : "secondary"} size="sm">
              {draft.status === "inReview" ? gt("In review") : gt("Draft")}
            </Badge>
          ) : null}
        </div>
      </div>

      <div className="flex flex-col gap-6 p-5">
        {error !== null ? (
          <Alert variant="error">
            <AlertDescription>{error}</AlertDescription>
          </Alert>
        ) : null}

        {dirty ? (
          <>
            <WorkflowBoardLocalDraftNotice
              stale={stale}
              current={{
                revision: props.snapshot.revision,
                acceptedBaselineId: accepted?.baselineId ?? null,
                draft:
                  props.snapshot.draft?.target ?? props.snapshot.accepted?.target ?? EMPTY_TARGET,
              }}
              busy={pending}
              onDiscard={() => {
                setProduct(null);
                setError(null);
              }}
            />
            <p className="text-xs text-muted-foreground">
              <T>Save or discard local edits before submitting or accepting a saved draft.</T>
            </p>
          </>
        ) : null}
        <form className="flex flex-col" onSubmit={(event) => void saveDraft(event)}>
          <fieldset disabled={fieldsDisabled} className="flex flex-col gap-5">
            <div className="grid gap-4 md:grid-cols-2">
              <Field
                label={gt("Product name")}
                value={currentTarget.title}
                onChange={(value) => updateTarget("title", value)}
              />
              <Field
                label={gt("Purpose")}
                value={currentTarget.purpose}
                onChange={(value) => updateTarget("purpose", value)}
                multiline
              />
            </div>
            <div className="grid gap-4 md:grid-cols-2">
              <TextListField
                label={gt("Intended users")}
                value={currentTarget.users}
                onChange={(value) => updateTarget("users", value)}
              />
              <TextListField
                label={gt("Product outcomes")}
                value={currentTarget.outcomes}
                onChange={(value) => updateTarget("outcomes", value)}
              />
              <TextListField
                label={gt("Constraints")}
                value={currentTarget.constraints}
                onChange={(value) => updateTarget("constraints", value)}
              />
              <TextListField
                label={gt("Exclusions")}
                value={currentTarget.exclusions}
                onChange={(value) => updateTarget("exclusions", value)}
              />
              <TextListField
                label={gt("Finish conditions")}
                value={currentTarget.finishConditions}
                onChange={(value) => updateTarget("finishConditions", value)}
                help={gt("List observable conditions for the complete agreed product.")}
              />
            </div>

            <section
              className="flex flex-col gap-3 border-t pt-5"
              aria-labelledby="product-capabilities-heading"
            >
              <div className="flex items-center justify-between gap-3">
                <h3 id="product-capabilities-heading" className="text-sm font-semibold">
                  <T>Capabilities</T>
                </h3>
                <Button
                  type="button"
                  size="xs"
                  variant="outline"
                  disabled={fieldsDisabled}
                  onClick={() =>
                    editTarget((target) => ({
                      ...target,
                      capabilities: [
                        ...target.capabilities,
                        { id: `cap-${randomUUID()}`, title: "", outcome: "" },
                      ],
                    }))
                  }
                >
                  <PlusIcon />
                  <T>Add capability</T>
                </Button>
              </div>
              {currentTarget.capabilities.length === 0 ? (
                <p className="text-sm text-muted-foreground">
                  <T>Add capabilities to define the complete product scope.</T>
                </p>
              ) : (
                currentTarget.capabilities.map((capability, index) => (
                  <CapabilityRow
                    key={editorRowKeys.key(capability)}
                    capability={capability}
                    index={index}
                    rowKeys={editorRowKeys}
                    disabled={fieldsDisabled}
                    onEdit={editTarget}
                  />
                ))
              )}
            </section>

            <section
              className="flex flex-col gap-3 border-t pt-5"
              aria-labelledby="product-milestones-heading"
            >
              <div className="flex items-center justify-between gap-3">
                <h3 id="product-milestones-heading" className="text-sm font-semibold">
                  <T>Milestones</T>
                </h3>
                <Button
                  type="button"
                  size="xs"
                  variant="outline"
                  disabled={fieldsDisabled}
                  onClick={() =>
                    editTarget((target) => ({
                      ...target,
                      milestones: [
                        ...target.milestones,
                        { id: `milestone-${randomUUID()}`, title: "", capabilityIds: [] },
                      ],
                    }))
                  }
                >
                  <PlusIcon />
                  <T>Add milestone</T>
                </Button>
              </div>
              {currentTarget.milestones.map((milestone, index) => (
                <MilestoneRow
                  key={editorRowKeys.key(milestone)}
                  milestone={milestone}
                  capabilities={currentTarget.capabilities}
                  index={index}
                  rowKeys={editorRowKeys}
                  disabled={fieldsDisabled}
                  onEdit={editTarget}
                />
              ))}
            </section>

            <section
              className="flex flex-col gap-3 border-t pt-5"
              aria-labelledby="product-journeys-heading"
            >
              <div className="flex items-center justify-between gap-3">
                <h3 id="product-journeys-heading" className="text-sm font-semibold">
                  <T>Journeys</T>
                </h3>
                <Button
                  type="button"
                  size="xs"
                  variant="outline"
                  disabled={fieldsDisabled}
                  onClick={() =>
                    editTarget((target) => ({
                      ...target,
                      journeys: [
                        ...target.journeys,
                        {
                          id: `journey-${randomUUID()}`,
                          title: "",
                          actor: "",
                          trigger: "",
                          steps: [],
                          successfulOutcome: "",
                          failurePaths: [],
                          capabilityIds: [],
                        },
                      ],
                    }))
                  }
                >
                  <PlusIcon />
                  <T>Add journey</T>
                </Button>
              </div>
              {currentTarget.journeys.map((journey, index) => (
                <JourneyRow
                  key={editorRowKeys.key(journey)}
                  journey={journey}
                  index={index}
                  rowKeys={editorRowKeys}
                  disabled={fieldsDisabled}
                  onEdit={editTarget}
                />
              ))}
            </section>

            <section
              className="flex flex-col gap-3 border-t pt-5"
              aria-labelledby="product-requirements-heading"
            >
              <div className="flex items-center justify-between gap-3">
                <h3 id="product-requirements-heading" className="text-sm font-semibold">
                  <T>Requirements</T>
                </h3>
                <Button
                  type="button"
                  size="xs"
                  variant="outline"
                  disabled={fieldsDisabled}
                  onClick={() =>
                    editTarget((target) => ({
                      ...target,
                      requirements: [
                        ...target.requirements,
                        {
                          id: `req-${randomUUID()}`,
                          capabilityId: "",
                          statement: "",
                          expectedObservation: "",
                        },
                      ],
                    }))
                  }
                >
                  <PlusIcon />
                  <T>Add requirement</T>
                </Button>
              </div>
              {currentTarget.requirements.map((requirement, index) => (
                <RequirementRow
                  key={editorRowKeys.key(requirement)}
                  requirement={requirement}
                  index={index}
                  rowKeys={editorRowKeys}
                  disabled={fieldsDisabled}
                  onEdit={editTarget}
                  environmentId={props.environmentId}
                  projectId={props.projectId}
                  releaseExceptionsAvailable={props.releaseExceptionsAvailable === true}
                  canEditLinks={
                    props.decisionLinksAvailable === true &&
                    canMutate &&
                    !pending &&
                    draft?.status !== "inReview"
                  }
                />
              ))}
            </section>
          </fieldset>
          {proposalChanges !== null && capabilityChanges !== null && accepted && draft ? (
            <section
              className="flex flex-col gap-3 border-t pt-5"
              aria-labelledby="product-proposal-changes-heading"
            >
              <h3 id="product-proposal-changes-heading" className="text-sm font-semibold">
                <T>Proposal scope changes</T>
              </h3>
              {capabilityChanges.added.length === 0 &&
              capabilityChanges.removed.length === 0 &&
              capabilityChanges.changed.length === 0 ? (
                <p className="text-sm text-muted-foreground">
                  <T>No capability changes are proposed.</T>
                </p>
              ) : (
                <div className="grid gap-3 md:grid-cols-3">
                  <div className="rounded-lg border p-3">
                    <h4 className="text-xs font-semibold uppercase text-muted-foreground">
                      <T>Added capabilities</T>
                    </h4>
                    {capabilityChanges.added.length > 0 ? (
                      <ul className="mt-2 list-disc space-y-1 ps-4 text-sm">
                        {capabilityChanges.added.map((capability) => (
                          <li key={capability.id}>
                            <span className="font-medium">{capability.title || capability.id}</span>
                            {capability.outcome !== "" ? (
                              <span className="block text-xs text-muted-foreground">
                                {capability.outcome}
                              </span>
                            ) : null}
                          </li>
                        ))}
                      </ul>
                    ) : (
                      <p className="mt-2 text-xs text-muted-foreground">
                        <T>None</T>
                      </p>
                    )}
                  </div>
                  <div className="rounded-lg border p-3">
                    <h4 className="text-xs font-semibold uppercase text-muted-foreground">
                      <T>Removed capabilities</T>
                    </h4>
                    {capabilityChanges.removed.length > 0 ? (
                      <ul className="mt-2 list-disc space-y-1 ps-4 text-sm">
                        {capabilityChanges.removed.map((capability) => (
                          <li key={capability.id}>
                            <span className="font-medium">{capability.title || capability.id}</span>
                            {capability.outcome !== "" ? (
                              <span className="block text-xs text-muted-foreground">
                                {capability.outcome}
                              </span>
                            ) : null}
                          </li>
                        ))}
                      </ul>
                    ) : (
                      <p className="mt-2 text-xs text-muted-foreground">
                        <T>None</T>
                      </p>
                    )}
                  </div>
                  <div className="rounded-lg border p-3">
                    <h4 className="text-xs font-semibold uppercase text-muted-foreground">
                      <T>Changed capabilities</T>
                    </h4>
                    {capabilityChanges.changed.length > 0 ? (
                      <ul className="mt-2 list-disc space-y-2 ps-4 text-sm">
                        {capabilityChanges.changed.map(({ prior, proposed }) => (
                          <li key={proposed.id}>
                            {prior.title !== proposed.title ? (
                              <p>
                                {gt("Name: {before} → {after}", {
                                  before: prior.title || prior.id,
                                  after: proposed.title || proposed.id,
                                })}
                              </p>
                            ) : null}
                            {prior.outcome !== proposed.outcome ? (
                              <p>
                                {gt("Outcome: {before} → {after}", {
                                  before: prior.outcome,
                                  after: proposed.outcome,
                                })}
                              </p>
                            ) : null}
                          </li>
                        ))}
                      </ul>
                    ) : (
                      <p className="mt-2 text-xs text-muted-foreground">
                        <T>None</T>
                      </p>
                    )}
                  </div>
                </div>
              )}
              <WorkflowBoardProductScopeChanges
                accepted={accepted.target}
                proposed={draft.target}
                changes={proposalChanges}
                coverage={props.snapshot.coverage}
                cardsById={boardCardsById}
                onOpenCard={draft.status === "inReview" ? props.onOpenCard : undefined}
              />
            </section>
          ) : null}
          <div className="flex flex-wrap items-center gap-2 border-t pt-5">
            <Button type="submit" disabled={fieldsDisabled}>
              <SaveIcon />
              {pending ? <T>Saving…</T> : <T>Save draft</T>}
            </Button>
            {draft?.status === "draft" ? (
              <Button
                type="button"
                variant="outline"
                disabled={!canMutate || pending || dirty}
                onClick={() =>
                  void submitAction({ type: "submitDraft", baselineId: draft.baselineId })
                }
              >
                <T>Submit for review</T>
              </Button>
            ) : null}
            {draft?.status === "inReview" ? (
              <>
                <Button
                  type="button"
                  variant="outline"
                  disabled={!canMutate || pending}
                  onClick={() => void submitAction({ type: "saveDraft", target: currentTarget })}
                >
                  <T>Revise draft</T>
                </Button>
                <Button
                  type="button"
                  variant="outline"
                  disabled={!canMutate || pending || dirty}
                  onClick={() =>
                    void submitAction({
                      type: "acceptBaseline",
                      baselineId: draft.baselineId,
                      digest: draft.digest,
                    })
                  }
                >
                  <T>Accept reviewed baseline</T>
                </Button>
              </>
            ) : null}
          </div>
        </form>

        <section
          className="flex flex-col gap-3 border-t pt-5"
          aria-labelledby="product-intent-heading"
        >
          <div>
            <h3 id="product-intent-heading" className="text-sm font-semibold">
              <T>Portable product intent</T>
            </h3>
            <p className="text-xs text-muted-foreground">
              <T>Export or restore a validated product intent bundle.</T>
            </p>
          </div>
          {exportError !== null ? (
            <Alert variant="error">
              <AlertDescription>{exportError}</AlertDescription>
            </Alert>
          ) : null}
          {props.snapshot.acceptanceHistory ? (
            <WorkflowBoardAcceptanceHistory history={props.snapshot.acceptanceHistory} />
          ) : null}
          {props.snapshot.decisionProvenance ? (
            <WorkflowBoardDecisionProvenance history={props.snapshot.decisionProvenance} />
          ) : null}
          {props.snapshot.cliAdoptionHistorySummary ? (
            <details className="grid gap-1 rounded-lg border p-3 text-sm">
              <summary className="cursor-pointer font-medium">
                <T>Restored CLI adoption history</T>
              </summary>
              <p className="mt-2 text-muted-foreground">
                <T>
                  <Var>{props.snapshot.cliAdoptionHistorySummary.recordCount}</Var> archived records
                  across <Var>{props.snapshot.cliAdoptionHistorySummary.cardCount}</Var> cards.
                </T>
              </p>
              <p className="text-muted-foreground">
                <T>
                  Restored records are historical. Start a fresh adoption to authorize native work.
                </T>
              </p>
              {props.snapshot.cliAdoptionHistorySummary.omittedRecordCount > 0 ||
              props.snapshot.cliAdoptionHistorySummary.unavailableRecordCount > 0 ? (
                <p className="text-muted-foreground">
                  <T>
                    <Var>{props.snapshot.cliAdoptionHistorySummary.unavailableRecordCount}</Var>{" "}
                    unavailable and{" "}
                    <Var>{props.snapshot.cliAdoptionHistorySummary.omittedRecordCount}</Var> omitted
                    records.
                  </T>
                </p>
              ) : null}
              <p className="break-all font-mono text-xs text-muted-foreground">
                {props.snapshot.cliAdoptionHistorySummary.digest}
              </p>
              <WorkflowBoardArchivedValidatorEvidence
                key={JSON.stringify([props.environmentId, props.projectId])}
                environmentId={props.environmentId}
                projectId={props.projectId}
              />
              {props.archivedCliTitlesAvailable ? (
                <WorkflowBoardArchivedCliTitles
                  key={`${props.environmentId}:${props.projectId}:cli-titles`}
                  environmentId={props.environmentId}
                  projectId={props.projectId}
                />
              ) : null}
            </details>
          ) : null}
          <div className="flex flex-wrap items-center gap-2">
            <Button
              type="button"
              variant="outline"
              disabled={
                !canExport || pending || exportingIntent || (accepted === null && draft === null)
              }
              onClick={() => void downloadIntent()}
            >
              <DownloadIcon />
              <T>Download intent bundle</T>
            </Button>
            {exportingIntent ? (
              <span className="text-xs text-muted-foreground">
                <T>Preparing export…</T>
              </span>
            ) : null}
            {accepted === null && draft === null ? (
              <span className="text-xs text-muted-foreground">
                <T>No accepted intent bundle is available.</T>
              </span>
            ) : null}
          </div>
          {isEmptyTarget || importedBundle !== null ? (
            <div className="flex flex-col gap-3 rounded-lg border p-3">
              <label className="flex flex-col gap-1.5 text-xs font-medium">
                <T>Upload intent bundle</T>
                <input
                  type="file"
                  accept="application/json,.json"
                  disabled={!canMutate || pending || !isEmptyTarget}
                  onChange={(event) => void handleIntentFile(event)}
                />
              </label>
              {importedBundle !== null ? (
                <>
                  <p className="text-xs text-muted-foreground">
                    <T>Review this bundle before restoring it.</T> <T>Schema version:</T>{" "}
                    <Var>{importedBundle.schemaVersion}</Var> <T>Checksum:</T>{" "}
                    <Var>{importedBundle.checksum}</Var>
                  </p>
                  <details className="text-xs">
                    <summary className="cursor-pointer">
                      <T>Review intent data</T>
                    </summary>
                    <pre className="mt-2 max-h-64 overflow-auto whitespace-pre-wrap rounded bg-muted p-3">
                      {JSON.stringify(importedBundle.intent, null, 2)}
                    </pre>
                  </details>
                  <Button
                    type="button"
                    variant="outline"
                    disabled={!canMutate || pending || !isEmptyTarget}
                    onClick={async () => {
                      if (await submitAction({ type: "restoreIntent", bundle: importedBundle })) {
                        setImportedBundle(null);
                      }
                    }}
                  >
                    <FileUpIcon />
                    <T>Restore this intent</T>
                  </Button>
                  {!isEmptyTarget ? (
                    <p className="text-xs text-muted-foreground">
                      <T>
                        Restore is available only when this project has no saved product target.
                      </T>
                    </p>
                  ) : null}
                </>
              ) : null}
            </div>
          ) : (
            <p className="text-xs text-muted-foreground">
              <T>Restore is available only when this project has no saved product target.</T>
            </p>
          )}
        </section>

        <section
          className="flex flex-col gap-3 border-t pt-5"
          aria-labelledby="product-coverage-heading"
        >
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div>
              <h3 id="product-coverage-heading" className="text-sm font-semibold">
                <T>Capability coverage</T>
              </h3>
              <p className="text-xs text-muted-foreground">
                {selectedMilestone === null
                  ? gt("{count} accepted capabilities have no linked work card.", {
                      count: unlinkedCapabilities.length,
                    })
                  : gt("{count} of {total} capabilities in {milestone} have no linked work card.", {
                      count: unlinkedCapabilities.length,
                      total: scopedCapabilities.length,
                      milestone: selectedMilestone.title,
                    })}
              </p>
            </div>
            <Badge
              variant={
                unlinkedCapabilities.length === 0 && accepted !== null ? "success" : "warning"
              }
              size="sm"
            >
              {gt("{linked} of {total} linked", {
                linked: scopedCapabilities.length - unlinkedCapabilities.length,
                total: scopedCapabilities.length,
              })}
            </Badge>
          </div>
          {accepted === null ? (
            <p className="text-sm text-muted-foreground">
              <T>Accept a product baseline to track capability coverage.</T>
            </p>
          ) : (
            <>
              {acceptedMilestones.length > 0 ? (
                <div
                  role="group"
                  aria-label={gt("Coverage scope")}
                  className="flex flex-wrap gap-2"
                >
                  <Button
                    type="button"
                    size="xs"
                    variant={selectedMilestone === null ? "secondary" : "outline"}
                    aria-pressed={selectedMilestone === null}
                    onClick={() => setCoverageMilestoneId(null)}
                  >
                    <T>Full product</T>
                  </Button>
                  {acceptedMilestones.map((milestone) => (
                    <Button
                      key={milestone.id}
                      type="button"
                      size="xs"
                      variant={selectedMilestone?.id === milestone.id ? "secondary" : "outline"}
                      aria-pressed={selectedMilestone?.id === milestone.id}
                      onClick={() => setCoverageMilestoneId(milestone.id)}
                    >
                      {milestone.title || milestone.id}
                    </Button>
                  ))}
                </div>
              ) : null}
              <div className="divide-y rounded-lg border">
                {scopedCapabilities.map((capability) => {
                  const cardIds =
                    props.snapshot.coverage.find((entry) => entry.capabilityId === capability.id)
                      ?.cardIds ?? [];
                  return (
                    <div
                      key={capability.id}
                      className="flex flex-wrap items-center justify-between gap-2 p-3"
                    >
                      <div className="min-w-0">
                        <p className="text-sm font-medium">{capability.title || capability.id}</p>
                        <p className="text-xs text-muted-foreground">{capability.outcome}</p>
                      </div>
                      <Badge variant={cardIds.length > 0 ? "secondary" : "warning"} size="sm">
                        {cardIds.length > 0
                          ? gt("{count} linked cards", { count: cardIds.length })
                          : gt("Unlinked")}
                      </Badge>
                    </div>
                  );
                })}
              </div>
            </>
          )}

          <div className="flex flex-col gap-2 border-t pt-4">
            <h4 className="text-xs font-semibold uppercase text-muted-foreground">
              <T>Link work cards</T>
            </h4>
            {accepted === null ? (
              <p className="text-sm text-muted-foreground">
                <T>Accept a baseline before linking cards to capabilities.</T>
              </p>
            ) : props.cards.length === 0 ? (
              <p className="text-sm text-muted-foreground">
                <T>No workflow cards yet.</T>
              </p>
            ) : (
              props.cards.map((card) => {
                const selected = cardCapabilityIds(card.cardId);
                return (
                  <WorkflowBoardProductCardLinks
                    key={card.cardId}
                    card={card}
                    capabilities={accepted.target.capabilities}
                    selected={selected}
                    saved={props.snapshot.coverage.some((entry) =>
                      entry.cardIds.includes(card.cardId),
                    )}
                    changed={Object.hasOwn(linkSelections, card.cardId)}
                    disabled={!canMutate || pending}
                    onSelect={(capabilityIds) =>
                      setLinkSelections((current) => ({ ...current, [card.cardId]: capabilityIds }))
                    }
                    onSave={() =>
                      void submitAction({
                        type: "linkCard",
                        cardId: card.cardId,
                        capabilityIds: selected,
                      })
                    }
                  />
                );
              })
            )}
            {props.snapshot.legacyCardIds.length > 0 ? (
              <p className="text-xs text-muted-foreground">
                <T>Unlinked legacy cards:</T>{" "}
                {props.snapshot.legacyCardIds
                  .map((cardId) => boardCardsById.get(cardId)?.title ?? cardId)
                  .join(", ")}
              </p>
            ) : null}
          </div>
          {accepted !== null ? (
            <details className="text-xs text-muted-foreground">
              <summary className="cursor-pointer">
                <T>Baseline details</T>
              </summary>
              <p className="mt-2">
                <T>Baseline ID:</T> <Var>{accepted.baselineId}</Var>
              </p>
              <p>
                <T>Digest:</T> <Var>{accepted.digest}</Var>
              </p>
            </details>
          ) : null}
        </section>
      </div>
    </div>
  );
}
