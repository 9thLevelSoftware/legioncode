import type {
  WorkflowBoardPreparationArtifact,
  WorkflowBoardPreparationObligations,
} from "@legioncode/contracts";
import { T, Var, useGT } from "gt-react-native";
import { useState } from "react";
import { View } from "react-native";

import { AppText as Text } from "../../components/ui/AppText";
import { Button } from "../../components/ui/Button";

export function WorkflowPreparationInspect(props: {
  readonly obligations?: WorkflowBoardPreparationObligations;
  readonly artifacts: readonly WorkflowBoardPreparationArtifact[];
}) {
  const gt = useGT();
  const [visible, setVisible] = useState(false);
  const [selectedArtifact, setSelectedArtifact] = useState<string | null>(null);
  return (
    <View className="gap-2 rounded-2xl border border-border bg-card p-4">
      <Button
        label={visible ? gt("Hide preparation details") : gt("Inspect preparation details")}
        tone="text"
        size="compact"
        onPress={() => setVisible(!visible)}
      />
      {visible ? (
        <>
          {props.obligations?.stageDecisions.map((entry) => (
            <View key={entry.stage} className="gap-1 border-b border-border pb-2">
              <Text textRole="footnote" className="text-foreground">
                {entry.stage} ·{" "}
                {entry.decision === "required" ? gt("Required") : gt("Not applicable")}
              </Text>
              {entry.rationale ? (
                <Text textRole="caption" selectable>
                  {entry.rationale}
                </Text>
              ) : null}
              {entry.evidenceRefs.length > 0 ? (
                <Text textRole="caption" className="text-foreground-muted" selectable>
                  {entry.evidenceRefs.join(" · ")}
                </Text>
              ) : null}
            </View>
          ))}
          {props.obligations?.unresolvedDecisionIds.length ? (
            <Text textRole="caption" className="text-foreground-muted" selectable>
              <T>
                Unresolved decisions:{" "}
                <Var>{props.obligations.unresolvedDecisionIds.join(" · ")}</Var>
              </T>
            </Text>
          ) : null}
          {props.artifacts.map((artifact) => (
            <View key={artifact.id} className="gap-1">
              <Button
                label={artifact.path}
                size="compact"
                tone="text"
                onPress={() =>
                  setSelectedArtifact(selectedArtifact === artifact.id ? null : artifact.id)
                }
              />
              {selectedArtifact === artifact.id ? (
                <View className="gap-1 rounded-xl bg-subtle p-3">
                  <Text textRole="caption" selectable>
                    {artifact.stage} · {artifact.id} · {artifact.version}
                  </Text>
                  <Text textRole="caption" className="text-foreground-muted" selectable>
                    {artifact.digest}
                  </Text>
                  {Object.entries(artifact.fields).map(([field, value]) => (
                    <Text key={field} textRole="caption" selectable>
                      {field} · {value}
                    </Text>
                  ))}
                  {artifact.inputs.map((input) => (
                    <Text
                      key={input.path}
                      textRole="caption"
                      className="text-foreground-muted"
                      selectable
                    >
                      {input.path} · {input.digest}
                      {input.producer
                        ? ` · ${input.producer.artifactId} · ${input.producer.version}`
                        : ""}
                    </Text>
                  ))}
                </View>
              ) : null}
            </View>
          ))}
        </>
      ) : null}
    </View>
  );
}
