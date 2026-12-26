import { ANTIGRAVITY_DEFAULT_MODEL, ProviderDriverKind } from "@legioncode/contracts";
import { expect, it } from "vite-plus/test";

import { resolveModelPickerSelectedModel } from "./ModelPickerContent";

it("shows Antigravity's listed default, or its own default when no models were listed", () => {
  const own = { slug: ANTIGRAVITY_DEFAULT_MODEL, name: "Antigravity default" };
  const listed = {
    slug: "gemini-4-neon-high",
    name: "Gemini Neon (High)",
    aliases: [ANTIGRAVITY_DEFAULT_MODEL],
  };
  const other = { slug: "gemini-4-carbon-low", name: "Gemini Carbon (Low)" };
  const resolve = (options: ReadonlyArray<typeof own>) =>
    resolveModelPickerSelectedModel({
      driverKind: ProviderDriverKind.make("antigravity"),
      model: ANTIGRAVITY_DEFAULT_MODEL,
      options,
    });
  expect(resolve([other, listed])).toBe(listed);
  expect(resolve([own])).toBe(own);
});
