import { Atom } from "effect/reactivity";
import {
  EnvironmentId,
  IsoDateTime,
  NonNegativeInt,
  PositiveInt,
  ProjectId,
  ProviderInstanceId,
  WorkbenchArchiveId,
  WorkbenchLessonId,
  WorkbenchRelativePath,
  WorkflowCardId,
  type ArchiveBundleRecord,
  type ContextPackReport,
  type HarnessHealthReport,
  type HermesYamlImportResult,
  type LessonProposal,
  type RuntimeQualificationRecord,
  type ServerProvider,
  type WorkflowRunsSnapshot,
} from "@legioncode/contracts";
import { describe, expect, it, vi } from "vite-plus/test";
import { page as browserPage, userEvent } from "vite-plus/test/browser";

import "~/index.css";
import { render } from "../../../test/render";
import { useStableCallback } from "../../hooks/useStableCallback";
import { WorkbenchPage } from "./WorkbenchPage";

const ENV_ID = EnvironmentId.make("env-1");
const PROJECT_ID = ProjectId.make("proj-1");
const CARD_ID = WorkflowCardId.make("card-1");
const NOW = IsoDateTime.make("2026-12-02T12:00:00.000Z");

const CODEX_PROVIDER = {
  instanceId: ProviderInstanceId.make("codex"),
  driver: "codex",
  enabled: true,
  installed: true,
  status: "ready",
  availability: "available",
  auth: { status: "authenticated" },
  models: [{ slug: "gpt-5.4", name: "GPT-5.4", isDefault: true, isCustom: false }],
} as unknown as ServerProvider;

const canReadAtom = Atom.make(true);
const canOperateAtom = Atom.make(true);
const cannotOperateAtom = Atom.make(false);

const state = vi.hoisted(() => ({
  canOperate: true,
  contextPack: null as ContextPackReport | null,
  harnessHealth: null as HarnessHealthReport | null,
  lessons: [] as ReadonlyArray<LessonProposal>,
  archives: [] as ReadonlyArray<ArchiveBundleRecord>,
  workflowsSnapshot: { workflows: [], runs: [], questions: [] } as WorkflowRunsSnapshot,
  runDetail: null as unknown,
  calls: [] as Array<readonly [label: string, input: unknown]>,
}));

function makeContextPack(): ContextPackReport {
  return {
    projectId: PROJECT_ID,
    repoMapPath: "AGENTS.md",
    repoMapLines: NonNegativeInt.make(128),
    repoMapWithinBudget: true,
    skillsLoaded: ["test-legioncode-app", "contribution-triage"],
    exposedMcpToolsCount: NonNegativeInt.make(7),
    baselineDigest: "sha256:abcdef012345678999",
    staleSources: ["docs/legacy-workflow.md"],
    poisoningWarnings: [],
    generatedAt: NOW,
  };
}

function makeHarnessHealth(): HarnessHealthReport {
  return {
    projectId: PROJECT_ID,
    autonomyMode: "delegate",
    harnessPresent: true,
    policyOverrides: [
      {
        ruleId: "git-no-verify",
        verdict: "deny",
        pattern: "--no-verify",
        reason: "Keep pre-commit checks active",
      },
    ],
    canary: {
      available: true,
      initialized: true,
      state: "healthy",
      cliVersion: "0.4.2",
      policyPath: ".harness/policy.json",
      totalChecks: NonNegativeInt.make(6),
      passedChecks: NonNegativeInt.make(6),
      deniedIncidents: NonNegativeInt.make(3),
      askedIncidents: NonNegativeInt.make(1),
      checkedAt: NOW,
      message: null,
    },
    qualifications: [
      {
        providerInstanceId: ProviderInstanceId.make("codex"),
        executablePath: "/usr/bin/codex",
        runtimeVersion: "1.4.0",
        binarySha256: "sha256:9988776655443322",
        sandboxBackend: "bwrap",
        status: "qualified",
        verifiedAt: NOW,
      },
    ],
    computationalSensors: [
      {
        sensorId: "typecheck",
        label: "Typecheck (effect-tsgo)",
        kind: "computational",
        status: "passed",
        passCount: NonNegativeInt.make(4),
        failCount: NonNegativeInt.make(0),
        lastRunAt: NOW,
        detail: null,
      },
    ],
    inferentialSensors: [
      {
        sensorId: "stage-review",
        label: "Fresh-thread reviewer",
        kind: "inferential",
        status: "passed",
        passCount: NonNegativeInt.make(2),
        failCount: NonNegativeInt.make(0),
        lastRunAt: NOW,
        detail: "Zero open findings",
      },
    ],
    activeHumanGates: ["auth", "permissions"],
    generatedAt: NOW,
  };
}

function makeLesson(): LessonProposal {
  return {
    lessonId: WorkbenchLessonId.make("lesson-guard-1"),
    projectId: PROJECT_ID,
    title: "Forbid direct .harness writes in worker turns",
    summary: "Observed 3 PreToolUse denials when editing policy files directly.",
    targetKind: "oxlint_rule",
    targetPath: WorkbenchRelativePath.make("oxlint-plugin-legioncode/rules/no-direct-harness.ts"),
    proposedDiff: "+ report({ message: 'Do instead: use workbench.proposeLesson' });",
    sourceRefs: ["metrics.jsonl"],
    incidentIds: ["BUG-014"],
    recurrenceCount: PositiveInt.make(3),
    status: "proposed",
    createdAt: NOW,
    updatedAt: NOW,
  };
}

function makeArchive(): ArchiveBundleRecord {
  return {
    archiveId: WorkbenchArchiveId.make("arch-initial"),
    projectId: PROJECT_ID,
    cardId: CARD_ID,
    runId: "run-goal-1",
    manifestDigest: "sha256:feedface1234567890",
    bundlePath: WorkbenchRelativePath.make(".legion/archives/arch-initial"),
    artifactCount: NonNegativeInt.make(7),
    archivedAt: NOW,
  };
}

function setup(overrides: Partial<typeof state> = {}) {
  state.canOperate = true;
  state.contextPack = makeContextPack();
  state.harnessHealth = makeHarnessHealth();
  state.lessons = [makeLesson()];
  state.archives = [makeArchive()];
  state.workflowsSnapshot = {
    workflows: [{ name: "goal-verify", version: 1, triggers: ["manual"] }],
    runs: [
      {
        runId: "run-goal-1",
        workflow: "goal-verify",
        version: 1,
        title: "Verify goal loop",
        status: "paused",
        detail: "REPAIR_LIMIT_REACHED",
        result: {
          status: "REPAIR_LIMIT_REACHED",
          repairsUsed: 2,
          maxRepairs: 2,
          turnsUsed: 5,
          triggeredHumanGates: ["auth"],
          summary: "Reached bounded repair ceiling.",
          cursors: [
            {
              goalName: "implement",
              phase: "sensors",
              turnIndex: 4,
              repairIndex: 2,
              journalSeq: 22,
              entryKey: "goal/implement/cursor/4",
              checkpointRef: "refs/legion/checkpoints/run-goal-1/seq-22",
            },
          ],
        },
        pauses: 1,
        retired: false,
        resumesAt: null,
        parentRunId: null,
        parentStep: null,
        startedAt: NOW,
        updatedAt: NOW,
        endedAt: null,
      },
    ],
    questions: [],
  };
  state.runDetail = {
    run: state.workflowsSnapshot.runs[0],
    steps: [],
    references: [],
  };
  state.calls = [];
  Object.assign(state, overrides);
}

vi.mock("../../state/workbench", () => {
  const readPerm = () => canReadAtom;
  const operatePerm = () => (state.canOperate ? canOperateAtom : cannotOperateAtom);
  return {
    workbench: {
      readPermissionAtom: readPerm,
      getContextPack: () => ({ kind: "contextPack" }),
      getHarnessHealth: () => ({ kind: "harnessHealth" }),
      listLessons: () => ({ kind: "lessons" }),
      listArchives: () => ({ kind: "archives" }),
      invalidateProject: vi.fn(),
      refreshContextPack: { permissionAtom: operatePerm },
      setAutonomyMode: { permissionAtom: operatePerm },
      updateHarnessPolicy: { permissionAtom: operatePerm },
      qualifyRuntime: { permissionAtom: operatePerm },
      proposeLesson: { permissionAtom: operatePerm },
      resolveLesson: { permissionAtom: operatePerm },
      archiveRun: { permissionAtom: operatePerm },
      importHermesYaml: { permissionAtom: operatePerm },
    },
  };
});

vi.mock(import("../../state/server"), async (original) => {
  const actual = await original();
  const operatePerm = () => (state.canOperate ? canOperateAtom : cannotOperateAtom);
  return {
    ...actual,
    serverEnvironment: {
      ...actual.serverEnvironment,
      workflowsLive: (() => ({ kind: "workflowsLive" })) as never,
      workflowRun: (() => ({ kind: "workflowRun" })) as never,
      answerWorkflowQuestion: {
        ...actual.serverEnvironment.answerWorkflowQuestion,
        permissionAtom: operatePerm,
      },
      resumeWorkflowRun: {
        ...actual.serverEnvironment.resumeWorkflowRun,
        permissionAtom: operatePerm,
      },
      cancelWorkflowRun: {
        ...actual.serverEnvironment.cancelWorkflowRun,
        permissionAtom: operatePerm,
      },
    },
  };
});

vi.mock(import("../../state/query"), async (original) => ({
  ...(await original()),
  useEnvironmentQuery: ((request: { readonly kind?: string } | null) => {
    if (request === null) {
      return {
        data: null,
        dataUpdatedAt: 0,
        error: null,
        failure: null,
        isPending: false,
        isSuccess: false,
        refresh: vi.fn(),
      };
    }
    const data =
      request.kind === "contextPack"
        ? state.contextPack
        : request.kind === "harnessHealth"
          ? state.harnessHealth
          : request.kind === "lessons"
            ? { projectId: PROJECT_ID, lessons: state.lessons }
            : request.kind === "archives"
              ? { projectId: PROJECT_ID, archives: state.archives }
              : request.kind === "workflowsLive"
                ? state.workflowsSnapshot
                : request.kind === "workflowRun"
                  ? state.runDetail
                  : null;
    return {
      data,
      dataUpdatedAt: 1,
      error: null,
      failure: null,
      isPending: false,
      isSuccess: data !== null,
      refresh: vi.fn(),
    };
  }) as never,
}));

vi.mock(import("../../state/use-atom-command"), async (original) => ({
  ...(await original()),
  useAtomCommand: ((_command: unknown, options: { readonly label: string }) =>
    useStableCallback((payload: { readonly input: Record<string, unknown> }) => {
      state.calls.push([options.label, payload.input]);
      if (options.label === "workbench set autonomy mode") {
        return Promise.resolve({
          _tag: "Success",
          value: {
            projectId: PROJECT_ID,
            autonomyMode: payload.input.autonomyMode,
            updatedAt: NOW,
          },
        });
      }
      if (options.label === "workbench refresh context pack") {
        return Promise.resolve({
          _tag: "Success",
          value: {
            ...makeContextPack(),
            repoMapLines: NonNegativeInt.make(110),
            staleSources: [],
          },
        });
      }
      if (options.label === "workbench qualify runtime") {
        const record: RuntimeQualificationRecord = {
          providerInstanceId: ProviderInstanceId.make("codex"),
          executablePath: "/usr/bin/codex",
          runtimeVersion: "1.4.1",
          binarySha256: "sha256:112233445566",
          sandboxBackend: "bwrap",
          status: "qualified",
          verifiedAt: NOW,
        };
        return Promise.resolve({ _tag: "Success", value: record });
      }
      if (options.label === "workbench update harness policy") {
        return Promise.resolve({
          _tag: "Success",
          value: {
            projectId: PROJECT_ID,
            overrides: payload.input.overrides,
            updatedAt: NOW,
          },
        });
      }
      if (options.label === "workbench import hermes yaml") {
        const result: HermesYamlImportResult = {
          projectId: PROJECT_ID,
          fileName: WorkbenchRelativePath.make(String(payload.input.fileName)),
          workflowName: "goal-verify",
          version: PositiveInt.make(1),
          triggers: ["manual"],
          nodes: [
            {
              nodeId: "implement",
              kind: "agent_task",
              goalMode: true,
              goalMaxTurns: PositiveInt.make(6),
            },
          ],
          saved: payload.input.dryRun !== true,
          warnings: [],
        };
        return Promise.resolve({ _tag: "Success", value: result });
      }
      if (options.label === "workbench resolve lesson") {
        const action = payload.input.action;
        const nextStatus =
          action === "approve" ? "approved" : action === "apply" ? "applied" : "dismissed";
        return Promise.resolve({
          _tag: "Success",
          value: {
            lesson: {
              ...makeLesson(),
              status: nextStatus,
              ...(typeof payload.input.note === "string"
                ? { resolutionNote: payload.input.note }
                : {}),
            },
          },
        });
      }
      if (options.label === "workbench archive run") {
        const created: ArchiveBundleRecord = {
          archiveId: WorkbenchArchiveId.make("arch-new-1"),
          projectId: PROJECT_ID,
          cardId: CARD_ID,
          runId: "run-goal-1",
          manifestDigest: "sha256:cafebabe1234567890",
          bundlePath: WorkbenchRelativePath.make(".legion/archives/arch-new-1"),
          artifactCount: NonNegativeInt.make(8),
          archivedAt: NOW,
        };
        return Promise.resolve({ _tag: "Success", value: created });
      }
      return Promise.resolve({ _tag: "Success", value: undefined });
    })) as never,
}));

vi.mock(import("../../state/environments"), async (original) => ({
  ...(await original()),
  useEnvironment: () => ({ environmentId: ENV_ID, label: "Local" }) as never,
}));

vi.mock("../ChatMarkdown", () => ({
  default: ({ text }: { readonly text: string }) => <div>{text}</div>,
}));

async function desktop() {
  const width = window.innerWidth;
  const height = window.innerHeight;
  await browserPage.viewport(1280, 900);
  return { [Symbol.asyncDispose]: () => browserPage.viewport(width, height) };
}

describe("WorkbenchPage", () => {
  it("switches across all four layers and updates project Autonomy Mode", async () => {
    setup();
    await using _desktop = await desktop();
    await using screen = await render(
      <WorkbenchPage
        environmentId={ENV_ID}
        projectId={PROJECT_ID}
        cardId={CARD_ID}
        runId="run-goal-1"
        workbenchSupported
        providers={[CODEX_PROVIDER]}
        overviewContent={<div data-testid="overview-slot">Control contract overview</div>}
      />,
    );

    const layerNav = screen.getByRole("navigation", { name: "Workbench layers" });
    await expect.element(screen.getByTestId("overview-slot")).toBeVisible();

    const modeGroup = screen.getByRole("group", { name: "Autonomy mode" });
    await expect
      .element(modeGroup.getByRole("button", { name: "Delegate" }))
      .toHaveAttribute("aria-pressed", "true");
    await modeGroup.getByRole("button", { name: "Automate" }).click();

    await vi.waitFor(() =>
      expect(state.calls).toContainEqual([
        "workbench set autonomy mode",
        { projectId: PROJECT_ID, autonomyMode: "automate" },
      ]),
    );

    await layerNav.getByRole("button", { name: "Harness & Context" }).click();
    await expect
      .element(screen.getByRole("heading", { name: "Layer 2: Context pack & repo map" }))
      .toBeVisible();
    await expect
      .element(
        screen.getByRole("heading", {
          name: "Layer 3: Harness policy, qualification & sensors",
        }),
      )
      .toBeVisible();

    await layerNav.getByRole("button", { name: "Loop DAG & Runs" }).click();
    await expect.element(screen.getByRole("button", { name: "Import Hermes YAML" })).toBeVisible();

    await layerNav.getByRole("button", { name: /Codify & Archive/ }).click();
    await expect
      .element(screen.getByRole("heading", { name: "Compound engineering: Codify triage queue" }))
      .toBeVisible();
  });

  it("renders ContextPack & Harness health, refreshes context, qualifies runtime, and saves policy overrides", async () => {
    setup();
    await using _desktop = await desktop();
    await using screen = await render(
      <WorkbenchPage
        initialLayer="harness"
        environmentId={ENV_ID}
        projectId={PROJECT_ID}
        cardId={CARD_ID}
        workbenchSupported
        providers={[CODEX_PROVIDER]}
      />,
    );

    await expect.element(screen.getByText("128 / 150")).toBeVisible();
    await expect.element(screen.getByText("test-legioncode-app")).toBeVisible();
    await expect.element(screen.getByText("docs/legacy-workflow.md")).toBeVisible();
    await expect.element(screen.getByText("Auth & credentials")).toBeVisible();
    await expect.element(screen.getByText("Typecheck (effect-tsgo)")).toBeVisible();
    await expect.element(screen.getByText("Fresh-thread reviewer")).toBeVisible();

    await screen.getByRole("button", { name: "Refresh context pack" }).click();
    await vi.waitFor(() =>
      expect(state.calls).toContainEqual([
        "workbench refresh context pack",
        {
          projectId: PROJECT_ID,
          cardId: CARD_ID,
          repoMapBudgetLines: 150,
        },
      ]),
    );
    await expect.element(screen.getByText("110 / 150")).toBeVisible();

    await screen.getByRole("button", { name: "Qualify runtime" }).click();
    await vi.waitFor(() =>
      expect(state.calls).toContainEqual([
        "workbench qualify runtime",
        {
          projectId: PROJECT_ID,
          providerInstanceId: "codex",
        },
      ]),
    );

    await userEvent.fill(screen.getByRole("textbox", { name: "Policy rule ID" }), "rm-root-guard");
    await userEvent.fill(
      screen.getByRole("textbox", { name: "Policy override reason" }),
      "Block root deletes",
    );
    await screen.getByRole("button", { name: "Save rule" }).click();

    await vi.waitFor(() =>
      expect(state.calls).toContainEqual([
        "workbench update harness policy",
        {
          projectId: PROJECT_ID,
          overrides: [
            {
              ruleId: "git-no-verify",
              verdict: "deny",
              pattern: "--no-verify",
              reason: "Keep pre-commit checks active",
            },
            {
              ruleId: "rm-root-guard",
              verdict: "deny",
              pattern: null,
              reason: "Block root deletes",
            },
          ],
        },
      ]),
    );
  });

  it("displays GoalLoop repair budget & checkpoint cursors and dispatches Hermes YAML dry-run & import", async () => {
    setup();
    await using _desktop = await desktop();
    await using screen = await render(
      <WorkbenchPage
        initialLayer="loops"
        environmentId={ENV_ID}
        projectId={PROJECT_ID}
        runId="run-goal-1"
        workbenchSupported
        providers={[CODEX_PROVIDER]}
      />,
    );

    const replayRegion = screen.getByRole("region", { name: "Goal loop & checkpoint replay" });
    await expect.element(replayRegion).toMatchTextContent("REPAIR_LIMIT_REACHED");
    await expect.element(replayRegion).toMatchTextContent("Repair budget: 2 / 2");
    await expect.element(replayRegion).toMatchTextContent("#22 sensors r2");

    await screen.getByRole("button", { name: "Import Hermes YAML" }).click();
    await userEvent.fill(
      browserPage.getByLabelText("Workflow file name"),
      "flows/goal-verify.yaml",
    );
    await browserPage.getByRole("button", { name: "Preview YAML" }).click();

    await vi.waitFor(() =>
      expect(state.calls).toContainEqual([
        "workbench import hermes yaml",
        expect.objectContaining({
          projectId: PROJECT_ID,
          fileName: "flows/goal-verify.yaml",
          dryRun: true,
        }),
      ]),
    );
    await expect.element(browserPage.getByText("implement:agent_task [goal]")).toBeVisible();

    await browserPage.getByRole("button", { name: "Import YAML" }).click();
    await vi.waitFor(() =>
      expect(state.calls).toContainEqual([
        "workbench import hermes yaml",
        expect.objectContaining({
          projectId: PROJECT_ID,
          fileName: "flows/goal-verify.yaml",
          dryRun: false,
        }),
      ]),
    );
    await expect
      .element(screen.getByText("Imported goal-verify@1 to flows/goal-verify.yaml."))
      .toBeVisible();
  });

  it("resolves human-gated Codify lesson proposals, seals archive bundles, and disables mutations without permission", async () => {
    await using _desktop = await desktop();
    {
      setup();
      await using screen = await render(
        <WorkbenchPage
          initialLayer="codify"
          environmentId={ENV_ID}
          projectId={PROJECT_ID}
          cardId={CARD_ID}
          runId="run-goal-1"
          workbenchSupported
          providers={[CODEX_PROVIDER]}
        />,
      );

      await expect.element(screen.getByText("entropy-cleanup@1")).toBeVisible();
      await expect
        .element(screen.getByText("Forbid direct .harness writes in worker turns"))
        .toBeVisible();

      await userEvent.fill(
        screen.getByRole("textbox", {
          name: "Resolution note for Forbid direct .harness writes in worker turns",
        }),
        "Verified rule guidance",
      );
      await screen.getByRole("button", { name: "Approve", exact: true }).click();

      await vi.waitFor(() =>
        expect(state.calls).toContainEqual([
          "workbench resolve lesson",
          {
            projectId: PROJECT_ID,
            lessonId: "lesson-guard-1",
            action: "approve",
            note: "Verified rule guidance",
          },
        ]),
      );

      await screen.getByRole("button", { name: "Archive run" }).click();
      await vi.waitFor(() =>
        expect(state.calls).toContainEqual([
          "workbench archive run",
          {
            projectId: PROJECT_ID,
            cardId: CARD_ID,
            runId: "run-goal-1",
          },
        ]),
      );
      await expect.element(screen.getByText(".legion/archives/arch-new-1")).toBeVisible();
    }

    setup({ canOperate: false });
    await using readonlyScreen = await render(
      <WorkbenchPage
        initialLayer="codify"
        environmentId={ENV_ID}
        projectId={PROJECT_ID}
        cardId={CARD_ID}
        runId="run-goal-1"
        workbenchSupported
        providers={[CODEX_PROVIDER]}
      />,
    );
    await expect
      .element(readonlyScreen.getByRole("button", { name: "Approve", exact: true }))
      .toBeDisabled();
    await expect
      .element(readonlyScreen.getByRole("button", { name: "Archive run" }))
      .toBeDisabled();
  });
});
