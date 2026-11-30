import type { ProductReleaseCandidate, ProductReleaseException } from "@legioncode/contracts";
import { describe, expect, it } from "vite-plus/test";

import {
  workflowBoardDeliveryAuthorizationCurrent,
  workflowBoardDeliveryExceptionIds,
} from "./workflowBoardRelease.ts";

function exception(criterionId: string, operation = "Deploy staging"): ProductReleaseException {
  return {
    exceptionId: `exception-${criterionId}`,
    digest: `digest-${criterionId}`,
    candidateId: "candidate",
    candidateDigest: "digest",
    baselineId: "baseline",
    baselineDigest: "baseline-digest",
    requirementId: criterionId,
    criterionId,
    operation,
    reason: "Known gap",
    consequences: "Limited coverage",
    owner: "Release maintainer",
    revisitCondition: "Before general availability",
    authorizedBy: "reviewer",
    authorizedSession: "session",
    authorizedAt: "2026-11-28T00:00:00Z",
  };
}
function candidate(): ProductReleaseCandidate {
  return {
    candidateId: "candidate",
    digest: "digest",
    baselineId: "baseline",
    baselineDigest: "baseline-digest",
    baselineCurrent: true,
    content: {
      title: "Staging candidate",
      acceptedChangeReceiptIds: [],
      capabilityIds: ["cap"],
      sourceIdentity: "source",
      artifactIdentity: "artifact",
      destination: "staging",
      criteria: ["req-a", "req-b"].map((id) => ({
        id,
        subjectId: id,
        subjectKind: "requirement",
        phase: "preDelivery",
        procedure: "Verify",
        expectedObservation: "Observed",
        accessReady: true,
      })),
    },
    approvedBy: "reviewer",
    approvedAt: "2026-11-28T00:00:00Z",
    observations: [],
    preDeliveryReady: false,
    integrationVerified: true,
    deliveryObserved: false,
    scopeVerified: false,
    remainingCapabilityIds: [],
    blockers: [],
    deliveryConstraintsReady: true,
    requiredExceptionCriterionIds: ["req-a", "req-b"],
    releaseExceptions: [exception("req-a"), exception("req-b")],
  };
}
describe("release exception operation eligibility", () => {
  it("requires one exact active exception for every unmet criterion and preserves strict completion", () => {
    const value = candidate();
    expect(workflowBoardDeliveryExceptionIds(value, "Deploy staging")).toEqual([
      "exception-req-a",
      "exception-req-b",
    ]);
    expect(value.preDeliveryReady).toBe(false);
    expect(value.scopeVerified).toBe(false);
    expect(workflowBoardDeliveryExceptionIds(value, "Deploy production")).toBeNull();
    for (const invalid of [
      { ...value, deliveryConstraintsReady: false },
      { ...value, requiredExceptionCriterionIds: ["req-a"] },
      { ...value, releaseExceptions: [exception("req-a"), exception("req-b", "Other operation")] },
      {
        ...value,
        releaseExceptions: [
          exception("req-a"),
          { ...exception("req-b"), revokedAt: "2026-11-28T01:00:00Z" },
        ],
      },
      {
        ...value,
        releaseExceptions: [exception("req-a"), { ...exception("req-b"), candidateDigest: "old" }],
      },
      { ...value, releaseExceptions: [...value.releaseExceptions!, exception("req-a")] },
      {
        ...value,
        content: {
          ...value.content,
          criteria: value.content.criteria.map((criterion) => ({
            ...criterion,
            accessReady: false,
          })),
        },
      },
    ])
      expect(workflowBoardDeliveryExceptionIds(invalid, "Deploy staging")).toBeNull();
    expect(
      workflowBoardDeliveryAuthorizationCurrent(value, {
        operation: "Deploy staging",
        exceptionIds: ["exception-req-b", "exception-req-a"],
      }),
    ).toBe(true);
    expect(
      workflowBoardDeliveryAuthorizationCurrent(value, {
        operation: "Deploy staging",
        exceptionIds: ["exception-req-a"],
      }),
    ).toBe(false);
  });
  it("retains legacy strict readiness and invalidates an authorization after obligations change", () => {
    const {
      deliveryConstraintsReady: _constraints,
      requiredExceptionCriterionIds: _required,
      releaseExceptions: _exceptions,
      ...legacy
    } = candidate();
    expect(
      workflowBoardDeliveryExceptionIds({ ...legacy, preDeliveryReady: true }, "Deploy staging"),
    ).toEqual([]);
    expect(workflowBoardDeliveryExceptionIds(legacy, "Deploy staging")).toBeNull();
    const value = candidate();
    const resolved = {
      ...value,
      content: { ...value.content, criteria: [] },
      requiredExceptionCriterionIds: [],
    };
    expect(
      workflowBoardDeliveryAuthorizationCurrent(resolved, {
        operation: "Deploy staging",
        exceptionIds: ["exception-req-a", "exception-req-b"],
      }),
    ).toBe(false);
  });
});
