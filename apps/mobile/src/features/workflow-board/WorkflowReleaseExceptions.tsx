import type {
  ProductReleaseCandidate,
  ProductReleaseDeliveryOperation,
} from "@legioncode/contracts";
import { T, useGT } from "gt-react-native";
import { useState } from "react";
import { View } from "react-native";

import { AppText as Text } from "../../components/ui/AppText";
import { Button } from "../../components/ui/Button";

export function WorkflowReleaseExceptions(props: {
  readonly candidate: ProductReleaseCandidate | null;
  readonly operations: readonly ProductReleaseDeliveryOperation[];
}) {
  const gt = useGT();
  const [expanded, setExpanded] = useState(false);
  const records = props.candidate?.releaseExceptions ?? [];
  const delivered = props.operations.filter(
    (operation) => operation.status === "delivered" && (operation.exceptionIds?.length ?? 0) > 0,
  );
  if (!records.length && !delivered.length) return null;
  return (
    <View className="gap-2 pt-2">
      {delivered
        .filter((operation) => operation.candidateId === props.candidate?.candidateId)
        .map((operation) => (
          <Text key={operation.operationId} textRole="label">
            <T>Delivered with exceptions</T>: {operation.operation}
          </Text>
        ))}
      <Button
        label={gt("Delivery exceptions")}
        tone="secondary"
        size="compact"
        onPress={() => setExpanded(!expanded)}
      />
      {expanded ? (
        <View className="gap-3">
          <Text textRole="caption">
            <T>Delivery permission and strict verification are separate.</T>
          </Text>
          {records.map((record) => (
            <View key={record.exceptionId} className="gap-1 rounded-xl bg-subtle p-3">
              <Text textRole="label">
                {record.requirementId} · {record.criterionId} ·{" "}
                {record.revokedAt ? gt("Revoked exception") : gt("Active exception")}
              </Text>
              <Text textRole="caption">
                <T>Exception identity</T>: {record.exceptionId} · {record.digest}
              </Text>
              <Text textRole="caption">
                <T>Candidate identity</T>: {record.candidateId} · {record.candidateDigest}
              </Text>
              <Text textRole="caption">
                <T>Product baseline</T>: {record.baselineId} · {record.baselineDigest}
              </Text>
              <Text textRole="caption">
                <T>Manual delivery operation</T>: {record.operation}
              </Text>
              <Text textRole="caption">
                <T>Reason</T>: {record.reason}
              </Text>
              <Text textRole="caption">
                <T>Consequences</T>: {record.consequences}
              </Text>
              <Text textRole="caption">
                <T>Accountable owner</T>: {record.owner}
              </Text>
              <Text textRole="caption">
                <T>Revisit condition</T>: {record.revisitCondition}
              </Text>
              {record.compensatingMeasures ? (
                <Text textRole="caption">
                  <T>Compensating measures</T>: {record.compensatingMeasures}
                </Text>
              ) : null}
              <Text textRole="caption">
                <T>Authorized by</T>: {record.authorizedBy} · {record.authorizedSession} ·{" "}
                {record.authorizedAt}
              </Text>
              {record.revokedAt ? (
                <Text textRole="caption">
                  <T>Revoked by</T>: {record.revokedBy} · {record.revokedSession} ·{" "}
                  {record.revokedAt}
                </Text>
              ) : null}
            </View>
          ))}
          {delivered.map((operation) => (
            <View key={operation.operationId} className="gap-1">
              <Text textRole="label">
                <T>Delivered with exceptions</T>: {operation.operation}
              </Text>
              <Text textRole="caption">
                {operation.operationId} · {operation.candidateId} ·{" "}
                {operation.exceptionIds?.join(" · ")}
              </Text>
            </View>
          ))}
        </View>
      ) : null}
    </View>
  );
}
