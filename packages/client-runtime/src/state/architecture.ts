import { type EnvironmentId, type ProjectId, WS_METHODS } from "@legioncode/contracts";
import * as Effect from "effect/Effect";
import { Atom } from "effect/reactivity";

import type { EnvironmentRegistry } from "../connection/registry.ts";
import { createCommandPermissions } from "./commandPermissions.ts";
import {
  createAtomCommandScheduler,
  createEnvironmentGuardedRpcQueryAtomFamily,
  createEnvironmentRpcCommand,
} from "./runtime.ts";

export function createArchitectureEnvironmentAtoms<R, E>(
  runtime: Atom.AtomRuntime<EnvironmentRegistry | R, E>,
) {
  const permissions = createCommandPermissions(runtime, WS_METHODS.architectureSnapshot);
  const projectKey = (environmentId: EnvironmentId, projectId: ProjectId, worktreePath?: string) =>
    JSON.stringify([environmentId, projectId, worktreePath]);
  const invalidation = Atom.family((key: string) =>
    Atom.make(0).pipe(Atom.withLabel(`environment-data:architecture:invalidation:${key}`)),
  );
  const scannedRevision = Atom.family((key: string) =>
    Atom.make<string | null>(null).pipe(
      Atom.keepAlive,
      Atom.withLabel(`environment-data:architecture:revision:${key}`),
    ),
  );
  const refreshTrigger = ({
    environmentId,
    input,
  }: {
    readonly environmentId: EnvironmentId;
    readonly input: { readonly projectId: ProjectId };
  }) =>
    Atom.make(
      (get) =>
        `${get(invalidation(projectKey(environmentId, input.projectId)))}:${get(permissions.permissionAtom(environmentId))}`,
    );

  return {
    readPermissionAtom: permissions.permissionAtom,
    snapshot: createEnvironmentGuardedRpcQueryAtomFamily(runtime, {
      label: "environment-data:architecture:snapshot",
      tag: WS_METHODS.architectureSnapshot,
      staleTimeMs: 30_000,
      refreshTrigger,
    }),
    impact: createEnvironmentGuardedRpcQueryAtomFamily(runtime, {
      label: "environment-data:architecture:impact",
      tag: WS_METHODS.architectureImpact,
      staleTimeMs: 30_000,
      refreshTrigger,
    }),
    imports: createEnvironmentGuardedRpcQueryAtomFamily(runtime, {
      label: "environment-data:architecture:imports",
      tag: WS_METHODS.architectureImports,
      staleTimeMs: 30_000,
      refreshTrigger,
    }),
    source: createEnvironmentGuardedRpcQueryAtomFamily(runtime, {
      label: "environment-data:architecture:source",
      tag: WS_METHODS.architectureSource,
      staleTimeMs: 30_000,
      refreshTrigger,
    }),
    refresh: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:architecture:refresh",
      tag: WS_METHODS.architectureRefresh,
      scheduler: createAtomCommandScheduler(),
      concurrency: {
        // A check asked for while one runs must see files written since that one started.
        mode: "latest",
        key: ({ environmentId, input }) =>
          `${projectKey(environmentId, input.projectId, input.worktreePath)}:${input.onlyIfChanged === true}`,
      },
      onSuccess: ({ environmentId, input }, registry, { sourceRevision }) =>
        Effect.sync(() => {
          const revision = scannedRevision(
            projectKey(environmentId, input.projectId, input.worktreePath),
          );
          if (input.onlyIfChanged === true && registry.get(revision) === sourceRevision) return;
          registry.set(revision, sourceRevision);
          const atom = invalidation(projectKey(environmentId, input.projectId));
          registry.set(atom, registry.get(atom) + 1);
        }),
    }),
  };
}
