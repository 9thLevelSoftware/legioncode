import type { ProductAcceptanceHistory } from "@legioncode/contracts";
import { T, useGT, Var } from "gt-react";
import { useState } from "react";

export function WorkflowBoardAcceptanceHistory({
  history,
}: {
  readonly history: ProductAcceptanceHistory;
}) {
  const gt = useGT();
  const [open, setOpen] = useState(false);
  return (
    <details
      className="rounded-lg border p-3 text-xs"
      onToggle={(event) => setOpen(event.currentTarget.open)}
    >
      <summary className="cursor-pointer text-sm font-medium">
        <T>
          Archived acceptance identities (<Var>{history.recordCount}</Var>)
        </T>
      </summary>
      {open ? (
        <div className="mt-3 grid gap-2">
          <p className="text-muted-foreground">
            <T>Archived records are for reference. Current work requires local approval.</T>
          </p>
          {history.recordsTruncated ? (
            <p>
              <T>
                Showing <Var>{history.records.length}</Var> of <Var>{history.recordCount}</Var>{" "}
                retained records. Download intent for the full archive.
              </T>
            </p>
          ) : null}
          <p>
            <T>
              Source records omitted: <Var>{history.omittedRecordCount}</Var>
            </T>
          </p>
          <ul className="divide-y">
            {history.records.map((record) => (
              <li
                key={JSON.stringify([record.sourceProjectId, record.cardId, record.eventId])}
                className="grid gap-1 py-2"
              >
                <p className="font-medium wrap-anywhere">
                  {record.cardId} · {record.criterionId} · {record.eventId}
                </p>
                <dl className="grid min-w-0 grid-cols-[auto_minmax(0,1fr)] gap-x-2">
                  {[
                    [gt("Source project"), record.sourceProjectId],
                    [gt("Product baseline"), `${record.baselineId} · ${record.baselineDigest}`],
                    [gt("Plan approval"), record.planApprovalId],
                    [gt("Plan digest"), record.planDigest],
                    [gt("Spec digest"), record.specDigest],
                    [gt("Product link set digest"), record.linkSetDigest],
                    ...(record.event.kind === "procedureObservation"
                      ? [[gt("Procedure digest"), record.event.procedureDigest]]
                      : [
                          [gt("Selected method"), record.event.methodId],
                          [gt("Catalog digest"), record.event.catalogDigest],
                          [gt("Method digest"), record.event.methodDigest],
                        ]),
                    [gt("Event fingerprint"), record.recordDigest],
                    [gt("Identity digest"), record.identityDigest],
                  ].map(([label, value]) => (
                    <div key={label} className="contents">
                      <dt className="text-muted-foreground">{label}</dt>
                      <dd className="font-mono wrap-anywhere">{value}</dd>
                    </div>
                  ))}
                </dl>
              </li>
            ))}
          </ul>
        </div>
      ) : null}
    </details>
  );
}
