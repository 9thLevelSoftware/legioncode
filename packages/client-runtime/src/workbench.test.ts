import {
  IsoDateTime,
  NonNegativeInt,
  PositiveInt,
  ProjectId,
  ProviderInstanceId,
  WorkbenchArchiveId,
  WorkbenchLessonId,
  WorkbenchRelativePath,
  WorkbenchRequestError,
  WorkflowCardId,
  type ArchiveBundleRecord,
  type ContextPackReport,
  type HarnessHealthReport,
  type LessonProposal,
} from "@legioncode/contracts";
import { describe, expect, it } from "vite-plus/test";

import {
  AUTONOMY_MODES,
  HUMAN_GATE_CATEGORIES,
  WORKBENCH_LAYERS,
  autonomyModeDescription,
  autonomyModeLabel,
  autonomyModeTone,
  availableLessonActions,
  canaryStateLabel,
  contextPackHealthLabel,
  detectTouchedHumanGates,
  formatArchiveBundleSummary,
  groupHarnessSensors,
  groupLessonProposals,
  harnessVerdictLabel,
  harnessWorkbenchAvailability,
  harnessWorkbenchAvailabilityNotice,
  humanGateBadgeTone,
  humanGateCategoryDescription,
  humanGateCategoryLabel,
  isAutomateModeQualified,
  isHarnessWorkbenchEnabled,
  isHarnessWorkbenchSupported,
  lessonProposalStatusLabel,
  lessonResolutionActionLabel,
  lessonTargetKindLabel,
  qualificationStatusLabel,
  sandboxBackendLabel,
  sensorStatusLabel,
  shortDigest,
  summarizeContextPackHealth,
  workbenchErrorMessage,
  workbenchLayerLabel,
} from "./workbench.ts";

const PROJECT_ID = ProjectId.make("project-1");
const NOW = IsoDateTime.make("2026-12-02T12:00:00.000Z");

describe("workbench client-runtime helpers", () => {
  it("gates harness workbench availability on connection, capability, and Labs setting", () => {
    expect(isHarnessWorkbenchSupported({ harnessWorkbench: true })).toBe(true);
    expect(isHarnessWorkbenchSupported({ projectWorkflowBoard: true })).toBe(false);
    expect(
      isHarnessWorkbenchEnabled({
        settings: { workflowsEnabled: true },
        capabilities: { harnessWorkbench: true },
      }),
    ).toBe(true);
    expect(
      isHarnessWorkbenchEnabled({
        settings: { workflowsEnabled: false },
        capabilities: { harnessWorkbench: true },
      }),
    ).toBe(false);

    expect(
      harnessWorkbenchAvailability({
        connected: false,
        settings: { workflowsEnabled: true },
        capabilities: { harnessWorkbench: true },
      }),
    ).toBe("disconnected");
    expect(
      harnessWorkbenchAvailability({
        connected: true,
        configLoaded: false,
        settings: { workflowsEnabled: true },
        capabilities: { harnessWorkbench: true },
      }),
    ).toBe("loading");
    expect(
      harnessWorkbenchAvailability({
        connected: true,
        settings: { workflowsEnabled: true },
        capabilities: { harnessWorkbench: false },
      }),
    ).toBe("unsupported");
    expect(
      harnessWorkbenchAvailability({
        connected: true,
        settings: { workflowsEnabled: false },
        capabilities: { harnessWorkbench: true },
      }),
    ).toBe("labs-disabled");
    expect(
      harnessWorkbenchAvailability({
        connected: true,
        settings: { workflowsEnabled: true },
        capabilities: { harnessWorkbench: true },
      }),
    ).toBe("enabled");

    expect(harnessWorkbenchAvailabilityNotice("enabled")).toBeNull();
    expect(harnessWorkbenchAvailabilityNotice("labs-disabled")?.action).toBe("open-labs-settings");
  });

  it("formats autonomy modes, workbench layers, and blast-radius human gates", () => {
    expect(WORKBENCH_LAYERS.map((layer) => workbenchLayerLabel(layer))).toEqual([
      "Overview & Control",
      "Loop DAG & Runs",
      "Harness & Context",
      "Codify & Archive",
    ]);
    expect(AUTONOMY_MODES.map((mode) => autonomyModeLabel(mode))).toEqual([
      "Manual",
      "Assist",
      "Delegate",
      "Automate",
    ]);
    for (const mode of AUTONOMY_MODES) {
      expect(autonomyModeDescription(mode).length).toBeGreaterThan(10);
      expect(["neutral", "info", "success", "warning"]).toContain(autonomyModeTone(mode));
    }

    for (const category of HUMAN_GATE_CATEGORIES) {
      expect(humanGateCategoryLabel(category).length).toBeGreaterThan(3);
      expect(humanGateCategoryDescription(category).length).toBeGreaterThan(10);
      expect(["warning", "error", "info"]).toContain(humanGateBadgeTone(category));
    }

    expect(
      detectTouchedHumanGates(
        [
          "apps/server/src/auth/login.ts",
          "apps/server/src/billing/stripe.ts",
          ".harness/policy.json",
          "rust/migrations/0115_drop_table.sql",
        ],
        ["delivery_ship"],
      ),
    ).toEqual(["delivery_ship", "auth", "payments", "permissions", "destructive_migrations"]);
  });

  it("summarizes ContextPackReport repo-map budget, stale sources, and poisoning warnings", () => {
    const cleanReport: ContextPackReport = {
      repoMapPath: "AGENTS.md",
      repoMapLines: NonNegativeInt.make(120),
      repoMapWithinBudget: true,
      skillsLoaded: ["test-legioncode-app", "contribution-triage"],
      exposedMcpToolsCount: NonNegativeInt.make(8),
      baselineDigest: "sha256:0123456789abcdef0123",
      staleSources: [],
      poisoningWarnings: [],
    };
    const clean = summarizeContextPackHealth(cleanReport);
    expect(clean.status).toBe("healthy");
    expect(contextPackHealthLabel(clean.status)).toBe("Healthy");
    expect(clean.overBudgetLines).toBe(0);
    expect(clean.skillsCount).toBe(2);

    const bloated = summarizeContextPackHealth({
      ...cleanReport,
      repoMapLines: NonNegativeInt.make(190),
      repoMapWithinBudget: false,
      staleSources: ["docs/old.md"],
    });
    expect(bloated.status).toBe("warning");
    expect(bloated.overBudgetLines).toBe(40);
    expect(bloated.issueCount).toBe(2);

    const poisoned = summarizeContextPackHealth({
      ...cleanReport,
      poisoningWarnings: ["Prompt injection token found in unverified excerpt"],
    });
    expect(poisoned.status).toBe("critical");
    expect(contextPackHealthLabel(poisoned.status)).toBe("Poisoning risk");
  });

  it("groups computational vs inferential sensors and qualification readiness", () => {
    const report: HarnessHealthReport = {
      projectId: PROJECT_ID,
      autonomyMode: "delegate",
      harnessPresent: true,
      policyOverrides: [],
      canary: {
        available: true,
        initialized: true,
        state: "healthy",
        cliVersion: "0.4.2",
        policyPath: ".harness/policy.json",
        totalChecks: NonNegativeInt.make(6),
        passedChecks: NonNegativeInt.make(6),
        deniedIncidents: NonNegativeInt.make(2),
        askedIncidents: NonNegativeInt.make(1),
        checkedAt: NOW,
        message: null,
      },
      qualifications: [
        {
          providerInstanceId: ProviderInstanceId.make("codex"),
          executablePath: "/usr/bin/codex",
          runtimeVersion: "1.2.0",
          binarySha256: "sha256:abcdef1234567890",
          sandboxBackend: "bwrap",
          status: "qualified",
          verifiedAt: NOW,
        },
      ],
      computationalSensors: [
        {
          sensorId: "typecheck",
          label: "Typecheck",
          kind: "computational",
          status: "passed",
          passCount: NonNegativeInt.make(3),
          failCount: NonNegativeInt.make(0),
          lastRunAt: NOW,
          detail: null,
        },
        {
          sensorId: "oxlint",
          label: "Oxlint",
          kind: "computational",
          status: "failed",
          passCount: NonNegativeInt.make(1),
          failCount: NonNegativeInt.make(2),
          lastRunAt: NOW,
          detail: "no-manual-memo violation",
        },
      ],
      inferentialSensors: [
        {
          sensorId: "reviewer",
          label: "Independent reviewer",
          kind: "inferential",
          status: "passed",
          passCount: NonNegativeInt.make(1),
          failCount: NonNegativeInt.make(0),
          lastRunAt: NOW,
          detail: null,
        },
      ],
      activeHumanGates: ["auth"],
      generatedAt: NOW,
    };

    const grouped = groupHarnessSensors(report);
    expect(grouped.computationalPassed).toBe(1);
    expect(grouped.computationalFailed).toBe(1);
    expect(grouped.inferentialPassed).toBe(1);
    expect(grouped.hasBlockingComputationalFailure).toBe(true);
    expect(grouped.overallStatus).toBe("failed");
    expect(isAutomateModeQualified(report)).toBe(true);
    expect(canaryStateLabel(report.canary.state)).toBe("Healthy");
    expect(qualificationStatusLabel("qualified")).toBe("Qualified");
    expect(sandboxBackendLabel("bwrap")).toBe("Bubblewrap");
    expect(sensorStatusLabel("passed")).toBe("Passed");
    expect(harnessVerdictLabel("deny")).toBe("Deny");
  });

  it("orders Codify lesson proposals, resolves actions, and formats archive bundles", () => {
    const makeLesson = (
      id: string,
      status: LessonProposal["status"],
      recurrence: number,
    ): LessonProposal => ({
      lessonId: WorkbenchLessonId.make(id),
      projectId: PROJECT_ID,
      title: `Lesson ${id}`,
      summary: "Prevent direct harness edits",
      targetKind: "oxlint_rule",
      targetPath: WorkbenchRelativePath.make("oxlint-plugin-legioncode/rules/rule.ts"),
      proposedDiff: "+ rule",
      sourceRefs: ["check:oxlint"],
      incidentIds: ["BUG-001"],
      recurrenceCount: PositiveInt.make(recurrence),
      status,
      createdAt: NOW,
      updatedAt: NOW,
    });

    const grouped = groupLessonProposals([
      makeLesson("l-applied", "applied", 5),
      makeLesson("l-low", "proposed", 2),
      makeLesson("l-high", "approved", 4),
    ]);
    expect(grouped.pending.map((item) => item.lessonId)).toEqual(["l-high", "l-low"]);
    expect(grouped.resolved.map((item) => item.lessonId)).toEqual(["l-applied"]);
    expect(availableLessonActions("proposed")).toEqual(["approve", "apply", "dismiss"]);
    expect(availableLessonActions("approved")).toEqual(["apply", "dismiss"]);
    expect(availableLessonActions("applied")).toEqual([]);
    expect(lessonProposalStatusLabel("proposed")).toBe("Proposed");
    expect(lessonTargetKindLabel("oxlint_rule")).toBe("Oxlint rule");
    expect(lessonResolutionActionLabel("apply")).toBe("Apply patch");

    const archive: ArchiveBundleRecord = {
      archiveId: WorkbenchArchiveId.make("arch-1"),
      projectId: PROJECT_ID,
      cardId: WorkflowCardId.make("card-7"),
      runId: "run-9",
      manifestDigest: "sha256:1234567890abcdef9999",
      bundlePath: WorkbenchRelativePath.make(".legion/archives/arch-1"),
      artifactCount: NonNegativeInt.make(6),
      archivedAt: NOW,
    };
    const formatted = formatArchiveBundleSummary(archive);
    expect(formatted.scopeLabel).toBe("Card card-7 / Run run-9");
    expect(formatted.shortManifestDigest).toBe("sha256:1234567890ab");
    expect(formatted.artifactCountLabel).toBe("6 artifact(s)");
    expect(shortDigest("abcdef1234567890", 8)).toBe("abcdef12");

    const err = new WorkbenchRequestError({
      code: "human_gate_required",
      message: "",
    });
    expect(workbenchErrorMessage(err)).toBe(
      "Explicit human confirmation is required for this action.",
    );
  });
});
