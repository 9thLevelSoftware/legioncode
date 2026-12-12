import { WorkflowBoardCliHistoricalExecutionEvidence } from "./WorkflowBoardCliHistoricalExecutionEvidence";
import { WorkflowBoardCliAcceptanceReceipt } from "./WorkflowBoardCliAcceptanceReceipt";
import { useAtomValue } from "@effect/atom-react";
import {
  isValidCliImportDirInput,
  workflowBoardCardStatusLabel,
  workflowBoardCliImportHistoricalReceiptKindLabel,
  workflowBoardCliImportPolicyStatusLabel,
  workflowBoardErrorMessage,
  workflowBoardStageLabel,
} from "@legioncode/client-runtime/workflow-board";
import {
  WorkflowBoardSafeInputPath,
  WorkflowBoardRequestError,
  type EnvironmentId,
  type ModelSelection,
  type ProjectId,
  type ServerProvider,
  type ServerSettings,
  type WorkflowBoardPreviewCliImportResult,
  type WorkflowBoardStage,
  type WorkflowCardId,
} from "@legioncode/contracts";
import * as Cause from "effect/Cause";
import * as Schema from "effect/Schema";
import { T, useGT, useMessages, Var } from "gt-react";
import { AlertTriangleIcon, InfoIcon, RefreshCwIcon, ShieldAlertIcon } from "lucide-react";
import { useEffect, useId, useRef, useState, type FormEvent } from "react";

import { useAtomCommand } from "../../state/use-atom-command";
import { workflowBoard } from "../../state/workflowBoard";
import { Alert, AlertDescription, AlertTitle } from "../ui/alert";
import { Badge } from "../ui/badge";
import { Button } from "../ui/button";
import { Checkbox } from "../ui/checkbox";
import {
  Dialog,
  DialogClose,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogPanel,
  DialogPopup,
  DialogTitle,
} from "../ui/dialog";
import { Input } from "../ui/input";
import { Select, SelectItem, SelectPopup, SelectTrigger, SelectValue } from "../ui/select";
import {
  formatArgvTokens,
  isWorkflowBoardWorkspaceStrategyValid,
  normalizeWorkspaceStrategy,
  resolveDefaultBoardLaunchConfig,
} from "./workflowBoard.logic";
import { WorkflowBoardLaunchControls } from "./WorkflowBoardLaunchControls";
import { WorkflowBoardCliPreparationReview } from "./WorkflowBoardCliPreparationReview";
import { WorkflowBoardCliAssistance } from "./WorkflowBoardCliAssistance";
import {
  WorkflowBoardCliSourceFileComparison,
  WorkflowBoardCliSourceFiles,
} from "./WorkflowBoardCliSourceFiles";

const DEFAULT_CLI_DIR = ".legion-cli";
const decodeWorkflowBoardRequestError = Schema.decodeUnknownOption(WorkflowBoardRequestError);
type PreparationMappings = NonNullable<
  NonNullable<
    WorkflowBoardPreviewCliImportResult["specManifest"]
  >[number]["preparationAcceptanceMappings"]
>;

function PreparedAcceptanceMethods({ mappings }: { readonly mappings: PreparationMappings }) {
  const gt = useGT();
  return (
    <details className="w-full min-w-0 space-y-2 text-xs">
      <summary className="cursor-pointer text-foreground">
        {gt("Prepared acceptance methods")}
      </summary>
      <ul className="flex flex-col gap-3">
        {mappings.map((mapping) => (
          <li key={mapping.criterionId} className="flex min-w-0 flex-col gap-1 border-t pt-2">
            <p className="font-mono font-medium">{mapping.criterionId}</p>
            <p className="text-muted-foreground">
              {mapping.methodSelection === "sole_method"
                ? gt("Legion CLI uses this method when no method ID is specified.")
                : gt("Legion CLI requires a method ID for this criterion.")}
            </p>
            <dl className="grid min-w-0 grid-cols-[auto_minmax(0,1fr)] gap-x-2">
              {mapping.taskIds.length > 0 ? (
                <>
                  <dt className="text-muted-foreground">{gt("Responsible tasks")}</dt>
                  <dd className="font-mono wrap-anywhere">{mapping.taskIds.join(", ")}</dd>
                </>
              ) : null}
              {mapping.notApplicableWhen !== undefined ? (
                <>
                  <dt className="text-muted-foreground">{gt("Not applicable when")}</dt>
                  <dd className="whitespace-pre-wrap wrap-anywhere">{mapping.notApplicableWhen}</dd>
                </>
              ) : null}
            </dl>
            <ul className="flex flex-col gap-2">
              {mapping.methods.map((method) => (
                <li key={method.id} className="rounded-md bg-muted/50 px-2 py-1.5">
                  <p className="font-mono wrap-anywhere">
                    {method.id} · {method.kind}
                  </p>
                  <dl className="grid min-w-0 grid-cols-[auto_minmax(0,1fr)] gap-x-2">
                    {[
                      [gt("Expected observation"), method.expectedObservation],
                      [gt("Task"), method.taskId],
                      [gt("Command"), method.command],
                      [gt("Validator"), method.validatorId],
                      [gt("Procedure"), method.procedure],
                    ].map(([label, value]) =>
                      value === undefined ? null : (
                        <div key={label} className="contents">
                          <dt className="text-muted-foreground">{label}</dt>
                          <dd className="whitespace-pre-wrap wrap-anywhere">{value}</dd>
                        </div>
                      ),
                    )}
                  </dl>
                </li>
              ))}
            </ul>
          </li>
        ))}
      </ul>
    </details>
  );
}

export function WorkflowBoardCliImportDialog(props: {
  readonly open: boolean;
  readonly onOpenChange: (open: boolean) => void;
  readonly environmentId: EnvironmentId;
  readonly projectId: ProjectId;
  readonly providers: ReadonlyArray<ServerProvider>;
  readonly settings: ServerSettings;
  readonly existingWorktreePaths: ReadonlyArray<string>;
  readonly nativeAdoptionAvailable?: boolean;
  readonly nativeMethodCompletionAvailable?: boolean;
  readonly nativeStrategyInputsAvailable?: boolean;
  readonly nativeIntegrationMethodsAvailable?: boolean;
  readonly nativeMixedMethodsAvailable?: boolean;
  readonly nativeComponentAssuranceAvailable?: boolean;
  readonly nativeOrderedTestingAvailable?: boolean;
  readonly nativeTitleReconciliationAvailable?: boolean;
  readonly onImported: (cardId: WorkflowCardId, stage: WorkflowBoardStage) => void;
}) {
  const gt = useGT();
  const messages = useMessages();
  const cliDirHintId = useId();
  const specSelectionId = useId();
  const acknowledgePoliciesId = useId();
  const unsupportedPoliciesTitleId = useId();

  const canPreview = useAtomValue(
    workflowBoard.previewCliImport.permissionAtom(props.environmentId),
  );
  const canApply = useAtomValue(workflowBoard.applyCliImport.permissionAtom(props.environmentId));
  const canAdopt = useAtomValue(
    workflowBoard.adoptAssessedCliDraft.permissionAtom(props.environmentId),
  );
  const previewCliImport = useAtomCommand(workflowBoard.previewCliImport, {
    label: "workflow board preview cli import",
    reportFailure: false,
  });
  const applyCliImport = useAtomCommand(workflowBoard.applyCliImport, {
    label: "workflow board apply cli import",
    reportFailure: false,
  });
  const adoptAssessedCliDraft = useAtomCommand(workflowBoard.adoptAssessedCliDraft, {
    label: "workflow board adopt assessed CLI draft",
    reportFailure: false,
  });

  const defaults = resolveDefaultBoardLaunchConfig({
    providers: props.providers,
    settings: props.settings,
    projectId: props.projectId,
  });

  const previewSeqRef = useRef(0);

  const [cliDir, setCliDir] = useState(DEFAULT_CLI_DIR);
  const [openGeneration, setOpenGeneration] = useState(0);
  const [settledAutoPreviewKey, setSettledAutoPreviewKey] = useState<string | null>(null);
  const [previewState, setPreviewState] = useState<{
    readonly cliDir: string;
    readonly result: WorkflowBoardPreviewCliImportResult;
  } | null>(null);
  const [manualPendingCliDir, setManualPendingCliDir] = useState<string | null>(null);
  const [applying, setApplying] = useState(false);
  const [previewErrorState, setPreviewErrorState] = useState<{
    readonly cliDir: string;
    readonly cause: unknown;
  } | null>(null);
  const [selectedSpecId, setSelectedSpecId] = useState<string | null>(null);
  const [applyError, setApplyError] = useState<string | null>(null);
  const [acknowledgePolicies, setAcknowledgePolicies] = useState(false);
  const [modelSelection, setModelSelection] = useState<ModelSelection | null>(null);
  const [runtimeMode, setRuntimeMode] = useState(defaults.runtimeMode);
  const [interactionMode, setInteractionMode] = useState(defaults.interactionMode);
  const [workspaceStrategy, setWorkspaceStrategy] = useState(defaults.workspaceStrategy);

  const trimmedCliDir = cliDir.trim();
  const normalizedCliDir = trimmedCliDir || DEFAULT_CLI_DIR;
  const cliDirValid = isValidCliImportDirInput(cliDir);
  const autoPreviewKey =
    props.open && canPreview ? `${props.environmentId}:${props.projectId}:${openGeneration}` : null;
  const isInitialAutoPreviewPending =
    autoPreviewKey !== null &&
    settledAutoPreviewKey !== autoPreviewKey &&
    manualPendingCliDir === null;
  const pendingCliDir =
    manualPendingCliDir ?? (isInitialAutoPreviewPending ? DEFAULT_CLI_DIR : null);
  const previewing = pendingCliDir !== null;
  const previewingCurrentDir = pendingCliDir === normalizedCliDir;
  const previewedCliDir = previewState?.cliDir ?? null;
  const preview =
    previewState !== null && previewState.cliDir === normalizedCliDir ? previewState.result : null;
  const previewErrorCause =
    previewErrorState !== null && previewErrorState.cliDir === normalizedCliDir
      ? previewErrorState.cause
      : null;
  const previewError =
    previewErrorCause === null
      ? null
      : (workflowBoardErrorMessage(previewErrorCause, messages) ??
        gt("Could not preview CLI project."));
  const availableSpecIds = (() => {
    if (previewErrorCause === null) return [];
    const error = decodeWorkflowBoardRequestError(previewErrorCause);
    return error._tag === "Some" ? (error.value.availableSpecIds ?? []) : [];
  })();
  const effectiveModelSelection = modelSelection ?? defaults.modelSelection;
  const workspaceStrategyValid = isWorkflowBoardWorkspaceStrategyValid(workspaceStrategy);

  const blockingUnacknowledgedPolicies = (preview?.unsupportedPolicies ?? []).filter(
    (policy) => policy.blocksExecution && policy.status !== "acknowledged",
  );

  // oxlint-disable-next-line legioncode/no-unreasoned-state-sync -- fetches live .legion-cli directory preview from server on dialog open because disk lock files change outside WebSocket state
  useEffect(() => {
    if (autoPreviewKey === null) return;
    let active = true;
    const seq = ++previewSeqRef.current;
    const targetCliDir = DEFAULT_CLI_DIR;
    void previewCliImport({
      environmentId: props.environmentId,
      input: {
        projectId: props.projectId,
        cliDir: WorkflowBoardSafeInputPath.make(targetCliDir),
      },
    }).then((result) => {
      if (!active || previewSeqRef.current !== seq) return;
      setSettledAutoPreviewKey(autoPreviewKey);
      setApplyError(null);
      setAcknowledgePolicies(false);
      if (result._tag === "Failure") {
        setPreviewState(null);
        setPreviewErrorState({ cliDir: targetCliDir, cause: Cause.squash(result.cause) });
        return;
      }
      setPreviewErrorState(null);
      setPreviewState({ cliDir: targetCliDir, result: result.value });
    });
    return () => {
      active = false;
    };
  }, [autoPreviewKey, props.environmentId, props.projectId, previewCliImport]);

  const handleCliDirChange = (nextValue: string) => {
    setCliDir(nextValue);
    setSelectedSpecId(null);
    const nextNormalized = nextValue.trim() || DEFAULT_CLI_DIR;
    if (previewState !== null && previewState.cliDir !== nextNormalized) {
      setPreviewState(null);
      setAcknowledgePolicies(false);
    }
    if (previewErrorState !== null && previewErrorState.cliDir !== nextNormalized) {
      setPreviewErrorState(null);
    }
    setApplyError(null);
  };

  const closeAndReset = () => {
    previewSeqRef.current += 1;
    setOpenGeneration((prev) => prev + 1);
    setSettledAutoPreviewKey(null);
    setCliDir(DEFAULT_CLI_DIR);
    setPreviewState(null);
    setManualPendingCliDir(null);
    setPreviewErrorState(null);
    setSelectedSpecId(null);
    setApplyError(null);
    setAcknowledgePolicies(false);
    setModelSelection(null);
    setRuntimeMode(defaults.runtimeMode);
    setInteractionMode(defaults.interactionMode);
    setWorkspaceStrategy(defaults.workspaceStrategy);
    props.onOpenChange(false);
  };

  const handleDialogOpenChange = (nextOpen: boolean) => {
    if (!nextOpen) {
      if (applying) return;
      closeAndReset();
      return;
    }
    props.onOpenChange(true);
  };

  const handlePreview = async () => {
    const targetCliDir = normalizedCliDir;
    if (!canPreview || applying || !cliDirValid || pendingCliDir === targetCliDir) return;
    const seq = ++previewSeqRef.current;
    setSettledAutoPreviewKey(autoPreviewKey);
    setManualPendingCliDir(targetCliDir);
    setPreviewErrorState(null);
    setApplyError(null);
    setAcknowledgePolicies(false);

    const result = await previewCliImport({
      environmentId: props.environmentId,
      input: {
        projectId: props.projectId,
        ...(selectedSpecId !== null ? { specId: selectedSpecId } : {}),
        ...(trimmedCliDir !== "" ? { cliDir: WorkflowBoardSafeInputPath.make(trimmedCliDir) } : {}),
      },
    });
    if (previewSeqRef.current !== seq) return;
    setManualPendingCliDir(null);

    if (result._tag === "Failure") {
      setPreviewState(null);
      setPreviewErrorState({ cliDir: targetCliDir, cause: Cause.squash(result.cause) });
      return;
    }

    setPreviewErrorState(null);
    setPreviewState({ cliDir: targetCliDir, result: result.value });
  };

  const compatibility = preview?.adoptionCompatibility;
  const preparationProposal = preview?.specManifest?.find(
    (entry) => entry.specId === preview?.specId,
  )?.preparationReview?.nativePreparationProposal;
  const requiredInputs =
    compatibility?.requiredNativeInputs ??
    (compatibility?.methodCatalogDraft === undefined ? [] : (["acceptanceMethods"] as const));
  const canSupplyLocalInputs =
    requiredInputs.length > 0 &&
    requiredInputs.every((input) => {
      if (input === "acceptanceMethods") {
        return (
          props.nativeMethodCompletionAvailable === true &&
          compatibility?.methodCatalogDraft !== undefined
        );
      }
      if (input === "integrationMethods") {
        return (
          props.nativeIntegrationMethodsAvailable === true &&
          compatibility?.integrationCatalogDraft !== undefined
        );
      }
      if (input === "mixedMethods") {
        return (
          props.nativeMixedMethodsAvailable === true &&
          compatibility?.mixedCatalogDraft !== undefined
        );
      }
      if (input === "componentAssurance") return props.nativeComponentAssuranceAvailable === true;
      if (input === "orderedTesting") return props.nativeOrderedTestingAvailable === true;
      return props.nativeStrategyInputsAvailable === true;
    });
  const adoptable =
    props.nativeAdoptionAvailable === true &&
    preview !== null &&
    (compatibility?.verdict === "supportedDraft" ||
      (compatibility?.verdict === "needsNativeInput" && canSupplyLocalInputs)) &&
    compatibility.sourceDigest === preview.sourceDigest &&
    preparationProposal !== undefined &&
    preview.activeLocks.length === 0 &&
    (selectedSpecId === null || selectedSpecId === preview.specId);
  const importBlocked =
    applying ||
    previewing ||
    !cliDirValid ||
    !workspaceStrategyValid ||
    normalizedCliDir !== previewedCliDir;
  const applyDisabled = importBlocked || !canApply || preview?.canApply !== true;
  const adoptDisabled = importBlocked || !canAdopt || !adoptable;

  const importReview = async (mode: "legacy" | "assessed") => {
    if (preview === null || (mode === "legacy" ? applyDisabled : adoptDisabled)) return;

    setApplying(true);
    setApplyError(null);

    let result;
    try {
      const shouldAcknowledge =
        mode === "legacy" && acknowledgePolicies && blockingUnacknowledgedPolicies.length > 0;
      const source = {
        projectId: props.projectId,
        ...(preview.specId !== "" ? { specId: preview.specId } : {}),
        ...(preview.sourceDigest !== undefined
          ? { expectedSourceDigest: preview.sourceDigest }
          : {}),
        ...(trimmedCliDir !== "" ? { cliDir: WorkflowBoardSafeInputPath.make(trimmedCliDir) } : {}),
        ...(shouldAcknowledge
          ? {
              acknowledgeUnsupportedPolicies: true,
              acknowledgedPolicies: blockingUnacknowledgedPolicies.map((policy) => policy.key),
            }
          : {}),
        ...(effectiveModelSelection !== null ? { modelSelection: effectiveModelSelection } : {}),
        runtimeMode,
        interactionMode,
        workspaceStrategy: normalizeWorkspaceStrategy(workspaceStrategy),
      };
      if (mode === "assessed") {
        if (!compatibility || !preparationProposal) {
          setApplying(false);
          setApplyError(gt("Preview the source again before adopting a native draft."));
          return;
        }
        result = await adoptAssessedCliDraft({
          environmentId: props.environmentId,
          input: {
            draft: { source, preparationProposal },
            expectedCompatibilityDigest: compatibility.compatibilityDigest,
          },
        });
      } else {
        result = await applyCliImport({ environmentId: props.environmentId, input: source });
      }
    } catch (error) {
      setApplying(false);
      setApplyError(
        workflowBoardErrorMessage(error, messages) ?? gt("Could not import CLI project."),
      );
      return;
    }

    setApplying(false);
    if (result._tag === "Failure") {
      setApplyError(
        workflowBoardErrorMessage(Cause.squash(result.cause), messages) ??
          gt("Could not import CLI project."),
      );
      return;
    }

    closeAndReset();
    props.onImported(result.value.cardId, result.value.card.stage);
  };

  const handleApply = (event: FormEvent) => {
    event.preventDefault();
    void importReview("legacy");
  };

  return (
    <Dialog
      open={props.open}
      onOpenChange={handleDialogOpenChange}
      disablePointerDismissal={applying}
    >
      <DialogPopup className="max-w-3xl" showCloseButton={!applying}>
        <form
          className="flex min-h-0 flex-1 flex-col"
          onSubmit={(event) => void handleApply(event)}
        >
          <DialogHeader>
            <DialogTitle>
              <T>Import CLI project</T>
            </DialogTitle>
            <DialogDescription>
              <T>
                Preview an existing .legion-cli directory, review historical receipts and adopted
                policies, and import explicitly into the project workflow board.
              </T>
            </DialogDescription>
          </DialogHeader>

          <DialogPanel>
            <div className="flex flex-col gap-1.5">
              <label
                htmlFor="workflow-cli-import-dir"
                className="text-xs font-medium text-foreground"
              >
                <T>CLI directory (relative to workspace)</T>
              </label>
              <div className="flex flex-wrap items-center gap-2">
                <Input
                  id="workflow-cli-import-dir"
                  font="mono"
                  aria-invalid={!cliDirValid || undefined}
                  aria-describedby={!cliDirValid ? cliDirHintId : undefined}
                  placeholder={gt(".legion-cli", {
                    $context: "workflow board cli import directory placeholder",
                  })}
                  value={cliDir}
                  onValueChange={handleCliDirChange}
                  disabled={applying}
                  className="min-w-0 flex-1"
                />
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  disabled={
                    !canPreview ||
                    applying ||
                    !cliDirValid ||
                    previewingCurrentDir ||
                    (availableSpecIds.length > 0 && selectedSpecId === null)
                  }
                  onClick={() => void handlePreview()}
                >
                  <RefreshCwIcon />
                  {previewingCurrentDir ? <T>Previewing…</T> : <T>Preview import</T>}
                </Button>
              </div>
              {!cliDirValid ? (
                <p id={cliDirHintId} role="alert" className="text-xs text-destructive-foreground">
                  <T>
                    Enter a safe workspace-relative path (no traversal, .git, or credential files).
                  </T>
                </p>
              ) : null}
            </div>

            {previewError !== null ? (
              <Alert variant="error">
                <AlertTriangleIcon />
                <AlertTitle>
                  <T>Preview failed</T>
                </AlertTitle>
                <AlertDescription>{previewError}</AlertDescription>
              </Alert>
            ) : null}

            {availableSpecIds.length > 0 ? (
              <div className="flex flex-col gap-1.5">
                <label htmlFor={specSelectionId} className="text-xs font-medium text-foreground">
                  <T>Select a specification to preview</T>
                </label>
                <Select
                  value={selectedSpecId}
                  onValueChange={(value) => setSelectedSpecId(value)}
                  items={availableSpecIds.map((specId) => ({ value: specId, label: specId }))}
                >
                  <SelectTrigger id={specSelectionId} aria-label={gt("Select a specification")}>
                    <SelectValue placeholder={gt("Choose a specification")} />
                  </SelectTrigger>
                  <SelectPopup>
                    {availableSpecIds.map((specId) => (
                      <SelectItem key={specId} value={specId}>
                        <span className="font-mono">{specId}</span>
                      </SelectItem>
                    ))}
                  </SelectPopup>
                </Select>
                <p className="text-xs text-muted-foreground">
                  <T>Choose one specification, then preview again to bind the import to it.</T>
                </p>
              </div>
            ) : null}

            {applyError !== null ? (
              <Alert variant="error">
                <AlertTriangleIcon />
                <AlertTitle>
                  <T>Import failed</T>
                </AlertTitle>
                <AlertDescription>{applyError}</AlertDescription>
              </Alert>
            ) : null}

            {preview !== null ? (
              <div className="flex flex-col gap-4">
                {preview.adoptionCompatibility &&
                preview.adoptionCompatibility.sourceDigest === preview.sourceDigest ? (
                  <details className="grid gap-2 rounded-lg border p-3 text-xs">
                    <summary className="cursor-pointer text-sm font-medium">
                      <T>Native adoption compatibility</T>
                    </summary>
                    <div className="mt-2 grid gap-1">
                      <p>
                        {preview.adoptionCompatibility.verdict === "supportedDraft" ? (
                          <T>Supported for a native draft</T>
                        ) : preview.adoptionCompatibility.verdict === "needsNativeInput" ? (
                          requiredInputs.length === 1 &&
                          (requiredInputs[0] === "acceptanceMethods" ||
                            requiredInputs[0] === "integrationMethods" ||
                            requiredInputs[0] === "mixedMethods") ? (
                            <T>Adoption requires local acceptance method details</T>
                          ) : (
                            <T>Adoption requires local Plan details</T>
                          )
                        ) : (
                          <T>Source obligations block native adoption</T>
                        )}
                      </p>
                      {preview.adoptionCompatibility.blockers.length > 0 ? (
                        <ul className="grid gap-1">
                          {preview.adoptionCompatibility.blockers.map((blocker) => (
                            <li key={`${blocker.field}:${blocker.code}`} className="break-words">
                              <strong>{blocker.field}</strong> · {blocker.message}
                            </li>
                          ))}
                        </ul>
                      ) : null}
                      {compatibility?.assuranceSource ? (
                        <details>
                          <summary className="cursor-pointer">
                            <T>Source assurance requirements</T>
                          </summary>
                          <ul className="grid gap-2 py-2">
                            {compatibility.assuranceSource.records.map((record) => (
                              <li key={record.key} className="grid gap-1">
                                <p className="break-all">
                                  {record.sourcePath} {record.sourcePointer}
                                </p>
                                {record.validators.map((validator) => (
                                  <p key={validator.index} className="break-all">
                                    {[
                                      validator.id,
                                      validator.extensionRef,
                                      validator.extensionCheckId,
                                      validator.componentDigest,
                                    ]
                                      .filter(Boolean)
                                      .join(" · ")}
                                  </p>
                                ))}
                                {record.methods.map((method) => (
                                  <p key={method.index}>
                                    {[method.id, method.validatorId, method.expectedObservation]
                                      .filter(Boolean)
                                      .join(" · ")}
                                  </p>
                                ))}
                                {record.blockers.map((blocker) => (
                                  <p key={`${blocker.field}:${blocker.code}`}>{blocker.message}</p>
                                ))}
                              </li>
                            ))}
                          </ul>
                        </details>
                      ) : null}
                      <p className="break-all font-mono text-muted-foreground">
                        {preview.adoptionCompatibility.compatibilityDigest}
                      </p>
                    </div>
                  </details>
                ) : null}
                {preview.assistanceHistory ? (
                  <WorkflowBoardCliAssistance history={preview.assistanceHistory} />
                ) : null}
                {preview.specManifest && preview.specManifest.length > 0 ? (
                  <section
                    className="flex flex-col gap-2 rounded-lg border p-3"
                    aria-label={gt("Discovered specifications")}
                  >
                    <h3 className="text-sm font-medium">
                      <T>Discovered specifications</T>
                    </h3>
                    <ul className="flex flex-col gap-1 text-xs">
                      {preview.specManifest.map((entry) => (
                        <li key={entry.specId} className="flex flex-wrap items-center gap-x-2">
                          <span className="font-mono">{entry.specId}</span>
                          {entry.preparationPolicyVersion !== null ? (
                            <span className="text-muted-foreground">
                              <T>
                                Policy version <Var>{entry.preparationPolicyVersion}</Var>
                              </T>
                            </span>
                          ) : null}
                          {entry.specPath !== null ? (
                            <span className="font-mono text-muted-foreground">
                              {entry.specPath}
                            </span>
                          ) : null}
                          {entry.predecessorSpecId ? (
                            <span className="text-muted-foreground">
                              <T>
                                Predecessor Spec <Var>{entry.predecessorSpecId}</Var>
                              </T>
                            </span>
                          ) : null}
                          {entry.preparationReviewError ? (
                            <p
                              role="note"
                              className="w-full text-destructive-foreground wrap-anywhere"
                            >
                              {entry.preparationReviewError}
                            </p>
                          ) : null}
                          {entry.acceptanceReceipt ? (
                            <WorkflowBoardCliAcceptanceReceipt preview={entry.acceptanceReceipt} />
                          ) : null}
                          {entry.preparationReview ? (
                            <WorkflowBoardCliPreparationReview review={entry.preparationReview} />
                          ) : null}
                          {entry.preparationAcceptanceMappings &&
                          entry.preparationAcceptanceMappings.length > 0 ? (
                            <PreparedAcceptanceMethods
                              mappings={entry.preparationAcceptanceMappings}
                            />
                          ) : null}
                        </li>
                      ))}
                    </ul>
                  </section>
                ) : null}
                {preview.activeLocks.length > 0 ||
                (!preview.canApply &&
                  (!adoptable || !canAdopt || preview.reconciliation?.nativeOwned)) ? (
                  <Alert variant="error">
                    <ShieldAlertIcon />
                    <AlertTitle>
                      {preview.activeLocks.length > 0
                        ? gt("Active CLI run detected: takeover refused")
                        : preview.reconciliation?.nativeOwned &&
                            preview.reconciliation.sourceChanged
                          ? gt("CLI source changed after native edits")
                          : gt("CLI import blocked")}
                    </AlertTitle>
                    <AlertDescription>
                      <p>
                        {preview.activeLocks.length === 0 &&
                        preview.reconciliation?.nativeOwned &&
                        preview.reconciliation.sourceChanged
                          ? gt(
                              "Continue editing the native card. Inspect the CLI source here to reconcile any intentional changes.",
                            )
                          : (preview.refusalReason ??
                            gt("Stop the active CLI run before importing into LegionCode."))}
                      </p>
                      {preview.activeLocks.length > 0 ? (
                        <ul className="mt-2 flex flex-col gap-1 font-mono text-2xs">
                          {preview.activeLocks.map((lock) => (
                            <li key={`${lock.kind}:${lock.relativePath}`}>
                              <Var>{lock.kind}</Var> · <Var>{lock.relativePath}</Var>
                              {lock.pid !== null ? (
                                <T>
                                  {" "}
                                  (pid <Var>{lock.pid}</Var>)
                                </T>
                              ) : null}
                              {lock.runId !== null ? (
                                <T>
                                  {" "}
                                  · run <Var>{lock.runId}</Var>
                                </T>
                              ) : null}
                              : <Var>{lock.message}</Var>
                            </li>
                          ))}
                        </ul>
                      ) : null}
                    </AlertDescription>
                  </Alert>
                ) : null}

                {preview.reconciliation ? (
                  <details className="rounded-lg border p-3 text-xs">
                    <summary className="cursor-pointer text-sm font-medium">
                      <T>CLI source reconciliation</T>
                    </summary>
                    <dl className="mt-2 grid grid-cols-[auto_minmax(0,1fr)] gap-x-3 gap-y-1">
                      <dt>
                        <T>Last imported source digest</T>
                      </dt>
                      <dd className="font-mono wrap-anywhere">
                        {preview.reconciliation.importedSourceDigest}
                      </dd>
                      <dt>
                        <T>Current CLI source digest</T>
                      </dt>
                      <dd className="font-mono wrap-anywhere">
                        {preview.reconciliation.currentSourceDigest}
                      </dd>
                      <dt>
                        <T>Last imported card revision</T>
                      </dt>
                      <dd className="font-mono">{preview.reconciliation.lastImportedRevision}</dd>
                      <dt>
                        <T>Current card revision</T>
                      </dt>
                      <dd className="font-mono">{preview.reconciliation.cardRevision}</dd>
                    </dl>
                    {preview.reconciliation.sourceFileComparison ? (
                      <WorkflowBoardCliSourceFileComparison
                        comparison={preview.reconciliation.sourceFileComparison}
                      />
                    ) : null}
                    {props.nativeTitleReconciliationAvailable &&
                    preview.reconciliation.sourceChanged &&
                    preview.reconciliation.nativeOwned ? (
                      <Button
                        type="button"
                        size="xs"
                        variant="outline"
                        onClick={() => {
                          const cardId = preview.reconciliation?.cardId;
                          if (cardId) {
                            closeAndReset();
                            props.onImported(cardId, "spec");
                          }
                        }}
                      >
                        <T>Open native card</T>
                      </Button>
                    ) : null}
                  </details>
                ) : null}

                {preview.sourceInputManifest ? (
                  <WorkflowBoardCliSourceFiles manifest={preview.sourceInputManifest} />
                ) : null}

                {preview.staleLocks.length > 0 ? (
                  <Alert variant="info" role="note">
                    <InfoIcon />
                    <AlertTitle>
                      <T>Stale CLI locks</T>
                    </AlertTitle>
                    <AlertDescription>
                      <ul className="flex flex-col gap-1 font-mono text-2xs">
                        {preview.staleLocks.map((lock) => (
                          <li key={`${lock.kind}:${lock.relativePath}`}>
                            <Var>{lock.relativePath}</Var>
                            {lock.pid !== null ? (
                              <T>
                                {" "}
                                (dead pid <Var>{lock.pid}</Var>)
                              </T>
                            ) : null}
                            : <Var>{lock.message}</Var>
                          </li>
                        ))}
                      </ul>
                    </AlertDescription>
                  </Alert>
                ) : null}

                {preview.warnings.length > 0 ? (
                  <Alert variant="warning" role="note">
                    <AlertTriangleIcon />
                    <AlertTitle>
                      <T>Import notes</T>
                    </AlertTitle>
                    <AlertDescription>
                      <ul className="flex flex-col gap-1 text-xs">
                        {preview.warnings.map((warning) => (
                          <li key={warning}>{warning}</li>
                        ))}
                      </ul>
                    </AlertDescription>
                  </Alert>
                ) : null}

                {preview.unsupportedPolicies.length > 0 ? (
                  <Alert
                    variant="warning"
                    role="region"
                    aria-labelledby={unsupportedPoliciesTitleId}
                    data-cli-import-policies="true"
                  >
                    <AlertTriangleIcon />
                    <AlertTitle id={unsupportedPoliciesTitleId}>
                      <T>
                        Unsupported adopted CLI policies (
                        <Var>{preview.unsupportedPolicies.length}</Var>)
                      </T>
                    </AlertTitle>
                    <AlertDescription>
                      <ul className="mt-1 flex flex-col gap-2">
                        {preview.unsupportedPolicies.map((policy) => (
                          <li
                            key={policy.key}
                            className="flex flex-col gap-1 rounded border bg-background/80 p-2 text-xs"
                          >
                            <div className="flex flex-wrap items-center justify-between gap-2">
                              <div className="flex flex-wrap items-center gap-1.5">
                                <span className="font-mono font-semibold text-foreground">
                                  {policy.key}
                                </span>
                                <Badge variant="outline" size="sm">
                                  {policy.category}
                                </Badge>
                                <Badge
                                  variant={policy.status === "acknowledged" ? "success" : "warning"}
                                  size="sm"
                                >
                                  {workflowBoardCliImportPolicyStatusLabel(policy.status, messages)}
                                </Badge>
                                {policy.blocksExecution ? (
                                  <Badge variant="error" size="sm">
                                    <T>Blocks Execute</T>
                                  </Badge>
                                ) : null}
                              </div>
                              <span className="font-mono text-2xs text-muted-foreground">
                                {policy.sourcePath}
                              </span>
                            </div>
                            <p className="text-foreground">{policy.summary}</p>
                            {policy.configuredValue !== null ? (
                              <p className="font-mono text-2xs text-muted-foreground">
                                <T>
                                  Configured: <Var>{policy.configuredValue}</Var>
                                </T>
                              </p>
                            ) : null}
                          </li>
                        ))}
                      </ul>
                      {blockingUnacknowledgedPolicies.length > 0 ? (
                        <label
                          htmlFor={acknowledgePoliciesId}
                          className="mt-3 flex cursor-pointer items-center gap-2 text-xs text-foreground"
                        >
                          <Checkbox
                            id={acknowledgePoliciesId}
                            checked={acknowledgePolicies}
                            onCheckedChange={(checked) => setAcknowledgePolicies(Boolean(checked))}
                            disabled={applying}
                          />
                          <span>
                            <T>
                              Acknowledge blocking unsupported policies during import so Execute can
                              run in LegionCode
                            </T>
                          </span>
                        </label>
                      ) : null}
                    </AlertDescription>
                  </Alert>
                ) : null}

                <section className="flex flex-col gap-2 rounded-lg border bg-card p-3 text-xs">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div className="flex flex-wrap items-center gap-2">
                      <h3 className="text-sm font-semibold text-foreground">{preview.title}</h3>
                      <Badge variant="outline" size="sm">
                        {preview.specId}
                      </Badge>
                      <Badge variant="outline" size="sm">
                        {workflowBoardStageLabel(preview.stage, messages)}
                      </Badge>
                      <Badge
                        variant={preview.status === "blocked" ? "error" : "secondary"}
                        size="sm"
                      >
                        {workflowBoardCardStatusLabel(preview.status, messages)}
                      </Badge>
                      {preview.alreadyImported ? (
                        <Badge variant="info" size="sm">
                          <T>Already imported (re-syncs idempotently)</T>
                        </Badge>
                      ) : null}
                    </div>
                    {preview.existingCardId !== null ? (
                      <span className="font-mono text-2xs text-muted-foreground">
                        {preview.existingCardId}
                      </span>
                    ) : null}
                  </div>

                  <p className="font-mono text-2xs text-muted-foreground">{preview.sourcePath}</p>

                  <div className="grid gap-2 sm:grid-cols-3">
                    <div className="rounded border bg-background p-2">
                      <span className="text-muted-foreground">
                        <T>Decisions</T>
                      </span>
                      <p className="font-mono font-semibold text-foreground">
                        {preview.decisionIds.length}
                      </p>
                    </div>
                    <div className="rounded border bg-background p-2">
                      <span className="text-muted-foreground">
                        <T>Assumptions</T>
                      </span>
                      <p className="font-mono font-semibold text-foreground">
                        {preview.assumptionIds.length}
                      </p>
                    </div>
                    <div className="rounded border bg-background p-2">
                      <span className="text-muted-foreground">
                        <T>Acceptance criteria</T>
                      </span>
                      <p className="font-mono font-semibold text-foreground">
                        {preview.acceptanceCriterionIds.length}
                      </p>
                    </div>
                  </div>
                </section>

                <section className="flex flex-col gap-2 rounded-lg border bg-card p-3 text-xs">
                  <div className="flex items-center justify-between gap-2">
                    <h3 className="font-semibold text-foreground">
                      <T>
                        Preserved tasks (<Var>{preview.tasks.length}</Var>)
                      </T>
                    </h3>
                  </div>
                  {preview.tasks.length === 0 ? (
                    <p className="text-muted-foreground">
                      <T>No CLI tasks found.</T>
                    </p>
                  ) : (
                    <ul className="flex flex-col gap-2">
                      {preview.tasks.map((task) => (
                        <li
                          key={task.taskId}
                          data-cli-preview-task={task.taskId}
                          className="flex flex-col gap-1 rounded border bg-background p-2"
                        >
                          <div className="flex flex-wrap items-center justify-between gap-2">
                            <div className="flex flex-wrap items-center gap-2">
                              <span className="font-mono font-semibold text-foreground">
                                {task.taskId}
                              </span>
                              <span className="text-foreground">{task.title}</span>
                            </div>
                            <Badge
                              variant={task.status === "blocked" ? "error" : "secondary"}
                              size="sm"
                            >
                              {task.status}
                            </Badge>
                          </div>
                          {task.blockerSummary ? (
                            <p className="text-destructive-foreground">{task.blockerSummary}</p>
                          ) : null}
                          {task.verificationCommands.length > 0 ? (
                            <p className="font-mono text-2xs text-muted-foreground">
                              {task.verificationCommands.map(formatArgvTokens).join(" ; ")}
                            </p>
                          ) : null}
                          {task.missingLogNotes.map((note) => (
                            <p
                              key={`${note.relativePath}:${note.note}`}
                              className="text-warning-foreground"
                            >
                              <span className="font-mono">{note.relativePath}</span>: {note.note}
                            </p>
                          ))}
                        </li>
                      ))}
                    </ul>
                  )}
                </section>

                {preview.historicalReceipts.length > 0 ? (
                  <section className="flex flex-col gap-2 rounded-lg border bg-card p-3 text-xs">
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <h3 className="font-semibold text-foreground">
                        <T>
                          Historical receipts (<Var>{preview.historicalReceipts.length}</Var>)
                        </T>
                      </h3>
                      <Badge variant="secondary" size="sm">
                        <T>Requires native revalidation</T>
                      </Badge>
                    </div>
                    <ul className="flex flex-col gap-1.5">
                      {preview.historicalReceipts.map((receipt) => (
                        <li
                          key={receipt.id}
                          className="flex flex-col gap-1 rounded border bg-background p-2"
                        >
                          <div className="flex flex-wrap items-center justify-between gap-2">
                            <div className="flex flex-wrap items-center gap-1.5">
                              <Badge variant="outline" size="sm">
                                {workflowBoardCliImportHistoricalReceiptKindLabel(
                                  receipt.kind,
                                  messages,
                                )}
                              </Badge>
                              <Badge variant="secondary" size="sm">
                                <T>Historical</T>
                              </Badge>
                            </div>
                            <span className="font-mono text-2xs text-muted-foreground">
                              {receipt.sourcePath}
                            </span>
                          </div>
                          <p className="text-foreground">{receipt.summary}</p>
                          {receipt.executionEvidence ? (
                            <WorkflowBoardCliHistoricalExecutionEvidence
                              evidence={receipt.executionEvidence}
                            />
                          ) : null}
                        </li>
                      ))}
                    </ul>
                  </section>
                ) : null}

                {preview.missingLogNotes.length > 0 ? (
                  <section className="flex flex-col gap-1.5 rounded-lg border bg-card p-3 text-xs">
                    <h3 className="font-semibold text-foreground">
                      <T>Missing check logs noted</T>
                    </h3>
                    <ul className="flex flex-col gap-1">
                      {preview.missingLogNotes.map((note) => (
                        <li
                          key={`${note.taskId ?? ""}:${note.relativePath}`}
                          className="text-muted-foreground"
                        >
                          <span className="font-mono text-foreground">{note.relativePath}</span>:{" "}
                          {note.note}
                        </li>
                      ))}
                    </ul>
                  </section>
                ) : null}
              </div>
            ) : null}

            <WorkflowBoardLaunchControls
              environmentId={props.environmentId}
              projectId={props.projectId}
              providers={props.providers}
              settings={props.settings}
              existingWorktreePaths={props.existingWorktreePaths}
              modelSelection={effectiveModelSelection}
              onModelSelectionChange={setModelSelection}
              runtimeMode={runtimeMode}
              onRuntimeModeChange={setRuntimeMode}
              interactionMode={interactionMode}
              onInteractionModeChange={setInteractionMode}
              workspaceStrategy={workspaceStrategy}
              onWorkspaceStrategyChange={setWorkspaceStrategy}
              disabled={applying}
            />
          </DialogPanel>

          <DialogFooter>
            <DialogClose render={<Button type="button" variant="outline" disabled={applying} />}>
              <T>Cancel</T>
            </DialogClose>
            <Button type="submit" disabled={applyDisabled}>
              {applying ? <T>Importing…</T> : <T>Apply import</T>}
            </Button>
            {adoptable ? (
              <Button
                type="button"
                disabled={adoptDisabled}
                onClick={() => void importReview("assessed")}
              >
                {applying ? <T>Importing…</T> : <T>Adopt native draft</T>}
              </Button>
            ) : null}
          </DialogFooter>
        </form>
      </DialogPopup>
    </Dialog>
  );
}
