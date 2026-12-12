import type {
  EnvironmentId,
  ProjectId,
  ProductTargetSnapshot,
  ProductDesignSnapshot,
  WorkflowCardDetail,
  TileProposal,
} from "@legioncode/contracts";
import { useState } from "react";
import {
  useWorkflowBoardAuthoringDrafts,
  type AuthoringSession,
} from "../WorkflowBoardAuthoringDrafts";
import { buildSpecDraft } from "../WorkflowBoardSpecEditor";
import { buildPlanDraft } from "../WorkflowBoardPlanEditor";
import { EMPTY_DESIGN } from "../WorkflowBoardDesignEditor";
import { EMPTY_TARGET } from "../WorkflowBoardProductWorkspace";
import {
  formatAcceptanceCriteriaLines,
  parseAcceptanceCriteriaLines,
  parseSpecListLines,
  carryCriterionSourceFields,
} from "../workflowBoard.logic";
import {
  applyTileOperations,
  resolveTileFeatureOperations,
  type TileDraftContent,
  type TileFeatureContent,
  type TileNewFeature,
} from "./tileDraft.logic";

export interface TileDraftBase {
  readonly cards: readonly WorkflowCardDetail[];
  readonly product?: ProductTargetSnapshot | null | undefined;
  readonly design?: ProductDesignSnapshot | null | undefined;
}

function featureContent(
  draft: AuthoringSession["features"][string],
  criterionIds?: readonly string[],
): Omit<TileFeatureContent, "baseRevision"> {
  return {
    ...(draft.spec
      ? {
          spec: {
            title: draft.spec.title,
            brief: draft.spec.brief,
            acceptanceCriteria: parseAcceptanceCriteriaLines(
              draft.spec.acceptanceText,
              criterionIds ??
                draft.spec.acceptanceText.split("\n").flatMap((line) => {
                  const match = /^([^:\s]+): /.exec(line);
                  return match?.[1] ? [match[1]] : [];
                }),
            ).map((criterion) => ({
              ...criterion,
              ...(draft.spec?.acceptanceConditions.has(criterion.id)
                ? { notApplicableWhen: draft.spec.acceptanceConditions.get(criterion.id)! }
                : {}),
            })),
            constraints: parseSpecListLines(draft.spec.constraintsText),
            sourceRefs: parseSpecListLines(draft.spec.sourceRefsText),
          },
        }
      : {}),
    ...(draft.plan
      ? {
          plan: {
            tasks: draft.plan.tasks,
            checks: draft.plan.checks.map(({ _rowKey: _, ...check }) => check),
            acMappings: draft.plan.acMappings,
          },
        }
      : {}),
  };
}

function tileDraftOverlay(session: AuthoringSession) {
  const features = Object.fromEntries(
    Object.entries(session.features).flatMap(([id, feature]) => {
      if (!feature.spec && !feature.plan) return [];
      return [
        [
          id,
          {
            baseRevision: feature.spec?.baseRevision ?? feature.plan?.baseRevision ?? 0,
            ...featureContent(feature),
          },
        ],
      ];
    }),
  );
  return {
    ...(session.product?.dirty ? { product: session.product.target } : {}),
    ...(session.design ? { design: session.design.content } : {}),
    features,
    versions: {
      ...(session.product?.dirty ? { product: session.product.version } : {}),
      ...(session.design ? { design: session.design.version } : {}),
    },
    ...(session.newFeatures?.length ? { newFeatures: session.newFeatures } : {}),
  };
}

function baseline(session: AuthoringSession, base: TileDraftBase): TileDraftContent {
  const features: Record<string, TileFeatureContent> = {};
  for (const card of base.cards) {
    const spec = session.features[card.cardId]?.spec;
    const plan = session.features[card.cardId]?.plan;
    if (
      (spec && spec.baseRevision !== card.revision) ||
      (plan && plan.baseRevision !== card.revision)
    )
      throw new Error("stale_draft");
    const content = featureContent(
      {
        spec: spec ?? buildSpecDraft(card),
        plan: plan ?? buildPlanDraft(card),
      },
      card.spec.acceptanceCriteria.map((criterion) => criterion.id),
    );
    features[card.cardId] = {
      baseRevision: card.revision,
      ...content,
      ...(content.spec
        ? {
            spec: {
              ...content.spec,
              acceptanceCriteria: carryCriterionSourceFields(
                content.spec.acceptanceCriteria,
                card.spec.acceptanceCriteria,
              ),
            },
          }
        : {}),
    };
  }
  if (
    base.product &&
    session.product?.dirty &&
    session.product.version.revision !== base.product.revision
  )
    throw new Error("stale_draft");
  if (base.design && session.design && session.design.version.revision !== base.design.revision)
    throw new Error("stale_draft");
  const product = session.product?.dirty
    ? session.product.target
    : (base.product?.draft?.target ??
      base.product?.accepted?.target ??
      (base.product ? EMPTY_TARGET : undefined));
  const design =
    session.design?.content ??
    base.design?.draft?.content ??
    base.design?.accepted?.content ??
    (base.design ? EMPTY_DESIGN : undefined);
  return {
    ...(product ? { product } : {}),
    ...(design ? { design } : {}),
    features,
    newFeatures: session.newFeatures,
  };
}

function toSession(
  prior: AuthoringSession,
  before: TileDraftContent,
  after: TileDraftContent,
  base: TileDraftBase,
): AuthoringSession {
  const features = { ...prior.features };
  for (const card of base.cards) {
    const content = after.features[card.cardId];
    const original = before.features[card.cardId];
    if (!content || !original || content === original) continue;
    const current = features[card.cardId] ?? { spec: null, plan: null };
    let { spec, plan } = current;
    if (content.spec && content.spec !== original.spec) {
      spec = {
        ...(spec ?? buildSpecDraft(card)),
        title: content.spec.title,
        brief: content.spec.brief,
        acceptanceText: formatAcceptanceCriteriaLines(content.spec.acceptanceCriteria),
        acceptanceConditions: new Map(
          content.spec.acceptanceCriteria.flatMap((criterion) =>
            criterion.notApplicableWhen
              ? [[criterion.id, criterion.notApplicableWhen] as const]
              : [],
          ),
        ),
        constraintsText: content.spec.constraints.join("\n"),
        sourceRefsText: content.spec.sourceRefs.join("\n"),
      };
    }
    if (content.plan && content.plan !== original.plan) {
      plan = { ...(plan ?? buildPlanDraft(card)), ...content.plan };
    }
    features[card.cardId] = { spec, plan };
  }
  return {
    ...prior,
    features,
    ...(after.product && after.product !== before.product && (base.product || prior.product)
      ? {
          product: {
            target: after.product,
            dirty: true,
            version: prior.product?.dirty
              ? prior.product.version
              : {
                  revision: base.product!.revision,
                  baselineId: base.product!.accepted?.baselineId ?? null,
                },
          },
        }
      : {}),
    ...(after.design && after.design !== before.design && (base.design || prior.design)
      ? {
          design: {
            content: after.design,
            version: prior.design?.version ?? {
              revision: base.design!.revision,
              currentBaselineId: base.design!.currentBaselineId,
            },
          },
        }
      : {}),
    newFeatures: after.newFeatures,
  };
}

export function useTileDrafts(environmentId: EnvironmentId, projectId: ProjectId) {
  const authoring = useWorkflowBoardAuthoringDrafts(environmentId, projectId);
  const [history, setHistory] = useState<{
    before: AuthoringSession;
    after: AuthoringSession;
  } | null>(null);
  const drafts = tileDraftOverlay(authoring.session);
  function apply(
    proposal: TileProposal,
    base: TileDraftBase,
    expectedDraftFingerprint: string,
  ): string | null {
    if (JSON.stringify(drafts) !== expectedDraftFingerprint) return "stale_draft";
    try {
      const before = baseline(authoring.session, base);
      const after = applyTileOperations(before, proposal.operations);
      const session = toSession(authoring.session, before, after, base);
      if (!authoring.replaceSession(authoring.session, session)) return "stale_draft";
      setHistory({ before: authoring.session, after: session });
      return null;
    } catch (error) {
      return error instanceof Error ? error.message : "invalid_proposal";
    }
  }
  function completeFeature(
    feature: TileNewFeature,
    card: WorkflowCardDetail,
    base: TileDraftBase,
  ): string | null {
    if (!authoring.session.newFeatures?.some((item) => item.id === feature.id))
      return "stale_draft";
    const operations = resolveTileFeatureOperations(feature, card.cardId);
    try {
      const nextBase = {
        ...base,
        cards: [...base.cards.filter((item) => item.cardId !== card.cardId), card],
      };
      const before = baseline(authoring.session, nextBase);
      const after = applyTileOperations(before, operations);
      const next = toSession(
        authoring.session,
        before,
        {
          ...after,
          newFeatures: after.newFeatures?.filter((item) => item.id !== feature.id),
        },
        nextBase,
      );
      if (!authoring.replaceSession(authoring.session, next)) return "stale_draft";
      setHistory(null);
      return null;
    } catch (error) {
      return error instanceof Error ? error.message : "invalid_proposal";
    }
  }
  return {
    drafts,
    apply,
    newFeatures: authoring.newFeatures ?? [],
    completeFeature,
    markFeatureCreated: (id: string, cardId: string) =>
      authoring.replaceSession(authoring.session, {
        ...authoring.session,
        newFeatures: authoring.newFeatures?.map((feature) =>
          feature.id === id ? { ...feature, createdCardId: cardId } : feature,
        ),
      }),
    discardFeature: (id: string) => {
      if (
        authoring.replaceSession(authoring.session, {
          ...authoring.session,
          newFeatures: authoring.newFeatures?.filter((feature) => feature.id !== id),
        })
      )
        setHistory(null);
    },
    undo:
      history && authoring.session === history.after
        ? () => {
            if (authoring.replaceSession(history.after, history.before)) setHistory(null);
          }
        : null,
  };
}
