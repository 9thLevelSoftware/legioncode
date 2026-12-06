import { WorkflowBoardDesignDependencies } from "./WorkflowBoardDesignDependencies";
import { useWorkflowBoardAuthoringDrafts } from "./WorkflowBoardAuthoringDrafts";
import { WorkflowBoardLocalDraftNotice } from "./WorkflowBoardLocalDraftNotice";
import { useAtomValue } from "@effect/atom-react";
import type {
  EnvironmentId,
  ProductDesignCommandInput,
  ProductDesignContent,
  ProductDesignReviewInput,
  ProductDesignRevision,
  ProductDesignSnapshot,
  ProductTargetContent,
} from "@legioncode/contracts";
import DOMPurify from "dompurify";
import * as Cause from "effect/Cause";
import { T, useGT } from "gt-react";
import { useState } from "react";

import { randomUUID } from "../../lib/utils";
import { useAtomCommand } from "../../state/use-atom-command";
import { workflowBoard } from "../../state/workflowBoard";
import { Alert, AlertDescription } from "../ui/alert";
import { Badge } from "../ui/badge";
import { Button } from "../ui/button";
import { Checkbox } from "../ui/checkbox";
import {
  artifactKindLabel,
  designAreaLabel,
  dispositionLabel,
  EMPTY_DESIGN,
  WorkflowBoardDesignEditor,
} from "./WorkflowBoardDesignEditor";
import { WorkflowBoardDesignSourceList } from "./WorkflowBoardDesignSourceInputs";
import { WorkflowBoardTextField as DesignTextField } from "./WorkflowBoardFormFields";

import { WorkflowBoardDesignDownstreamImpact } from "./WorkflowBoardDesignDownstreamImpact";

type DesignCommand = ProductDesignCommandInput["action"];
type DesignVersion = Pick<ProductDesignSnapshot, "revision" | "currentBaselineId">;

function Provenance(props: { readonly refs: ReadonlyArray<string> }) {
  if (props.refs.length === 0) return null;
  return (
    <ul className="space-y-1 text-xs break-words text-muted-foreground">
      {[...new Set(props.refs)].map((source) => (
        <li key={source}>{source}</li>
      ))}
    </ul>
  );
}

function ArtifactBody(props: { readonly artifact: ProductDesignContent["artifacts"][number] }) {
  const gt = useGT();
  const { artifact } = props;
  const [previewOpen, setPreviewOpen] = useState(false);
  if (artifact.kind !== "prototype") {
    return artifact.kind === "schema" ? (
      <pre className="max-h-96 overflow-auto rounded bg-muted/20 p-3 text-xs">
        {artifact.content}
      </pre>
    ) : (
      <p className="whitespace-pre-wrap break-words text-sm">{artifact.content}</p>
    );
  }
  return (
    <details onToggle={(event) => setPreviewOpen(event.currentTarget.open)}>
      <summary className="cursor-pointer text-xs font-medium">
        <T>Static prototype preview</T>
      </summary>
      {previewOpen ? (
        <iframe
          title={gt("Design prototype for {title}", { title: artifact.title })}
          sandbox=""
          referrerPolicy="no-referrer"
          srcDoc={`<!doctype html><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data:; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'">${DOMPurify.sanitize(
            artifact.content,
            {
              USE_PROFILES: { html: true },
              FORBID_TAGS: ["base", "form", "iframe", "link", "meta"],
              FORBID_ATTR: ["href", "action", "formaction", "ping"],
            },
          )}`}
          className="mt-2 h-80 w-full rounded-md border bg-white"
        />
      ) : null}
    </details>
  );
}

function DesignDocument(props: {
  readonly revision: ProductDesignRevision;
  readonly requirements: ProductTargetContent["requirements"];
}) {
  const gt = useGT();
  const { revision, requirements } = props;
  const artifactById = new Map(
    revision.content.artifacts.map((artifact) => [artifact.id, artifact.title]),
  );
  const requirementById = new Map(
    (revision.baselineCurrent ? requirements : []).map((requirement) => [
      requirement.id,
      requirement.statement,
    ]),
  );
  return (
    <div className="grid min-w-0 gap-4">
      <div className="flex flex-wrap items-center gap-2">
        <h3 className="break-words text-sm font-semibold">{revision.content.title}</h3>
        {!revision.baselineCurrent ? (
          <Badge variant="warning">
            <T>Earlier product baseline</T>
          </Badge>
        ) : null}
      </div>
      {revision.content.areas.length > 0 ? (
        <section className="grid gap-2">
          <h4 className="text-sm font-medium">
            <T>Design coverage</T>
          </h4>
          <ul className="space-y-2">
            {revision.content.areas.map((area) => (
              <li key={area.area} className="grid gap-1.5 rounded-md border p-3">
                <div className="flex flex-wrap items-center gap-2">
                  <span className="text-xs font-medium">{designAreaLabel(area.area, gt)}</span>
                  <Badge variant="outline">{dispositionLabel(area.disposition, gt)}</Badge>
                </div>
                {area.rationale ? (
                  <p className="whitespace-pre-wrap break-words text-xs">{area.rationale}</p>
                ) : null}
                {area.condition ? <p className="break-words text-xs">{area.condition}</p> : null}
                <Provenance refs={area.sourceRefs} />
                {area.artifactIds.length > 0 ? (
                  <p className="break-words text-xs text-muted-foreground">
                    {area.artifactIds.map((id) => artifactById.get(id) ?? id).join(" · ")}
                  </p>
                ) : null}
              </li>
            ))}
          </ul>
        </section>
      ) : null}
      {revision.content.artifacts.length > 0 ? (
        <section className="grid gap-2">
          <h4 className="text-sm font-medium">
            <T>Design artifacts</T>
          </h4>
          {revision.content.artifacts.map((artifact) => (
            <details key={artifact.id} className="rounded-md border p-3">
              <summary className="cursor-pointer break-words text-sm font-medium">
                {artifact.title} · {artifactKindLabel(artifact.kind, gt)}
              </summary>
              <div className="mt-3 grid gap-3">
                <ArtifactBody artifact={artifact} />
                <WorkflowBoardDesignDependencies
                  artifact={artifact}
                  artifacts={revision.content.artifacts}
                />
                <Provenance refs={artifact.sourceRefs} />
                {artifact.sourceInputs?.length ? (
                  <div className="grid gap-1">
                    <h5 className="text-xs font-medium">
                      <T>Workspace review sources</T>
                    </h5>
                    <WorkflowBoardDesignSourceList sources={artifact.sourceInputs} />
                  </div>
                ) : null}
                {artifact.requirementIds.length > 0 ? (
                  <div>
                    <h5 className="text-xs font-medium">
                      <T>Linked requirements</T>
                    </h5>
                    <Provenance
                      refs={artifact.requirementIds.map((id) => requirementById.get(id) ?? id)}
                    />
                  </div>
                ) : null}
              </div>
            </details>
          ))}
        </section>
      ) : null}
      <details className="text-xs text-muted-foreground">
        <summary className="cursor-pointer">
          <T>Revision details</T>
        </summary>
        <dl className="mt-2 grid grid-cols-[auto_minmax(0,1fr)] gap-x-2 gap-y-1 break-all">
          <dt>
            <T>Design revision</T>
          </dt>
          <dd>
            {revision.designId} · {revision.digest}
          </dd>
          <dt>
            <T>Product baseline</T>
          </dt>
          <dd>
            {revision.baselineId} · {revision.baselineDigest}
          </dd>
          <dt>
            <T>Created by</T>
          </dt>
          <dd>
            {revision.createdBy} · {revision.createdAt}
          </dd>
          {revision.acceptedBy !== null ? (
            <>
              <dt>
                <T>Accepted by</T>
              </dt>
              <dd>
                {revision.acceptedBy} · {revision.acceptedAt}
              </dd>
            </>
          ) : null}
        </dl>
      </details>
    </div>
  );
}

function ReviewSummary(props: { readonly review: NonNullable<ProductDesignRevision["review"]> }) {
  const { review } = props;
  return (
    <section className="space-y-2 rounded-md border p-3">
      <h4 className="text-sm font-semibold">
        <T>Semantic review</T>
      </h4>
      <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-3 gap-y-2 text-xs">
        <dt className="font-medium">
          <T>Reviewer</T>
        </dt>
        <dd className="break-words">
          {review.reviewedBy} · {review.reviewedAt}
        </dd>
        <dt className="font-medium">
          <T>Review scope</T>
        </dt>
        <dd className="whitespace-pre-wrap break-words">{review.scope}</dd>
        <dt className="font-medium">
          <T>Review procedure</T>
        </dt>
        <dd className="whitespace-pre-wrap break-words">{review.procedure}</dd>
        <dt className="font-medium">
          <T>Review limitations</T>
        </dt>
        <dd className="whitespace-pre-wrap break-words">{review.limitations}</dd>
        {review.downstreamImpactDigest !== undefined ? (
          <>
            <dt className="font-medium">
              <T>Reviewed impact digest</T>
            </dt>
            <dd className="break-all">{review.downstreamImpactDigest}</dd>
          </>
        ) : null}
      </dl>
      {review.findings.length > 0 ? (
        <ul className="space-y-1">
          {review.findings.map((finding) => (
            <li key={finding.id} className="flex flex-wrap items-center gap-2 break-words text-xs">
              {finding.blocking ? (
                <Badge variant="warning">
                  <T>Blocking finding</T>
                </Badge>
              ) : null}
              {finding.summary}
            </li>
          ))}
        </ul>
      ) : null}
    </section>
  );
}

function ReviewEditor(props: {
  readonly busy: boolean;
  readonly onCancel: () => void;
  readonly saveDisabled?: boolean;
  readonly onSave: (review: ProductDesignReviewInput) => void;
}) {
  const gt = useGT();
  const [review, setReview] = useState<ProductDesignReviewInput>({
    scope: "",
    procedure: "",
    limitations: "",
    findings: [],
  });
  const valid =
    Boolean(review.scope.trim() && review.procedure.trim() && review.limitations.trim()) &&
    review.findings.every((finding) => finding.summary.trim() !== "");
  return (
    <form
      className="grid gap-3 rounded-md border p-3"
      onSubmit={(event) => {
        event.preventDefault();
        if (valid && !props.busy && !props.saveDisabled) props.onSave(review);
      }}
    >
      <DesignTextField
        label={gt("Review scope")}
        value={review.scope}
        rows={2}
        onChange={(scope) => setReview({ ...review, scope })}
      />
      <DesignTextField
        label={gt("Review procedure")}
        value={review.procedure}
        rows={2}
        onChange={(procedure) => setReview({ ...review, procedure })}
      />
      <DesignTextField
        label={gt("Review limitations")}
        value={review.limitations}
        rows={2}
        onChange={(limitations) => setReview({ ...review, limitations })}
      />
      {review.findings.map((finding) => (
        <div key={finding.id} className="grid gap-2 rounded-md border p-3">
          <DesignTextField
            label={gt("Finding summary")}
            value={finding.summary}
            onChange={(summary) =>
              setReview({
                ...review,
                findings: review.findings.map((row) =>
                  row.id === finding.id ? { ...row, summary } : row,
                ),
              })
            }
          />
          <label className="flex items-center gap-2 text-xs">
            <Checkbox
              checked={finding.blocking}
              onCheckedChange={(blocking) =>
                setReview({
                  ...review,
                  findings: review.findings.map((row) =>
                    row.id === finding.id ? { ...row, blocking } : row,
                  ),
                })
              }
            />
            <T>Blocking finding</T>
          </label>
          <div>
            <Button
              type="button"
              size="sm"
              variant="outline"
              onClick={() =>
                setReview({
                  ...review,
                  findings: review.findings.filter((row) => row.id !== finding.id),
                })
              }
            >
              <T>Remove finding</T>
            </Button>
          </div>
        </div>
      ))}
      <div className="flex flex-wrap justify-between gap-2">
        <Button
          type="button"
          size="sm"
          variant="outline"
          disabled={props.busy}
          onClick={() =>
            setReview({
              ...review,
              findings: [...review.findings, { id: randomUUID(), summary: "", blocking: true }],
            })
          }
        >
          <T>Add finding</T>
        </Button>
        <div className="flex flex-wrap gap-2">
          <Button
            type="button"
            size="sm"
            variant="outline"
            disabled={props.busy}
            onClick={props.onCancel}
          >
            <T>Cancel</T>
          </Button>
          <Button type="submit" size="sm" disabled={props.busy || props.saveDisabled || !valid}>
            <T>Save review</T>
          </Button>
        </div>
      </div>
    </form>
  );
}

export function WorkflowBoardDesignWorkspace(props: {
  readonly environmentId: EnvironmentId;
  readonly snapshot: ProductDesignSnapshot;
  readonly requirements: ProductTargetContent["requirements"];
  readonly sourceInspectionAvailable?: boolean;
  readonly artifactDependenciesAvailable?: boolean;
  readonly onRefresh: () => void;
}) {
  const gt = useGT();
  const { snapshot } = props;
  const { draft, accepted } = snapshot;
  const canMutate = useAtomValue(
    workflowBoard.applyDesignCommand.permissionAtom(props.environmentId),
  );
  const applyCommand = useAtomCommand(workflowBoard.applyDesignCommand, {
    label: "workflow board design command",
    reportFailure: false,
  });
  const { design: editing, setDesign: setEditing } = useWorkflowBoardAuthoringDrafts(
    props.environmentId,
    snapshot.projectId,
  );
  const [reviewing, setReviewing] = useState<{
    readonly version: DesignVersion;
    readonly scopeKey: string;
    readonly designId: string;
    readonly digest: string;
  } | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [comparisonOpen, setComparisonOpen] = useState(false);
  const displayed = draft ?? accepted;
  const canEdit = canMutate && snapshot.currentBaselineId !== null && !busy;
  const impact = snapshot.downstreamImpact;
  const scopeKey = JSON.stringify([props.environmentId, snapshot.projectId]);
  const impactKey = JSON.stringify([
    scopeKey,
    snapshot.revision,
    snapshot.currentBaselineId,
    draft?.designId,
    draft?.digest,
    impact?.digest,
    impact?.complete,
  ]);
  const [inspection, setInspection] = useState({ key: impactKey, inspected: false });
  if (inspection.key !== impactKey) setInspection({ key: impactKey, inspected: false });
  const impactComplete = impact === undefined || (impact.complete && impact.digest !== null);
  const impactInspected =
    impact === undefined ||
    (impactComplete && inspection.key === impactKey && inspection.inspected);
  const reviewCurrent =
    impact === undefined ||
    (impactComplete && draft?.review?.downstreamImpactDigest === impact.digest);
  const reviewingCurrent =
    reviewing !== null &&
    reviewing.scopeKey === scopeKey &&
    reviewing.version.revision === snapshot.revision &&
    reviewing.version.currentBaselineId === snapshot.currentBaselineId &&
    reviewing.designId === draft?.designId &&
    reviewing.digest === draft.digest;

  const apply = async (action: DesignCommand, version: DesignVersion = snapshot) => {
    if (!canMutate || busy) return;
    if (action.type === "recordReview" && (!reviewingCurrent || !impactInspected)) return;
    if (action.type === "acceptDesign" && !reviewCurrent) return;
    const submittedEditing = editing;
    setBusy(true);
    setError(null);
    const result = await applyCommand({
      environmentId: props.environmentId,
      input: {
        commandId: randomUUID(),
        projectId: snapshot.projectId,
        expectedRevision: version.revision,
        expectedBaselineId: version.currentBaselineId,
        action,
      },
    });
    setBusy(false);
    if (result._tag === "Failure") {
      const cause = Cause.squash(result.cause);
      setError(cause instanceof Error ? cause.message : gt("Could not update design."));
      if (action.type === "recordReview" || action.type === "acceptDesign") props.onRefresh();
      return;
    }
    if (action.type === "saveDraft")
      setEditing((current) => (current === submittedEditing ? null : current));
    setReviewing(null);
    props.onRefresh();
  };

  return (
    <section className="mx-auto grid min-h-0 w-full max-w-5xl min-w-0 flex-1 content-start gap-4 overflow-y-auto p-4">
      <header className="flex flex-wrap items-center justify-between gap-2">
        <h2 className="text-base font-semibold">
          <T>Design</T>
        </h2>
        <Button type="button" size="sm" variant="outline" onClick={props.onRefresh}>
          <T>Refresh</T>
        </Button>
      </header>
      {error !== null ? (
        <Alert variant="error">
          <AlertDescription>{error}</AlertDescription>
        </Alert>
      ) : null}
      {snapshot.currentBaselineId === null ? (
        <p className="text-sm text-muted-foreground">
          <T>Accept a product baseline before authoring its design.</T>
        </p>
      ) : null}
      {editing !== null ? (
        <>
          <WorkflowBoardLocalDraftNotice
            stale={
              editing.version.revision !== snapshot.revision ||
              editing.version.currentBaselineId !== snapshot.currentBaselineId
            }
            current={{
              revision: snapshot.revision,
              currentBaselineId: snapshot.currentBaselineId,
              draft: displayed?.content ?? EMPTY_DESIGN,
            }}
            busy={busy}
            onDiscard={() => {
              setEditing(null);
              setError(null);
            }}
          />
          <WorkflowBoardDesignEditor
            content={editing.content}
            onChange={(update) =>
              setEditing((current) =>
                current
                  ? {
                      ...current,
                      content: typeof update === "function" ? update(current.content) : update,
                    }
                  : current,
              )
            }
            artifactDependenciesAvailable={props.artifactDependenciesAvailable}
            sourceInspection={
              props.sourceInspectionAvailable
                ? { environmentId: props.environmentId, projectId: snapshot.projectId }
                : undefined
            }
            requirements={props.requirements}
            busy={busy || !canMutate}
            onCancel={() => setEditing(null)}
            onSave={(content) => void apply({ type: "saveDraft", content }, editing.version)}
          />
        </>
      ) : (
        <>
          {displayed !== null ? (
            <>
              <div className="flex flex-wrap items-center gap-2">
                <Badge variant="outline">
                  {displayed.status === "accepted"
                    ? gt("Accepted design")
                    : displayed.status === "inReview"
                      ? gt("In review")
                      : gt("Draft")}
                </Badge>
              </div>
              {draft !== null && accepted !== null ? (
                <details
                  className="rounded-md border p-3"
                  onToggle={(event) => setComparisonOpen(event.currentTarget.open)}
                >
                  <summary className="cursor-pointer text-sm font-medium">
                    <T>Compare accepted and proposed designs</T>
                  </summary>
                  {comparisonOpen ? (
                    <div className="mt-3 grid gap-4 lg:grid-cols-2">
                      <div className="grid gap-2 rounded-md border p-3">
                        <h4 className="text-xs font-medium">
                          <T>Accepted design</T>
                        </h4>
                        <DesignDocument revision={accepted} requirements={props.requirements} />
                      </div>
                      <div className="grid gap-2 rounded-md border p-3">
                        <h4 className="text-xs font-medium">
                          <T>Proposed design</T>
                        </h4>
                        <DesignDocument revision={draft} requirements={props.requirements} />
                      </div>
                    </div>
                  ) : null}
                </details>
              ) : null}
              <DesignDocument revision={displayed} requirements={props.requirements} />
              {displayed.structuralIssues.length > 0 ? (
                <Alert variant="warning">
                  <AlertDescription>
                    <h4 className="font-medium">
                      <T>Design structure issues</T>
                    </h4>
                    <ul className="list-disc ps-4">
                      {displayed.structuralIssues.map((issue) => (
                        <li key={issue}>{issue}</li>
                      ))}
                    </ul>
                  </AlertDescription>
                </Alert>
              ) : null}
              {displayed.review !== null ? <ReviewSummary review={displayed.review} /> : null}
            </>
          ) : null}
          {draft?.status === "inReview" && impact !== undefined ? (
            <WorkflowBoardDesignDownstreamImpact
              impact={impact}
              inspected={impactInspected}
              disabled={!canEdit}
              onInspect={() => setInspection({ key: impactKey, inspected: true })}
              onRefresh={props.onRefresh}
            />
          ) : null}
          {draft?.status === "inReview" && draft.review !== null && !reviewCurrent ? (
            <p role="alert" className="text-xs">
              <T>This review does not cover the current affected work. Record a new review.</T>
            </p>
          ) : null}
          <div className="flex flex-wrap items-center gap-2">
            <Button
              type="button"
              size="sm"
              variant="outline"
              disabled={!canEdit || reviewing !== null}
              onClick={() =>
                setEditing({
                  version: {
                    revision: snapshot.revision,
                    currentBaselineId: snapshot.currentBaselineId,
                  },
                  content: displayed?.content ?? EMPTY_DESIGN,
                })
              }
            >
              {displayed === null ? <T>Create design draft</T> : <T>Revise design</T>}
            </Button>
            {draft?.status === "draft" ? (
              <Button
                type="button"
                size="sm"
                disabled={!canEdit || !draft.baselineCurrent || draft.structuralIssues.length > 0}
                onClick={() => void apply({ type: "submitDraft", designId: draft.designId })}
              >
                <T>Submit design for review</T>
              </Button>
            ) : null}
            {draft?.status === "inReview" ? (
              <>
                {(draft.review === null || !reviewCurrent) && reviewing === null ? (
                  <Button
                    type="button"
                    size="sm"
                    variant="outline"
                    disabled={!canEdit || !draft.baselineCurrent || !impactInspected}
                    onClick={() =>
                      setReviewing({
                        version: snapshot,
                        scopeKey,
                        designId: draft.designId,
                        digest: draft.digest,
                      })
                    }
                  >
                    {draft.review === null ? <T>Record review</T> : <T>Re-record review</T>}
                  </Button>
                ) : null}
                <Button
                  type="button"
                  size="sm"
                  disabled={
                    !canEdit ||
                    !draft.baselineCurrent ||
                    draft.structuralIssues.length > 0 ||
                    draft.review === null ||
                    !reviewCurrent ||
                    draft.review.findings.some((finding) => finding.blocking)
                  }
                  onClick={() =>
                    void apply({
                      type: "acceptDesign",
                      designId: draft.designId,
                      digest: draft.digest,
                    })
                  }
                >
                  <T>Accept design</T>
                </Button>
              </>
            ) : null}
          </div>
          {reviewing !== null ? (
            <ReviewEditor
              busy={busy || !canMutate}
              saveDisabled={!reviewingCurrent || !impactInspected}
              onCancel={() => setReviewing(null)}
              onSave={(review) =>
                void apply(
                  {
                    type: "recordReview",
                    ...(impact?.digest && impactInspected
                      ? { expectedDownstreamImpactDigest: impact.digest }
                      : {}),
                    designId: reviewing.designId,
                    digest: reviewing.digest,
                    review,
                  },
                  reviewing.version,
                )
              }
            />
          ) : null}
        </>
      )}
    </section>
  );
}
