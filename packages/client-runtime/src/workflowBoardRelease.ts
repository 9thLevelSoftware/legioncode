import type { ProductReleaseCandidate } from "@legioncode/contracts";

export function workflowBoardDeliveryExceptionIds(
  candidate: ProductReleaseCandidate,
  operation: string,
): readonly string[] | null {
  if (!candidate.baselineCurrent || !operation.trim()) return null;
  if (candidate.deliveryConstraintsReady === undefined)
    return candidate.preDeliveryReady ? [] : null;
  if (!candidate.deliveryConstraintsReady) return null;
  const ids: string[] = [];
  for (const criterion of candidate.content.criteria) {
    const access = candidate.accessDependencies?.find((row) => row.criterionId === criterion.id);
    if (!(criterion.accessSetup ? access?.status === "validated" : criterion.accessReady))
      return null;
    if (criterion.phase !== "preDelivery") continue;
    const verificationIndex = candidate.observations.findLastIndex(
      (row) => row.input.kind === "verification" && row.input.criterionId === criterion.id,
    );
    const verification = candidate.observations[verificationIndex]?.input;
    const accessIndex = candidate.observations.findLastIndex(
      (row) => row.input.kind === "accessValidation" && row.input.criterionId === criterion.id,
    );
    const verified =
      verification?.result === "passed" &&
      verification.boundary === "real" &&
      verification.procedure === criterion.procedure &&
      verification.artifactIdentity === candidate.content.artifactIdentity &&
      verification.sourceIdentity === candidate.content.sourceIdentity &&
      verification.destination === candidate.content.destination &&
      (!criterion.accessSetup || accessIndex < verificationIndex);
    if (verified) continue;
    if (
      criterion.subjectKind !== "requirement" ||
      !candidate.requiredExceptionCriterionIds?.includes(criterion.id)
    )
      return null;
    const matches = (candidate.releaseExceptions ?? []).filter(
      (record) =>
        !record.revokedAt &&
        record.operation === operation &&
        record.criterionId === criterion.id &&
        record.requirementId === criterion.subjectId &&
        record.candidateId === candidate.candidateId &&
        record.candidateDigest === candidate.digest &&
        record.baselineId === candidate.baselineId &&
        record.baselineDigest === candidate.baselineDigest,
    );
    if (matches.length !== 1) return null;
    ids.push(matches[0]!.exceptionId);
  }
  return ids.sort();
}

export function workflowBoardDeliveryAuthorizationCurrent(
  candidate: ProductReleaseCandidate,
  operation: { readonly operation: string; readonly exceptionIds?: readonly string[] },
): boolean {
  const eligible = workflowBoardDeliveryExceptionIds(candidate, operation.operation);
  return (
    eligible !== null &&
    JSON.stringify(eligible) === JSON.stringify([...(operation.exceptionIds ?? [])].sort())
  );
}
