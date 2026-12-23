import { describe, expect, it } from "vite-plus/test";
import * as Exit from "effect/Exit";
import * as Schema from "effect/Schema";

import { ArchitectureImpactInput, ArchitectureSnapshotInput } from "./architecture.ts";
import { AuthFilesystemReadScope } from "./auth.ts";
import { clientRpcRequiredScopes } from "./clientRpcPermissions.ts";
import { WS_METHODS, WsRpcGroup } from "./rpc.ts";

describe("native architecture contracts", () => {
  it("confines architecture requests to project paths and requires file read access", () => {
    const decode = Schema.decodeUnknownExit(ArchitectureSnapshotInput);
    const impact = Schema.decodeUnknownExit(ArchitectureImpactInput);
    expect(Exit.isSuccess(decode({ projectId: "project", scope: "src/domain" }))).toBe(true);
    for (const scope of ["../outside", "/etc", "C:/project", "src\\secret", "src/../secret"]) {
      expect(Exit.isFailure(decode({ projectId: "project", scope }))).toBe(true);
      expect(Exit.isFailure(impact({ projectId: "project", changedPaths: [scope] }))).toBe(true);
    }
    for (const method of [
      WS_METHODS.architectureSnapshot,
      WS_METHODS.architectureRefresh,
      WS_METHODS.architectureImpact,
      WS_METHODS.architectureSource,
      WS_METHODS.architectureImports,
    ]) {
      expect(WsRpcGroup.requests.has(method)).toBe(true);
      expect(clientRpcRequiredScopes(method, {})).toEqual([AuthFilesystemReadScope]);
    }
  });
});
