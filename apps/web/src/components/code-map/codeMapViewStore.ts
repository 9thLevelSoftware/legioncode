import type { Viewport } from "@xyflow/react";
import { create } from "zustand";

import { CODE_MAP_ROOT_ID } from "./codeMap.logic";

export interface CodeMapView {
  readonly expanded: readonly string[];
  readonly selected: string | null;
  readonly viewport: Viewport;
  /** Pages opened after the first one, by the folder they belong to. */
  readonly extraPages: Readonly<Record<string, number>>;
}

export const INITIAL_CODE_MAP_VIEW: CodeMapView = {
  expanded: [CODE_MAP_ROOT_ID],
  selected: null,
  extraPages: {},
  viewport: { x: 20, y: 72, zoom: 0.85 },
};

/** Kept by folder while the app runs, so every thread working in one shares its map. */
export const useCodeMapViewStore = create<{
  readonly byFolder: Readonly<Record<string, CodeMapView>>;
  readonly update: (folderKey: string, change: (view: CodeMapView) => Partial<CodeMapView>) => void;
}>()((set) => ({
  byFolder: {},
  update: (folderKey, change) =>
    set((state) => {
      const view = state.byFolder[folderKey] ?? INITIAL_CODE_MAP_VIEW;
      return { byFolder: { ...state.byFolder, [folderKey]: { ...view, ...change(view) } } };
    }),
}));
