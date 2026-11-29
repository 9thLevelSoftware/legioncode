import {
  workflowBoardAssuranceControlLabel,
  workflowBoardAssuranceLevelLabel,
} from "@legioncode/client-runtime/workflow-board";
import type { WorkflowBoardEffectiveAssurance } from "@legioncode/contracts";
import { T, useMessages } from "gt-react";

import { Badge } from "../ui/badge";

export function WorkflowBoardAssuranceProfiles(props: {
  readonly profiles: readonly WorkflowBoardEffectiveAssurance[];
}) {
  const messages = useMessages();
  if (props.profiles.length === 0) return null;
  return (
    <details className="grid gap-3 rounded-lg border p-4 text-xs">
      <summary className="cursor-pointer font-medium">
        <T>Effective execution assurance</T>
      </summary>
      <div className="grid gap-3 pt-3">
        {props.profiles.map((profile) => (
          <section
            key={`${profile.stage}:${profile.assessment}:${profile.route}:${profile.providerInstanceId ?? "host"}`}
            className="grid min-w-0 gap-2 rounded-md border p-3"
          >
            <h4 className="font-semibold">
              {profile.stage === "execute" ? (
                <T>Execute</T>
              ) : profile.stage === "review" ? (
                <T>Review</T>
              ) : (
                <T>Check</T>
              )}{" "}
              ·{" "}
              {profile.assessment === "resolvedLaunch" ? (
                <T>Resolved launch assessment</T>
              ) : (
                <T>Current route diagnostic</T>
              )}
            </h4>
            {profile.assessment === "currentRoute" ? (
              <p className="text-muted-foreground">
                <T>This diagnostic describes the current route.</T>
              </p>
            ) : null}
            <p className="break-words text-muted-foreground">
              {profile.route === "nativeCheck" ? (
                <T>Native check route</T>
              ) : (
                <T>Provider stage route</T>
              )}{" "}
              · <T>Profile version</T> {profile.profileVersion}
            </p>
            <p className="break-all font-mono text-muted-foreground">
              {[
                profile.providerInstanceId,
                profile.providerVersion,
                profile.runtimeMode,
                profile.interactionMode,
              ]
                .filter(Boolean)
                .join(" · ")}
            </p>
            <ul className="grid gap-2">
              {profile.controls.map((control) => (
                <li key={control.control} className="grid gap-1 border-t pt-2">
                  <div className="flex flex-wrap items-center gap-2">
                    <span className="font-medium">
                      {workflowBoardAssuranceControlLabel(control.control, messages)}
                    </span>
                    <Badge
                      size="sm"
                      variant={
                        control.assurance === "unsupported" || control.assurance === "unknown"
                          ? "warning"
                          : "outline"
                      }
                    >
                      {workflowBoardAssuranceLevelLabel(control.assurance, messages)}
                    </Badge>
                  </div>
                  <p className="whitespace-pre-wrap break-words">{control.scope}</p>
                  {control.limitations.length ? (
                    <ul className="list-disc break-words ps-4 text-muted-foreground">
                      {[...new Set(control.limitations)].map((limitation) => (
                        <li key={limitation}>{limitation}</li>
                      ))}
                    </ul>
                  ) : null}
                </li>
              ))}
            </ul>
            {profile.limitations.length ? (
              <div>
                <h5 className="font-medium">
                  <T>Route limitations</T>
                </h5>
                <ul className="list-disc break-words ps-4 text-muted-foreground">
                  {[...new Set(profile.limitations)].map((limitation) => (
                    <li key={limitation}>{limitation}</li>
                  ))}
                </ul>
              </div>
            ) : null}
          </section>
        ))}
      </div>
    </details>
  );
}
