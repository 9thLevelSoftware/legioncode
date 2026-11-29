import {
  EnvironmentId,
  ProjectId,
  WorkflowCardId,
  type WorkflowBoardIntakeSourceAssessment as Assessment,
} from "@legioncode/contracts";
import { expect, it, vi } from "vite-plus/test";
import { Atom, AtomRegistry } from "effect/reactivity";
import { RegistryContext } from "@effect/atom-react";
import { render, act } from "../../../test/render";
import type { IntakeSourceAssessmentCard } from "./WorkflowBoardIntakeSourceAssessment.logic";
import { WorkflowBoardIntakeSourceAssessment } from "./WorkflowBoardIntakeSourceAssessment";

const state = vi.hoisted(() => ({
  permission: null as Atom.Atom<boolean> | null,
  assessment: null as Atom.Atom<string> | null,
  result: null as Assessment | null,
  query: vi.fn(),
}));
vi.mock("../../state/workflowBoard", () => ({
  workflowBoard: {
    readPermissionAtom: () => state.permission,
    assessIntakeSources: () => state.assessment,
  },
}));
vi.mock("../../state/query", () => ({
  useEnvironmentQuery: (atom: unknown) => {
    if (atom) state.query();
    return { data: atom ? state.result : null, isSuccess: !!atom, isPending: false, error: null };
  },
}));

it("reads explicitly, rejects stale or mismatched captures and withdraws inspection with read access", async () => {
  const permission = Atom.make(true);
  state.permission = permission;
  state.assessment = Atom.make("assessment");
  const registry = AtomRegistry.make();
  using _registry = { [Symbol.dispose]: () => registry.dispose() };
  state.query.mockReset();
  const environmentId = EnvironmentId.make("environment-test");
  const card = {
    projectId: ProjectId.make("project-test"),
    cardId: WorkflowCardId.make("card-test"),
    revision: 4,
    spec: {
      specDigest: "spec-four",
      intakeAnalysis: {
        observedSources: [
          { path: "package.json", digest: "captured", entryPoints: ["retained-entry"] },
        ],
      },
    },
  } satisfies IntakeSourceAssessmentCard;
  const result: Assessment = {
    projectId: card.projectId,
    cardId: card.cardId,
    revision: card.revision,
    specDigest: "spec-four",
    observationBoundary: "currentRegisteredProjectRoot",
    sources: [
      { path: "package.json", capturedDigest: "captured", currentDigest: null, status: "missing" },
    ],
    uncapturedProbePaths: ["Cargo.toml"],
  };
  state.result = result;
  const ui = () => (
    <RegistryContext.Provider value={registry}>
      <WorkflowBoardIntakeSourceAssessment card={card} environmentId={environmentId} />
    </RegistryContext.Provider>
  );
  await using screen = await render(ui());
  expect(state.query).not.toHaveBeenCalled();
  await screen.getByRole("button", { name: "Check source freshness" }).click();
  await expect.element(screen.getByText("package.json: Missing")).toBeVisible();
  await screen.getByText("Paths without a prior capture").click();
  await expect
    .element(screen.getByText("These paths were never captured. Their prior presence is unknown."))
    .toBeVisible();
  state.result = {
    ...result,
    sources: [{ ...result.sources[0]!, status: "unavailable", unavailableReason: "linkedPath" }],
  };
  await screen.rerender(ui());
  await expect.element(screen.getByText("Linked path cannot be inspected safely.")).toBeVisible();
  state.result = { ...result, sources: [{ ...result.sources[0]!, capturedDigest: "foreign" }] };
  await screen.rerender(ui());
  await expect
    .element(screen.getByRole("alert"))
    .toHaveTextContent(
      "The Spec or captured sources changed. Refresh this card before checking again.",
    );
  await expect.element(screen.getByText("package.json: Missing")).not.toBeInTheDocument();
  state.result = { ...result, revision: 3 };
  await screen.rerender(ui());
  await expect.element(screen.getByRole("alert")).toBeVisible();
  await act(() => registry.set(permission, false));
  await screen.rerender(ui());
  await expect
    .element(screen.getByRole("button", { name: "Check source freshness" }))
    .not.toBeInTheDocument();
  await act(() => registry.set(permission, true));
  state.result = result;
  await screen.rerender(ui());
  await expect.element(screen.getByText("package.json: Missing")).not.toBeInTheDocument();
});
