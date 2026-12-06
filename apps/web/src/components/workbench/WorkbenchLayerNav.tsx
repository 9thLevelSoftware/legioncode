import { useAtomValue } from "@effect/atom-react";
import {
  AUTONOMY_MODES,
  WORKBENCH_LAYERS,
  autonomyModeDescription,
  autonomyModeLabel,
  isAutomateModeQualified,
  workbenchErrorMessage,
  workbenchLayerLabel,
  type WorkbenchLayer,
} from "@legioncode/client-runtime/workbench";
import {
  type AutonomyMode,
  type EnvironmentId,
  type HarnessHealthReport,
  type ProjectId,
} from "@legioncode/contracts";
import * as Cause from "effect/Cause";
import { T, useGT, useMessages, Var } from "gt-react";
import {
  BookOpenCheckIcon,
  KanbanIcon,
  ShieldCheckIcon,
  TriangleAlertIcon,
  WorkflowIcon,
} from "lucide-react";
import { useState, type ReactNode } from "react";

import { useAtomCommand } from "../../state/use-atom-command";
import { workbench } from "../../state/workbench";
import { Badge } from "../ui/badge";
import { Button } from "../ui/button";

function layerIcon(layer: WorkbenchLayer): ReactNode {
  switch (layer) {
    case "overview":
      return <KanbanIcon className="size-3.5" />;
    case "loops":
      return <WorkflowIcon className="size-3.5" />;
    case "harness":
      return <ShieldCheckIcon className="size-3.5" />;
    case "codify":
      return <BookOpenCheckIcon className="size-3.5" />;
  }
}

export function WorkbenchLayerNav(props: {
  readonly activeLayer: WorkbenchLayer;
  readonly onSelectLayer: (layer: WorkbenchLayer) => void;
  readonly environmentId: EnvironmentId | null;
  readonly projectId: ProjectId | null;
  readonly workbenchSupported: boolean;
  readonly harnessHealth: HarnessHealthReport | null;
  readonly pendingLessonCount?: number | undefined;
  readonly onModeUpdated?: (() => void) | undefined;
  readonly trailingSlot?: ReactNode | undefined;
}) {
  const gt = useGT();
  const messages = useMessages();
  const [optimisticMode, setOptimisticMode] = useState<{
    readonly projectId: ProjectId;
    readonly mode: AutonomyMode;
  } | null>(null);
  const [savingMode, setSavingMode] = useState<AutonomyMode | null>(null);
  const [modeError, setModeError] = useState<string | null>(null);

  const permEnv = props.workbenchSupported ? props.environmentId : null;
  const canSetAutonomyMode = useAtomValue(workbench.setAutonomyMode.permissionAtom(permEnv));
  const setAutonomyMode = useAtomCommand(workbench.setAutonomyMode, {
    label: "workbench set autonomy mode",
    reportFailure: false,
  });

  const activeAutonomyMode: AutonomyMode =
    optimisticMode !== null &&
    props.projectId !== null &&
    optimisticMode.projectId === props.projectId &&
    (props.harnessHealth === null || props.harnessHealth.autonomyMode === optimisticMode.mode)
      ? optimisticMode.mode
      : (props.harnessHealth?.autonomyMode ?? "delegate");

  const automateUnqualified =
    activeAutonomyMode === "automate" &&
    props.harnessHealth !== null &&
    !isAutomateModeQualified(props.harnessHealth);

  const handleSelectMode = async (nextMode: AutonomyMode) => {
    if (
      props.environmentId === null ||
      props.projectId === null ||
      !canSetAutonomyMode ||
      savingMode !== null
    ) {
      return;
    }
    setModeError(null);
    setSavingMode(nextMode);
    setOptimisticMode({ projectId: props.projectId, mode: nextMode });

    const result = await setAutonomyMode({
      environmentId: props.environmentId,
      input: {
        projectId: props.projectId,
        autonomyMode: nextMode,
      },
    });
    setSavingMode(null);

    if (result._tag === "Failure") {
      setOptimisticMode(null);
      setModeError(
        workbenchErrorMessage(Cause.squash(result.cause), messages) ??
          gt("Could not update autonomy mode."),
      );
      return;
    }
    setOptimisticMode({ projectId: props.projectId, mode: result.value.autonomyMode });
    props.onModeUpdated?.();
  };

  return (
    <div className="flex shrink-0 flex-col gap-2 border-b bg-muted/20 px-4 py-2">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <nav aria-label={gt("Workbench layers")} className="flex flex-wrap items-center gap-1">
          {WORKBENCH_LAYERS.map((layer) => {
            const active = props.activeLayer === layer;
            return (
              <Button
                key={layer}
                type="button"
                size="xs"
                variant={active ? "secondary" : "ghost"}
                aria-pressed={active}
                onClick={() => props.onSelectLayer(layer)}
              >
                {layerIcon(layer)}
                <span>{workbenchLayerLabel(layer, messages)}</span>
                {layer === "codify" && (props.pendingLessonCount ?? 0) > 0 ? (
                  <Badge variant="warning" size="sm">
                    {props.pendingLessonCount}
                  </Badge>
                ) : null}
              </Button>
            );
          })}
        </nav>

        <div className="flex flex-wrap items-center gap-2">
          {props.trailingSlot}
          {props.workbenchSupported && props.projectId !== null ? (
            <div
              role="group"
              aria-label={gt("Autonomy mode")}
              className="flex flex-wrap items-center gap-1 rounded-md border bg-background p-0.5"
            >
              <span className="px-1.5 text-2xs font-medium text-muted-foreground">
                <T>Autonomy</T>
              </span>
              {AUTONOMY_MODES.map((mode) => {
                const selected = activeAutonomyMode === mode;
                return (
                  <Button
                    key={mode}
                    type="button"
                    size="xs"
                    variant={selected ? "secondary" : "ghost"}
                    aria-pressed={selected}
                    disabled={!canSetAutonomyMode || savingMode !== null}
                    onClick={() => void handleSelectMode(mode)}
                  >
                    {autonomyModeLabel(mode, messages)}
                  </Button>
                );
              })}
            </div>
          ) : null}
        </div>
      </div>

      {props.workbenchSupported && props.projectId !== null ? (
        <div className="flex flex-wrap items-center justify-between gap-2 text-2xs text-muted-foreground">
          <span>{autonomyModeDescription(activeAutonomyMode, messages)}</span>
          <div className="flex flex-wrap items-center gap-2">
            {automateUnqualified ? (
              <Badge variant="warning" size="sm">
                <TriangleAlertIcon />
                <T>Runtime qualification required for Automate</T>
              </Badge>
            ) : null}
            {props.harnessHealth !== null && props.harnessHealth.activeHumanGates.length > 0 ? (
              <Badge variant="outline" size="sm">
                <T>
                  <Var>{props.harnessHealth.activeHumanGates.length}</Var> human gate(s) active
                </T>
              </Badge>
            ) : null}
          </div>
        </div>
      ) : null}

      {modeError !== null ? (
        <p role="alert" className="text-xs text-destructive-foreground">
          {modeError}
        </p>
      ) : null}
    </div>
  );
}
