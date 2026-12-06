import type { ProductDecisionProvenance } from "@legioncode/contracts";
import { T, useGT, Var } from "gt-react";
import { useState } from "react";

export function WorkflowBoardDecisionProvenance({
  history,
}: {
  readonly history: ProductDecisionProvenance;
}) {
  const gt = useGT();
  const [open, setOpen] = useState(false);
  const totalRecords = history.recordCount + (history.settledRevisions?.recordCount ?? 0);
  const statusLabel = {
    accepted: gt("Accepted in source"),
    open: gt("Open in source"),
    unavailable: gt("Unavailable in source"),
  };
  return (
    <details
      className="rounded-lg border p-3 text-xs"
      onToggle={(event) => setOpen(event.currentTarget.open)}
    >
      <summary className="cursor-pointer text-sm font-medium">
        <T>
          Archived decision provenance (<Var>{totalRecords}</Var>)
        </T>
      </summary>
      {open ? (
        <div className="mt-3 grid gap-2">
          <p className="text-muted-foreground">
            <T>
              These states were observed in the source project at export. Verify current links in
              this project separately.
            </T>
          </p>
          {history.recordsTruncated ? (
            <p className="text-muted-foreground">
              <T>
                Showing <Var>{history.records.length}</Var> archived records. Download intent to
                inspect the full archive.
              </T>
            </p>
          ) : null}
          {history.omittedLinkCount > 0 ? (
            <p className="text-muted-foreground">
              <T>
                Source records were unavailable or omitted for <Var>{history.omittedLinkCount}</Var>{" "}
                linked decisions.
              </T>
            </p>
          ) : null}
          <ul className="divide-y">
            {history.records.map((record) => (
              <li
                key={JSON.stringify([
                  record.sourceProjectId,
                  record.baselineId,
                  record.requirementId,
                  record.cardId,
                  record.decisionId,
                ])}
                className="grid gap-1 py-2"
              >
                <p className="font-medium wrap-anywhere">
                  {record.requirementId} · {record.cardId} · {record.decisionId}
                </p>
                <p className="text-muted-foreground">{statusLabel[record.status]}</p>
                <dl className="grid min-w-0 grid-cols-[auto_minmax(0,1fr)] gap-x-2">
                  {[
                    [gt("Source project"), record.sourceProjectId],
                    [gt("Product baseline"), `${record.baselineId} · ${record.baselineDigest}`],
                    [gt("Source card revision"), record.cardRevision?.toString()],
                    [gt("Decision updated at source"), record.decisionUpdatedAt],
                    [gt("Recorded action"), record.lastAction],
                    [gt("Prompt digest"), record.promptDigest],
                    [gt("Answer digest"), record.answerDigest],
                    [gt("Rationale digest"), record.rationaleDigest],
                    [gt("Selection digest"), record.selectionDigest],
                  ].map(([label, value]) =>
                    value === undefined ? null : (
                      <div key={label} className="contents">
                        <dt className="text-muted-foreground">{label}</dt>
                        <dd className="font-mono wrap-anywhere">{value}</dd>
                      </div>
                    ),
                  )}
                </dl>
              </li>
            ))}
          </ul>
          {history.settledRevisions ? (
            <SettledRevisions history={history.settledRevisions} />
          ) : null}
        </div>
      ) : null}
    </details>
  );
}

type SettledHistory = NonNullable<ProductDecisionProvenance["settledRevisions"]>;

function SettledRevisions({ history }: { readonly history: SettledHistory }) {
  return (
    <section className="grid gap-2 border-t pt-2">
      <h4 className="font-medium">
        <T>
          Settled decision revisions (<Var>{history.recordCount}</Var>)
        </T>
      </h4>
      {history.recordsTruncated ? (
        <p className="text-muted-foreground">
          <T>
            Showing <Var>{history.records.length}</Var> of <Var>{history.recordCount}</Var> settled
            revision records.
          </T>
        </p>
      ) : null}
      {history.omittedRecordCount > 0 ? (
        <p className="text-muted-foreground">
          <T>
            Unavailable or omitted settled revisions: <Var>{history.omittedRecordCount}</Var>.
          </T>
        </p>
      ) : null}
      <ul className="divide-y">
        {history.records.map((record) => (
          <SettledRecord
            key={JSON.stringify([
              record.sourceProjectId,
              record.baselineId,
              record.cardId,
              record.decisionId,
              record.proposalId,
              record.identityDigest,
            ])}
            record={record}
          />
        ))}
      </ul>
    </section>
  );
}

function SettledRecord({ record }: { readonly record: SettledHistory["records"][number] }) {
  const gt = useGT();
  const [expanded, setExpanded] = useState(false);
  return (
    <li className="grid gap-1 py-2">
      <p className="font-medium wrap-anywhere">
        {record.cardId} · {record.decisionId} · {record.proposalId}
      </p>
      <p className="text-muted-foreground">
        {record.status === "accepted" ? gt("Accepted in source") : gt("Withdrawn in source")}
      </p>
      <p className="wrap-anywhere">
        <T>Proposed by</T>: {record.proposedBy} · {record.proposedAt}
      </p>
      <p className="wrap-anywhere">
        <T>Settled by</T>: {record.settledBy} · {record.settledAt}
      </p>
      <details onToggle={(event) => setExpanded(event.currentTarget.open)}>
        <summary className="cursor-pointer">
          <T>Settled revision identities</T>
        </summary>
        {expanded ? (
          <dl className="mt-2 grid min-w-0 grid-cols-[auto_minmax(0,1fr)] gap-x-2">
            {[
              [gt("Source project"), record.sourceProjectId],
              [gt("Product baseline"), `${record.baselineId} · ${record.baselineDigest}`],
              [gt("Source card revision"), record.sourceRevision.toString()],
              [gt("Accepted card revision"), record.acceptedRevision?.toString()],
              [gt("Previous answer digest"), record.previousAnswerDigest],
              [gt("Proposed answer digest"), record.proposedAnswerDigest],
              [gt("Reason digest"), record.reasonDigest],
              [gt("Source binding digest"), record.sourceBindingDigest],
              [gt("Impact digest"), record.impactDigest],
              [gt("Proposal digest"), record.proposalDigest],
              [gt("Identity digest"), record.identityDigest],
            ].map(([label, value]) =>
              value === undefined ? null : (
                <div key={label} className="contents">
                  <dt className="text-muted-foreground">{label}</dt>
                  <dd className="font-mono wrap-anywhere">{value}</dd>
                </div>
              ),
            )}
          </dl>
        ) : null}
      </details>
    </li>
  );
}
