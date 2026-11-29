/* oxlint-disable react/no-array-index-key -- Preserve source order and repeated identifiers for inspection. */
import type {
  WorkflowBoardCliComparisonPreview,
  WorkflowBoardCliDesignComparison,
} from "@legioncode/contracts";
import { T, useGT } from "gt-react";
import { useState } from "react";

function ComparisonFields({
  rows,
}: {
  rows: ReadonlyArray<readonly [string, string | undefined]>;
}) {
  return (
    <dl className="grid min-w-0 grid-cols-[auto_minmax(0,1fr)] gap-x-2 gap-y-1">
      {rows.flatMap(([label, content]) =>
        content ? (
          <div key={label} className="contents">
            <dt className="text-muted-foreground">{label}</dt>
            <dd className="whitespace-pre-wrap wrap-anywhere">{content}</dd>
          </div>
        ) : (
          []
        ),
      )}
    </dl>
  );
}

export function WorkflowBoardCliComparisonDetails({
  comparison,
}: {
  comparison: WorkflowBoardCliDesignComparison;
}) {
  const gt = useGT();
  return (
    <div className="flex min-w-0 flex-col gap-2">
      <ComparisonFields
        rows={[
          [gt("Decision"), comparison.decisionId],
          [gt("Recommendation"), comparison.recommendation],
          [gt("Recorded selection"), comparison.selectedOptionId],
          [gt("Selection rationale"), comparison.rationale],
          [gt("Source revision count"), comparison.revisionCount?.toString()],
        ]}
      />
      <ul className="grid min-w-0 gap-2 sm:grid-cols-2">
        {comparison.alternatives.map((alternative, index) => (
          <li key={index} className="grid min-w-0 gap-1 rounded-md border p-2">
            <p className="font-medium wrap-anywhere">
              {alternative.name} · {alternative.id}
            </p>
            <ComparisonFields
              rows={[
                [gt("Observable behavior"), alternative.behavior],
                [gt("Usage example"), alternative.usageExample],
                [gt("Constraints"), alternative.constraints.join("\n")],
                [gt("Failure implications"), alternative.failureImplications.join("\n")],
                [gt("Testing approach"), alternative.testingApproach],
                [gt("Tradeoffs"), alternative.tradeoffs.join("\n")],
              ]}
            />
          </li>
        ))}
      </ul>
    </div>
  );
}

function HistoricalComparison({
  record,
}: {
  record: WorkflowBoardCliComparisonPreview["history"][number];
}) {
  const [showSource, setShowSource] = useState(false);
  return (
    <details className="grid min-w-0 gap-2 rounded-md border p-2">
      <summary className="cursor-pointer font-mono wrap-anywhere">{record.sourcePath}</summary>
      <p className="font-mono text-muted-foreground wrap-anywhere">{record.sourceDigest}</p>
      {record.comparison ? (
        <WorkflowBoardCliComparisonDetails comparison={record.comparison} />
      ) : null}
      <details onToggle={(event) => setShowSource(event.currentTarget.open)}>
        <summary className="cursor-pointer">
          <T>Source document</T>
        </summary>
        {showSource ? (
          <pre className="mt-2 max-h-80 overflow-auto whitespace-pre-wrap rounded-md bg-muted p-2 wrap-anywhere">
            {record.sourceText ?? JSON.stringify(record.sourceDocument, null, 2)}
          </pre>
        ) : null}
      </details>
    </details>
  );
}

export function WorkflowBoardCliComparisonReview({
  preview,
}: {
  readonly preview: WorkflowBoardCliComparisonPreview;
}) {
  return (
    <details className="grid min-w-0 gap-2">
      <summary className="cursor-pointer">
        <T>Source design comparisons</T>
      </summary>
      <p className="text-muted-foreground">
        <T>
          Selections and earlier revisions are historical CLI records. Native approval is required.
        </T>
      </p>
      {preview.comparisons.map((comparison, index) => (
        <details key={index} className="grid min-w-0 gap-2 rounded-md border p-2">
          <summary className="cursor-pointer font-mono wrap-anywhere">
            {comparison.id} · {comparison.stageId}
          </summary>
          <WorkflowBoardCliComparisonDetails comparison={comparison} />
        </details>
      ))}
      {preview.history.length || preview.historyTruncated ? (
        <section className="grid min-w-0 gap-1">
          <h4 className="font-medium">
            <T>Comparison history</T>
          </h4>
          {preview.history.map((record) => (
            <HistoricalComparison key={record.sourcePath} record={record} />
          ))}
          {preview.historyTruncated ? (
            <p className="text-muted-foreground">
              <T>The comparison history preview reached its capture limit.</T>
            </p>
          ) : null}
        </section>
      ) : null}
      {preview.diagnostics.length ? (
        <ul className="list-disc ps-4 text-muted-foreground">
          {preview.diagnostics.map((diagnostic, index) => (
            <li key={index} className="wrap-anywhere">
              {diagnostic}
            </li>
          ))}
        </ul>
      ) : null}
    </details>
  );
}
