import { changeDecisionFollowupKind } from "./workflowBoardDecisionFollowup.logic";
import {
  WorkflowBoardDecisionInvestigationProbe,
  type DecisionInvestigationProbeCard,
} from "./WorkflowBoardDecisionInvestigationProbe";
import { useAtomValue } from "@effect/atom-react";
import { workflowBoardErrorMessage } from "@legioncode/client-runtime/workflow-board";
import {
  PositiveInt,
  WorkflowDecisionFollowupContent,
  type EnvironmentId,
  type WorkflowBoardExplorationDecision,
  type WorkflowDecisionFollowupRecord,
} from "@legioncode/contracts";
import * as Cause from "effect/Cause";
import * as Schema from "effect/Schema";
import { T, useGT, useMessages } from "gt-react";
import { useState } from "react";

import { useAtomCommand } from "../../state/use-atom-command";
import { workflowBoard } from "../../state/workflowBoard";
import { Button } from "../ui/button";
import { WorkflowBoardSelectField, WorkflowBoardTextField } from "./WorkflowBoardFormFields";

const isFollowup = Schema.is(WorkflowDecisionFollowupContent);
const KINDS = ["uncertain", "investigation", "deferred"] as const;

export function WorkflowBoardDecisionFollowupSummary(props: {
  readonly record: WorkflowDecisionFollowupRecord;
}) {
  const { content } = props.record;
  return (
    <dl className="grid gap-1 break-words text-xs">
      <dt>
        <T>Follow-up disposition</T>
      </dt>
      <dd>
        {content.kind === "uncertain" ? (
          <T>Uncertain</T>
        ) : content.kind === "investigation" ? (
          <T>Investigation</T>
        ) : (
          <T>Deferred</T>
        )}
      </dd>
      <dt>
        <T>Accountable owner</T>
      </dt>
      <dd>{content.owner}</dd>
      <dt>
        <T>Revisit condition</T>
      </dt>
      <dd>{content.revisitWhen}</dd>
      <dt>
        <T>Affected work</T>
      </dt>
      <dd>{content.affectedWork.join(" · ")}</dd>
      {content.investigation ? (
        <>
          <dt>
            <T>Investigation question</T>
          </dt>
          <dd>{content.investigation.question}</dd>
          <dt>
            <T>Investigation method</T>
          </dt>
          <dd>{content.investigation.method}</dd>
          <dt>
            <T>Expected observation</T>
          </dt>
          <dd>{content.investigation.expectedObservation}</dd>
          <dt>
            <T>Decision criterion</T>
          </dt>
          <dd>{content.investigation.decisionCriterion}</dd>
          {content.investigation.outcome ? (
            <>
              <dt>
                <T>Recorded investigation observation</T>
              </dt>
              <dd>{content.investigation.outcome.observation}</dd>
              <dt>
                <T>Observation limitations</T>
              </dt>
              <dd>{content.investigation.outcome.limitations}</dd>
              <dt>
                <T>Evidence references</T>
              </dt>
              <dd>{content.investigation.outcome.evidenceRefs.join(" · ")}</dd>
            </>
          ) : null}
        </>
      ) : null}
      <dt>
        <T>Recorded by</T>
      </dt>
      <dd>
        {props.record.recordedBy} · {props.record.recordedAt} · <T>Card revision</T>{" "}
        {props.record.cardRevision}
      </dd>
    </dl>
  );
}

export function WorkflowBoardDecisionFollowup(props: {
  readonly environmentId: EnvironmentId;
  readonly card: DecisionInvestigationProbeCard;
  readonly decision: Pick<
    WorkflowBoardExplorationDecision,
    "id" | "status" | "followup" | "prompt"
  >;
  readonly authoringAvailable: boolean;
  readonly investigationProbeAvailable?: boolean;
}) {
  const gt = useGT();
  const messages = useMessages();
  const canRecord = useAtomValue(
    workflowBoard.recordDecisionFollowup.permissionAtom(props.environmentId),
  );
  const command = useAtomCommand(workflowBoard.recordDecisionFollowup, {
    label: "record decision follow-up",
    reportFailure: false,
  });
  const [draft, setDraft] = useState<WorkflowDecisionFollowupContent>(
    props.decision.followup?.content ?? {
      kind: "uncertain",
      owner: "",
      revisitWhen: "",
      affectedWork: [],
    },
  );
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const normalized = {
    ...draft,
    affectedWork: draft.affectedWork.map((ref) => ref.trim()).filter(Boolean),
    ...(draft.investigation
      ? {
          investigation: {
            ...draft.investigation,
            ...(draft.investigation.outcome
              ? {
                  outcome: {
                    ...draft.investigation.outcome,
                    evidenceRefs: draft.investigation.outcome.evidenceRefs
                      .map((ref) => ref.trim())
                      .filter(Boolean),
                  },
                }
              : {}),
          },
        }
      : {}),
  };
  const editable =
    props.authoringAvailable &&
    canRecord &&
    props.decision.status === "unresolved" &&
    !["completed", "shipped"].includes(props.card.status);
  const save = async (followup: WorkflowDecisionFollowupContent | null) => {
    if (!editable || busy) return;
    setBusy(true);
    setError(null);
    const result = await command({
      environmentId: props.environmentId,
      input: {
        cardId: props.card.cardId,
        decisionId: props.decision.id,
        expectedRevision: PositiveInt.make(props.card.revision),
        followup,
      },
    });
    setBusy(false);
    if (result._tag === "Failure")
      setError(
        workflowBoardErrorMessage(Cause.squash(result.cause), messages) ??
          gt("Could not record decision follow-up."),
      );
  };
  return (
    <details className="grid gap-3 rounded border p-3 text-xs">
      <summary className="cursor-pointer font-medium">
        <T>Uncertainty and follow-up</T>
      </summary>
      <div className="grid gap-3 pt-3">
        {props.decision.status === "unresolved" ? (
          <p className="text-muted-foreground">
            <T>
              Follow-up keeps this decision unresolved. Accept a selection separately after
              reviewing the investigation outcome.
            </T>
          </p>
        ) : null}
        {props.decision.followup ? (
          <WorkflowBoardDecisionFollowupSummary record={props.decision.followup} />
        ) : null}
        {props.investigationProbeAvailable ? (
          <WorkflowBoardDecisionInvestigationProbe
            environmentId={props.environmentId}
            card={props.card}
            decision={props.decision}
          />
        ) : null}
        {props.authoringAvailable && props.decision.status === "unresolved" ? (
          <fieldset disabled={!editable || busy} className="grid gap-3">
            <WorkflowBoardSelectField
              label={gt("Follow-up disposition")}
              value={draft.kind}
              options={KINDS}
              labelFor={(kind) =>
                kind === "uncertain"
                  ? gt("Uncertain")
                  : kind === "investigation"
                    ? gt("Investigation")
                    : gt("Deferred")
              }
              onChange={(kind) =>
                setDraft(changeDecisionFollowupKind(draft, kind, props.decision.prompt))
              }
            />
            <WorkflowBoardTextField
              label={gt("Accountable owner")}
              value={draft.owner}
              onChange={(owner) => setDraft({ ...draft, owner })}
            />
            <WorkflowBoardTextField
              label={gt("Revisit condition")}
              value={draft.revisitWhen}
              onChange={(revisitWhen) => setDraft({ ...draft, revisitWhen })}
            />
            <WorkflowBoardTextField
              label={gt("Affected work (one reference per line)")}
              rows={2}
              value={draft.affectedWork.join("\n")}
              onChange={(text) => setDraft({ ...draft, affectedWork: text.split("\n") })}
            />
            {draft.investigation ? (
              <div className="grid gap-3 rounded border p-3">
                <WorkflowBoardTextField
                  label={gt("Investigation question")}
                  value={draft.investigation.question}
                  onChange={(question) =>
                    setDraft({ ...draft, investigation: { ...draft.investigation!, question } })
                  }
                />
                <WorkflowBoardTextField
                  label={gt("Investigation method")}
                  rows={2}
                  value={draft.investigation.method}
                  onChange={(method) =>
                    setDraft({ ...draft, investigation: { ...draft.investigation!, method } })
                  }
                />
                <WorkflowBoardTextField
                  label={gt("Expected observation")}
                  value={draft.investigation.expectedObservation}
                  onChange={(expectedObservation) =>
                    setDraft({
                      ...draft,
                      investigation: { ...draft.investigation!, expectedObservation },
                    })
                  }
                />
                <WorkflowBoardTextField
                  label={gt("Decision criterion")}
                  value={draft.investigation.decisionCriterion}
                  onChange={(decisionCriterion) =>
                    setDraft({
                      ...draft,
                      investigation: { ...draft.investigation!, decisionCriterion },
                    })
                  }
                />
                {draft.investigation.outcome ? (
                  <>
                    <WorkflowBoardTextField
                      label={gt("Recorded investigation observation")}
                      rows={2}
                      value={draft.investigation.outcome.observation}
                      onChange={(observation) =>
                        setDraft({
                          ...draft,
                          investigation: {
                            ...draft.investigation!,
                            outcome: { ...draft.investigation!.outcome!, observation },
                          },
                        })
                      }
                    />
                    <WorkflowBoardTextField
                      label={gt("Observation limitations")}
                      value={draft.investigation.outcome.limitations}
                      onChange={(limitations) =>
                        setDraft({
                          ...draft,
                          investigation: {
                            ...draft.investigation!,
                            outcome: { ...draft.investigation!.outcome!, limitations },
                          },
                        })
                      }
                    />
                    <WorkflowBoardTextField
                      label={gt("Evidence references (one per line)")}
                      rows={2}
                      value={draft.investigation.outcome.evidenceRefs.join("\n")}
                      onChange={(text) =>
                        setDraft({
                          ...draft,
                          investigation: {
                            ...draft.investigation!,
                            outcome: {
                              ...draft.investigation!.outcome!,
                              evidenceRefs: text.split("\n"),
                            },
                          },
                        })
                      }
                    />
                  </>
                ) : (
                  <Button
                    type="button"
                    variant="outline"
                    size="xs"
                    onClick={() =>
                      setDraft({
                        ...draft,
                        investigation: {
                          ...draft.investigation!,
                          outcome: { observation: "", limitations: "", evidenceRefs: [] },
                        },
                      })
                    }
                  >
                    <T>Record investigation outcome</T>
                  </Button>
                )}
              </div>
            ) : null}
            <div className="flex gap-2">
              <Button
                type="button"
                size="xs"
                disabled={!isFollowup(normalized)}
                onClick={() => void save(normalized)}
              >
                <T>Save unresolved follow-up</T>
              </Button>
              <Button
                type="button"
                size="xs"
                variant="outline"
                disabled={!props.decision.followup}
                onClick={() => void save(null)}
              >
                <T>Clear follow-up</T>
              </Button>
            </div>
          </fieldset>
        ) : null}
        {error ? <p role="alert">{error}</p> : null}
      </div>
    </details>
  );
}
