import { useAtomValue } from "@effect/atom-react";
import {
  autonomyModeLabel,
  canaryStateLabel,
  groupHarnessSensors,
  humanGateBadgeTone,
  humanGateCategoryLabel,
  isAutomateModeQualified,
  isHarnessWorkbenchEnabled,
} from "@legioncode/client-runtime/workbench";
import { collectCardBlastRadiusGates } from "@legioncode/client-runtime/workflow-board";
import { type EnvironmentId, type ProjectId, type WorkflowCardDetail } from "@legioncode/contracts";
import { T, useMessages, Var } from "gt-react";
import { ShieldAlertIcon, ShieldCheckIcon } from "lucide-react";

import { useServerConfigs } from "../../state/entities";
import { useEnvironmentQuery } from "../../state/query";
import { workbench } from "../../state/workbench";
import { Badge } from "../ui/badge";

export function WorkbenchStageReadinessStrip(props: {
  readonly environmentId: EnvironmentId;
  readonly projectId: ProjectId;
  readonly card: WorkflowCardDetail;
  readonly diffPaths?: ReadonlyArray<string> | undefined;
  readonly stage: "execute" | "review" | "ship";
}) {
  const messages = useMessages();
  const serverConfigs = useServerConfigs();
  const config = serverConfigs.get(props.environmentId);
  const workbenchSupported = isHarnessWorkbenchEnabled({
    settings: config?.settings,
    capabilities: config?.environment.capabilities,
  });

  const permEnv = workbenchSupported ? props.environmentId : null;
  const canRead = useAtomValue(workbench.readPermissionAtom(permEnv));

  const shouldQueryHealth = workbenchSupported && canRead;
  const healthQuery = useEnvironmentQuery(
    shouldQueryHealth
      ? workbench.getHarnessHealth({
          environmentId: props.environmentId,
          input: {
            projectId: props.projectId,
            cardId: props.card.cardId,
          },
        })
      : null,
  );

  const report =
    shouldQueryHealth &&
    healthQuery.data !== null &&
    Array.isArray(healthQuery.data.activeHumanGates)
      ? healthQuery.data
      : null;
  const allGates = collectCardBlastRadiusGates({
    card: props.card,
    diffPaths: props.diffPaths,
    harnessHealth: report,
  });
  const sensitivePathGates = allGates.filter((gate) => gate !== "delivery_ship");

  if (!workbenchSupported && sensitivePathGates.length === 0) {
    return null;
  }

  const displayedGates = workbenchSupported ? allGates : sensitivePathGates;
  const sensors = report !== null ? groupHarnessSensors(report) : null;
  const qualified = report !== null ? isAutomateModeQualified(report) : false;

  return (
    <div
      data-workbench-stage-strip={props.stage}
      className="flex flex-col gap-2 rounded-lg border bg-muted/20 px-3.5 py-2.5 text-xs"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-1.5">
          <ShieldCheckIcon className="size-3.5 text-muted-foreground" />
          <span className="font-medium text-foreground">
            <T>Harness readiness</T>
          </span>
          {report !== null ? (
            <>
              <Badge variant="outline" size="sm">
                <T>
                  Mode: <Var>{autonomyModeLabel(report.autonomyMode, messages)}</Var>
                </T>
              </Badge>
              <Badge
                variant={report.canary.state === "healthy" ? "success" : "secondary"}
                size="sm"
              >
                <T>
                  Canary: <Var>{canaryStateLabel(report.canary.state, messages)}</Var>
                </T>
              </Badge>
              <Badge variant={qualified ? "success" : "outline"} size="sm">
                {qualified ? <T>Runtime qualified</T> : <T>Runtime unverified</T>}
              </Badge>
            </>
          ) : null}
        </div>

        {sensors !== null ? (
          <div className="flex flex-wrap items-center gap-1.5">
            <Badge variant={sensors.computationalFailed > 0 ? "error" : "outline"} size="sm">
              <T>
                Computational: <Var>{sensors.computationalPassed}</Var>/
                <Var>{sensors.computationalTotal}</Var>
              </T>
            </Badge>
            <Badge variant={sensors.inferentialFailed > 0 ? "warning" : "outline"} size="sm">
              <T>
                Inferential: <Var>{sensors.inferentialPassed}</Var>/
                <Var>{sensors.inferentialTotal}</Var>
              </T>
            </Badge>
          </div>
        ) : null}
      </div>

      {displayedGates.length > 0 ? (
        <div className="flex flex-wrap items-center gap-1.5 border-t pt-2">
          <ShieldAlertIcon className="size-3.5 text-warning-foreground" />
          <span className="font-medium text-foreground">
            <T>Blast-radius human gates:</T>
          </span>
          {displayedGates.map((gate) => (
            <Badge key={gate} variant={humanGateBadgeTone(gate)} size="sm">
              {humanGateCategoryLabel(gate, messages)}
            </Badge>
          ))}
        </div>
      ) : null}
    </div>
  );
}
