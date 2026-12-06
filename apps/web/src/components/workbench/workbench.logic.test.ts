import {
  EnvironmentId,
  IsoDateTime,
  PositiveInt,
  ProjectId,
  WorkbenchLessonId,
  WorkbenchRelativePath,
  type LessonProposal,
} from "@legioncode/contracts";
import { describe, expect, it } from "vite-plus/test";

import { parseWorkflowBoardSearch } from "../workflow-board/workflowBoard.logic";
import {
  buildArchiveRunTarget,
  filterLessonsByStatus,
  isWorkbenchLayer,
  normalizeHermesYamlFileName,
  normalizePolicyOverrideDraft,
  resolveWorkbenchLayer,
  resolveWorkbenchProjectSelection,
  upsertPolicyOverrideList,
} from "./workbench.logic";

const ENV_1 = EnvironmentId.make("env-1");
const PROJ_1 = ProjectId.make("proj-1");
const PROJ_2 = ProjectId.make("proj-2");
const AT = IsoDateTime.make("2026-12-02T12:00:00.000Z");

describe("workbench.logic", () => {
  it("validates and resolves workbench layer search params cleanly without redirect loops", () => {
    expect(isWorkbenchLayer("overview")).toBe(true);
    expect(isWorkbenchLayer("loops")).toBe(true);
    expect(isWorkbenchLayer("harness")).toBe(true);
    expect(isWorkbenchLayer("codify")).toBe(true);
    expect(isWorkbenchLayer("unknown")).toBe(false);

    expect(resolveWorkbenchLayer(undefined, "overview")).toBe("overview");
    expect(resolveWorkbenchLayer("invalid", "loops")).toBe("loops");
    expect(resolveWorkbenchLayer("codify", "overview")).toBe("codify");

    expect(
      parseWorkflowBoardSearch({
        env: "env-1",
        projectId: "proj-1",
        card: "card-1",
        stage: "execute",
        layer: "harness",
        run: "run-9",
        definitions: "true",
        file: "goal.yaml",
      }),
    ).toEqual({
      env: "env-1",
      projectId: "proj-1",
      card: "card-1",
      stage: "execute",
      layer: "harness",
      run: "run-9",
      definitions: true,
      file: "goal.yaml",
    });
  });

  it("normalizes Hermes YAML relative file names and rejects path traversal", () => {
    expect(normalizeHermesYamlFileName("goal-loop")).toEqual({
      ok: true,
      fileName: "goal-loop.yaml",
    });
    expect(normalizeHermesYamlFileName("flows/verify.yml")).toEqual({
      ok: true,
      fileName: "flows/verify.yml",
    });
    expect(normalizeHermesYamlFileName("")).toEqual({ ok: false });
    expect(normalizeHermesYamlFileName("../outside.yaml")).toEqual({ ok: false });
    expect(normalizeHermesYamlFileName("/abs/file.yaml")).toEqual({ ok: false });
  });

  it("normalizes and upserts harness policy rule overrides", () => {
    expect(
      normalizePolicyOverrideDraft({
        ruleId: "  ",
        verdict: "deny",
        pattern: "",
        reason: "",
      }),
    ).toBeNull();

    const first = normalizePolicyOverrideDraft({
      ruleId: " git-no-verify ",
      verdict: "deny",
      pattern: " --no-verify ",
      reason: " Enforce hooks ",
    });
    expect(first).toEqual({
      ruleId: "git-no-verify",
      verdict: "deny",
      pattern: "--no-verify",
      reason: "Enforce hooks",
    });

    const list = upsertPolicyOverrideList([], first!);
    expect(list).toHaveLength(1);
    const updated = upsertPolicyOverrideList(list, {
      ...first!,
      verdict: "ask",
    });
    expect(updated).toEqual([
      {
        ruleId: "git-no-verify",
        verdict: "ask",
        pattern: "--no-verify",
        reason: "Enforce hooks",
      },
    ]);
  });

  it("filters lessons, validates archive targets, and resolves environment projects", () => {
    const makeLesson = (id: string, status: LessonProposal["status"]): LessonProposal => ({
      lessonId: WorkbenchLessonId.make(id),
      projectId: PROJ_1,
      title: id,
      summary: "Summary",
      targetKind: "agents_md",
      targetPath: WorkbenchRelativePath.make("AGENTS.md"),
      proposedDiff: "+ rule",
      sourceRefs: [],
      incidentIds: [],
      recurrenceCount: PositiveInt.make(2),
      status,
      createdAt: AT,
      updatedAt: AT,
    });

    const lessons = [makeLesson("l1", "proposed"), makeLesson("l2", "applied")];
    expect(filterLessonsByStatus(lessons, "all")).toHaveLength(2);
    expect(filterLessonsByStatus(lessons, "proposed").map((l) => l.lessonId)).toEqual(["l1"]);

    expect(
      buildArchiveRunTarget({ projectId: PROJ_1, cardIdInput: " ", runIdInput: "" }),
    ).toBeNull();
    expect(
      buildArchiveRunTarget({ projectId: PROJ_1, cardIdInput: "card-2", runIdInput: "run-5" }),
    ).toEqual({
      projectId: PROJ_1,
      cardId: "card-2",
      runId: "run-5",
    });

    const projects = [
      { environmentId: ENV_1, projectId: PROJ_1, name: "Scratch", isScratch: true },
      { environmentId: ENV_1, projectId: PROJ_2, name: "LegionCode", isScratch: false },
    ];
    expect(resolveWorkbenchProjectSelection({ projects, environmentId: ENV_1 })?.projectId).toBe(
      PROJ_2,
    );
    expect(
      resolveWorkbenchProjectSelection({
        projects,
        environmentId: ENV_1,
        requestedProjectId: "proj-2",
      })?.name,
    ).toBe("LegionCode");
  });
});
