import { describe, expect, it } from "vite-plus/test";

import { spatialSourceRange, spatialTerminalIds } from "./liveTool.logic";

describe("spatial tool navigation", () => {
  it("locates source lines across LF and CRLF without selecting their newline", () => {
    expect(spatialSourceRange("one\ntwo\nthree", 2)).toEqual({ start: 4, end: 7 });
    expect(spatialSourceRange("one\r\ntwo\r\nthree", 2)).toEqual({ start: 5, end: 8 });
    expect(spatialSourceRange("one\ntwo", 999)).toEqual({ start: 4, end: 7 });
    expect(spatialSourceRange("", 0)).toEqual({ start: 0, end: 0 });
  });

  it("keeps unrelated terminals out of a tool and ignores sessions still reported after close", () => {
    expect(spatialTerminalIds(["one", "other"], [], [])).toEqual(["one"]);
    expect(spatialTerminalIds(["one", "other"], ["new", "new"], [])).toEqual(["new"]);
    expect(spatialTerminalIds(["one", "other"], ["new"], ["one", "new"])).toEqual(["other"]);
    expect(spatialTerminalIds(["one"], ["one"], ["one"])).toEqual([]);
  });
});
