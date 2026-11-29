import {
  EnvironmentId,
  ProjectId,
  WorkflowCardId,
  type AcceptanceMethodOption,
  type WorkflowBoardCliMixedCatalogDraft,
  type WorkflowBoardComponentAssurancePreview,
  type WorkflowCardDetail,
} from "@legioncode/contracts";
import { Atom } from "effect/reactivity";
import { expect, it, vi } from "vite-plus/test";
import "~/index.css";
import { render } from "../../../test/render";
import { WorkflowBoardCliBoundMethodAuthoring } from "./WorkflowBoardCliBoundMethodAuthoring";
import { WorkflowBoardCliMethodCompletion } from "./WorkflowBoardCliMethodCatalog";

const state = vi.hoisted(() => ({
  preview: null as WorkflowBoardComponentAssurancePreview | null,
  reads: vi.fn(),
  complete: vi.fn(),
}));
const read = Atom.make(true);
vi.mock("../../state/workflowBoard", () => ({
  workflowBoard: {
    cliComponentAssuranceReadPermissionAtom: () => read,
    cliComponentAssurance: () => "preview",
    completeCliMethodCatalog: { permissionAtom: () => read },
  },
}));
vi.mock("../../state/query", () => ({
  useEnvironmentQuery: (query: unknown) => {
    if (query) state.reads();
    return {
      data: query ? state.preview : null,
      isSuccess: !!query && state.preview !== null,
      isPending: false,
      error: null,
      refresh: vi.fn(),
    };
  },
}));
vi.mock("../../state/use-atom-command", () => ({ useAtomCommand: () => state.complete }));

function fixture(assuranceFirst: boolean) {
  const selection = {
    planKey: "plan",
    methodKey: "method",
    criterionId: "AC-1",
    methodId: "validator",
    validatorId: "native-json",
    assetEntryId: "operator-json",
  };
  const subject = {
    sourceDigest: "sha256:source",
    assuranceManifestDigest: "sha256:assurance",
    specManifestDigest: "sha256:spec-manifest",
    sourcePlanPath: ".legion-cli/plan.yaml",
    sourcePlanSha256: "sha256:source-plan",
    sourceMethodKey: "method",
    sourceMethodSha256: "a".repeat(64),
    ...selection,
    assetEntryDigest: "b".repeat(64),
  };
  const bound: Extract<AcceptanceMethodOption, { kind: "assurance" }> = {
    id: "validator",
    kind: "assurance",
    taskIds: ["task"],
    assurance: {
      expectedObservation: "JSON meets its declared contract.",
      phase: "preDelivery",
      boundary: "real",
      predicate: {
        kind: "assuranceResult",
        validatorId: selection.validatorId,
        assetEntryId: selection.assetEntryId,
        assetEntryDigest: subject.assetEntryDigest,
        bindingDigest: "sha256:bound",
      },
    },
  };
  const methods: WorkflowBoardCliMixedCatalogDraft["criteria"][number]["methods"] = [
    {
      id: "check",
      kind: "taskCheck",
      taskId: "task",
      sourceCommand: "node task.mjs",
      argv: ["node", "task.mjs"],
      expectedObservation: { kind: "checkObservation", text: "Input is preserved." },
      sourceDigest: "sha256:check",
      requiredLocalFields: ["procedure", "phase", "boundary", "fixtures", "route"],
    },
    {
      id: "validator",
      kind: "assurance",
      expectedObservation: { kind: "observation", text: bound.assurance.expectedObservation },
      sourceDigest: `sha256:${subject.sourceMethodSha256}`,
      requiredLocalFields: [],
    },
  ];
  const source: WorkflowBoardCliMixedCatalogDraft = {
    sourceDigest: subject.sourceDigest,
    manifestDigest: "sha256:manifest",
    historicalDigest: "sha256:history",
    criteria: [
      {
        criterionId: "AC-1",
        taskIds: ["task"],
        notApplicableWhen: null,
        methodSelection: "explicit_method",
        sourceKey: "acceptanceMappings/0",
        sourceDigest: "sha256:mapping",
        methods: assuranceFirst ? [...methods].reverse() : methods,
      },
    ],
  };
  const card = {
    cardId: WorkflowCardId.make("card"),
    projectId: ProjectId.make("project"),
    revision: 5,
    stage: "plan",
    cliAdoptionReview: {
      sourceDigest: subject.sourceDigest,
      spec: { manifestDigest: subject.specManifestDigest },
      mixedCatalogDraft: source,
      componentAssurance: { source: selection, bindingDigest: "sha256:bound", latestReceipt: null },
      methodCompletion: {
        status: "confirmable",
        expectedRevision: 5,
        planDigest: "sha256:plan",
        manifestDigest: source.manifestDigest,
        catalogDigest: "sha256:catalog",
        historicalDigest: source.historicalDigest,
        predecessorReceiptId: null,
        receipt: null,
        blocker: null,
      },
    },
    cliImport: {
      adoption: {
        assuranceSource: {
          specId: "SPEC",
          digest: subject.assuranceManifestDigest,
          unavailableCount: 0,
          omittedSourceCount: 0,
          records: [
            {
              key: "plan",
              kind: "plan",
              sourceSpecId: "SPEC",
              source: { path: subject.sourcePlanPath, digest: subject.sourcePlanSha256 },
              validators: [
                {
                  id: selection.validatorId,
                  extensionCheckId: "json-contract",
                  acceptanceIds: ["AC-1"],
                },
              ],
            },
            {
              key: "method",
              kind: "acceptanceMethod",
              sourceSpecId: "SPEC",
              methods: [{ id: "validator", validatorId: selection.validatorId }],
            },
          ],
        },
      },
    },
  } as unknown as WorkflowCardDetail;
  const preview: WorkflowBoardComponentAssurancePreview = {
    cardRevision: card.revision,
    subject,
    bindingDigest: "sha256:bound",
    historicalApprovalCount: 0,
    acceptanceMethodCatalog: [{ criterionId: "AC-1", methods: [bound] }],
  };
  return { card, source, bound, preview };
}

it.each([false, true])(
  "composes only the exact inspected bound option in source order (assurance first: %s)",
  async (assuranceFirst) => {
    state.reads.mockReset();
    state.complete.mockReset().mockResolvedValue({ _tag: "Success", value: {} });
    const { card, source, bound, preview } = fixture(assuranceFirst);
    state.preview = preview;
    const use = vi.fn();
    const environmentId = EnvironmentId.make("environment");
    await using screen = await render(
      <WorkflowBoardCliBoundMethodAuthoring
        card={card}
        source={source}
        environmentId={environmentId}
        disabled={false}
        onUseCatalog={use}
      />,
    );
    expect(state.reads).not.toHaveBeenCalled();
    await screen.getByText("Prepare imported acceptance methods", { exact: true }).click();
    await screen
      .getByLabelText("Native task Check procedure for check")
      .fill("Run and inspect the exact task input.");
    await screen.getByRole("checkbox", { name: "Use a real pre-delivery task Check" }).click();
    await screen.getByRole("checkbox", { name: "No fixtures required" }).click();
    const load = screen.getByRole("button", { name: "Load authored methods into Plan" });
    await expect.element(load).toBeDisabled();
    state.preview = { ...preview, cardRevision: 4 };
    await screen.getByRole("button", { name: "Inspect bound validator" }).click();
    await expect.element(load).toBeDisabled();
    state.preview = { ...preview, subject: { ...preview.subject, assetEntryId: "foreign" } };
    await screen.rerender(
      <WorkflowBoardCliBoundMethodAuthoring
        card={card}
        source={source}
        environmentId={environmentId}
        disabled={false}
        onUseCatalog={use}
      />,
    );
    await expect.element(load).toBeDisabled();
    state.preview = preview;
    await screen.rerender(
      <WorkflowBoardCliBoundMethodAuthoring
        card={card}
        source={source}
        environmentId={environmentId}
        disabled={false}
        onUseCatalog={use}
      />,
    );
    await expect.element(screen.getByText("Exact bound validator inspected.")).toBeVisible();
    await load.click();
    const [catalog, checks] = use.mock.lastCall!;
    expect(catalog[0].methods.map((method: AcceptanceMethodOption) => method.id)).toEqual(
      source.criteria[0]!.methods.map((method) => method.id),
    );
    expect(
      catalog[0].methods.find((method: AcceptanceMethodOption) => method.kind === "assurance"),
    ).toEqual(bound);
    expect(checks).toEqual([
      {
        id: "check",
        criterionId: "AC-1",
        argv: ["node", "task.mjs"],
        ownerTaskId: "task",
        description: "Input is preserved.",
      },
    ]);
    const saved = {
      ...card,
      plan: { planDigest: "sha256:plan", acceptanceMethodCatalog: catalog },
    } as WorkflowCardDetail;
    await screen.rerender(
      <WorkflowBoardCliMethodCompletion
        card={saved}
        environmentId={environmentId}
        unsavedPlan={false}
        onActionError={vi.fn()}
      />,
    );
    await screen.getByRole("button", { name: "Confirm local acceptance methods" }).click();
    expect(state.complete).toHaveBeenCalledWith(
      expect.objectContaining({
        input: expect.objectContaining({
          localMethods: [
            {
              criterionId: "AC-1",
              methodId: "check",
              phase: "preDelivery",
              boundary: "real",
              fixtures: [],
              route: "taskCommand",
              externalSource: null,
            },
          ],
        }),
      }),
    );
  },
);
