import { useFeatureDraft } from "./WorkflowBoardAuthoringDrafts";
import { useAtomValue } from "@effect/atom-react";
import { workflowBoardErrorMessage } from "@legioncode/client-runtime/workflow-board";
import {
  PositiveInt,
  WorkflowBoardAcceptanceCriterion,
  WorkflowBoardSafeInputPath,
  WorkflowBoardBrownfieldContextInput,
  type EnvironmentId,
  type ModelSelection,
  type ProviderInteractionMode,
  type RuntimeMode,
  type ServerProvider,
  type ServerSettings,
  type ThreadId,
  type WorkflowBoardIntakeGoal,
  type WorkflowBoardPreparationObligations,
  type WorkflowBoardSpecDiff,
  type WorkflowBoardSpecSourceType,
  type WorkflowCardDetail,
} from "@legioncode/contracts";
import * as Cause from "effect/Cause";
import * as Option from "effect/Option";
import * as Schema from "effect/Schema";
import { msg, T, useGT, useMessages, Var } from "gt-react";
import { PlayIcon, SaveIcon } from "lucide-react";
import { useId, useState } from "react";

import { useAtomCommand } from "../../state/use-atom-command";
import { workflowBoard } from "../../state/workflowBoard";
import { Alert, AlertDescription, AlertTitle } from "../ui/alert";
import { Badge } from "../ui/badge";
import { Button } from "../ui/button";
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "../ui/collapsible";
import { Input } from "../ui/input";
import { Select, SelectItem, SelectPopup, SelectTrigger, SelectValue } from "../ui/select";
import { Textarea } from "../ui/textarea";
import {
  WorkflowBoardSpecPreparationEditor,
  hasUncapturedPreparationArtifacts,
  normalizedPreparation,
} from "./WorkflowBoardPreparationEditor";
import {
  WorkflowBoardBrownfieldContextEditor,
  buildBrownfieldDraft,
  brownfieldDraftValue,
  type BrownfieldDraft,
} from "./WorkflowBoardBrownfieldContextEditor";
import {
  canStartWorkflowBoardAuthoring,
  formatAcceptanceCriteriaLines,
  isSafeWorkflowBoardInputPath,
  normalizeWorkspaceStrategy,
  carryCriterionSourceFields,
  parseAcceptanceCriteriaLines,
  parseSpecListLines,
  resolveDefaultBoardLaunchConfig,
} from "./workflowBoard.logic";

import { WorkflowBoardIntakeSourceAssessment } from "./WorkflowBoardIntakeSourceAssessment";

export interface SpecDraftState {
  readonly baseRevision: number;
  readonly title: string;
  readonly brief: string;
  readonly intakeGoal: WorkflowBoardIntakeGoal;
  readonly inputPathsText: string;
  readonly acceptanceText: string;
  readonly acceptanceConditions: ReadonlyMap<string, string>;
  readonly constraintsText: string;
  readonly sourceRefsText: string;
  readonly brownfieldContext: BrownfieldDraft;
  readonly preparationObligations: WorkflowBoardPreparationObligations | undefined;
}

const decodeBrownfieldContext = Schema.decodeUnknownOption(WorkflowBoardBrownfieldContextInput, {
  onExcessProperty: "error",
});
const isAcceptanceCriterion = Schema.is(WorkflowBoardAcceptanceCriterion);

export function buildSpecDraft(card: WorkflowCardDetail): SpecDraftState {
  return {
    baseRevision: card.revision,
    title: card.spec.title,
    brief: card.spec.brief,
    intakeGoal: card.spec.maintenanceIntake ? "maintenance" : (card.spec.intakeGoal ?? "change"),
    inputPathsText: (card.spec.sourceInputDigests ?? []).map((entry) => entry.path).join("\n"),
    acceptanceText: formatAcceptanceCriteriaLines(card.spec.acceptanceCriteria),
    acceptanceConditions: new Map(
      card.spec.acceptanceCriteria.flatMap(({ id, notApplicableWhen }) =>
        notApplicableWhen === undefined ? [] : [[id, notApplicableWhen] as const],
      ),
    ),
    constraintsText: card.spec.constraints.join("\n"),
    sourceRefsText: card.spec.sourceRefs.join("\n"),
    brownfieldContext: buildBrownfieldDraft(card.spec.brownfieldContext),
    preparationObligations: card.spec.preparationObligations,
  };
}

export function WorkflowBoardSpecEditor(props: {
  readonly environmentId: EnvironmentId;
  readonly card: WorkflowCardDetail;
  readonly brownfieldAvailable?: boolean;
  readonly intakeSourceAssessmentAvailable?: boolean;
  readonly criterionApplicabilityAvailable?: boolean;
  readonly preparationAvailable?: boolean;
  readonly providers: ReadonlyArray<ServerProvider>;
  readonly settings: ServerSettings;
  readonly modelSelection: ModelSelection | null;
  readonly runtimeMode: RuntimeMode;
  readonly interactionMode: ProviderInteractionMode;
  readonly workspaceStrategy: WorkflowCardDetail["workspaceStrategy"];
  readonly workspaceStrategyValid: boolean;
  readonly activeSpecThreadId: ThreadId | null;
  readonly onSpecStarted?: (threadId: ThreadId) => void;
  readonly onActionError: (message: string | null) => void;
  readonly onActionNotice: (message: string | null) => void;
}) {
  const gt = useGT();
  const messages = useMessages();
  const inputPathsHintId = useId();
  const { card } = props;

  const canUpdateSpec = useAtomValue(workflowBoard.updateSpec.permissionAtom(props.environmentId));
  const canStartStage = useAtomValue(workflowBoard.startStage.permissionAtom(props.environmentId));
  const authoringActive = canStartWorkflowBoardAuthoring(card);

  const updateSpec = useAtomCommand(workflowBoard.updateSpec, {
    label: "workflow board update spec",
    reportFailure: false,
  });
  const startStage = useAtomCommand(workflowBoard.startStage, {
    label: "workflow board start stage",
    reportFailure: false,
  });

  const [draft, setDraft] = useFeatureDraft(
    props.environmentId,
    card.projectId,
    card.cardId,
    "spec",
  );
  const [savingSpec, setSavingSpec] = useState(false);
  const [startingSpec, setStartingSpec] = useState(false);
  const [lastDiff, setLastDiff] = useState<WorkflowBoardSpecDiff | null>(null);
  const [refreshProvenance, setRefreshProvenance] = useState(false);

  const activeDraft = draft ?? buildSpecDraft(card);
  const draftStaleVsServer = draft !== null && draft.baseRevision !== card.revision;
  const preparation = activeDraft.preparationObligations;
  const preparationEdited =
    props.preparationAvailable &&
    preparation !== undefined &&
    preparation !== card.spec.preparationObligations;
  const incompletePreparationCapture =
    preparationEdited && hasUncapturedPreparationArtifacts(preparation.specArtifacts);

  const updateDraftField = (patch: Partial<SpecDraftState>) => {
    setDraft((prev) => ({
      ...(prev ?? buildSpecDraft(card)),
      ...patch,
    }));
  };

  const parsedInputPaths = parseSpecListLines(activeDraft.inputPathsText);
  const acceptanceCriteria = carryCriterionSourceFields(
    parseAcceptanceCriteriaLines(
      activeDraft.acceptanceText,
      card.spec.acceptanceCriteria.map(({ id }) => id),
    ),
    card.spec.acceptanceCriteria,
  ).map((criterion) => {
    const condition = activeDraft.acceptanceConditions.get(criterion.id)?.trim();
    return condition ? { ...criterion, notApplicableWhen: condition } : criterion;
  });
  const sourceTypedCriteria = acceptanceCriteria.filter(
    (criterion) => criterion.kind !== undefined || criterion.priority !== undefined,
  );
  const invalidApplicability = acceptanceCriteria.some(
    (criterion) => "notApplicableWhen" in criterion && !isAcceptanceCriterion(criterion),
  );
  const invalidInputPath =
    parsedInputPaths.find((candidate) => !isSafeWorkflowBoardInputPath(candidate)) ?? null;
  const brownfieldValue = brownfieldDraftValue(activeDraft.brownfieldContext);
  const brownfieldContext = Option.getOrNull(decodeBrownfieldContext(brownfieldValue));
  const brownfieldContextError =
    props.brownfieldAvailable && brownfieldContext === null
      ? gt(
          "Complete each context field, use safe source paths, and link preservation obligations to observations. Context is limited to 100 entries, 20 source files, and 128 KiB.",
        )
      : null;
  const savedBrownfieldContext = card.spec.brownfieldContext;
  const brownfieldEdited =
    JSON.stringify(brownfieldValue) !==
    JSON.stringify(brownfieldDraftValue(buildBrownfieldDraft(savedBrownfieldContext)));
  const canRefreshProvenance = !brownfieldEdited && savedBrownfieldContext !== undefined;
  const brownfieldUpdate = !props.brownfieldAvailable
    ? null
    : brownfieldEdited
      ? brownfieldContext
      : refreshProvenance && canRefreshProvenance
        ? {
            observations: savedBrownfieldContext.observations,
            preservation: savedBrownfieldContext.preservation,
            intendedChanges: savedBrownfieldContext.intendedChanges,
            uncertainties: savedBrownfieldContext.uncertainties,
          }
        : null;

  const launchDefaults = resolveDefaultBoardLaunchConfig({
    providers: props.providers,
    settings: props.settings,
    projectId: card.projectId,
    card,
  });
  const effectiveModelSelection = props.modelSelection ?? launchDefaults.modelSelection;

  const sourceTypeLabel = (source: WorkflowBoardSpecSourceType): string => {
    switch (source) {
      case "idea":
        return gt("Idea", { $context: "workflow board spec source type badge" });
      case "file":
        return gt("Brief file", { $context: "workflow board spec source type badge" });
      case "codebase":
        return gt("Codebase", { $context: "workflow board spec source type badge" });
    }
  };

  const intakeGoalLabel = (goal: WorkflowBoardIntakeGoal): string => {
    switch (goal) {
      case "greenfield":
        return gt("Greenfield", { $context: "workflow board intake goal" });
      case "change":
        return gt("Change", { $context: "workflow board intake goal" });
      case "maintenance":
        return messages(msg("Maintenance"));
      case "audit":
        return gt("Audit", { $context: "workflow board intake goal" });
    }
  };

  const handleSaveSpec = async () => {
    const trimmedTitle = activeDraft.title.trim();
    if (
      trimmedTitle === "" ||
      savingSpec ||
      draftStaleVsServer ||
      !canUpdateSpec ||
      invalidInputPath !== null ||
      invalidApplicability ||
      incompletePreparationCapture ||
      brownfieldContextError !== null
    )
      return;
    setSavingSpec(true);
    props.onActionError(null);
    props.onActionNotice(null);

    const result = await updateSpec({
      environmentId: props.environmentId,
      input: {
        cardId: card.cardId,
        expectedRevision: PositiveInt.make(activeDraft.baseRevision),
        title: trimmedTitle,
        brief: activeDraft.brief,
        intakeGoal: activeDraft.intakeGoal,
        inputPaths: parsedInputPaths.map((entry) => WorkflowBoardSafeInputPath.make(entry.trim())),
        acceptanceCriteria,
        constraints: parseSpecListLines(activeDraft.constraintsText),
        sourceRefs: parseSpecListLines(activeDraft.sourceRefsText),
        ...(brownfieldUpdate === null ? {} : { brownfieldContext: brownfieldUpdate }),
        ...(preparationEdited
          ? { preparationObligations: normalizedPreparation(preparation) }
          : {}),
      },
    });
    setSavingSpec(false);

    if (result._tag === "Failure") {
      props.onActionError(
        workflowBoardErrorMessage(Cause.squash(result.cause), messages) ??
          gt("Could not save spec."),
      );
      return;
    }

    setDraft(null);
    setRefreshProvenance(false);
    setLastDiff(result.value.diff ?? null);
    props.onActionNotice(
      gt("Spec saved at revision {revision}.", { revision: result.value.revision }),
    );
  };

  const handleStartSpecThread = async () => {
    if (
      !canStartStage ||
      !authoringActive ||
      !props.settings.workflowsEnabled ||
      startingSpec ||
      effectiveModelSelection === null ||
      !props.workspaceStrategyValid
    ) {
      return;
    }
    setStartingSpec(true);
    props.onActionError(null);
    props.onActionNotice(null);

    const result = await startStage({
      environmentId: props.environmentId,
      input: {
        cardId: card.cardId,
        expectedRevision: PositiveInt.make(card.revision),
        stage: "spec",
        modelSelection: effectiveModelSelection,
        runtimeMode: props.runtimeMode,
        interactionMode: props.interactionMode,
        workspaceStrategy: normalizeWorkspaceStrategy(props.workspaceStrategy),
      },
    });
    setStartingSpec(false);

    if (result._tag === "Failure") {
      props.onActionError(
        workflowBoardErrorMessage(Cause.squash(result.cause), messages) ??
          gt("Could not start Spec thread."),
      );
      return;
    }
    props.onSpecStarted?.(result.value.threadId);
    props.onActionNotice(
      result.value.resumed
        ? gt("Resumed Spec authoring thread.")
        : gt("Started Spec authoring thread."),
    );
  };

  const intake = card.spec.intakeAnalysis ?? null;

  return (
    <section aria-labelledby="spec-section-heading" className="flex flex-col gap-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-2">
          <h3 id="spec-section-heading" className="text-sm font-semibold text-foreground">
            <T>Spec authoring</T>
          </h3>
          <Badge variant="outline" size="sm">
            {sourceTypeLabel(card.spec.sourceType)}
          </Badge>
          <Badge variant="secondary" size="sm">
            {card.spec.assistanceMode}
          </Badge>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <Button
            type="button"
            size="sm"
            variant="outline"
            disabled={
              !canStartStage ||
              !authoringActive ||
              !props.settings.workflowsEnabled ||
              startingSpec ||
              effectiveModelSelection === null ||
              !props.workspaceStrategyValid
            }
            onClick={() => void handleStartSpecThread()}
          >
            <PlayIcon />
            {startingSpec ? (
              <T>Starting Spec…</T>
            ) : props.activeSpecThreadId !== null ? (
              <T>Resume Spec thread</T>
            ) : (
              <T>Start Spec thread</T>
            )}
          </Button>
          <Button
            type="button"
            size="sm"
            variant="outline"
            disabled={
              !canUpdateSpec ||
              savingSpec ||
              draftStaleVsServer ||
              activeDraft.title.trim() === "" ||
              invalidInputPath !== null ||
              invalidApplicability ||
              incompletePreparationCapture ||
              brownfieldContextError !== null
            }
            onClick={() => void handleSaveSpec()}
          >
            <SaveIcon />
            {savingSpec ? <T>Saving…</T> : <T>Save spec</T>}
          </Button>
        </div>
      </div>

      {props.brownfieldAvailable || card.spec.brownfieldContext !== undefined ? (
        <WorkflowBoardBrownfieldContextEditor
          value={activeDraft.brownfieldContext}
          sources={card.spec.brownfieldContext?.sources ?? []}
          disabled={!props.brownfieldAvailable || savingSpec || !canUpdateSpec}
          error={brownfieldContextError}
          canRefresh={canRefreshProvenance}
          refreshRequested={refreshProvenance}
          onRefresh={() => setRefreshProvenance((value) => !value)}
          onChange={(brownfieldContext) => {
            setRefreshProvenance(false);
            updateDraftField({ brownfieldContext });
          }}
        />
      ) : null}

      {props.preparationAvailable || preparation ? (
        <WorkflowBoardSpecPreparationEditor
          environmentId={props.environmentId}
          projectId={card.projectId}
          cardId={card.cardId}
          value={preparation}
          committed={card.spec.preparationObligations?.specArtifacts ?? []}
          disabled={
            !props.preparationAvailable || savingSpec || !canUpdateSpec || draftStaleVsServer
          }
          onChange={(preparationObligations) => updateDraftField({ preparationObligations })}
        />
      ) : null}
      {incompletePreparationCapture ? (
        <p role="status" className="text-sm text-muted-foreground">
          <T>Inspect and select a source file for every preparation artifact before saving.</T>
        </p>
      ) : null}

      {draftStaleVsServer ? (
        <Alert variant="warning" role="note">
          <AlertTitle>
            <T>Newer server revision available</T>
          </AlertTitle>
          <AlertDescription>
            <div className="flex flex-wrap items-center justify-between gap-2">
              <span>
                <T>
                  Your local draft started at revision <Var>{draft.baseRevision}</Var>, while the
                  server is at revision <Var>{card.revision}</Var>.
                </T>
              </span>
              <Button
                type="button"
                size="xs"
                variant="outline"
                onClick={() => {
                  setDraft(null);
                  setRefreshProvenance(false);
                }}
              >
                <T>Reset to server</T>
              </Button>
            </div>
          </AlertDescription>
        </Alert>
      ) : null}

      {intake !== null ? (
        <div className="rounded-lg border bg-muted/20 p-3 text-xs">
          <p className="font-medium text-foreground">
            <T>Brownfield intake scan</T>
          </p>
          <div className="mt-2 grid gap-2 sm:grid-cols-3">
            <div>
              <span className="font-medium text-muted-foreground">
                <T>
                  Supplied decisions (<Var>{intake.suppliedDecisions.length}</Var>)
                </T>
              </span>
              <ul className="mt-1 list-disc space-y-0.5 ps-4 text-muted-foreground">
                {intake.suppliedDecisions.map((item) => (
                  <li key={item}>{item}</li>
                ))}
              </ul>
            </div>
            {intake.inferredDecisions.length > 0 ? (
              <div>
                <span className="font-medium text-muted-foreground">
                  <T>
                    Inferred codebase signals (<Var>{intake.inferredDecisions.length}</Var>)
                  </T>
                </span>
                <ul className="mt-1 list-disc space-y-0.5 ps-4 text-muted-foreground">
                  {intake.inferredDecisions.map((item) => (
                    <li key={item}>{item}</li>
                  ))}
                </ul>
              </div>
            ) : null}
            {intake.observedSources && intake.observedSources.length > 0 ? (
              <div>
                <span className="font-medium text-muted-foreground">
                  <T>Observed source files</T>
                </span>
                <ul className="mt-1 space-y-1 text-muted-foreground">
                  {intake.observedSources.map((source) => (
                    <li key={source.path}>
                      <details>
                        <summary className="cursor-pointer">{source.path}</summary>
                        <code className="break-all">{source.digest}</code>
                        {source.entryPoints.length > 0 ? (
                          <p>{source.entryPoints.join(", ")}</p>
                        ) : null}
                      </details>
                    </li>
                  ))}
                </ul>
              </div>
            ) : null}
            <div>
              <span className="font-medium text-muted-foreground">
                <T>
                  Missing decisions (<Var>{intake.missingDecisions.length}</Var>)
                </T>
              </span>
              <ul className="mt-1 list-disc space-y-0.5 ps-4 text-muted-foreground">
                {intake.missingDecisions.map((item) => (
                  <li key={item}>{item}</li>
                ))}
              </ul>
            </div>
            {intake.unexaminedScope && intake.unexaminedScope.length > 0 ? (
              <div>
                <span className="font-medium text-muted-foreground">
                  <T>Inventory limits</T>
                </span>
                <ul className="mt-1 list-disc space-y-0.5 ps-4 text-muted-foreground">
                  {intake.unexaminedScope.map((item) => (
                    <li key={item}>{item}</li>
                  ))}
                </ul>
              </div>
            ) : null}
          </div>
          {props.intakeSourceAssessmentAvailable ? (
            <WorkflowBoardIntakeSourceAssessment environmentId={props.environmentId} card={card} />
          ) : null}
        </div>
      ) : null}

      <div className="grid gap-3 sm:grid-cols-2">
        <div className="flex flex-col gap-1.5">
          <label htmlFor="spec-title-input" className="text-xs font-medium text-muted-foreground">
            <T>Spec title</T>
          </label>
          <Input
            id="spec-title-input"
            value={activeDraft.title}
            onValueChange={(value) => updateDraftField({ title: value })}
            disabled={savingSpec || !canUpdateSpec}
          />
        </div>

        <div className="flex flex-col gap-1.5">
          <span className="text-xs font-medium text-muted-foreground">
            <T>Intake goal</T>
          </span>
          <Select
            value={activeDraft.intakeGoal}
            disabled={savingSpec || !canUpdateSpec}
            onValueChange={(value) => {
              if (
                value === "greenfield" ||
                value === "change" ||
                value === "maintenance" ||
                value === "audit"
              ) {
                updateDraftField({ intakeGoal: value });
              }
            }}
          >
            <SelectTrigger size="sm" aria-label={gt("Intake goal")}>
              <SelectValue>{intakeGoalLabel(activeDraft.intakeGoal)}</SelectValue>
            </SelectTrigger>
            <SelectPopup>
              <SelectItem value="greenfield">{intakeGoalLabel("greenfield")}</SelectItem>
              <SelectItem value="change">{intakeGoalLabel("change")}</SelectItem>
              {card.spec.maintenanceIntake ? (
                <SelectItem value="maintenance">{intakeGoalLabel("maintenance")}</SelectItem>
              ) : null}
              <SelectItem value="audit">{intakeGoalLabel("audit")}</SelectItem>
            </SelectPopup>
          </Select>
        </div>
      </div>

      <div className="flex flex-col gap-1.5">
        <label htmlFor="spec-brief-input" className="text-xs font-medium text-muted-foreground">
          <T>Spec brief (Markdown)</T>
        </label>
        <Textarea
          id="spec-brief-input"
          rows={6}
          value={activeDraft.brief}
          onChange={(event) => updateDraftField({ brief: event.target.value })}
          disabled={savingSpec || !canUpdateSpec}
        />
      </div>

      <div className="grid gap-3 sm:grid-cols-2">
        <div className="flex flex-col gap-1.5">
          <label htmlFor="spec-ac-input" className="text-xs font-medium text-muted-foreground">
            <T>Acceptance criteria (one per line)</T>
          </label>
          <Textarea
            id="spec-ac-input"
            rows={3}
            placeholder={gt("AC-1: Board displays four stage columns")}
            value={activeDraft.acceptanceText}
            onChange={(event) => updateDraftField({ acceptanceText: event.target.value })}
            disabled={savingSpec || !canUpdateSpec}
          />
          {sourceTypedCriteria.length > 0 ? (
            <ul
              data-criterion-source-fields="true"
              className="flex flex-col gap-0.5 font-mono text-2xs text-muted-foreground"
            >
              {sourceTypedCriteria
                .toSorted((a, b) => (a.priority ?? "P9").localeCompare(b.priority ?? "P9"))
                .map((criterion) => (
                  <li key={criterion.id}>
                    {[criterion.id, criterion.priority, criterion.kind].filter(Boolean).join(" · ")}
                  </li>
                ))}
            </ul>
          ) : null}
        </div>

        <div className="flex flex-col gap-1.5">
          <label
            htmlFor="spec-constraints-input"
            className="text-xs font-medium text-muted-foreground"
          >
            <T>Constraints (one per line)</T>
          </label>
          <Textarea
            id="spec-constraints-input"
            rows={3}
            value={activeDraft.constraintsText}
            onChange={(event) => updateDraftField({ constraintsText: event.target.value })}
            disabled={savingSpec || !canUpdateSpec}
          />
        </div>
      </div>

      {props.criterionApplicabilityAvailable && acceptanceCriteria.length > 0 ? (
        <details className="rounded-md border p-3">
          <summary className="cursor-pointer text-sm font-medium">
            <T>Acceptance criteria applicability</T>
          </summary>
          <div className="mt-2 grid gap-2 sm:grid-cols-2">
            {[...new Set(acceptanceCriteria.map(({ id }) => id))].map((criterionId) => (
              <label key={criterionId} className="flex flex-col gap-1 text-xs">
                <span>{gt("When {criterionId} does not apply", { criterionId })}</span>
                <Textarea
                  rows={2}
                  value={activeDraft.acceptanceConditions.get(criterionId) ?? ""}
                  disabled={savingSpec || !canUpdateSpec}
                  onChange={(event) =>
                    updateDraftField({
                      acceptanceConditions: new Map(activeDraft.acceptanceConditions).set(
                        criterionId,
                        event.target.value,
                      ),
                    })
                  }
                />
              </label>
            ))}
          </div>
          {invalidApplicability ? (
            <p role="alert" className="mt-2 text-xs text-destructive-foreground">
              <T>Each applicability condition must fit within 8 KiB.</T>
            </p>
          ) : null}
        </details>
      ) : null}

      <div className="grid gap-3 sm:grid-cols-2">
        <div className="flex flex-col gap-1.5">
          <label htmlFor="spec-refs-input" className="text-xs font-medium text-muted-foreground">
            <T>Source references (one per line)</T>
          </label>
          <Textarea
            id="spec-refs-input"
            rows={2}
            value={activeDraft.sourceRefsText}
            onChange={(event) => updateDraftField({ sourceRefsText: event.target.value })}
            disabled={savingSpec || !canUpdateSpec}
          />
        </div>

        <div className="flex flex-col gap-1.5">
          <label
            htmlFor="spec-input-paths-input"
            className="text-xs font-medium text-muted-foreground"
          >
            <T>Input file paths (one per line)</T>
          </label>
          <Textarea
            id="spec-input-paths-input"
            rows={2}
            aria-invalid={invalidInputPath !== null || undefined}
            aria-describedby={invalidInputPath !== null ? inputPathsHintId : undefined}
            value={activeDraft.inputPathsText}
            onChange={(event) => updateDraftField({ inputPathsText: event.target.value })}
            disabled={savingSpec || !canUpdateSpec}
          />
          {invalidInputPath !== null ? (
            <p id={inputPathsHintId} role="alert" className="text-xs text-destructive-foreground">
              <T>
                Invalid workspace-relative path: <Var>{invalidInputPath}</Var>
              </T>
            </p>
          ) : null}
        </div>
      </div>

      {lastDiff !== null && lastDiff.unifiedDiff.trim() !== "" ? (
        <Collapsible>
          <CollapsibleTrigger className="rounded-sm text-xs font-medium text-primary underline underline-offset-2 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring">
            <T>
              View latest spec diff (<Var>{lastDiff.changedFields.join(", ")}</Var>)
            </T>
          </CollapsibleTrigger>
          <CollapsibleContent>
            <pre className="mt-2 max-h-60 overflow-auto rounded-md border bg-muted/30 p-3 font-mono text-xs text-foreground">
              {lastDiff.unifiedDiff}
            </pre>
          </CollapsibleContent>
        </Collapsible>
      ) : null}
    </section>
  );
}
