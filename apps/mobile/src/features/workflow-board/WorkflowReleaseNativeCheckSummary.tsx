import type { ProductReleaseNativeCheckReceipt } from "@legioncode/contracts";
import { T, useGT } from "gt-react-native";
import { useState } from "react";
import { View } from "react-native";

import { AppText as Text } from "../../components/ui/AppText";
import { Button } from "../../components/ui/Button";

export function WorkflowReleaseNativeCheckSummary(props: {
  readonly receipts: readonly ProductReleaseNativeCheckReceipt[];
}) {
  const gt = useGT();
  const [open, setOpen] = useState(false);
  if (props.receipts.length === 0) return null;
  return (
    <View className="gap-2">
      <Button
        size="compact"
        tone="secondary"
        label={open ? gt("Hide release Check evidence") : gt("Inspect release Check evidence")}
        onPress={() => setOpen(!open)}
      />
      {open
        ? props.receipts.map((receipt) => (
            <View key={receipt.receiptId} className="gap-1 rounded-xl bg-subtle p-3">
              <Text textRole="label">
                <T>Native release check</T> · {receipt.criterionId}
              </Text>
              <Text textRole="caption" selectable>
                {receipt.result === "passed"
                  ? gt("Passed")
                  : receipt.result === "failed"
                    ? gt("Failed")
                    : receipt.result === "error"
                      ? gt("Procedure error")
                      : receipt.result === "inconclusive"
                        ? gt("Inconclusive")
                        : receipt.phase === "settled"
                          ? gt("Unavailable")
                          : gt("Check outcome unrecorded")}
                {" · "}
                {receipt.receiptId}
              </Text>
              <Text textRole="caption" selectable>
                {receipt.sourceIdentity} · {receipt.runnerDigest}
              </Text>
              <Text textRole="footnote">{receipt.limitations}</Text>
            </View>
          ))
        : null}
    </View>
  );
}
