import { isHarnessWorkbenchEnabled } from "@legioncode/client-runtime/workbench";
import { EnvironmentId, ProjectId, type WorkflowRunReference } from "@legioncode/contracts";
import { Link, useNavigate, useSearch } from "@tanstack/react-router";
import { T, useGT } from "gt-react";
import { FileCode2Icon, KanbanIcon } from "lucide-react";
import { useState, type MouseEvent } from "react";

import { isElectron } from "~/env";
import { type FileContextMenuAction, useFileContextMenu } from "../../fileContextMenu";
import { readLocalApi } from "../../localApi";
import { useServerConfigs } from "../../state/entities";
import {
  useConnectedEnvironmentIds,
  useEnvironmentProviders,
  useEnvironments,
  usePrimaryEnvironmentId,
} from "../../state/environments";
import { useEnvironmentQuery } from "../../state/query";
import { serverEnvironment } from "../../state/server";
import { useSettingsProjectGroups } from "../settings/useSettingsProjectGroups";
import { Button } from "../ui/button";
import { Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyTitle } from "../ui/empty";
import { Select, SelectItem, SelectPopup, SelectTrigger, SelectValue } from "../ui/select";
import { WorkbenchPage } from "../workbench/WorkbenchPage";
import {
  resolveWorkbenchLayer,
  resolveWorkbenchProjectSelection,
  type WorkbenchLayer,
  type WorkbenchProjectOption,
} from "../workbench/workbench.logic";
import {
  WorkspaceBreadcrumb,
  WorkspaceBreadcrumbItem,
  WorkspaceBreadcrumbSeparator,
  WorkspaceBreadcrumbText,
} from "../WorkspaceBreadcrumb";
import { WorkspacePageHeader } from "../WorkspacePageHeader";
import { useWorkflowEnvironmentIds } from "./useWorkflowEnvironmentIds";
import WorkflowPane from "./WorkflowPane";
import {
  activeWorkflowPaneTab,
  toggleWorkflowPaneTab,
  type WorkflowPaneState,
} from "./workflowPane.logic";

const COPY_PATH = "copy-path";

export interface WorkflowsSearch extends WorkflowPaneState {
  readonly env?: string;
  readonly run?: string;
  /** Show the definition files instead of the runs: all of them, or `file` in the editor. */
  readonly definitions?: boolean;
  readonly file?: string;
  readonly layer?: WorkbenchLayer;
  readonly projectId?: ProjectId;
}

export function WorkflowsPage() {
  const search = useSearch({ from: "/_chat/workflows" });
  const navigate = useNavigate();
  const gt = useGT();
  const primaryEnvironmentId = usePrimaryEnvironmentId();
  const connectedIds = useConnectedEnvironmentIds();
  const { environments } = useEnvironments();
  const workflowIds = useWorkflowEnvironmentIds();
  const serverConfigs = useServerConfigs();
  const providersByEnvironment = useEnvironmentProviders();
  const projectGroups = useSettingsProjectGroups();

  // Only servers with workflows on in Labs can be picked; a connected one with them off says so.
  const connected = environments.filter((environment) =>
    workflowIds.includes(environment.environmentId),
  );
  const asked = search.env === undefined ? null : EnvironmentId.make(search.env);
  const turnedOff =
    asked === null
      ? workflowIds.length === 0 && connectedIds.length > 0
      : connectedIds.includes(asked) && !workflowIds.includes(asked);
  // An environment the address names is kept while it is away: its run and file mean nothing on
  // another server.
  const environmentId =
    asked !== null
      ? (connected.find((environment) => environment.environmentId === asked)?.environmentId ??
        null)
      : (connected.find((environment) => environment.environmentId === primaryEnvironmentId)
          ?.environmentId ??
        connected[0]?.environmentId ??
        null);

  const select = (next: WorkflowsSearch) =>
    void navigate({ to: "/workflows", search: next, replace: true });
  // A level of the page, which the browser's Back should step out of again.
  const go = (next: WorkflowsSearch) => void navigate({ to: "/workflows", search: next });
  // Opening a run or file pins the environment it is on, so the same address never means another.
  const pinned = environmentId ?? search.env;
  const env = pinned === undefined ? {} : { env: pinned };
  const away =
    asked !== null && environmentId === null && !turnedOff
      ? (environments.find((environment) => environment.environmentId === asked)?.label ?? asked)
      : null;
  const run = search.run === undefined ? {} : { run: search.run };
  const activeLayer = resolveWorkbenchLayer(search.layer, "loops");
  const editing =
    activeLayer === "loops" && (search.definitions === true || search.file !== undefined);
  // An open file stays open while its environment is away, so a draft in it is not lost.
  const fileEnvironmentId =
    environmentId ?? (search.file === undefined || turnedOff ? null : asked);
  const [fileActions, setFileActions] = useState<HTMLElement | null>(null);

  const projectOptions: ReadonlyArray<WorkbenchProjectOption> = projectGroups.flatMap((group) =>
    group.memberProjects.map((member) => ({
      environmentId: member.environmentId,
      projectId: member.id,
      name: group.displayName,
      projectKey: group.projectKey,
      isScratch: member.isScratch,
    })),
  );
  const selectedProject = resolveWorkbenchProjectSelection({
    projects: projectOptions,
    environmentId,
    requestedProjectId: search.projectId,
  });
  const envProjects = projectOptions.filter(
    (option) => option.environmentId === environmentId && option.isScratch !== true,
  );
  const projSearch = search.projectId !== undefined ? { projectId: search.projectId } : {};

  const activeConfig = environmentId !== null ? serverConfigs.get(environmentId) : undefined;
  const workbenchSupported =
    environmentId !== null &&
    isHarnessWorkbenchEnabled({
      settings: activeConfig?.settings,
      capabilities: activeConfig?.environment.capabilities,
    });
  const providers = environmentId !== null ? (providersByEnvironment.get(environmentId) ?? []) : [];

  const definitions = useEnvironmentQuery(
    fileEnvironmentId === null || search.file === undefined
      ? null
      : serverEnvironment.workflowDefinition({ environmentId: fileEnvironmentId, input: {} }),
  );
  const fileMenu = useFileContextMenu(fileEnvironmentId);
  /** What a right click on the open file's name offers: its path, and the editors on that machine. */
  const showFileMenu = (event: MouseEvent) => {
    const api = readLocalApi();
    const directory = definitions.data?.directory;
    if (api === undefined || directory === undefined || search.file === undefined) return;
    event.preventDefault();
    const path = `${directory}/${search.file}`;
    const target = { environmentId: fileEnvironmentId, filePath: path, workspaceRoot: undefined };
    void api.contextMenu
      .show([{ id: COPY_PATH, label: gt("Copy path") }, ...fileMenu.buildItems(target)], {
        x: event.clientX,
        y: event.clientY,
      })
      .then((picked) => {
        if (picked === null) return;
        if (picked === COPY_PATH) return void navigator.clipboard.writeText(path);
        return fileMenu.activate(picked as FileContextMenuAction, target);
      });
  };
  // The run stays in the address, so the breadcrumb back to the runs reopens it.
  const openDefinitions = (file: string | null) =>
    go({
      ...env,
      ...run,
      ...projSearch,
      definitions: true,
      ...(file === null ? {} : { file }),
    });
  // What is open beside the run, which belongs to the run: picking another one closes it.
  const pane: WorkflowPaneState =
    activeLayer !== "loops" || environmentId === null || editing || search.pane === undefined
      ? {}
      : search.tab === undefined
        ? { pane: search.pane }
        : { pane: search.pane, tab: search.tab };
  const paneOpen = pane.pane !== undefined;
  const shownTab = activeWorkflowPaneTab(pane);
  // Opening something pins the run it is from, so the address keeps naming the run it belongs to.
  const togglePane = (runId: string, tab: Parameters<typeof toggleWorkflowPaneTab>[1]) =>
    select({ ...env, ...projSearch, run: runId, ...toggleWorkflowPaneTab(pane, tab) });

  const showLayerNav = environmentId !== null && away === null && !turnedOff && !editing;

  const headerNode = (
    <WorkspacePageHeader
      electron={isElectron}
      reserveNativeControls={!paneOpen}
      className="border-b"
    >
      <WorkspaceBreadcrumb ariaLabel={gt("Workflows breadcrumb")} className="flex-1">
        <WorkspaceBreadcrumbItem current={!editing}>
          {editing ? (
            <button
              type="button"
              onClick={() => go({ ...env, ...run, ...projSearch })}
              className="inline-flex min-w-0 max-w-full cursor-pointer items-center rounded-sm text-muted-foreground transition-colors hover:text-foreground focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring"
            >
              <WorkspaceBreadcrumbText>
                <T>Workflows</T>
              </WorkspaceBreadcrumbText>
            </button>
          ) : (
            <h1 className="truncate">
              <T>Workflows</T>
            </h1>
          )}
        </WorkspaceBreadcrumbItem>
        {editing ? (
          <>
            <WorkspaceBreadcrumbSeparator>
              <WorkspaceBreadcrumbText>/</WorkspaceBreadcrumbText>
            </WorkspaceBreadcrumbSeparator>
            <WorkspaceBreadcrumbItem current={search.file === undefined}>
              {search.file === undefined ? (
                <h1 className="truncate">
                  <T context="workflow definition files">Definitions</T>
                </h1>
              ) : (
                <button
                  type="button"
                  onClick={() => openDefinitions(null)}
                  className="inline-flex min-w-0 max-w-full cursor-pointer items-center rounded-sm text-muted-foreground transition-colors hover:text-foreground focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring"
                >
                  <WorkspaceBreadcrumbText>
                    <T context="workflow definition files">Definitions</T>
                  </WorkspaceBreadcrumbText>
                </button>
              )}
            </WorkspaceBreadcrumbItem>
          </>
        ) : null}
        {editing && search.file !== undefined ? (
          <>
            <WorkspaceBreadcrumbSeparator>
              <WorkspaceBreadcrumbText>/</WorkspaceBreadcrumbText>
            </WorkspaceBreadcrumbSeparator>
            <WorkspaceBreadcrumbItem current className="min-w-10 flex-1">
              <h1 className="min-w-0" onContextMenu={showFileMenu}>
                <WorkspaceBreadcrumbText className="font-mono">
                  {search.file}
                </WorkspaceBreadcrumbText>
              </h1>
            </WorkspaceBreadcrumbItem>
          </>
        ) : null}
      </WorkspaceBreadcrumb>
      {(connected.length > 1 && environmentId !== null) ||
      ((away !== null || turnedOff) && connected.length > 0) ? (
        <Select
          value={environmentId ?? asked}
          onValueChange={(value) => {
            if (value !== null) {
              select({
                env: value,
                ...(activeLayer === "loops" ? {} : { layer: activeLayer }),
              });
            }
          }}
        >
          <SelectTrigger
            size="sm"
            aria-label={gt("Environment", { $context: "a LegionCode server to pick" })}
          >
            <SelectValue>
              {away ??
                (turnedOff
                  ? environments.find((environment) => environment.environmentId === asked)?.label
                  : undefined) ??
                connected.find((environment) => environment.environmentId === environmentId)
                  ?.label ??
                environmentId}
            </SelectValue>
          </SelectTrigger>
          <SelectPopup>
            {connected.map((environment) => (
              <SelectItem key={environment.environmentId} value={environment.environmentId}>
                {environment.label}
              </SelectItem>
            ))}
          </SelectPopup>
        </Select>
      ) : null}
      {editing && search.file !== undefined ? (
        <div ref={setFileActions} className="flex shrink-0 items-center gap-2" />
      ) : null}
      {environmentId === null || editing || activeLayer !== "loops" ? null : (
        <Button size="sm" variant="outline" onClick={() => openDefinitions(null)}>
          <FileCode2Icon />
          <T context="workflow definition files">Definitions</T>
        </Button>
      )}
    </WorkspacePageHeader>
  );

  const projectSelectorSlot =
    envProjects.length > 1 && selectedProject !== null ? (
      <Select
        value={selectedProject.projectId}
        onValueChange={(value) => {
          if (value !== null) {
            select({
              ...env,
              ...run,
              projectId: ProjectId.make(value),
              ...(activeLayer === "loops" ? {} : { layer: activeLayer }),
            });
          }
        }}
      >
        <SelectTrigger size="sm" aria-label={gt("Project")}>
          <SelectValue>{selectedProject.name}</SelectValue>
        </SelectTrigger>
        <SelectPopup>
          {envProjects.map((project) => (
            <SelectItem key={project.projectId} value={project.projectId}>
              {project.name}
            </SelectItem>
          ))}
        </SelectPopup>
      </Select>
    ) : null;

  const workflowsOverviewContent =
    selectedProject?.projectKey !== undefined ? (
      <div className="flex min-h-0 flex-1 items-center justify-center p-6">
        <Empty>
          <EmptyHeader>
            <EmptyMedia variant="icon">
              <KanbanIcon />
            </EmptyMedia>
            <EmptyTitle>{selectedProject.name}</EmptyTitle>
            <EmptyDescription>
              <T>
                Author compact Control Contracts, review worktree diffs, and approve stage gates on
                this project&apos;s workflow board.
              </T>
            </EmptyDescription>
          </EmptyHeader>
          <Button
            size="sm"
            render={
              <Link
                to="/projects/$projectKey/board"
                params={{ projectKey: selectedProject.projectKey }}
                search={
                  environmentId !== null
                    ? { env: environmentId, projectId: selectedProject.projectId }
                    : {}
                }
              />
            }
          >
            <KanbanIcon />
            <T>Open workflow board</T>
          </Button>
        </Empty>
      </div>
    ) : undefined;

  return (
    <WorkbenchPage
      header={headerNode}
      activeLayer={editing || !showLayerNav ? "loops" : activeLayer}
      onSelectLayer={(nextLayer) =>
        select({
          ...env,
          ...run,
          ...projSearch,
          ...(nextLayer === "loops" ? {} : { layer: nextLayer }),
        })
      }
      showLayerNav={showLayerNav}
      layerNavTrailingSlot={projectSelectorSlot}
      environmentId={environmentId}
      projectId={selectedProject?.projectId ?? null}
      runId={search.run ?? null}
      workbenchSupported={workbenchSupported}
      providers={providers}
      overviewContent={workflowsOverviewContent}
      loopsProps={{
        environmentId,
        fileEnvironmentId,
        projectId: selectedProject?.projectId ?? null,
        workbenchSupported,
        editing,
        file: search.file ?? null,
        away,
        turnedOff,
        turnedOffDescription: (
          <T>
            Turn them on for this server in{" "}
            <Link to="/settings/labs" className="underline underline-offset-2">
              Settings → Labs
            </Link>
            .
          </T>
        ),
        fileActions,
        selectedRunId: search.run ?? null,
        paneOpen,
        shownTab,
        onOpenDefinitions: openDefinitions,
        onSelectRun: (runId) =>
          select({
            ...env,
            ...projSearch,
            ...(runId === null ? {} : { run: runId }),
          }),
        onOpenThread: (runId, thread) =>
          togglePane(runId, {
            thread: thread.threadId,
            ...(thread.environmentId === null ? {} : { env: thread.environmentId }),
          }),
        onOpenReference: (runId, reference: WorkflowRunReference) =>
          togglePane(runId, { kind: reference.kind, key: reference.key }),
      }}
      sidePane={
        environmentId === null || !paneOpen ? null : (
          <WorkflowPane
            environmentId={environmentId}
            runId={search.run ?? null}
            state={pane}
            onChange={(next) => select({ ...env, ...projSearch, ...run, ...next })}
          />
        )
      }
      sidePaneOpen={environmentId !== null && paneOpen}
    />
  );
}
