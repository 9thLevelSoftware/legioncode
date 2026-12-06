import type { WorkflowBoardPreparationObligations } from "@legioncode/contracts";
import { T } from "gt-react";

export function WorkflowBoardPreparationKnowledgeSources({
  sources,
}: {
  readonly sources: WorkflowBoardPreparationObligations["knowledgeSources"];
}) {
  if (!sources?.length) return null;
  return (
    <section className="grid min-w-0 gap-1 text-xs">
      <h5 className="font-medium">
        <T>Declared knowledge sources</T>
      </h5>
      <p className="text-muted-foreground">
        <T>Captured source provenance. Stage decisions and artifact inputs show declared uses.</T>
      </p>
      <ul className="grid gap-1">
        {sources.map((source, index) => (
          // oxlint-disable-next-line react/no-array-index-key -- Ordered declarations may repeat exact paths; rows have no interactive state.
          <li key={`${index}:${source.path}`} className="font-mono wrap-anywhere">
            {source.path} · {source.digest}
          </li>
        ))}
      </ul>
    </section>
  );
}
