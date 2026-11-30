import type { WorkflowDecisionFollowupRecord } from "@legioncode/contracts";
import { T } from "gt-react-native";
import { View } from "react-native";

import { AppText as Text } from "../../components/ui/AppText";

export function WorkflowDecisionFollowupSummary(props: {
  readonly record: WorkflowDecisionFollowupRecord;
}) {
  const { content } = props.record;
  return (
    <View className="gap-1 rounded-xl bg-subtle p-2">
      <Text textRole="label">
        <T>Uncertainty and follow-up</T>
      </Text>
      <Text textRole="caption">
        {content.kind === "uncertain" ? (
          <T>Uncertain</T>
        ) : content.kind === "investigation" ? (
          <T>Investigation</T>
        ) : (
          <T>Deferred</T>
        )}
      </Text>
      <Text textRole="caption">
        <T>Accountable owner</T>: {content.owner}
      </Text>
      <Text textRole="caption">
        <T>Revisit condition</T>: {content.revisitWhen}
      </Text>
      <Text textRole="caption">
        <T>Affected work</T>: {content.affectedWork.join(" · ")}
      </Text>
      {content.investigation ? (
        <>
          <Text textRole="caption">
            <T>Investigation question</T>: {content.investigation.question}
          </Text>
          <Text textRole="caption">
            <T>Investigation method</T>: {content.investigation.method}
          </Text>
          <Text textRole="caption">
            <T>Expected observation</T>: {content.investigation.expectedObservation}
          </Text>
          <Text textRole="caption">
            <T>Decision criterion</T>: {content.investigation.decisionCriterion}
          </Text>
          {content.investigation.outcome ? (
            <>
              <Text textRole="caption">
                <T>Recorded investigation observation</T>:{" "}
                {content.investigation.outcome.observation}
              </Text>
              <Text textRole="caption">
                <T>Observation limitations</T>: {content.investigation.outcome.limitations}
              </Text>
              <Text textRole="caption">
                <T>Evidence references</T>: {content.investigation.outcome.evidenceRefs.join(" · ")}
              </Text>
            </>
          ) : null}
        </>
      ) : null}
      <Text textRole="caption">
        <T>Recorded by</T>: {props.record.recordedBy} · {props.record.recordedAt} ·{" "}
        <T>Card revision</T> {props.record.cardRevision}
      </Text>
    </View>
  );
}
