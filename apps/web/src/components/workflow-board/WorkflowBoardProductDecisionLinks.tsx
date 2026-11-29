import type {
  EnvironmentId,
  ProductRequirementDecisionLink,
  ProjectId,
} from "@legioncode/contracts";
import { T, useGT } from "gt-react";
import { useState } from "react";

import { Button } from "../ui/button";
import { Dialog, DialogPopup, DialogTitle } from "../ui/dialog";
import { WorkflowBoardDecisionsWorkspace } from "./WorkflowBoardDecisionsWorkspace";

export function WorkflowBoardProductDecisionLinks(props: {
  readonly environmentId: EnvironmentId;
  readonly projectId: ProjectId;
  readonly links: readonly ProductRequirementDecisionLink[];
  readonly canEdit: boolean;
  readonly onChange: (links: readonly ProductRequirementDecisionLink[]) => void;
}) {
  const gt = useGT();
  const [open, setOpen] = useState(false);
  const alreadyLinked = (cardId: string, decisionId: string) =>
    props.links.some((link) => link.cardId === cardId && link.decisionId === decisionId);
  const canAdd = props.canEdit && props.links.length < 8;
  if (!props.links.length && !canAdd) return null;

  return (
    <div className="grid gap-2 text-xs md:col-span-2">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h4 className="font-medium">
          <T>Linked decisions</T>
        </h4>
        <Button
          type="button"
          variant="outline"
          size="xs"
          disabled={!canAdd}
          onClick={() => setOpen(true)}
        >
          <T>Link a decision</T>
        </Button>
      </div>
      {props.links.length ? (
        <ul className="grid gap-1">
          {props.links.map((link) => (
            <li
              key={JSON.stringify([link.cardId, link.decisionId])}
              className="flex flex-wrap items-center justify-between gap-2 border-t pt-1.5"
            >
              <span className="break-all font-mono">
                {link.cardId} · {link.decisionId}
              </span>
              {props.canEdit ? (
                <Button
                  type="button"
                  variant="ghost"
                  size="xs"
                  onClick={() => props.onChange(props.links.filter((item) => item !== link))}
                >
                  <T>Remove decision link</T>
                </Button>
              ) : null}
            </li>
          ))}
        </ul>
      ) : null}
      {open && canAdd ? (
        <Dialog open onOpenChange={setOpen}>
          <DialogPopup className="flex max-h-[80dvh] flex-col overflow-hidden">
            <DialogTitle>
              <T>Link a decision</T>
            </DialogTitle>
            <WorkflowBoardDecisionsWorkspace
              environmentId={props.environmentId}
              projectId={props.projectId}
              actionLabel={gt("Link decision")}
              isActionDisabled={alreadyLinked}
              onOpenCard={(cardId, decisionId) => {
                if (!canAdd || alreadyLinked(cardId, decisionId)) return;
                props.onChange([...props.links, { cardId, decisionId }]);
                setOpen(false);
              }}
            />
          </DialogPopup>
        </Dialog>
      ) : null}
    </div>
  );
}
