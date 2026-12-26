import { useAtomValue } from "@effect/atom-react";
import type { EnvironmentId, ProviderDriverKind } from "@legioncode/contracts";
import { T, Var } from "gt-react";
import { InfoIcon } from "lucide-react";

import { serverEnvironment } from "../../state/server";
import { Alert, AlertDescription } from "../ui/alert";
import { usesAntigravityCliAccount } from "./antigravityCliAccount";

const MULTIPLE_ACCOUNTS_FAQ_URL =
  "https://github.com/9thLevelSoftware/legioncode/blob/main/docs/user/faq.md#can-i-add-a-bunch-of-accounts-for-one-provider";

const PROVIDER_NAMES = new Map<string, string>([
  ["codex", "Codex"],
  ["claudeAgent", "Claude"],
]);

/** Shown while adding an account that the environment already has, or cannot keep separate. */
export function MultipleAccountsNote({
  environmentId,
  driver,
}: {
  readonly environmentId: EnvironmentId;
  readonly driver: ProviderDriverKind;
}) {
  const providers = useAtomValue(serverEnvironment.providersValueAtom(environmentId));
  const providerName = PROVIDER_NAMES.get(driver);
  const hasSignedInAccount =
    providerName !== undefined &&
    providers?.some(
      (provider) => provider.driver === driver && provider.auth.status === "authenticated",
    );
  if (driver === "antigravity" && providers?.some(usesAntigravityCliAccount)) {
    return (
      <Alert variant="info" role="note">
        <InfoIcon aria-hidden />
        <AlertDescription>
          <p>
            <T>
              Antigravity keeps one Google account per device. Another entry uses the same account.
            </T>
          </p>
        </AlertDescription>
      </Alert>
    );
  }
  if (!hasSignedInAccount) return null;
  return (
    <Alert variant="info" role="note">
      <InfoIcon aria-hidden />
      <AlertDescription>
        <p>
          <T>
            We do not recommend managing multiple <Var>{providerName}</Var> accounts in LegionCode.{" "}
            <a
              href={MULTIPLE_ACCOUNTS_FAQ_URL}
              target="_blank"
              rel="noreferrer"
              className="underline underline-offset-2 hover:text-foreground"
            >
              More info
            </a>
          </T>
        </p>
      </AlertDescription>
    </Alert>
  );
}
