import { assert } from "@effect/vitest";

import { createOxlintRuleHarness } from "../test/utils.ts";

const standard = createOxlintRuleHarness("legioncode/no-direct-harness-mutation", {
  filename: "src/feature.ts",
});

standard.invalid(
  "blocks direct writeFileString to .harness/policy.json with actionable Do instead guidance",
  'fs.writeFileString(".harness/policy.json", "{}");',
  (output) => {
    assert.include(output, "Do instead:");
    assert.include(output, "AegisBridgeService.updatePolicyOverrides");
    assert.include(output, "workbench.proposeLesson");
  },
);

standard.invalid(
  "blocks path.join writes targeting .harness/metrics.jsonl",
  'import * as NodePath from "node:path"; fs.appendFileSync(NodePath.join(root, ".harness", "metrics.jsonl"), line);',
  (output) => {
    assert.include(output, "Do instead:");
  },
);

standard.invalid(
  "blocks template literal deletes under .harness/memory/bugs",
  "fs.rmSync(`${workspaceRoot}/.harness/memory/bugs/BUG-001.yaml`);",
  (output) => {
    assert.include(output, "Do instead:");
  },
);

standard.invalid(
  "blocks rename into .harness/policy.json outside sanctioned bridge",
  'fs.rename(tmpPath, ".harness/policy.json");',
);

standard.valid(
  "allows read-only inspection of .harness/policy.json",
  'const raw = fs.readFileString(".harness/policy.json");',
);

standard.valid(
  "allows ordinary workspace file writes outside .harness/",
  'fs.writeFileString("src/index.ts", "export const ok = true;");',
);

const sanctioned = createOxlintRuleHarness("legioncode/no-direct-harness-mutation", {
  filename: "apps/server/src/policy/AegisBridgeService.ts",
});

sanctioned.valid(
  "allows sanctioned AegisBridgeService module to atomically update policy.json",
  'fs.rename(tmpFile, path.join(root, ".harness", "policy.json"));',
);
