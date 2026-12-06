import * as Schema from "effect/Schema";
import { describe, expect, it } from "vite-plus/test";

import { ExecutionEnvironmentDescriptor } from "./environment.ts";

const decodeDescriptor = Schema.decodeUnknownSync(ExecutionEnvironmentDescriptor);

const descriptor = {
  environmentId: "environment-1",
  label: "Local",
  platform: { os: "darwin", arch: "arm64" },
  serverVersion: "0.0.32",
  capabilities: { repositoryIdentity: true },
} as const;

describe("ExecutionEnvironmentDescriptor", () => {
  it("decodes old, recognized and future manual installation descriptors", () => {
    expect(decodeDescriptor(descriptor).capabilities.serverInstallation).toBeUndefined();
    for (const installation of [
      { kind: "npx" },
      { kind: "npm-global", prefix: "/opt/node" },
      { kind: "legioncode-launcher", launcher: "/opt/bin/legioncode", baseDir: "/data/legioncode" },
    ]) {
      expect(
        decodeDescriptor({
          ...descriptor,
          capabilities: { ...descriptor.capabilities, serverInstallation: installation },
        }).capabilities.serverInstallation,
      ).toEqual(installation);
    }
    const spaced = {
      kind: "legioncode-launcher",
      launcher: "/opt/bin/legioncode ",
      baseDir: " /data/legioncode ",
    };
    expect(
      decodeDescriptor({
        ...descriptor,
        capabilities: { ...descriptor.capabilities, serverInstallation: spaced },
      }).capabilities.serverInstallation,
    ).toEqual(spaced);
    for (const installation of [
      { kind: "future-manager" },
      { kind: "npm-global" },
      { kind: "legioncode-launcher", launcher: "legioncode" },
    ]) {
      expect(
        decodeDescriptor({
          ...descriptor,
          capabilities: { ...descriptor.capabilities, serverInstallation: installation },
        }).capabilities.serverInstallation,
      ).toBeUndefined();
    }
  });

  it("decodes projectWorkflowBoard and harnessWorkbench capabilities as omitted, false, or true", () => {
    expect(decodeDescriptor(descriptor).capabilities.projectWorkflowBoard).toBeUndefined();
    expect(decodeDescriptor(descriptor).capabilities.harnessWorkbench).toBeUndefined();
    expect(
      decodeDescriptor({
        ...descriptor,
        capabilities: {
          ...descriptor.capabilities,
          projectWorkflowBoard: false,
          harnessWorkbench: false,
        },
      }).capabilities,
    ).toMatchObject({ projectWorkflowBoard: false, harnessWorkbench: false });
    expect(
      decodeDescriptor({
        ...descriptor,
        capabilities: {
          ...descriptor.capabilities,
          projectWorkflowBoard: true,
          harnessWorkbench: true,
        },
      }).capabilities,
    ).toMatchObject({ projectWorkflowBoard: true, harnessWorkbench: true });
  });
});
