import { useAtomValue } from "@effect/atom-react";
import type { EnvironmentId, ProjectId, ThreadId, WorkflowCardDetail } from "@legioncode/contracts";
import { T, useGT } from "gt-react-native";
import { useState } from "react";
import { View } from "react-native";
import { AppText as Text } from "../../components/ui/AppText";
import { Button } from "../../components/ui/Button";
import { Notice } from "../../components/ui/Notice";
import {
  remediationDispositionLabel,
  WorkflowCardReviewRemediationForm,
} from "./WorkflowCardReviewRemediationForm";
import { useEnvironmentQuery } from "../../state/query";
import { workflowBoard } from "../../state/workflowBoard";

export function WorkflowCardReviewRemediation(props: {
  readonly environmentId: EnvironmentId;
  readonly projectId: ProjectId;
  readonly card: WorkflowCardDetail;
  readonly canOpenThread: boolean;
  readonly onOpenThread: (threadId: ThreadId) => void;
}) {
  const gt = useGT();
  const canRead = useAtomValue(
    workflowBoard.reviewRemediationReadPermissionAtom(props.environmentId),
  );
  const [opened, setOpened] = useState(false);
  const inScope = props.card.projectId === props.projectId;
  const query = useEnvironmentQuery(
    opened && canRead && inScope
      ? workflowBoard.reviewRemediation({
          environmentId: props.environmentId,
          input: { projectId: props.projectId, cardId: props.card.cardId },
        })
      : null,
  );
  const snapshot = canRead && inScope && query.failure === null ? query.data : null;
  return (
    <View className="gap-3 rounded-2xl border border-border bg-card p-4">
      <Text textRole="headline">
        <T>Review remediation</T>
      </Text>
      <Text textRole="footnote">
        <T>
          Original findings remain blocking until current native evidence demonstrates a fix or an
          authorized dismissal or risk acceptance applies. Deferral remains blocking.
        </T>
      </Text>
      <Button
        label={opened ? gt("Refresh remediation") : gt("Inspect remediation")}
        tone="secondary"
        size="compact"
        disabled={!canRead || !inScope || query.isPending}
        onPress={() => {
          if (opened) query.refresh();
          else setOpened(true);
        }}
      />
      {opened && canRead && query.error ? <Notice tone="danger" message={query.error} /> : null}
      {query.isPending ? (
        <Text textRole="footnote">
          <T>Loading remediation obligations…</T>
        </Text>
      ) : null}
      {snapshot ? (
        <View className="gap-2">
          {snapshot.cardRevision !== props.card.revision ? (
            <Notice
              tone="default"
              message={gt("The card changed. Refresh remediation before qualifying a finding.")}
            />
          ) : null}
          <Text textRole="caption" selectable>
            {snapshot.cardRevision} · {snapshot.subjectDigest}
          </Text>
          {snapshot.obligations.length === 0 ? (
            <Text textRole="footnote">
              <T>No native remediation obligations recorded.</T>
            </Text>
          ) : null}
          {snapshot.obligations.map((obligation) => {
            const report = props.card.reviewReport;
            const originalThread =
              report?.reviewId === obligation.originReviewId ? report.threadId : null;
            return (
              <View key={obligation.findingId} className="gap-1 rounded-xl bg-subtle p-3">
                <Text textRole="label" selectable>
                  {obligation.findingId} ·{" "}
                  {obligation.status === "qualified"
                    ? gt("Current remediation qualified")
                    : obligation.status === "recoveryPending"
                      ? gt("Finding recovery requires explicit qualification")
                      : gt("Finding remediation remains pending")}
                </Text>
                {obligation.summary ? <Text textRole="footnote">{obligation.summary}</Text> : null}
                {obligation.severity ? <Text textRole="caption">{obligation.severity}</Text> : null}
                <Text textRole="caption">
                  <T>Original Review identity</T>
                </Text>
                <Text textRole="caption" selectable>
                  {obligation.originReviewId} · {obligation.originFindingDigest}
                </Text>
                {obligation.reason ? <Text textRole="footnote">{obligation.reason}</Text> : null}
                {props.canOpenThread && originalThread ? (
                  <Button
                    label={gt("Open original Review thread")}
                    size="compact"
                    tone="secondary"
                    onPress={() => {
                      if (
                        props.card.projectId === props.projectId &&
                        props.card.reviewReport?.reviewId === obligation.originReviewId &&
                        props.card.reviewReport.threadId === originalThread
                      )
                        props.onOpenThread(originalThread);
                    }}
                  />
                ) : null}
                {!originalThread ? (
                  <Text textRole="footnote">
                    <T>
                      The original Review thread is not linked in this card. Inspect its historical
                      identity on web or desktop.
                    </T>
                  </Text>
                ) : null}
                <WorkflowCardReviewRemediationForm
                  key={JSON.stringify([
                    props.environmentId,
                    props.projectId,
                    props.card.cardId,
                    snapshot.cardRevision,
                    snapshot.subjectDigest,
                    obligation.findingId,
                  ])}
                  environmentId={props.environmentId}
                  projectId={props.projectId}
                  card={props.card}
                  snapshot={snapshot}
                  obligation={obligation}
                  current={
                    query.isSuccess &&
                    !query.isPending &&
                    snapshot.cardRevision === props.card.revision
                  }
                  onRefresh={query.refresh}
                />
                {obligation.qualification ? (
                  <View className="gap-1">
                    <Text textRole="caption">
                      <T>Recorded qualification</T>
                    </Text>
                    <Text textRole="caption" selectable>
                      {obligation.qualification.qualificationId} ·{" "}
                      {obligation.qualification.qualificationDigest} ·{" "}
                      {remediationDispositionLabel(obligation.qualification.disposition, gt)}
                    </Text>
                    <Text textRole="footnote">{obligation.qualification.reason}</Text>
                    <Text textRole="caption" selectable>
                      {obligation.qualification.scope}
                      {obligation.qualification.owner ? ` · ${obligation.qualification.owner}` : ""}
                    </Text>
                    {obligation.qualification.verificationReviewId ? (
                      <Text textRole="caption" selectable>
                        {obligation.qualification.verificationReviewId}
                      </Text>
                    ) : null}
                    {obligation.qualification.checkReceiptIds.map((id) => (
                      <Text key={id} textRole="caption" selectable>
                        {id}
                      </Text>
                    ))}
                    <Text textRole="caption" selectable>
                      {obligation.qualification.qualifiedBy} ·{" "}
                      {obligation.qualification.qualifiedAt}
                    </Text>
                  </View>
                ) : null}
              </View>
            );
          })}
        </View>
      ) : null}
    </View>
  );
}
