import type { ProductIntegrationRefReceipt } from "@legioncode/contracts";
import { T, useGT } from "gt-react-native";
import { View } from "react-native";
import { AppText as Text } from "../../components/ui/AppText";

export function integrationRefPhaseLabel(
  phase: ProductIntegrationRefReceipt["phase"],
  gt: ReturnType<typeof useGT>,
) {
  switch (phase) {
    case "claimed":
      return gt("Ref update claimed; outcome unknown");
    case "advanced":
      return gt("Integration ref advanced");
    case "refChanged":
      return gt("Ref changed before update");
    case "unavailable":
      return gt("Ref update unavailable");
    case "inDoubt":
      return gt("Ref update outcome unknown");
    case "reconciled":
      return gt("Integration ref claim reconciled");
  }
}

export function WorkflowBoardIntegrationRefReceiptDetails({
  receipt,
}: {
  readonly receipt: Omit<ProductIntegrationRefReceipt, "note"> & { readonly note?: string | null };
}) {
  const gt = useGT();
  const subject = receipt.subject;
  return (
    <View className="gap-1">
      <Text textRole="label">{integrationRefPhaseLabel(receipt.phase, gt)}</Text>
      <Text textRole="caption" selectable>
        {receipt.claimId} · {receipt.receiptDigest}
      </Text>
      <Text textRole="caption">
        <T>Receipt candidate</T>
      </Text>
      <Text textRole="footnote" selectable>
        {subject.authority.candidateId} · {subject.authority.candidateDigest}
      </Text>
      <Text textRole="caption">
        <T>Original target ref</T>
      </Text>
      <Text textRole="footnote" selectable>
        {subject.targetRef}
      </Text>
      <Text textRole="caption">
        <T>Expected current commit</T>
      </Text>
      <Text textRole="footnote" selectable>
        {subject.expectedOldCommit ?? gt("Ref does not exist")}
      </Text>
      <Text textRole="caption">
        <T>Desired commit</T>
      </Text>
      <Text textRole="footnote" selectable>
        {subject.desiredCommit}
      </Text>
      <Text textRole="caption">
        <T>Observed ref commit</T>
      </Text>
      <Text textRole="footnote" selectable>
        {receipt.observedCommit ?? gt("No commit observed")}
      </Text>
      <Text textRole="caption">
        <T>Original release authority</T>
      </Text>
      <Text textRole="caption" selectable>
        {subject.authority.releaseRevision} · {subject.authority.baselineId} ·{" "}
        {subject.authority.baselineDigest} · {subject.authority.evidenceDigest}
      </Text>
      <Text textRole="caption">
        <T>Repository and checkout identities</T>
      </Text>
      <Text textRole="caption" selectable>
        {subject.repositoryDigest} · {subject.checkoutDigest}
      </Text>
      <Text textRole="caption">
        <T>Source identity</T>
      </Text>
      <Text textRole="caption" selectable>
        {subject.sourceDigest}
      </Text>
      <Text textRole="caption">
        <T>Git runner identity</T>
      </Text>
      <Text textRole="caption" selectable>
        {subject.gitRunnerDigest}
      </Text>
      <Text textRole="caption" selectable>
        {receipt.claimedAt}
        {receipt.settledAt ? ` · ${receipt.settledAt}` : ""}
      </Text>
      {receipt.note ? (
        <Text textRole="footnote" selectable>
          {receipt.note}
        </Text>
      ) : null}
    </View>
  );
}
