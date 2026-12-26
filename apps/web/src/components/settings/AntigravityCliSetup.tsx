import { useAtomValue } from "@effect/atom-react";
import type { EnvironmentId, ServerProvider } from "@legioncode/contracts";
import { T, useGT } from "gt-react";
import { CopyIcon } from "lucide-react";

import { useCopyToClipboard } from "../../hooks/useCopyToClipboard";
import { quoteProviderBinary } from "../../onboarding/providerReadiness.logic";
import { serverEnvironment } from "../../state/server";
import { Button } from "../ui/button";
import { toastManager } from "../ui/toast";
import { Tooltip, TooltipPopup, TooltipTrigger } from "../ui/tooltip";
import { SettingsRow } from "./settingsLayout";

const INSTALL_GUIDE_URL = "https://antigravity.google/docs/getting-started";

function CommandLine({ command }: { readonly command: string }) {
  const gt = useGT();
  const { copyToClipboard } = useCopyToClipboard<{ command: string }>({
    onCopy: (copied) => {
      toastManager.add({ type: "success", title: gt("Copied {command}", copied) });
    },
  });
  return (
    <div className="flex min-w-0 items-center gap-1 rounded-md border border-border/70 bg-muted/40 py-0.5 pr-0.5 pl-2">
      <code className="min-w-0 flex-1 font-mono text-2xs text-foreground [overflow-wrap:anywhere]">
        {command}
      </code>
      <Tooltip>
        <TooltipTrigger
          render={
            <Button
              size="icon-xs"
              variant="ghost-muted"
              aria-label={gt("Copy {command}", { command })}
              onClick={() => copyToClipboard(command, { command })}
            >
              <CopyIcon className="size-3" />
            </Button>
          }
        />
        <TooltipPopup side="top">
          <T>Copy command</T>
        </TooltipPopup>
      </Tooltip>
    </div>
  );
}

/** Setup steps for an environment that relies on Antigravity's own install and sign-in. */
export function AntigravityCliSetup({
  environmentId,
  environmentLabel,
  provider,
  binaryPath,
  enabled,
}: {
  readonly environmentId: EnvironmentId;
  readonly environmentLabel: string;
  readonly provider: ServerProvider;
  readonly binaryPath: string | undefined;
  readonly enabled: boolean;
}) {
  const gt = useGT();
  const config = useAtomValue(serverEnvironment.configValueAtom(environmentId));
  const binary = quoteProviderBinary(
    binaryPath?.trim() || "agy",
    "agy",
    config?.environment.platform.os ?? "unknown",
  );
  const environment = { environment: environmentLabel };
  const signIn = provider.auth.status;
  const commands =
    signIn === "authenticated" ? [`${binary} logout`, `${binary} login`] : [`${binary} login`];
  const accountText = !provider.installed
    ? gt("Install Antigravity first.")
    : !enabled
      ? gt("Enable Antigravity to check its sign-in.")
      : signIn === "authenticated"
        ? gt(
            "Signed in. To switch accounts, run these in a terminal on {environment}, then refresh provider status.",
            environment,
          )
        : signIn === "unauthenticated"
          ? gt(
              "Not signed in. Run this in a terminal on {environment}, then refresh provider status.",
              environment,
            )
          : gt(
              "Sign-in could not be checked. If a chat asks you to sign in, run this in a terminal on {environment}.",
              environment,
            );

  return (
    <div className="divide-y divide-border/50">
      <SettingsRow
        title={gt("Runtime")}
        description={
          provider.installed
            ? gt("Installed. Antigravity's own tool runs your chats.")
            : gt(
                "Not found. Install Antigravity on {environment}, then refresh provider status. If it is already installed, set its binary path below.",
                environment,
              )
        }
        control={
          <Button
            size="sm"
            variant="outline"
            render={<a href={INSTALL_GUIDE_URL} target="_blank" rel="noreferrer" />}
          >
            <T>Install guide</T>
          </Button>
        }
      />
      <SettingsRow title={gt("Account")} description={<span role="status">{accountText}</span>}>
        {provider.installed && enabled ? (
          <div className="grid gap-1.5 py-2">
            {commands.map((command) => (
              <CommandLine key={command} command={command} />
            ))}
          </div>
        ) : null}
      </SettingsRow>
      <SettingsRow
        title={gt("One account per device")}
        description={gt(
          "Every Antigravity entry on {environment} uses the account signed in to the Antigravity tool. Saved sign-in settings are kept but not used.",
          environment,
        )}
      />
    </div>
  );
}
