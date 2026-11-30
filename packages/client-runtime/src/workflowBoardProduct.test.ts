import type { ProductTargetContent } from "@legioncode/contracts";
import { describe, expect, it } from "vite-plus/test";

import { compareProductScope } from "./workflowBoardProduct.ts";

function target(): ProductTargetContent {
  return {
    title: "Account access",
    purpose: "Manage an account",
    users: [],
    outcomes: [],
    constraints: [],
    exclusions: ["Social login"],
    finishConditions: ["Account changes persist"],
    capabilities: [{ id: "CAP-ACCOUNT", title: "Account", outcome: "Update an account" }],
    journeys: [],
    requirements: [
      {
        id: "REQ-ACCOUNT",
        capabilityId: "CAP-ACCOUNT",
        statement: "Save an account",
        expectedObservation: "The account appears after reopening",
      },
    ],
  };
}

describe("Product proposal scope", () => {
  it("identifies added and removed scope and retained requirement edits independently", () => {
    const accepted = target();
    const prior = accepted.requirements[0]!;
    const proposed: ProductTargetContent = {
      ...accepted,
      capabilities: [{ id: "CAP-NEW", title: "Profile", outcome: "Update a profile" }],
      requirements: [
        {
          ...prior,
          capabilityId: "CAP-NEW",
          statement: "Save a profile",
          expectedObservation: "The profile appears after reopening",
          decisionLinks: [{ cardId: "CARD-A", decisionId: "DEC-ACCOUNT" }],
          allowReleaseException: true,
        },
        { ...prior, id: "REQ-NEW" },
      ],
      finishConditions: ["Profile changes persist"],
      exclusions: [],
    };
    const changes = compareProductScope(accepted, proposed);
    expect(changes.hasChanges).toBe(true);
    expect(changes.affectedCapabilityIds).toEqual(["CAP-NEW", "CAP-ACCOUNT"]);
    expect(changes.capabilities.added.map(({ id }) => id)).toEqual(["CAP-NEW"]);
    expect(changes.capabilities.removed.map(({ id }) => id)).toEqual(["CAP-ACCOUNT"]);
    expect(changes.requirements.added.map(({ id }) => id)).toEqual(["REQ-NEW"]);
    expect(changes.requirements.changed).toEqual([
      {
        prior,
        proposed: proposed.requirements[0],
        fields: [
          "capabilityId",
          "statement",
          "expectedObservation",
          "decisionLinks",
          "allowReleaseException",
        ],
      },
    ]);
    expect(changes.finishConditions).toEqual({
      added: ["Profile changes persist"],
      removed: ["Account changes persist"],
    });
    expect(changes.exclusions).toEqual({ added: [], removed: ["Social login"] });
    expect(
      compareProductScope(proposed, accepted).requirements.removed.map(({ id }) => id),
    ).toEqual(["REQ-NEW"]);
  });

  it("preserves capability title and outcome comparisons", () => {
    const accepted = target();
    const proposed = {
      ...accepted,
      capabilities: [{ ...accepted.capabilities[0]!, outcome: "Reopen an updated account" }],
    };
    expect(compareProductScope(accepted, proposed).capabilities.changed).toEqual([
      {
        prior: accepted.capabilities[0],
        proposed: proposed.capabilities[0],
      },
    ]);
  });

  it("treats optional defaults and reordered decision sets as equivalent but preserves card scope", () => {
    const accepted = target();
    const requirement = accepted.requirements[0]!;
    const defaulted = {
      ...accepted,
      requirements: [{ ...requirement, decisionLinks: [], allowReleaseException: false }],
    };
    expect(compareProductScope(accepted, defaulted).hasChanges).toBe(false);
    const linked = {
      ...accepted,
      requirements: [
        {
          ...requirement,
          decisionLinks: [
            { cardId: "CARD-A", decisionId: "DEC-ACCOUNT" },
            { cardId: "CARD-B", decisionId: "DEC-OTHER" },
          ],
        },
      ],
    };
    const reordered = {
      ...accepted,
      requirements: [
        { ...requirement, decisionLinks: [...linked.requirements[0]!.decisionLinks].reverse() },
      ],
    };
    expect(compareProductScope(linked, reordered).hasChanges).toBe(false);
    const reassigned = {
      ...accepted,
      requirements: [
        { ...requirement, decisionLinks: [{ cardId: "CARD-C", decisionId: "DEC-ACCOUNT" }] },
      ],
    };
    expect(compareProductScope(linked, reassigned).requirements.changed[0]?.fields).toEqual([
      "decisionLinks",
    ]);
  });
});
