import { useAtomValue } from "@effect/atom-react";
import {
  buildAcceptanceMethodSelectionInput,
  canSelectAcceptanceMethod,
  currentAcceptanceMethodSelection,
} from "@legioncode/client-runtime/workflow-board";
import type { EnvironmentId, WorkflowCardDetail } from "@legioncode/contracts";
import * as Cause from "effect/Cause";
import { T, useGT } from "gt-react";
import { useState } from "react";

import { randomUUID } from "../../lib/utils";
import { useAtomCommand } from "../../state/use-atom-command";
import { workflowBoard } from "../../state/workflowBoard";
import { Alert, AlertDescription } from "../ui/alert";
import { Badge } from "../ui/badge";
import { Button } from "../ui/button";

export function WorkflowBoardAcceptanceMethodSelection({
  card,
  environmentId,
  available,
}: {
  readonly card: WorkflowCardDetail;
  readonly environmentId: EnvironmentId;
  readonly available: boolean;
}) {
  const gt = useGT();
  const [open, setOpen] = useState(false);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const permitted = useAtomValue(
    workflowBoard.selectAcceptanceMethod.permissionAtom(environmentId),
  );
  const select = useAtomCommand(workflowBoard.selectAcceptanceMethod, {
    label: "workflow board select acceptance method",
    reportFailure: false,
  });
  const catalog = card.plan?.acceptanceMethodCatalog;
  const identity = card.acceptanceMethodCatalogIdentity;
  const canSelect = available && permitted && !pending && canSelectAcceptanceMethod(card);
  const kindLabel = {
    taskCheck: gt("Task check"),
    integrationCheck: gt("Integration check"),
    manual: gt("Manual"),
    external: gt("External"),
    assurance: gt("Component assurance"),
  };

  const choose = async (criterionId: string, methodId: string) => {
    if (!canSelect) return;
    const input = buildAcceptanceMethodSelectionInput(card, criterionId, methodId, randomUUID());
    if (!input) return;
    setPending(true);
    setError(null);
    const result = await select({ environmentId, input });
    setPending(false);
    if (result._tag === "Failure") {
      const cause = Cause.squash(result.cause);
      setError(
        cause instanceof Error ? cause.message : gt("Could not select the acceptance method."),
      );
    }
  };

  if (!catalog?.length) return null;
  return (
    <details
      className="rounded-md border p-3"
      onToggle={(event) => setOpen(event.currentTarget.open)}
    >
      <summary className="cursor-pointer text-sm font-semibold">
        <T>Acceptance method choices</T>
      </summary>
      {open ? (
        <div className="mt-3 grid gap-3">
          {error ? (
            <Alert variant="error">
              <AlertDescription>{error}</AlertDescription>
            </Alert>
          ) : null}
          {catalog.map(({ criterionId, methods }) => {
            const chosen = currentAcceptanceMethodSelection(card, criterionId);
            return (
              <section key={criterionId} className="grid gap-2">
                <h4 className="text-sm font-medium">
                  {criterionId} ·{" "}
                  {card.spec.acceptanceCriteria.find(({ id }) => id === criterionId)?.text}
                </h4>
                {chosen ? null : (
                  <p className="text-xs text-muted-foreground">
                    <T>Selection pending</T>
                  </p>
                )}
                <ul className="grid gap-2 sm:grid-cols-2">
                  {methods.map((method) => {
                    const { id, kind, taskIds } = method;
                    const mapping = method.kind === "assurance" ? null : method.mapping;
                    const assurance = method.kind === "assurance" ? method.assurance : null;
                    const selected = chosen?.methodId === id;
                    const bound = identity?.methods.some(
                      (option) => option.criterionId === criterionId && option.methodId === id,
                    );
                    const procedure = mapping?.acceptanceProcedure;
                    return (
                      <li key={id} className="grid gap-1 rounded-md border p-2 text-xs">
                        <div className="flex flex-wrap items-center gap-2">
                          <span className="font-medium wrap-anywhere">
                            {kindLabel[kind]} · {id}
                          </span>
                          {selected ? (
                            <Badge size="sm" variant="success">
                              <T>Selected</T>
                            </Badge>
                          ) : null}
                        </div>
                        {assurance ? (
                          <p className="whitespace-pre-wrap wrap-anywhere">
                            {assurance.expectedObservation}
                          </p>
                        ) : null}
                        {procedure ||
                        mapping?.procedure ||
                        mapping?.externalSource ||
                        mapping?.externalRef ? (
                          <p className="whitespace-pre-wrap wrap-anywhere text-muted-foreground">
                            {procedure?.procedure ??
                              mapping?.procedure ??
                              mapping?.externalSource ??
                              mapping?.externalRef}
                          </p>
                        ) : null}
                        {procedure ? (
                          <p className="whitespace-pre-wrap wrap-anywhere text-muted-foreground">
                            <T>Expected observation</T>:{" "}
                            {procedure.expectedObservation.kind === "exitCode"
                              ? gt("Exit code zero")
                              : procedure.expectedObservation.text}
                          </p>
                        ) : null}
                        {mapping?.checkIds?.length ? (
                          <p className="font-mono wrap-anywhere">{mapping.checkIds.join(" · ")}</p>
                        ) : null}
                        {taskIds.length ? (
                          <p className="font-mono wrap-anywhere">{taskIds.join(" · ")}</p>
                        ) : null}
                        {bound && !selected ? (
                          <div>
                            <Button
                              type="button"
                              size="xs"
                              variant="outline"
                              disabled={!canSelect}
                              onClick={() => void choose(criterionId, id)}
                            >
                              {gt("Choose method {methodId}", { methodId: id })}
                            </Button>
                          </div>
                        ) : null}
                      </li>
                    );
                  })}
                </ul>
              </section>
            );
          })}
        </div>
      ) : null}
    </details>
  );
}
