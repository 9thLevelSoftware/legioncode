import type { EnvironmentConnectionPhase } from "@legioncode/client-runtime/connection";
import type { ExecutionEnvironmentCapabilities } from "@legioncode/contracts";
import { create } from "zustand";
import { createJSONStorage, persist } from "zustand/middleware";

import { resolveStorage } from "~/lib/storage";

const MAP_MIN_WIDTH = 280;
export const DOCKED_CHAT_MIN_WIDTH = 360;
const PANEL_MIN_WIDTH = 360;
/** What the right panel leaves to the map and the chat beside it. */
export const MAP_AND_CHAT_MIN_WIDTH = MAP_MIN_WIDTH + DOCKED_CHAT_MIN_WIDTH;

/** How many of the map, the chat and the right panel fit side by side. */
export type CodeMapRoom = 1 | 2 | 3;

export function codeMapRoom(rowWidth: number): CodeMapRoom {
  if (rowWidth >= MAP_AND_CHAT_MIN_WIDTH + PANEL_MIN_WIDTH) return 3;
  return rowWidth >= MAP_AND_CHAT_MIN_WIDTH ? 2 : 1;
}

/**
 * Whether an environment can show maps. Until it has connected its last known answer stands in,
 * so the chat does not jump aside on every load.
 */
export function codeMapOffered(input: {
  readonly capabilities: ExecutionEnvironmentCapabilities | undefined;
  /** Null until the session is known. */
  readonly canRead: boolean | null;
  readonly connection: EnvironmentConnectionPhase | undefined;
  readonly offeredBefore: boolean;
}): boolean {
  const { canRead, capabilities, connection } = input;
  if (capabilities && !(capabilities.nativeArchitecture && capabilities.threadCodeMap)) {
    return false;
  }
  if (capabilities && canRead !== null) return canRead;
  const settling =
    connection === undefined ||
    connection === "available" ||
    connection === "connecting" ||
    connection === "connected";
  return settling && input.offeredBefore;
}

/** `beside` docks the chat next to the map; `over` shows the map in the chat's place. */
export type CodeMapPlacement = "none" | "beside" | "over";

export function codeMapPlacement(input: {
  readonly available: boolean;
  readonly room: CodeMapRoom;
  /** The saved choice for windows with room for both. */
  readonly hidden: boolean;
  /** Whether the map was opened over this thread's chat in a narrow window. */
  readonly openedOver: boolean;
}): CodeMapPlacement {
  if (!input.available) return "none";
  if (input.room === 1) return input.openedOver ? "over" : "none";
  return input.hidden ? "none" : "beside";
}

/** How the map and the thread's right panel share the row. */
export function codeMapPanelLayout(input: {
  readonly placement: CodeMapPlacement;
  readonly room: CodeMapRoom;
  readonly panelOpen: boolean;
  /** Whether the user acted on this panel since the app started. */
  readonly panelTouched: boolean;
  readonly panelMaximized: boolean;
}): { readonly panelOpen: boolean; readonly asSheet: boolean } {
  const asSheet = input.placement !== "none" && input.room < 3;
  // A sheet left open last time must not come back on top of the map.
  const returns = !asSheet || input.panelTouched || input.panelMaximized;
  return { panelOpen: input.panelOpen && returns, asSheet };
}

/** The chat view on screen that can show a map, for actions outside it. */
interface CodeMapControl {
  readonly threadKey: string;
  readonly room: CodeMapRoom;
}

interface CodeMapLayoutStore {
  readonly hidden: boolean;
  /** Environments that offered no map when last connected. */
  readonly withoutMap: readonly string[];
  readonly rememberMap: (environmentId: string, offered: boolean) => void;
  readonly openedOverThreadKey: string | null;
  readonly control: CodeMapControl | null;
  readonly setControl: (control: CodeMapControl | null) => void;
  readonly toggle: () => void;
}

export const useCodeMapLayoutStore = create<CodeMapLayoutStore>()(
  persist(
    (set) => ({
      hidden: false,
      withoutMap: [],
      rememberMap: (environmentId, offered) =>
        set(({ withoutMap }) => {
          if (withoutMap.includes(environmentId) !== offered) return {};
          return {
            withoutMap: offered
              ? withoutMap.filter((id) => id !== environmentId)
              : [...withoutMap, environmentId],
          };
        }),
      openedOverThreadKey: null,
      control: null,
      setControl: (control) => set({ control }),
      toggle: () =>
        set(({ control, hidden, openedOverThreadKey }) => {
          if (control === null) return {};
          if (control.room > 1) return { hidden: !hidden };
          const open = openedOverThreadKey === control.threadKey;
          return { openedOverThreadKey: open ? null : control.threadKey };
        }),
    }),
    {
      name: "legioncode:code-map-layout:v1",
      storage: createJSONStorage(() =>
        resolveStorage(typeof window !== "undefined" ? window.localStorage : undefined),
      ),
      partialize: ({ hidden, withoutMap }) => ({ hidden, withoutMap }),
    },
  ),
);

/** Whether the chat view on screen shows its map; null where it has none to show. */
export function selectCodeMapShown(state: CodeMapLayoutStore): boolean | null {
  if (state.control === null) return null;
  return (
    codeMapPlacement({
      available: true,
      room: state.control.room,
      hidden: state.hidden,
      openedOver: state.openedOverThreadKey === state.control.threadKey,
    }) !== "none"
  );
}
