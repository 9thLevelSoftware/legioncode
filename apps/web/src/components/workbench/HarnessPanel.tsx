import { useAtomValue } from "@effect/atom-react";
import {
  canaryStateLabel,
  groupHarnessSensors,
  harnessVerdictLabel,
  humanGateBadgeTone,
  humanGateCategoryDescription,
  humanGateCategoryLabel,
  qualificationStatusLabel,
  sandboxBackendLabel,
  sensorStatusLabel,
  shortDigest,
  workbenchErrorMessage,
} from "@legioncode/client-runtime/workbench";
import {
  ProviderInstanceId,
  type EnvironmentId,
  type HarnessHealthReport,
  type HarnessRuleOverride,
  type HarnessRuleVerdict,
  type ProjectId,
  type ServerProvider,
  type WorkflowCardId,
} from "@legioncode/contracts";
import * as Cause from "effect/Cause";
import { T, useGT, useMessages, Var } from "gt-react";
import {
  AlertTriangleIcon,
  CheckCircle2Icon,
  CpuIcon,
  PlusIcon,
  ShieldAlertIcon,
  ShieldCheckIcon,
  Trash2Icon,
} from "lucide-react";
import { useState } from "react";

import { useEnvironmentQuery } from "../../state/query";
import { useAtomCommand } from "../../state/use-atom-command";
import { workbench } from "../../state/workbench";
import { Alert, AlertDescription, AlertTitle } from "../ui/alert";
import { Badge } from "../ui/badge";
import { Button } from "../ui/button";
import { Input } from "../ui/input";
import { Select, SelectItem, SelectPopup, SelectTrigger, SelectValue } from "../ui/select";
import {
  normalizePolicyOverrideDraft,
  upsertPolicyOverrideList,
  type PolicyOverrideDraft,
} from "./workbench.logic";

const RULE_VERDICTS: readonly HarnessRuleVerdict[] = ["deny", "ask", "allow", "off"];

export function HarnessPanel(props: {
  readonly environmentId: EnvironmentId;
  readonly projectId: ProjectId;
  readonly cardId?: WorkflowCardId | null | undefined;
  readonly providers: ReadonlyArray<ServerProvider>;
  readonly workbenchSupported: boolean;
}) {
  const gt = useGT();
  const messages = useMessages();

  const permEnv = props.workbenchSupported ? props.environmentId : null;
  const canRead = useAtomValue(workbench.readPermissionAtom(permEnv));
  const canUpdatePolicy = useAtomValue(workbench.updateHarnessPolicy.permissionAtom(permEnv));
  const canQualify = useAtomValue(workbench.qualifyRuntime.permissionAtom(permEnv));

  const healthQuery = useEnvironmentQuery(
    props.workbenchSupported && canRead
      ? workbench.getHarnessHealth({
          environmentId: props.environmentId,
          input: {
            projectId: props.projectId,
            ...(props.cardId ? { cardId: props.cardId } : {}),
          },
        })
      : null,
  );

  const updateHarnessPolicy = useAtomCommand(workbench.updateHarnessPolicy, {
    label: "workbench update harness policy",
    reportFailure: false,
  });
  const qualifyRuntime = useAtomCommand(workbench.qualifyRuntime, {
    label: "workbench qualify runtime",
    reportFailure: false,
  });

  const defaultProviderId = props.providers[0]?.instanceId ?? "";
  const [selectedProviderId, setSelectedProviderId] = useState<string>("");
  const [overrideDraft, setOverrideDraft] = useState<PolicyOverrideDraft>({
    ruleId: "",
    verdict: "deny",
    pattern: "",
    reason: "",
  });
  const [localOverrides, setLocalOverrides] = useState<{
    readonly projectId: ProjectId;
    readonly items: ReadonlyArray<HarnessRuleOverride>;
  } | null>(null);
  const [busyAction, setBusyAction] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [actionNotice, setActionNotice] = useState<string | null>(null);

  const report: HarnessHealthReport | null = healthQuery.data;
  const effectiveOverrides: ReadonlyArray<HarnessRuleOverride> =
    localOverrides !== null && localOverrides.projectId === props.projectId
      ? localOverrides.items
      : (report?.policyOverrides ?? []);
  const effectiveProviderId = selectedProviderId || defaultProviderId;

  const handleQualifyRuntime = async () => {
    const trimmedProvider = effectiveProviderId.trim();
    if (!canQualify || trimmedProvider.length === 0 || busyAction !== null) return;
    setBusyAction("qualify");
    setActionError(null);
    setActionNotice(null);

    const result = await qualifyRuntime({
      environmentId: props.environmentId,
      input: {
        projectId: props.projectId,
        providerInstanceId: ProviderInstanceId.make(trimmedProvider),
      },
    });
    setBusyAction(null);
    if (result._tag === "Failure") {
      setActionError(
        workbenchErrorMessage(Cause.squash(result.cause), messages) ??
          gt("Could not qualify runtime."),
      );
      return;
    }
    setActionNotice(
      gt("Qualified {provider} ({status}).", {
        provider: result.value.providerInstanceId,
        status: qualificationStatusLabel(result.value.status, messages),
      }),
    );
    healthQuery.refresh();
  };

  const handleSaveOverrides = async (nextOverrides: ReadonlyArray<HarnessRuleOverride>) => {
    if (!canUpdatePolicy || busyAction !== null) return;
    setBusyAction("policy");
    setActionError(null);
    setActionNotice(null);

    const result = await updateHarnessPolicy({
      environmentId: props.environmentId,
      input: {
        projectId: props.projectId,
        overrides: nextOverrides,
      },
    });
    setBusyAction(null);
    if (result._tag === "Failure") {
      setActionError(
        workbenchErrorMessage(Cause.squash(result.cause), messages) ??
          gt("Could not update harness policy overrides."),
      );
      return;
    }
    setLocalOverrides({ projectId: props.projectId, items: result.value.overrides });
    setActionNotice(gt("Saved harness policy overrides."));
    healthQuery.refresh();
  };

  const handleAddOverride = async () => {
    const normalized = normalizePolicyOverrideDraft(overrideDraft);
    if (normalized === null) {
      setActionError(gt("Enter a rule ID before adding a policy override."));
      return;
    }
    const next = upsertPolicyOverrideList(effectiveOverrides, normalized);
    await handleSaveOverrides(next);
    setOverrideDraft({ ruleId: "", verdict: "deny", pattern: "", reason: "" });
  };

  if (!props.workbenchSupported) {
    return (
      <section
        aria-labelledby="workbench-harness-heading"
        className="flex flex-col gap-3 rounded-lg border bg-card p-4"
      >
        <h2 id="workbench-harness-heading" className="text-sm font-semibold text-foreground">
          <T>Layer 3: Harness policy, qualification & sensors</T>
        </h2>
        <p className="text-xs text-muted-foreground">
          <T>This environment does not advertise harness health inspection yet.</T>
        </p>
      </section>
    );
  }

  const sensors = report !== null ? groupHarnessSensors(report) : null;

  return (
    <section
      aria-labelledby="workbench-harness-heading"
      className="flex flex-col gap-5 rounded-lg border bg-card p-4"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-2">
          <ShieldCheckIcon className="size-4 text-muted-foreground" />
          <h2 id="workbench-harness-heading" className="text-sm font-semibold text-foreground">
            <T>Layer 3: Harness policy, qualification & sensors</T>
          </h2>
          {report !== null ? (
            <>
              <Badge variant={report.harnessPresent ? "success" : "secondary"} size="sm">
                {report.harnessPresent ? <T>.harness present</T> : <T>.harness not initialized</T>}
              </Badge>
              <Badge
                variant={
                  report.canary.state === "healthy"
                    ? "success"
                    : report.canary.state === "degraded"
                      ? "warning"
                      : "outline"
                }
                size="sm"
              >
                <T>
                  Aegis canary: <Var>{canaryStateLabel(report.canary.state, messages)}</Var>
                </T>
              </Badge>
            </>
          ) : null}
        </div>
      </div>

      {actionError !== null ? (
        <Alert variant="error" role="alert">
          <AlertTriangleIcon />
          <AlertDescription>{actionError}</AlertDescription>
        </Alert>
      ) : null}

      {actionNotice !== null ? (
        <Alert variant="success" role="status">
          <CheckCircle2Icon />
          <AlertDescription>{actionNotice}</AlertDescription>
        </Alert>
      ) : null}

      {healthQuery.error !== null && report === null ? (
        <Alert variant="error" role="alert">
          <AlertTriangleIcon />
          <AlertDescription>{healthQuery.error}</AlertDescription>
        </Alert>
      ) : report === null || sensors === null ? (
        <p className="text-xs text-muted-foreground" role="status">
          <T>Loading harness health…</T>
        </p>
      ) : (
        <div className="flex flex-col gap-5">
          {report.activeHumanGates.length > 0 ? (
            <Alert variant="warning">
              <ShieldAlertIcon />
              <AlertTitle>
                <T>Blast-radius human gates enforced</T>
              </AlertTitle>
              <AlertDescription>
                <div className="mt-1.5 flex flex-col gap-1.5">
                  <div className="flex flex-wrap items-center gap-1.5">
                    {report.activeHumanGates.map((gate) => (
                      <Badge key={gate} variant={humanGateBadgeTone(gate)} size="sm">
                        {humanGateCategoryLabel(gate, messages)}
                      </Badge>
                    ))}
                  </div>
                  <p className="text-xs text-muted-foreground">
                    {humanGateCategoryDescription(report.activeHumanGates[0]!, messages)}
                  </p>
                </div>
              </AlertDescription>
            </Alert>
          ) : null}

          <div className="grid gap-3 sm:grid-cols-4">
            <div className="flex flex-col gap-1 rounded-md border bg-background p-3">
              <span className="text-xs text-muted-foreground">
                <T>Canary checks</T>
              </span>
              <span className="font-mono text-sm font-semibold text-foreground">
                {report.canary.passedChecks} / {report.canary.totalChecks}
              </span>
              <span className="font-mono text-2xs text-muted-foreground">
                {report.canary.cliVersion ?? gt("Native policy bridge")}
              </span>
            </div>

            <div className="flex flex-col gap-1 rounded-md border bg-background p-3">
              <span className="text-xs text-muted-foreground">
                <T>PreToolUse denials</T>
              </span>
              <span className="font-mono text-sm font-semibold text-foreground">
                {report.canary.deniedIncidents}
              </span>
              <span className="text-2xs text-muted-foreground">
                <T>
                  <Var>{report.canary.askedIncidents}</Var> operator ask prompt(s)
                </T>
              </span>
            </div>

            <div className="flex flex-col gap-1 rounded-md border bg-background p-3">
              <span className="text-xs text-muted-foreground">
                <T>Computational sensors</T>
              </span>
              <span className="font-mono text-sm font-semibold text-foreground">
                {sensors.computationalPassed} / {sensors.computationalTotal}
              </span>
              <span className="text-2xs text-muted-foreground">
                <T>Deterministic typecheck, lint, argv</T>
              </span>
            </div>

            <div className="flex flex-col gap-1 rounded-md border bg-background p-3">
              <span className="text-xs text-muted-foreground">
                <T>Inferential sensors</T>
              </span>
              <span className="font-mono text-sm font-semibold text-foreground">
                {sensors.inferentialPassed} / {sensors.inferentialTotal}
              </span>
              <span className="text-2xs text-muted-foreground">
                <T>Fresh-thread reviewer & evals</T>
              </span>
            </div>
          </div>

          <div className="grid gap-4 md:grid-cols-2">
            <div className="flex flex-col gap-2 rounded-md border bg-background p-3">
              <div className="flex items-center justify-between gap-2">
                <h3 className="text-xs font-semibold text-foreground">
                  <T>Computational sensors (deterministic)</T>
                </h3>
                <Badge variant={sensors.computationalFailed > 0 ? "error" : "outline"} size="sm">
                  {sensors.computationalFailed > 0 ? <T>Blocking failure</T> : <T>Standing</T>}
                </Badge>
              </div>
              {sensors.computational.length === 0 ? (
                <p className="text-xs text-muted-foreground">
                  <T>No computational sensor runs recorded yet.</T>
                </p>
              ) : (
                <ul className="flex flex-col gap-1.5">
                  {sensors.computational.map((sensor) => (
                    <li
                      key={sensor.sensorId}
                      className="flex flex-col gap-1 rounded border bg-card px-2.5 py-2 text-xs"
                    >
                      <div className="flex items-center justify-between gap-2">
                        <span className="font-medium text-foreground">{sensor.label}</span>
                        <Badge
                          variant={
                            sensor.status === "passed"
                              ? "success"
                              : sensor.status === "failed"
                                ? "error"
                                : "secondary"
                          }
                          size="sm"
                        >
                          {sensorStatusLabel(sensor.status, messages)}
                        </Badge>
                      </div>
                      {sensor.detail !== null ? (
                        <p className="font-mono text-2xs text-muted-foreground">{sensor.detail}</p>
                      ) : null}
                    </li>
                  ))}
                </ul>
              )}
            </div>

            <div className="flex flex-col gap-2 rounded-md border bg-background p-3">
              <div className="flex items-center justify-between gap-2">
                <h3 className="text-xs font-semibold text-foreground">
                  <T>Inferential sensors (fresh-context)</T>
                </h3>
                <Badge variant="outline" size="sm">
                  <T>Advisory after deterministic checks</T>
                </Badge>
              </div>
              {sensors.inferential.length === 0 ? (
                <p className="text-xs text-muted-foreground">
                  <T>No inferential sensor runs recorded yet.</T>
                </p>
              ) : (
                <ul className="flex flex-col gap-1.5">
                  {sensors.inferential.map((sensor) => (
                    <li
                      key={sensor.sensorId}
                      className="flex flex-col gap-1 rounded border bg-card px-2.5 py-2 text-xs"
                    >
                      <div className="flex items-center justify-between gap-2">
                        <span className="font-medium text-foreground">{sensor.label}</span>
                        <Badge
                          variant={
                            sensor.status === "passed"
                              ? "success"
                              : sensor.status === "failed"
                                ? "warning"
                                : "secondary"
                          }
                          size="sm"
                        >
                          {sensorStatusLabel(sensor.status, messages)}
                        </Badge>
                      </div>
                      {sensor.detail !== null ? (
                        <p className="text-2xs text-muted-foreground">{sensor.detail}</p>
                      ) : null}
                    </li>
                  ))}
                </ul>
              )}
            </div>
          </div>

          <div className="flex flex-col gap-3 rounded-md border bg-background p-3">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="flex items-center gap-2">
                <CpuIcon className="size-3.5 text-muted-foreground" />
                <h3 className="text-xs font-semibold text-foreground">
                  <T>Runtime qualification</T>
                </h3>
              </div>
              <div className="flex flex-wrap items-center gap-2">
                {props.providers.length > 0 ? (
                  <Select
                    value={effectiveProviderId}
                    onValueChange={(value) => {
                      if (value !== null) setSelectedProviderId(value);
                    }}
                  >
                    <SelectTrigger size="sm" aria-label={gt("Provider runtime to qualify")}>
                      <SelectValue>{effectiveProviderId}</SelectValue>
                    </SelectTrigger>
                    <SelectPopup>
                      {props.providers.map((provider) => (
                        <SelectItem key={provider.instanceId} value={provider.instanceId}>
                          {provider.instanceId}
                        </SelectItem>
                      ))}
                    </SelectPopup>
                  </Select>
                ) : (
                  <Input
                    size="sm"
                    aria-label={gt("Provider runtime ID")}
                    placeholder={gt("Provider instance ID...")}
                    value={selectedProviderId}
                    onChange={(event) => setSelectedProviderId(event.target.value)}
                    className="max-w-44"
                  />
                )}
                <Button
                  type="button"
                  size="xs"
                  variant="outline"
                  disabled={!canQualify || effectiveProviderId.trim() === "" || busyAction !== null}
                  onClick={() => void handleQualifyRuntime()}
                >
                  {busyAction === "qualify" ? <T>Qualifying…</T> : <T>Qualify runtime</T>}
                </Button>
              </div>
            </div>

            {report.qualifications.length === 0 ? (
              <p className="text-xs text-muted-foreground">
                <T>
                  No qualified provider runtimes recorded yet. Run Qualify runtime before enabling
                  Automate loops.
                </T>
              </p>
            ) : (
              <ul className="flex flex-col gap-1.5">
                {report.qualifications.map((record) => (
                  <li
                    key={record.providerInstanceId}
                    className="flex flex-wrap items-center justify-between gap-2 rounded border bg-card px-2.5 py-2 text-xs"
                  >
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="font-mono font-semibold text-foreground">
                        {record.providerInstanceId}
                      </span>
                      <Badge
                        variant={
                          record.status === "qualified"
                            ? "success"
                            : record.status === "failed"
                              ? "error"
                              : "warning"
                        }
                        size="sm"
                      >
                        {qualificationStatusLabel(record.status, messages)}
                      </Badge>
                      <Badge variant="outline" size="sm">
                        {sandboxBackendLabel(record.sandboxBackend, messages)}
                      </Badge>
                    </div>
                    <span className="font-mono text-2xs text-muted-foreground">
                      {record.runtimeVersion ?? gt("version unknown")}
                      {record.binarySha256 !== null
                        ? ` · ${shortDigest(record.binarySha256, 10)}`
                        : ""}
                    </span>
                  </li>
                ))}
              </ul>
            )}
          </div>

          <div className="flex flex-col gap-3 rounded-md border bg-background p-3">
            <div>
              <h3 className="text-xs font-semibold text-foreground">
                <T>Human-only harness policy overrides</T>
              </h3>
              <p className="text-2xs text-muted-foreground">
                <T>
                  Agents are blocked from editing policy files directly. Changes here require an
                  authenticated human operator session.
                </T>
              </p>
            </div>

            {effectiveOverrides.length > 0 ? (
              <ul className="flex flex-col gap-1.5">
                {effectiveOverrides.map((override) => (
                  <li
                    key={override.ruleId}
                    className="flex flex-wrap items-center justify-between gap-2 rounded border bg-card px-2.5 py-1.5 text-xs"
                  >
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="font-mono font-medium text-foreground">
                        {override.ruleId}
                      </span>
                      <Badge
                        variant={
                          override.verdict === "deny"
                            ? "error"
                            : override.verdict === "ask"
                              ? "warning"
                              : "outline"
                        }
                        size="sm"
                      >
                        {harnessVerdictLabel(override.verdict, messages)}
                      </Badge>
                      {override.pattern !== null ? (
                        <span className="font-mono text-2xs text-muted-foreground">
                          {override.pattern}
                        </span>
                      ) : null}
                      {override.reason !== null ? (
                        <span className="text-2xs text-muted-foreground">{override.reason}</span>
                      ) : null}
                    </div>
                    <Button
                      type="button"
                      size="xs"
                      variant="ghost"
                      aria-label={gt("Remove rule override {ruleId}", { ruleId: override.ruleId })}
                      disabled={!canUpdatePolicy || busyAction !== null}
                      onClick={() =>
                        void handleSaveOverrides(
                          effectiveOverrides.filter((item) => item.ruleId !== override.ruleId),
                        )
                      }
                    >
                      <Trash2Icon />
                    </Button>
                  </li>
                ))}
              </ul>
            ) : (
              <p className="text-xs text-muted-foreground">
                <T>Using default PreToolUse guard rules with no workspace overrides.</T>
              </p>
            )}

            <div className="grid gap-2 sm:grid-cols-4">
              <Input
                aria-label={gt("Policy rule ID")}
                placeholder={gt("Rule ID (e.g. git-no-verify)")}
                value={overrideDraft.ruleId}
                disabled={!canUpdatePolicy || busyAction !== null}
                onChange={(event) =>
                  setOverrideDraft((current) => ({ ...current, ruleId: event.target.value }))
                }
              />
              <Select
                value={overrideDraft.verdict}
                disabled={!canUpdatePolicy || busyAction !== null}
                onValueChange={(value) => {
                  if (value === "allow" || value === "ask" || value === "deny" || value === "off") {
                    setOverrideDraft((current) => ({ ...current, verdict: value }));
                  }
                }}
              >
                <SelectTrigger size="sm" aria-label={gt("Policy rule verdict")}>
                  <SelectValue>{harnessVerdictLabel(overrideDraft.verdict, messages)}</SelectValue>
                </SelectTrigger>
                <SelectPopup>
                  {RULE_VERDICTS.map((verdict) => (
                    <SelectItem key={verdict} value={verdict}>
                      {harnessVerdictLabel(verdict, messages)}
                    </SelectItem>
                  ))}
                </SelectPopup>
              </Select>
              <Input
                aria-label={gt("Policy pattern")}
                placeholder={gt("Optional command/path pattern")}
                value={overrideDraft.pattern}
                disabled={!canUpdatePolicy || busyAction !== null}
                onChange={(event) =>
                  setOverrideDraft((current) => ({ ...current, pattern: event.target.value }))
                }
              />
              <div className="flex items-center gap-2">
                <Input
                  aria-label={gt("Policy override reason")}
                  placeholder={gt("Reason...")}
                  value={overrideDraft.reason}
                  disabled={!canUpdatePolicy || busyAction !== null}
                  onChange={(event) =>
                    setOverrideDraft((current) => ({ ...current, reason: event.target.value }))
                  }
                />
                <Button
                  type="button"
                  size="xs"
                  variant="outline"
                  disabled={!canUpdatePolicy || busyAction !== null}
                  onClick={() => void handleAddOverride()}
                >
                  <PlusIcon />
                  <T>Save rule</T>
                </Button>
              </div>
            </div>
          </div>
        </div>
      )}
    </section>
  );
}
