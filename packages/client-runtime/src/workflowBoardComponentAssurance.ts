import type {
  WorkflowBoardComponentAssuranceSelection,
  WorkflowCardDetail,
} from "@legioncode/contracts";

type AssuranceSource = Omit<WorkflowBoardComponentAssuranceSelection, "assetEntryId">;

export function workflowBoardComponentAssuranceSource(
  card: WorkflowCardDetail,
): AssuranceSource | undefined {
  const manifest = card.cliImport?.adoption?.assuranceSource;
  if (!manifest || manifest.unavailableCount > 0 || manifest.omittedSourceCount > 0) {
    return undefined;
  }
  const plans = manifest.records.filter((record) => record.kind === "plan");
  const methods = manifest.records.filter((record) => record.kind === "acceptanceMethod");
  const plan = plans[0];
  const mapping = methods[0];
  if (
    plans.length !== 1 ||
    methods.length !== 1 ||
    !plan ||
    !mapping ||
    plan.sourceSpecId !== manifest.specId ||
    mapping.sourceSpecId !== manifest.specId ||
    plan.validators.length !== 1 ||
    mapping.methods.length !== 1
  ) {
    return undefined;
  }
  const validator = plan.validators[0];
  const method = mapping.methods[0];
  const criterion = validator?.acceptanceIds?.[0];
  if (
    !criterion ||
    validator?.acceptanceIds?.length !== 1 ||
    !method?.id ||
    !validator.id ||
    method.validatorId !== validator.id ||
    validator.extensionCheckId !== "json-contract"
  ) {
    return undefined;
  }
  return {
    planKey: plan.key,
    methodKey: mapping.key,
    criterionId: criterion,
    methodId: method.id,
    validatorId: validator.id,
  };
}

export function workflowBoardComponentAssuranceSources(
  card: WorkflowCardDetail,
): ReadonlyArray<AssuranceSource> | null {
  const manifest = card.cliImport?.adoption?.assuranceSource;
  if (!manifest || manifest.unavailableCount > 0 || manifest.omittedSourceCount > 0) {
    return null;
  }
  const plans = manifest.records.filter((record) => record.kind === "plan");
  const plan = plans[0];
  const mappings = manifest.records.filter((record) => record.kind === "acceptanceMethod");
  if (
    plans.length !== 1 ||
    !plan ||
    plan.sourceSpecId !== manifest.specId ||
    plan.validators.length < 2 ||
    plan.validators.length > 16 ||
    plan.blockers.length > 0 ||
    mappings.some(
      (mapping) => mapping.sourceSpecId !== manifest.specId || mapping.blockers.length > 0,
    )
  ) {
    return null;
  }
  const methods = mappings.flatMap((mapping) =>
    mapping.methods.map((method) => ({ key: mapping.key, method })),
  );
  if (methods.length !== plan.validators.length) return null;

  const sources: AssuranceSource[] = [];
  const criteria = new Set<string>();
  const validators = new Set<string>();
  for (const validator of plan.validators) {
    const criterion = validator.acceptanceIds?.[0];
    if (
      !criterion ||
      validator.acceptanceIds?.length !== 1 ||
      !validator.id ||
      validator.extensionRef !== "extension:json-contract" ||
      validator.extensionCheckId !== "json-contract" ||
      validator.blockers.length > 0 ||
      criteria.has(criterion) ||
      validators.has(validator.id)
    ) {
      return null;
    }
    const matching = methods.filter(({ method }) => method.validatorId === validator.id);
    const exact = matching[0];
    if (matching.length !== 1 || !exact?.method.id || exact.method.blockers.length > 0) return null;

    criteria.add(criterion);
    validators.add(validator.id);
    sources.push({
      planKey: plan.key,
      methodKey: exact.key,
      criterionId: criterion,
      methodId: exact.method.id,
      validatorId: validator.id,
    });
  }
  const payload = plan.payload;
  const acceptanceIds =
    payload && typeof payload === "object" && "acceptanceIds" in payload
      ? payload.acceptanceIds
      : undefined;
  if (
    !Array.isArray(acceptanceIds) ||
    acceptanceIds.length !== criteria.size ||
    new Set(acceptanceIds).size !== criteria.size ||
    !acceptanceIds.every((criterion) => typeof criterion === "string" && criteria.has(criterion))
  ) {
    return null;
  }
  return sources;
}
