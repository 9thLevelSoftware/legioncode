import { T, useGT } from "gt-react-native";
import { useMemo, useState } from "react";
import { Pressable, ScrollView, View } from "react-native";
import Svg, { Path } from "react-native-svg";
import { AppText as Text } from "../../components/ui/AppText";
import { Button } from "../../components/ui/Button";
import { layoutMobileMap, type MobileMapNode, type MobileMapEdge } from "./mobileStageMap.logic";

export function MobileStageMap(props: {
  readonly nodes: readonly MobileMapNode[];
  readonly edges: readonly MobileMapEdge[];
  readonly selectedId: string | null;
  readonly onSelect: (id: string) => void;
  readonly label: string;
}) {
  const gt = useGT();
  const [zoom, setZoom] = useState(1);
  const layout = useMemo(
    () => layoutMobileMap(props.nodes, props.edges),
    [props.nodes, props.edges],
  );
  const byId = new Map(layout.nodes.map((node) => [node.id, node]));
  return (
    <View className="gap-3">
      <View className="flex-row items-center justify-between gap-2">
        <Text textRole="headline">{props.label}</Text>
        <View className="flex-row gap-1">
          <Button
            label="−"
            accessibilityLabel={gt("Zoom out")}
            size="compact"
            tone="text"
            disabled={zoom <= 0.5}
            onPress={() => setZoom(Math.max(0.5, zoom - 0.25))}
          />
          <Button
            label={gt("Reset")}
            accessibilityLabel={gt("Reset map zoom")}
            size="compact"
            tone="text"
            onPress={() => setZoom(1)}
          />
          <Button
            label="+"
            accessibilityLabel={gt("Zoom in")}
            size="compact"
            tone="text"
            disabled={zoom >= 1.5}
            onPress={() => setZoom(Math.min(1.5, zoom + 0.25))}
          />
        </View>
      </View>
      <Text textRole="caption" className="text-foreground-muted">
        <T>Drag to explore. Tap an item to focus its tools.</T>
      </Text>
      <View
        className="overflow-hidden rounded-2xl border border-border-subtle bg-grouped-card"
        style={{ height: 360 }}
      >
        <ScrollView horizontal nestedScrollEnabled showsHorizontalScrollIndicator>
          <ScrollView
            nestedScrollEnabled
            showsVerticalScrollIndicator
            style={{ width: layout.width * zoom }}
          >
            <View style={{ width: layout.width * zoom, height: layout.height * zoom }}>
              <Svg
                width={layout.width * zoom}
                height={layout.height * zoom}
                style={{ position: "absolute" }}
                accessibilityElementsHidden
              >
                {props.edges.map((edge) => {
                  const source = byId.get(edge.source);
                  const target = byId.get(edge.target);
                  if (!source || !target) return null;
                  const x1 = (source.x + 208) * zoom;
                  const y1 = (source.y + 44) * zoom;
                  const x2 = target.x * zoom;
                  const y2 = (target.y + 44) * zoom;
                  return (
                    <Path
                      key={edge.id ?? JSON.stringify([edge.source, edge.target, edge.kind])}
                      d={`M ${x1} ${y1} C ${x1 + 24 * zoom} ${y1} ${x2 - 24 * zoom} ${y2} ${x2} ${y2}`}
                      stroke="#64748b"
                      strokeWidth={1.5}
                      fill="none"
                    />
                  );
                })}
              </Svg>
              {layout.nodes.map((node) => (
                <Pressable
                  key={node.id}
                  accessibilityRole="button"
                  accessibilityLabel={node.label}
                  accessibilityState={{ selected: props.selectedId === node.id }}
                  onPress={() => props.onSelect(node.id)}
                  className={
                    props.selectedId === node.id
                      ? "absolute justify-center gap-1 rounded-xl border-2 border-primary bg-subtle p-3"
                      : "absolute justify-center gap-1 rounded-xl border border-border-subtle bg-grouped-card p-3"
                  }
                  style={{
                    left: node.x * zoom,
                    top: node.y * zoom,
                    width: 208 * zoom,
                    height: 88 * zoom,
                  }}
                >
                  <Text textRole="label" numberOfLines={2}>
                    {node.label}
                  </Text>
                  {zoom >= 0.75 && node.detail ? (
                    <Text textRole="caption" className="text-foreground-muted" numberOfLines={1}>
                      {node.detail}
                    </Text>
                  ) : null}
                  {zoom >= 1 && node.state ? (
                    <Text textRole="caption" className="text-primary-text" numberOfLines={1}>
                      {node.state}
                    </Text>
                  ) : null}
                </Pressable>
              ))}
            </View>
          </ScrollView>
        </ScrollView>
      </View>
    </View>
  );
}
