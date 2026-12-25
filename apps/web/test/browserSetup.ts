import { beforeEach } from "vite-plus/test";
import { commands } from "vite-plus/test/browser";

import { initializeI18n } from "../src/i18n/initializeI18n";

declare module "vite-plus/test/browser" {
  interface BrowserCommands {
    /** Defined in vite.config.ts. Moves Playwright's mouse off the page. */
    resetPointer: () => Promise<void>;
    /** Defined in vite.config.ts. Frees what earlier test files left in this page. */
    collectFinishedFiles: () => Promise<void>;
  }
}

// Playwright's mouse outlives each test and each file, so whatever the next test mounts
// under its last position starts hovered. Registered here rather than in render() so tests
// that mount without it are covered too. Before each test, not after: a timed-out test keeps
// running and can move the mouse after its own afterEach.
beforeEach(async () => {
  await commands.resetPointer();
});

await commands.collectFinishedFiles();

// Headless Chromium has no GPU, so blurring what is behind an open dialog, or fading the edges
// of a long scroll area, takes the CPU tens of milliseconds a frame, and far longer on CI. The
// app itself keeps both.
const noGpuEffects = new CSSStyleSheet();
noGpuEffects.replaceSync(
  `*, ::before, ::after { -webkit-backdrop-filter: none !important; backdrop-filter: none !important; }
  [data-slot="scroll-area-viewport"] { mask-image: none !important; }`,
);
document.adoptedStyleSheets.push(noGpuEffects);

// Test files share one origin, and stores hydrate from storage when a file imports them.
localStorage.clear();
sessionStorage.clear();

// The app initializes GT at startup; components using its hooks need the same here.
initializeI18n(() => {});
