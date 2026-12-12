import { describe, expect, it } from "vite-plus/test";
import * as Exit from "effect/Exit";
import * as Schema from "effect/Schema";

import { AuthFilesystemReadScope, AuthOrchestrationOperateScope } from "./auth.ts";
import { clientRpcRequiredScopes } from "./clientRpcPermissions.ts";
import { WS_METHODS, WsRpcGroup } from "./rpc.ts";
import { TileOperation, TileProposal } from "./tileAssistant.ts";

const decode = Schema.decodeUnknownExit(TileOperation);
const decodeProposal = Schema.decodeUnknownExit(TileProposal);

describe("tile assistant contracts", () => {
  it("rejects unsupported proposal operations and preserves feature-qualified references", () => {
    const operation = {
      op: "connect",
      target: { kind: "task", id: "TSK-1", cardId: "feature-one" },
      source: { kind: "task", id: "TSK-1", cardId: "feature-two" },
      relation: "depends",
      reason: "The first feature consumes the second feature's output.",
    };
    expect(Exit.isSuccess(decode(operation))).toBe(true);
    for (const op of ["execute", "approve", "save", "delete"]) {
      expect(Exit.isFailure(decode({ ...operation, op }))).toBe(true);
    }
    expect(
      Exit.isFailure(
        decodeProposal({
          summary: "Proposed dependency",
          operations: [operation],
          revision: "revision",
          limitations: [],
          nodeCount: -1,
          edgeCount: 0,
          isolatedCount: 0,
        }),
      ),
    ).toBe(true);
  });

  it("requires both provider-operation and filesystem grants on every assistant path", () => {
    for (const method of [
      WS_METHODS.workflowBoardTilePropose,
      WS_METHODS.workflowBoardTileValidate,
      WS_METHODS.workflowBoardTileCancel,
    ]) {
      expect(WsRpcGroup.requests.has(method)).toBe(true);
      expect(clientRpcRequiredScopes(method, {})).toEqual([
        AuthOrchestrationOperateScope,
        AuthFilesystemReadScope,
      ]);
    }
  });
});
