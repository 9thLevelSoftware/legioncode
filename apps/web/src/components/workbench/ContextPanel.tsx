import { useAtomValue } from "@effect/atom-react";
import {
  CONTEXT_PACK_DEFAULT_BUDGET_LINES,
  contextPackHealthLabel,
  shortDigest,
  summarizeContextPackHealth,
  workbenchErrorMessage,
} from "@legioncode/client-runtime/workbench";
import {
  PositiveInt,
  type ContextPackReport,
  type EnvironmentId,
  type ProjectId,
  type WorkflowCardId,
} from "@legioncode/contracts";
import * as Cause from "effect/Cause";
import { T, useGT, useMessages, Var } from "gt-react";
import {
  AlertTriangleIcon,
  CheckCircle2Icon,
  FileTextIcon,
  RefreshCwIcon,
  ShieldAlertIcon,
} from "lucide-react";
import { useState } from "react";

import { cn } from "../../lib/utils";
import { useEnvironmentQuery } from "../../state/query";
import { useAtomCommand } from "../../state/use-atom-command";
import { workbench } from "../../state/workbench";
import { Alert, AlertDescription, AlertTitle } from "../ui/alert";
import { Badge } from "../ui/badge";
import { Button } from "../ui/button";

export function ContextPanel(props: {
  readonly environmentId: EnvironmentId;
  readonly projectId: ProjectId;
  readonly cardId?: WorkflowCardId | null | undefined;
  readonly runId?: string | null | undefined;
  readonly workbenchSupported: boolean;
}) {
  const gt = useGT();
  const messages = useMessages();
  const [refreshing, setRefreshing] = useState(false);
  const [actionError, setActionError] = useState<string | null>(null);
  const [refreshedReport, setRefreshedReport] = useState<ContextPackReport | null>(null);

  const permEnv = props.workbenchSupported ? props.environmentId : null;
  const canRead = useAtomValue(workbench.readPermissionAtom(permEnv));
  const canRefresh = useAtomValue(workbench.refreshContextPack.permissionAtom(permEnv));

  const contextQuery = useEnvironmentQuery(
    props.workbenchSupported && canRead
      ? workbench.getContextPack({
          environmentId: props.environmentId,
          input: {
            projectId: props.projectId,
            ...(props.cardId ? { cardId: props.cardId } : {}),
            ...(props.runId ? { runId: props.runId } : {}),
          },
        })
      : null,
  );

  const refreshContextPack = useAtomCommand(workbench.refreshContextPack, {
    label: "workbench refresh context pack",
    reportFailure: false,
  });

  const report =
    refreshedReport !== null &&
    (refreshedReport.projectId === undefined || refreshedReport.projectId === props.projectId)
      ? refreshedReport
      : contextQuery.data;

  const handleRefresh = async () => {
    if (!canRefresh || refreshing) return;
    setRefreshing(true);
    setActionError(null);
    const result = await refreshContextPack({
      environmentId: props.environmentId,
      input: {
        projectId: props.projectId,
        ...(props.cardId ? { cardId: props.cardId } : {}),
        ...(props.runId ? { runId: props.runId } : {}),
        repoMapBudgetLines: PositiveInt.make(CONTEXT_PACK_DEFAULT_BUDGET_LINES),
      },
    });
    setRefreshing(false);
    if (result._tag === "Failure") {
      setActionError(
        workbenchErrorMessage(Cause.squash(result.cause), messages) ??
          gt("Could not refresh context pack."),
      );
      return;
    }
    setRefreshedReport(result.value);
    contextQuery.refresh();
  };

  if (!props.workbenchSupported) {
    return (
      <section
        aria-labelledby="workbench-context-heading"
        className="flex flex-col gap-3 rounded-lg border bg-card p-4"
      >
        <h2 id="workbench-context-heading" className="text-sm font-semibold text-foreground">
          <T>Layer 2: Context pack & repo map</T>
        </h2>
        <p className="text-xs text-muted-foreground">
          <T>This environment does not advertise four-layer context pack inspection yet.</T>
        </p>
      </section>
    );
  }

  const summary = report !== null ? summarizeContextPackHealth(report) : null;
  const healthVariant =
    summary === null
      ? "secondary"
      : summary.status === "healthy"
        ? "success"
        : summary.status === "warning"
          ? "warning"
          : "error";

  return (
    <section
      aria-labelledby="workbench-context-heading"
      className="flex flex-col gap-4 rounded-lg border bg-card p-4"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-2">
          <FileTextIcon className="size-4 text-muted-foreground" />
          <h2 id="workbench-context-heading" className="text-sm font-semibold text-foreground">
            <T>Layer 2: Context pack & repo map</T>
          </h2>
          {summary !== null ? (
            <Badge variant={healthVariant} size="sm">
              {contextPackHealthLabel(summary.status, messages)}
            </Badge>
          ) : null}
        </div>
        <Button
          type="button"
          size="xs"
          variant="outline"
          disabled={!canRefresh || refreshing}
          onClick={() => void handleRefresh()}
        >
          <RefreshCwIcon />
          {refreshing ? <T>Refreshing…</T> : <T>Refresh context pack</T>}
        </Button>
      </div>

      {actionError !== null ? (
        <Alert variant="error" role="alert">
          <AlertTriangleIcon />
          <AlertDescription>{actionError}</AlertDescription>
        </Alert>
      ) : null}

      {contextQuery.error !== null && report === null ? (
        <Alert variant="error" role="alert">
          <AlertTriangleIcon />
          <AlertDescription>{contextQuery.error}</AlertDescription>
        </Alert>
      ) : report === null || summary === null ? (
        <p className="text-xs text-muted-foreground" role="status">
          <T>Loading context pack…</T>
        </p>
      ) : (
        <div className="flex flex-col gap-4">
          <div className="grid gap-3 sm:grid-cols-3">
            <div className="flex flex-col gap-1.5 rounded-md border bg-background p-3">
              <div className="flex items-center justify-between gap-2 text-xs">
                <span className="text-muted-foreground">
                  <T>Repo map budget</T>
                </span>
                <span className="font-mono font-medium text-foreground">
                  {report.repoMapLines} / {summary.budgetLines}
                </span>
              </div>
              <div className="h-1.5 w-full overflow-hidden rounded-full bg-muted">
                <div
                  className={cn(
                    "h-full rounded-full transition-all",
                    report.repoMapWithinBudget ? "bg-success" : "bg-warning",
                  )}
                  style={{ width: `${Math.min(100, Math.round(summary.lineUsageRatio * 100))}%` }}
                />
              </div>
              <p className="font-mono text-2xs text-muted-foreground">
                {report.repoMapPath ?? gt("No AGENTS.md / CLAUDE.md found")}
              </p>
            </div>

            <div className="flex flex-col gap-1 rounded-md border bg-background p-3">
              <span className="text-xs text-muted-foreground">
                <T>Scoped MCP tools exposed</T>
              </span>
              <span className="font-mono text-base font-semibold text-foreground">
                {report.exposedMcpToolsCount}
              </span>
              <span className="text-2xs text-muted-foreground">
                <T>Filtered by active autonomy mode and stage</T>
              </span>
            </div>

            <div className="flex flex-col gap-1 rounded-md border bg-background p-3">
              <span className="text-xs text-muted-foreground">
                <T>Baseline manifest digest</T>
              </span>
              <span className="font-mono text-xs font-medium text-foreground">
                {report.baselineDigest !== null
                  ? shortDigest(report.baselineDigest, 16)
                  : gt("Not computed")}
              </span>
              <span className="text-2xs text-muted-foreground">
                <T>Tracks HEAD, dirty files, and protected inputs</T>
              </span>
            </div>
          </div>

          <div className="flex flex-col gap-1.5">
            <span className="text-xs font-medium text-foreground">
              <T>
                Loaded skills (<Var>{report.skillsLoaded.length}</Var>)
              </T>
            </span>
            {report.skillsLoaded.length === 0 ? (
              <p className="text-xs text-muted-foreground">
                <T>No workspace skills discovered.</T>
              </p>
            ) : (
              <div className="flex flex-wrap items-center gap-1.5">
                {report.skillsLoaded.map((skill) => (
                  <Badge key={skill} variant="outline" size="sm">
                    <span className="font-mono">{skill}</span>
                  </Badge>
                ))}
              </div>
            )}
          </div>

          {report.staleSources.length > 0 ? (
            <Alert variant="warning">
              <AlertTriangleIcon />
              <AlertTitle>
                <T>
                  Broken or stale repo-map references (<Var>{report.staleSources.length}</Var>)
                </T>
              </AlertTitle>
              <AlertDescription>
                <ul className="mt-1 list-disc space-y-0.5 ps-4 font-mono text-xs">
                  {report.staleSources.map((source) => (
                    <li key={source}>{source}</li>
                  ))}
                </ul>
              </AlertDescription>
            </Alert>
          ) : null}

          {report.poisoningWarnings.length > 0 ? (
            <Alert variant="error" role="alert">
              <ShieldAlertIcon />
              <AlertTitle>
                <T>
                  Context anti-poisoning warnings (<Var>{report.poisoningWarnings.length}</Var>)
                </T>
              </AlertTitle>
              <AlertDescription>
                <ul className="mt-1 list-disc space-y-0.5 ps-4 text-xs">
                  {report.poisoningWarnings.map((warning) => (
                    <li key={warning}>{warning}</li>
                  ))}
                </ul>
              </AlertDescription>
            </Alert>
          ) : report.staleSources.length === 0 && report.repoMapWithinBudget ? (
            <div className="flex items-center gap-2 rounded-md border border-success/40 bg-success/5 px-3 py-2 text-xs text-foreground">
              <CheckCircle2Icon className="size-3.5 text-success" />
              <T>Repo map is within line budget and all progressive-disclosure links resolve.</T>
            </div>
          ) : null}
        </div>
      )}
    </section>
  );
}
