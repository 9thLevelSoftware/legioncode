import { runWithCleanup } from "../../lib/runWithCleanup";
import { useAtomValue } from "@effect/atom-react";
import { workflowBoardErrorMessage } from "@legioncode/client-runtime/workflow-board";
import type {
  EnvironmentId,
  ProjectId,
  WorkflowCardDetail,
  WorkflowBoardReviewRemediationObligation,
  WorkflowBoardReviewRemediationSnapshot,
  WorkflowBoardQualifyReviewFindingInput,
} from "@legioncode/contracts";
import * as Cause from "effect/Cause";
import { T, useGT, useMessages } from "gt-react-native";
import { useRef, useState } from "react";
import { View } from "react-native";
import { AppText as Text, AppTextInput } from "../../components/ui/AppText";
import { Button } from "../../components/ui/Button";
import { Chip } from "../../components/ui/Chip";
import { Notice } from "../../components/ui/Notice";
import { uuidv4 } from "../../lib/uuid";
import { useAtomCommand } from "../../state/use-atom-command";
import { workflowBoard } from "../../state/workflowBoard";

type Disposition = WorkflowBoardQualifyReviewFindingInput["disposition"];
const dispositions = ["fixed", "dismiss", "acceptRisk", "defer"] as const;
export function remediationDispositionLabel(value: Disposition, gt: ReturnType<typeof useGT>) {
  switch (value) {
    case "fixed":
      return gt("Demonstrated fixed");
    case "dismiss":
      return gt("Dismiss");
    case "acceptRisk":
      return gt("Accept risk");
    case "defer":
      return gt("Defer");
  }
}
export function WorkflowCardReviewRemediationForm(props: {
  readonly environmentId: EnvironmentId;
  readonly projectId: ProjectId;
  readonly card: WorkflowCardDetail;
  readonly snapshot: WorkflowBoardReviewRemediationSnapshot;
  readonly obligation: WorkflowBoardReviewRemediationObligation;
  readonly current: boolean;
  readonly onRefresh: () => void;
}) {
  const gt = useGT();
  const messages = useMessages();
  const permitted = useAtomValue(
    workflowBoard.qualifyReviewFinding.permissionAtom(props.environmentId),
  );
  const qualify = useAtomCommand(workflowBoard.qualifyReviewFinding, {
    label: "workflow board qualify review finding",
    reportFailure: false,
  });
  const [disposition, setDisposition] = useState<Disposition | null>(null);
  const [reason, setReason] = useState("");
  const [scope, setScope] = useState("");
  const [owner, setOwner] = useState("");
  const [review, setReview] = useState<string | null>(null);
  const [checks, setChecks] = useState<readonly string[]>([]);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const submitted = useRef(false);
  const card = props.card;
  const snapshot = card.shipReadiness?.productSnapshotDigest;
  const report = card.reviewReport;
  const eligibleReview =
    report &&
    report.reviewId !== props.obligation.originReviewId &&
    report.status === "completed" &&
    report.verdict === "pass" &&
    report.stageRunId &&
    report.threadId &&
    snapshot &&
    report.productSnapshotDigest === snapshot &&
    !report.staleReason
      ? report
      : null;
  const eligibleChecks = (card.checkReceipts ?? []).filter(
    (receipt) =>
      receipt.id &&
      receipt.status === "passed" &&
      receipt.exitCode === 0 &&
      snapshot &&
      receipt.productSnapshotDigest === snapshot &&
      !receipt.staleReason &&
      receipt.specDigest !== null &&
      receipt.specDigest !== undefined &&
      receipt.specDigest === card.spec.specDigest &&
      receipt.planDigest !== null &&
      receipt.planDigest !== undefined &&
      receipt.planDigest === card.plan?.planDigest &&
      receipt.ownerTaskId &&
      card.plan?.checks.some(
        (check) =>
          check.id === receipt.checkId &&
          check.ownerTaskId === receipt.ownerTaskId &&
          JSON.stringify(check.argv) === JSON.stringify(receipt.argv),
      ) &&
      (card.plan?.tasks ?? card.tasks).some(
        (task) =>
          task.taskId === receipt.ownerTaskId &&
          task.verificationCommands?.some(
            (argv) => JSON.stringify(argv) === JSON.stringify(receipt.argv),
          ),
      ),
  );
  const selectedChecks = checks.filter((id) => eligibleChecks.some((receipt) => receipt.id === id));
  const selectedReview = eligibleReview?.reviewId === review ? review : null;
  const current =
    permitted &&
    props.current &&
    props.snapshot.cardRevision === card.revision &&
    card.projectId === props.projectId &&
    card.status !== "completed" &&
    card.status !== "paused" &&
    card.deliveryStatus !== "shipped";
  const valid =
    current &&
    disposition !== null &&
    reason.trim() !== "" &&
    scope.trim() !== "" &&
    (disposition !== "defer" || owner.trim() !== "") &&
    (disposition !== "fixed" ||
      (selectedReview !== null && selectedChecks.length > 0 && selectedChecks.length <= 32));
  async function submit() {
    if (!valid || !disposition || pending || submitted.current) return;
    submitted.current = true;
    setPending(true);
    setError(null);
    return runWithCleanup(
      async () => {
        const result = await qualify({
          environmentId: props.environmentId,
          input: {
            projectId: props.projectId,
            cardId: card.cardId,
            expectedRevision: card.revision,
            commandId: uuidv4(),
            expectedSubjectDigest: props.snapshot.subjectDigest,
            findingId: props.obligation.findingId,
            disposition,
            reason: reason.trim(),
            scope: scope.trim(),
            owner: disposition === "defer" ? owner.trim() : null,
            verificationReviewId: disposition === "fixed" ? selectedReview : null,
            checkReceiptIds: disposition === "fixed" ? selectedChecks : [],
          },
        });
        if (result._tag === "Failure")
          setError(
            workflowBoardErrorMessage(Cause.squash(result.cause), messages) ??
              gt("Could not qualify this finding. Refresh remediation before trying again."),
          );
        props.onRefresh();
      },
      () => {
        submitted.current = false;
        setPending(false);
      },
    );
  }
  if (!permitted) return null;
  return (
    <View className="gap-2">
      <View className="flex-row flex-wrap gap-1.5">
        {dispositions.map((value) => (
          <Chip
            key={value}
            size="small"
            label={remediationDispositionLabel(value, gt)}
            selected={disposition === value}
            disabled={!current || pending}
            onPress={() => setDisposition(value)}
          />
        ))}
      </View>
      {disposition ? (
        <>
          <AppTextInput
            accessibilityLabel={gt("Remediation reason")}
            placeholder={gt("Remediation reason")}
            value={reason}
            onChangeText={setReason}
            editable={current && !pending}
          />
          <AppTextInput
            accessibilityLabel={gt("Remediation scope")}
            placeholder={gt("Remediation scope")}
            value={scope}
            onChangeText={setScope}
            editable={current && !pending}
          />
          {disposition === "defer" ? (
            <>
              <AppTextInput
                accessibilityLabel={gt("Remediation owner")}
                placeholder={gt("Remediation owner")}
                value={owner}
                onChangeText={setOwner}
                editable={current && !pending}
              />
              <Text textRole="footnote">
                <T>Deferral records ownership and scope but remains blocking.</T>
              </Text>
            </>
          ) : null}
          {disposition === "fixed" ? (
            <>
              <Text textRole="footnote">
                <T>
                  Select a subsequent current Review and one or more task Checks. Native validation
                  determines whether they demonstrate the fix.
                </T>
              </Text>
              {eligibleReview ? (
                <Chip
                  label={gt("Verification Review {reviewId}", {
                    reviewId: eligibleReview.reviewId,
                  })}
                  selected={selectedReview !== null}
                  disabled={!current || pending}
                  onPress={() => setReview(selectedReview ? null : eligibleReview.reviewId)}
                />
              ) : null}
              {eligibleChecks.map((receipt) => (
                <Chip
                  key={receipt.id}
                  label={gt("Check receipt {receiptId}", { receiptId: receipt.id! })}
                  selected={selectedChecks.includes(receipt.id!)}
                  disabled={!current || pending}
                  onPress={() =>
                    setChecks(
                      selectedChecks.includes(receipt.id!)
                        ? selectedChecks.filter((id) => id !== receipt.id)
                        : [...selectedChecks, receipt.id!],
                    )
                  }
                />
              ))}
              {!eligibleReview || eligibleChecks.length === 0 ? (
                <Text textRole="footnote">
                  <T>
                    No current verification evidence is available. Run a new Review or Check from
                    the owning card.
                  </T>
                </Text>
              ) : null}
            </>
          ) : null}
          <Button
            label={gt("Qualify finding")}
            size="compact"
            tone="secondary"
            disabled={!valid || pending}
            loading={pending}
            onPress={() => void submit()}
          />
        </>
      ) : null}
      {error ? <Notice tone="danger" message={error} /> : null}
    </View>
  );
}
