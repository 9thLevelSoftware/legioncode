import type { ProductTargetContent } from "@legioncode/contracts";

type ProductRequirement = ProductTargetContent["requirements"][number];
type RequirementField =
  | "capabilityId"
  | "statement"
  | "expectedObservation"
  | "decisionLinks"
  | "allowReleaseException";

function compareCapabilities(
  accepted: ProductTargetContent["capabilities"],
  proposed: ProductTargetContent["capabilities"],
) {
  const acceptedById = new Map(accepted.map((capability) => [capability.id, capability]));
  const proposedById = new Map(proposed.map((capability) => [capability.id, capability]));
  return {
    added: proposed.filter((capability) => !acceptedById.has(capability.id)),
    removed: accepted.filter((capability) => !proposedById.has(capability.id)),
    changed: proposed.flatMap((capability) => {
      const prior = acceptedById.get(capability.id);
      return prior !== undefined &&
        (prior.title !== capability.title || prior.outcome !== capability.outcome)
        ? [{ prior, proposed: capability }]
        : [];
    }),
  };
}

function decisionLinksIdentity(requirement: ProductRequirement) {
  return JSON.stringify(
    [
      ...new Set(
        (requirement.decisionLinks ?? []).map(({ cardId, decisionId }) =>
          JSON.stringify([cardId, decisionId]),
        ),
      ),
    ].sort(),
  );
}

function changedRequirementFields(prior: ProductRequirement, proposed: ProductRequirement) {
  const fields: RequirementField[] = [];
  for (const field of ["capabilityId", "statement", "expectedObservation"] as const) {
    if (prior[field] !== proposed[field]) fields.push(field);
  }
  if (decisionLinksIdentity(prior) !== decisionLinksIdentity(proposed)) {
    fields.push("decisionLinks");
  }
  if ((prior.allowReleaseException ?? false) !== (proposed.allowReleaseException ?? false)) {
    fields.push("allowReleaseException");
  }
  return fields;
}

function compareRequirements(
  accepted: ProductTargetContent["requirements"],
  proposed: ProductTargetContent["requirements"],
) {
  const acceptedById = new Map(accepted.map((requirement) => [requirement.id, requirement]));
  const proposedById = new Map(proposed.map((requirement) => [requirement.id, requirement]));
  return {
    added: proposed.filter((requirement) => !acceptedById.has(requirement.id)),
    removed: accepted.filter((requirement) => !proposedById.has(requirement.id)),
    changed: proposed.flatMap((requirement) => {
      const prior = acceptedById.get(requirement.id);
      if (prior === undefined) return [];
      const fields = changedRequirementFields(prior, requirement);
      return fields.length > 0 ? [{ prior, proposed: requirement, fields }] : [];
    }),
  };
}

function compareTextList(accepted: readonly string[], proposed: readonly string[]) {
  const acceptedSet = new Set(accepted);
  const proposedSet = new Set(proposed);
  return {
    added: [...proposedSet].filter((text) => !acceptedSet.has(text)),
    removed: [...acceptedSet].filter((text) => !proposedSet.has(text)),
  };
}

export function compareProductScope(
  accepted: ProductTargetContent,
  proposed: ProductTargetContent,
) {
  const capabilities = compareCapabilities(accepted.capabilities, proposed.capabilities);
  const requirements = compareRequirements(accepted.requirements, proposed.requirements);
  const finishConditions = compareTextList(accepted.finishConditions, proposed.finishConditions);
  const exclusions = compareTextList(accepted.exclusions, proposed.exclusions);
  const affectedCapabilityIds = [
    ...new Set([
      ...capabilities.added.map(({ id }) => id),
      ...capabilities.removed.map(({ id }) => id),
      ...capabilities.changed.map(({ proposed: capability }) => capability.id),
      ...requirements.added.map(({ capabilityId }) => capabilityId),
      ...requirements.removed.map(({ capabilityId }) => capabilityId),
      ...requirements.changed.flatMap(({ prior, proposed: requirement }) => [
        prior.capabilityId,
        requirement.capabilityId,
      ]),
    ]),
  ];
  return {
    capabilities,
    requirements,
    finishConditions,
    exclusions,
    affectedCapabilityIds,
    hasChanges:
      capabilities.added.length +
        capabilities.removed.length +
        capabilities.changed.length +
        requirements.added.length +
        requirements.removed.length +
        requirements.changed.length +
        finishConditions.added.length +
        finishConditions.removed.length +
        exclusions.added.length +
        exclusions.removed.length >
      0,
  };
}
