import {
  workflowBoardAssuranceControlLabel,
  workflowBoardAssuranceLevelLabel,
} from "@legioncode/client-runtime/workflow-board";
import type { WorkflowBoardEffectiveAssurance } from "@legioncode/contracts";
import { T, useGT, useMessages } from "gt-react-native";
import { useState } from "react";
import { View } from "react-native";

import { AppText as Text } from "../../components/ui/AppText";
import { Button } from "../../components/ui/Button";

export function WorkflowAssuranceProfiles(props: {
  readonly profiles: readonly WorkflowBoardEffectiveAssurance[];
}) {
  const gt = useGT();
  const messages = useMessages();
  const [expanded, setExpanded] = useState(false);
  if (props.profiles.length === 0) return null;
  return (
    <View className="gap-2">
      <Button
        label={gt("Effective execution assurance")}
        size="compact"
        tone="secondary"
        onPress={() => setExpanded(!expanded)}
      />
      {expanded
        ? props.profiles.map((profile) => (
            <View
              key={`${profile.stage}:${profile.assessment}:${profile.route}:${profile.providerInstanceId ?? "host"}`}
              className="gap-2 rounded-xl bg-subtle p-3"
            >
              <Text textRole="label">
                {profile.stage === "execute"
                  ? gt("Execute")
                  : profile.stage === "review"
                    ? gt("Review")
                    : gt("Check")}{" "}
                ·{" "}
                {profile.assessment === "resolvedLaunch"
                  ? gt("Resolved launch assessment")
                  : gt("Current route diagnostic")}
              </Text>
              {profile.assessment === "currentRoute" ? (
                <Text textRole="caption">
                  <T>This diagnostic describes the current route.</T>
                </Text>
              ) : null}
              <Text textRole="caption">
                {profile.route === "nativeCheck"
                  ? gt("Native check route")
                  : gt("Provider stage route")}{" "}
                · <T>Profile version</T> {profile.profileVersion}
              </Text>
              <Text textRole="caption">
                {[
                  profile.providerInstanceId,
                  profile.providerVersion,
                  profile.runtimeMode,
                  profile.interactionMode,
                ]
                  .filter(Boolean)
                  .join(" · ")}
              </Text>
              {profile.controls.map((control) => (
                <View key={control.control} className="gap-1">
                  <Text textRole="label">
                    {workflowBoardAssuranceControlLabel(control.control, messages)} ·{" "}
                    {workflowBoardAssuranceLevelLabel(control.assurance, messages)}
                  </Text>
                  <Text textRole="caption">{control.scope}</Text>
                  {[...new Set(control.limitations)].map((limitation) => (
                    <Text key={limitation} textRole="caption">
                      {limitation}
                    </Text>
                  ))}
                </View>
              ))}
              {profile.limitations.length ? (
                <View className="gap-1">
                  <Text textRole="label">
                    <T>Route limitations</T>
                  </Text>
                  {[...new Set(profile.limitations)].map((limitation) => (
                    <Text key={limitation} textRole="caption">
                      {limitation}
                    </Text>
                  ))}
                </View>
              ) : null}
            </View>
          ))
        : null}
    </View>
  );
}
