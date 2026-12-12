import { runWithCleanup } from "~/lib/runWithCleanup";
import {
  WorkflowCardId,
  type EnvironmentId,
  type ProjectId,
  type ServerProvider,
  type ServerSettings,
} from "@legioncode/contracts";
import * as Effect from "effect/Effect";
import { AtomRegistry } from "effect/reactivity";
import { T, useGT } from "gt-react";
import { useState } from "react";
import { useStableCallback } from "../../../hooks/useStableCallback";
import { appAtomRegistry } from "../../../rpc/atomRegistry";
import { workflowBoard } from "../../../state/workflowBoard";
import { Button } from "../../ui/button";
import {
  Dialog,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogPanel,
  DialogPopup,
  DialogTitle,
} from "../../ui/dialog";
import { Alert, AlertDescription } from "../../ui/alert";
import { WorkflowBoardCreateCardDialog } from "../WorkflowBoardCreateCardDialog";
import type { TileNewFeature } from "./tileDraft.logic";
import type { TileDraftBase, useTileDrafts } from "./tileDrafts";

interface TileFeatureReviewProps {
  readonly environmentId: EnvironmentId;
  readonly projectId: ProjectId;
  readonly providers: readonly ServerProvider[];
  readonly settings: ServerSettings;
  readonly maintenanceAvailable: boolean;
  readonly existingWorktreePaths: readonly string[];
  readonly drafts: ReturnType<typeof useTileDrafts>;
  readonly onClose: () => void;
  readonly onCreated: (id: WorkflowCardId) => void;
}

export function TileFeatureReview(props: TileFeatureReviewProps) {
  const feature = props.drafts.newFeatures[0];
  return feature ? <FeatureCreation key={feature.id} {...props} feature={feature} /> : null;
}

function FeatureCreation(props: TileFeatureReviewProps & { readonly feature: TileNewFeature }) {
  const gt = useGT();
  const [createdId, setCreatedId] = useState(props.feature.createdCardId ?? null);
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);
  const finish = useStableCallback((base: TileDraftBase, id: WorkflowCardId) => {
    const card = base.cards.find((item) => item.cardId === id);
    const feature = props.drafts.newFeatures.find((item) => item.id === props.feature.id);
    if (!card || !feature || props.drafts.completeFeature(feature, card, base) !== null) {
      setFailed(true);
      return;
    }
    props.onClose();
    props.onCreated(id);
  });
  async function complete(id: WorkflowCardId) {
    setBusy(true);
    setFailed(false);
    const refs = props.feature.operations.flatMap((operation) => [
      operation.target,
      ...(operation.source ? [operation.source] : []),
    ]);
    const ids = new Set([
      id,
      ...refs.flatMap((ref) =>
        ref.cardId && ref.cardId !== props.feature.id ? [WorkflowCardId.make(ref.cardId)] : [],
      ),
    ]);
    const needsProduct = refs.some((ref) =>
      ["capability", "journey", "requirement"].includes(ref.kind),
    );
    const needsDesign = refs.some((ref) => ref.kind === "artifact");
    const readCard = (cardId: WorkflowCardId) => {
      const atom = workflowBoard.cardDetail({
        environmentId: props.environmentId,
        input: { projectId: props.projectId, cardId },
      });
      appAtomRegistry.refresh(atom);
      return AtomRegistry.getResult(appAtomRegistry, atom, { suspendOnWaiting: true });
    };
    return runWithCleanup(
      async () => {
        try {
          const base = await Effect.runPromise(
            Effect.all({
              cards: Effect.forEach(ids, readCard, { concurrency: "unbounded" }),
              product: needsProduct
                ? AtomRegistry.getResult(
                    appAtomRegistry,
                    workflowBoard.productTarget({
                      environmentId: props.environmentId,
                      input: { projectId: props.projectId },
                    }),
                    { suspendOnWaiting: true },
                  )
                : Effect.undefined,
              design: needsDesign
                ? AtomRegistry.getResult(
                    appAtomRegistry,
                    workflowBoard.design({
                      environmentId: props.environmentId,
                      input: { projectId: props.projectId },
                    }),
                    { suspendOnWaiting: true },
                  )
                : Effect.undefined,
            }),
          );
          finish(base, id);
        } catch {
          setFailed(true);
        }
      },
      () => {
        setBusy(false);
      },
    );
  }
  if (createdId === null)
    return (
      <WorkflowBoardCreateCardDialog
        {...props}
        open
        initialDraft={props.feature}
        keepOpenAfterCreate
        onDiscardDraft={() => {
          props.drafts.discardFeature(props.feature.id);
          props.onClose();
        }}
        onOpenChange={(open) => {
          if (!open) props.onClose();
        }}
        onCreated={(id) => {
          props.drafts.markFeatureCreated(props.feature.id, id);
          setCreatedId(id);
          void complete(id);
        }}
      />
    );
  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open && !busy) props.onClose();
      }}
    >
      <DialogPopup>
        <DialogHeader>
          <DialogTitle>
            <T>Finish feature draft</T>
          </DialogTitle>
          <DialogDescription>
            <T>
              The feature has been created. Apply its remaining proposed requirements and tasks to
              the draft.
            </T>
          </DialogDescription>
        </DialogHeader>
        <DialogPanel>
          {failed ? (
            <Alert variant="error">
              <AlertDescription>
                <T>Could not apply the remaining feature draft. Review the feature and retry.</T>
              </AlertDescription>
            </Alert>
          ) : null}
          <p>{props.feature.title}</p>
        </DialogPanel>
        <DialogFooter>
          <Button
            variant="outline"
            disabled={busy}
            onClick={() => {
              props.drafts.discardFeature(props.feature.id);
              props.onClose();
            }}
          >
            <T>Discard remaining draft</T>
          </Button>
          <Button variant="outline" disabled={busy} onClick={props.onClose}>
            <T>Close</T>
          </Button>
          <Button disabled={busy} onClick={() => void complete(WorkflowCardId.make(createdId))}>
            {busy ? gt("Preparing draft…") : gt("Apply remaining draft")}
          </Button>
        </DialogFooter>
      </DialogPopup>
    </Dialog>
  );
}
