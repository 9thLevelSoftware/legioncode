import { type EnvironmentId, type ProjectId, WS_METHODS } from "@legioncode/contracts";
import * as Effect from "effect/Effect";
import { Atom, type AtomRegistry } from "effect/reactivity";

import type { EnvironmentRegistry } from "../connection/registry.ts";
import { createCommandPermissions } from "./commandPermissions.ts";
import {
  createAtomCommandScheduler,
  createEnvironmentGuardedRpcQueryAtomFamily,
  createEnvironmentRpcCommand,
} from "./runtime.ts";

function projectScopeKey(environmentId: EnvironmentId, projectId: ProjectId): string {
  return JSON.stringify([environmentId, projectId]);
}

export function createWorkbenchEnvironmentAtoms<R, E>(
  runtime: Atom.AtomRuntime<EnvironmentRegistry | R, E>,
) {
  const getContextPackPermissions = createCommandPermissions(
    runtime,
    WS_METHODS.workbenchGetContextPack,
  );
  const getHarnessHealthPermissions = createCommandPermissions(
    runtime,
    WS_METHODS.workbenchGetHarnessHealth,
  );
  const listLessonsPermissions = createCommandPermissions(runtime, WS_METHODS.workbenchListLessons);
  const listArchivesPermissions = createCommandPermissions(
    runtime,
    WS_METHODS.workbenchListArchives,
  );

  const contextPackInvalidationAtom = Atom.family((key: string) =>
    Atom.make(0).pipe(
      Atom.withLabel(`environment-data:workbench:context-pack-invalidation:${key}`),
    ),
  );
  const harnessHealthInvalidationAtom = Atom.family((key: string) =>
    Atom.make(0).pipe(
      Atom.withLabel(`environment-data:workbench:harness-health-invalidation:${key}`),
    ),
  );
  const lessonsInvalidationAtom = Atom.family((key: string) =>
    Atom.make(0).pipe(Atom.withLabel(`environment-data:workbench:lessons-invalidation:${key}`)),
  );
  const archivesInvalidationAtom = Atom.family((key: string) =>
    Atom.make(0).pipe(Atom.withLabel(`environment-data:workbench:archives-invalidation:${key}`)),
  );

  const bumpAtom = (
    registry: AtomRegistry.AtomRegistry,
    atomFamily: (key: string) => Atom.Writable<number, number>,
    environmentId: EnvironmentId,
    projectId: ProjectId,
  ) => {
    const key = projectScopeKey(environmentId, projectId);
    registry.set(atomFamily(key), registry.get(atomFamily(key)) + 1);
  };

  const getContextPack = createEnvironmentGuardedRpcQueryAtomFamily(runtime, {
    label: "environment-data:workbench:context-pack",
    tag: WS_METHODS.workbenchGetContextPack,
    staleTimeMs: 15_000,
    refreshTrigger: ({ environmentId, input }) =>
      Atom.make(
        (get) =>
          `${get(contextPackInvalidationAtom(projectScopeKey(environmentId, input.projectId)))}:${get(getContextPackPermissions.permissionAtom(environmentId))}`,
      ),
  });

  const getHarnessHealth = createEnvironmentGuardedRpcQueryAtomFamily(runtime, {
    label: "environment-data:workbench:harness-health",
    tag: WS_METHODS.workbenchGetHarnessHealth,
    staleTimeMs: 15_000,
    refreshTrigger: ({ environmentId, input }) =>
      Atom.make(
        (get) =>
          `${get(harnessHealthInvalidationAtom(projectScopeKey(environmentId, input.projectId)))}:${get(getHarnessHealthPermissions.permissionAtom(environmentId))}`,
      ),
  });

  const listLessons = createEnvironmentGuardedRpcQueryAtomFamily(runtime, {
    label: "environment-data:workbench:lessons",
    tag: WS_METHODS.workbenchListLessons,
    staleTimeMs: 15_000,
    refreshTrigger: ({ environmentId, input }) =>
      Atom.make(
        (get) =>
          `${get(lessonsInvalidationAtom(projectScopeKey(environmentId, input.projectId)))}:${get(listLessonsPermissions.permissionAtom(environmentId))}`,
      ),
  });

  const listArchives = createEnvironmentGuardedRpcQueryAtomFamily(runtime, {
    label: "environment-data:workbench:archives",
    tag: WS_METHODS.workbenchListArchives,
    staleTimeMs: 30_000,
    refreshTrigger: ({ environmentId, input }) =>
      Atom.make(
        (get) =>
          `${get(archivesInvalidationAtom(projectScopeKey(environmentId, input.projectId)))}:${get(listArchivesPermissions.permissionAtom(environmentId))}`,
      ),
  });

  const scheduler = createAtomCommandScheduler();
  const projectKey = ({
    environmentId,
    input,
  }: {
    readonly environmentId: EnvironmentId;
    readonly input: { readonly projectId: ProjectId };
  }) => projectScopeKey(environmentId, input.projectId);

  return {
    getContextPack,
    getHarnessHealth,
    listLessons,
    listArchives,
    readPermissionAtom: getHarnessHealthPermissions.permissionAtom,
    invalidateProject: (
      registry: AtomRegistry.AtomRegistry,
      environmentId: EnvironmentId,
      projectId: ProjectId,
    ) => {
      bumpAtom(registry, contextPackInvalidationAtom, environmentId, projectId);
      bumpAtom(registry, harnessHealthInvalidationAtom, environmentId, projectId);
      bumpAtom(registry, lessonsInvalidationAtom, environmentId, projectId);
      bumpAtom(registry, archivesInvalidationAtom, environmentId, projectId);
    },
    refreshContextPack: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workbench:refresh-context-pack",
      tag: WS_METHODS.workbenchRefreshContextPack,
      scheduler,
      concurrency: { mode: "latest", key: projectKey },
      onSuccess: ({ environmentId, input }, registry) =>
        Effect.sync(() => {
          bumpAtom(registry, contextPackInvalidationAtom, environmentId, input.projectId);
        }),
    }),
    setAutonomyMode: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workbench:set-autonomy-mode",
      tag: WS_METHODS.workbenchSetAutonomyMode,
      scheduler,
      concurrency: { mode: "serial", key: projectKey },
      onSuccess: ({ environmentId, input }, registry) =>
        Effect.sync(() => {
          bumpAtom(registry, harnessHealthInvalidationAtom, environmentId, input.projectId);
          bumpAtom(registry, contextPackInvalidationAtom, environmentId, input.projectId);
        }),
    }),
    updateHarnessPolicy: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workbench:update-harness-policy",
      tag: WS_METHODS.workbenchUpdateHarnessPolicy,
      scheduler,
      concurrency: { mode: "serial", key: projectKey },
      onSuccess: ({ environmentId, input }, registry) =>
        Effect.sync(() => {
          bumpAtom(registry, harnessHealthInvalidationAtom, environmentId, input.projectId);
        }),
    }),
    qualifyRuntime: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workbench:qualify-runtime",
      tag: WS_METHODS.workbenchQualifyRuntime,
      scheduler,
      concurrency: {
        mode: "singleFlight",
        key: ({ environmentId, input }) =>
          JSON.stringify([environmentId, input.projectId, input.providerInstanceId]),
      },
      onSuccess: ({ environmentId, input }, registry) =>
        Effect.sync(() => {
          bumpAtom(registry, harnessHealthInvalidationAtom, environmentId, input.projectId);
        }),
    }),
    proposeLesson: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workbench:propose-lesson",
      tag: WS_METHODS.workbenchProposeLesson,
      scheduler,
      concurrency: { mode: "serial", key: projectKey },
      onSuccess: ({ environmentId, input }, registry) =>
        Effect.sync(() => {
          bumpAtom(registry, lessonsInvalidationAtom, environmentId, input.projectId);
        }),
    }),
    resolveLesson: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workbench:resolve-lesson",
      tag: WS_METHODS.workbenchResolveLesson,
      scheduler,
      concurrency: {
        mode: "serial",
        key: ({ environmentId, input }) =>
          JSON.stringify([environmentId, input.projectId, input.lessonId]),
      },
      onSuccess: ({ environmentId, input }, registry) =>
        Effect.sync(() => {
          bumpAtom(registry, lessonsInvalidationAtom, environmentId, input.projectId);
          bumpAtom(registry, harnessHealthInvalidationAtom, environmentId, input.projectId);
          bumpAtom(registry, contextPackInvalidationAtom, environmentId, input.projectId);
        }),
    }),
    archiveRun: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workbench:archive-run",
      tag: WS_METHODS.workbenchArchiveRun,
      scheduler,
      concurrency: { mode: "serial", key: projectKey },
      onSuccess: ({ environmentId, input }, registry) =>
        Effect.sync(() => {
          bumpAtom(registry, archivesInvalidationAtom, environmentId, input.projectId);
        }),
    }),
    importHermesYaml: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workbench:import-hermes-yaml",
      tag: WS_METHODS.workbenchImportHermesYaml,
      scheduler,
      concurrency: { mode: "serial", key: projectKey },
    }),
  };
}
