import { useAtomValue } from "@effect/atom-react";
import { groupLessonProposals, type WorkbenchLayer } from "@legioncode/client-runtime/workbench";
import {
  type EnvironmentId,
  type ProjectId,
  type ServerProvider,
  type WorkflowCardId,
} from "@legioncode/contracts";
import { T, useGT } from "gt-react";
import { LayersIcon } from "lucide-react";
import { lazy, Suspense, useState, type ReactNode } from "react";

import { cn } from "../../lib/utils";
import { useEnvironmentQuery } from "../../state/query";
import { workbench } from "../../state/workbench";
import { Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from "../ui/empty";
import { SidebarInset } from "../ui/sidebar";
import { ArtifactArchivePanel } from "./ArtifactArchivePanel";
import { CodifyPanel } from "./CodifyPanel";
import { ContextPanel } from "./ContextPanel";
import { HarnessPanel } from "./HarnessPanel";
import type { LoopDagPanelProps } from "./LoopDagPanel";
import { WorkbenchLayerNav } from "./WorkbenchLayerNav";

const LoopDagPanel = lazy(() => import("./LoopDagPanel"));

function ProjectRequiredNotice() {
  return (
    <div className="flex min-h-0 flex-1 items-center justify-center p-6">
      <Empty>
        <EmptyHeader>
          <EmptyMedia variant="icon">
            <LayersIcon />
          </EmptyMedia>
          <EmptyTitle>
            <T>Select a project workspace</T>
          </EmptyTitle>
          <EmptyDescription>
            <T>
              Choose a connected project to inspect its Context Pack, Harness Policy, Codify
              proposals, and Archive Vault.
            </T>
          </EmptyDescription>
        </EmptyHeader>
      </Empty>
    </div>
  );
}

export interface WorkbenchPageProps {
  readonly header?: ReactNode | undefined;
  readonly activeLayer?: WorkbenchLayer | undefined;
  readonly initialLayer?: WorkbenchLayer | undefined;
  readonly onSelectLayer?: ((layer: WorkbenchLayer) => void) | undefined;
  readonly showLayerNav?: boolean | undefined;
  readonly layerNavTrailingSlot?: ReactNode | undefined;
  readonly environmentId: EnvironmentId | null;
  readonly projectId: ProjectId | null;
  readonly cardId?: WorkflowCardId | null | undefined;
  readonly runId?: string | null | undefined;
  readonly workbenchSupported: boolean;
  readonly providers?: ReadonlyArray<ServerProvider> | undefined;
  readonly overviewContent?: ReactNode | undefined;
  readonly loopsProps?: LoopDagPanelProps | undefined;
  readonly sidePane?: ReactNode | undefined;
  readonly sidePaneOpen?: boolean | undefined;
  readonly sidePaneAriaLabel?: string | undefined;
  readonly dialogs?: ReactNode | undefined;
}

export function WorkbenchPage(props: WorkbenchPageProps) {
  const gt = useGT();
  const [uncontrolledLayer, setUncontrolledLayer] = useState<WorkbenchLayer>(
    props.initialLayer ?? "overview",
  );

  const activeLayer = props.activeLayer ?? uncontrolledLayer;
  const handleSelectLayer = (next: WorkbenchLayer) => {
    if (props.onSelectLayer !== undefined) {
      props.onSelectLayer(next);
    } else {
      setUncontrolledLayer(next);
    }
  };

  const permEnv = props.workbenchSupported && props.projectId !== null ? props.environmentId : null;
  const canRead = useAtomValue(workbench.readPermissionAtom(permEnv));

  const shouldQueryHealth =
    props.workbenchSupported && canRead && props.environmentId !== null && props.projectId !== null;
  const harnessHealthQuery = useEnvironmentQuery(
    shouldQueryHealth
      ? workbench.getHarnessHealth({
          environmentId: props.environmentId!,
          input: {
            projectId: props.projectId!,
            ...(props.cardId ? { cardId: props.cardId } : {}),
          },
        })
      : null,
  );
  const harnessHealth =
    shouldQueryHealth &&
    harnessHealthQuery.data !== null &&
    Array.isArray(harnessHealthQuery.data.activeHumanGates)
      ? harnessHealthQuery.data
      : null;

  const shouldQueryLessons = shouldQueryHealth && activeLayer === "codify";
  const lessonsQuery = useEnvironmentQuery(
    shouldQueryLessons
      ? workbench.listLessons({
          environmentId: props.environmentId!,
          input: { projectId: props.projectId! },
        })
      : null,
  );

  const pendingLessonCount =
    shouldQueryLessons && lessonsQuery.data !== null && Array.isArray(lessonsQuery.data.lessons)
      ? groupLessonProposals(lessonsQuery.data.lessons).pending.length
      : undefined;

  const paneOpen = Boolean(props.sidePaneOpen && props.sidePane);

  const defaultLoopsProps: LoopDagPanelProps = props.loopsProps ?? {
    environmentId: props.environmentId,
    fileEnvironmentId: props.environmentId,
    projectId: props.projectId,
    workbenchSupported: props.workbenchSupported,
    editing: false,
    file: null,
    away: null,
    turnedOff: false,
    fileActions: null,
    selectedRunId: props.runId ?? null,
    paneOpen: false,
    shownTab: null,
    onOpenDefinitions: () => {},
    onSelectRun: () => {},
    onOpenThread: () => {},
    onOpenReference: () => {},
  };

  return (
    <SidebarInset className="h-dvh min-h-0 overflow-hidden overscroll-y-none">
      <div className="flex min-h-0 min-w-0 flex-1">
        <div
          className={cn(
            "min-h-0 min-w-0 flex-1 flex-col bg-background",
            paneOpen ? "hidden md:flex" : "flex",
          )}
        >
          {props.header}

          {props.showLayerNav !== false ? (
            <WorkbenchLayerNav
              activeLayer={activeLayer}
              onSelectLayer={handleSelectLayer}
              environmentId={props.environmentId}
              projectId={props.projectId}
              workbenchSupported={props.workbenchSupported}
              harnessHealth={harnessHealth}
              pendingLessonCount={pendingLessonCount}
              onModeUpdated={() => {
                harnessHealthQuery.refresh();
              }}
              trailingSlot={props.layerNavTrailingSlot}
            />
          ) : null}

          {activeLayer === "overview" ? (
            (props.overviewContent ?? <ProjectRequiredNotice />)
          ) : activeLayer === "loops" ? (
            <Suspense
              fallback={
                <p className="p-6 text-sm text-muted-foreground" role="status">
                  <T>Loading loop workbench…</T>
                </p>
              }
            >
              <LoopDagPanel {...defaultLoopsProps} />
            </Suspense>
          ) : props.environmentId === null || props.projectId === null ? (
            <ProjectRequiredNotice />
          ) : activeLayer === "harness" ? (
            <div className="scrollbar-gutter-both flex min-h-0 flex-1 flex-col overflow-y-auto p-4">
              <div className="mx-auto flex w-full max-w-5xl flex-col gap-5">
                <ContextPanel
                  environmentId={props.environmentId}
                  projectId={props.projectId}
                  cardId={props.cardId}
                  runId={props.runId}
                  workbenchSupported={props.workbenchSupported}
                />
                <HarnessPanel
                  environmentId={props.environmentId}
                  projectId={props.projectId}
                  cardId={props.cardId}
                  providers={props.providers ?? []}
                  workbenchSupported={props.workbenchSupported}
                />
              </div>
            </div>
          ) : (
            <div className="scrollbar-gutter-both flex min-h-0 flex-1 flex-col overflow-y-auto p-4">
              <div className="mx-auto flex w-full max-w-5xl flex-col gap-5">
                <CodifyPanel
                  environmentId={props.environmentId}
                  projectId={props.projectId}
                  workbenchSupported={props.workbenchSupported}
                />
                <ArtifactArchivePanel
                  environmentId={props.environmentId}
                  projectId={props.projectId}
                  cardId={props.cardId}
                  runId={props.runId}
                  workbenchSupported={props.workbenchSupported}
                />
              </div>
            </div>
          )}
        </div>

        {paneOpen ? (
          <aside
            aria-label={props.sidePaneAriaLabel ?? gt("Beside the run")}
            className="min-h-0 w-full shrink-0 bg-background md:w-1/2 md:max-w-2xl md:border-s"
          >
            {props.sidePane}
          </aside>
        ) : null}
      </div>

      {props.dialogs}
    </SidebarInset>
  );
}
