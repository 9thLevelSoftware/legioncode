import { workflowBoardComponentAssuranceSource } from "@legioncode/client-runtime/workflow-board";
import type {
  AcceptanceMethodOption,
  WorkflowBoardCliMixedCatalogDraft,
  WorkflowBoardComponentAssurancePreview,
  WorkflowCardDetail,
} from "@legioncode/contracts";

export function boundCliAssuranceOption(
  card: WorkflowCardDetail,
  source: WorkflowBoardCliMixedCatalogDraft,
  preview: WorkflowBoardComponentAssurancePreview,
): Extract<AcceptanceMethodOption, { kind: "assurance" }> | null {
  const saved = card.cliAdoptionReview?.componentAssurance;
  const original = workflowBoardComponentAssuranceSource(card);
  const manifest = card.cliImport?.adoption?.assuranceSource;
  const plan = manifest?.records.find(
    (record) => record.key === original?.planKey && record.kind === "plan",
  );
  const criterion = source.criteria[0];
  const assurance = criterion?.methods.filter((method) => method.kind === "assurance");
  const method = assurance?.[0];
  const subject = preview.subject;
  if (
    !saved ||
    !original ||
    !manifest ||
    !plan?.source ||
    subject.sourcePlanPath !== plan.source.path ||
    subject.sourcePlanSha256 !== plan.source.digest ||
    !criterion ||
    !method ||
    source.criteria.length !== 1 ||
    criterion.methods.length !== 2 ||
    assurance?.length !== 1 ||
    !criterion.methods.some((method) => method.kind === "taskCheck") ||
    card.stage !== "plan" ||
    preview.cardRevision !== card.revision ||
    preview.bindingDigest !== saved.bindingDigest ||
    source.sourceDigest !== card.cliAdoptionReview?.sourceDigest ||
    subject.sourceDigest !== source.sourceDigest ||
    subject.assuranceManifestDigest !== manifest.digest ||
    subject.specManifestDigest !== card.cliAdoptionReview?.spec.manifestDigest ||
    subject.criterionId !== criterion.criterionId ||
    subject.methodId !== method.id ||
    subject.validatorId !== original.validatorId ||
    subject.assetEntryId !== saved.source.assetEntryId ||
    saved.source.planKey !== original.planKey ||
    saved.source.methodKey !== original.methodKey ||
    saved.source.criterionId !== original.criterionId ||
    saved.source.methodId !== original.methodId ||
    saved.source.validatorId !== original.validatorId ||
    subject.sourceMethodKey !== original.methodKey ||
    method.sourceDigest !== `sha256:${subject.sourceMethodSha256}` ||
    method.expectedObservation.kind !== "observation"
  )
    return null;
  const entries = preview.acceptanceMethodCatalog?.filter(
    (entry) => entry.criterionId === criterion.criterionId,
  );
  const options = entries
    ?.flatMap((entry) => entry.methods)
    .filter((option) => option.id === method.id);
  const option = options?.[0];
  if (
    entries?.length !== 1 ||
    options?.length !== 1 ||
    option?.kind !== "assurance" ||
    option.taskIds.length !== criterion.taskIds.length ||
    option.taskIds.some((task, index) => task !== criterion.taskIds[index]) ||
    option.assurance.expectedObservation !== method.expectedObservation.text ||
    option.assurance.phase !== "preDelivery" ||
    option.assurance.boundary !== "real" ||
    option.assurance.predicate.kind !== "assuranceResult" ||
    option.assurance.predicate.bindingDigest !== saved.bindingDigest ||
    option.assurance.predicate.validatorId !== subject.validatorId ||
    option.assurance.predicate.assetEntryId !== subject.assetEntryId ||
    option.assurance.predicate.assetEntryDigest !== subject.assetEntryDigest
  )
    return null;
  return option;
}

export function mixedAssuranceFactsAreCurrent(card: WorkflowCardDetail): boolean {
  const catalog = card.plan?.acceptanceMethodCatalog;
  if (!catalog?.some((entry) => entry.methods.some((method) => method.kind === "assurance")))
    return true;
  const source = card.cliAdoptionReview?.mixedCatalogDraft;
  const saved = card.cliAdoptionReview?.componentAssurance;
  if (
    !source ||
    !saved ||
    source.sourceDigest !== card.cliAdoptionReview?.sourceDigest ||
    source.criteria.length !== 1 ||
    catalog.length !== 1
  )
    return false;
  return source.criteria.every((criterion, index) => {
    const entry = catalog[index];
    return (
      entry?.criterionId === criterion.criterionId &&
      entry.methods.length === criterion.methods.length &&
      entry.methods.every((method, ordinal) => {
        const original = criterion.methods[ordinal];
        if (
          !original ||
          method.id !== original.id ||
          method.kind !== original.kind ||
          method.taskIds.length !== criterion.taskIds.length ||
          method.taskIds.some((id, task) => id !== criterion.taskIds[task])
        )
          return false;
        if (method.kind !== "assurance") return true;
        return (
          original.kind === "assurance" &&
          original.expectedObservation.kind === "observation" &&
          method.id === saved.source.methodId &&
          entry.criterionId === saved.source.criterionId &&
          method.assurance.expectedObservation === original.expectedObservation.text &&
          method.assurance.phase === "preDelivery" &&
          method.assurance.boundary === "real" &&
          method.assurance.predicate.bindingDigest === saved.bindingDigest &&
          method.assurance.predicate.validatorId === saved.source.validatorId &&
          method.assurance.predicate.assetEntryId === saved.source.assetEntryId
        );
      })
    );
  });
}
