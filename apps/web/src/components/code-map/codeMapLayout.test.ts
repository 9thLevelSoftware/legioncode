import { describe, expect, it } from "vite-plus/test";

import {
  codeMapOffered,
  codeMapPanelLayout,
  codeMapPlacement,
  codeMapRoom,
  selectCodeMapShown,
  useCodeMapLayoutStore,
} from "./codeMapLayout";

describe("codeMapPlacement", () => {
  const byDefault = { available: true, hidden: false, openedOver: false };

  it.each([
    ["a 1280px window with the sidebar open", 1024, byDefault, "beside"],
    ["room for the map and the chat only", 700, byDefault, "beside"],
    ["a narrow window", 639, byDefault, "none"],
    ["a narrow window switched to the map", 390, { ...byDefault, openedOver: true }, "over"],
    ["a narrow window's map after widening", 1024, { ...byDefault, openedOver: true }, "beside"],
    ["a map the user hid", 1184, { ...byDefault, hidden: true }, "none"],
    ["an environment that cannot map", 1184, { ...byDefault, available: false }, "none"],
  ] as const)("places the map for %s", (_name, width, input, expected) => {
    expect(codeMapPlacement({ ...input, room: codeMapRoom(width) })).toBe(expected);
  });
});

describe("codeMapOffered", () => {
  const capable = {
    repositoryIdentity: true,
    nativeArchitecture: true,
    threadCodeMap: true,
  } as const;
  const connected = {
    capabilities: capable,
    canRead: true,
    connection: "connected",
    offeredBefore: true,
  } as const;
  const loading = { ...connected, capabilities: undefined, canRead: null } as const;

  it.each([
    ["a capable server", connected, true],
    [
      "a server without the scanner",
      { ...connected, capabilities: { repositoryIdentity: true } },
      false,
    ],
    ["no read permission", { ...connected, canRead: false }, false],
    ["a session still loading", { ...connected, canRead: null }, true],
    ["a first connection", { ...loading, connection: "connecting" }, true],
    [
      "a server known to have no map",
      { ...loading, connection: "connecting", offeredBefore: false },
      false,
    ],
    ["an offline server", { ...loading, connection: "offline" }, false],
    ["a server that cannot be reached", { ...loading, connection: "reconnecting" }, false],
  ] as const)("answers for %s", (_name, input, expected) => {
    expect(codeMapOffered(input)).toBe(expected);
  });
});

describe("codeMapPanelLayout", () => {
  const savedOpen = { panelOpen: true, panelTouched: false, panelMaximized: false } as const;

  it.each([
    ["beside the map", { placement: "beside", room: 3, ...savedOpen }, true, false],
    ["restored without room", { placement: "beside", room: 2, ...savedOpen }, false, true],
    [
      "opened without room",
      { placement: "beside", room: 2, ...savedOpen, panelTouched: true },
      true,
      true,
    ],
    [
      "restored maximized without room",
      { placement: "beside", room: 2, ...savedOpen, panelMaximized: true },
      true,
      true,
    ],
    ["without a map", { placement: "none", room: 2, ...savedOpen }, true, false],
  ] as const)("lays out a panel %s", (_name, input, panelOpen, asSheet) => {
    expect(codeMapPanelLayout(input)).toEqual({ panelOpen, asSheet });
  });
});

describe("useCodeMapLayoutStore", () => {
  it("shows the map until it is hidden, and switches per thread in a narrow window", () => {
    const store = useCodeMapLayoutStore;
    const shown = () => selectCodeMapShown(store.getState());
    expect(shown()).toBeNull();

    store.getState().setControl({ threadKey: "a", room: 3 });
    expect(shown()).toBe(true);
    store.getState().toggle();
    expect(shown()).toBe(false);
    store.getState().toggle();
    expect(shown()).toBe(true);

    store.getState().setControl({ threadKey: "a", room: 1 });
    expect(shown()).toBe(false);
    store.getState().toggle();
    expect(shown()).toBe(true);
    expect(store.getState().hidden).toBe(false);
    store.getState().setControl({ threadKey: "b", room: 1 });
    expect(shown()).toBe(false);
  });
});
