import { createArchitectureEnvironmentAtoms } from "@legioncode/client-runtime/state/architecture";

import { connectionAtomRuntime } from "../connection/runtime";

export const architecture = createArchitectureEnvironmentAtoms(connectionAtomRuntime);
