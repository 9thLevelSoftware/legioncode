import { useAtomValue } from "@effect/atom-react";
import {
  humanGateBadgeTone,
  humanGateCategoryLabel,
  shortDigest,
  workbenchErrorMessage,
} from "@legioncode/client-runtime/workbench";
import { extractGoalLoopSummary } from "@legioncode/client-runtime/workflows";
import {
  type EnvironmentId,
  type HermesYamlImportResult,
  type ProjectId,
  type WorkflowRunReference,
} from "@legioncode/contracts";
import * as Cause from "effect/Cause";
import { T, useGT, useMessages, Var } from "gt-react";
import {
  AlertTriangleIcon,
  CheckCircle2Icon,
  FileCode2Icon,
  FileUpIcon,
  GitCommitHorizontalIcon,
  RepeatIcon,
} from "lucide-react";
import { lazy, Suspense, useState, type ReactNode } from "react";

import { useEnvironmentQuery } from "../../state/query";
import { serverEnvironment } from "../../state/server";
import { useAtomCommand } from "../../state/use-atom-command";
import { workbench } from "../../state/workbench";
import { Alert, AlertDescription, AlertTitle } from "../ui/alert";
import { Badge } from "../ui/badge";
import { Button } from "../ui/button";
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
import { Textarea } from "../ui/textarea";
import type { WorkflowPaneTab } from "../workflows/workflowPane.logic";
import { WorkflowRunsView, WorkflowsEmpty } from "../workflows/WorkflowRunsView";
import {
  DEFAULT_HERMES_YAML_FILENAME,
  SAMPLE_HERMES_YAML_SOURCE,
  normalizeHermesYamlFileName,
} from "./workbench.logic";

const WorkflowDefinitionEditor = lazy(() => import("../workflows/WorkflowDefinitionEditor"));

export interface LoopDagPanelProps {
  readonly environmentId: EnvironmentId | null;
  readonly fileEnvironmentId: EnvironmentId | null;
  readonly projectId: ProjectId | null;
  readonly workbenchSupported: boolean;
  readonly editing: boolean;
  readonly file: string | null;
  readonly away: string | null;
  readonly turnedOff: boolean;
  readonly turnedOffDescription?: ReactNode | undefined;
  readonly fileActions: HTMLElement | null;
  readonly selectedRunId: string | null;
  readonly paneOpen: boolean;
  readonly shownTab: WorkflowPaneTab | null;
  readonly onOpenDefinitions: (file: string | null) => void;
  readonly onSelectRun: (runId: string | null) => void;
  readonly onOpenThread: (
    runId: string,
    thread: { readonly threadId: string; readonly environmentId: string | null },
  ) => void;
  readonly onOpenReference: (runId: string, reference: WorkflowRunReference) => void;
}

function LoopDagPanel(props: LoopDagPanelProps) {
  const gt = useGT();
  const messages = useMessages();

  const [importOpen, setImportOpen] = useState(false);
  const [yamlFileName, setYamlFileName] = useState(DEFAULT_HERMES_YAML_FILENAME);
  const [yamlSource, setYamlSource] = useState(SAMPLE_HERMES_YAML_SOURCE);
  const [previewResult, setPreviewResult] = useState<HermesYamlImportResult | null>(null);
  const [savedNotice, setSavedNotice] = useState<string | null>(null);
  const [importError, setImportError] = useState<string | null>(null);
  const [busyMode, setBusyMode] = useState<"preview" | "save" | null>(null);

  const permEnv = props.workbenchSupported ? props.environmentId : null;
  const canImportYaml = useAtomValue(workbench.importHermesYaml.permissionAtom(permEnv));
  const importHermesYaml = useAtomCommand(workbench.importHermesYaml, {
    label: "workbench import hermes yaml",
    reportFailure: false,
  });

  const selectedRunDetail = useEnvironmentQuery(
    props.environmentId !== null && props.selectedRunId !== null && !props.editing
      ? serverEnvironment.workflowRun({
          environmentId: props.environmentId,
          input: { runId: props.selectedRunId },
        })
      : null,
  );

  const goalSummary =
    selectedRunDetail.data?.run != null
      ? extractGoalLoopSummary({
          run: selectedRunDetail.data.run,
          steps: selectedRunDetail.data.steps,
          references: selectedRunDetail.data.references,
        })
      : null;

  const runHermesImport = async (dryRun: boolean) => {
    if (
      props.environmentId === null ||
      props.projectId === null ||
      !canImportYaml ||
      busyMode !== null
    ) {
      return;
    }
    const parsedName = normalizeHermesYamlFileName(yamlFileName);
    if (!parsedName.ok) {
      setImportError(gt("Enter a valid relative YAML file name (for example goal-loop.yaml)."));
      return;
    }
    const trimmedSource = yamlSource.trim();
    if (trimmedSource.length === 0) {
      setImportError(gt("Paste a Hermes YAML workflow definition before importing."));
      return;
    }

    setImportError(null);
    setBusyMode(dryRun ? "preview" : "save");
    const result = await importHermesYaml({
      environmentId: props.environmentId,
      input: {
        projectId: props.projectId,
        fileName: parsedName.fileName,
        yamlSource: trimmedSource,
        dryRun,
      },
    });
    setBusyMode(null);

    if (result._tag === "Failure") {
      setImportError(
        workbenchErrorMessage(Cause.squash(result.cause), messages) ??
          gt("Could not compile Hermes YAML definition."),
      );
      return;
    }

    setPreviewResult(result.value);
    if (!dryRun && result.value.saved) {
      setSavedNotice(
        gt("Imported {workflow}@{version} to {file}.", {
          workflow: result.value.workflowName,
          version: result.value.version,
          file: result.value.fileName,
        }),
      );
      setImportOpen(false);
    }
  };

  if (props.editing && props.fileEnvironmentId !== null) {
    return (
      <Suspense
        fallback={
          <p className="p-6 text-sm text-muted-foreground" role="status">
            <T>Loading the editor…</T>
          </p>
        }
      >
        <WorkflowDefinitionEditor
          key={props.fileEnvironmentId}
          environmentId={props.fileEnvironmentId}
          file={props.file}
          away={props.away}
          onOpen={props.onOpenDefinitions}
          actions={props.fileActions}
        />
      </Suspense>
    );
  }

  if (props.away !== null) {
    return (
      <WorkflowsEmpty
        title={gt("{name} is not connected", { name: props.away })}
        description={gt(
          "Its workflows show again when it reconnects. Pick another environment to see its runs.",
        )}
      />
    );
  }

  if (props.turnedOff) {
    return (
      <WorkflowsEmpty
        title={gt("Workflows are off")}
        description={
          props.turnedOffDescription ??
          gt("Enable Workflows in Settings -> Labs to inspect and run loops.")
        }
      />
    );
  }

  if (props.environmentId === null) {
    return (
      <WorkflowsEmpty
        title={gt("No environment connected")}
        description={gt("Connect an environment to see its workflow runs.")}
      />
    );
  }

  return (
    <div className="flex min-h-0 min-w-0 flex-1 flex-col">
      {props.workbenchSupported && props.projectId !== null ? (
        <div className="flex shrink-0 flex-wrap items-center justify-between gap-2 border-b bg-card/50 px-4 py-2">
          <div className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
            <RepeatIcon className="size-3.5" />
            <span>
              <T>Layer 4: Stateful Planner -&gt; Generator -&gt; Evaluator DAG & bounded repair</T>
            </span>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <Button
              type="button"
              size="xs"
              variant="outline"
              onClick={() => props.onOpenDefinitions(null)}
            >
              <FileCode2Icon />
              <T context="workflow definition files">Definitions</T>
            </Button>
            <Button
              type="button"
              size="xs"
              variant="outline"
              disabled={!canImportYaml}
              onClick={() => {
                setImportError(null);
                setImportOpen(true);
              }}
            >
              <FileUpIcon />
              <T>Import Hermes YAML</T>
            </Button>
          </div>
        </div>
      ) : null}

      {savedNotice !== null ? (
        <div className="shrink-0 border-b px-4 py-2">
          <Alert variant="success" role="status">
            <CheckCircle2Icon />
            <AlertDescription>{savedNotice}</AlertDescription>
          </Alert>
        </div>
      ) : null}

      {goalSummary !== null ? (
        <section
          aria-label={gt("Goal loop & checkpoint replay")}
          className="flex shrink-0 flex-col gap-2 border-b bg-muted/20 px-4 py-2.5 text-xs"
        >
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex flex-wrap items-center gap-2">
              <Badge
                variant={
                  goalSummary.repairLimitReached
                    ? "error"
                    : goalSummary.status === "COMPLETED"
                      ? "success"
                      : "info"
                }
                size="sm"
              >
                {goalSummary.status}
              </Badge>
              <span className="font-medium text-foreground">
                <T>
                  Repair budget: <Var>{goalSummary.repairsUsed}</Var> /{" "}
                  <Var>{goalSummary.maxRepairs}</Var>
                </T>
              </span>
              {goalSummary.turnsUsed > 0 ? (
                <span className="text-muted-foreground">
                  <T>
                    · <Var>{goalSummary.turnsUsed}</Var> turn(s)
                  </T>
                </span>
              ) : null}
              {goalSummary.triggeredHumanGates.map((gate) => (
                <Badge key={gate} variant={humanGateBadgeTone(gate)} size="sm">
                  {humanGateCategoryLabel(gate, messages)}
                </Badge>
              ))}
            </div>
            {goalSummary.repairLimitReached ? (
              <span className="text-destructive-foreground">
                <T>Sticky repair limit reached - operator intervention required</T>
              </span>
            ) : null}
          </div>

          {goalSummary.cursors.length > 0 || goalSummary.checkpointRefs.length > 0 ? (
            <div className="flex flex-wrap items-center gap-1.5">
              <GitCommitHorizontalIcon className="size-3.5 text-muted-foreground" />
              <span className="text-muted-foreground">
                <T>Checkpoint replay:</T>
              </span>
              {goalSummary.cursors.length > 0
                ? goalSummary.cursors.map((cursor) => (
                    <Badge key={cursor.entryKey} variant="outline" size="sm">
                      <span className="font-mono">
                        #{cursor.journalSeq} {cursor.phase} r{cursor.repairIndex}
                        {cursor.checkpointRef !== null
                          ? ` (${shortDigest(cursor.checkpointRef, 18)})`
                          : ""}
                      </span>
                    </Badge>
                  ))
                : goalSummary.checkpointRefs.map((ref) => (
                    <Badge key={ref} variant="outline" size="sm">
                      <span className="font-mono">{ref}</span>
                    </Badge>
                  ))}
            </div>
          ) : null}
        </section>
      ) : null}

      <WorkflowRunsView
        key={props.environmentId}
        onOpenDefinitions={() => props.onOpenDefinitions(null)}
        environmentId={props.environmentId}
        selectedRunId={props.selectedRunId}
        paneOpen={props.paneOpen}
        shownTab={props.shownTab}
        onSelect={props.onSelectRun}
        onOpenThread={props.onOpenThread}
        onOpenReference={props.onOpenReference}
      />

      {importOpen && props.projectId !== null ? (
        <Dialog open={importOpen} onOpenChange={setImportOpen}>
          <DialogPopup>
            <DialogHeader>
              <DialogTitle>
                <T>Import Hermes YAML workflow</T>
              </DialogTitle>
              <DialogDescription>
                <T>
                  Validate and import a hermes-workflows YAML definition (including goal_mode,
                  result_contract, parallel/join, and triggers) into this workspace.
                </T>
              </DialogDescription>
            </DialogHeader>

            <DialogPanel>
              <div className="flex flex-col gap-3">
                <div className="flex flex-col gap-1.5">
                  <label
                    htmlFor="hermes-yaml-filename"
                    className="text-xs font-medium text-foreground"
                  >
                    <T>Workflow file name</T>
                  </label>
                  <Input
                    id="hermes-yaml-filename"
                    value={yamlFileName}
                    disabled={busyMode !== null}
                    onChange={(event) => {
                      setPreviewResult(null);
                      setYamlFileName(event.target.value);
                    }}
                  />
                </div>

                <div className="flex flex-col gap-1.5">
                  <label
                    htmlFor="hermes-yaml-source"
                    className="text-xs font-medium text-foreground"
                  >
                    <T>YAML definition</T>
                  </label>
                  <Textarea
                    id="hermes-yaml-source"
                    rows={8}
                    value={yamlSource}
                    disabled={busyMode !== null}
                    onChange={(event) => {
                      setPreviewResult(null);
                      setYamlSource(event.target.value);
                    }}
                  />
                </div>

                {importError !== null ? (
                  <Alert variant="error" role="alert">
                    <AlertTriangleIcon />
                    <AlertDescription>{importError}</AlertDescription>
                  </Alert>
                ) : null}

                {previewResult !== null ? (
                  <div className="flex flex-col gap-2 rounded-md border bg-muted/30 p-3 text-xs">
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <span className="font-mono font-semibold text-foreground">
                        {previewResult.workflowName}@{previewResult.version}
                      </span>
                      <Badge variant="info" size="sm">
                        <T>
                          <Var>{previewResult.nodes.length}</Var> node(s)
                        </T>
                      </Badge>
                    </div>
                    {previewResult.triggers.length > 0 ? (
                      <p className="text-muted-foreground">
                        <T>
                          Triggers: <Var>{previewResult.triggers.join(", ")}</Var>
                        </T>
                      </p>
                    ) : null}
                    <div className="flex flex-wrap items-center gap-1.5">
                      {previewResult.nodes.map((node) => (
                        <Badge key={node.nodeId} variant="outline" size="sm">
                          <span className="font-mono">
                            {node.nodeId}:{node.kind}
                            {node.goalMode ? " [goal]" : ""}
                          </span>
                        </Badge>
                      ))}
                    </div>
                    {previewResult.warnings.length > 0 ? (
                      <Alert variant="warning">
                        <AlertTitle>
                          <T>Validation warnings</T>
                        </AlertTitle>
                        <AlertDescription>
                          <ul className="list-disc ps-4">
                            {previewResult.warnings.map((warning) => (
                              <li key={warning}>{warning}</li>
                            ))}
                          </ul>
                        </AlertDescription>
                      </Alert>
                    ) : null}
                  </div>
                ) : null}
              </div>
            </DialogPanel>

            <DialogFooter>
              <DialogClose render={<Button type="button" variant="ghost" size="sm" />}>
                <T>Cancel</T>
              </DialogClose>
              <Button
                type="button"
                variant="outline"
                size="sm"
                disabled={!canImportYaml || busyMode !== null}
                onClick={() => void runHermesImport(true)}
              >
                {busyMode === "preview" ? <T>Validating…</T> : <T>Preview YAML</T>}
              </Button>
              <Button
                type="button"
                size="sm"
                disabled={!canImportYaml || busyMode !== null}
                onClick={() => void runHermesImport(false)}
              >
                {busyMode === "save" ? <T>Importing…</T> : <T>Import YAML</T>}
              </Button>
            </DialogFooter>
          </DialogPopup>
        </Dialog>
      ) : null}
    </div>
  );
}

export default LoopDagPanel;
