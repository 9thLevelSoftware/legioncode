import { createWorkbenchEnvironmentAtoms } from "@legioncode/client-runtime/state/workbench";

import { connectionAtomRuntime } from "../connection/runtime";

export const workbench = createWorkbenchEnvironmentAtoms(connectionAtomRuntime);
