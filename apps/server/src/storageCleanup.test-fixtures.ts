// @effect-diagnostics nodeBuiltinImport:off
import * as NodeFSP from "node:fs/promises";
import * as NodePath from "node:path";
import * as HostProcess from "@legioncode/shared/HostProcess";
import * as Effect from "effect/Effect";
import type * as FileSystem from "effect/FileSystem";

export const nativePath = NodePath.normalize;

// Junctions exercise directory-link boundaries without Windows symlink privileges.
export const directoryLink = (fs: FileSystem.FileSystem, target: string, link: string) =>
  HostProcess.Platform.defaultValue() === "win32"
    ? Effect.promise(() => NodeFSP.symlink(target, link, "junction"))
    : fs.symlink(target, link);

export function fileLinkFixture(fs: FileSystem.FileSystem) {
  const links = new Map<string, string>();
  const native = HostProcess.Platform.defaultValue() !== "win32";
  return {
    fs: {
      ...fs,
      readLink: (file: string) => {
        const target = links.get(nativePath(file));
        return target === undefined ? fs.readLink(file) : Effect.succeed(target);
      },
      lstat: (file: string) =>
        fs
          .lstat(file)
          .pipe(
            Effect.map((info) =>
              links.has(nativePath(file)) ? { ...info, type: "SymbolicLink" as const } : info,
            ),
          ),
    },
    // Git's index remains real; only unavailable Windows file-link syscalls are modeled.
    create: (target: string, link: string) =>
      native
        ? fs.symlink(target, link)
        : fs
            .writeFileString(link, target)
            .pipe(Effect.tap(() => Effect.sync(() => links.set(nativePath(link), target)))),
  };
}

export const hostCaseFilesystem = (fs: FileSystem.FileSystem, platform: "win32" | "linux") => ({
  ...fs,
  realPath: (target: string) =>
    fs
      .realPath(target)
      .pipe(
        Effect.map((real) =>
          platform === "linux" &&
          HostProcess.Platform.defaultValue() === "win32" &&
          real !== target &&
          real.toLowerCase() === target.toLowerCase()
            ? target
            : real,
        ),
      ),
});
