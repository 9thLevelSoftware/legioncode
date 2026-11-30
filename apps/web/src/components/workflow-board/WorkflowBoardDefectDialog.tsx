import { T, useGT } from "gt-react";
import { useState } from "react";

import { Button } from "../ui/button";
import { Dialog, DialogPopup, DialogTitle } from "../ui/dialog";
import { WorkflowBoardTextField } from "./WorkflowBoardFormFields";

export function WorkflowBoardDefectDialog(props: {
  readonly stepKind: "task" | "check";
  readonly targetId: string;
  readonly pending: boolean;
  readonly onClose: () => void;
  readonly onSubmit: (reason: string) => Promise<string | null>;
}) {
  const gt = useGT();
  const [reason, setReason] = useState("");
  const [error, setError] = useState<string | null>(null);
  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open && !props.pending) props.onClose();
      }}
    >
      <DialogPopup>
        <form
          className="grid gap-3"
          onSubmit={async (event) => {
            event.preventDefault();
            if (!reason.trim() || props.pending) return;
            setError(null);
            const failure = await props.onSubmit(reason.trim());
            if (failure === null) props.onClose();
            else setError(failure);
          }}
        >
          <DialogTitle>
            <T>Record defect</T>
          </DialogTitle>
          <p className="break-words font-mono text-xs">{props.targetId}</p>
          <WorkflowBoardTextField
            label={gt("Reason")}
            value={reason}
            onChange={setReason}
            rows={3}
          />
          {error ? (
            <p role="alert" className="text-xs text-destructive-foreground">
              {error}
            </p>
          ) : null}
          <div className="flex flex-wrap justify-end gap-2">
            <Button
              type="button"
              size="sm"
              variant="outline"
              disabled={props.pending}
              onClick={props.onClose}
            >
              <T>Cancel</T>
            </Button>
            <Button type="submit" size="sm" disabled={!reason.trim() || props.pending}>
              {props.stepKind === "task" ? (
                <T>Record and requeue task</T>
              ) : (
                <T>Record and run check</T>
              )}
            </Button>
          </div>
        </form>
      </DialogPopup>
    </Dialog>
  );
}
