import {
  type EnvironmentId,
  type ProjectId,
  type ThreadId,
  WS_METHODS,
} from "@legioncode/contracts";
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
  const projectKey = (environmentId: EnvironmentId, projectId: ProjectId, threadId?: ThreadId) =>
    JSON.stringify([environmentId, projectId, threadId]);
  const invalidation = Atom.family((key: string) =>
    Atom.make(0).pipe(Atom.withLabel(`environment-data:architecture:invalidation:${key}`)),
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
        mode: "singleFlight",
        key: ({ environmentId, input }) =>
          projectKey(environmentId, input.projectId, input.threadId),
      },
      onSuccess: ({ environmentId, input }, registry) =>
        Effect.sync(() => {
          const atom = invalidation(projectKey(environmentId, input.projectId));
          registry.set(atom, registry.get(atom) + 1);
        }),
    }),
  };
}
