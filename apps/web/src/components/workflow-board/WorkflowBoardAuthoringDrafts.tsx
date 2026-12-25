import type { PlanDraftState } from "./WorkflowBoardPlanEditor";
import type { SpecDraftState } from "./WorkflowBoardSpecEditor";
import type { TileNewFeature } from "./spatial/tileDraft.logic";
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
  useRef,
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
export type FeatureDraft = { spec: SpecDraftState | null; plan: PlanDraftState | null };
export type AuthoringSession = {
  readonly features: Readonly<Record<string, FeatureDraft>>;
  readonly product: ProductAuthoringDraft | null;
  readonly design: DesignAuthoringDraft | null;
  readonly newFeatures?: readonly TileNewFeature[] | undefined;
};
const EMPTY: AuthoringSession = {
  features: {},
  product: null,
  design: null,
};
const Context = createContext<{
  readonly sessions: Readonly<Record<string, AuthoringSession>>;
  readonly setSessions: Dispatch<SetStateAction<Readonly<Record<string, AuthoringSession>>>>;
  readonly currentSessions: { readonly current: Readonly<Record<string, AuthoringSession>> };
} | null>(null);
export function WorkflowBoardAuthoringDrafts(props: { readonly children: ReactNode }) {
  const [sessions, updateSessions] = useState<Readonly<Record<string, AuthoringSession>>>({});
  const currentSessions = useRef(sessions);
  const setSessions: Dispatch<SetStateAction<Readonly<Record<string, AuthoringSession>>>> = (
    update,
  ) => {
    const next = typeof update === "function" ? update(currentSessions.current) : update;
    currentSessions.current = next;
    updateSessions(next);
  };
  return <Context value={{ sessions, setSessions, currentSessions }}>{props.children}</Context>;
}
export function useWorkflowBoardAuthoringDrafts(
  environmentId: EnvironmentId,
  projectId: ProjectId,
) {
  const context = useContext(Context);
  if (context === null) throw new Error("Workflow board authoring session is unavailable");
  // Take the setter off the context value: that object is new on every edit, and setters
  // built from it would be too.
  const { sessions, setSessions, currentSessions } = context;
  const key = JSON.stringify([environmentId, projectId]);
  const session = sessions[key] ?? EMPTY;
  const setProduct: Dispatch<SetStateAction<ProductAuthoringDraft | null>> = (update) =>
    setSessions((all) => {
      const prior = all[key] ?? EMPTY;
      return {
        ...all,
        [key]: { ...prior, product: typeof update === "function" ? update(prior.product) : update },
      };
    });
  const setDesign: Dispatch<SetStateAction<DesignAuthoringDraft | null>> = (update) =>
    setSessions((all) => {
      const prior = all[key] ?? EMPTY;
      return {
        ...all,
        [key]: { ...prior, design: typeof update === "function" ? update(prior.design) : update },
      };
    });
  const replaceSession = (expected: AuthoringSession, next: AuthoringSession) => {
    if ((currentSessions.current[key] ?? EMPTY) !== expected) return false;
    setSessions((all) => ({ ...all, [key]: next }));
    return true;
  };
  const readProduct = () => currentSessions.current[key]?.product ?? null;
  return { ...session, session, replaceSession, setProduct, readProduct, setDesign };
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
