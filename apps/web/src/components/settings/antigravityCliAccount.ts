import type { ServerProvider } from "@legioncode/contracts";

/** True when the environment leaves install and sign-in to Antigravity's own command-line tool. */
export function usesAntigravityCliAccount(provider: ServerProvider | undefined): boolean {
  return provider?.driver === "antigravity" && provider.setup?.canAuthenticate === false;
}

/** Settings that the command-line tool ignores, because it keeps one account per computer. */
export const ANTIGRAVITY_ACCOUNT_KEYS: ReadonlySet<string> = new Set([
  "authMethod",
  "apiKey",
  "gcpProject",
  "gcpLocation",
]);
