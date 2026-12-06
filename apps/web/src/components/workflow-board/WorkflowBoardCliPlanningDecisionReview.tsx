/* oxlint-disable react/no-array-index-key -- Repeated source identities stay visible in their recorded order. */
import type {
  WorkflowBoardCliDiscussDecision,
  WorkflowBoardCliPlanningDecisionPreview,
} from "@legioncode/contracts";
import { useGT } from "gt-react";
import { useState, type ReactNode } from "react";

function SourceDisclosure(props: { readonly label: string; readonly children: () => ReactNode }) {
  const [open, setOpen] = useState(false);
  return (
    <details
      className="min-w-0 rounded-md border p-2"
      onToggle={(event) => setOpen(event.currentTarget.open)}
    >
      <summary className="cursor-pointer font-medium wrap-anywhere">{props.label}</summary>
      {open ? <div className="mt-2 grid min-w-0 gap-2">{props.children()}</div> : null}
    </details>
  );
}

function SourceFields(props: {
  readonly rows: ReadonlyArray<readonly [string, string | undefined]>;
}) {
  const gt = useGT();
  return (
    <dl className="grid min-w-0 grid-cols-[auto_minmax(0,1fr)] gap-x-2 gap-y-1">
      {props.rows.map(([label, value]) => (
        <div key={label} className="contents">
          <dt className="text-muted-foreground">{label}</dt>
          <dd className="whitespace-pre-wrap wrap-anywhere">
            {value ?? gt("Not recorded in source")}
          </dd>
        </div>
      ))}
    </dl>
  );
}

function DecisionRecord({ decision }: { readonly decision: WorkflowBoardCliDiscussDecision }) {
  const gt = useGT();
  const planning = decision.planning;
  return (
    <SourceDisclosure label={`${decision.id} · ${decision.status}`}>
      {() => (
        <>
          <SourceFields
            rows={[
              [gt("Source decision ID"), decision.id],
              [gt("Source status"), decision.status],
              [gt("Statement"), decision.statement],
            ]}
          />
          {planning ? (
            <>
              <SourceFields
                rows={[
                  [gt("Planning decision ID"), planning.id],
                  [gt("Name"), planning.name],
                  [gt("Question"), planning.question],
                  [gt("Source decision kind"), planning.kind],
                  [gt("Blocking in source"), planning.blocking ? gt("Yes") : gt("No")],
                  [
                    gt("Prerequisite IDs"),
                    planning.prerequisiteIds.join(" · ") || gt("None in source"),
                  ],
                  [gt("Recommended option ID"), planning.recommendedOptionId],
                ]}
              />
              <SourceDisclosure label={gt("Source-authored evidence")}>
                {() =>
                  planning.evidence.length ? (
                    planning.evidence.map((evidence, index) => (
                      <div key={index} className="rounded border p-2">
                        <SourceFields
                          rows={[
                            [gt("Source evidence kind"), evidence.kind],
                            [gt("Statement"), evidence.statement],
                            [gt("Source path"), evidence.path],
                            [gt("Source digest"), evidence.digest],
                          ]}
                        />
                      </div>
                    ))
                  ) : (
                    <p>{gt("None in source")}</p>
                  )
                }
              </SourceDisclosure>
              <SourceDisclosure label={gt("Source decision options")}>
                {() =>
                  planning.options.length ? (
                    planning.options.map((option, index) => (
                      <div key={index} className="rounded border p-2">
                        <SourceFields
                          rows={[
                            [gt("Option ID"), option.id],
                            [gt("Option label"), option.label],
                            [gt("Consequences"), option.consequence],
                          ]}
                        />
                      </div>
                    ))
                  ) : (
                    <p>{gt("None in source")}</p>
                  )
                }
              </SourceDisclosure>
              <h5 className="font-medium">{gt("Source resolution")}</h5>
              {planning.resolution ? (
                <SourceFields
                  rows={[
                    [gt("Disposition"), planning.resolution.disposition],
                    [gt("Response"), planning.resolution.response],
                    [gt("Selected option ID"), planning.resolution.selectedOptionId],
                    [gt("Source resolution time"), planning.resolution.resolvedAt],
                  ]}
                />
              ) : (
                <p>{gt("Not recorded in source")}</p>
              )}
            </>
          ) : (
            <p>{gt("No structured planning data in this source record.")}</p>
          )}
        </>
      )}
    </SourceDisclosure>
  );
}

export function WorkflowBoardCliPlanningDecisionReview({
  preview,
}: {
  readonly preview: WorkflowBoardCliPlanningDecisionPreview;
}) {
  const gt = useGT();
  return (
    <section
      aria-label={gt("Planning decision source review")}
      className="grid min-w-0 gap-2 border-t pt-2 text-xs"
    >
      <h4 className="font-medium">{gt("Planning decision source review")}</h4>
      <p className="text-muted-foreground">
        {gt(
          "Read-only source snapshot. Decisions, evidence labels and resolution times do not establish native approval, readiness, import or takeover authority.",
        )}
      </p>
      <p>
        {preview.structurallyValid
          ? gt("No structural errors reported; native authority remains unverified.")
          : gt("Source structure or bindings require review.")}
      </p>
      <SourceFields
        rows={[
          [
            gt("Unresolved blocking IDs in parsed Spec records"),
            preview.unresolvedBlockingIds.join(" · ") || gt("None in source"),
          ],
        ]}
      />
      <SourceDisclosure label={gt("Planning decision source bindings")}>
        {() =>
          preview.sources.map((source, index) => (
            <div key={index} className="grid min-w-0 gap-2 rounded border p-2">
              <SourceFields
                rows={[
                  [gt("Source role"), source.role],
                  [gt("Source path"), source.path],
                  [gt("Source digest"), source.digest],
                ]}
              />
              {source.unparsedDecisions.length ? (
                <SourceDisclosure label={gt("Unparsed source decision records")}>
                  {() => (
                    <pre className="overflow-auto whitespace-pre-wrap wrap-anywhere">
                      {JSON.stringify(source.unparsedDecisions, null, 2)}
                    </pre>
                  )}
                </SourceDisclosure>
              ) : null}
            </div>
          ))
        }
      </SourceDisclosure>
      <SourceDisclosure label={gt("Selected Spec decisions")}>
        {() =>
          preview.selectedDecisions.length ? (
            preview.selectedDecisions.map((decision, index) => (
              <DecisionRecord key={index} decision={decision} />
            ))
          ) : (
            <p>{gt("None in source")}</p>
          )
        }
      </SourceDisclosure>
      <SourceDisclosure label={gt("Current canonical discussion decisions")}>
        {() =>
          preview.canonicalDecisions.length ? (
            preview.canonicalDecisions.map((decision, index) => (
              <DecisionRecord key={index} decision={decision} />
            ))
          ) : (
            <p>{gt("None in source")}</p>
          )
        }
      </SourceDisclosure>
      <SourceDisclosure label={gt("Planning decision diagnostics")}>
        {() =>
          preview.diagnostics.map((diagnostic, index) => (
            <div key={index} className="grid gap-1 rounded border p-2">
              <p className="font-mono wrap-anywhere">
                {diagnostic.code} · {diagnostic.decisionIds.join(" · ")}
              </p>
              <p className="whitespace-pre-wrap wrap-anywhere">{diagnostic.message}</p>
            </div>
          ))
        }
      </SourceDisclosure>
    </section>
  );
}
