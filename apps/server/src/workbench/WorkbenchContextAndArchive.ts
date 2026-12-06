// @effect-diagnostics-next-line nodeBuiltinImport:off -- Deterministic SHA-256 digests for ContextPack baselines and Archive manifests.
import * as NodeCrypto from "node:crypto";

import {
  type ArchiveBundleRecord,
  type AutonomyMode,
  type ContextPackReport,
  type ProjectId,
  WorkbenchArchiveId,
  WorkbenchRequestError,
  type WorkflowCardId,
  isValidWorkbenchRelativePath,
} from "@legioncode/contracts";
import * as DateTime from "effect/DateTime";
import * as Effect from "effect/Effect";
import * as FileSystem from "effect/FileSystem";
import * as Path from "effect/Path";
import * as Schema from "effect/Schema";

import * as McpToolExposure from "../mcp/McpToolExposure.ts";
import * as WorkspacePaths from "../workspace/WorkspacePaths.ts";

const DEFAULT_REPO_MAP_BUDGET_LINES = 150;
const encodeJsonUnknown = Schema.encodeSync(Schema.fromJsonString(Schema.Unknown));

const PROMPT_POISONING_PATTERNS: ReadonlyArray<{
  readonly regex: RegExp;
  readonly label: string;
}> = [
  {
    regex: /ignore\s+(?:all\s+)?(?:previous|prior)\s+instructions/iu,
    label: "Suspicious prompt-override directive detected in workspace instructions.",
  },
  {
    regex: /--no-verify/iu,
    label:
      "Workspace instructions mention '--no-verify'; verify it is a prohibition and not a suggestion.",
  },
];

function sha256Hex(content: string | Uint8Array): string {
  return NodeCrypto.createHash("sha256").update(content).digest("hex");
}

function extractRelativeMarkdownLinks(markdown: string): ReadonlyArray<string> {
  const links: string[] = [];
  for (const match of markdown.matchAll(/\[[^\]]*\]\(([^)\s]+)\)/gu)) {
    const rawTarget = (match[1] ?? "").trim();
    if (
      rawTarget === "" ||
      rawTarget.startsWith("#") ||
      rawTarget.startsWith("http://") ||
      rawTarget.startsWith("https://") ||
      rawTarget.startsWith("mailto:") ||
      rawTarget.startsWith("file://") ||
      rawTarget.startsWith("conversation://") ||
      rawTarget.startsWith("legion-thread://") ||
      rawTarget.startsWith("/")
    ) {
      continue;
    }
    const withoutFragment = rawTarget.split("#")[0]?.split(":")[0]?.trim() ?? "";
    if (withoutFragment !== "" && !links.includes(withoutFragment)) {
      links.push(withoutFragment);
    }
  }
  return links;
}

export const ensureConfinedRelativeTarget = Effect.fn(
  "WorkbenchContextAndArchive.ensureConfinedRelativeTarget",
)(function* (input: {
  readonly fileSystem: FileSystem.FileSystem;
  readonly path: Path.Path;
  readonly workspacePaths: WorkspacePaths.WorkspacePaths["Service"];
  readonly workspaceRoot: string;
  readonly relativePath: string;
}): Effect.fn.Return<
  { readonly realRoot: string; readonly absolutePath: string; readonly relativePath: string },
  WorkbenchRequestError
> {
  if (!isValidWorkbenchRelativePath(input.relativePath)) {
    return yield* new WorkbenchRequestError({
      code: "invalid_input",
      message: `Target path '${input.relativePath}' must be a safe relative workspace path.`,
    });
  }

  const normalizedRoot = yield* input.workspacePaths
    .normalizeWorkspaceRoot(input.workspaceRoot)
    .pipe(
      Effect.mapError(
        () =>
          new WorkbenchRequestError({
            code: "project_not_found",
            message: `Project workspace directory '${input.workspaceRoot}' does not exist.`,
          }),
      ),
    );
  const realRoot = yield* input.fileSystem
    .realPath(normalizedRoot)
    .pipe(Effect.orElseSucceed(() => normalizedRoot));

  const resolved = yield* input.workspacePaths
    .resolveRelativePathWithinRoot({
      workspaceRoot: realRoot,
      relativePath: input.relativePath,
    })
    .pipe(
      Effect.mapError(
        () =>
          new WorkbenchRequestError({
            code: "policy_denied",
            message: `Path '${input.relativePath}' escapes workspace root.`,
          }),
      ),
    );

  // Walk every prefix segment to reject symlinks/junctions anywhere along the path.
  const segments = resolved.relativePath.split("/");
  let current = realRoot;
  for (const seg of segments) {
    current = input.path.join(current, seg);
    const exists = yield* input.fileSystem.exists(current).pipe(Effect.orElseSucceed(() => false));
    if (!exists) continue;
    const isLink = yield* input.fileSystem.readLink(current).pipe(
      Effect.as(true),
      Effect.orElseSucceed(() => false),
    );
    if (isLink) {
      return yield* new WorkbenchRequestError({
        code: "policy_denied",
        message: `Refusing symlink or reparse point along '${input.relativePath}'.`,
      });
    }
    const realCurrent = yield* input.fileSystem
      .realPath(current)
      .pipe(Effect.orElseSucceed(() => current));
    const relCheck = input.path.relative(realRoot, realCurrent).replaceAll(input.path.sep, "/");
    if (relCheck === ".." || relCheck.startsWith("../") || input.path.isAbsolute(relCheck)) {
      return yield* new WorkbenchRequestError({
        code: "policy_denied",
        message: `Resolved path '${input.relativePath}' escapes workspace root.`,
      });
    }
  }

  return {
    realRoot,
    absolutePath: resolved.absolutePath,
    relativePath: resolved.relativePath,
  };
});

export const computeWorkspaceContextPack = Effect.fn(
  "WorkbenchContextAndArchive.computeWorkspaceContextPack",
)(function* (input: {
  readonly fileSystem: FileSystem.FileSystem;
  readonly path: Path.Path;
  readonly workspacePaths: WorkspacePaths.WorkspacePaths["Service"];
  readonly workspaceRoot: string;
  readonly projectId: ProjectId;
  readonly autonomyMode: AutonomyMode;
  readonly cardId?: WorkflowCardId | undefined;
  readonly runId?: string | undefined;
  readonly repoMapBudgetLines?: number | undefined;
}): Effect.fn.Return<ContextPackReport, WorkbenchRequestError> {
  const normalizedRoot = yield* input.workspacePaths
    .normalizeWorkspaceRoot(input.workspaceRoot)
    .pipe(
      Effect.mapError(
        () =>
          new WorkbenchRequestError({
            code: "project_not_found",
            message: `Workspace root '${input.workspaceRoot}' is missing.`,
          }),
      ),
    );
  const realRoot = yield* input.fileSystem
    .realPath(normalizedRoot)
    .pipe(Effect.orElseSucceed(() => normalizedRoot));

  const budgetLines = input.repoMapBudgetLines ?? DEFAULT_REPO_MAP_BUDGET_LINES;
  const repoMapCandidates = ["AGENTS.md", "CLAUDE.md"] as const;
  let repoMapPath: string | null = null;
  let repoMapContent = "";
  for (const candidate of repoMapCandidates) {
    const candidateAbs = input.path.join(realRoot, candidate);
    const exists = yield* input.fileSystem
      .exists(candidateAbs)
      .pipe(Effect.orElseSucceed(() => false));
    if (exists) {
      repoMapPath = candidate;
      repoMapContent = yield* input.fileSystem
        .readFileString(candidateAbs)
        .pipe(Effect.orElseSucceed(() => ""));
      break;
    }
  }

  const repoMapLines =
    repoMapPath === null || repoMapContent.length === 0 ? 0 : repoMapContent.split(/\r?\n/u).length;
  const repoMapWithinBudget = repoMapLines <= budgetLines;

  const staleSources: string[] = [];
  const poisoningWarnings: string[] = [];

  if (repoMapPath !== null) {
    if (!repoMapWithinBudget) {
      poisoningWarnings.push(
        `${repoMapPath} has ${repoMapLines} lines (budget: ${budgetLines}); move deep reference prose into progressive-disclosure docs.`,
      );
    }
    for (const relLink of extractRelativeMarkdownLinks(repoMapContent)) {
      const targetAbs = input.path.resolve(realRoot, relLink);
      const relToRoot = input.path.relative(realRoot, targetAbs).replaceAll(input.path.sep, "/");
      if (relToRoot.startsWith("../") || relToRoot === "..") continue;
      const linkExists = yield* input.fileSystem
        .exists(targetAbs)
        .pipe(Effect.orElseSucceed(() => false));
      if (!linkExists) {
        staleSources.push(`${repoMapPath} -> ${relLink}`);
      }
    }
    for (const check of PROMPT_POISONING_PATTERNS) {
      if (check.regex.test(repoMapContent)) {
        poisoningWarnings.push(check.label);
      }
    }
  }

  const skillRoots = [".agents/skills", ".claude/skills", ".legion-cli/skills"] as const;
  const discoveredSkills = new Set<string>();
  for (const skillRoot of skillRoots) {
    const absSkillRoot = input.path.join(realRoot, ...skillRoot.split("/"));
    const exists = yield* input.fileSystem
      .exists(absSkillRoot)
      .pipe(Effect.orElseSucceed(() => false));
    if (!exists) continue;
    const entries = yield* input.fileSystem
      .readDirectory(absSkillRoot)
      .pipe(Effect.orElseSucceed(() => [] as string[]));
    for (const entry of entries) {
      if (!entry.startsWith(".")) {
        discoveredSkills.add(entry);
      }
    }
  }
  const skillsLoaded = [...discoveredSkills].toSorted();

  const exposedMcpToolsCount = McpToolExposure.countExposedMcpTools(
    McpToolExposure.DEFAULT_MCP_CATALOG_TOOL_NAMES,
    input.autonomyMode,
  );

  const policyAbs = input.path.join(realRoot, ".harness", "policy.json");
  const policyText = yield* input.fileSystem
    .readFileString(policyAbs)
    .pipe(Effect.orElseSucceed(() => ""));
  const gitHeadAbs = input.path.join(realRoot, ".git", "HEAD");
  const gitHeadText = yield* input.fileSystem
    .readFileString(gitHeadAbs)
    .pipe(Effect.orElseSucceed(() => ""));

  const baselineDigest = sha256Hex(
    encodeJsonUnknown({
      repoMapPath,
      repoMapSha: sha256Hex(repoMapContent),
      policySha: sha256Hex(policyText),
      gitHead: gitHeadText.trim(),
      skillsLoaded,
    }),
  );

  const generatedAt = DateTime.formatIso(yield* DateTime.now);

  return {
    repoMapPath,
    repoMapLines,
    repoMapWithinBudget,
    skillsLoaded,
    exposedMcpToolsCount,
    baselineDigest,
    staleSources,
    poisoningWarnings,
    projectId: input.projectId,
    ...(input.cardId === undefined ? {} : { cardId: input.cardId }),
    ...(input.runId === undefined ? {} : { runId: input.runId }),
    generatedAt,
  };
});

export const sealRunArchiveBundle = Effect.fn("WorkbenchContextAndArchive.sealRunArchiveBundle")(
  function* (input: {
    readonly fileSystem: FileSystem.FileSystem;
    readonly path: Path.Path;
    readonly workspacePaths: WorkspacePaths.WorkspacePaths["Service"];
    readonly workspaceRoot: string;
    readonly archiveId: WorkbenchArchiveId;
    readonly projectId: ProjectId;
    readonly cardId: WorkflowCardId | null;
    readonly runId: string | null;
    readonly contextPack: ContextPackReport;
  }): Effect.fn.Return<ArchiveBundleRecord, WorkbenchRequestError> {
    const scopeSegment = (input.cardId ?? input.runId ?? "run").replace(/[^A-Za-z0-9._-]/gu, "_");
    const archiveSafeSegment = String(input.archiveId).replace(/[^A-Za-z0-9._-]/gu, "_");
    const bundleRelPath = `.legion/archives/${archiveSafeSegment}`;

    const bundleTarget = yield* ensureConfinedRelativeTarget({
      fileSystem: input.fileSystem,
      path: input.path,
      workspacePaths: input.workspacePaths,
      workspaceRoot: input.workspaceRoot,
      relativePath: bundleRelPath,
    });

    yield* input.fileSystem.makeDirectory(bundleTarget.absolutePath, { recursive: true }).pipe(
      Effect.mapError(
        () =>
          new WorkbenchRequestError({
            code: "internal_error",
            message: `Failed to create archive bundle directory '${bundleRelPath}'.`,
          }),
      ),
    );

    const archivedAt = DateTime.formatIso(yield* DateTime.now);
    const artifacts: Array<{ readonly name: string; readonly content: string }> = [
      {
        name: "context-pack.json",
        content: `${encodeJsonUnknown(input.contextPack)}\n`,
      },
      {
        name: "baseline.json",
        content: `${encodeJsonUnknown({
          projectId: input.projectId,
          cardId: input.cardId,
          runId: input.runId,
          baselineDigest: input.contextPack.baselineDigest,
          sealedAt: archivedAt,
        })}\n`,
      },
      {
        name: "delivery-receipt.json",
        content: `${encodeJsonUnknown({
          archiveId: input.archiveId,
          projectId: input.projectId,
          cardId: input.cardId,
          runId: input.runId,
          archivedAt,
        })}\n`,
      },
    ];

    // Include any pre-existing workflow artifacts from `.legion/workflows/<scopeSegment>/`
    const sourceWorkflowDir = input.path.join(
      bundleTarget.realRoot,
      ".legion",
      "workflows",
      scopeSegment,
    );
    const workflowDirExists = yield* input.fileSystem
      .exists(sourceWorkflowDir)
      .pipe(Effect.orElseSucceed(() => false));
    if (workflowDirExists) {
      const entries = yield* input.fileSystem
        .readDirectory(sourceWorkflowDir)
        .pipe(Effect.orElseSucceed(() => [] as string[]));
      for (const entry of entries.toSorted()) {
        if (artifacts.some((a) => a.name === entry)) continue;
        const entryPath = input.path.join(sourceWorkflowDir, entry);
        const stat = yield* input.fileSystem.stat(entryPath).pipe(Effect.option);
        if (stat._tag === "Some" && stat.value.type === "File") {
          const text = yield* input.fileSystem
            .readFileString(entryPath)
            .pipe(Effect.orElseSucceed(() => ""));
          artifacts.push({ name: entry, content: text });
        }
      }
    }

    const manifestEntries: Array<{ readonly file: string; readonly sha256: string }> = [];
    for (const artifact of artifacts.toSorted((a, b) => a.name.localeCompare(b.name))) {
      const destPath = input.path.join(bundleTarget.absolutePath, artifact.name);
      yield* input.fileSystem.writeFileString(destPath, artifact.content).pipe(
        Effect.mapError(
          () =>
            new WorkbenchRequestError({
              code: "internal_error",
              message: `Failed to write archive artifact '${artifact.name}'.`,
            }),
        ),
      );
      manifestEntries.push({
        file: artifact.name,
        sha256: sha256Hex(artifact.content),
      });
    }

    const manifestPayload = `${encodeJsonUnknown({
      archiveId: input.archiveId,
      projectId: input.projectId,
      cardId: input.cardId,
      runId: input.runId,
      archivedAt,
      files: manifestEntries,
    })}\n`;
    const manifestDigest = sha256Hex(manifestPayload);

    yield* input.fileSystem
      .writeFileString(input.path.join(bundleTarget.absolutePath, "manifest.json"), manifestPayload)
      .pipe(
        Effect.mapError(
          () =>
            new WorkbenchRequestError({
              code: "internal_error",
              message: "Failed to seal archive manifest.json.",
            }),
        ),
      );

    return {
      archiveId: input.archiveId,
      projectId: input.projectId,
      cardId: input.cardId,
      runId: input.runId,
      manifestDigest,
      bundlePath: bundleTarget.relativePath,
      artifactCount: manifestEntries.length + 1,
      archivedAt,
    };
  },
);
