import * as Exit from "effect/Exit";
import * as Schema from "effect/Schema";
import { describe, expect, it } from "vite-plus/test";

import {
  ArchiveBundleRecord,
  AutonomyMode,
  ContextPackReport,
  HarnessHealthReport,
  HermesYamlImportInput,
  HermesYamlImportResult,
  HumanGateCategory,
  LessonProposal,
  RuntimeQualificationRecord,
  WorkbenchArchiveRunInput,
  WorkbenchProposeLessonInput,
  WorkbenchRequestError,
  WorkbenchResolveLessonInput,
} from "./workbench.ts";

const decodeAutonomyMode = Schema.decodeUnknownExit(AutonomyMode);
const decodeHumanGateCategory = Schema.decodeUnknownExit(HumanGateCategory);
const decodeContextPack = Schema.decodeUnknownExit(ContextPackReport);
const decodeHealth = Schema.decodeUnknownExit(HarnessHealthReport);
const decodeQualification = Schema.decodeUnknownExit(RuntimeQualificationRecord);
const decodeLesson = Schema.decodeUnknownExit(LessonProposal);
const decodeProposeLesson = Schema.decodeUnknownExit(WorkbenchProposeLessonInput);
const decodeResolveLesson = Schema.decodeUnknownExit(WorkbenchResolveLessonInput);
const decodeArchive = Schema.decodeUnknownExit(ArchiveBundleRecord);
const decodeArchiveInput = Schema.decodeUnknownExit(WorkbenchArchiveRunInput);
const decodeHermesInput = Schema.decodeUnknownExit(HermesYamlImportInput);
const decodeHermesResult = Schema.decodeUnknownExit(HermesYamlImportResult);
const decodeWorkbenchError = Schema.decodeUnknownExit(WorkbenchRequestError);

describe("workbench contracts", () => {
  it("validates AutonomyMode and HumanGateCategory literals", () => {
    for (const mode of ["manual", "assist", "delegate", "automate"]) {
      expect(Exit.isSuccess(decodeAutonomyMode(mode))).toBe(true);
    }
    expect(Exit.isFailure(decodeAutonomyMode("autonomous"))).toBe(true);

    for (const gate of [
      "auth",
      "payments",
      "permissions",
      "destructive_migrations",
      "delivery_ship",
      "codify_promote",
    ]) {
      expect(Exit.isSuccess(decodeHumanGateCategory(gate))).toBe(true);
    }
    expect(Exit.isFailure(decodeHumanGateCategory("formatting"))).toBe(true);
  });

  it("decodes ContextPackReport and rejects negative budgets or blank paths", () => {
    const valid = {
      repoMapPath: "AGENTS.md",
      repoMapLines: 142,
      repoMapWithinBudget: true,
      skillsLoaded: ["test-legioncode-app"],
      exposedMcpToolsCount: 9,
      baselineDigest: "sha256:abc123",
      staleSources: [],
      poisoningWarnings: [],
    };
    expect(Exit.isSuccess(decodeContextPack(valid))).toBe(true);
    expect(
      Exit.isSuccess(
        decodeContextPack({
          ...valid,
          repoMapPath: null,
          baselineDigest: null,
          projectId: "proj-1",
          cardId: "card-1",
        }),
      ),
    ).toBe(true);
    expect(Exit.isFailure(decodeContextPack({ ...valid, repoMapLines: -1 }))).toBe(true);
    expect(Exit.isFailure(decodeContextPack({ ...valid, repoMapPath: "   " }))).toBe(true);
    expect(Exit.isFailure(decodeContextPack({ ...valid, cardId: null }))).toBe(true);
  });

  it("decodes RuntimeQualificationRecord and HarnessHealthReport", () => {
    const qualification = {
      providerInstanceId: "codex-default",
      driver: "codex",
      executablePath: "/usr/local/bin/codex",
      runtimeVersion: "0.24.0",
      binarySha256: "sha256:9f8e7d",
      sandboxBackend: "bwrap",
      status: "qualified",
      verifiedAt: "2026-12-02T21:00:00Z",
    };
    expect(Exit.isSuccess(decodeQualification(qualification))).toBe(true);
    expect(
      Exit.isFailure(decodeQualification({ ...qualification, sandboxBackend: "chroot" })),
    ).toBe(true);

    const health = {
      projectId: "proj-1",
      autonomyMode: "delegate",
      harnessPresent: true,
      policyOverrides: [
        {
          ruleId: "no-rm-rf",
          verdict: "deny",
          pattern: "rm -rf /",
          reason: "Prevent root deletion",
        },
      ],
      canary: {
        available: true,
        initialized: true,
        state: "healthy",
        cliVersion: "0.3.1",
        policyPath: ".harness/policy.json",
        totalChecks: 8,
        passedChecks: 8,
        deniedIncidents: 2,
        askedIncidents: 1,
        checkedAt: "2026-12-02T21:00:00Z",
        message: null,
      },
      qualifications: [qualification],
      computationalSensors: [
        {
          sensorId: "tsgo",
          label: "Typecheck",
          kind: "computational",
          status: "passed",
          passCount: 4,
          failCount: 0,
          lastRunAt: "2026-12-02T21:00:00Z",
          detail: null,
        },
      ],
      inferentialSensors: [
        {
          sensorId: "fresh-reviewer",
          label: "Independent Reviewer",
          kind: "inferential",
          status: "idle",
          passCount: 0,
          failCount: 0,
          lastRunAt: null,
          detail: null,
        },
      ],
      activeHumanGates: ["auth", "destructive_migrations"],
      generatedAt: "2026-12-02T21:00:00Z",
    };
    expect(Exit.isSuccess(decodeHealth(health))).toBe(true);
  });

  it("enforces path safety and positive recurrence on LessonProposal and resolution inputs", () => {
    const lesson = {
      lessonId: "lesson-1",
      projectId: "proj-1",
      title: "Forbid inline Schema compilers",
      summary: "Repeated lint failures in contract tests",
      targetKind: "oxlint_rule",
      targetPath: "oxlint-plugin-legioncode/rules/no-inline-schema-compile.ts",
      proposedDiff: "+// hoisted rule",
      sourceRefs: ["checks/lint.json"],
      incidentIds: ["BUG-004"],
      recurrenceCount: 3,
      status: "proposed",
      createdAt: "2026-12-02T21:00:00Z",
      updatedAt: "2026-12-02T21:00:00Z",
    };
    expect(Exit.isSuccess(decodeLesson(lesson))).toBe(true);
    expect(Exit.isFailure(decodeLesson({ ...lesson, recurrenceCount: 0 }))).toBe(true);
    expect(Exit.isFailure(decodeLesson({ ...lesson, targetPath: "../outside/AGENTS.md" }))).toBe(
      true,
    );
    expect(Exit.isFailure(decodeLesson({ ...lesson, targetPath: "/abs/AGENTS.md" }))).toBe(true);

    expect(
      Exit.isSuccess(
        decodeProposeLesson({
          projectId: "proj-1",
          title: "Document harness rule",
          summary: "Update AGENTS.md",
          targetKind: "agents_md",
          targetPath: ".harness/policy.json",
          proposedDiff: "+{}",
        }),
      ),
    ).toBe(true);
    expect(
      Exit.isSuccess(
        decodeResolveLesson({
          projectId: "proj-1",
          lessonId: "lesson-1",
          action: "approve",
        }),
      ),
    ).toBe(true);
  });

  it("requires cardId or runId on ArchiveBundleRecord and WorkbenchArchiveRunInput", () => {
    const validBundle = {
      archiveId: "arch-1",
      projectId: "proj-1",
      cardId: "card-1",
      runId: null,
      manifestDigest: "sha256:manifest",
      bundlePath: ".legion/archives/arch-1/bundle.zip",
      artifactCount: 6,
      archivedAt: "2026-12-02T21:05:00Z",
    };
    expect(Exit.isSuccess(decodeArchive(validBundle))).toBe(true);
    expect(Exit.isFailure(decodeArchive({ ...validBundle, cardId: null, runId: null }))).toBe(true);
    expect(
      Exit.isFailure(decodeArchive({ ...validBundle, bundlePath: "C:\\bad\\bundle.zip" })),
    ).toBe(true);

    expect(Exit.isSuccess(decodeArchiveInput({ projectId: "proj-1", cardId: "card-1" }))).toBe(
      true,
    );
    expect(Exit.isSuccess(decodeArchiveInput({ projectId: "proj-1", runId: "run-1" }))).toBe(true);
    expect(Exit.isFailure(decodeArchiveInput({ projectId: "proj-1" }))).toBe(true);
  });

  it("decodes HermesYamlImport contracts and WorkbenchRequestError", () => {
    expect(
      Exit.isSuccess(
        decodeHermesInput({
          projectId: "proj-1",
          fileName: ".legion/workflows/triage.yaml",
          yamlSource: "id: triage\nversion: 1\n",
          dryRun: true,
        }),
      ),
    ).toBe(true);
    expect(
      Exit.isSuccess(
        decodeHermesResult({
          projectId: "proj-1",
          fileName: ".legion/workflows/triage.yaml",
          workflowName: "triage",
          version: 1,
          triggers: ["daily at 09:00"],
          nodes: [
            {
              nodeId: "plan",
              kind: "agent_task",
              goalMode: true,
              goalMaxTurns: 4,
            },
          ],
          saved: true,
          warnings: [],
        }),
      ),
    ).toBe(true);
    expect(
      Exit.isSuccess(
        decodeWorkbenchError({
          _tag: "WorkbenchRequestError",
          code: "human_gate_required",
          message: "Human approval required for auth gate.",
        }),
      ),
    ).toBe(true);
  });
});
