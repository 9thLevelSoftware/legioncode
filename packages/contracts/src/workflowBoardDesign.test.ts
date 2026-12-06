import * as Schema from "effect/Schema";
import { expect, it } from "vite-plus/test";
import {
  ProductDesignCommandInput,
  ProductDesignContent,
  ProductDesignSnapshot,
} from "./workflowBoardDesign.ts";

it("preserves exact Design dependencies and absent legacy fields through wire encoding", () => {
  const legacy = {
    title: "Design",
    areas: [],
    artifacts: [
      {
        id: "consumer",
        title: "Consumer",
        kind: "document",
        content: "Exact accepted boundary",
        requirementIds: ["r"],
        sourceRefs: ["intent:r"],
      },
    ],
  };
  const decode = Schema.decodeUnknownSync(ProductDesignContent);
  const encode = Schema.encodeSync(ProductDesignContent);
  expect(encode(decode(legacy))).toEqual(legacy);
  const declared = {
    ...legacy,
    artifacts: [
      { ...legacy.artifacts[0], dependsOnArtifactIds: ["authorization", "retained-missing"] },
    ],
  };
  expect(encode(decode(declared))).toEqual(declared);
  const empty = { ...legacy, artifacts: [{ ...legacy.artifacts[0], dependsOnArtifactIds: [] }] };
  expect(encode(decode(empty))).toEqual(empty);
});

it("carries exact Design impact and retains legacy fields when the host omits impact", () => {
  const digest = `sha256:${"a".repeat(64)}`;
  const snapshot = {
    projectId: "project",
    revision: 4,
    currentBaselineId: "b",
    accepted: null,
    draft: null,
  };
  const decode = Schema.decodeUnknownSync(ProductDesignSnapshot);
  expect(decode(snapshot)).toEqual(snapshot);
  const downstreamImpact = {
    digest,
    complete: true,
    replacesAcceptedDesign: true,
    diagnostic: null,
    affectedWork: [
      {
        cardId: "card-1",
        systemDesignRequired: true,
        capabilityIds: ["capability"],
        planDigest: digest,
        approvalIds: ["approval"],
        subjectDigest: digest,
      },
    ],
  };
  expect(decode({ ...snapshot, downstreamImpact }).downstreamImpact).toEqual(downstreamImpact);
  const artifactImpact = {
    changes: [{ artifactId: "access-contract", change: "modified" }],
    affectedArtifactIds: ["account-settings"],
    affectedRequirementIds: ["access", "settings"],
    nonArtifactContentChanged: false,
    complete: true,
    diagnostic: null,
  };
  const decodeArtifacts = (value: unknown) =>
    decode({ ...snapshot, downstreamImpact: { ...downstreamImpact, artifactImpact: value } })
      .downstreamImpact?.artifactImpact;
  expect(decodeArtifacts(artifactImpact)).toEqual(artifactImpact);
  expect(() =>
    decodeArtifacts({ ...artifactImpact, affectedArtifactIds: ["access-contract"] }),
  ).toThrow();
  const incompleteArtifactImpact = {
    changes: [],
    affectedArtifactIds: [],
    affectedRequirementIds: [],
    nonArtifactContentChanged: false,
    complete: false,
    diagnostic: "Artifact comparison exceeds its bound",
  };
  expect(decodeArtifacts(incompleteArtifactImpact)).toEqual(incompleteArtifactImpact);
  expect(() =>
    decodeArtifacts({ ...incompleteArtifactImpact, changes: artifactImpact.changes }),
  ).toThrow();
  expect(() =>
    decode({ ...snapshot, downstreamImpact: { ...downstreamImpact, digest: null } }),
  ).toThrow();
  expect(() =>
    decode({ ...snapshot, downstreamImpact: { ...downstreamImpact, complete: false } }),
  ).toThrow();
  expect(
    decode({
      ...snapshot,
      downstreamImpact: {
        ...downstreamImpact,
        complete: false,
        digest: null,
        diagnostic: "Bound exceeded",
      },
    }).downstreamImpact?.complete,
  ).toBe(false);

  const review = {
    commandId: "record-review",
    projectId: "project",
    expectedRevision: 4,
    expectedBaselineId: "b",
    action: {
      type: "recordReview",
      designId: "design",
      digest,
      review: {
        scope: "Governed work",
        procedure: "Review the linked Plan",
        findings: [],
        limitations: "Synthetic scope",
      },
    },
  };
  const decodeCommand = Schema.decodeUnknownSync(ProductDesignCommandInput);
  expect(decodeCommand(review)).toEqual(review);
  const withImpact = {
    ...review,
    action: { ...review.action, expectedDownstreamImpactDigest: digest },
  };
  expect(decodeCommand(withImpact)).toEqual(withImpact);
});
