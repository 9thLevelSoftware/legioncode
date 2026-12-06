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
type Session = {
  readonly product: ProductAuthoringDraft | null;
  readonly design: DesignAuthoringDraft | null;
};
const EMPTY: Session = { product: null, design: null };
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
