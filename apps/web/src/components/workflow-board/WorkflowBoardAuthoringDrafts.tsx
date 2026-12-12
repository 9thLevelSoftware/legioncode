import type { PlanDraftState } from "./WorkflowBoardPlanEditor";
import type { SpecDraftState } from "./WorkflowBoardSpecEditor";
import type {
  EnvironmentId,
  ProjectId,
  ProductTargetContent,
  ProductTargetSnapshot,
  ProductDesignContent,
  ProductDesignSnapshot,
} from "@legioncode/contracts";
import {
  createContext,
  useContext,
  useState,
  type ReactNode,
  type Dispatch,
  type SetStateAction,
} from "react";
export type ProductDraftVersion = {
  readonly revision: ProductTargetSnapshot["revision"];
  readonly baselineId: string | null;
};
export type ProductAuthoringDraft = {
  readonly target: ProductTargetContent;
  readonly version: ProductDraftVersion;
  readonly dirty: boolean;
};
export type DesignAuthoringDraft = {
  readonly content: ProductDesignContent;
  readonly version: Pick<ProductDesignSnapshot, "revision" | "currentBaselineId">;
};
type FeatureDraft = { spec: SpecDraftState | null; plan: PlanDraftState | null };
type Session = {
  readonly features: Readonly<Record<string, FeatureDraft>>;
  readonly product: ProductAuthoringDraft | null;
  readonly design: DesignAuthoringDraft | null;
};
const EMPTY: Session = { features: {}, product: null, design: null };
const Context = createContext<{
  readonly sessions: Readonly<Record<string, Session>>;
  readonly setSessions: Dispatch<SetStateAction<Readonly<Record<string, Session>>>>;
} | null>(null);
export function WorkflowBoardAuthoringDrafts(props: { readonly children: ReactNode }) {
  const [sessions, setSessions] = useState<Readonly<Record<string, Session>>>({});
  return <Context value={{ sessions, setSessions }}>{props.children}</Context>;
}
export function useWorkflowBoardAuthoringDrafts(
  environmentId: EnvironmentId,
  projectId: ProjectId,
) {
  const context = useContext(Context);
  if (context === null) throw new Error("Workflow board authoring session is unavailable");
  const key = JSON.stringify([environmentId, projectId]);
  const session = context.sessions[key] ?? EMPTY;
  const setProduct: Dispatch<SetStateAction<ProductAuthoringDraft | null>> = (update) =>
    context.setSessions((all) => {
      const prior = all[key] ?? EMPTY;
      return {
        ...all,
        [key]: { ...prior, product: typeof update === "function" ? update(prior.product) : update },
      };
    });
  const setDesign: Dispatch<SetStateAction<DesignAuthoringDraft | null>> = (update) =>
    context.setSessions((all) => {
      const prior = all[key] ?? EMPTY;
      return {
        ...all,
        [key]: { ...prior, design: typeof update === "function" ? update(prior.design) : update },
      };
    });
  return { ...session, setProduct, setDesign };
}

export function useFeatureDraft<K extends keyof FeatureDraft>(
  environmentId: EnvironmentId,
  projectId: ProjectId,
  cardId: string,
  kind: K,
): readonly [FeatureDraft[K], Dispatch<SetStateAction<FeatureDraft[K]>>] {
  const context = useContext(Context);
  const local = useState<FeatureDraft[K]>(null);
  if (!context) return local;
  const key = JSON.stringify([environmentId, projectId]);
  const current = context.sessions[key]?.features[cardId]?.[kind] ?? null;
  return [
    current,
    (update) =>
      context.setSessions((all) => {
        const prior = all[key] ?? EMPTY;
        const feature = prior.features[cardId] ?? { spec: null, plan: null };
        const value = typeof update === "function" ? update(feature[kind]) : update;
        return {
          ...all,
          [key]: {
            ...prior,
            features: { ...prior.features, [cardId]: { ...feature, [kind]: value } },
          },
        };
      }),
  ];
}
