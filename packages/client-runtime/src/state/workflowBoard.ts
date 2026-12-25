import {
  type EnvironmentId,
  type ProjectId,
  type ProjectWorkflowBoardSnapshot,
  ProductTargetRequestError,
  type WorkflowBoardSubscribeInput,
  WorkflowBoardRequestError,
  type WorkflowCardDetail,
  type WorkflowCardId,
  WS_METHODS,
} from "@legioncode/contracts";
import * as Cause from "effect/Cause";
import * as Effect from "effect/Effect";
import * as Option from "effect/Option";
import * as Schema from "effect/Schema";
import { AsyncResult, Atom, type AtomRegistry } from "effect/reactivity";

import type { EnvironmentRegistry } from "../connection/registry.ts";
import { createCommandPermissions } from "./commandPermissions.ts";
import {
  createAtomCommandScheduler,
  createEnvironmentGuardedRpcQueryAtomFamily,
  createEnvironmentRpcCommand,
  createEnvironmentRpcSubscriptionAtomFamily,
} from "./runtime.ts";

const isWorkflowBoardRequestError = Schema.is(WorkflowBoardRequestError);
const isProductTargetRequestError = Schema.is(ProductTargetRequestError);

function cardKey(environmentId: EnvironmentId, cardId: WorkflowCardId): string {
  return JSON.stringify([environmentId, cardId]);
}

function cardSummaryRefreshKey(
  snapshot: ProjectWorkflowBoardSnapshot,
  cardId: WorkflowCardId,
): string {
  const card = snapshot.cards.find((candidate) => candidate.cardId === cardId);
  return card === undefined
    ? "missing"
    : `${card.revision}:${card.updatedAt}:${snapshot.productRevision ?? "legacy"}`;
}

function cardArtifactVersion(card: WorkflowCardDetail): string {
  return `${card.revision}:${card.spec.specDigest ?? ""}:${card.wireframesDigest ?? ""}:${card.plan?.planDigest ?? ""}:${card.shipReadiness?.productSnapshotDigest ?? ""}:${card.artifactKeys.join(",")}`;
}

export function createWorkflowBoardEnvironmentAtoms<R, E>(
  runtime: Atom.AtomRuntime<EnvironmentRegistry | R, E>,
) {
  const getCardPermissions = createCommandPermissions(runtime, WS_METHODS.workflowBoardGetCard);
  const getArtifactPermissions = createCommandPermissions(
    runtime,
    WS_METHODS.workflowBoardGetArtifact,
  );
  const getCardDiffPermissions = createCommandPermissions(
    runtime,
    WS_METHODS.workflowBoardGetCardDiff,
  );
  const subscribePermissions = createCommandPermissions(runtime, WS_METHODS.workflowBoardSubscribe);
  const productTargetPermissions = createCommandPermissions(
    runtime,
    WS_METHODS.workflowBoardGetProductTarget,
  );
  const decisionDelegationsPermissions = createCommandPermissions(
    runtime,
    WS_METHODS.workflowBoardGetDecisionDelegations,
  );
  const reviewRemediationPermissions = createCommandPermissions(
    runtime,
    WS_METHODS.workflowBoardGetReviewRemediation,
  );
  const stageDraftAuthorizationPermissions = createCommandPermissions(
    runtime,
    WS_METHODS.workflowBoardGetStageDraftAuthorization,
  );
  const decisionGraphPermissions = createCommandPermissions(
    runtime,
    WS_METHODS.workflowBoardGetDecisionGraph,
  );
  const cliComponentAssurancePermissions = createCommandPermissions(
    runtime,
    WS_METHODS.workflowBoardPreviewCliComponentAssurance,
  );
  const cliComponentAssuranceSetPermissions = createCommandPermissions(
    runtime,
    WS_METHODS.workflowBoardGetCliComponentAssuranceSet,
  );
  const cliDecisionAdoptionPermissions = createCommandPermissions(
    runtime,
    WS_METHODS.workflowBoardPreviewCliDecisionAdoption,
  );
  const listDecisionsPermissions = createCommandPermissions(
    runtime,
    WS_METHODS.workflowBoardListDecisions,
  );
  const designPermissions = createCommandPermissions(runtime, WS_METHODS.workflowBoardGetDesign);
  const designSourcePermissions = createCommandPermissions(
    runtime,
    WS_METHODS.workflowBoardInspectDesignSources,
  );
  const requirementTracePermissions = createCommandPermissions(
    runtime,
    WS_METHODS.workflowBoardGetRequirementTracePage,
  );
  const releasePermissions = createCommandPermissions(runtime, WS_METHODS.workflowBoardGetRelease);
  const integrationRefPermissions = createCommandPermissions(
    runtime,
    WS_METHODS.workflowBoardPreviewIntegrationRef,
  );
  const objectivePermissions = createCommandPermissions(
    runtime,
    WS_METHODS.workflowBoardGetExecutionObjective,
  );

  const cardInvalidationAtom = Atom.family((key: string) =>
    Atom.make(0).pipe(Atom.withLabel(`environment-data:workflow-board:card-invalidation:${key}`)),
  );
  const cardArtifactVersionAtom = Atom.family((key: string) =>
    Atom.make("0").pipe(Atom.withLabel(`environment-data:workflow-board:artifact-version:${key}`)),
  );
  const productTargetInvalidationAtom = Atom.family((key: string) =>
    Atom.make(0).pipe(
      Atom.withLabel(`environment-data:workflow-board:product-target-invalidation:${key}`),
    ),
  );
  const designInvalidationAtom = Atom.family((key: string) =>
    Atom.make(0).pipe(Atom.withLabel(`environment-data:workflow-board:design-invalidation:${key}`)),
  );
  const releaseInvalidationAtom = Atom.family((key: string) =>
    Atom.make(0).pipe(
      Atom.withLabel(`environment-data:workflow-board:release-invalidation:${key}`),
    ),
  );
  const objectiveInvalidationAtom = Atom.family((key: string) =>
    Atom.make(0).pipe(
      Atom.withLabel(`environment-data:workflow-board:objective-invalidation:${key}`),
    ),
  );
  const lastSeenCardVersion = new Map<string, string>();

  const bumpCardInvalidation = (
    registry: AtomRegistry.AtomRegistry,
    environmentId: EnvironmentId,
    cardId: WorkflowCardId,
  ) => {
    const key = cardKey(environmentId, cardId);
    registry.set(cardInvalidationAtom(key), registry.get(cardInvalidationAtom(key)) + 1);
  };

  const bumpProjectInvalidation = (
    invalidationAtom: typeof productTargetInvalidationAtom,
    registry: AtomRegistry.AtomRegistry,
    environmentId: EnvironmentId,
    projectId: string,
  ) => {
    const atom = invalidationAtom(JSON.stringify([environmentId, projectId]));
    registry.set(atom, registry.get(atom) + 1);
  };

  const setCardArtifactVersion = (
    registry: AtomRegistry.AtomRegistry,
    environmentId: EnvironmentId,
    cardId: WorkflowCardId,
    version: string,
  ) => {
    const key = cardKey(environmentId, cardId);
    lastSeenCardVersion.set(key, version);
    registry.set(cardArtifactVersionAtom(key), version);
  };

  const boardSnapshot = createEnvironmentRpcSubscriptionAtomFamily(runtime, {
    label: "environment-data:workflow-board:snapshot",
    tag: WS_METHODS.workflowBoardSubscribe,
  });

  const productTarget = createEnvironmentGuardedRpcQueryAtomFamily(runtime, {
    label: "environment-data:workflow-board:product-target",
    tag: WS_METHODS.workflowBoardGetProductTarget,
    staleTimeMs: 30_000,
    refreshTrigger: ({ environmentId, input }) =>
      Atom.make((get) => {
        const invalidation = get(
          productTargetInvalidationAtom(JSON.stringify([environmentId, input.projectId])),
        );
        const permitted = get(productTargetPermissions.permissionAtom(environmentId));
        const snapshot = Option.getOrNull(
          AsyncResult.value(
            get(boardSnapshot({ environmentId, input: { projectId: input.projectId } })),
          ),
        );
        return `${invalidation}:${permitted}:${snapshot?.productRevision ?? "pending"}:${snapshot?.revision ?? "pending"}`;
      }),
  });

  const decisionDelegations = createEnvironmentGuardedRpcQueryAtomFamily(runtime, {
    label: "environment-data:workflow-board:decision-delegations",
    tag: WS_METHODS.workflowBoardGetDecisionDelegations,
    staleTimeMs: 10_000,
    refreshTrigger: ({ environmentId, input }) =>
      Atom.make((get) => {
        const permitted = get(decisionDelegationsPermissions.permissionAtom(environmentId));
        const invalidation = get(cardInvalidationAtom(cardKey(environmentId, input.cardId)));
        const card = Option.getOrNull(
          AsyncResult.value(get(cardDetail({ environmentId, input: { cardId: input.cardId } }))),
        );
        return `${permitted}:${invalidation}:${card?.revision ?? "pending"}:${card?.updatedAt ?? "pending"}`;
      }),
  });
  const decisionGraph = createEnvironmentGuardedRpcQueryAtomFamily(runtime, {
    label: "environment-data:workflow-board:decision-graph",
    tag: WS_METHODS.workflowBoardGetDecisionGraph,
    staleTimeMs: 10_000,
    refreshTrigger: ({ environmentId, input }) =>
      Atom.make((get) => {
        const permitted = get(decisionGraphPermissions.permissionAtom(environmentId));
        const invalidation = get(cardInvalidationAtom(cardKey(environmentId, input.cardId)));
        const card = Option.getOrNull(AsyncResult.value(get(cardDetail({ environmentId, input }))));
        return `${permitted}:${invalidation}:${card?.revision ?? "pending"}`;
      }),
  });
  const reviewRemediation = createEnvironmentGuardedRpcQueryAtomFamily(runtime, {
    label: "environment-data:workflow-board:review-remediation",
    tag: WS_METHODS.workflowBoardGetReviewRemediation,
    staleTimeMs: 0,
    refreshTrigger: ({ environmentId, input }) =>
      Atom.make((get) => {
        const invalidation = get(cardInvalidationAtom(cardKey(environmentId, input.cardId)));
        const card = Option.getOrNull(AsyncResult.value(get(cardDetail({ environmentId, input }))));
        return `${invalidation}:${card?.revision ?? "pending"}:${card?.updatedAt ?? "pending"}`;
      }),
  });
  const stageDraftAuthorization = createEnvironmentGuardedRpcQueryAtomFamily(runtime, {
    label: "environment-data:workflow-board:stage-draft-authorization",
    tag: WS_METHODS.workflowBoardGetStageDraftAuthorization,
    staleTimeMs: 0,
    refreshTrigger: ({ environmentId, input }) =>
      cardInvalidationAtom(cardKey(environmentId, input.cardId)),
  });
  const cliDecisionAdoption = createEnvironmentGuardedRpcQueryAtomFamily(runtime, {
    label: "environment-data:workflow-board:cli-decision-adoption",
    tag: WS_METHODS.workflowBoardPreviewCliDecisionAdoption,
    staleTimeMs: 0,
    refreshTrigger: ({ environmentId, input }) =>
      Atom.make((get) => {
        const permitted = get(cliDecisionAdoptionPermissions.permissionAtom(environmentId));
        const invalidation = get(cardInvalidationAtom(cardKey(environmentId, input.cardId)));
        const card = Option.getOrNull(AsyncResult.value(get(cardDetail({ environmentId, input }))));
        return `${permitted}:${invalidation}:${card?.revision ?? "pending"}`;
      }),
  });

  const cliComponentAssurance = createEnvironmentGuardedRpcQueryAtomFamily(runtime, {
    label: "environment-data:workflow-board:cli-component-assurance",
    tag: WS_METHODS.workflowBoardPreviewCliComponentAssurance,
    staleTimeMs: 0,
    refreshTrigger: ({ environmentId, input }) =>
      Atom.make((get) => {
        const permitted = get(cliComponentAssurancePermissions.permissionAtom(environmentId));
        const invalidation = get(cardInvalidationAtom(cardKey(environmentId, input.cardId)));
        const card = Option.getOrNull(
          AsyncResult.value(
            get(
              cardDetail({
                environmentId,
                input: { projectId: input.projectId, cardId: input.cardId },
              }),
            ),
          ),
        );
        return `${permitted}:${invalidation}:${card?.revision ?? "pending"}:${card?.updatedAt ?? "pending"}`;
      }),
  });

  const cliComponentAssuranceSet = createEnvironmentGuardedRpcQueryAtomFamily(runtime, {
    label: "environment-data:workflow-board:cli-component-assurance-set",
    tag: WS_METHODS.workflowBoardGetCliComponentAssuranceSet,
    staleTimeMs: 0,
    refreshTrigger: ({ environmentId, input }) =>
      Atom.make((get) => {
        const invalidation = get(cardInvalidationAtom(cardKey(environmentId, input.cardId)));
        const card = Option.getOrNull(AsyncResult.value(get(cardDetail({ environmentId, input }))));
        return `${invalidation}:${card?.revision ?? "pending"}:${card?.updatedAt ?? "pending"}`;
      }),
  });
  const previewCliComponentAssuranceSet = createEnvironmentGuardedRpcQueryAtomFamily(runtime, {
    label: "environment-data:workflow-board:preview-cli-component-assurance-set",
    tag: WS_METHODS.workflowBoardPreviewCliComponentAssuranceSet,
    staleTimeMs: 0,
    refreshTrigger: ({ environmentId, input }) =>
      cardInvalidationAtom(cardKey(environmentId, input.cardId)),
  });
  const previewCliVerificationOutput = createEnvironmentGuardedRpcQueryAtomFamily(runtime, {
    label: "environment-data:workflow-board:preview-cli-verification-output",
    tag: WS_METHODS.workflowBoardPreviewCliVerificationOutput,
    staleTimeMs: 0,
    refreshTrigger: ({ environmentId, input }) =>
      Atom.make((get) => {
        const invalidation = get(cardInvalidationAtom(cardKey(environmentId, input.cardId)));
        const card = Option.getOrNull(AsyncResult.value(get(cardDetail({ environmentId, input }))));
        return `${invalidation}:${card?.revision ?? "pending"}`;
      }),
  });
  const cliVerificationOutputHistory = createEnvironmentGuardedRpcQueryAtomFamily(runtime, {
    label: "environment-data:workflow-board:cli-verification-output-history",
    tag: WS_METHODS.workflowBoardGetCliVerificationOutputHistory,
    staleTimeMs: 0,
    refreshTrigger: ({ environmentId, input }) =>
      cardInvalidationAtom(cardKey(environmentId, input.cardId)),
  });
  const previewCliTitleReconciliation = createEnvironmentGuardedRpcQueryAtomFamily(runtime, {
    label: "environment-data:workflow-board:preview-cli-title-reconciliation",
    tag: WS_METHODS.workflowBoardPreviewCliTitleReconciliation,
    staleTimeMs: 0,
    refreshTrigger: ({ environmentId, input }) =>
      cardInvalidationAtom(cardKey(environmentId, input.cardId)),
  });
  const cliTitleReconciliationHistory = createEnvironmentGuardedRpcQueryAtomFamily(runtime, {
    label: "environment-data:workflow-board:cli-title-reconciliation-history",
    tag: WS_METHODS.workflowBoardGetCliTitleReconciliationHistory,
    staleTimeMs: 0,
    refreshTrigger: ({ environmentId, input }) =>
      cardInvalidationAtom(cardKey(environmentId, input.cardId)),
  });
  const cliTitleSourceReviewHistory = createEnvironmentGuardedRpcQueryAtomFamily(runtime, {
    label: "environment-data:workflow-board:cli-title-source-review-history",
    tag: WS_METHODS.workflowBoardGetCliTitleSourceReviewHistory,
    staleTimeMs: 0,
    refreshTrigger: ({ environmentId, input }) =>
      cardInvalidationAtom(cardKey(environmentId, input.cardId)),
  });
  const previewCliSourceReturn = createEnvironmentGuardedRpcQueryAtomFamily(runtime, {
    label: "environment-data:workflow-board:preview-cli-source-return",
    tag: WS_METHODS.workflowBoardPreviewCliSourceReturn,
    staleTimeMs: 0,
    refreshTrigger: ({ environmentId, input }) =>
      cardInvalidationAtom(cardKey(environmentId, input.cardId)),
  });
  const cliSourceReturnHistory = createEnvironmentGuardedRpcQueryAtomFamily(runtime, {
    label: "environment-data:workflow-board:cli-source-return-history",
    tag: WS_METHODS.workflowBoardGetCliSourceReturnHistory,
    staleTimeMs: 0,
    refreshTrigger: ({ environmentId, input }) =>
      cardInvalidationAtom(cardKey(environmentId, input.cardId)),
  });
  const previewCliOriginalSourceRestoration = createEnvironmentGuardedRpcQueryAtomFamily(runtime, {
    label: "environment-data:workflow-board:preview-cli-original-source-restoration",
    tag: WS_METHODS.workflowBoardPreviewCliOriginalSourceRestoration,
    staleTimeMs: 0,
    refreshTrigger: ({ environmentId, input }) =>
      cardInvalidationAtom(cardKey(environmentId, input.cardId)),
  });
  const assessIntakeSources = createEnvironmentGuardedRpcQueryAtomFamily(runtime, {
    label: "environment-data:workflow-board:assess-intake-sources",
    tag: WS_METHODS.workflowBoardAssessIntakeSources,
    staleTimeMs: 0,
  });
  const cardScopedReadRefresh = ({
    environmentId,
    input: { projectId, cardId },
  }: {
    readonly environmentId: EnvironmentId;
    readonly input: { readonly projectId: ProjectId; readonly cardId: WorkflowCardId };
  }) =>
    Atom.make((get) => {
      const invalidation = get(cardInvalidationAtom(cardKey(environmentId, cardId)));
      const card = Option.getOrNull(
        AsyncResult.value(get(cardDetail({ environmentId, input: { projectId, cardId } }))),
      );
      return `${invalidation}:${card?.revision ?? "pending"}`;
    });
  const decisionInvestigationProbeState = createEnvironmentGuardedRpcQueryAtomFamily(runtime, {
    label: "environment-data:workflow-board:decision-investigation-probe-state",
    tag: WS_METHODS.workflowBoardGetDecisionInvestigationProbeState,
    staleTimeMs: 0,
    refreshTrigger: cardScopedReadRefresh,
  });
  const previewDecisionRevision = createEnvironmentGuardedRpcQueryAtomFamily(runtime, {
    label: "environment-data:workflow-board:preview-decision-revision",
    tag: WS_METHODS.workflowBoardPreviewDecisionRevision,
    staleTimeMs: 0,
  });
  const decisionRevisionHistory = createEnvironmentGuardedRpcQueryAtomFamily(runtime, {
    label: "environment-data:workflow-board:decision-revision-history",
    tag: WS_METHODS.workflowBoardDecisionRevisionHistory,
    staleTimeMs: 0,
    refreshTrigger: cardScopedReadRefresh,
  });
  const cliOriginalSourceRestorationHistory = createEnvironmentGuardedRpcQueryAtomFamily(runtime, {
    label: "environment-data:workflow-board:cli-original-source-restoration-history",
    tag: WS_METHODS.workflowBoardGetCliOriginalSourceRestorationHistory,
    staleTimeMs: 0,
    refreshTrigger: ({ environmentId, input }) =>
      cardInvalidationAtom(cardKey(environmentId, input.cardId)),
  });

  const listDecisions = createEnvironmentGuardedRpcQueryAtomFamily(runtime, {
    label: "environment-data:workflow-board:decisions",
    tag: WS_METHODS.workflowBoardListDecisions,
    staleTimeMs: 30_000,
    refreshTrigger: ({ environmentId, input }) =>
      Atom.make((get) => {
        const permitted = get(listDecisionsPermissions.permissionAtom(environmentId));
        const snapshot = Option.getOrNull(
          AsyncResult.value(
            get(boardSnapshot({ environmentId, input: { projectId: input.projectId } })),
          ),
        );
        return `${permitted}:${snapshot?.revision ?? "pending"}:${snapshot?.productRevision ?? "pending"}`;
      }),
  });

  const design = createEnvironmentGuardedRpcQueryAtomFamily(runtime, {
    label: "environment-data:workflow-board:design",
    tag: WS_METHODS.workflowBoardGetDesign,
    staleTimeMs: 30_000,
    refreshTrigger: ({ environmentId, input }) =>
      Atom.make((get) => {
        const invalidation = get(
          designInvalidationAtom(JSON.stringify([environmentId, input.projectId])),
        );
        const permitted = get(designPermissions.permissionAtom(environmentId));
        const snapshot = Option.getOrNull(
          AsyncResult.value(get(boardSnapshot({ environmentId, input }))),
        );
        return `${invalidation}:${permitted}:${snapshot?.designRevision ?? "pending"}:${snapshot?.productRevision ?? "pending"}`;
      }),
  });

  const requirementTracePage = createEnvironmentGuardedRpcQueryAtomFamily(runtime, {
    label: "environment-data:workflow-board:requirement-trace-page",
    tag: WS_METHODS.workflowBoardGetRequirementTracePage,
    staleTimeMs: 30_000,
    refreshTrigger: ({ environmentId, input }) =>
      Atom.make((get) => {
        const permitted = get(requirementTracePermissions.permissionAtom(environmentId));
        const snapshot = Option.getOrNull(
          AsyncResult.value(
            get(boardSnapshot({ environmentId, input: { projectId: input.projectId } })),
          ),
        );
        const invalidation = get(
          releaseInvalidationAtom(JSON.stringify([environmentId, input.projectId])),
        );
        return `${permitted}:${invalidation}:${snapshot?.revision ?? "pending"}:${snapshot?.productRevision ?? "pending"}`;
      }),
  });

  const release = createEnvironmentGuardedRpcQueryAtomFamily(runtime, {
    label: "environment-data:workflow-board:release",
    tag: WS_METHODS.workflowBoardGetRelease,
    staleTimeMs: 30_000,
    refreshTrigger: ({ environmentId, input }) =>
      Atom.make((get) => {
        const invalidation = get(
          releaseInvalidationAtom(JSON.stringify([environmentId, input.projectId])),
        );
        const permitted = get(releasePermissions.permissionAtom(environmentId));
        const snapshot = Option.getOrNull(
          AsyncResult.value(get(boardSnapshot({ environmentId, input }))),
        );
        return `${invalidation}:${permitted}:${snapshot?.releaseRevision ?? "pending"}:${snapshot?.productRevision ?? "pending"}:${snapshot?.designRevision ?? "pending"}:${snapshot?.revision ?? "pending"}`;
      }),
  });

  const previewIntegrationRef = createEnvironmentGuardedRpcQueryAtomFamily(runtime, {
    label: "environment-data:workflow-board:preview-integration-ref",
    tag: WS_METHODS.workflowBoardPreviewIntegrationRef,
    staleTimeMs: 0,
    refreshTrigger: ({ environmentId, input }) =>
      Atom.make((get) => {
        const invalidation = get(
          releaseInvalidationAtom(JSON.stringify([environmentId, input.projectId])),
        );
        const permitted = get(integrationRefPermissions.permissionAtom(environmentId));
        const snapshot = Option.getOrNull(
          AsyncResult.value(
            get(boardSnapshot({ environmentId, input: { projectId: input.projectId } })),
          ),
        );
        return `${invalidation}:${permitted}:${snapshot?.releaseRevision ?? "pending"}:${snapshot?.productRevision ?? "pending"}`;
      }),
  });

  const integrationRefRecovery = createEnvironmentGuardedRpcQueryAtomFamily(runtime, {
    label: "environment-data:workflow-board:integration-ref-recovery",
    tag: WS_METHODS.workflowBoardIntegrationRefRecovery,
    staleTimeMs: 0,
    refreshTrigger: ({ environmentId, input }) =>
      releaseInvalidationAtom(JSON.stringify([environmentId, input.projectId])),
  });

  const localDeliveryTarget = createEnvironmentGuardedRpcQueryAtomFamily(runtime, {
    label: "environment-data:workflow-board:local-delivery-target",
    tag: WS_METHODS.workflowBoardGetLocalDeliveryTarget,
    staleTimeMs: 0,
  });

  const executionObjective = createEnvironmentGuardedRpcQueryAtomFamily(runtime, {
    label: "environment-data:workflow-board:objective",
    tag: WS_METHODS.workflowBoardGetExecutionObjective,
    staleTimeMs: 30_000,
    refreshTrigger: ({ environmentId, input }) =>
      Atom.make((get) => {
        const permitted = get(objectivePermissions.permissionAtom(environmentId));
        const invalidation = get(
          objectiveInvalidationAtom(JSON.stringify([environmentId, input.projectId])),
        );
        const snapshot = Option.getOrNull(
          AsyncResult.value(get(boardSnapshot({ environmentId, input }))),
        );
        return `${invalidation}:${permitted}:${snapshot?.objectiveVersion ?? "pending"}`;
      }),
  });

  const cardDetail = createEnvironmentGuardedRpcQueryAtomFamily(runtime, {
    label: "environment-data:workflow-board:card",
    tag: WS_METHODS.workflowBoardGetCard,
    staleTimeMs: 30_000,
    onAnswer: (target, card, registry) =>
      Effect.sync(() => {
        const key = cardKey(target.environmentId, card.cardId);
        const version = cardArtifactVersion(card);
        const previous = lastSeenCardVersion.get(key);
        lastSeenCardVersion.set(key, version);
        if (previous !== undefined && previous !== version) {
          registry.set(cardArtifactVersionAtom(key), version);
        }
      }),
    refreshTrigger: ({ environmentId, input }, query) =>
      Atom.make((get) => {
        const invalidation = get(cardInvalidationAtom(cardKey(environmentId, input.cardId)));
        const permitted = get(getCardPermissions.permissionAtom(environmentId));
        if (input.projectId === undefined) {
          return `${invalidation}:${permitted}`;
        }
        const snapshot = AsyncResult.value(
          get(boardSnapshot({ environmentId, input: { projectId: input.projectId } })),
        );
        const snapshotKey = Option.isSome(snapshot)
          ? cardSummaryRefreshKey(snapshot.value, input.cardId)
          : Option.match(AsyncResult.value(get.once(query)), {
              onNone: () => "pending",
              onSome: (current) => `${current.revision}:${current.updatedAt}`,
            });
        return `${invalidation}:${permitted}:${snapshotKey}`;
      }),
  });

  const artifact = createEnvironmentGuardedRpcQueryAtomFamily(runtime, {
    label: "environment-data:workflow-board:artifact",
    tag: WS_METHODS.workflowBoardGetArtifact,
    staleTimeMs: 30_000,
    refreshTrigger: ({ environmentId, input }) =>
      Atom.make(
        (get) =>
          `${get(cardInvalidationAtom(cardKey(environmentId, input.cardId)))}:${get(cardArtifactVersionAtom(cardKey(environmentId, input.cardId)))}:${get(getArtifactPermissions.permissionAtom(environmentId))}`,
      ),
  });

  const cardDiff = createEnvironmentGuardedRpcQueryAtomFamily(runtime, {
    label: "environment-data:workflow-board:card-diff",
    tag: WS_METHODS.workflowBoardGetCardDiff,
    staleTimeMs: 5_000,
    refreshTrigger: ({ environmentId, input }) =>
      Atom.make(
        (get) =>
          `${get(cardInvalidationAtom(cardKey(environmentId, input.cardId)))}:${get(cardArtifactVersionAtom(cardKey(environmentId, input.cardId)))}:${get(getCardDiffPermissions.permissionAtom(environmentId))}`,
      ),
  });

  const refreshCardOnRevisionConflict = (
    target: {
      readonly environmentId: EnvironmentId;
      readonly input: { readonly cardId: WorkflowCardId };
    },
    registry: AtomRegistry.AtomRegistry,
    exit: { readonly _tag: "Success" | "Failure"; readonly cause?: Cause.Cause<unknown> },
  ) =>
    Effect.sync(() => {
      if (exit._tag !== "Failure" || exit.cause === undefined) return;
      const error = Option.getOrNull(Cause.findErrorOption(exit.cause));
      if (
        isWorkflowBoardRequestError(error) &&
        (error.code === "revision_conflict" ||
          error.code === "external_edit_detected" ||
          error.code === "digest_mismatch" ||
          error.code === "contract_conflict")
      ) {
        bumpCardInvalidation(registry, target.environmentId, target.input.cardId);
      }
    });

  const boardScheduler = createAtomCommandScheduler();

  const invalidateLocalDelivery = (
    {
      environmentId,
      input,
    }: { readonly environmentId: EnvironmentId; readonly input: WorkflowBoardSubscribeInput },
    registry: AtomRegistry.AtomRegistry,
  ) =>
    Effect.sync(() =>
      bumpProjectInvalidation(releaseInvalidationAtom, registry, environmentId, input.projectId),
    );

  const refreshProjectOnConflict =
    (invalidationAtom: typeof productTargetInvalidationAtom) =>
    (
      {
        environmentId,
        input,
      }: {
        readonly environmentId: EnvironmentId;
        readonly input: WorkflowBoardSubscribeInput;
      },
      registry: AtomRegistry.AtomRegistry,
      exit: { readonly _tag: "Success" | "Failure"; readonly cause?: Cause.Cause<unknown> },
    ) =>
      Effect.sync(() => {
        if (exit._tag !== "Failure" || exit.cause === undefined) return;
        const error = Option.getOrNull(Cause.findErrorOption(exit.cause));
        if (
          isProductTargetRequestError(error) &&
          (error.code === "revision_conflict" ||
            error.code === "baseline_conflict" ||
            error.code === "command_conflict")
        ) {
          bumpProjectInvalidation(invalidationAtom, registry, environmentId, input.projectId);
        }
      });

  const cardMutationKey = ({
    environmentId,
    input,
  }: {
    readonly environmentId: EnvironmentId;
    readonly input: { readonly cardId: WorkflowCardId };
  }) => JSON.stringify([environmentId, input.cardId]);

  const decisionProposalCardTarget = ({
    environmentId,
    input,
  }: {
    readonly environmentId: EnvironmentId;
    readonly input: { readonly subject: { readonly cardId: WorkflowCardId } };
  }) => ({ environmentId, input: input.subject });

  const invalidateCard = (
    {
      environmentId,
      input,
    }: {
      readonly environmentId: EnvironmentId;
      readonly input: { readonly cardId: WorkflowCardId };
    },
    registry: AtomRegistry.AtomRegistry,
  ) => Effect.sync(() => bumpCardInvalidation(registry, environmentId, input.cardId));

  const onCardMutationSuccess = (
    {
      environmentId,
      input,
    }: {
      readonly environmentId: EnvironmentId;
      readonly input: { readonly cardId: WorkflowCardId };
    },
    registry: AtomRegistry.AtomRegistry,
    result: { readonly card: WorkflowCardDetail },
  ) =>
    Effect.sync(() => {
      setCardArtifactVersion(
        registry,
        environmentId,
        input.cardId,
        cardArtifactVersion(result.card),
      );
      bumpCardInvalidation(registry, environmentId, input.cardId);
    });

  return {
    boardSnapshot,
    productTarget,
    listDecisions,
    decisionDelegations,
    decisionDelegationsPermissionAtom: decisionDelegationsPermissions.permissionAtom,
    decisionGraph,
    reviewRemediation,
    reviewRemediationReadPermissionAtom: reviewRemediationPermissions.permissionAtom,
    stageDraftAuthorization,
    stageDraftAuthorizationPermissionAtom: stageDraftAuthorizationPermissions.permissionAtom,
    cliComponentAssurance,
    cliComponentAssuranceReadPermissionAtom: cliComponentAssurancePermissions.permissionAtom,
    cliComponentAssuranceSet,
    previewCliComponentAssuranceSet,
    cliComponentAssuranceSetReadPermissionAtom: cliComponentAssuranceSetPermissions.permissionAtom,
    previewCliVerificationOutput,
    cliVerificationOutputHistory,
    previewCliTitleReconciliation,
    cliTitleReconciliationHistory,
    cliTitleSourceReviewHistory,
    previewCliSourceReturn,
    cliSourceReturnHistory,
    previewCliOriginalSourceRestoration,
    cliOriginalSourceRestorationHistory,
    assessIntakeSources,
    decisionInvestigationProbeState,
    previewDecisionRevision,
    decisionRevisionHistory,
    localDeliveryTarget,
    cliDecisionAdoption,
    cliDecisionAdoptionReadPermissionAtom: cliDecisionAdoptionPermissions.permissionAtom,
    decisionGraphPermissionAtom: decisionGraphPermissions.permissionAtom,
    setDecisionGraph: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:set-decision-graph",
      tag: WS_METHODS.workflowBoardSetDecisionGraph,
      scheduler: boardScheduler,
      concurrency: { mode: "serial", key: cardMutationKey },
      onSettled: refreshCardOnRevisionConflict,
      onSuccess: ({ environmentId, input }, registry) =>
        Effect.sync(() => bumpCardInvalidation(registry, environmentId, input.cardId)),
    }),
    manageDecisionDelegation: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:manage-decision-delegation",
      tag: WS_METHODS.workflowBoardManageDecisionDelegation,
      scheduler: boardScheduler,
      concurrency: { mode: "serial", key: cardMutationKey },
      onSettled: refreshCardOnRevisionConflict,
      onSuccess: ({ environmentId, input }, registry) =>
        Effect.sync(() => bumpCardInvalidation(registry, environmentId, input.cardId)),
    }),
    requirementTracePage,
    design,
    designSourceReadPermissionAtom: designSourcePermissions.permissionAtom,
    inspectDesignSources: createEnvironmentGuardedRpcQueryAtomFamily(runtime, {
      label: "environment-data:workflow-board:inspect-design-sources",
      tag: WS_METHODS.workflowBoardInspectDesignSources,
      staleTimeMs: 0,
    }),
    release,
    previewIntegrationRef,
    integrationRefRecovery,
    integrationRefReadPermissionAtom: integrationRefPermissions.permissionAtom,
    executionObjective,
    exportProductIntent: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:export-product-intent",
      tag: WS_METHODS.workflowBoardExportProductIntent,
      scheduler: boardScheduler,
      concurrency: {
        mode: "latest",
        key: ({ environmentId, input }) => JSON.stringify([environmentId, input.projectId]),
      },
    }),
    productTargetReadPermissionAtom: productTargetPermissions.permissionAtom,
    releaseReadPermissionAtom: releasePermissions.permissionAtom,
    applyProductCommand: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:apply-product-command",
      tag: WS_METHODS.workflowBoardApplyProductCommand,
      scheduler: boardScheduler,
      concurrency: {
        mode: "serial",
        key: ({ environmentId, input }) => JSON.stringify([environmentId, input.projectId]),
      },
      onSuccess: ({ environmentId, input }, registry) =>
        Effect.sync(() =>
          bumpProjectInvalidation(
            productTargetInvalidationAtom,
            registry,
            environmentId,
            input.projectId,
          ),
        ),
      onSettled: refreshProjectOnConflict(productTargetInvalidationAtom),
    }),
    applyDesignCommand: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:apply-design-command",
      tag: WS_METHODS.workflowBoardApplyDesignCommand,
      scheduler: boardScheduler,
      concurrency: {
        mode: "serial",
        key: ({ environmentId, input }) => JSON.stringify([environmentId, input.projectId]),
      },
      onSuccess: ({ environmentId, input }, registry) =>
        Effect.sync(() =>
          bumpProjectInvalidation(designInvalidationAtom, registry, environmentId, input.projectId),
        ),
      onSettled: refreshProjectOnConflict(designInvalidationAtom),
    }),
    applyReleaseCommand: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:apply-release-command",
      tag: WS_METHODS.workflowBoardApplyReleaseCommand,
      scheduler: boardScheduler,
      concurrency: {
        mode: "serial",
        key: ({ environmentId, input }) => JSON.stringify([environmentId, input.projectId]),
      },
      onSuccess: ({ environmentId, input }, registry) =>
        Effect.sync(() =>
          bumpProjectInvalidation(
            releaseInvalidationAtom,
            registry,
            environmentId,
            input.projectId,
          ),
        ),
      onSettled: refreshProjectOnConflict(releaseInvalidationAtom),
    }),
    runReleaseNativeCheck: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:run-release-native-check",
      tag: WS_METHODS.workflowBoardRunReleaseNativeCheck,
      scheduler: boardScheduler,
      concurrency: {
        mode: "serial",
        key: ({ environmentId, input }) => JSON.stringify([environmentId, input.projectId]),
      },
      onSuccess: ({ environmentId, input }, registry) =>
        Effect.sync(() =>
          bumpProjectInvalidation(
            releaseInvalidationAtom,
            registry,
            environmentId,
            input.projectId,
          ),
        ),
      onSettled: refreshProjectOnConflict(releaseInvalidationAtom),
    }),
    runLocalDelivery: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:run-local-delivery",
      tag: WS_METHODS.workflowBoardRunLocalDelivery,
      scheduler: boardScheduler,
      concurrency: {
        mode: "serial",
        key: ({ environmentId, input }) => JSON.stringify([environmentId, input.projectId]),
      },
      onSettled: invalidateLocalDelivery,
    }),
    reconcileLocalDelivery: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:reconcile-local-delivery",
      tag: WS_METHODS.workflowBoardReconcileLocalDelivery,
      scheduler: boardScheduler,
      concurrency: {
        mode: "serial",
        key: ({ environmentId, input }) => JSON.stringify([environmentId, input.projectId]),
      },
      onSettled: invalidateLocalDelivery,
    }),
    advanceIntegrationRef: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:advance-integration-ref",
      tag: WS_METHODS.workflowBoardAdvanceIntegrationRef,
      scheduler: boardScheduler,
      concurrency: {
        mode: "serial",
        key: ({ environmentId, input }) => JSON.stringify([environmentId, input.projectId]),
      },
      onSuccess: ({ environmentId, input }, registry) =>
        Effect.sync(() =>
          bumpProjectInvalidation(
            releaseInvalidationAtom,
            registry,
            environmentId,
            input.projectId,
          ),
        ),
    }),
    integrationRefReconcile: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:reconcile-integration-ref",
      tag: WS_METHODS.workflowBoardReconcileIntegrationRef,
      scheduler: boardScheduler,
      concurrency: {
        mode: "serial",
        key: ({ environmentId, input }) => JSON.stringify([environmentId, input.projectId]),
      },
      onSuccess: ({ environmentId, input }, registry) =>
        Effect.sync(() =>
          bumpProjectInvalidation(
            releaseInvalidationAtom,
            registry,
            environmentId,
            input.projectId,
          ),
        ),
    }),
    applyExecutionObjectiveCommand: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:apply-objective-command",
      tag: WS_METHODS.workflowBoardApplyExecutionObjectiveCommand,
      scheduler: boardScheduler,
      concurrency: {
        mode: "serial",
        key: ({ environmentId, input }) => JSON.stringify([environmentId, input.projectId]),
      },
      onSuccess: ({ environmentId, input }, registry) =>
        Effect.sync(() =>
          bumpProjectInvalidation(
            objectiveInvalidationAtom,
            registry,
            environmentId,
            input.projectId,
          ),
        ),
      onSettled: refreshProjectOnConflict(objectiveInvalidationAtom),
    }),
    cardDetail,
    artifact,
    cardDiff,
    readPermissionAtom: subscribePermissions.permissionAtom,
    invalidateCard: bumpCardInvalidation,
    previewCliImport: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:preview-cli-import",
      tag: WS_METHODS.workflowBoardPreviewCliImport,
      scheduler: boardScheduler,
      concurrency: {
        mode: "latest",
        key: ({ environmentId, input }) =>
          JSON.stringify([environmentId, input.projectId, input.cliDir?.trim() || ".legion-cli"]),
      },
    }),
    applyCliImport: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:apply-cli-import",
      tag: WS_METHODS.workflowBoardApplyCliImport,
      scheduler: boardScheduler,
      concurrency: {
        mode: "serial",
        key: ({ environmentId, input }) => JSON.stringify([environmentId, input.projectId]),
      },
      onSuccess: ({ environmentId }, registry, result) =>
        Effect.sync(() => {
          setCardArtifactVersion(
            registry,
            environmentId,
            result.cardId,
            cardArtifactVersion(result.card),
          );
          bumpCardInvalidation(registry, environmentId, result.cardId);
        }),
    }),
    adoptAssessedCliDraft: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:adopt-assessed-cli-draft",
      tag: WS_METHODS.workflowBoardAdoptAssessedCliDraft,
      scheduler: boardScheduler,
      concurrency: {
        mode: "serial",
        key: ({ environmentId, input }) =>
          JSON.stringify([environmentId, input.draft.source.projectId]),
      },
      onSuccess: ({ environmentId }, registry, result) =>
        Effect.sync(() => {
          setCardArtifactVersion(
            registry,
            environmentId,
            result.cardId,
            cardArtifactVersion(result.card),
          );
          bumpCardInvalidation(registry, environmentId, result.cardId);
        }),
    }),
    confirmCliSpecMapping: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:confirm-cli-spec-mapping",
      tag: WS_METHODS.workflowBoardConfirmCliSpecMapping,
      scheduler: boardScheduler,
      concurrency: { mode: "serial", key: cardMutationKey },
      onSuccess: ({ environmentId, input }, registry) =>
        Effect.sync(() => bumpCardInvalidation(registry, environmentId, input.cardId)),
      onSettled: refreshCardOnRevisionConflict,
    }),
    confirmCliPlanMapping: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:confirm-cli-plan-mapping",
      tag: WS_METHODS.workflowBoardConfirmCliPlanMapping,
      scheduler: boardScheduler,
      concurrency: { mode: "serial", key: cardMutationKey },
      onSuccess: ({ environmentId, input }, registry) =>
        Effect.sync(() => bumpCardInvalidation(registry, environmentId, input.cardId)),
      onSettled: refreshCardOnRevisionConflict,
    }),
    completeCliMethodCatalog: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:complete-cli-method-catalog",
      tag: WS_METHODS.workflowBoardCompleteCliMethodCatalog,
      scheduler: boardScheduler,
      concurrency: { mode: "serial", key: cardMutationKey },
      onSuccess: ({ environmentId, input }, registry) =>
        Effect.sync(() => bumpCardInvalidation(registry, environmentId, input.cardId)),
      onSettled: refreshCardOnRevisionConflict,
    }),
    adoptCliDecisionGraph: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:adopt-cli-decision-graph",
      tag: WS_METHODS.workflowBoardAdoptCliDecisionGraph,
      scheduler: boardScheduler,
      concurrency: { mode: "serial", key: cardMutationKey },
      onSuccess: ({ environmentId, input }, registry) =>
        Effect.sync(() => bumpCardInvalidation(registry, environmentId, input.cardId)),
      onSettled: refreshCardOnRevisionConflict,
    }),
    selectCliComparisonOption: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:select-cli-comparison-option",
      tag: WS_METHODS.workflowBoardSelectCliComparisonOption,
      scheduler: boardScheduler,
      concurrency: { mode: "serial", key: cardMutationKey },
      onSuccess: onCardMutationSuccess,
      onSettled: refreshCardOnRevisionConflict,
    }),
    bindCliComponentAssurance: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:bind-cli-component-assurance",
      tag: WS_METHODS.workflowBoardBindCliComponentAssurance,
      scheduler: boardScheduler,
      concurrency: { mode: "serial", key: cardMutationKey },
      onSuccess: ({ environmentId, input }, registry) =>
        Effect.sync(() => bumpCardInvalidation(registry, environmentId, input.cardId)),
      onSettled: refreshCardOnRevisionConflict,
    }),
    bindCliComponentAssuranceSet: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:bind-cli-component-assurance-set",
      tag: WS_METHODS.workflowBoardBindCliComponentAssuranceSet,
      scheduler: boardScheduler,
      concurrency: { mode: "serial", key: cardMutationKey },
      onSuccess: invalidateCard,
      onSettled: refreshCardOnRevisionConflict,
    }),
    runCliComponentAssurance: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:run-cli-component-assurance",
      tag: WS_METHODS.workflowBoardRunCliComponentAssurance,
      scheduler: boardScheduler,
      concurrency: { mode: "serial", key: cardMutationKey },
      onSuccess: ({ environmentId, input }, registry) =>
        Effect.sync(() => bumpCardInvalidation(registry, environmentId, input.cardId)),
      onSettled: refreshCardOnRevisionConflict,
    }),
    runCliVerificationOutput: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:run-cli-verification-output",
      tag: WS_METHODS.workflowBoardRunCliVerificationOutput,
      scheduler: boardScheduler,
      concurrency: { mode: "serial", key: cardMutationKey },
      onSuccess: invalidateCard,
      onSettled: refreshCardOnRevisionConflict,
    }),
    acceptCliTitleReconciliation: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:accept-cli-title-reconciliation",
      tag: WS_METHODS.workflowBoardAcceptCliTitleReconciliation,
      scheduler: boardScheduler,
      concurrency: {
        mode: "serial",
        key: ({ environmentId, input }) => cardMutationKey({ environmentId, input: input.subject }),
      },
      onSuccess: ({ environmentId, input }, registry) =>
        invalidateCard({ environmentId, input: input.subject }, registry),
      onSettled: ({ environmentId, input }, registry, exit) =>
        refreshCardOnRevisionConflict({ environmentId, input: input.subject }, registry, exit),
    }),
    proposeCliTitleSourceRevision: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:propose-cli-title-source-revision",
      tag: WS_METHODS.workflowBoardProposeCliTitleSourceRevision,
      scheduler: boardScheduler,
      concurrency: {
        mode: "serial",
        key: ({ environmentId, input }) => cardMutationKey({ environmentId, input: input.subject }),
      },
      onSettled: ({ environmentId, input }, registry, exit) =>
        refreshCardOnRevisionConflict({ environmentId, input: input.subject }, registry, exit),
    }),
    reviewCliTitleSourceRevision: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:review-cli-title-source-revision",
      tag: WS_METHODS.workflowBoardReviewCliTitleSourceRevision,
      scheduler: boardScheduler,
      concurrency: {
        mode: "serial",
        key: ({ environmentId, input }) =>
          cardMutationKey({ environmentId, input: input.proposal.proof.receipt.subject }),
      },
      onSuccess: ({ environmentId, input }, registry) =>
        invalidateCard({ environmentId, input: input.proposal.proof.receipt.subject }, registry),
      onSettled: ({ environmentId, input }, registry, exit) =>
        refreshCardOnRevisionConflict(
          { environmentId, input: input.proposal.proof.receipt.subject },
          registry,
          exit,
        ),
    }),
    returnCliSourceForRevision: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:return-cli-source-for-revision",
      tag: WS_METHODS.workflowBoardReturnCliSourceForRevision,
      scheduler: boardScheduler,
      concurrency: {
        mode: "serial",
        key: ({ environmentId, input }) => cardMutationKey({ environmentId, input: input.subject }),
      },
      onSuccess: ({ environmentId, input }, registry) =>
        invalidateCard({ environmentId, input: input.subject }, registry),
      onSettled: ({ environmentId, input }, registry, exit) =>
        refreshCardOnRevisionConflict({ environmentId, input: input.subject }, registry, exit),
    }),
    acceptCliOriginalSourceRestoration: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:accept-cli-original-source-restoration",
      tag: WS_METHODS.workflowBoardAcceptCliOriginalSourceRestoration,
      scheduler: boardScheduler,
      concurrency: {
        mode: "serial",
        key: ({ environmentId, input }) => cardMutationKey({ environmentId, input: input.subject }),
      },
      onSuccess: ({ environmentId, input }, registry) =>
        invalidateCard({ environmentId, input: input.subject }, registry),
      onSettled: ({ environmentId, input }, registry, exit) =>
        refreshCardOnRevisionConflict({ environmentId, input: input.subject }, registry, exit),
    }),
    createCard: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:create-card",
      tag: WS_METHODS.workflowBoardCreateCard,
      scheduler: boardScheduler,
      concurrency: {
        mode: "serial",
        key: ({ environmentId, input }) => JSON.stringify([environmentId, input.projectId]),
      },
      onSuccess: ({ environmentId }, registry, card) =>
        Effect.sync(() => {
          setCardArtifactVersion(registry, environmentId, card.cardId, cardArtifactVersion(card));
          bumpCardInvalidation(registry, environmentId, card.cardId);
        }),
    }),
    updateSpec: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:update-spec",
      tag: WS_METHODS.workflowBoardUpdateSpec,
      scheduler: boardScheduler,
      concurrency: { mode: "serial", key: cardMutationKey },
      onSuccess: onCardMutationSuccess,
      onSettled: refreshCardOnRevisionConflict,
    }),
    approveSpec: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:approve-spec",
      tag: WS_METHODS.workflowBoardApproveSpec,
      scheduler: boardScheduler,
      concurrency: { mode: "serial", key: cardMutationKey },
      onSuccess: onCardMutationSuccess,
      onSettled: refreshCardOnRevisionConflict,
    }),
    recordDecisionFollowup: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:record-decision-followup",
      tag: WS_METHODS.workflowBoardRecordDecisionFollowup,
      scheduler: boardScheduler,
      concurrency: { mode: "serial", key: cardMutationKey },
      onSuccess: onCardMutationSuccess,
      onSettled: refreshCardOnRevisionConflict,
    }),
    runDecisionInvestigationProbe: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:run-decision-investigation-probe",
      tag: WS_METHODS.workflowBoardRunDecisionInvestigationProbe,
      scheduler: boardScheduler,
      concurrency: { mode: "serial", key: cardMutationKey },
      onSuccess: invalidateCard,
      onSettled: refreshCardOnRevisionConflict,
    }),
    proposeDecisionRevision: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:propose-decision-revision",
      tag: WS_METHODS.workflowBoardProposeDecisionRevision,
      scheduler: boardScheduler,
      concurrency: {
        mode: "serial",
        key: (target) => cardMutationKey(decisionProposalCardTarget(target)),
      },
      onSuccess: (target, registry) => invalidateCard(decisionProposalCardTarget(target), registry),
      onSettled: (target, registry, exit) =>
        refreshCardOnRevisionConflict(decisionProposalCardTarget(target), registry, exit),
    }),
    acceptDecisionRevision: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:accept-decision-revision",
      tag: WS_METHODS.workflowBoardAcceptDecisionRevision,
      scheduler: boardScheduler,
      concurrency: { mode: "serial", key: cardMutationKey },
      onSuccess: invalidateCard,
      onSettled: refreshCardOnRevisionConflict,
    }),
    withdrawDecisionRevision: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:withdraw-decision-revision",
      tag: WS_METHODS.workflowBoardWithdrawDecisionRevision,
      scheduler: boardScheduler,
      concurrency: { mode: "serial", key: cardMutationKey },
      onSuccess: invalidateCard,
      onSettled: refreshCardOnRevisionConflict,
    }),
    exploreStep: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:explore-step",
      tag: WS_METHODS.workflowBoardExploreStep,
      scheduler: boardScheduler,
      concurrency: { mode: "serial", key: cardMutationKey },
      onSuccess: onCardMutationSuccess,
      onSettled: refreshCardOnRevisionConflict,
    }),
    challengeStep: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:challenge-step",
      tag: WS_METHODS.workflowBoardChallengeStep,
      scheduler: boardScheduler,
      concurrency: { mode: "serial", key: cardMutationKey },
      onSuccess: onCardMutationSuccess,
      onSettled: refreshCardOnRevisionConflict,
    }),
    updatePlan: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:update-plan",
      tag: WS_METHODS.workflowBoardUpdatePlan,
      scheduler: boardScheduler,
      concurrency: { mode: "serial", key: cardMutationKey },
      onSuccess: onCardMutationSuccess,
      onSettled: refreshCardOnRevisionConflict,
    }),
    approvePlan: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:approve-plan",
      tag: WS_METHODS.workflowBoardApprovePlan,
      scheduler: boardScheduler,
      concurrency: { mode: "serial", key: cardMutationKey },
      onSuccess: onCardMutationSuccess,
      onSettled: refreshCardOnRevisionConflict,
    }),
    selectAcceptanceMethod: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:select-acceptance-method",
      tag: WS_METHODS.workflowBoardSelectAcceptanceMethod,
      scheduler: boardScheduler,
      concurrency: { mode: "serial", key: cardMutationKey },
      onSuccess: onCardMutationSuccess,
      onSettled: refreshCardOnRevisionConflict,
    }),
    returnForRevision: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:return-for-revision",
      tag: WS_METHODS.workflowBoardReturnForRevision,
      scheduler: boardScheduler,
      concurrency: { mode: "serial", key: cardMutationKey },
      onSuccess: onCardMutationSuccess,
      onSettled: refreshCardOnRevisionConflict,
    }),
    unlinkChat: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:unlink-chat",
      tag: WS_METHODS.workflowBoardUnlinkChat,
      scheduler: boardScheduler,
      concurrency: { mode: "serial", key: cardMutationKey },
      onSuccess: onCardMutationSuccess,
      onSettled: refreshCardOnRevisionConflict,
    }),
    pauseCard: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:pause-card",
      tag: WS_METHODS.workflowBoardPauseCard,
      scheduler: boardScheduler,
      concurrency: { mode: "serial", key: cardMutationKey },
      onSuccess: onCardMutationSuccess,
      onSettled: refreshCardOnRevisionConflict,
    }),
    resumeCard: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:resume-card",
      tag: WS_METHODS.workflowBoardResumeCard,
      scheduler: boardScheduler,
      concurrency: { mode: "serial", key: cardMutationKey },
      onSuccess: onCardMutationSuccess,
      onSettled: refreshCardOnRevisionConflict,
    }),
    retryStep: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:retry-step",
      tag: WS_METHODS.workflowBoardRetryStep,
      scheduler: boardScheduler,
      concurrency: { mode: "serial", key: cardMutationKey },
      onSuccess: onCardMutationSuccess,
      onSettled: refreshCardOnRevisionConflict,
    }),
    proposeAmendment: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:propose-amendment",
      tag: WS_METHODS.workflowBoardProposeAmendment,
      scheduler: boardScheduler,
      concurrency: { mode: "serial", key: cardMutationKey },
      onSuccess: onCardMutationSuccess,
      onSettled: refreshCardOnRevisionConflict,
    }),
    resolveFinding: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:resolve-finding",
      tag: WS_METHODS.workflowBoardResolveFinding,
      scheduler: boardScheduler,
      concurrency: { mode: "serial", key: cardMutationKey },
      onSuccess: onCardMutationSuccess,
      onSettled: refreshCardOnRevisionConflict,
    }),
    qualifyReviewFinding: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:qualify-review-finding",
      tag: WS_METHODS.workflowBoardQualifyReviewFinding,
      scheduler: boardScheduler,
      concurrency: { mode: "serial", key: cardMutationKey },
      onSuccess: invalidateCard,
      onSettled: refreshCardOnRevisionConflict,
    }),
    authorizeStageDraft: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:authorize-stage-draft",
      tag: WS_METHODS.workflowBoardAuthorizeStageDraft,
      scheduler: boardScheduler,
      concurrency: { mode: "serial", key: cardMutationKey },
      onSuccess: invalidateCard,
      onSettled: refreshCardOnRevisionConflict,
    }),
    revokeStageDraftAuthorization: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:revoke-stage-draft-authorization",
      tag: WS_METHODS.workflowBoardRevokeStageDraftAuthorization,
      scheduler: boardScheduler,
      concurrency: { mode: "serial", key: cardMutationKey },
      onSuccess: invalidateCard,
      onSettled: refreshCardOnRevisionConflict,
    }),
    recordManualAcceptance: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:record-manual-acceptance",
      tag: WS_METHODS.workflowBoardRecordManualAcceptance,
      scheduler: boardScheduler,
      concurrency: { mode: "serial", key: cardMutationKey },
      onSuccess: onCardMutationSuccess,
      onSettled: refreshCardOnRevisionConflict,
    }),
    approveDelivery: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:approve-delivery",
      tag: WS_METHODS.workflowBoardApproveDelivery,
      scheduler: boardScheduler,
      concurrency: { mode: "serial", key: cardMutationKey },
      onSuccess: onCardMutationSuccess,
      onSettled: refreshCardOnRevisionConflict,
    }),
    startStage: createEnvironmentRpcCommand(runtime, {
      label: "environment-data:workflow-board:start-stage",
      tag: WS_METHODS.workflowBoardStartStage,
      scheduler: boardScheduler,
      concurrency: {
        mode: "singleFlight",
        key: ({ environmentId, input }) =>
          JSON.stringify([
            environmentId,
            input.cardId,
            input.stage,
            input.expectedRevision,
            input.taskId ?? null,
            Boolean(input.acknowledgeUnsupportedPolicies),
            input.acknowledgedPolicies ? [...input.acknowledgedPolicies].sort() : null,
          ]),
      },
      onSuccess: ({ environmentId, input }, registry, result) =>
        Effect.sync(() => {
          setCardArtifactVersion(
            registry,
            environmentId,
            input.cardId,
            `${result.revision}:${result.stage}:${result.stageRunId}:${result.taskId ?? ""}`,
          );
          bumpCardInvalidation(registry, environmentId, input.cardId);
        }),
      onSettled: refreshCardOnRevisionConflict,
    }),
  };
}
