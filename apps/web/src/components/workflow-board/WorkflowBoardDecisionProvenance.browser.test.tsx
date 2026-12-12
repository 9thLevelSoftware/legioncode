import { ProductDecisionProvenance } from "@legioncode/contracts";
import * as Schema from "effect/Schema";
import { expect, it } from "vite-plus/test";
import { render } from "../../../test/render";
import { WorkflowBoardDecisionProvenance } from "./WorkflowBoardDecisionProvenance";

const decode = Schema.decodeUnknownSync(ProductDecisionProvenance);
const digest = (letter: string) => `sha256:${letter.repeat(64)}`;

it("keeps settled source identities passive and inspectable with zero ordinary rows, including omitted-only history", async () => {
  const legacy = decode({
    historicalOnly: true,
    observationBoundary: "exportSnapshot",
    truncated: false,
    omittedLinkCount: 0,
    omitted: [],
    recordCount: 3,
    recordsTruncated: false,
    records: ["accepted", "open", "unavailable"].map((status, index) => ({
      sourceProjectId: "source",
      baselineId: "baseline",
      baselineDigest: digest("a"),
      requirementId: `REQ-${index}`,
      cardId: `legacy-card-${index}`,
      decisionId: `DEC-${index}`,
      status,
    })),
  });
  let history = legacy;
  const ui = () => <WorkflowBoardDecisionProvenance history={history} />;
  await using screen = await render(ui());
  await screen.getByText("Archived decision provenance (3)", { exact: true }).click();
  for (const status of ["Accepted in source", "Open in source", "Unavailable in source"])
    await expect.element(screen.getByText(status, { exact: true })).toBeVisible();
  const row = {
    sourceProjectId: "source",
    baselineId: "baseline",
    baselineDigest: digest("a"),
    cardId: "settled-card",
    decisionId: "DEC-settled",
    proposalId: "accepted-proposal",
    sourceRevision: 4,
    status: "accepted",
    previousAnswerDigest: digest("b"),
    proposedAnswerDigest: digest("c"),
    reasonDigest: digest("d"),
    sourceBindingDigest: digest("e"),
    impactDigest: digest("f"),
    proposalDigest: digest("1"),
    proposedBy: "Source proposer",
    proposedAt: "2026-11-29T12:00:00Z",
    settledBy: "Source approver",
    settledAt: "2026-11-29T12:01:00Z",
    acceptedRevision: 5,
    identityDigest: digest("2"),
  };
  history = decode({
    ...legacy,
    records: [],
    recordCount: 0,
    settledRevisions: {
      schemaVersion: 1,
      recordCount: 3,
      recordsTruncated: true,
      omittedRecordCount: 1,
      records: [
        row,
        {
          ...row,
          proposalId: "withdrawn-proposal",
          status: "withdrawn",
          proposedBy: "Withdraw proposer",
          settledBy: "Source withdrawer",
          acceptedRevision: null,
          identityDigest: digest("3"),
        },
      ],
    },
  });
  await screen.rerender(ui());
  await expect
    .element(screen.getByText("Settled decision revisions (3)", { exact: true }))
    .toBeVisible();
  await expect.element(screen.getByText("Showing 2 of 3 settled revision records.")).toBeVisible();
  await expect
    .element(screen.getByText("Unavailable or omitted settled revisions: 1."))
    .toBeVisible();
  await expect.element(screen.getByText("Withdrawn in source", { exact: true })).toBeVisible();
  await expect
    .element(screen.getByText("Settled by: Source approver · 2026-11-29T12:01:00Z"))
    .toBeVisible();
  await expect.element(screen.getByText(digest("b"), { exact: true })).not.toBeInTheDocument();
  await screen.getByText("Settled revision identities", { exact: true }).nth(0).click();
  await expect.element(screen.getByText("Previous answer digest", { exact: true })).toBeVisible();
  await expect.element(screen.getByText(digest("b"), { exact: true })).toBeVisible();
  await expect.element(screen.getByText("Accepted card revision", { exact: true })).toBeVisible();
  expect(screen.container.querySelector("button,input,textarea,a")).toBeNull();
  history = decode({
    ...legacy,
    records: [],
    recordCount: 0,
    settledRevisions: {
      schemaVersion: 1,
      recordCount: 0,
      recordsTruncated: false,
      omittedRecordCount: 2,
      records: [],
    },
  });
  await screen.rerender(ui());
  await expect
    .element(screen.getByText("Unavailable or omitted settled revisions: 2."))
    .toBeVisible();
  await expect
    .element(screen.getByText("Settled decision revisions (0)", { exact: true }))
    .toBeVisible();
  await expect
    .element(screen.getByText("Withdrawn in source", { exact: true }))
    .not.toBeInTheDocument();
  history = legacy;
  await screen.rerender(ui());
  await expect.element(screen.getByText("Unavailable in source", { exact: true })).toBeVisible();
  await expect
    .element(screen.getByText("Settled decision revisions (0)", { exact: true }))
    .not.toBeInTheDocument();
  expect(screen.container.querySelector("button,input,textarea,a")).toBeNull();
});
