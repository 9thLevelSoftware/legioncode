import type { ProductDesignContent } from "@legioncode/contracts";
import { T } from "gt-react-native";
import { View } from "react-native";
import { AppText as Text } from "../../components/ui/AppText";

type Artifact = ProductDesignContent["artifacts"][number];

export function WorkflowBoardDesignDependencies(props: {
  readonly artifact: Artifact;
  readonly artifacts: ProductDesignContent["artifacts"];
}) {
  const dependencies = props.artifact.dependsOnArtifactIds ?? [];
  if (dependencies.length === 0) return null;
  return (
    <View className="gap-1">
      <Text textRole="caption">
        <T>Artifact dependencies</T>
      </Text>
      {[...new Set(dependencies)].map((id) => {
        const target = props.artifacts.find(
          (artifact) => artifact.id === id && artifact.id !== props.artifact.id,
        );
        return (
          <View key={id} className="gap-1">
            <Text textRole="caption" selectable>
              {target?.title ? `${target.title} · ${id}` : id}
            </Text>
            {!target ? (
              <Text textRole="caption">
                <T>Unavailable dependency</T>
              </Text>
            ) : null}
          </View>
        );
      })}
    </View>
  );
}
