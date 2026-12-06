import { createEnvironmentGuardedRpcQueryAtomFamily } from "@legioncode/client-runtime/state/runtime";
import {
  clientRpcRequiredScopes,
  type AuthEnvironmentScope,
  type EnvironmentId,
  WS_METHODS,
} from "@legioncode/contracts";
import { Atom } from "effect/reactivity";

import { connectionAtomRuntime } from "../connection/runtime";
import { environmentSession, sessionHasScope } from "./session";

function createMobileRpcReadPermission(method: string) {
  const atomsByEnvironment = Atom.family((environmentId: EnvironmentId | null) =>
    Atom.family((scopeKey: string) =>
      Atom.make((get) => {
        if (environmentId === null) return false;
        const scopes = scopeKey.split(",").filter(Boolean) as AuthEnvironmentScope[];
        if (scopes.length === 0) return true;
        const sessionResult = get(environmentSession.sessionStateAtom(environmentId));
        return scopes.every((scope) => sessionHasScope(sessionResult, scope));
      }),
    ),
  );
  const requiredScopes = (input?: unknown) => clientRpcRequiredScopes(method, input);
  const permissionAtom = (environmentId: EnvironmentId | null, input?: unknown) =>
    atomsByEnvironment(environmentId)(requiredScopes(input).join(","));
  return { requiredScopes, permissionAtom };
}

function createMobileWorkbenchAtoms() {
  const harnessHealthPermissions = createMobileRpcReadPermission(
    WS_METHODS.workbenchGetHarnessHealth,
  );
  const contextPackPermissions = createMobileRpcReadPermission(WS_METHODS.workbenchGetContextPack);

  const harnessHealthQuery = createEnvironmentGuardedRpcQueryAtomFamily(connectionAtomRuntime, {
    label: "environment-data:workbench:harness-health",
    tag: WS_METHODS.workbenchGetHarnessHealth,
    staleTimeMs: 15_000,
    refreshTrigger: ({ environmentId, input }) =>
      Atom.make((get) => `${get(harnessHealthPermissions.permissionAtom(environmentId, input))}`),
  });

  const contextPackQuery = createEnvironmentGuardedRpcQueryAtomFamily(connectionAtomRuntime, {
    label: "environment-data:workbench:context-pack",
    tag: WS_METHODS.workbenchGetContextPack,
    staleTimeMs: 30_000,
    refreshTrigger: ({ environmentId, input }) =>
      Atom.make((get) => `${get(contextPackPermissions.permissionAtom(environmentId, input))}`),
  });

  return {
    readPermissionAtom: harnessHealthPermissions.permissionAtom,
    harnessHealth: Object.assign(harnessHealthQuery, {
      method: WS_METHODS.workbenchGetHarnessHealth,
      requiredScopes: harnessHealthPermissions.requiredScopes,
      permissionAtom: harnessHealthPermissions.permissionAtom,
    }),
    contextPack: Object.assign(contextPackQuery, {
      method: WS_METHODS.workbenchGetContextPack,
      requiredScopes: contextPackPermissions.requiredScopes,
      permissionAtom: contextPackPermissions.permissionAtom,
    }),
  };
}

export const workbench = createMobileWorkbenchAtoms();
