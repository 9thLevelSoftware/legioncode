import { WorkflowBoardCliAcceptancePlanReview } from "./WorkflowBoardCliAcceptancePlanReview";
import { WorkflowBoardCliNativePreparation } from "./WorkflowBoardCliNativePreparation";
import { WorkflowBoardCliPlanningDecisionReview } from "./WorkflowBoardCliPlanningDecisionReview";
import { WorkflowBoardCliProcedureProposals } from "./WorkflowBoardCliProcedureProposals";
import { WorkflowBoardCliCheckAlternatives } from "./WorkflowBoardCliCheckAlternatives";
import { WorkflowBoardCliStrategyReview } from "./WorkflowBoardCliStrategyReview";
import { WorkflowBoardCliComparisonReview } from "./WorkflowBoardCliComparisonReview";
/* oxlint-disable react/no-array-index-key -- Source identifiers may repeat and remain in their recorded order for inspection. */
import type {
  WorkflowBoardCliTestingMethodPreview,
  WorkflowBoardPreviewCliImportResult,
} from "@legioncode/contracts";
import { useGT } from "gt-react";
import { useState } from "react";

type PreparationReview = NonNullable<
  NonNullable<WorkflowBoardPreviewCliImportResult["specManifest"]>[number]["preparationReview"]
>;

const PREPARATION_STAGES = [
  "context",
  "requirements",
  "user-experience",
  "functional-design",
  "architecture",
  "nfr-design",
  "infrastructure-design",
  "delivery-handoff",
];

function PreparationArtifacts(props: {
  readonly title: string;
  readonly artifacts: PreparationReview["specArtifacts"];
}) {
  const gt = useGT();
  return (
    <section className="flex min-w-0 flex-col gap-2">
      <h4 className="font-medium">{props.title}</h4>
      {props.artifacts.length === 0 ? (
        <p className="text-muted-foreground">{gt("None")}</p>
      ) : (
        props.artifacts.map((artifact, index) => (
          <details key={`${artifact.path}:${index}`} className="min-w-0 rounded-md border p-2">
            <summary className="cursor-pointer font-mono wrap-anywhere">
              {artifact.stage} · {artifact.path}
            </summary>
            <p className="mt-1 font-mono text-muted-foreground wrap-anywhere">{artifact.digest}</p>
            <dl className="mt-2 grid min-w-0 grid-cols-[auto_minmax(0,1fr)] gap-x-2">
              {Object.entries(artifact.fields).map(([field, value]) => (
                <div key={field} className="contents">
                  <dt className="font-mono text-muted-foreground">{field}</dt>
                  <dd className="whitespace-pre-wrap wrap-anywhere">{value}</dd>
                </div>
              ))}
            </dl>
            {artifact.inputs.length > 0 ? (
              <div className="mt-2 space-y-1">
                <p className="font-medium">{gt("Inputs")}</p>
                <ul>
                  {artifact.inputs.map((input, inputIndex) => (
                    <li key={`${input.path}:${inputIndex}`} className="font-mono wrap-anywhere">
                      {input.path} · {input.digest}
                    </li>
                  ))}
                </ul>
              </div>
            ) : null}
          </details>
        ))
      )}
    </section>
  );
}

function TestingMethodPreview({
  preview,
}: {
  readonly preview: WorkflowBoardCliTestingMethodPreview;
}) {
  const gt = useGT();
  return (
    <details className="grid min-w-0 gap-2">
      <summary className="cursor-pointer">{gt("Declared testing methods")}</summary>
      <p className="text-muted-foreground">
        {gt(
          "These declarations describe intended testing. Ordered test results require separate evidence.",
        )}
      </p>
      <ul className="grid gap-2">
        {preview.methods.map((method, index) => (
          <li key={`${method.taskId}:${index}`} className="grid gap-1 rounded-md border p-2">
            <p className="font-mono wrap-anywhere">
              {method.taskId} · {method.method}
            </p>
            <dl className="grid min-w-0 grid-cols-[auto_minmax(0,1fr)] gap-x-2">
              <dt className="text-muted-foreground">{gt("Observable behavior")}</dt>
              <dd className="whitespace-pre-wrap wrap-anywhere">{method.behavior}</dd>
              <dt className="text-muted-foreground">{gt("Test interface")}</dt>
              <dd className="whitespace-pre-wrap wrap-anywhere">{method.testInterface}</dd>
            </dl>
            {method.limitations.length ? (
              <ul className="list-disc ps-4 text-muted-foreground">
                {method.limitations.map((limitation, index) => (
                  <li key={index} className="whitespace-pre-wrap wrap-anywhere">
                    {limitation}
                  </li>
                ))}
              </ul>
            ) : null}
          </li>
        ))}
      </ul>
      {preview.diagnostics.length ? (
        <section className="grid gap-1">
          <h4 className="font-medium">{gt("Testing method diagnostics")}</h4>
          <ul className="list-disc ps-4 text-muted-foreground">
            {preview.diagnostics.map((diagnostic, index) => (
              <li key={index} className="wrap-anywhere">
                {diagnostic}
              </li>
            ))}
          </ul>
        </section>
      ) : null}
    </details>
  );
}

export function WorkflowBoardCliPreparationReview(props: { readonly review: PreparationReview }) {
  const gt = useGT();
  const [showSource, setShowSource] = useState(false);
  const { review } = props;
  const assessed = new Set(review.assessment.stageDecisions.map((decision) => decision.stage));
  return (
    <details className="w-full min-w-0 space-y-3 text-xs">
      <summary className="cursor-pointer text-foreground">
        {gt("Preparation source review")}
      </summary>
      <p className="text-muted-foreground">
        {gt(
          "Source metadata is preserved for review. Native readiness and evidence still require validation.",
        )}
      </p>
      <dl className="grid min-w-0 grid-cols-[auto_minmax(0,1fr)] gap-x-2">
        <dt className="text-muted-foreground">{gt("Input fingerprint")}</dt>
        <dd className="font-mono wrap-anywhere">{review.assessment.inputFingerprint}</dd>
        {review.assessment.predecessorSpecId === undefined ? null : (
          <>
            <dt className="text-muted-foreground">{gt("Predecessor specification")}</dt>
            <dd className="font-mono wrap-anywhere">{review.assessment.predecessorSpecId}</dd>
          </>
        )}
      </dl>
      <ul className="flex flex-col gap-2">
        {review.assessment.stageDecisions.map((decision, index) => (
          <li key={`${decision.stage}:${index}`} className="min-w-0 border-t pt-2">
            <p className="font-medium">
              <span className="font-mono">{decision.stage}</span> ·{" "}
              {decision.decision === "required"
                ? gt("Required")
                : decision.decision === "not_applicable"
                  ? gt("Not applicable")
                  : decision.decision}
            </p>
            <p className="whitespace-pre-wrap wrap-anywhere">{decision.rationale}</p>
            {decision.evidenceRefs.length > 0 ? (
              <ul className="font-mono text-muted-foreground wrap-anywhere">
                {decision.evidenceRefs.map((reference, referenceIndex) => (
                  <li key={`${reference}:${referenceIndex}`}>{reference}</li>
                ))}
              </ul>
            ) : null}
          </li>
        ))}
        {PREPARATION_STAGES.filter((stage) => !assessed.has(stage)).map((stage) => (
          <li key={stage} className="text-muted-foreground">
            <span className="font-mono">{stage}</span> · {gt("Unassessed")}
          </li>
        ))}
      </ul>
      <section>
        <h4 className="font-medium">{gt("Unresolved decisions")}</h4>
        {review.assessment.unresolvedDecisions.length === 0 ? (
          <p className="text-muted-foreground">{gt("None")}</p>
        ) : (
          <ul className="font-mono wrap-anywhere">
            {review.assessment.unresolvedDecisions.map((id, index) => (
              <li key={`${id}:${index}`}>{id}</li>
            ))}
          </ul>
        )}
      </section>
      {review.strategyPreview ? (
        <WorkflowBoardCliStrategyReview preview={review.strategyPreview} />
      ) : null}
      {review.comparisonPreview ? (
        <WorkflowBoardCliComparisonReview preview={review.comparisonPreview} />
      ) : null}
      {review.testingMethodPreview ? (
        <TestingMethodPreview preview={review.testingMethodPreview} />
      ) : null}
      <PreparationArtifacts
        title={gt("Specification artifacts")}
        artifacts={review.specArtifacts}
      />
      <PreparationArtifacts title={gt("Plan artifacts")} artifacts={review.planArtifacts} />
      {review.planningDecisionPreview ? (
        <WorkflowBoardCliPlanningDecisionReview preview={review.planningDecisionPreview} />
      ) : null}
      {review.nativePreparationProposal ? (
        <WorkflowBoardCliNativePreparation proposal={review.nativePreparationProposal} />
      ) : null}
      {review.nativeCheckTranslations?.length ? (
        <section className="grid min-w-0 gap-2">
          <h4 className="font-medium">{gt("Proposed native checks")}</h4>
          <p className="text-muted-foreground">
            {gt("These check proposals are for review. Takeover remains blocked.")}
          </p>
          <ul className="grid gap-2">
            {review.nativeCheckTranslations.map((check) => (
              <li
                key={`${check.criterionId}:${check.methodId}`}
                className="grid gap-1 rounded-md border p-2"
              >
                <p className="font-mono wrap-anywhere">
                  {check.criterionId} · {check.methodId} · {check.kind}
                </p>
                <dl className="grid min-w-0 grid-cols-[auto_minmax(0,1fr)] gap-x-2 gap-y-1">
                  <dt>{gt("Source command")}</dt>
                  <dd className="font-mono wrap-anywhere">{check.sourceCommand}</dd>
                  <dt>{gt("Proposed arguments")}</dt>
                  <dd className="font-mono wrap-anywhere">
                    {JSON.stringify(check.plannedCheck.argv)}
                  </dd>
                  <dt>{gt("Expected observation")}</dt>
                  <dd className="wrap-anywhere">{check.expectedObservation}</dd>
                  {check.taskIds.length ? (
                    <>
                      <dt>{gt("Tasks")}</dt>
                      <dd className="font-mono wrap-anywhere">{check.taskIds.join(" · ")}</dd>
                    </>
                  ) : null}
                  {check.notApplicableWhen ? (
                    <>
                      <dt>{gt("Applicability condition")}</dt>
                      <dd className="wrap-anywhere">{check.notApplicableWhen}</dd>
                    </>
                  ) : null}
                </dl>
                {check.limitations.length ? (
                  <ul className="list-disc ps-4 text-muted-foreground">
                    {check.limitations.map((limitation) => (
                      <li key={limitation}>{limitation}</li>
                    ))}
                  </ul>
                ) : null}
              </li>
            ))}
          </ul>
        </section>
      ) : null}
      <WorkflowBoardCliCheckAlternatives
        checks={review.nativeCheckAlternatives ?? []}
        truncated={review.nativeCheckAlternativesTruncated ?? false}
      />
      <WorkflowBoardCliAcceptancePlanReview
        proposals={review.nativeAcceptancePlanProposals ?? []}
        truncated={review.nativeAcceptancePlanProposalsTruncated ?? false}
      />
      <WorkflowBoardCliProcedureProposals
        proposals={review.nativeManualExternalProcedureProposals ?? []}
      />
      {review.nativeCheckTranslationDiagnostics?.length ? (
        <section className="grid gap-1">
          <h4 className="font-medium">{gt("Native check mapping diagnostics")}</h4>
          <ul className="list-disc ps-4 text-muted-foreground">
            {review.nativeCheckTranslationDiagnostics.map((diagnostic) => (
              <li key={diagnostic}>{diagnostic}</li>
            ))}
          </ul>
        </section>
      ) : null}
      <details onToggle={(event) => setShowSource(event.currentTarget.open)}>
        <summary className="cursor-pointer">{gt("Source document")}</summary>
        {showSource ? (
          <pre className="mt-2 max-h-80 overflow-auto whitespace-pre-wrap rounded-md bg-muted p-2 wrap-anywhere">
            {JSON.stringify(review.sourceDocument, null, 2)}
          </pre>
        ) : null}
      </details>
    </details>
  );
}
