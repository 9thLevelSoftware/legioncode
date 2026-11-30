import {
  EnvironmentId,
  NonNegativeInt,
  ProjectId,
  WorkflowCardId,
  type ProductDesignSnapshot,
} from "@legioncode/contracts";
import { Atom } from "effect/reactivity";
import { expect, it, vi } from "vite-plus/test";
import "~/index.css";
import { render } from "../../../test/render";
import { WorkflowBoardAuthoringDrafts } from "./WorkflowBoardAuthoringDrafts";
import { WorkflowBoardDesignWorkspace } from "./WorkflowBoardDesignWorkspace";

const state = vi.hoisted(() => ({ apply: vi.fn() }));
const permitted = Atom.make(true);
vi.mock("../../state/workflowBoard", () => ({
  workflowBoard: { applyDesignCommand: { permissionAtom: () => permitted } },
}));
vi.mock("../../state/use-atom-command", () => ({ useAtomCommand: () => state.apply }));

it("requires exact current impact re-review while preserving review text through stale and unavailable scope", async () => {
  state.apply.mockReset().mockResolvedValue({ _tag: "Success", value: {} });
  const refreshed = vi.fn();
  const impact: NonNullable<ProductDesignSnapshot["downstreamImpact"]> = {
    digest: `sha256:${"a".repeat(64)}`,
    complete: true,
    replacesAcceptedDesign: true,
    diagnostic: null,
    artifactImpact: {
      changes: [
        { artifactId: "ledger-core", change: "modified" },
        { artifactId: "legacy-store", change: "removed" },
        { artifactId: "audit-view", change: "added" },
      ],
      affectedArtifactIds: ["unchanged-reader"],
      affectedRequirementIds: ["REQ-storage", "REQ-audit"],
      nonArtifactContentChanged: true,
      complete: true,
      diagnostic: null,
    },
    affectedWork: [
      {
        cardId: WorkflowCardId.make("affected-card"),
        systemDesignRequired: true,
        capabilityIds: ["ledger-read"],
        planDigest: "sha256:plan",
        approvalIds: ["approval-one"],
        subjectDigest: `sha256:${"c".repeat(64)}`,
      },
    ],
  };
  let snapshot: ProductDesignSnapshot = {
    projectId: ProjectId.make("project"),
    revision: NonNegativeInt.make(4),
    currentBaselineId: "baseline",
    accepted: null,
    draft: {
      designId: "design",
      digest: "sha256:design",
      baselineId: "baseline",
      baselineDigest: "sha256:baseline",
      baselineCurrent: true,
      status: "inReview",
      content: { title: "Ledger design", areas: [], artifacts: [] },
      structuralIssues: [],
      review: {
        scope: "Earlier scope",
        procedure: "Earlier review",
        limitations: "Earlier limitations",
        findings: [],
        reviewedBy: "Reviewer",
        reviewedAt: "2026-11-29T00:00:00Z",
      },
      createdBy: "Author",
      createdAt: "2026-11-29T00:00:00Z",
      acceptedBy: null,
      acceptedAt: null,
    },
    downstreamImpact: impact,
  };
  const ui = () => (
    <WorkflowBoardAuthoringDrafts>
      <WorkflowBoardDesignWorkspace
        environmentId={EnvironmentId.make("environment")}
        snapshot={snapshot}
        requirements={[]}
        onRefresh={refreshed}
      />
    </WorkflowBoardAuthoringDrafts>
  );
  await using screen = await render(ui());
  await expect.element(screen.getByText("affected-card", { exact: true })).toBeVisible();
  for (const text of [
    "ledger-core: Modified",
    "legacy-store: Removed",
    "audit-view: Added",
    "unchanged-reader",
    "REQ-storage",
    "REQ-audit",
    "Other Design content changed.",
  ])
    await expect.element(screen.getByText(text, { exact: true })).toBeVisible();
  await expect.element(screen.getByRole("button", { name: "Accept design" })).toBeDisabled();
  await expect.element(screen.getByRole("button", { name: "Re-record review" })).toBeDisabled();
  await screen.getByRole("button", { name: "Inspect affected work" }).click();
  await screen.getByRole("button", { name: "Re-record review" }).click();
  await screen.getByLabelText("Review scope").fill("Review exact affected ledger work");
  await screen
    .getByLabelText("Review procedure")
    .fill("Compare each current approval and Plan subject.");
  await screen.getByLabelText("Review limitations").fill("No new execution evidence.");
  const changed = { ...impact, digest: `sha256:${"b".repeat(64)}` };
  snapshot = { ...snapshot, downstreamImpact: changed };
  await screen.rerender(ui());
  await expect.element(screen.getByRole("button", { name: "Save review" })).toBeDisabled();
  await expect
    .element(screen.getByLabelText("Review scope"))
    .toHaveValue("Review exact affected ledger work");
  snapshot = {
    ...snapshot,
    downstreamImpact: {
      ...changed,
      complete: false,
      digest: null,
      diagnostic: "Current work could not be captured.",
      artifactImpact: {
        changes: [],
        affectedArtifactIds: [],
        affectedRequirementIds: [],
        nonArtifactContentChanged: false,
        complete: false,
        diagnostic: "Declared graph could not be captured.",
      },
    },
  };
  await screen.rerender(ui());
  await expect.element(screen.getByText("Declared artifact impact is incomplete.")).toBeVisible();
  await expect.element(screen.getByText("Declared graph could not be captured.")).toBeVisible();
  await expect
    .element(screen.getByRole("button", { name: "Inspect affected work" }))
    .toBeDisabled();
  await expect.element(screen.getByRole("button", { name: "Save review" })).toBeDisabled();
  await screen.getByRole("button", { name: "Refresh affected work" }).click();
  expect(refreshed).toHaveBeenCalledOnce();
  snapshot = { ...snapshot, downstreamImpact: changed };
  await screen.rerender(ui());
  await screen.getByRole("button", { name: "Inspect affected work" }).click();
  await expect
    .element(screen.getByLabelText("Review procedure"))
    .toHaveValue("Compare each current approval and Plan subject.");
  await screen.getByRole("button", { name: "Save review" }).click();
  expect(state.apply).toHaveBeenCalledWith(
    expect.objectContaining({
      input: expect.objectContaining({
        expectedRevision: 4,
        expectedBaselineId: "baseline",
        action: {
          type: "recordReview",
          designId: "design",
          digest: "sha256:design",
          expectedDownstreamImpactDigest: changed.digest,
          review: {
            scope: "Review exact affected ledger work",
            procedure: "Compare each current approval and Plan subject.",
            limitations: "No new execution evidence.",
            findings: [],
          },
        },
      }),
    }),
  );
  snapshot = {
    ...snapshot,
    revision: NonNegativeInt.make(5),
    draft: {
      ...snapshot.draft!,
      review: { ...snapshot.draft!.review!, downstreamImpactDigest: changed.digest! },
    },
  };
  await screen.rerender(ui());
  await expect.element(screen.getByRole("button", { name: "Accept design" })).toBeEnabled();
  snapshot = { ...snapshot, downstreamImpact: impact };
  await screen.rerender(ui());
  await expect.element(screen.getByRole("button", { name: "Accept design" })).toBeDisabled();
  const { artifactImpact: _artifactImpact, ...legacyImpact } = impact;
  snapshot = { ...snapshot, downstreamImpact: legacyImpact };
  await screen.rerender(ui());
  await expect
    .element(screen.getByText("Declared artifact impact", { exact: true }))
    .not.toBeInTheDocument();
  await expect.element(screen.getByText("affected-card", { exact: true })).toBeVisible();
});
