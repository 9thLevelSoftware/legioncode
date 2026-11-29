import { T } from "gt-react";
import { useState } from "react";
import { Alert, AlertDescription } from "../ui/alert";
import { Button } from "../ui/button";
export function WorkflowBoardLocalDraftNotice(props: {
  readonly stale: boolean;
  readonly current: unknown;
  readonly busy: boolean;
  readonly onDiscard: () => void;
}) {
  const [confirmDiscard, setConfirmDiscard] = useState(false);
  const [viewCurrent, setViewCurrent] = useState(false);
  return (
    <Alert variant={props.stale ? "warning" : "info"}>
      <AlertDescription>
        <div className="grid gap-2">
          <p>
            {props.stale ? (
              <T>
                The saved revision changed. Your local draft is retained and still uses its original
                revision.
              </T>
            ) : (
              <T>Your edits are retained for this destination until you save or discard them.</T>
            )}
          </p>
          <details onToggle={(event) => setViewCurrent(event.currentTarget.open)}>
            <summary className="cursor-pointer">
              <T>View current saved draft</T>
            </summary>
            {viewCurrent ? (
              <pre className="mt-2 max-h-64 overflow-auto whitespace-pre-wrap rounded bg-muted p-3 text-xs">
                {JSON.stringify(props.current, null, 2)}
              </pre>
            ) : null}
          </details>
          {confirmDiscard ? (
            <>
              <p>
                <T>Discard this local draft and load the current saved content?</T>
              </p>
              <div className="flex flex-wrap gap-2">
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  disabled={props.busy}
                  onClick={() => setConfirmDiscard(false)}
                >
                  <T>Keep local draft</T>
                </Button>
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  disabled={props.busy}
                  onClick={() => {
                    setConfirmDiscard(false);
                    props.onDiscard();
                  }}
                >
                  <T>Discard and load saved draft</T>
                </Button>
              </div>
            </>
          ) : (
            <div>
              <Button
                type="button"
                size="sm"
                variant="outline"
                disabled={props.busy}
                onClick={() => setConfirmDiscard(true)}
              >
                <T>Discard local draft</T>
              </Button>
            </div>
          )}
        </div>
      </AlertDescription>
    </Alert>
  );
}
