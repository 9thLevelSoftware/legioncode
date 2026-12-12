import { runWithCleanup } from "~/lib/runWithCleanup";
import { useAtomValue } from "@effect/atom-react";
import { workflowBoardErrorMessage } from "@legioncode/client-runtime/workflow-board";
import type { EnvironmentId, WorkflowCardDetail } from "@legioncode/contracts";
import * as Cause from "effect/Cause";
import { T, useGT, useMessages, Var } from "gt-react";
import { useRef, useState } from "react";

import { useEnvironmentQuery } from "../../state/query";
import { useAtomCommand } from "../../state/use-atom-command";
import { workflowBoard } from "../../state/workflowBoard";
import { Button } from "../ui/button";
import { WorkflowBoardCliComparisonChoice } from "./WorkflowBoardCliComparisonChoice";

export function WorkflowBoardCliDecisionAdoption(props: {
  readonly card: WorkflowCardDetail;
  readonly environmentId: EnvironmentId;
  readonly onActionError: (message: string | null) => void;
}) {
  const gt = useGT();
  const messages = useMessages();
  const { card, environmentId } = props;
  const [opened, setOpened] = useState(false);
  const [pending, setPending] = useState(false);
  const inFlight = useRef(false);
  const [recordedDigest, setRecordedDigest] = useState<string | null>(null);
  const canRead = useAtomValue(workflowBoard.cliDecisionAdoptionReadPermissionAtom(environmentId));
  const canOperate = useAtomValue(
    workflowBoard.adoptCliDecisionGraph.permissionAtom(environmentId),
  );
  const maySelectComparison = useAtomValue(
    workflowBoard.selectCliComparisonOption.permissionAtom(environmentId),
  );
  const previewQuery = useEnvironmentQuery(
    opened && canRead
      ? workflowBoard.cliDecisionAdoption({
          environmentId,
          input: { projectId: card.projectId, cardId: card.cardId },
        })
      : null,
  );
  const adopt = useAtomCommand(workflowBoard.adoptCliDecisionGraph, {
    label: "workflow board adopt CLI decision graph",
    reportFailure: false,
  });
  const selectComparisonOption = useAtomCommand(workflowBoard.selectCliComparisonOption, {
    label: "workflow board select CLI comparison option",
    reportFailure: false,
  });
  const preview = previewQuery.data;
  const current =
    preview?.cardRevision === card.revision &&
    preview.cardId === card.cardId &&
    preview.projectId === card.projectId &&
    preview.sourceDigest === card.cliAdoptionReview?.sourceDigest;
  const adopted =
    preview?.graphDigest != null &&
    (preview.graphDigest === recordedDigest || preview.graphDigest === preview.mappedGraphDigest);
  const canAdopt =
    current &&
    canOperate &&
    !adopted &&
    preview?.verdict === "adoptable" &&
    preview.proposal !== null &&
    card.stage === "spec";
  const mappingDigest = preview?.comparisonMappingDigest;
  const canChooseComparison =
    current &&
    adopted &&
    maySelectComparison &&
    preview?.verdict === "adoptable" &&
    mappingDigest != null &&
    card.stage === "spec";

  const handleChoice = async (comparisonId: string, optionId: string, rationale: string) => {
    if (!canChooseComparison || !preview || !mappingDigest || inFlight.current) return;
    inFlight.current = true;
    setPending(true);
    props.onActionError(null);
    return runWithCleanup(
      async () => {
        const result = await selectComparisonOption({
          environmentId,
          input: {
            projectId: card.projectId,
            cardId: card.cardId,
            comparisonId,
            optionId,
            rationale,
            expectedRevision: preview.cardRevision,
            expectedMappingDigest: mappingDigest,
          },
        });
        if (result._tag === "Failure") {
          props.onActionError(
            workflowBoardErrorMessage(Cause.squash(result.cause), messages) ??
              gt("Could not record the native design choice."),
          );
        } else {
          previewQuery.refresh();
        }
      },
      () => {
        inFlight.current = false;
        setPending(false);
      },
    );
  };

  const handleAdopt = async () => {
    if (!preview || !canAdopt || inFlight.current) return;
    inFlight.current = true;
    setPending(true);
    props.onActionError(null);
    return runWithCleanup(
      async () => {
        const result = await adopt({
          environmentId,
          input: {
            projectId: card.projectId,
            cardId: card.cardId,
            expectedRevision: preview.cardRevision,
            expectedSpecManifestDigest: preview.specManifestDigest,
            expectedAdoptionDigest: preview.adoptionDigest,
          },
        });
        if (result._tag === "Failure") {
          props.onActionError(
            workflowBoardErrorMessage(Cause.squash(result.cause), messages) ??
              gt("Could not adopt the CLI decision prerequisites."),
          );
        } else {
          setRecordedDigest(result.value.graphDigest);
        }
      },
      () => {
        inFlight.current = false;
        setPending(false);
      },
    );
  };
  if (!canRead) return null;
  return (
    <section
      className="grid gap-2 rounded-lg border p-3"
      aria-label={gt("Imported decision prerequisites")}
    >
      <h3 className="text-sm font-medium">
        <T>Imported decision prerequisites</T>
      </h3>
      <div>
        <Button type="button" variant="outline" size="sm" onClick={() => setOpened(!opened)}>
          {opened ? <T>Hide imported decisions</T> : <T>Review imported decisions</T>}
        </Button>
      </div>
      {opened ? (
        <>
          {previewQuery.error ? (
            <p role="alert" className="text-sm">
              {previewQuery.error}
            </p>
          ) : null}
          {previewQuery.isPending ? (
            <p role="status" className="text-sm">
              <T>Loading imported decisions…</T>
            </p>
          ) : null}
          {preview?.proposal ? (
            <>
              <p className="text-xs text-muted-foreground">
                {preview.requiresNativeResolution ? (
                  <T>
                    Imported answers stay in history. Resolve required decisions in LegionCode
                    before approving the Spec.
                  </T>
                ) : (
                  <T>Imported answers stay in history.</T>
                )}
              </p>
              <ul className="grid gap-2 text-sm">
                {preview.proposal.graph.nodes.map((node) => {
                  const source = preview.proposal?.decisions.find(
                    (decision) => decision.id === node.decisionId,
                  );
                  return (
                    <li key={node.decisionId} className="grid gap-1 border-t pt-2">
                      <p className="font-medium">
                        {source?.planning?.question ?? source?.statement ?? node.decisionId}
                      </p>
                      {node.prerequisiteIds.length > 0 ? (
                        <p className="text-xs text-muted-foreground">
                          <T>
                            Requires <Var>{node.prerequisiteIds.join(", ")}</Var>
                          </T>
                        </p>
                      ) : null}
                      {source?.planning?.resolution ? (
                        <p className="text-xs text-muted-foreground">
                          <T>
                            Historical answer <Var>{source.planning.resolution.response}</Var>
                          </T>
                        </p>
                      ) : null}
                    </li>
                  );
                })}
              </ul>
            </>
          ) : null}
          {preview?.blockers.map((blocker) => (
            <p key={`${blocker.field}:${blocker.code}`} className="text-xs text-muted-foreground">
              {blocker.message}
            </p>
          ))}
          {preview?.comparisons?.map((comparison) => (
            <WorkflowBoardCliComparisonChoice
              key={`${comparison.id}:${preview.cardRevision}`}
              comparison={comparison}
              selection={preview.comparisonSelections?.find(
                (choice) => choice.comparisonId === comparison.id,
              )}
              canChoose={canChooseComparison}
              pending={pending}
              onChoose={(optionId, rationale) =>
                void handleChoice(comparison.id, optionId, rationale)
              }
            />
          ))}
          {adopted ? (
            <p className="text-sm">
              <T>Decision prerequisites adopted.</T>
            </p>
          ) : null}
          {canAdopt ? (
            <div>
              <Button
                type="button"
                variant="outline"
                size="sm"
                disabled={pending}
                onClick={() => void handleAdopt()}
              >
                <T>Adopt decision prerequisites</T>
              </Button>
            </div>
          ) : null}
        </>
      ) : null}
    </section>
  );
}
