import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import crypto from "node:crypto";
import { test } from "node:test";
import { createDistributionStage } from "./distribution_staging.mjs";

function prepare(t) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "legion-dist-"));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  return { root, output: path.join(root, "dist"), repository: path.join(root, "repository") };
}

function contents(directory, entries) {
  const sums = [];
  for (const [name, text] of Object.entries(entries)) {
    const target = path.join(directory, name);
    fs.mkdirSync(path.dirname(target), { recursive: true });
    fs.writeFileSync(target, text);
    sums.push(`${crypto.createHash("sha256").update(text).digest("hex")}  ${name}`);
  }
  fs.writeFileSync(path.join(directory, "SHA256SUMS.txt"), sums.join("\n") + "\n");
}

test("partial builds preserve omitted surfaces and unmanaged sentinels while removing only obsolete owned files", t => {
  const fixture = prepare(t);
  const initial = createDistributionStage(fixture.output, fixture.repository);
  contents(initial.directory, { "web-app/old.js": "web", "cloudflare-workers/stale.js": "old worker" });
  initial.publish(); initial.dispose();
  fs.writeFileSync(path.join(fixture.output, "sentinel"), "user file");
  fs.writeFileSync(path.join(fixture.output, "cloudflare-workers", "sentinel"), "nested user file");
  const failed = createDistributionStage(fixture.output, fixture.repository);
  contents(failed.directory, { "incomplete": "partial" });
  failed.dispose();
  assert.equal(fs.readFileSync(path.join(fixture.output, "web-app/old.js"), "utf8"), "web");
  const stage = createDistributionStage(fixture.output, fixture.repository);
  contents(stage.directory, { "cloudflare-workers/worker.mjs": "current" });
  stage.publish(); stage.dispose();
  assert.equal(fs.readFileSync(path.join(fixture.output, "sentinel"), "utf8"), "user file");
  assert.equal(fs.readFileSync(path.join(fixture.output, "cloudflare-workers/sentinel"), "utf8"), "nested user file");
  assert.equal(fs.readFileSync(path.join(fixture.output, "web-app/old.js"), "utf8"), "web");
  assert.equal(fs.existsSync(path.join(fixture.output, "cloudflare-workers/stale.js")), false);
  const manifest = fs.readFileSync(path.join(fixture.output, "SHA256SUMS.txt"), "utf8");
  assert.ok(manifest.includes("cloudflare-workers/worker.mjs"));
  assert.ok(!manifest.includes("web-app/old.js"));
  assert.throws(() => createDistributionStage(fixture.root, fixture.repository));
});

test("an unmanaged custom destination and modified artifacts cannot be overwritten", t => {
  const fixture = prepare(t);
  fs.mkdirSync(fixture.output);
  fs.writeFileSync(path.join(fixture.output, "sentinel"), "keep");
  const stage = createDistributionStage(fixture.output, fixture.repository);
  contents(stage.directory, { sentinel: "would overwrite" });
  assert.throws(() => stage.publish(), /unowned/u);
  stage.dispose();
  assert.equal(fs.readFileSync(path.join(fixture.output, "sentinel"), "utf8"), "keep");
  const owned = createDistributionStage(fixture.output, fixture.repository);
  contents(owned.directory, { "bin/app": "original" });
  owned.publish(); owned.dispose();
  fs.writeFileSync(path.join(fixture.output, "bin/app"), "user modification");
  const replacement = createDistributionStage(fixture.output, fixture.repository);
  contents(replacement.directory, { "bin/app": "new" });
  assert.throws(() => replacement.publish(), /modified/u);
  replacement.dispose();
  assert.equal(fs.readFileSync(path.join(fixture.output, "bin/app"), "utf8"), "user modification");
});

test("a failed publication restores all prior owned files", t => {
  const fixture = prepare(t);
  const initial = createDistributionStage(fixture.output, fixture.repository);
  contents(initial.directory, { "bin/app": "old" });
  initial.publish(); initial.dispose();
  const stage = createDistributionStage(fixture.output, fixture.repository);
  contents(stage.directory, { "bin/app": "new", "bin/other": "new" });
  const rename = fs.renameSync;
  t.mock.method(fs, "renameSync", (source, target) => {
    if (source === path.join(stage.directory, "bin/other")) throw new Error("injected publication failure");
    return rename(source, target);
  });
  assert.throws(() => stage.publish(), /publication failure/u);
  stage.dispose();
  assert.equal(fs.readFileSync(path.join(fixture.output, "bin/app"), "utf8"), "old");
  assert.equal(fs.existsSync(path.join(fixture.output, "bin/other")), false);
});
