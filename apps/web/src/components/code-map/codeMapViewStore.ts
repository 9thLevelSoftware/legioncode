import type { Viewport } from "@xyflow/react";
import { create } from "zustand";

import { CODE_MAP_ROOT_ID } from "./codeMap.logic";

export interface CodeMapView {
  readonly expanded: readonly string[];
  readonly selected: string | null;
  readonly viewport: Viewport;
  /** The last finished turn this thread's map was scanned after; undefined before any scan. */
  readonly scannedAfter?: string | null;
}

export const INITIAL_CODE_MAP_VIEW: CodeMapView = {
  expanded: [CODE_MAP_ROOT_ID],
  selected: null,
  viewport: { x: 20, y: 20, zoom: 0.85 },
};

/** Kept while the app runs: opening a file replaces the map tab's content and unmounts it. */
export const useCodeMapViewStore = create<{
  readonly byThreadKey: Readonly<Record<string, CodeMapView>>;
  readonly update: (threadKey: string, change: (view: CodeMapView) => Partial<CodeMapView>) => void;
}>()((set) => ({
  byThreadKey: {},
  update: (threadKey, change) =>
    set((state) => {
      const view = state.byThreadKey[threadKey] ?? INITIAL_CODE_MAP_VIEW;
      return {
        byThreadKey: { ...state.byThreadKey, [threadKey]: { ...view, ...change(view) } },
      };
    }),
}));
