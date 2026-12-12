import {
  ProductDesignContent,
  ProductTargetContent,
  WorkflowBoardAcceptanceCriterion,
  WorkflowBoardTaskContractsArray,
  WorkflowBoardTaskContract,
  WorkflowBoardPlannedCheck,
  WorkflowBoardAcEvidenceMapping,
  type TileOperation,
  type TileRef,
} from "@legioncode/contracts";
import * as Schema from "effect/Schema";

export interface TileFeatureContent {
  readonly baseRevision: number;
  readonly spec?: {
    readonly title: string;
    readonly brief: string;
    readonly acceptanceCriteria: readonly WorkflowBoardAcceptanceCriterion[];
    readonly constraints: readonly string[];
    readonly sourceRefs: readonly string[];
  };
  readonly plan?: {
    readonly tasks: readonly WorkflowBoardTaskContract[];
    readonly checks: readonly WorkflowBoardPlannedCheck[];
    readonly acMappings: readonly WorkflowBoardAcEvidenceMapping[];
  };
}

export interface TileNewFeature {
  readonly id: string;
  readonly title: string;
  readonly brief: string;
  readonly operations: readonly TileOperation[];
  readonly createdCardId?: string;
}

export interface TileDraftContent {
  readonly product?: ProductTargetContent;
  readonly design?: ProductDesignContent;
  readonly features: Readonly<Record<string, TileFeatureContent>>;
  readonly newFeatures?: readonly TileNewFeature[] | undefined;
}

const decode = <S extends Schema.ConstraintDecoder<unknown>>(
  schema: S,
  value: unknown,
): S["Type"] => Schema.decodeUnknownSync(schema, { onExcessProperty: "error" })(value);

const merge = <T extends object>(value: T, update: Partial<T>): T => ({ ...value, ...update });

function fields(operation: TileOperation, allowed: readonly string[]) {
  const entries = Object.entries(operation.fields ?? {});
  if (entries.some(([key]) => !allowed.includes(key))) throw new Error("unsupported_fields");
  return Object.fromEntries(entries);
}

function taskFields(operation: TileOperation, prior: WorkflowBoardTaskContract | undefined) {
  const update = fields(operation, [
    "title",
    "filesAllowed",
    "filesForbidden",
    "testingMethod",
    "testingIntent",
    "testingLimitations",
    "requiredOutputs",
    "expectedArtifacts",
    "verificationCommands",
  ]);
  const intent = update.testingIntent;
  if (intent !== undefined) {
    if (
      intent === null ||
      typeof intent !== "object" ||
      Array.isArray(intent) ||
      Object.keys(intent).some((key) => key !== "behavior" && key !== "testInterface")
    )
      throw new Error("unsupported_fields");
    update.testingIntent = { ...prior?.testingIntent, ...intent };
  }
  return update;
}

function updateItem<T>(
  items: readonly T[],
  id: string,
  getId: (item: T) => string,
  operation: TileOperation,
  value: (prior: T | undefined) => T,
): readonly T[] {
  const prior = items.find((item) => getId(item) === id);
  if ((operation.op === "create") === !!prior) throw new Error("invalid_target");
  const next = value(prior);
  return prior ? items.map((item) => (getId(item) === id ? next : item)) : [...items, next];
}

function referencesFeature(operation: TileOperation, id: string) {
  return [operation.target, operation.source].some(
    (ref) => ref?.cardId === id || (ref?.kind === "feature" && ref.id === id),
  );
}

function relatedIds(ids: readonly string[], id: string, remove: boolean) {
  if (remove && !ids.includes(id)) throw new Error("invalid_relationship");
  if (!remove && ids.includes(id)) throw new Error("duplicate_relationship");
  return remove ? ids.filter((value) => value !== id) : [...ids, id];
}

function assertFeatureRef(ref: TileRef, features: TileDraftContent["features"]) {
  const feature = ref.cardId ? features[ref.cardId] : undefined;
  if (!feature) throw new Error("invalid_feature");
  return feature;
}

function sameCard(a: TileRef, b: TileRef) {
  if (!a.cardId || a.cardId !== b.cardId) throw new Error("invalid_relationship");
}

function assertAcyclic(
  items: readonly { readonly id: string; readonly dependencies: readonly string[] }[],
) {
  const graph = new Map(items.map((item) => [item.id, item.dependencies]));
  const active = new Set<string>();
  const visited = new Set<string>();
  function visit(id: string) {
    if (active.has(id)) throw new Error("dependency_cycle");
    if (visited.has(id)) return;
    if (!graph.has(id)) throw new Error("invalid_relationship");
    active.add(id);
    for (const dependency of graph.get(id) ?? []) visit(dependency);
    active.delete(id);
    visited.add(id);
  }
  for (const item of items) visit(item.id);
}

export function applyTileOperations(
  base: TileDraftContent,
  operations: readonly TileOperation[],
): TileDraftContent {
  let product = base.product;
  let design = base.design;
  const features = { ...base.features };
  const newFeatures = [...(base.newFeatures ?? [])];
  const deferred = new Set<string>();
  for (const operation of operations) {
    if (operation.op !== "create" || operation.target.kind !== "feature") continue;
    if (
      features[operation.target.id] ||
      newFeatures.some((item) => item.id === operation.target.id)
    )
      throw new Error("duplicate_feature");
    const value = decode(
      Schema.Struct({ title: Schema.String.check(Schema.isNonEmpty()), brief: Schema.String }),
      { brief: "", ...fields(operation, ["title", "brief"]) },
    );
    deferred.add(operation.target.id);
    newFeatures.push({
      id: operation.target.id,
      ...value,
      operations: operations.filter(
        (candidate) => candidate !== operation && referencesFeature(candidate, operation.target.id),
      ),
    });
  }
  for (const operation of operations) {
    if (
      (operation.target.kind === "feature" && operation.op === "create") ||
      [...deferred].some((id) => referencesFeature(operation, id))
    )
      continue;
    const target = operation.target;
    if (operation.op === "connect" || operation.op === "disconnect") {
      const source = operation.source;
      if (!source) throw new Error("invalid_relationship");
      const remove = operation.op === "disconnect";
      const relation = operation.relation;
      if (relation === "depends" && source.kind === "task" && target.kind === "task") {
        sameCard(source, target);
        const feature = assertFeatureRef(target, features);
        const plan = feature.plan;
        if (
          !plan ||
          !plan.tasks.some((task) => task.taskId === source.id) ||
          source.id === target.id
        )
          throw new Error("invalid_relationship");
        const before = plan.tasks;
        const present = before.find((task) => task.taskId === target.id);
        if (!present) throw new Error("invalid_target");
        const existing = [
          ...new Set([
            ...(present.dependsOn ?? []),
            ...(present.blockedBy ?? []),
            ...before.filter((task) => task.blocks?.includes(target.id)).map((task) => task.taskId),
          ]),
        ];
        const dependencies = relatedIds(existing, source.id, remove);
        const tasks = before.map((task) => ({
          ...task,
          ...(task.taskId === source.id && remove
            ? { blocks: task.blocks?.filter((id) => id !== target.id) }
            : {}),
          ...(task.taskId === target.id ? { dependsOn: dependencies, blockedBy: [] } : {}),
        }));
        features[target.cardId!] = { ...feature, plan: { ...plan, tasks } };
      } else if (
        relation === "depends" &&
        source.kind === "artifact" &&
        target.kind === "artifact"
      ) {
        if (
          !design ||
          source.id === target.id ||
          !design.artifacts.some((item) => item.id === source.id)
        )
          throw new Error("invalid_relationship");
        let found = false;
        design = merge(design, {
          artifacts: design.artifacts.map((artifact) => {
            if (artifact.id !== target.id) return artifact;
            found = true;
            return {
              ...artifact,
              dependsOnArtifactIds: relatedIds(
                artifact.dependsOnArtifactIds ?? [],
                source.id,
                remove,
              ),
            };
          }),
        });
        if (!found) throw new Error("invalid_target");
      } else if (relation === "uses" && source.kind === "journey" && target.kind === "capability") {
        if (!product?.capabilities.some((item) => item.id === target.id))
          throw new Error("invalid_relationship");
        let found = false;
        product = merge(product, {
          journeys: product.journeys.map((journey) => {
            if (journey.id !== source.id) return journey;
            found = true;
            return {
              ...journey,
              capabilityIds: relatedIds(journey.capabilityIds, target.id, remove),
            };
          }),
        });
        if (!found) throw new Error("invalid_target");
      } else if (
        relation === "requires" &&
        source.kind === "capability" &&
        target.kind === "requirement"
      ) {
        if (!product?.capabilities.some((item) => item.id === source.id) || remove)
          throw new Error("invalid_relationship");
        let found = false;
        product = merge(product, {
          requirements: product.requirements.map((requirement) => {
            if (requirement.id !== target.id) return requirement;
            found = true;
            return { ...requirement, capabilityId: source.id };
          }),
        });
        if (!found) throw new Error("invalid_target");
      } else if (
        relation === "design" &&
        source.kind === "requirement" &&
        target.kind === "artifact"
      ) {
        if (!product?.requirements.some((item) => item.id === source.id) || !design)
          throw new Error("invalid_relationship");
        let found = false;
        design = merge(design, {
          artifacts: design.artifacts.map((artifact) => {
            if (artifact.id !== target.id) return artifact;
            found = true;
            return {
              ...artifact,
              requirementIds: relatedIds(artifact.requirementIds, source.id, remove),
            };
          }),
        });
        if (!found) throw new Error("invalid_target");
      } else if (relation === "source" && source.kind === "artifact" && target.kind === "file") {
        if (!design) throw new Error("invalid_relationship");
        let found = false;
        design = merge(design, {
          artifacts: design.artifacts.map((artifact) => {
            if (artifact.id !== source.id) return artifact;
            found = true;
            return { ...artifact, sourceRefs: relatedIds(artifact.sourceRefs, target.id, remove) };
          }),
        });
        if (!found) throw new Error("invalid_target");
      } else if (relation === "scope" && source.kind === "task" && target.kind === "file") {
        const feature = assertFeatureRef(source, features);
        if (!feature.plan) throw new Error("invalid_relationship");
        let found = false;
        const tasks = feature.plan.tasks.map((task) => {
          if (task.taskId !== source.id) return task;
          found = true;
          return { ...task, filesAllowed: relatedIds(task.filesAllowed, target.id, remove) };
        });
        if (!found) throw new Error("invalid_target");
        features[source.cardId!] = {
          ...feature,
          plan: { ...feature.plan, tasks: decode(WorkflowBoardTaskContractsArray, tasks) },
        };
      } else if (
        relation === "verifies" &&
        source.kind === "check" &&
        target.kind === "criterion"
      ) {
        sameCard(source, target);
        const feature = assertFeatureRef(source, features);
        const plan = feature.plan;
        if (
          !plan ||
          !feature.spec?.acceptanceCriteria.some((criterion) => criterion.id === target.id)
        )
          throw new Error("invalid_relationship");
        const check = plan.checks.find((item) => item.id === source.id);
        if (!check) throw new Error("invalid_target");
        const mapping = plan.acMappings.find((item) => item.criterionId === target.id);
        const present =
          check.criterionId === target.id || mapping?.checkIds?.includes(source.id) === true;
        if (present === !remove) throw new Error("invalid_relationship");
        const acMappings = plan.acMappings.map((item) =>
          item.criterionId === target.id
            ? {
                ...item,
                checkIds: remove
                  ? item.checkIds?.filter((id) => id !== source.id)
                  : [...new Set([...(item.checkIds ?? []), source.id])],
              }
            : item,
        );
        if (!remove && !mapping)
          acMappings.push({ criterionId: target.id, method: "automated", checkIds: [source.id] });
        features[source.cardId!] = {
          ...feature,
          plan: {
            ...plan,
            checks: plan.checks.map((item) =>
              item.id === source.id && remove && item.criterionId === target.id
                ? { ...item, criterionId: undefined }
                : item,
            ),
            acMappings,
          },
        };
      } else if (
        relation === "governs" &&
        source.kind === "requirement" &&
        target.kind === "decision"
      ) {
        if (!product || !target.cardId || !features[target.cardId])
          throw new Error("invalid_relationship");
        let found = false;
        product = merge(product, {
          requirements: product.requirements.map((requirement) => {
            if (requirement.id !== source.id) return requirement;
            found = true;
            const links = requirement.decisionLinks ?? [];
            const exists = links.some(
              (link) => link.cardId === target.cardId && link.decisionId === target.id,
            );
            if (exists === !remove) throw new Error("invalid_relationship");
            return {
              ...requirement,
              decisionLinks: remove
                ? links.filter(
                    (link) => link.cardId !== target.cardId || link.decisionId !== target.id,
                  )
                : [...links, { cardId: target.cardId!, decisionId: target.id }],
            };
          }),
        });
        if (!found) throw new Error("invalid_target");
      } else throw new Error("unsupported_relationship");
      continue;
    }
    if (target.kind === "feature") {
      const feature = features[target.id];
      if (!feature?.spec) throw new Error("invalid_feature");
      const value = decode(
        Schema.Struct({ title: Schema.String.check(Schema.isNonEmpty()), brief: Schema.String }),
        {
          title: feature.spec.title,
          brief: feature.spec.brief,
          ...fields(operation, ["title", "brief"]),
        },
      );
      features[target.id] = { ...feature, spec: { ...feature.spec, ...value } };
    } else if (target.kind === "criterion") {
      const feature = assertFeatureRef(target, features);
      if (!feature.spec) throw new Error("invalid_feature");
      const acceptanceCriteria = updateItem(
        feature.spec.acceptanceCriteria,
        target.id,
        (item) => item.id,
        operation,
        (prior) =>
          decode(WorkflowBoardAcceptanceCriterion, {
            ...prior,
            id: target.id,
            ...fields(operation, ["text", "notApplicableWhen"]),
          }),
      );
      features[target.cardId!] = { ...feature, spec: { ...feature.spec, acceptanceCriteria } };
    } else if (target.kind === "task") {
      const feature = assertFeatureRef(target, features);
      if (!feature.plan) throw new Error("invalid_feature");
      const tasks = updateItem(
        feature.plan.tasks,
        target.id,
        (item) => item.taskId,
        operation,
        (prior) =>
          decode(WorkflowBoardTaskContract, {
            ...prior,
            taskId: target.id,
            ...taskFields(operation, prior),
          }),
      );
      features[target.cardId!] = { ...feature, plan: { ...feature.plan, tasks } };
    } else if (target.kind === "artifact") {
      if (!design) throw new Error("design_unavailable");
      design = merge(design, {
        artifacts: updateItem(
          design.artifacts,
          target.id,
          (item) => item.id,
          operation,
          (prior) =>
            decode(ProductDesignContent, {
              ...design,
              artifacts: [
                {
                  kind: "document",
                  content: "",
                  requirementIds: [],
                  sourceRefs: [],
                  ...prior,
                  id: target.id,
                  ...fields(operation, [
                    "title",
                    "kind",
                    "content",
                    "requirementIds",
                    "sourceRefs",
                  ]),
                },
              ],
            }).artifacts[0]!,
        ),
      });
    } else if (
      target.kind === "capability" ||
      target.kind === "journey" ||
      target.kind === "requirement"
    ) {
      if (!product) throw new Error("product_unavailable");
      const key =
        target.kind === "capability"
          ? "capabilities"
          : target.kind === "journey"
            ? "journeys"
            : "requirements";
      const allowed =
        target.kind === "capability"
          ? ["title", "outcome"]
          : target.kind === "journey"
            ? [
                "title",
                "actor",
                "trigger",
                "steps",
                "successfulOutcome",
                "failurePaths",
                "capabilityIds",
              ]
            : ["statement", "expectedObservation", "capabilityId"];
      const items = product[key];
      const prior = items.find((item) => item.id === target.id);
      if ((operation.op === "create") === !!prior) throw new Error("invalid_target");
      const value = { ...prior, id: target.id, ...fields(operation, allowed) };
      const updated = prior
        ? items.map((item) => (item.id === target.id ? value : item))
        : [...items, value];
      product = decode(ProductTargetContent, merge(product, { [key]: updated }));
    } else throw new Error("unsupported_target");
  }
  for (const feature of Object.values(features)) {
    if (feature.plan) {
      decode(WorkflowBoardTaskContractsArray, feature.plan.tasks);
      assertAcyclic(
        feature.plan.tasks.map((task) => ({
          id: task.taskId,
          dependencies: [
            ...new Set([
              ...(task.dependsOn ?? []),
              ...(task.blockedBy ?? []),
              ...feature
                .plan!.tasks.filter((other) => other.blocks?.includes(task.taskId))
                .map((other) => other.taskId),
            ]),
          ],
        })),
      );
    }
  }
  if (design)
    assertAcyclic(
      design.artifacts.map((artifact) => ({
        id: artifact.id,
        dependencies: artifact.dependsOnArtifactIds ?? [],
      })),
    );
  return {
    ...base,
    ...(product ? { product } : {}),
    ...(design ? { design } : {}),
    features,
    newFeatures,
  };
}

export function resolveTileFeatureOperations(
  feature: TileNewFeature,
  cardId: string,
): readonly TileOperation[] {
  const resolve = (ref: TileRef): TileRef => ({
    ...ref,
    ...(ref.cardId === feature.id ? { cardId } : {}),
    ...(ref.kind === "feature" && ref.id === feature.id ? { id: cardId } : {}),
  });
  return feature.operations.map((operation) => ({
    ...operation,
    target: resolve(operation.target),
    ...(operation.source ? { source: resolve(operation.source) } : {}),
  }));
}
