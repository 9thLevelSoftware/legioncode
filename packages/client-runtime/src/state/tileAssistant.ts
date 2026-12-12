import { WS_METHODS } from "@legioncode/contracts";
import { Atom } from "effect/reactivity";

import type { EnvironmentRegistry } from "../connection/registry.ts";
import { createAtomCommandScheduler, createEnvironmentRpcCommand } from "./runtime.ts";

export function createTileAssistantEnvironmentAtoms<R, E>(
  runtime: Atom.AtomRuntime<EnvironmentRegistry | R, E>,
) {
  const scheduler = createAtomCommandScheduler();
  return {
    propose: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:tile-assistant:propose",
      tag: WS_METHODS.workflowBoardTilePropose,
      scheduler,
    }),
    validate: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:tile-assistant:validate",
      tag: WS_METHODS.workflowBoardTileValidate,
      scheduler,
    }),
    cancel: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:tile-assistant:cancel",
      tag: WS_METHODS.workflowBoardTileCancel,
      scheduler: createAtomCommandScheduler(),
    }),
  };
}
