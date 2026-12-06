import {
  NonNegativeInt,
  ProjectId,
  type ProductReleaseDeliveryOperation,
  type ProductReleaseSnapshot,
} from "@legioncode/contracts";
import { expect, it, vi } from "vite-plus/test";
import { page } from "vite-plus/test/browser";
import "~/index.css";

import { render } from "../../../test/render";
import { WorkflowBoardReleaseDelivery } from "./WorkflowBoardReleaseDelivery";

it("keeps configured local delivery separate from manual outcomes and requires exact current authorization", async () => {
  const operation: ProductReleaseDeliveryOperation = {
    operationId: "local-install",
    digest: `sha256:${"a".repeat(64)}`,
    candidateId: "candidate",
    candidateDigest: `sha256:${"b".repeat(64)}`,
    artifactIdentity: `sha256:${"c".repeat(64)}`,
    sourceIdentity: "commit:A",
    destination: "isolated-target",
    operation: `local-immutable-artifact/v1:sha256:${"d".repeat(64)}`,
    procedure: "Install only the authorized immutable artifact.",
    authorizedBy: "Owner",
    authorizedAt: "2026-11-29T00:00:00Z",
    startedBy: null,
    startedAt: null,
    status: "authorized",
    outcomes: [],
  };
  let snapshot: ProductReleaseSnapshot = {
    projectId: ProjectId.make("local-target-project"),
    revision: NonNegativeInt.make(1),
    currentBaselineId: "baseline",
    eligibleAcceptedChanges: [],
    deliveryOperations: [],
    currentCandidate: {
      candidateId: operation.candidateId,
      digest: operation.candidateDigest,
      baselineId: "baseline",
      baselineDigest: "sha256:baseline",
      baselineCurrent: true,
      content: {
        title: "Local artifact",
        artifactIdentity: operation.artifactIdentity,
        sourceIdentity: operation.sourceIdentity,
        destination: operation.destination,
        acceptedChangeReceiptIds: ["accepted"],
        capabilityIds: [],
        criteria: [],
      },
      approvedBy: "Owner",
      approvedAt: operation.authorizedAt,
      observations: [],
      integrationVerified: true,
      preDeliveryReady: true,
      deliveryObserved: false,
      scopeVerified: false,
      remainingCapabilityIds: [],
      blockers: [],
    },
  };
  const action = vi.fn(async () => null);
  const local = vi.fn(async () => null);
  const view = (
    available = true,
    canOperate = true,
    configured: string | null = operation.operation,
  ) => (
    <WorkflowBoardReleaseDelivery
      snapshot={snapshot}
      canMutate={canOperate}
      pending={false}
      onAction={action}
      localDeliveryAvailable={available}
      localTargetOperation={configured}
      localTargetProcedure={operation.procedure}
      canRunLocalDelivery={canOperate}
      canReconcileLocalDelivery={canOperate}
      onLocalOperation={local}
    />
  );
  await using screen = await render(view(false), { router: false }); // The delivery form has no navigation.
  await expect
    .element(screen.getByRole("button", { name: "Authorize local artifact delivery" }))
    .not.toBeInTheDocument();
  await screen.rerender(view());
  await screen.getByRole("button", { name: "Authorize local artifact delivery" }).click();
  const dialog = page.getByRole("dialog");
  await expect.element(dialog.getByText(operation.operation, { exact: true })).toBeVisible();
  await expect
    .element(dialog.getByRole("textbox", { name: "Manual delivery operation" }))
    .not.toBeInTheDocument();
  await expect
    .element(dialog.getByRole("textbox", { name: "Delivery procedure" }))
    .not.toBeInTheDocument();
  await expect.element(dialog.getByText(operation.procedure, { exact: true })).toBeVisible();
  await dialog.getByRole("button", { name: "Authorize operation" }).click();
  expect(action).toHaveBeenCalledExactlyOnceWith(
    {
      type: "authorizeDelivery",
      candidateId: operation.candidateId,
      candidateDigest: operation.candidateDigest,
      operation: operation.operation,
      procedure: operation.procedure,
    },
    expect.objectContaining({ revision: 1, projectId: snapshot.projectId }),
  );
  snapshot = { ...snapshot, deliveryOperations: [operation] };
  await screen.rerender(view());
  await expect
    .element(screen.getByRole("button", { name: "Begin manual delivery" }))
    .not.toBeInTheDocument();
  await expect.element(screen.getByRole("button", { name: "Revoke authorization" })).toBeEnabled();
  await screen.rerender(view(true, false));
  await expect
    .element(screen.getByRole("button", { name: "Run local artifact delivery" }))
    .toBeDisabled();
  await screen.rerender(view(true, true, null));
  await expect
    .element(screen.getByRole("button", { name: "Run local artifact delivery" }))
    .toBeDisabled();
  snapshot = {
    ...snapshot,
    deliveryOperations: [{ ...operation, procedure: "An unrelated procedure" }],
  };
  await screen.rerender(view());
  await expect
    .element(screen.getByRole("button", { name: "Run local artifact delivery" }))
    .toBeDisabled();
  snapshot = { ...snapshot, deliveryOperations: [operation] };
  snapshot = {
    ...snapshot,
    currentCandidate: { ...snapshot.currentCandidate!, digest: "sha256:stale" },
  };
  await screen.rerender(view());
  await expect
    .element(screen.getByRole("button", { name: "Run local artifact delivery" }))
    .toBeDisabled();
  snapshot = {
    ...snapshot,
    currentCandidate: { ...snapshot.currentCandidate!, digest: operation.candidateDigest },
  };
  await screen.rerender(view());
  await screen.getByRole("button", { name: "Run local artifact delivery" }).click();
  expect(local).toHaveBeenCalledExactlyOnceWith("run", operation);
  snapshot = { ...snapshot, deliveryOperations: [{ ...operation, status: "unknown" }] };
  await screen.rerender(view());
  await expect
    .element(screen.getByRole("button", { name: "Record delivery outcome" }))
    .not.toBeInTheDocument();
  await expect
    .element(screen.getByRole("button", { name: "Run local artifact delivery" }))
    .not.toBeInTheDocument();
  await screen.getByRole("button", { name: "Reconcile local artifact delivery" }).click();
  expect(local).toHaveBeenLastCalledWith(
    "reconcile",
    expect.objectContaining({
      operationId: operation.operationId,
      digest: operation.digest,
      status: "unknown",
    }),
  );
  await screen.rerender(view(false));
  await expect
    .element(screen.getByRole("button", { name: "Record delivery outcome" }))
    .not.toBeInTheDocument();
  expect(action).toHaveBeenCalledTimes(1);
});
